//! 内存 `ClipSink` 实现：M6a 独立服务测试与 curl 验证使用；M6b 由 `karst-app` 实现真实 sink。

use std::collections::HashMap;
use std::sync::Mutex;

use karst_core::serde_json::Value;
use karst_core::{
    Block, BlockId, BlockKind, Command, Frontmatter, NoteId, now_utc, parse_rfc3339_utc,
};

use crate::sink::{ClipError, ClipRecord, ClipSink, ClipSummary};

struct StoredClip {
    frontmatter: Frontmatter,
    blocks: Vec<Block>,
    notebook: Option<String>,
}

#[derive(Default)]
struct MockState {
    clips: HashMap<NoteId, StoredClip>,
    imported: Vec<NoteId>,
    last_update_commands: Vec<Command>,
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

    /// 最近一次 `update_clip` 收到的命令（供 HTTP/集成测试断言）。
    pub fn last_update_commands(&self) -> Vec<Command> {
        self.inner
            .lock()
            .expect("mock sink 锁可用")
            .last_update_commands
            .clone()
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
            updated_time: clip.frontmatter.updated.timestamp_millis(),
            source_url: clip.frontmatter.source_url.clone(),
        }
    }

    fn record(clip: &StoredClip) -> ClipRecord {
        let created_ms = clip.frontmatter.created.timestamp_millis();
        let updated_ms = clip.frontmatter.updated.timestamp_millis();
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
            blocks: clip.blocks.clone(),
        }
    }
}

impl ClipSink for MockSink {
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

    fn update_clip(&self, note_id: &NoteId, commands: Vec<Command>) -> Result<(), ClipError> {
        let mut state = self.inner.lock().expect("mock sink 锁可用");
        let Some(clip) = state.clips.get_mut(note_id) else {
            return Err(ClipError::NotFound);
        };
        apply_commands(&mut clip.frontmatter, &mut clip.blocks, &commands)?;
        if !commands.is_empty() {
            clip.frontmatter.updated = now_utc();
        }
        state.last_update_commands = commands;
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

/// 解析器产出的块只有 BlockId(0) 占位；MockSink 模拟真实写入方为块分配唯一 ID，
/// 这样后续 PUT 的块差异命令才能按 ID 定位。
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

fn find_block_index(blocks: &[Block], id: BlockId) -> Option<usize> {
    blocks.iter().position(|block| block.id == id)
}

fn apply_commands(
    frontmatter: &mut Frontmatter,
    blocks: &mut Vec<Block>,
    commands: &[Command],
) -> Result<(), ClipError> {
    for command in commands {
        match command {
            Command::SetMeta { key, value } => apply_meta(frontmatter, key, value)?,
            Command::DeleteRange { start, end } => {
                if start.block != end.block {
                    return Err(ClipError::InvalidInput(
                        "MockSink 不支持跨块 DeleteRange".to_owned(),
                    ));
                }
                let index = find_block_index(blocks, start.block)
                    .ok_or_else(|| ClipError::InvalidInput(format!("块 {} 不存在", start.block)))?;
                let chars: Vec<char> = blocks[index].text.chars().collect();
                let from = start.offset.min(chars.len());
                let to = end.offset.min(chars.len()).max(from);
                let text: String = chars[..from].iter().chain(chars[to..].iter()).collect();
                blocks[index].text = text;
            }
            Command::InsertText { at, text } => {
                let index = find_block_index(blocks, at.block)
                    .ok_or_else(|| ClipError::InvalidInput(format!("块 {} 不存在", at.block)))?;
                let mut chars: Vec<char> = blocks[index].text.chars().collect();
                let offset = at.offset.min(chars.len());
                chars.splice(offset..offset, text.chars());
                blocks[index].text = chars.into_iter().collect();
            }
            Command::SetBlockKind { block, kind } => {
                let index = find_block_index(blocks, *block)
                    .ok_or_else(|| ClipError::InvalidInput(format!("块 {block} 不存在")))?;
                blocks[index].kind = kind.clone();
            }
            Command::InsertBlock { after, block } => {
                if blocks.iter().any(|existing| existing.id == block.id) {
                    return Err(ClipError::InvalidInput(format!(
                        "插入块 id {} 已存在",
                        block.id
                    )));
                }
                let index = match after {
                    Some(prev) => {
                        find_block_index(blocks, *prev).ok_or_else(|| {
                            ClipError::InvalidInput(format!("插入位置块 {prev} 不存在"))
                        })? + 1
                    }
                    None => 0,
                };
                blocks.insert(index, block.clone());
            }
            Command::DeleteBlock { block } => {
                let index = find_block_index(blocks, *block)
                    .ok_or_else(|| ClipError::InvalidInput(format!("块 {block} 不存在")))?;
                if blocks.len() == 1 {
                    blocks[0].kind = BlockKind::Paragraph;
                    blocks[0].text.clear();
                } else {
                    blocks.remove(index);
                }
            }
            other => {
                return Err(ClipError::InvalidInput(format!(
                    "MockSink 不支持命令：{other:?}"
                )));
            }
        }
    }
    Ok(())
}

fn apply_meta(frontmatter: &mut Frontmatter, key: &str, value: &Value) -> Result<(), ClipError> {
    match key {
        "title" => {
            let Some(title) = value.as_str() else {
                return Err(ClipError::InvalidInput("title 必须是字符串".to_owned()));
            };
            frontmatter.title = title.to_owned();
        }
        "tags" => {
            let Some(items) = value.as_array() else {
                return Err(ClipError::InvalidInput("tags 必须是字符串数组".to_owned()));
            };
            let mut tags = Vec::with_capacity(items.len());
            for item in items {
                let Some(tag) = item.as_str() else {
                    return Err(ClipError::InvalidInput(
                        "tags 的每个元素必须是字符串".to_owned(),
                    ));
                };
                tags.push(tag.to_owned());
            }
            frontmatter.tags = tags;
        }
        "source_url" => {
            frontmatter.source_url = match value {
                Value::Null => None,
                Value::String(url) => Some(url.clone()),
                _ => {
                    return Err(ClipError::InvalidInput(
                        "source_url 必须是字符串或 null".to_owned(),
                    ));
                }
            };
        }
        "created" => {
            let Some(text) = value.as_str() else {
                return Err(ClipError::InvalidInput(
                    "created 必须是 RFC 3339 字符串".to_owned(),
                ));
            };
            let parsed = parse_rfc3339_utc(text)
                .ok_or_else(|| ClipError::InvalidInput("created 不是合法时间".to_owned()))?;
            frontmatter.created = parsed;
        }
        _ => {
            if value.is_null() {
                frontmatter.extra.remove(key);
            } else {
                frontmatter.extra.insert(key.to_owned(), value.clone());
            }
        }
    }
    Ok(())
}
