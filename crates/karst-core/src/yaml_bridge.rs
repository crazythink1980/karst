//! YAML 桥接模块：`yaml_serde` 只在本文件出现，其他模块不感知具体 YAML crate。
//!
//! 对外只暴露两个函数：
//! - `from_str`：YAML 文本 → `Frontmatter`
//! - `to_string`：`Frontmatter` → YAML 文本
//!
//! 输入/输出**不包含** frontmatter 两侧的 `---` 分隔线（那属于 `karst-vault`
//! 的文件格式层）。

use crate::error::KarstError;
use crate::frontmatter::Frontmatter;

/// 解析 frontmatter YAML 文本（不含两侧 `---`）。
pub fn from_str(s: &str) -> Result<Frontmatter, KarstError> {
    yaml_serde::from_str::<Frontmatter>(s).map_err(|e| KarstError::Frontmatter {
        reason: e.to_string(),
    })
}

/// 把 frontmatter 序列化为 YAML 文本（不含两侧 `---`）。
pub fn to_string(fm: &Frontmatter) -> Result<String, KarstError> {
    yaml_serde::to_string(fm).map_err(|e| KarstError::Frontmatter {
        reason: e.to_string(),
    })
}

#[cfg(test)]
#[path = "yaml_bridge_tests.rs"]
mod tests;
