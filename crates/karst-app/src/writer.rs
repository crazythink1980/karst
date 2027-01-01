//! 后台单写线程：统一处理 journal 追加、笔记保存、索引更新与丢弃未保存修改。
//!
//! UI 线程只投递快照/命令；需要同步语义的路径（显式保存、关闭 flush、冲突处理）
//! 通过 reply 通道等待单写线程完成。单写线程保证同一笔记的操作顺序与 journal/state/md/index
//! 的提交顺序一致。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use karst_core::{
    Block, BlockId, BlockKind, Command, CommandHandler, Frontmatter, NoteId, ParsedNote,
    content_hash, fnv1a64, now_utc,
};
use karst_index::IndexDb;
use karst_ui::BackendEvent;
use karst_ui::backend::Waker;
use karst_vault::{BufferedJournal, JournalState, Vault, VaultWatcher};
use tracing::{debug, info, warn};

use crate::gate::StartupGate;

/// `ReplaceNoteFromClip` 检测到未落盘 journal 时的错误前缀；`ClipSinkImpl` 映射为 409。
pub(crate) const CLIP_CONFLICT_ERROR: &str = "conflict: unsaved edits";

/// 写入命令。
pub(crate) enum WriteCmd {
    Append {
        note_id: NoteId,
        batch: Vec<Command>,
        next_block_id: Option<u64>,
    },
    Save {
        note_id: NoteId,
        path: PathBuf,
        fm: Frontmatter,
        blocks: Vec<Block>,
        /// 跳过外部修改检测，直接覆盖磁盘（仅冲突处理「保留本地修改」使用）。
        force: bool,
        reply: Option<SyncSender<Result<(), String>>>,
    },
    Discard {
        note_id: NoteId,
        reply: Option<SyncSender<Result<(), String>>>,
    },
    CreateNote {
        meta: Frontmatter,
        notebook: Option<String>,
        reply: SyncSender<Result<(), String>>,
    },
    DeleteNote {
        note_id: NoteId,
        reply: SyncSender<Result<(), String>>,
    },
    UpdateMeta {
        note_id: NoteId,
        key: String,
        value: karst_core::serde_json::Value,
        reply: SyncSender<Result<(), String>>,
    },
    CreateNoteFromClip {
        notebook: Option<String>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
        reply: SyncSender<Result<NoteId, String>>,
    },
    ReplaceNoteFromClip {
        note_id: NoteId,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
        reply: SyncSender<Result<bool, String>>,
    },
    Barrier {
        reply: SyncSender<Result<(), String>>,
    },
    Shutdown,
}

/// 可克隆的写线程客户端（仅持 sender；供 `ClipSinkImpl` 等共享，不参与 join/Drop）。
#[derive(Clone)]
pub(crate) struct WriterClient {
    tx: Sender<WriteCmd>,
}

impl WriterClient {
    pub(crate) fn send(&self, cmd: WriteCmd) -> Result<(), String> {
        self.tx.send(cmd).map_err(|_| "写线程已停止".to_owned())
    }

