//! `App` 对 `karst_ui::Backend` 的实现，以及笔记打开/创建辅助。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use karst_core::{
    Block, BlockId, BlockKind, Command, Document, Frontmatter, NoteId, NoteSummary, NotebookInfo,
    ParsedNote, SessionState, match_block_ids_with_batch_alloc,
};
use karst_editor::BlockIdAllocator;
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{
    AiConfigView, AiControl, AiMode, Annotations, Backend, BackendEvent, Intent, NoteStore, UiError,
};
use karst_vault::{JournalState, Vault, VaultWatcher};

use crate::app::App;
use crate::writer::WriteCmd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CreateFailPoint {
    None,
    AfterFileWrite,
    AfterIndexUpsert,
}

/// 创建指定 frontmatter 的空笔记（M5.5a）；失败回滚文件/index/journal state，不留下半成品。
pub(crate) fn create_note_with_meta_in(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
    meta: Frontmatter,
    notebook: Option<&str>,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    create_note_with_meta_failing_in(
        vault,
        index,
        watcher,
        known_hashes,
        meta,
        notebook,
        CreateFailPoint::None,
    )
}

/// `create_note_with_meta` 的可注入故障版本（测试回滚用）。
#[cfg(test)]
pub(crate) fn create_note_with_meta_failing(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
    meta: Frontmatter,
    fail: CreateFailPoint,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    create_note_with_meta_failing_in(vault, index, watcher, known_hashes, meta, None, fail)
}

/// 可指定笔记本与故障注入的创建实现。
pub(crate) fn create_note_with_meta_failing_in(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
    meta: Frontmatter,
    notebook: Option<&str>,
    fail: CreateFailPoint,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    let block_id = {
        let mut db = index.lock().expect("index 锁可用");
        db.alloc_block_id(&meta.id).map_err(to_ui_error)?
    };
    let block = Block {
        id: block_id,
        kind: BlockKind::Paragraph,
        text: String::new(),
    };
    if let Some(name) = notebook {
        vault.require_notebook(name).map_err(to_ui_error)?;
    }
    let path = vault
        .note_path_in(notebook, &meta.id)
        .map_err(to_ui_error)?;
    let blocks = vec![block];
    let hash = vault
        .write_note(&path, &meta, &blocks)
        .map_err(to_ui_error)?;
    let rollback = || {
        let _ = std::fs::remove_file(&path);
        let _ = vault.journal_state_clear(&meta.id);
        if let Ok(mut db) = index.lock() {
            let _ = db.remove_note(&meta.id);
        }
        known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .remove(&meta.id);
    };
    if fail == CreateFailPoint::AfterFileWrite {
        rollback();
        return Err(UiError::new("注入故障：文件写入后失败"));
    }
    let parsed = ParsedNote {
        frontmatter: meta.clone(),
        blocks: blocks.clone(),
    };
    let journal_hash = match vault.journal_fingerprint(&parsed.frontmatter.id) {
        Ok(hash) => hash,
        Err(e) => {
            rollback();
            return Err(to_ui_error(e));
        }
    };
    let next_block_id = match (|| -> Result<u64, UiError> {
        let mut db = index.lock().expect("index 锁可用");
        db.upsert_from_parsed(&parsed.frontmatter.id, &path, &parsed, hash)
            .map_err(to_ui_error)?;
        db.next_block_id().map_err(to_ui_error)
    })() {
        Ok(next) => next,
        Err(e) => {
            rollback();
            return Err(e);
        }
    };
    if fail == CreateFailPoint::AfterIndexUpsert {
        rollback();
        return Err(UiError::new("注入故障：索引写入后失败"));
    }
    let state = JournalState {
        saved_md_hash: hash,
        saved_journal_seq: 0,
        saved_journal_hash: journal_hash,
        block_ids: parsed.blocks.iter().map(|block| block.id.0).collect(),
        next_block_id: Some(next_block_id),
    };
    if let Err(e) = vault.journal_state_write(&parsed.frontmatter.id, &state) {
        rollback();
        return Err(to_ui_error(e));
    }
    watcher.register_recent_write(&path, hash);
    known_hashes
        .lock()
        .expect("known_hashes 锁可用")
        .insert(meta.id.clone(), hash);
    let document = Document {
        meta,
        blocks: blocks.clone(),
    };
    Ok((path, document, BlockIdAllocator::new(next_block_id)))
}

