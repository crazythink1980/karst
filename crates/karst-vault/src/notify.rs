//! `VaultWatcher`：notify 外部变更监听（M2，DESIGN.md §10.5）。
//!
//! **不依赖 tokio**：`on_event` 是回调（`Fn(FileEvent) + Send + 'static`），
//! `karst-app` 传入"发送到 tokio channel"的闭包；`karst-vault` 只依赖 `notify`。
//!
//! 去重（自身写入）：`register_recent_write(path, hash)` 在 `atomic_write` 之后由调用方
//! 登记，同一路径保留多个 hash；watcher 回调里读磁盘字节算 `fnv1a64`，与任一登记的 hash
//! 匹配且在 TTL 内 → 丢弃事件。消费任务还会用 `is_recent_write` 做第二次判定。
//! `Remove`（文件已删）跳过 hash 比较。
//!
//! 过滤规则：只关心 `notes/` 下的 `.md`；忽略 `.` 开头的临时文件（`.*.tmp-*`）；
//! `Modify(Metadata)` 忽略；`Any`/`Other` 忽略。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use karst_core::fnv1a64;
use notify::Watcher;
use notify::event::ModifyKind;
use tracing::debug;

use crate::{Vault, VaultError};

/// 登记条目的存活时间：超过后视为过期（可能漏掉自身写入的去重，可接受）。
pub const RECENT_WRITE_TTL: Duration = Duration::from_secs(3);

/// notify 事件翻译后的文件事件（`karst-app` 消费）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileEvent {
    Created(PathBuf),
    Changed(PathBuf),
    Removed(PathBuf),
}

/// 自身写入登记表：`路径 → [(内容哈希, 登记时刻)]`，同一路径可保留多次保存。
pub(crate) type RecentWrites = Arc<Mutex<HashMap<PathBuf, Vec<(u64, Instant)>>>>;

fn prune_recent_writes(rw: &mut HashMap<PathBuf, Vec<(u64, Instant)>>, now: Instant) {
    rw.retain(|_, entries| {
        entries.retain(|(_, t)| now.duration_since(*t) < RECENT_WRITE_TTL);
        !entries.is_empty()
    });
}

/// Vault 文件监听器。
pub struct VaultWatcher {
    _watcher: notify::RecommendedWatcher,
    recent_writes: RecentWrites,
}

impl VaultWatcher {
    /// 创建 watcher 并开始监听 `<vault>/notes/`（递归，支持笔记本子目录）。
    ///
    /// `on_event` 在 notify 的内部 OS 线程上被调用——回调里不要做重活/直接碰 UI；
    /// `karst-app` 应只做"发到 tokio channel"。
    pub fn new<F: Fn(FileEvent) + Send + 'static>(
        vault: &Vault,
        on_event: F,
    ) -> Result<Self, VaultError> {
        let recent_writes: RecentWrites = Arc::new(Mutex::new(HashMap::new()));
        let rw = recent_writes.clone();
        let notes_dir = vault.notes_dir();
        let notes_dir_for_cb = notes_dir.clone();

        let mut watcher =
            notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
                let Ok(event) = res else { return };
                if let Some(ev) = translate_event(&event, &rw, &notes_dir_for_cb) {
                    on_event(ev);
                }
            })
            .map_err(crate::error::VaultError::Notify)?;

        watcher
            .watch(&notes_dir, notify::RecursiveMode::Recursive)
            .map_err(crate::error::VaultError::Notify)?;

        Ok(Self {
            _watcher: watcher,
            recent_writes,
        })
    }

    /// 登记自身写入（在 `Vault::write_note` 成功后调用），供回调去重。
    pub fn register_recent_write(&self, path: &Path, content_hash: u64) {
        let now = Instant::now();
        let mut rw = self.recent_writes.lock().expect("recent_writes 锁可用");
        prune_recent_writes(&mut rw, now);
        let entries = rw.entry(path.to_path_buf()).or_default();
        if let Some(existing) = entries.iter_mut().find(|(hash, _)| *hash == content_hash) {
            existing.1 = now;
        } else {
            entries.push((content_hash, now));
        }
    }

    /// 消费任务二次判定：当前文件内容是否仍在最近自身写入登记中。
    pub fn is_recent_write(&self, path: &Path, content_hash: u64) -> bool {
        let now = Instant::now();
        let mut rw = self.recent_writes.lock().expect("recent_writes 锁可用");
        prune_recent_writes(&mut rw, now);
        rw.get(path)
            .is_some_and(|entries| entries.iter().any(|(hash, _)| *hash == content_hash))
    }
}

/// 过滤 + 去重 + 事件类型映射；不需要发事件时返回 `None`。
pub(crate) fn translate_event(
    event: &notify::Event,
    recent_writes: &RecentWrites,
    notes_dir: &Path,
) -> Option<FileEvent> {
    // 1) 只取第一个路径（M2 简化）
    let path = event.paths.first()?;

    // 2) 路径过滤：与 list_notes 共用同一规则（扁平两层、忽略隐藏组件/临时文件）。
    if !crate::vault::is_valid_note_path(notes_dir, path) {
        debug!(path = %path.display(), "karst-vault: notify 丢弃非笔记路径");
        return None;
    }

    // 3) 先做 EventKind 过滤，再做自身写入去重。
    //
    // inotify 默认监听 OPEN/CLOSE_NOWRITE 等访问事件；如果先读文件算 hash，读取本身
    // 又会触发 Access 事件，形成“读文件 → Access → 再读文件”的自激循环（notify 线程
    // 100% CPU）。Access/元数据/未知事件必须在任何文件读取之前返回 None。
    let is_change = match &event.kind {
        notify::EventKind::Create(_) => true,
        notify::EventKind::Modify(ModifyKind::Metadata(_)) => {
            debug!(path = %path.display(), "karst-vault: notify 丢弃 metadata 事件");
            return None;
        }
        notify::EventKind::Modify(_) => true,
        notify::EventKind::Remove(_) => false,
        // Access / Any / Other：非变更或不确定的事件不发
        notify::EventKind::Access(_) | notify::EventKind::Any | notify::EventKind::Other => {
            debug!(kind = ?event.kind, path = %path.display(), "karst-vault: notify 丢弃非变更事件");
            return None;
        }
    };

    // 4) 自身写入去重：仅变更事件需要读字节算 hash，与登记匹配且在 TTL 内 → 丢弃
    if is_change && path.is_file() {
        let now = Instant::now();
        if let Ok(bytes) = std::fs::read(path) {
            let hash = fnv1a64(&bytes);
            let mut rw = recent_writes.lock().expect("recent_writes 锁可用");
            prune_recent_writes(&mut rw, now);
            if rw
                .get(path)
                .is_some_and(|entries| entries.iter().any(|(saved, _)| *saved == hash))
            {
                debug!(path = %path.display(), "karst-vault: notify 自身写入去重命中");
                return None;
            }
        }
    }

    // 5) 映射为后端消费的文件事件
    match &event.kind {
        notify::EventKind::Create(_) => Some(FileEvent::Created(path.clone())),
        notify::EventKind::Modify(_) => Some(FileEvent::Changed(path.clone())),
        notify::EventKind::Remove(_) => Some(FileEvent::Removed(path.clone())),
        _ => None,
    }
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
