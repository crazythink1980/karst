//! Session：`.karst/sessions/<window-id>.json` 的读写（DESIGN.md §6.2、§10.2，M1 版）。
//!
//! 类型 `SessionState` / `WindowSession` 定义在 `karst-core`（M1 起；`karst-ui::Backend`
//! 需要它们而 UI 不依赖 vault），本模块 `pub use` 继续暴露同一类型并提供 `Vault` 的读写方法。
//!
//! M1 简化：`active_note_path` 直接存路径（不用 BlockId 反查）；不包含 `view_mode`（M2 加）。
//! 结构体带 `#[serde(default)]`，缺字段时用默认值，便于后续里程碑字段扩展。

use std::fs;
use std::path::PathBuf;

use crate::atomic::atomic_write;
use crate::error::{VaultError, io_err};
use crate::vault::{Vault, safe_file_stem};

pub use karst_core::{SessionState, WindowSession};

impl Vault {
    /// `root/.karst/sessions/<window-id>.json`
    pub fn session_path(&self, window_id: &str) -> PathBuf {
        self.sessions_dir()
            .join(format!("{}.json", safe_file_stem(window_id)))
    }

    /// 读取 session：
    /// - 文件不存在 → `Ok(None)`；
    /// - JSON 解析失败 → `Ok(None)`（不阻断启动，按默认状态处理；日志接入后记录）；
    /// - 其它 IO 错误 → `Err`。
    pub fn session_read(&self, window_id: &str) -> Result<Option<SessionState>, VaultError> {
        let path = self.session_path(window_id);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_err(&path, e)),
        };
        match serde_json::from_str::<SessionState>(&text) {
            Ok(state) => Ok(Some(state)),
            Err(_) => Ok(None),
        }
    }

    /// 原子写入 session（临时文件 → fsync → rename）。
    pub fn session_write(&self, window_id: &str, state: &SessionState) -> Result<(), VaultError> {
        let dir = self.sessions_dir();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        let path = self.session_path(window_id);
        let text = serde_json::to_vec_pretty(state).map_err(|e| VaultError::Json {
            context: "序列化 session".to_owned(),
            source: e,
        })?;
        atomic_write(&path, &text)
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