/// 剪藏新建：用给定 frontmatter + blocks 一次原子创建笔记（分配 BlockId、写盘、索引、journal state）。
///
/// 事务顺序与 `create_note_with_meta_failing_in` 一致；任一步失败回滚文件/索引/journal state/known_hashes。
pub(crate) fn create_note_with_blocks_in(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
    meta: Frontmatter,
    mut blocks: Vec<Block>,
    notebook: Option<&str>,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    let note_id = meta.id.clone();
    if blocks.is_empty() {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: String::new(),
        });
    }
    if let Some(name) = notebook {
        vault.require_notebook(name).map_err(to_ui_error)?;
    }
    let path = vault
        .note_path_in(notebook, &note_id)
        .map_err(to_ui_error)?;
    if path.exists() {
        return Err(UiError::new(format!("笔记文件已存在：{}", path.display())));
    }
    let ids = {
        let mut db = index.lock().expect("index 锁可用");
        db.alloc_block_ids(&note_id, blocks.len())
            .map_err(to_ui_error)?
    };
    for (block, id) in blocks.iter_mut().zip(ids) {
        block.id = id;
    }
    let hash = vault
        .write_note(&path, &meta, &blocks)
        .map_err(to_ui_error)?;
    let rollback = || {
        let _ = std::fs::remove_file(&path);
        let _ = vault.journal_clear(&note_id);
        let _ = vault.journal_state_clear(&note_id);
        if let Ok(mut db) = index.lock() {
            let _ = db.remove_note(&note_id);
        }
        known_hashes
            .lock()
            .expect("known_hashes 锁可用")
            .remove(&note_id);
    };
    let parsed = ParsedNote {
        frontmatter: meta.clone(),
        blocks: blocks.clone(),
    };
    let journal_hash = match vault.journal_fingerprint(&note_id) {
        Ok(hash) => hash,
        Err(e) => {
            rollback();
            return Err(to_ui_error(e));
        }
    };
    let next_block_id = match (|| -> Result<u64, UiError> {
        let mut db = index.lock().expect("index 锁可用");
        db.upsert_from_parsed(&note_id, &path, &parsed, hash)
            .map_err(to_ui_error)?;
        db.next_block_id().map_err(to_ui_error)
    })() {
        Ok(next) => next,
        Err(e) => {
            rollback();
            return Err(e);
        }
    };
    let state = JournalState {
        saved_md_hash: hash,
        saved_journal_seq: 0,
        saved_journal_hash: journal_hash,
        block_ids: parsed.blocks.iter().map(|block| block.id.0).collect(),
        next_block_id: Some(next_block_id),
    };
    if let Err(e) = vault.journal_state_write(&note_id, &state) {
        rollback();
        return Err(to_ui_error(e));
    }
    watcher.register_recent_write(&path, hash);
    known_hashes
        .lock()
        .expect("known_hashes 锁可用")
        .insert(note_id, hash);
    let document = Document {
        meta,
        blocks: blocks.clone(),
    };
    Ok((path, document, BlockIdAllocator::new(next_block_id)))
}

