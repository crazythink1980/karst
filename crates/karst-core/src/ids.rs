//! ID 类型：`NoteId`（写入 frontmatter 持久化）与 `BlockId`（仅内存 / 索引旁路表）。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::KarstError;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// 笔记 ID：32 位小写十六进制（128 位随机数，形态与 Joplin id 一致）。
///
/// - 反序列化时校验格式（非 32 位小写 hex 会被拒绝）；
/// - 序列化为普通字符串。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteId(pub String);

impl NoteId {
    /// 合法 NoteId 字符串的长度
    pub const LEN: usize = 32;

    /// 生成新的 NoteId：16 字节系统随机数 → 32 位小写 hex。
    ///
    /// 随机源不可用时返回 `Err(KarstError::RandomSource { .. })`，不 panic；
    /// 由调用方决定失败处理。
    pub fn generate() -> Result<Self, KarstError> {
        let mut buf = [0u8; 16];
        getrandom::fill(&mut buf).map_err(|e| KarstError::RandomSource {
            reason: e.to_string(),
        })?;

        let mut s = String::with_capacity(Self::LEN);
        for b in buf {
            s.push(HEX_DIGITS[usize::from(b >> 4)] as char);
            s.push(HEX_DIGITS[usize::from(b & 0x0f)] as char);
        }
        Ok(Self(s))
    }

    /// 解析并校验：必须恰好 32 位，且只含 `0-9a-f`（小写）。
    pub fn parse(s: &str) -> Result<Self, KarstError> {
        let ok = s.len() == Self::LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(KarstError::InvalidNoteId {
                value: s.to_owned(),
            })
        }
    }

    /// 借出内部的 32 位 hex 字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for NoteId {
    type Err = KarstError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for NoteId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for NoteId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        NoteId::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// 块 ID：第一版为 `u64` 单调递增（由 `karst-editor` 的 `BlockIdAllocator` 分配；
/// 持久化在 `.karst/index.db` 的旁路表，不写入 Markdown）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlockId(pub u64);

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
#[path = "ids_tests.rs"]
mod tests;
