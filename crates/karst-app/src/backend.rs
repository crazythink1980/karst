//! `App` 对 `karst_ui::Backend` 的实现，以及笔记打开/创建辅助。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use karst_core::{
    Block, BlockKind, Command, Document, Frontmatter, NoteId, NoteSummary, ParsedNote,
    SessionState, match_block_ids_with_batch_alloc,
};
use karst_editor::BlockIdAllocator;
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{Backend, BackendEvent, Intent, UiError};
use karst_vault::{JournalState, Vault, VaultWatcher};

use crate::app::App;
use crate::writer::WriteCmd;

/// 创建一篇空笔记并写入 vault/index/journal state；返回路径、文档与分配器。
pub(crate) fn create_empty_note(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    let meta = Frontmatter::new().map_err(to_ui_error)?;
    let block_id = {
        let mut db = index.lock().expect("index 锁可用");
        db.alloc_block_id(&meta.id).map_err(to_ui_error)?
    };
    let block = Block {
        id: block_id,
        kind: BlockKind::Paragraph,
        text: String::new(),
    };
    let path = vault.note_path(&meta.id);
    let blocks = vec![block];
    let hash = vault
        .write_note(&path, &meta, &blocks)
        .map_err(to_ui_error)?;
    watcher.register_recent_write(&path, hash);
    known_hashes
        .lock()
        .expect("known_hashes 锁可用")
        .insert(meta.id.clone(), hash);
    let parsed = ParsedNote {
        frontmatter: meta.clone(),
        blocks: blocks.clone(),
    };
    let journal_hash = vault
        .journal_fingerprint(&parsed.frontmatter.id)
        .map_err(to_ui_error)?;
    let next_block_id = {
        let mut db = index.lock().expect("index 锁可用");
        db.upsert_from_parsed(&parsed.frontmatter.id, &path, &parsed, hash)
            .map_err(to_ui_error)?;
        db.next_block_id().map_err(to_ui_error)?
    };
    let state = JournalState {
        saved_md_hash: hash,
        saved_journal_seq: 0,
        saved_journal_hash: journal_hash,
        block_ids: parsed.blocks.iter().map(|block| block.id.0).collect(),
        next_block_id: Some(next_block_id),
    };
    vault
        .journal_state_write(&parsed.frontmatter.id, &state)
        .map_err(to_ui_error)?;
    let document = Document {
        meta,
        blocks: blocks.clone(),
    };
    Ok((path, document, BlockIdAllocator::new(next_block_id)))
}

/// 无 session 目标时选择或创建第一篇笔记（App 方法与后台 OpenInitialNote 共用）。
pub(crate) fn first_or_create_note_path(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
) -> Result<PathBuf, UiError> {
    let notes = vault.list_notes().map_err(to_ui_error)?;
    if let Some(first) = notes.first() {
        return Ok(first.path.clone());
    }
    let (path, _, _) = create_empty_note(vault, index, watcher, known_hashes)?;
    Ok(path)
}

/// 读取笔记、恢复 BlockId 并把结果写回索引（打开/异步加载共用）。
pub(crate) fn load_note(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
    path: &Path,
) -> Result<(Document, BlockIdAllocator), UiError> {
    let (meta, raw_blocks, hash) = vault.read_note_with_hash(path).map_err(to_ui_error)?;
    known_hashes
        .lock()
        .expect("known_hashes 锁可用")
        .insert(meta.id.clone(), hash);
    let mut db = index.lock().expect("index 锁可用");
    let old_blocks = db.note_old_blocks(&meta.id).map_err(to_ui_error)?;
    let blocks = restore_blocks_with_index(&mut db, &meta.id, &old_blocks, &raw_blocks)
        .map_err(to_ui_error)?;
    let parsed = ParsedNote {
        frontmatter: meta.clone(),
        blocks: blocks.clone(),
    };
    db.upsert_from_parsed(&meta.id, path, &parsed, hash)
        .map_err(to_ui_error)?;
    let next_id = db.next_block_id().map_err(to_ui_error)?;
    drop(db);
    Ok((Document { meta, blocks }, BlockIdAllocator::new(next_id)))
}