/// 创建一篇默认空 frontmatter 的新笔记；`None` 落在根目录（未分类）。
pub(crate) fn create_empty_note(
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    watcher: &Arc<VaultWatcher>,
    known_hashes: &Arc<Mutex<HashMap<NoteId, u64>>>,
) -> Result<(PathBuf, Document, BlockIdAllocator), UiError> {
    let meta = Frontmatter::new().map_err(to_ui_error)?;
    create_note_with_meta_in(vault, index, watcher, known_hashes, meta, None)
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

impl App {
    fn update_note_meta(
        &self,
        note_id: &NoteId,
        key: &str,
        value: karst_core::serde_json::Value,
    ) -> Result<(), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.writer_client
            .call(
                WriteCmd::UpdateMeta {
                    note_id: note_id.clone(),
                    key: key.to_owned(),
                    value,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .map_err(UiError::new)
    }
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tags {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() || out.iter().any(|existing| existing == tag) {
            continue;
        }
        out.push(tag.to_owned());
    }
    out
}

impl NoteStore for App {
    fn create_new_note(&self) -> Result<(NoteId, PathBuf), UiError> {
        self.create_new_note_in_notebook(None)
    }

    fn create_new_note_in_notebook(
        &self,
        notebook: Option<&str>,
    ) -> Result<(NoteId, PathBuf), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        let meta = Frontmatter::new().map_err(to_ui_error)?;
        let id = meta.id.clone();
        if let Some(name) = notebook {
            self.vault.require_notebook(name).map_err(to_ui_error)?;
        }
        let path = self
            .vault
            .note_path_in(notebook, &id)
            .map_err(to_ui_error)?;
        self.writer_client
            .create_note_in(meta, notebook.map(str::to_owned))
            .map_err(UiError::new)?;
        Ok((id, path))
    }

    fn list_notebooks(&self) -> Result<Vec<NotebookInfo>, UiError> {
        self.vault.list_notebooks().map_err(to_ui_error)
    }

    fn create_notebook(&self, name: &str, icon: &str) -> Result<NotebookInfo, UiError> {
        self.startup.wait().map_err(UiError::new)?;
        self.vault.create_notebook(name, icon).map_err(to_ui_error)
    }

    fn delete_note(&self, note_id: &NoteId) -> Result<(), UiError> {
        self.startup.wait().map_err(UiError::new)?;
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.writer_client
            .call(
                WriteCmd::DeleteNote {
                    note_id: note_id.clone(),
                    reply: reply_tx,
                },
                reply_rx,
            )
            .map_err(UiError::new)
    }

    fn rename_note_title(&self, note_id: &NoteId, new_title: &str) -> Result<(), UiError> {
        self.update_note_meta(
            note_id,
            "title",
            karst_core::serde_json::Value::String(new_title.to_owned()),
        )
    }

    fn reveal_note_in_file_manager(&self, path: &Path) -> Result<(), UiError> {
        let dir = path.parent().unwrap_or(path);
        if !dir.exists() {
            return Err(UiError::new(format!("目录不存在：{}", dir.display())));
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open")
                .arg(dir)
                .spawn()
                .map_err(|e| UiError::new(format!("打开文件管理器失败：{e}")))?;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = dir;
            Err(UiError::new("当前平台暂不支持在文件管理器中显示笔记"))
        }
    }

    fn open_url(&self, url: &str) -> Result<(), UiError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(UiError::new("链接为空"));
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open")
                .arg(url)
                .spawn()
                .map_err(|e| UiError::new(format!("打开链接失败：{e}")))?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd")
                .args(["/C", "start", "", url])
                .spawn()
                .map_err(|e| UiError::new(format!("打开链接失败：{e}")))?;
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open")
                .arg(url)
                .spawn()
                .map_err(|e| UiError::new(format!("打开链接失败：{e}")))?;
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            let _ = url;
            Err(UiError::new("当前平台暂不支持打开链接"))
        }
    }

    fn open_trash_dir(&self) -> Result<(), UiError> {
        let trash_dir = self.vault.trash_dir();
        std::fs::create_dir_all(&trash_dir)
            .map_err(|e| UiError::new(format!("创建垃圾箱目录失败：{e}")))?;
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open")
                .arg(&trash_dir)
                .spawn()
                .map_err(|e| {
                    UiError::new(format!(
                        "打开垃圾箱目录失败（{}）：{e}",
                        trash_dir.display()
                    ))
                })?;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(UiError::new(format!(
                "当前平台不支持自动打开垃圾箱，请手动打开：{}",
                trash_dir.display()
            )))
        }
    }
}

impl Annotations for App {
    fn set_tags(&self, note_id: &NoteId, tags: Vec<String>) -> Result<(), UiError> {
        self.update_note_meta(
            note_id,
            "tags",
            karst_core::serde_json::json!(normalize_tags(tags)),
        )
    }

    fn set_property(
        &self,
        note_id: &NoteId,
        key: &str,
        value: karst_core::serde_json::Value,
    ) -> Result<(), UiError> {
        self.update_note_meta(note_id, key, value)
    }
}