    pub(crate) fn call(
        &self,
        cmd: WriteCmd,
        reply: Receiver<Result<(), String>>,
    ) -> Result<(), String> {
        self.send(cmd)?;
        reply
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "等待写线程完成超时".to_owned())?
    }

    /// 剪藏新建：同步等待写线程完成，返回新 NoteId。
    pub(crate) fn create_note_from_clip(
        &self,
        notebook: Option<String>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<NoteId, String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send(WriteCmd::CreateNoteFromClip {
            notebook,
            frontmatter,
            blocks,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "等待剪藏新建完成超时".to_owned())?
    }

    /// 剪藏更新：同步等待写线程完成，返回是否实际变更（false=no-op）。
    pub(crate) fn replace_note_from_clip(
        &self,
        note_id: NoteId,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<bool, String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send(WriteCmd::ReplaceNoteFromClip {
            note_id,
            frontmatter,
            blocks,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "等待剪藏更新完成超时".to_owned())?
    }

    pub(crate) fn create_note_in(
        &self,
        meta: Frontmatter,
        notebook: Option<String>,
    ) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send(WriteCmd::CreateNote {
            meta,
            notebook,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "等待新建笔记超时".to_owned())?
    }

    pub(crate) fn delete_note(&self, note_id: &NoteId) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send(WriteCmd::DeleteNote {
            note_id: note_id.clone(),
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "等待删除笔记超时".to_owned())?
    }
}

/// 单写线程句柄。
pub(crate) struct WriterHandle {
    tx: Sender<WriteCmd>,
    join: Option<JoinHandle<()>>,
}

impl WriterHandle {
    pub(crate) fn spawn(
        vault: Vault,
        index: Arc<Mutex<IndexDb>>,
        watcher: Arc<VaultWatcher>,
        events: Arc<Mutex<Vec<BackendEvent>>>,
        waker: Arc<Mutex<Option<Waker>>>,
        known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
        startup: Arc<StartupGate>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<WriteCmd>();
        let join = std::thread::Builder::new()
            .name("karst-writer".to_owned())
            .spawn(move || {
                let journal = BufferedJournal::new(&vault);
                let mut worker = WriterWorker {
                    vault,
                    index,
                    watcher,
                    events,
                    waker,
                    journal,
                    known_hashes,
                    startup,
                    last_error: None,
                };
                worker.run(rx);
            })
            .map_err(|e| format!("启动写线程失败：{e}"))?;
        Ok(Self {
            tx,
            join: Some(join),
        })
    }

    pub(crate) fn client(&self) -> WriterClient {
        WriterClient {
            tx: self.tx.clone(),
        }
    }
}

impl Drop for WriterHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(WriteCmd::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct WriterWorker {
    vault: Vault,
    index: Arc<Mutex<IndexDb>>,
    watcher: Arc<VaultWatcher>,
    events: Arc<Mutex<Vec<BackendEvent>>>,
    waker: Arc<Mutex<Option<Waker>>>,
    journal: BufferedJournal,
    known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
    startup: Arc<StartupGate>,
    last_error: Option<String>,
}

impl WriterWorker {
    fn run(&mut self, rx: Receiver<WriteCmd>) {
        while let Ok(cmd) = rx.recv() {
            if let Err(error) = self.startup.wait() {
                match cmd {
                    WriteCmd::Shutdown => break,
                    WriteCmd::Barrier { reply } => {
                        let _ = reply.send(Err(error));
                    }
                    WriteCmd::Save {
                        reply: Some(reply), ..
                    } => {
                        let _ = reply.send(Err(error));
                    }
                    WriteCmd::CreateNote { reply, .. }
                    | WriteCmd::DeleteNote { reply, .. }
                    | WriteCmd::UpdateMeta { reply, .. } => {
                        let _ = reply.send(Err(error));
                    }
                    WriteCmd::CreateNoteFromClip { reply, .. } => {
                        let _ = reply.send(Err(error));
                    }
                    WriteCmd::ReplaceNoteFromClip { reply, .. } => {
                        let _ = reply.send(Err(error));
                    }
                    _ => {}
                }
                continue;
            }
            match cmd {
                WriteCmd::Append {
                    note_id,
                    batch,
                    next_block_id,
                } => {
                    if let Err(e) = self.journal.append(&note_id, &batch, next_block_id) {
                        self.record_error(format!("写入 journal 失败：{e}"));
                    }
                }
                WriteCmd::Save {
                    note_id,
                    path,
                    fm,
                    blocks,
                    force,
                    reply,
                } => {
                    let async_save = reply.is_none();
                    let result = self.save(&note_id, &path, &fm, &blocks, force);
                    match &result {
                        Ok(()) if async_save => {
                            self.push_event(BackendEvent::Saved {
                                note_id: note_id.clone(),
                                path: path.clone(),
                            });
                        }
                        Err(e) if async_save => {
                            self.record_error(e.clone());
                            self.push_event(BackendEvent::SaveFailed {
                                note_id: note_id.clone(),
                                path: path.clone(),
                                error: e.clone(),
                            });
                        }
                        _ => {}
                    }
                    if let Some(reply) = reply {
                        let _ = reply.send(result);
                    }
                }
                WriteCmd::Discard { note_id, reply } => {
                    let result = self
                        .journal
                        .clear(&note_id)
                        .map_err(|e| format!("丢弃 journal 失败：{e}"));
                    if let Some(reply) = reply {
                        let _ = reply.send(result);
                    }
                }
                WriteCmd::CreateNote {
                    meta,
                    notebook,
                    reply,
                } => {
                    let result = self.create_note(meta, notebook);
                    let _ = reply.send(result);
                }
                WriteCmd::DeleteNote { note_id, reply } => {
                    let result = self.delete_note(&note_id);
                    let _ = reply.send(result);
                }
                WriteCmd::UpdateMeta {
                    note_id,
                    key,
                    value,
                    reply,
                } => {
                    let result = self.update_meta(&note_id, &key, value);
                    let _ = reply.send(result);
                }
                WriteCmd::CreateNoteFromClip {
                    notebook,
                    frontmatter,
                    blocks,
                    reply,
                } => {
                    let result = self.create_note_from_clip(notebook, frontmatter, blocks);
                    let _ = reply.send(result);
                }
                WriteCmd::ReplaceNoteFromClip {
                    note_id,
                    frontmatter,
                    blocks,
                    reply,
                } => {
                    let result = self.replace_note_from_clip(&note_id, frontmatter, blocks);
                    let _ = reply.send(result);
                }
                WriteCmd::Barrier { reply } => {
                    let sync = self
                        .journal
                        .sync_all()
                        .map_err(|e| format!("同步 journal 失败：{e}"));
                    let result = sync.and_then(|()| {
                        if let Some(e) = self.last_error.take() {
                            Err(e)
                        } else {
                            Ok(())
                        }
                    });
                    let _ = reply.send(result);
                }
                WriteCmd::Shutdown => {
                    let _ = self.journal.sync_all();
                    break;
                }
            }
        }
        let _ = self.journal.sync_all();
    }

    fn record_error(&mut self, error: String) {
        self.last_error = Some(error);
    }

    fn push_event(&self, event: BackendEvent) {
        self.events.lock().expect("events 锁可用").push(event);
        self.wake();
    }

    fn wake(&self) {
        if let Ok(w) = self.waker.lock()
            && let Some(f) = w.as_ref()
        {
            f();
        }
    }

    fn create_note(&mut self, meta: Frontmatter, notebook: Option<String>) -> Result<(), String> {
        crate::backend::create_note_with_meta_in(
            &self.vault,
            &self.index,
            &self.watcher,
            &self.known_hashes,
            meta,
            notebook.as_deref(),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    fn create_note_from_clip(
        &mut self,
        notebook: Option<String>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<NoteId, String> {
        let note_id = frontmatter.id.clone();
        let result = crate::backend::create_note_with_blocks_in(
            &self.vault,
            &self.index,
            &self.watcher,
            &self.known_hashes,
            frontmatter,
            blocks,
            notebook.as_deref(),
        );
        match result {
            Ok((_path, document, _alloc)) => {
                info!(
                    note_id = %document.meta.id,
                    notebook = notebook.as_deref().unwrap_or(""),
                    "karst-app: clip note created"
                );
                Ok(document.meta.id)
            }
            Err(err) => {
                warn!(note_id = %note_id, error = %err, "karst-app: clip note create failed");
                Err(err.to_string())
            }
        }
    }

    fn replace_note_from_clip(
        &mut self,
        note_id: &NoteId,
        frontmatter: Frontmatter,
        mut blocks: Vec<Block>,
    ) -> Result<bool, String> {
        let path = self.note_path_for_id(note_id)?;
        let old_hash =
            karst_core::fnv1a64(&std::fs::read(&path).map_err(|e| format!("读取笔记失败：{e}"))?);
        let (old_doc, _old_alloc) =
            crate::backend::load_note(&self.vault, &self.index, &self.known_hashes, &path)
                .map_err(|e| format!("读取笔记失败：{e}"))?;
        let old_fm = old_doc.meta;
        let old_blocks = old_doc.blocks;
        if !self
            .vault
            .journal_is_empty(note_id)
            .map_err(|e| format!("读取 journal 失败：{e}"))?
        {
            info!(note_id = %note_id, "karst-app: clip update rejected: unsaved journal edits");
            return Err(CLIP_CONFLICT_ERROR.to_owned());
        }
        if blocks.is_empty() {
            blocks.push(Block {
                id: BlockId(0),
                kind: BlockKind::Paragraph,
                text: String::new(),
            });
        }
        let mut new_fm = frontmatter;
        new_fm.id = old_fm.id.clone();
        new_fm.created = old_fm.created;
        new_fm.extra = old_fm.extra.clone();
        let same_meta = old_fm.title == new_fm.title
            && old_fm.tags == new_fm.tags
            && old_fm.source_url == new_fm.source_url;
        let same_blocks = old_blocks.len() == blocks.len()
            && old_blocks
                .iter()
                .zip(blocks.iter())
                .all(|(old, new)| content_hash(old) == content_hash(new));
        if same_meta && same_blocks {
            debug!(note_id = %note_id, "karst-app: clip update no-op");
            return Ok(false);
        }
        let new_blocks = {
            let mut db = self.index.lock().expect("index 锁可用");
            crate::backend::restore_blocks_with_index(&mut db, note_id, &old_blocks, &blocks)
                .map_err(|e| format!("分配 BlockId 失败：{e}"))?
        };
        new_fm.updated = now_utc();
        let hash = self
            .vault
            .write_note(&path, &new_fm, &new_blocks)
            .map_err(|e| {
                warn!(note_id = %note_id, error = %e, "karst-app: clip update write failed");
                format!("写入笔记失败：{e}")
            })?;
        let apply_result = (|| -> Result<(), String> {
            self.watcher.register_recent_write(&path, hash);
            self.known_hashes
                .lock()
                .expect("known_hashes 锁可用")
                .insert(note_id.clone(), hash);
            let parsed = ParsedNote {
                frontmatter: new_fm.clone(),
                blocks: new_blocks.clone(),
            };
            let journal_hash = self
                .vault
                .journal_fingerprint(note_id)
                .map_err(|e| format!("计算 journal 指纹失败：{e}"))?;
            let saved_journal_seq = self
                .vault
                .journal_state_read(note_id)
                .map_err(|e| format!("读取 journal state 失败：{e}"))?
                .map(|state| state.saved_journal_seq)
                .unwrap_or(0);
            let next_block_id = {
                let mut db = self.index.lock().expect("index 锁可用");
                db.upsert_from_parsed(note_id, &path, &parsed, hash)
                    .map_err(|e| format!("更新索引失败：{e}"))?;
                db.next_block_id()
                    .map_err(|e| format!("读取 BlockId 高水位失败：{e}"))?
            };
            let state = JournalState {
                saved_md_hash: hash,
                saved_journal_seq,
                saved_journal_hash: journal_hash,
                block_ids: new_blocks.iter().map(|block| block.id.0).collect(),
                next_block_id: Some(next_block_id),
            };
            self.vault
                .journal_state_write(note_id, &state)
                .map_err(|e| format!("写入 journal state 失败：{e}"))?;
            self.vault
                .journal_clear(note_id)
                .map_err(|e| format!("清理 journal 失败：{e}"))?;
            Ok(())
        })();
        if let Err(err) = apply_result {
            // 尽力恢复旧文件/索引/已知哈希，避免“失败但磁盘已变”。
            let _ = self.vault.write_note(&path, &old_fm, &old_blocks);
            self.watcher.register_recent_write(&path, old_hash);
            self.known_hashes
                .lock()
                .expect("known_hashes 锁可用")
                .insert(note_id.clone(), old_hash);
            if let Ok(mut db) = self.index.lock() {
                let old_parsed = ParsedNote {
                    frontmatter: old_fm.clone(),
                    blocks: old_blocks.clone(),
                };
                let _ = db.upsert_from_parsed(note_id, &path, &old_parsed, old_hash);
            }
            warn!(note_id = %note_id, error = %err, "karst-app: clip update failed; restored old note");
            return Err(err);
        }
        info!(note_id = %note_id, changed = true, "karst-app: clip note updated");
        Ok(true)
    }

    fn note_path_for_id(&self, note_id: &NoteId) -> Result<PathBuf, String> {
        let notes = self
            .vault
            .list_notes()
            .map_err(|e| format!("读取笔记列表失败：{e}"))?;
        notes
            .into_iter()
            .find(|note| &note.id == note_id)
            .map(|note| note.path)
            .ok_or_else(|| format!("找不到笔记：{note_id}"))
    }

    fn delete_note(&mut self, note_id: &NoteId) -> Result<(), String> {
        let path = self.note_path_for_id(note_id)?;
        let (fm, blocks) = self
            .vault
            .read_note(&path)
            .map_err(|e| format!("读取待删除笔记失败：{e}"))?;
        let trash_dir = self.vault.trash_dir();
        std::fs::create_dir_all(&trash_dir).map_err(|e| format!("创建垃圾箱目录失败：{e}"))?;
        let stamp = karst_core::now_utc().timestamp_millis();
        let mut counter = 0u32;
        let target = loop {
            let name = if counter == 0 {
                format!("{}-{stamp}.md", note_id.as_str())
            } else {
                format!("{}-{stamp}-{counter}.md", note_id.as_str())
            };
            let candidate = trash_dir.join(name);
            if !candidate.exists() {
                break candidate;
            }
            counter += 1;
        };
        // 先原子写 trash 副本；失败时原文件保留。
        self.vault
            .write_note(&target, &fm, &blocks)
            .map_err(|e| format!("写入垃圾箱副本失败：{e}"))?;
        std::fs::remove_file(&path).map_err(|e| format!("删除原笔记失败：{e}"))?;
        self.vault.clear_tag_cache_for_path(&path);
        {
            let mut db = self.index.lock().expect("index 锁可用");
            db.remove_note(note_id)
                .map_err(|e| format!("移除索引失败：{e}"))?;
        }
        self.known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .remove(note_id);
        let _ = self.journal.clear(note_id);
        let _ = self.vault.journal_clear(note_id);
        let _ = self.vault.journal_state_clear(note_id);
        Ok(())
    }

    fn update_meta(
        &mut self,
        note_id: &NoteId,
        key: &str,
        value: karst_core::serde_json::Value,
    ) -> Result<(), String> {
        let path = self.note_path_for_id(note_id)?;
        let (document, block_ids) =
            crate::backend::load_note(&self.vault, &self.index, &self.known_hashes, &path)
                .map_err(|e| e.to_string())?;
        let mut handler = karst_editor::DocHandler::new(document, block_ids);
        handler
            .apply(&Command::SetMeta {
                key: key.to_owned(),
                value,
            })
            .map_err(|e| format!("更新属性失败：{e}"))?;
        let document = handler.document().clone();
        let hash = self
            .vault
            .write_note(&path, &document.meta, &document.blocks)
            .map_err(|e| format!("写入笔记失败：{e}"))?;
        self.watcher.register_recent_write(&path, hash);
        self.known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .insert(note_id.clone(), hash);
        let parsed = ParsedNote {
            frontmatter: document.meta.clone(),
            blocks: document.blocks.clone(),
        };
        {
            let mut db = self.index.lock().expect("index 锁可用");
            db.upsert_from_parsed(note_id, &path, &parsed, hash)
                .map_err(|e| format!("更新索引失败：{e}"))?;
        }
        Ok(())
    }

    fn save(
        &mut self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
        force: bool,
    ) -> Result<(), String> {
        if let Some((ord, _)) = blocks.iter().enumerate().find(|(_, block)| block.id.0 == 0) {
            return Err(format!("拒绝保存无效 BlockId(0)（ord {ord}）"));
        }
        // 外部修改检测：以写线程处理该命令时的最新已知哈希为准，避免排队中的
        // 多个保存命令各自携带旧期望哈希而误判为外部修改。
        if !force && path.is_file() {
            let expected = self
                .known_hashes
                .lock()
                .expect("known_hashes 锁可用")
                .get(note_id)
                .copied();
            if let Some(expected) = expected {
                let bytes = std::fs::read(path).map_err(|e| format!("读取外部版本失败：{e}"))?;
                let current = fnv1a64(&bytes);
                if current != expected {
                    self.push_event(BackendEvent::Conflict {
                        note: note_id.clone(),
                        reason: "文件已被外部修改，保存已取消".to_owned(),
                    });
                    return Err("文件已被外部修改，保存已取消".to_owned());
                }
            }
        }

        // 先把缓冲中的 journal 落稳，再读取保存前状态。
        self.journal
            .sync_note(note_id)
            .map_err(|e| format!("同步 journal 失败：{e}"))?;
        let journal_entries = self
            .vault
            .journal_read(note_id)
            .map_err(|e| format!("读取 journal 失败：{e}"))?;
        let last_journal_next = journal_entries.last().and_then(|entry| entry.next_block_id);
        let last_journal_seq = journal_entries.last().map(|entry| entry.seq).unwrap_or(0);
        let previous_saved_seq = self
            .vault
            .journal_state_read(note_id)
            .map_err(|e| format!("读取 journal state 失败：{e}"))?
            .map(|state| state.saved_journal_seq)
            .unwrap_or(0);
        let saved_journal_seq = last_journal_seq.max(previous_saved_seq);
        let journal_hash = self
            .vault
            .journal_fingerprint(note_id)
            .map_err(|e| format!("计算 journal 指纹失败：{e}"))?;

        let hash = self
            .vault
            .write_note(path, fm, blocks)
            .map_err(|e| format!("写入笔记失败：{e}"))?;
        self.watcher.register_recent_write(path, hash);
        // md 写入成功后立即更新已知哈希：即使后续 state/index 步骤失败，重试保存时
        // 也不会把刚写入的自身版本误判为外部修改。
        self.known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .insert(note_id.clone(), hash);

        let next_block_id = {
            let db = self.index.lock().expect("index 锁可用");
            let index_next = db
                .next_block_id()
                .map_err(|e| format!("读取 BlockId 高水位失败：{e}"))?;
            let max_block = blocks.iter().map(|block| block.id.0).max().unwrap_or(0);
            index_next
                .max(max_block.saturating_add(1))
                .max(last_journal_next.unwrap_or(1))
        };
        let state = JournalState {
            saved_md_hash: hash,
            saved_journal_seq,
            saved_journal_hash: journal_hash,
            block_ids: blocks.iter().map(|block| block.id.0).collect(),
            next_block_id: Some(next_block_id),
        };
        self.vault
            .journal_state_write(note_id, &state)
            .map_err(|e| format!("写入 journal state 失败：{e}"))?;
        self.journal
            .clear(note_id)
            .map_err(|e| format!("清理 journal 失败：{e}"))?;

        {
            let mut db = self.index.lock().expect("index 锁可用");
            let parsed = ParsedNote {
                frontmatter: fm.clone(),
                blocks: blocks.to_vec(),
            };
            db.upsert_from_parsed(note_id, path, &parsed, hash)
                .map_err(|e| format!("更新索引失败：{e}"))?;
        }
        Ok(())
    }
}
