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
use std::sync::{Arc, Mutex};

use karst_core::NoteId;
use karst_index::IndexDb;
use karst_ui::BackendEvent;
use karst_ui::backend::Waker;
use karst_vault::{FileEvent, Vault, VaultWatcher};

use crate::error::AppError;
use crate::events::consume_file_events;
use crate::gate::StartupGate;
use crate::startup;
use crate::writer::WriterHandle;

/// 应用层后端：拥有 `Vault`、`IndexDb`、`VaultWatcher` 与 tokio runtime。
pub struct App {
    pub(crate) vault: Vault,
    pub(crate) index: Arc<Mutex<IndexDb>>,
    pub(crate) events: Arc<Mutex<Vec<BackendEvent>>>,
    /// 保持 runtime 存活（Drop 时 tokio 取消异步任务——M2 接受，任务都很短）
    pub(crate) _rt: tokio::runtime::Runtime,
    pub(crate) rt_handle: tokio::runtime::Handle,
    /// notify watcher（`register_recent_write` 供 `save_note_now` 去重登记）
    pub(crate) watcher: Arc<VaultWatcher>,
    /// Waker（`Shell::run` 注入；后台任务完成后唤醒 UI）
    pub(crate) waker: Arc<Mutex<Option<Waker>>>,
    /// 单写线程：journal/保存/索引写入全部串行化，UI 线程不再直接落盘
    pub(crate) writer: WriterHandle,
    /// 每篇笔记最近一次打开/保存时的磁盘内容哈希，用于后台保存前的外部修改检测
    pub(crate) known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
    /// 后台启动任务完成 gate
    pub(crate) startup: Arc<StartupGate>,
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

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