impl AiControl for App {
    fn ai_config(&self) -> Result<AiConfigView, UiError> {
        let config = self
            .vault
            .config_read()
            .map_err(|err| UiError::new(err.to_string()))?
            .unwrap_or_default();
        let ai = config.ai;
        let mode = match ai.provider.trim().to_ascii_lowercase().as_str() {
            "ollama" => AiMode::Ollama,
            "remote" => AiMode::Remote,
            _ => AiMode::Off,
        };
        let ollama_host = if ai.ollama_host.trim().is_empty() {
            "http://127.0.0.1:11434".to_owned()
        } else {
            ai.ollama_host
        };
        Ok(AiConfigView {
            mode,
            ollama_host,
            ollama_model: ai.ollama_model,
            remote_base_url: ai.remote_base_url,
            remote_model: ai.remote_model,
            remote_api_key: ai.remote_api_key,
            auto_on_clip: ai.auto_on_clip,
        })
    }

    fn set_ai_config(&self, view: &AiConfigView) -> Result<(), UiError> {
        if view.mode == AiMode::Ollama && view.ollama_host.trim().is_empty() {
            return Err(UiError::new("Ollama 服务地址不能为空"));
        }
        if view.mode == AiMode::Remote {
            let base = view.remote_base_url.trim();
            if base.is_empty() || view.remote_model.trim().is_empty() {
                return Err(UiError::new("远程 AI 需要填写 Base URL 与模型"));
            }
            if !(base.starts_with("http://") || base.starts_with("https://")) {
                return Err(UiError::new("Base URL 必须以 http:// 或 https:// 开头"));
            }
        }
        let mut config = self
            .vault
            .config_read()
            .map_err(|err| UiError::new(err.to_string()))?
            .unwrap_or_default();
        config.ai.provider = match view.mode {
            AiMode::Off => "off",
            AiMode::Ollama => "ollama",
            AiMode::Remote => "remote",
        }
        .to_owned();
        config.ai.ollama_host = view.ollama_host.trim().to_owned();
        config.ai.ollama_model = view.ollama_model.trim().to_owned();
        config.ai.remote_base_url = view.remote_base_url.trim().to_owned();
        config.ai.remote_model = view.remote_model.trim().to_owned();
        config.ai.remote_api_key = view.remote_api_key.trim().to_owned();
        config.ai.auto_on_clip = view.auto_on_clip;
        self.vault
            .config_write(&config)
            .map_err(|err| UiError::new(err.to_string()))
    }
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
        self.writer_client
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
        let result = self.writer_client.call(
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
        self.writer_client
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
        let result = self.writer_client.call(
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
        self.writer_client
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
        self.writer_client
            .call(WriteCmd::Barrier { reply: reply_tx }, reply_rx)
            .map_err(UiError::new)
    }

    fn vault_root(&self) -> Option<PathBuf> {
        Some(self.vault.root().to_path_buf())
    }

    fn store_attachment(&self, bytes: &[u8], ext: &str) -> Result<PathBuf, UiError> {
        self.vault.store_attachment(bytes, ext).map_err(to_ui_error)
    }

    /// 后台任务：打开笔记 / 搜索 / 刷新列表 / AI 提案（完成时调 Waker 唤醒 UI）。
    fn submit(&self, intent: Intent) {
        let intent = match intent {
            Intent::RequestAiProposal {
                note_id,
                auto,
                snapshot,
            } => {
                let runtime = crate::ai_provider::AiRuntime {
                    vault: self.vault.clone(),
                    index: self.index.clone(),
                    known_hashes: self.known_hashes.clone(),
                    startup: self.startup.clone(),
                    events: self.events.clone(),
                    proposal_seq: self.proposal_seq.clone(),
                };
                let waker = self.waker.clone();
                self.rt_handle.spawn(async move {
                    runtime.handle_request(note_id, auto, snapshot).await;
                    if let Ok(w) = waker.lock()
                        && let Some(f) = w.as_ref()
                    {
                        f();
                    }
                });
                return;
            }
            other => other,
        };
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
                Intent::Search {
                    query,
                    request_id,
                    allowed_note_ids,
                } => {
                    let result = {
                        let db = index.lock().expect("index 锁可用");
                        db.search_with_filter(&query, 50, allowed_note_ids.as_deref())
                            .map_err(|e| e.to_string())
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
                Intent::RequestAiProposal { .. } => {}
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
