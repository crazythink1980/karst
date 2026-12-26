//! Frontmatter：笔记 frontmatter 的数据模型与默认值（DESIGN.md §7.2）。
//!
//! YAML 文本的解析/序列化在 `yaml_bridge` 模块；本模块只定义数据类型。
//! `updated` 字段由 `CommandHandler` 在内容变更时自动维护，`SetMeta` 拒绝修改
//! `id` 与 `updated`（见 `Command::SetMeta` 文档与 DESIGN.md §7.2）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::KarstError;
use crate::ids::NoteId;

/// `Default` 使用的全零占位 ID（仅占位，不应用于新建真实笔记）。
const PLACEHOLDER_ID: &str = "00000000000000000000000000000000";

/// 笔记 frontmatter（YAML）。
///
/// - 未知字段通过 `#[serde(flatten)]` 保留在 `extra` 中，写回时原样输出；
/// - 已知限制（M0 实测）：`extra` 的 key 固定为 `String`，YAML 的非字符串标量
///   key（如整数 `1`）会被字符串化为 `"1"` 进入 `extra`（原类型丢失）；
///   自定义标签、无法用 JSON 表示的标量则会反序列化失败（见 `yaml_bridge` 单测）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frontmatter {
    /// 笔记身份（32 位小写 hex）
    pub id: NoteId,
    pub title: String,
    /// 创建时间（RFC 3339 文本，chrono `DateTime<Utc>` 默认 serde 格式）
    pub created: DateTime<Utc>,
    /// 最后修改时间；由 `CommandHandler` 自动维护
    pub updated: DateTime<Utc>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    /// 未知 frontmatter 字段（保留原样，避免重写笔记时丢失）
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Frontmatter {
    /// 新建一份空 frontmatter：`id` 由系统随机数生成，时间戳为当前 UTC 时间。
    pub fn new() -> Result<Self, KarstError> {
        let now = Utc::now();
        Ok(Self {
            id: NoteId::generate()?,
            title: String::new(),
            created: now,
            updated: now,
            tags: Vec::new(),
            source_url: None,
            extra: serde_json::Map::new(),
        })
    }
}

/// 当前 UTC 时间（供 `karst-editor` 更新 `Frontmatter.updated` 等使用，
/// 使下游 crate 不必直接依赖 chrono 类型）。
pub fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

/// Unix 毫秒时间戳 → `DateTime<Utc>`；超出 chrono 可表示范围返回 `None`。
///
/// 供 Joplin 剪藏等外部协议（时间字段为 Unix 毫秒）重建 frontmatter 使用，
/// 下游无需直接依赖 chrono。
pub fn datetime_from_unix_millis(ms: i64) -> Option<DateTime<Utc>> {
    chrono::DateTime::from_timestamp_millis(ms).map(|dt| dt.with_timezone(&Utc))
}

/// `DateTime<Utc>` → Unix 毫秒时间戳（截断亚毫秒精度）。
pub fn unix_millis_from_datetime(dt: &DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

/// 解析 RFC 3339 时间文本为 UTC 时间；非法文本返回 `None`。
pub fn parse_rfc3339_utc(s: &str) -> Option<DateTime<Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

/// 把 UTC 时间格式化为 RFC 3339 文本（`+00:00` 形式，可被 `parse_rfc3339_utc` 原样解析）。
pub fn format_rfc3339(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339()
}

impl Default for Frontmatter {
    /// 默认值：`id` 为 32 个 `'0'` 的**占位**（不是随机 ID）；`title` 为空、
    /// `created`/`updated` 为当前 UTC 时间（两者相同）、`tags` 空、`source_url` 为 `None`、
    /// `extra` 为空。
    ///
    /// 真实新建笔记请用 `Frontmatter::new()`（随机 `id`）。
    fn default() -> Self {
        let now = Utc::now();
        Self {
            id: NoteId(PLACEHOLDER_ID.to_owned()),
            title: String::new(),
            created: now,
            updated: now,
            tags: Vec::new(),
            source_url: None,
            extra: serde_json::Map::new(),
        }
    }
}

#[cfg(test)]
#[path = "frontmatter_tests.rs"]
mod tests;
