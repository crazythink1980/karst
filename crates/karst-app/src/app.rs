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
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use karst_core::NoteId;
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{BackendEvent, ClipperControl, ClipperStatus, UiError};
use karst_vault::{AppConfig, FileEvent, Vault, VaultWatcher};

use crate::clip_sink::ClipSinkImpl;
use crate::error::AppError;
use crate::events::consume_file_events;
use crate::gate::StartupGate;
use crate::startup;
use crate::writer::{WriterClient, WriterHandle};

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
    /// 单写线程句柄（持有 join；实际调用经 `writer_client`，避免与 `ClipSinkImpl` 形成 Arc 循环）
    _writer: WriterHandle,
    /// 可克隆的写线程客户端（供 `ClipSinkImpl` 使用，不参与 join/Drop）
    pub(crate) writer_client: WriterClient,
    /// 剪藏 sink（持有共享 vault/index/writer/events/waker，不持有 App）
    pub(crate) clip_sink: Arc<ClipSinkImpl>,
    /// 运行中的剪藏服务句柄（start/stop 时替换）
    pub(crate) clipper_handle: Mutex<Option<karst_clipper::ClipperHandle>>,
    /// UI 面向的剪藏服务状态
    pub(crate) clipper_status: Mutex<ClipperStatus>,
    /// 每篇笔记最近一次打开/保存时的磁盘内容哈希，用于后台保存前的外部修改检测
    pub(crate) known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
    /// 后台启动任务完成 gate
    pub(crate) startup: Arc<StartupGate>,
    /// AI 提案 id 分配器（M7a：仅内存自增）
    pub(crate) proposal_seq: Arc<AtomicU64>,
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

        let writer_client = writer.client();
        let clip_sink = Arc::new(ClipSinkImpl::new(
            vault.clone(),
            index.clone(),
            writer_client.clone(),
            events.clone(),
            waker.clone(),
        ));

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

        let app = Self {
            vault,
            index,
            events,
            _rt: rt,
            rt_handle,
            watcher,
            waker,
            _writer: writer,
            writer_client,
            clip_sink,
            clipper_handle: Mutex::new(None),
            clipper_status: Mutex::new(ClipperStatus::stopped()),
            known_hashes,
            startup,
            proposal_seq: Arc::new(AtomicU64::new(1)),
        };
        app.auto_start_clipper();
        Ok(app)
    }

    /// 测试辅助：共享的剪藏 sink。
    #[cfg(test)]
    pub(crate) fn clip_sink(&self) -> Arc<ClipSinkImpl> {
        self.clip_sink.clone()
    }

    fn read_clipper_config(&self) -> Result<AppConfig, UiError> {
        self.vault
            .config_read()
            .map(|config| config.unwrap_or_default())
            .map_err(|err| UiError::new(err.to_string()))
    }

    fn write_clipper_config(&self, config: &AppConfig) -> Result<(), UiError> {
        self.vault
            .config_write(config)
            .map_err(|err| UiError::new(err.to_string()))
    }

    fn set_clipper_status(&self, status: ClipperStatus) {
        *self.clipper_status.lock().expect("clipper_status 锁可用") = status;
    }

    fn start_clipper_with(&self, port: Option<u16>, token: &str) -> Result<ClipperStatus, UiError> {
        if token.trim().is_empty() {
            return Err(UiError::new("剪藏 token 为空"));
        }
        let mut handle_guard = self.clipper_handle.lock().expect("clipper_handle 锁可用");
        if handle_guard.is_some() {
            return Ok(self
                .clipper_status
                .lock()
                .expect("clipper_status 锁可用")
                .clone());
        }
        let server_config = karst_clipper::ClipperConfig {
            port: port.unwrap_or(karst_clipper::DEFAULT_PORT),
            token: token.to_owned(),
            enabled: true,
        };
        let result = self.rt_handle.block_on(karst_clipper::ClipperServer::start(
            server_config,
            self.clip_sink.clone(),
        ));
        let status = match result {
            Ok(handle) => {
                let actual_port = handle.port;
                *handle_guard = Some(handle);
                ClipperStatus {
                    running: true,
                    port: Some(actual_port),
                    reason: None,
                }
            }
            Err(err) => ClipperStatus::disabled(err.to_string()),
        };
        drop(handle_guard);
        self.set_clipper_status(status.clone());
        Ok(status)
    }

    fn stop_clipper_internal(&self) -> ClipperStatus {
        let handle = self
            .clipper_handle
            .lock()
            .expect("clipper_handle 锁可用")
            .take();
        if let Some(handle) = handle {
            self.rt_handle.block_on(handle.shutdown());
        }
        let status = ClipperStatus::stopped();
        self.set_clipper_status(status.clone());
        status
    }

    fn auto_start_clipper(&self) {
        let config = match self.vault.config_read() {
            Ok(Some(config)) => config,
            Ok(None) => return,
            Err(err) => {
                tracing::warn!(error = %err, "karst-app: 读取 config.json 失败，剪藏服务不自动启动");
                self.set_clipper_status(ClipperStatus::disabled(format!("读取配置失败：{err}")));
                return;
            }
        };
        if !config.clipper.enabled {
            return;
        }
        let mut config = config;
        if config.clipper.token.trim().is_empty() {
            match NoteId::generate() {
                Ok(id) => {
                    config.clipper.token = id.to_string();
                    if let Err(err) = self.write_clipper_config(&config) {
                        self.set_clipper_status(ClipperStatus::disabled(format!(
                            "写入剪藏 token 失败：{err}"
                        )));
                        return;
                    }
                }
                Err(err) => {
                    self.set_clipper_status(ClipperStatus::disabled(format!(
                        "生成剪藏 token 失败：{err}"
                    )));
                    return;
                }
            }
        }
        if let Err(err) = validate_clipper_port(config.clipper.port) {
            self.set_clipper_status(ClipperStatus::disabled(err.to_string()));
            return;
        }
        let _ = self.start_clipper_with(config.clipper.port, &config.clipper.token);
    }
}

