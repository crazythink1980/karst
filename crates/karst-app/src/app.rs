//! `App`：`karst_ui::Backend` 的应用层实现（M2 完整版）。
//!
//! M2 职责：
//! - tokio runtime（搜索/notify 消费的异步任务宿主）；
//! - SQLite 索引（`Arc<Mutex<IndexDb>>`；`open_note` 从 index 恢复 BlockId，
//!   `save_note_now` 增量更新索引）；
//! - `VaultWatcher`（notify 外部变更监听；回调 → tokio channel → 200ms 防抖 →
//!   索引更新 → `BackendEvent::NoteChangedExternally`）；
//! - `submit`（搜索/刷新列表的后台任务 + waker 唤醒）；
//! - `set_waker`（`Shell::run` 注入）。
//!
//! `save_note_now` 的顺序（M2）：写 `.md` → 登记去重 → 写 `.state` → 清 journal → 索引更新。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::AppError;
use karst_core::{
    Block, BlockKind, Command, Document, Frontmatter, NoteId, NoteSummary, ParsedNote,
    SessionState, match_block_ids_with_batch_alloc,
};
use karst_editor::BlockIdAllocator;
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{Backend, BackendEvent, ChangeKind, Intent, UiError};
use karst_vault::{FileEvent, JournalState, Vault, VaultWatcher};

use crate::gate::StartupGate;
use crate::startup;
use crate::writer::{WriteCmd, WriterHandle};

/// 应用层后端：拥有 `Vault`、`IndexDb`、`VaultWatcher` 与 tokio runtime。
pub struct App {
    vault: Vault,
    index: Arc<Mutex<IndexDb>>,
    events: Arc<Mutex<Vec<BackendEvent>>>,
    /// 保持 runtime 存活（Drop 时 tokio 取消异步任务——M2 接受，任务都很短）
    _rt: tokio::runtime::Runtime,
    rt_handle: tokio::runtime::Handle,
    /// notify watcher（`register_recent_write` 供 `save_note_now` 去重登记）
    watcher: Arc<VaultWatcher>,
    /// Waker（`Shell::run` 注入；后台任务完成后唤醒 UI）
    waker: Arc<Mutex<Option<Waker>>>,
    /// 单写线程：journal/保存/索引写入全部串行化，UI 线程不再直接落盘
    writer: WriterHandle,
    /// 每篇笔记最近一次打开/保存时的磁盘内容哈希，用于后台保存前的外部修改检测
    known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
    /// 后台启动任务完成 gate
    startup: Arc<StartupGate>,
}

impl App {
    /// 创建应用层：tokio runtime → watcher + 消费任务 + 单写线程 → 后台启动索引准备。
    pub fn new(vault: Vault, index: IndexDb) -> Result<Self, AppError> {
        // 1. tokio runtime（2 worker 足够：搜索 + notify 消费）
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| AppError::Tokio(e.to_string()))?;
        let rt_handle = rt.handle().clone();

        // 2. wrap 共享状态
        let index = Arc::new(Mutex::new(index));
        let events: Arc<Mutex<Vec<BackendEvent>>> = Arc::new(Mutex::new(Vec::new()));
        // 启动索引准备完成（重建/对账在窗口创建前完成）；UI 收到后刷新笔记列表。
        events
            .lock()
            .expect("events 锁可用")
            .push(BackendEvent::IndexReady);
        let waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let known_hashes: Arc<Mutex<HashMap<NoteId, u64>>> = Arc::new(Mutex::new(HashMap::new()));

        // 4. notify watcher → tokio channel
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<FileEvent>();
        let watcher = Arc::new(
            VaultWatcher::new(&vault, move |ev| {
                let _ = tx.send(ev);
            })
            .map_err(AppError::Vault)?,
        );

        // 5. 单写线程：journal / save / discard / barrier
        let startup = Arc::new(StartupGate::new());
        let writer = WriterHandle::spawn(
            vault.clone(),
            index.clone(),
            watcher.clone(),
            events.clone(),
            waker.clone(),
            known_hashes.clone(),
            startup.clone(),
        )
        .map_err(AppError::Writer)?;

        // 6. 后台启动：索引重建/对账 + journal 回放（窗口先显示，读取/写入路径在 gate 上等待）。
        {
            let startup_c = startup.clone();
            let vault_c = vault.clone();
            let index_c = index.clone();
            rt_handle.spawn_blocking(move || {
                let result = (|| -> Result<(), String> {
                    let mut db = index_c.lock().expect("index 锁可用");
                    startup::prepare_index(&vault_c, &mut db)
                        .map_err(|e| format!("索引准备失败：{e}"))?;
                    startup::replay_journals(&vault_c, &mut db)
                        .map_err(|e| format!("journal 回放失败：{e}"))?;
                    Ok(())
                })();
                if let Err(e) = &result {
                    eprintln!("karst-app: {e}");
                }
                startup_c.finish(result);
            });
        }

        // 7. 消费任务：200ms 防抖 + 按路径去重 + 索引更新 + 事件推送 + waker 唤醒
        let index_c = index.clone();
        let events_c = events.clone();
        let waker_c = waker.clone();
        let vault_c = vault.clone();
        let watcher_c = watcher.clone();
        rt_handle.spawn(async move {
            consume_file_events(rx, vault_c, index_c, events_c, waker_c, watcher_c).await;
        });

        Ok(Self {
            vault,
            index,
            events,
            _rt: rt,
            rt_handle,
            watcher,
            waker,
            writer,
            known_hashes,
            startup,
        })
    }

    /// 借出 Vault（测试/诊断用）。
    pub fn vault(&self) -> &Vault {
        &self.vault
    }
}

