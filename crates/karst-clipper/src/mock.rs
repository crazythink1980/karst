//! 内存 `ClipSink` 实现：M6a/M6b 独立服务测试与 curl 验证使用；真实写入由 `karst-app` 实现。

use std::collections::HashMap;
use std::sync::Mutex;

use karst_core::{
    Block, BlockId, Frontmatter, NoteId, content_hash, match_block_ids, now_utc,
    unix_millis_from_datetime,
};

use crate::sink::{ClipError, ClipFolder, ClipRecord, ClipSink, ClipSummary};

struct StoredClip {
    frontmatter: Frontmatter,
    blocks: Vec<Block>,
    notebook: Option<String>,
}

#[derive(Default)]
struct MockState {
    clips: HashMap<NoteId, StoredClip>,
    imported: Vec<NoteId>,
    folders: Vec<ClipFolder>,
    images: Vec<(String, Vec<u8>)>,
}

/// 内存剪藏 sink（线程安全）。`Arc<MockSink>` 可交给 `ClipperServer` 并同时供测试检查。
#[derive(Default)]
pub struct MockSink {
    inner: Mutex<MockState>,
}

impl MockSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// `notify_clip_imported` 收到的事件序列。
    pub fn imported_ids(&self) -> Vec<NoteId> {
        self.inner
            .lock()
            .expect("mock sink 锁可用")
            .imported
            .clone()
    }

    /// 读取存储的 `(Frontmatter, blocks)` 副本（测试检查）。
    pub fn stored(&self, note_id: &NoteId) -> Option<(Frontmatter, Vec<Block>)> {
        self.inner
            .lock()
            .expect("mock sink 锁可用")
            .clips
            .get(note_id)
            .map(|clip| (clip.frontmatter.clone(), clip.blocks.clone()))
    }

    /// 配置 mock 的文件夹列表（供测试 `/folders` 与 `parent_id` 路由）。
    pub fn set_folders(&self, folders: Vec<ClipFolder>) {
        self.inner.lock().expect("mock sink 锁可用").folders = folders;
    }

    /// 测试辅助：查看已保存的剪藏图片（路径、字节）。
    pub fn images(&self) -> Vec<(String, Vec<u8>)> {
        self.inner.lock().expect("mock sink 锁可用").images.clone()
    }

    pub fn len(&self) -> usize {
        self.inner.lock().expect("mock sink 锁可用").clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn summary(clip: &StoredClip) -> ClipSummary {
        ClipSummary {
            id: clip.frontmatter.id.clone(),
            title: clip.frontmatter.title.clone(),
            parent_id: clip.notebook.clone(),
            updated_time: unix_millis_from_datetime(&clip.frontmatter.updated),
            source_url: clip.frontmatter.source_url.clone(),
        }
    }

    fn record(clip: &StoredClip) -> ClipRecord {
        let created_ms = unix_millis_from_datetime(&clip.frontmatter.created);
        let updated_ms = unix_millis_from_datetime(&clip.frontmatter.updated);
        ClipRecord {
            id: clip.frontmatter.id.clone(),
            title: clip.frontmatter.title.clone(),
            body: karst_markdown::serialize_body(&clip.blocks),
            source_url: clip.frontmatter.source_url.clone(),
            tags: clip.frontmatter.tags.clone(),
            created_time: created_ms,
            updated_time: updated_ms,
            user_created_time: created_ms,
            user_updated_time: updated_ms,
            parent_id: clip.notebook.clone(),
        }
    }
}

impl ClipSink for MockSink {
    fn list_folders(&self) -> Result<Vec<ClipFolder>, ClipError> {
        Ok(self.inner.lock().expect("mock sink 锁可用").folders.clone())
    }

    fn store_image(&self, bytes: &[u8], ext: &str) -> Result<String, ClipError> {
        let mut state = self.inner.lock().expect("mock sink 锁可用");
        let path = format!("attachments/mock-{}.{}", state.images.len() + 1, ext);
        state.images.push((path.clone(), bytes.to_vec()));
        Ok(path)
    }