fn validate_clipper_port(port: Option<u16>) -> Result<(), UiError> {
    if let Some(port) = port
        && !(karst_clipper::DEFAULT_PORT..=karst_clipper::MAX_PORT).contains(&port)
    {
        return Err(UiError::new(format!(
            "剪藏端口必须在 {}–{} 之间（收到 {port}）",
            karst_clipper::DEFAULT_PORT,
            karst_clipper::MAX_PORT
        )));
    }
    Ok(())
}

impl ClipperControl for App {
    fn start_clipper(&self) -> Result<ClipperStatus, UiError> {
        let mut config = self.read_clipper_config()?;
        if config.clipper.token.trim().is_empty() {
            let token = NoteId::generate()
                .map_err(|err| UiError::new(format!("生成剪藏 token 失败：{err}")))?
                .to_string();
            config.clipper.token = token;
        }
        validate_clipper_port(config.clipper.port)?;
        config.clipper.enabled = true;
        self.write_clipper_config(&config)?;
        self.start_clipper_with(config.clipper.port, &config.clipper.token)
    }

    fn stop_clipper(&self) -> Result<ClipperStatus, UiError> {
        let status = self.stop_clipper_internal();
        let mut config = self.read_clipper_config()?;
        config.clipper.enabled = false;
        self.write_clipper_config(&config)?;
        Ok(status)
    }

    fn clipper_status(&self) -> ClipperStatus {
        self.clipper_status
            .lock()
            .expect("clipper_status 锁可用")
            .clone()
    }

    fn clipper_token(&self) -> Result<String, UiError> {
        Ok(self.read_clipper_config()?.clipper.token)
    }

    fn regenerate_clipper_token(&self) -> Result<String, UiError> {
        let token = NoteId::generate()
            .map_err(|err| UiError::new(format!("生成剪藏 token 失败：{err}")))?
            .to_string();
        let mut config = self.read_clipper_config()?;
        config.clipper.token = token.clone();
        let was_running = self
            .clipper_handle
            .lock()
            .expect("clipper_handle 锁可用")
            .is_some();
        self.write_clipper_config(&config)?;
        if was_running {
            self.stop_clipper_internal();
            let _ = self.start_clipper_with(config.clipper.port, &token)?;
        }
        Ok(token)
    }

    fn set_clipper_port(&self, port: Option<u16>) -> Result<ClipperStatus, UiError> {
        validate_clipper_port(port)?;
        let mut config = self.read_clipper_config()?;
        config.clipper.port = port;
        let was_running = self
            .clipper_handle
            .lock()
            .expect("clipper_handle 锁可用")
            .is_some();
        self.write_clipper_config(&config)?;
        if was_running {
            self.stop_clipper_internal();
            self.start_clipper_with(port, &config.clipper.token)
        } else {
            Ok(self.clipper_status())
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.clipper_handle.lock()
            && let Some(handle) = guard.take()
        {
            drop(handle);
        }
    }
}

impl App {
    /// 借出 Vault（测试/诊断用）。
    pub fn vault(&self) -> &Vault {
        &self.vault
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
