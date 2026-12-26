//! `ClipSinkImpl`：`karst-clipper` 的 `ClipSink` 在应用层的实现（M6b）。
//!
//! 只持有共享的 vault/index/writer/events/waker，**不持有 `Arc<App>`**，避免
//! `App → ClipperHandle → task → ClipSinkImpl → App` 的 Arc 循环。

use std::sync::{Arc, Mutex};

use karst_clipper::{ClipError, ClipFolder, ClipRecord, ClipSink, ClipSummary, UNFILED_FOLDER_ID};
use karst_core::{Block, Frontmatter, NoteId, unix_millis_from_datetime};
use karst_index::IndexDb;
use karst_ui::BackendEvent;
use karst_ui::ChangeKind;
use karst_ui::backend::Waker;
use karst_vault::Vault;

use crate::writer::{CLIP_CONFLICT_ERROR, WriterClient};

pub(crate) struct ClipSinkImpl {
    vault: Vault,
    /// 保留索引共享引用（当前读取走 vault；后续 list/查询可改用索引）。
    _index: Arc<Mutex<IndexDb>>,
    writer: WriterClient,
    events: Arc<Mutex<Vec<BackendEvent>>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl ClipSinkImpl {
    pub(crate) fn new(
        vault: Vault,
        index: Arc<Mutex<IndexDb>>,
        writer: WriterClient,
        events: Arc<Mutex<Vec<BackendEvent>>>,
        waker: Arc<Mutex<Option<Waker>>>,
    ) -> Self {
        Self {
            vault,
            _index: index,
            writer,
            events,
            waker,
        }
    }

    fn notebook_for_path(&self, path: &std::path::Path) -> Option<String> {
        let relative = path.strip_prefix(self.vault.notes_dir()).ok()?;
        let mut components = relative.components();
        let first = components.next()?.as_os_str().to_str()?;
        components.next().is_some().then(|| first.to_owned())
    }

    fn push_event(&self, event: BackendEvent) {
        self.events.lock().expect("events 锁可用").push(event);
        if let Ok(waker) = self.waker.lock()
            && let Some(wake) = waker.as_ref()
        {
            wake();
        }
    }
}

fn map_writer_error(err: String) -> ClipError {
    if err == CLIP_CONFLICT_ERROR {
        ClipError::Conflict("note has unsaved edits".to_owned())
    } else if err.contains("找不到笔记本") || err.contains("笔记本名称") {
        ClipError::InvalidInput(err)
    } else if err.contains("找不到笔记：") || err.contains("找不到笔记:") {
        ClipError::NotFound
    } else if err.contains("笔记文件已存在") || err.contains("笔记") && err.contains("已存在")
    {
        ClipError::Conflict(err)
    } else {
        ClipError::Storage(err)
    }
}

impl ClipSink for ClipSinkImpl {
    fn list_folders(&self) -> Result<Vec<ClipFolder>, ClipError> {
        let mut folders = vec![ClipFolder {
            id: UNFILED_FOLDER_ID.to_owned(),
            title: "未分类".to_owned(),
            parent_id: None,
        }];
        let notebooks = self
            .vault
            .list_notebooks()
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        folders.extend(notebooks.into_iter().map(|notebook| ClipFolder {
            id: notebook.name.clone(),
            title: notebook.name,
            parent_id: None,
        }));
        Ok(folders)
    }

    fn store_image(&self, bytes: &[u8], ext: &str) -> Result<String, ClipError> {
        let path = self
            .vault
            .store_attachment(bytes, ext)
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        Ok(path.to_string_lossy().replace('\\', "/"))
    }

    fn list_clips(&self, limit: Option<usize>) -> Result<Vec<ClipSummary>, ClipError> {
        let mut notes = self
            .vault
            .list_notes()
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        if let Some(limit) = limit {
            notes.truncate(limit);
        }
        let mut out = Vec::with_capacity(notes.len());
        for note in notes {
            let source_url = self
                .vault
                .read_note(&note.path)
                .ok()
                .and_then(|(fm, _)| fm.source_url);
            out.push(ClipSummary {
                id: note.id,
                title: note.title,
                parent_id: note.notebook,
                updated_time: unix_millis_from_datetime(&note.updated),
                source_url,
            });
        }
        Ok(out)
    }

    fn load_clip(&self, note_id: &NoteId) -> Result<Option<ClipRecord>, ClipError> {
        let Some(path) = self
            .vault
            .note_path_for_id(note_id)
            .map_err(|e| ClipError::Storage(e.to_string()))?
        else {
            return Ok(None);
        };
        let (fm, _blocks) = self
            .vault
            .read_note(&path)
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        let body = self
            .vault
            .read_note_body(&path)
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        let created = unix_millis_from_datetime(&fm.created);
        let updated = unix_millis_from_datetime(&fm.updated);
        Ok(Some(ClipRecord {
            id: fm.id,
            title: fm.title,
            body,
            source_url: fm.source_url,
            tags: fm.tags,
            created_time: created,
            updated_time: updated,
            user_created_time: created,
            user_updated_time: updated,
            parent_id: self.notebook_for_path(&path),
        }))
    }

    fn create_clip(
        &self,
        notebook: Option<&str>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<NoteId, ClipError> {
        self.writer
            .create_note_from_clip(notebook.map(str::to_owned), frontmatter, blocks)
            .map_err(map_writer_error)
    }

    fn update_clip(
        &self,
        note_id: &NoteId,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<(), ClipError> {
        let path = self
            .vault
            .note_path_for_id(note_id)
            .map_err(|e| ClipError::Storage(e.to_string()))?;
        let changed = self
            .writer
            .replace_note_from_clip(note_id.clone(), frontmatter, blocks)
            .map_err(map_writer_error)?;
        if changed && let Some(path) = path {
            // 自身写入已被 watcher 去重，这里主动通知 UI 走外部修改三态：
            // 当前干净 → 重载；当前脏 → 冲突条（正常已被 journal 检查提前 409）；非当前 → 刷新列表。
            self.push_event(BackendEvent::NoteChangedExternally {
                note_id: note_id.clone(),
                path,
                kind: ChangeKind::Modified,
            });
        }
        Ok(())
    }

    fn delete_clip(&self, note_id: &NoteId) -> Result<(), ClipError> {
        self.writer.delete_note(note_id).map_err(map_writer_error)
    }

    fn note_exists(&self, note_id: &NoteId) -> Result<bool, ClipError> {
        self.vault
            .note_path_for_id(note_id)
            .map(|path| path.is_some())
            .map_err(|e| ClipError::Storage(e.to_string()))
    }

    fn notify_clip_imported(&self, note_id: &NoteId) {
        self.push_event(BackendEvent::ClipImported {
            note_id: note_id.clone(),
        });
    }
}