    fn list_clips(&self, limit: Option<usize>) -> Result<Vec<ClipSummary>, ClipError> {
        let state = self.inner.lock().expect("mock sink 锁可用");
        let mut summaries: Vec<ClipSummary> = state.clips.values().map(Self::summary).collect();
        summaries.sort_by(|a, b| {
            b.updated_time
                .cmp(&a.updated_time)
                .then_with(|| a.id.as_str().cmp(b.id.as_str()))
        });
        if let Some(limit) = limit {
            summaries.truncate(limit);
        }
        Ok(summaries)
    }

    fn load_clip(&self, note_id: &NoteId) -> Result<Option<ClipRecord>, ClipError> {
        let state = self.inner.lock().expect("mock sink 锁可用");
        Ok(state.clips.get(note_id).map(Self::record))
    }

    fn create_clip(
        &self,
        notebook: Option<&str>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<NoteId, ClipError> {
        let mut state = self.inner.lock().expect("mock sink 锁可用");
        let id = frontmatter.id.clone();
        if state.clips.contains_key(&id) {
            return Err(ClipError::Conflict(format!("笔记 {} 已存在", id.as_str())));
        }
        let mut blocks = blocks;
        normalize_block_ids(&mut blocks);
        state.clips.insert(
            id.clone(),
            StoredClip {
                frontmatter,
                blocks,
                notebook: notebook.map(str::to_owned),
            },
        );
        Ok(id)
    }

    fn update_clip(
        &self,
        note_id: &NoteId,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<(), ClipError> {
        let mut state = self.inner.lock().expect("mock sink 锁可用");
        let Some(clip) = state.clips.get_mut(note_id) else {
            return Err(ClipError::NotFound);
        };
        let same_meta = clip.frontmatter.title == frontmatter.title
            && clip.frontmatter.tags == frontmatter.tags
            && clip.frontmatter.source_url == frontmatter.source_url;
        let same_blocks = blocks_content_equal(&clip.blocks, &blocks);
        if same_meta && same_blocks {
            return Ok(());
        }
        let mut blocks = blocks;
        if blocks.is_empty() {
            blocks.push(Block {
                id: BlockId(0),
                kind: karst_core::BlockKind::Paragraph,
                text: String::new(),
            });
        }
        let old_blocks = clip.blocks.clone();
        let mut next_id = old_blocks
            .iter()
            .map(|block| block.id.0)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let matched = match_block_ids(&old_blocks, &blocks, &mut || {
            let id = BlockId(next_id);
            next_id = next_id.saturating_add(1);
            id
        });
        let mut new_fm = frontmatter;
        new_fm.id = clip.frontmatter.id.clone();
        new_fm.created = clip.frontmatter.created;
        new_fm.extra = clip.frontmatter.extra.clone();
        new_fm.updated = now_utc();
        clip.frontmatter = new_fm;
        clip.blocks = matched;
        Ok(())
    }

    fn delete_clip(&self, note_id: &NoteId) -> Result<(), ClipError> {
        let mut state = self.inner.lock().expect("mock sink 锁可用");
        state
            .clips
            .remove(note_id)
            .map(|_| ())
            .ok_or(ClipError::NotFound)
    }

    fn note_exists(&self, note_id: &NoteId) -> Result<bool, ClipError> {
        Ok(self
            .inner
            .lock()
            .expect("mock sink 锁可用")
            .clips
            .contains_key(note_id))
    }

    fn notify_clip_imported(&self, note_id: &NoteId) {
        self.inner
            .lock()
            .expect("mock sink 锁可用")
            .imported
            .push(note_id.clone());
    }
}

fn blocks_content_equal(left: &[Block], right: &[Block]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(a, b)| content_hash(a) == content_hash(b))
}

/// 解析器产出的块只有 BlockId(0) 占位；MockSink 模拟真实写入方为块分配唯一 ID。
fn normalize_block_ids(blocks: &mut [Block]) {
    let mut seen = std::collections::HashSet::new();
    let mut next_id = 1u64;
    for block in blocks {
        if block.id.0 != 0 && seen.insert(block.id) {
            next_id = next_id.max(block.id.0.saturating_add(1));
            continue;
        }
        while !seen.insert(BlockId(next_id)) {
            next_id = next_id.saturating_add(1);
        }
        block.id = BlockId(next_id);
        next_id = next_id.saturating_add(1);
    }
}
