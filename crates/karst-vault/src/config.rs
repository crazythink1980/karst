//! `.karst/config.json` 读写（DESIGN.md §10.7，M6b 实现）。
//!
//! 仅保存 vault 内配置：`clipper`（剪藏服务）与 `ai`（M7 占位），未知字段通过
//! `#[serde(flatten)]` 原样保留；`theme` 的唯一来源是 `session.json`，不在此文件。
//! 写入走 `atomic_write_private`（Unix 0600，临时文件阶段设置权限后再 rename）。

use std::fs;

use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write_private;
use crate::error::{VaultError, io_err};
use crate::vault::Vault;

/// `config.json` 顶层结构。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub clipper: ClipperSettings,
    pub ai: AiSettings,
    /// 未来字段/未知字段原样保留。
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// 剪藏服务配置。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipperSettings {
    /// 起始端口：`None` = 自动协商 41184–41194；`Some(p)` = 从 p 起向上协商到 41194。
    pub port: Option<u16>,
    /// 32 位随机 hex token；为空且 enabled 时启动会生成。
    pub token: String,
    /// 是否启用（启动时自动启动）。
    pub enabled: bool,
}

/// AI 配置（M7b：Ollama / OpenAI 兼容远程；未知字段保留）。
///
/// `provider`: `"off"`（默认）/ `"mock"`（测试演示）/ `"ollama"` / `"remote"`。
/// 远程模式必须由用户在设置页显式选择（opt-in）；API key 明文存于 0600 config.json。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub provider: String,
    pub ollama_host: String,
    pub ollama_model: String,
    pub remote_base_url: String,
    pub remote_model: String,
    pub remote_api_key: String,
    /// 剪藏成功后自动生成排版建议（只生成提案，不自动应用）。
    pub auto_on_clip: bool,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: "off".to_owned(),
            ollama_host: "http://127.0.0.1:11434".to_owned(),
            ollama_model: String::new(),
            remote_base_url: String::new(),
            remote_model: String::new(),
            remote_api_key: String::new(),
            auto_on_clip: true,
            extra: serde_json::Map::new(),
        }
    }
}

impl Vault {
    /// `root/.karst/config.json`
    pub fn config_path(&self) -> std::path::PathBuf {
        self.karst_dir().join("config.json")
    }

    /// 读取配置：
    /// - 文件不存在 → `Ok(None)`；
    /// - JSON 损坏 → 记录 warn 并返回 `Ok(None)`（按默认配置启动）；
    /// - 其它 IO 错误 → `Err`。
    pub fn config_read(&self) -> Result<Option<AppConfig>, VaultError> {
        let path = self.config_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(io_err(&path, err)),
        };
        match serde_json::from_str::<AppConfig>(&text) {
            Ok(config) => Ok(Some(config)),
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "karst-vault: config.json 解析失败，按默认配置处理"
                );
                Ok(None)
            }
        }
    }

    /// 原子写入配置（Unix 0600）。
    pub fn config_write(&self, config: &AppConfig) -> Result<(), VaultError> {
        let dir = self.karst_dir();
        fs::create_dir_all(&dir).map_err(|err| io_err(&dir, err))?;
        let path = self.config_path();
        let bytes = serde_json::to_vec_pretty(config).map_err(|err| VaultError::Json {
            context: "序列化 config.json".to_owned(),
            source: err,
        })?;
        atomic_write_private(&path, &bytes)
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