fn to_ui_error(e: impl std::fmt::Display) -> UiError {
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

/// 无 session 目标时选择或创建第一篇笔记（App 方法与后台 OpenInitialNote 共用）。
fn first_or_create_note_path(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
) -> Result<PathBuf, UiError> {
    let notes = vault.list_notes().map_err(to_ui_error)?;
    if let Some(first) = notes.first() {
        return Ok(first.path.clone());
    }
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
    let hash = vault
        .write_note(&path, &meta, std::slice::from_ref(&block))
        .map_err(to_ui_error)?;
    watcher.register_recent_write(&path, hash);
    known_hashes
        .lock()
        .expect("known_hashes 锁可用")
        .insert(meta.id.clone(), hash);
    let parsed = ParsedNote {
        frontmatter: meta,
        blocks: vec![block],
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
    Ok(path)
}

/// 读取笔记、恢复 BlockId 并把结果写回索引（打开/异步加载共用）。
fn load_note(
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

/// notify 事件消费任务：200ms 防抖 → 按路径去重（同路径保留最后一个）→ 逐个处理 → waker 唤醒。
async fn consume_file_events(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<FileEvent>,
    vault: Vault,
    index: Arc<Mutex<IndexDb>>,
    events: Arc<Mutex<Vec<BackendEvent>>>,
    waker: Arc<Mutex<Option<Waker>>>,
    watcher: Arc<VaultWatcher>,
) {
    while let Some(first) = rx.recv().await {
        // 200ms 防抖：sleep 期间可能收到更多事件
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut batch = vec![first];
        while let Ok(next) = rx.try_recv() {
            batch.push(next);
        }
        // 按路径去重：同路径保留最后一个
        let mut by_path: HashMap<PathBuf, FileEvent> = HashMap::new();
        for ev in batch {
            let path = match &ev {
                FileEvent::Created(p) | FileEvent::Changed(p) | FileEvent::Removed(p) => p.clone(),
            };
            by_path.insert(path, ev);
        }
        for ev in by_path.into_values() {
            process_file_event(ev, &vault, &index, &events, &watcher);
        }
        // 唤醒 UI
        if let Ok(w) = waker.lock()
            && let Some(f) = w.as_ref()
        {
            f();
        }
    }
}

/// 处理单个文件事件：更新索引 + 推 `NoteChangedExternally`（UI 按 §10.5 三态矩阵处理）。
fn process_file_event(
    event: FileEvent,
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    events: &Arc<Mutex<Vec<BackendEvent>>>,
    watcher: &VaultWatcher,
) {
    match event {
        FileEvent::Created(path) | FileEvent::Changed(path) => {
            // 读 .md（一次读盘同时得到解析结果与内容哈希）→ 去重 → 更新索引 → 推事件
            let (fm, raw_blocks, content_hash) = match vault.read_note_with_hash(&path) {
                Ok(note) => note,
                Err(e) => {
                    eprintln!(
                        "karst-app: 忽略无法解析的笔记文件（{}）：{e}",
                        path.display()
                    );
                    return;
                }
            };
            // 消费任务二次判定：watcher 回调可能因登记时序漏判自身写入。
            if watcher.is_recent_write(&path, content_hash) {
                return;
            }
            let mut db = index.lock().expect("index 锁可用");
            let old_blocks = match db.note_old_blocks(&fm.id) {
                Ok(blocks) => blocks,
                Err(e) => {
                    eprintln!("karst-app: 读取旧块失败，跳过索引更新：{e}");
                    return;
                }
            };
            let blocks = match restore_blocks_with_index(&mut db, &fm.id, &old_blocks, &raw_blocks)
            {
                Ok(blocks) => blocks,
                Err(e) => {
                    eprintln!("karst-app: 分配 BlockId 失败，跳过索引更新：{e}");
                    return;
                }
            };
            let parsed = ParsedNote {
                frontmatter: fm.clone(),
                blocks,
            };
            let _ = db.upsert_from_parsed(&fm.id, &path, &parsed, content_hash);
            drop(db);
            events
                .lock()
                .expect("events 锁可用")
                .push(BackendEvent::NoteChangedExternally {
                    note_id: fm.id,
                    path,
                    kind: ChangeKind::Modified,
                });
        }
        FileEvent::Removed(path) => {
            // 删除事件可能在文件被立即重建后才被消费：以当前文件状态为准，
            // 若路径已重新存在，按修改处理而不是误删索引。
            if path.is_file() {
                process_file_event(FileEvent::Changed(path), vault, index, events, watcher);
                return;
            }
            // 以索引中记录的 path → note_id 为准，支持手动重命名后的删除。
            let note_id = {
                let db = index.lock().expect("index 锁可用");
                match db.note_id_by_path(&path) {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("karst-app: 按路径查询 note_id 失败：{e}");
                        None
                    }
                }
            };
            let Some(note_id) = note_id else {
                // 索引尚无该路径（例如文件刚创建即被删）：仍刷新笔记列表。
                let notes = vault.list_notes().unwrap_or_default();
                events
                    .lock()
                    .expect("events 锁可用")
                    .push(BackendEvent::NoteList(notes));
                return;
            };
            {
                let mut db = index.lock().expect("index 锁可用");
                let _ = db.remove_note(&note_id);
            }
            events
                .lock()
                .expect("events 锁可用")
                .push(BackendEvent::NoteChangedExternally {
                    note_id,
                    path,
                    kind: ChangeKind::Removed,
                });
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