pub(crate) fn to_ui_error(e: impl std::fmt::Display) -> UiError {
    UiError::new(e.to_string())
}

/// 用索引的旧块与全局分配器恢复 BlockId；分配失败必须上抛，不能退回 BlockId(0)。
pub(crate) fn restore_blocks_with_index(
    db: &mut IndexDb,
    note_id: &NoteId,
    old_blocks: &[Block],
    raw_blocks: &[Block],
) -> Result<Vec<Block>, karst_index::IndexError> {
    let mut failure = None;
    let blocks = match_block_ids_with_batch_alloc(old_blocks, raw_blocks, &mut |count| match db
        .alloc_block_ids(note_id, count)
    {
        Ok(ids) => ids,
        Err(e) => {
            failure = Some(e);
            Vec::new()
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    if let Some((ord, _)) = blocks.iter().enumerate().find(|(_, block)| block.id.0 == 0) {
        return Err(karst_index::IndexError::InvalidBlockId {
            note_id: note_id.as_str().to_owned(),
            ord,
        });
    }
    Ok(blocks)
}

impl Backend for App {
    /// 读笔记并根据 index 恢复 BlockId（M2 核心改进：不再全部重排）。
    fn open_note(&self, path: &Path) -> Result<(Document, BlockIdAllocator), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        load_note(&self.vault, &self.index, &self.known_hashes, path)
    }

    fn list_notes(&self) -> Result<Vec<NoteSummary>, UiError> {
        self.vault.list_notes().map_err(to_ui_error)
    }

    /// 无 session 目标时：取 `notes/` 最新一篇；没有则新建空笔记并写入（同步索引更新）。
    fn first_or_create_note_path(&self) -> Result<PathBuf, UiError> {
        self.startup.wait().map_err(UiError::new)?;
        first_or_create_note_path(&self.vault, &self.index, &self.watcher, &self.known_hashes)
    }

    fn create_note(&self) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        create_empty_note(&self.vault, &self.index, &self.watcher, &self.known_hashes)
    }

    fn delete_note(&self, path: &Path) -> Result<(), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        // 先等待排队中的保存/journal 完成，避免删除后又被后台保存写回。
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.writer
            .call(WriteCmd::Barrier { reply: reply_tx }, reply_rx)
            .map_err(UiError::new)?;
        let (meta, _blocks, _hash) = self.vault.read_note_with_hash(path).map_err(to_ui_error)?;
        let trash_dir = self.vault.root().join(".karst").join("trash");
        std::fs::create_dir_all(&trash_dir)
            .map_err(|e| UiError::new(format!("创建垃圾箱目录失败：{e}")))?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("note.md");
        let stamp = karst_core::now_utc().timestamp_millis();
        let target = trash_dir.join(format!("{stamp}-{file_name}"));
        std::fs::rename(path, &target).map_err(|e| UiError::new(format!("移入垃圾箱失败：{e}")))?;
        {
            let mut db = self.index.lock().expect("index 锁可用");
            db.remove_note(&meta.id).map_err(to_ui_error)?;
        }
        self.known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .remove(&meta.id);
        let _ = self.vault.journal_clear(&meta.id);
        Ok(())
    }

    fn load_session(&self, window_id: &str) -> Result<Option<SessionState>, UiError> {
        self.vault.session_read(window_id).map_err(to_ui_error)
    }

    fn save_session(&self, window_id: &str, state: &SessionState) -> Result<(), UiError> {
        self.vault
            .session_write(window_id, state)
            .map_err(to_ui_error)
    }

    fn record_applied(
        &self,
        note_id: &NoteId,
        batch: &[Command],
        next_block_id: Option<u64>,
    ) -> Result<(), UiError> {
        self.writer
            .send(WriteCmd::Append {
                note_id: note_id.clone(),
                batch: batch.to_vec(),
                next_block_id,
            })
            .map_err(UiError::new)
    }

    /// 立即写盘（同步等待单写线程；显式保存/关闭/冲突处理路径使用）。
    fn save_note_now(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let result = self.writer.call(
            WriteCmd::Save {
                note_id: note_id.clone(),
                path: path.to_path_buf(),
                fm: fm.clone(),
                blocks: blocks.to_vec(),
                force: false,
                reply: Some(reply_tx),
            },
            reply_rx,
        );
        result.map_err(UiError::new)
    }

    fn save_note_now_async(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        self.writer
            .send(WriteCmd::Save {
                note_id: note_id.clone(),
                path: path.to_path_buf(),
                fm: fm.clone(),
                blocks: blocks.to_vec(),
                force: false,
                reply: None,
            })
            .map_err(UiError::new)
    }

    fn save_note_now_force(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let result = self.writer.call(
            WriteCmd::Save {
                note_id: note_id.clone(),
                path: path.to_path_buf(),
                fm: fm.clone(),
                blocks: blocks.to_vec(),
                force: true,
                reply: Some(reply_tx),
            },
            reply_rx,
        );
        result.map_err(UiError::new)
    }

    fn discard_unsaved(&self, note_id: &NoteId) -> Result<(), UiError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.writer
            .call(
                WriteCmd::Discard {
                    note_id: note_id.clone(),
                    reply: Some(reply_tx),
                },
                reply_rx,
            )
            .map_err(UiError::new)
    }

    fn flush_pending(&self) -> Result<(), UiError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.writer
            .call(WriteCmd::Barrier { reply: reply_tx }, reply_rx)
            .map_err(UiError::new)
    }

    fn vault_root(&self) -> Option<PathBuf> {
        Some(self.vault.root().to_path_buf())
    }

    fn store_attachment(&self, bytes: &[u8], ext: &str) -> Result<PathBuf, UiError> {
        self.vault.store_attachment(bytes, ext).map_err(to_ui_error)
    }

    /// 后台任务：打开笔记 / 搜索 / 刷新列表（完成时调 Waker 唤醒 UI）。
    fn submit(&self, intent: Intent) {
        let rt_handle = self.rt_handle.clone();
        let events = self.events.clone();
        let waker_lock = self.waker.clone();
        let index = self.index.clone();
        let vault = self.vault.clone();
        let known_hashes = self.known_hashes.clone();
        let startup = self.startup.clone();
        let watcher = self.watcher.clone();

        rt_handle.spawn_blocking(move || {
            match intent {
                Intent::Search { query, request_id } => {
                    let result = {
                        let db = index.lock().expect("index 锁可用");
                        db.search(&query, 50).map_err(|e| e.to_string())
                    };
                    events
                        .lock()
                        .expect("events 锁可用")
                        .push(BackendEvent::SearchResults { request_id, result });
                }
                Intent::OpenNote { path, request_id } => {
                    let result = startup
                        .wait()
                        .map_err(UiError::new)
                        .and_then(|()| load_note(&vault, &index, &known_hashes, &path));
                    events
                        .lock()
                        .expect("events 锁可用")
                        .push(BackendEvent::NoteLoaded {
                            request_id,
                            path,
                            result,
                        });
                }
                Intent::OpenInitialNote { request_id } => {
                    let mut path = PathBuf::new();
                    let result = startup.wait().map_err(UiError::new).and_then(|()| {
                        path = first_or_create_note_path(&vault, &index, &watcher, &known_hashes)?;
                        load_note(&vault, &index, &known_hashes, &path)
                    });
                    events
                        .lock()
                        .expect("events 锁可用")
                        .push(BackendEvent::NoteLoaded {
                            request_id,
                            path,
                            result,
                        });
                }
                Intent::RefreshNoteList => {
                    let notes = vault.list_notes().unwrap_or_default();
                    events
                        .lock()
                        .expect("events 锁可用")
                        .push(BackendEvent::NoteList(notes));
                }
            }
            // 唤醒 UI
            if let Ok(w) = waker_lock.lock()
                && let Some(f) = w.as_ref()
            {
                f();
            }
        });
    }

    /// 主线程每帧调用，非阻塞取回后台结果。
    fn poll_events(&self) -> Vec<BackendEvent> {
        std::mem::take(&mut self.events.lock().expect("events 锁可用"))
    }

    /// 注入 Waker（`Shell::run` 调用）。
    fn set_waker(&self, waker: Waker) {
        if let Ok(mut w) = self.waker.lock() {
            *w = Some(waker);
        }
    }
}
