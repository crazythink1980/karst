//! 块模型：`BlockKind`、`Block` 与内容哈希（DESIGN.md §7.3、§7.5）。

use serde::{Deserialize, Serialize};

use crate::hash::fnv1a64;
use crate::ids::BlockId;

fn default_list_number() -> u64 {
    1
}

/// 块类型（M2 起 7 类块；新增 `Table` 以保留 Markdown 表格源码）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    /// 段落
    Paragraph,
    /// 标题，级别 1..=6
    Heading(u8),
    /// 列表项；`indent` 为缩进级（0 为顶层）。
    ///
    /// `number` 是该项在原始有序列表中的序号（无序列表为 0）；旧版数据缺少
    /// 该字段时按 1 处理。渲染/序列化按同层连续列表项派生编号，因此编辑后
    /// 序号会重新连续，而首项仍能保留原始起始值（如 0 起或 5 起）。
    ListItem {
        ordered: bool,
        indent: u8,
        #[serde(default = "default_list_number")]
        number: u64,
    },
    /// 代码块；`lang` 为可选语言标记
    CodeBlock { lang: Option<String> },
    /// 引用
    Quote,
    /// 分隔线（`text` 必须为空）
    Divider,
    /// 表格：`text` 保留原始 Markdown 表格源码（含换行，可直接序列化）
    Table,
}

impl BlockKind {
    /// 文本是否允许包含换行符 `\n`（段落/代码块/引用/表格）。
    pub fn allows_newline(&self) -> bool {
        matches!(
            self,
            Self::Paragraph | Self::CodeBlock { .. } | Self::Quote | Self::Table
        )
    }

    /// 是否为承载行内富文本的容器块（段落/标题/列表项/引用）。
    pub fn is_text_container(&self) -> bool {
        matches!(
            self,
            Self::Paragraph | Self::Heading(_) | Self::ListItem { .. } | Self::Quote
        )
    }

    /// 是否为列表项。
    pub fn is_list_item(&self) -> bool {
        matches!(self, Self::ListItem { .. })
    }

    /// 是否为标题。
    pub fn is_heading(&self) -> bool {
        matches!(self, Self::Heading(_))
    }

    /// 标题级别（仅 `Heading` 返回 `Some(level)`）。
    pub fn heading_level(&self) -> Option<u8> {
        match self {
            Self::Heading(level) => Some(*level),
            _ => None,
        }
    }

    /// 是否为表格块。
    pub fn is_table(&self) -> bool {
        matches!(self, Self::Table)
    }

    /// 是否为分隔线。
    pub fn is_divider(&self) -> bool {
        matches!(self, Self::Divider)
    }

    /// 是否始终以源码布局/绘制显示（代码块与分隔线）。
    pub fn is_source_render(&self) -> bool {
        matches!(self, Self::CodeBlock { .. } | Self::Divider)
    }
}

/// 块：ID + 类型 + 文本。
///
/// `text` 保留行内标记源码（如 `**粗体**`），第一版不做行内富文本 run。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub id: BlockId,
    pub kind: BlockKind,
    pub text: String,
}

/// 块类型标签（一字节）：Paragraph=0, Heading=1, ListItem=2, CodeBlock=3, Quote=4, Divider=5, Table=6。
pub fn kind_tag(kind: &BlockKind) -> u8 {
    match kind {
        BlockKind::Paragraph => 0,
        BlockKind::Heading(_) => 1,
        BlockKind::ListItem { .. } => 2,
        BlockKind::CodeBlock { .. } => 3,
        BlockKind::Quote => 4,
        BlockKind::Divider => 5,
        BlockKind::Table => 6,
    }
}

/// 块内容哈希：`fnv1a64(kind 前缀编码 || text 字节)`。
///
/// 为避免不同块类型/参数之间撞哈希，kind 前缀编码如下（按字节顺序拼接）：
///
/// | BlockKind | 前缀字节 |
/// | --- | --- |
/// | `Paragraph` | `[0]` |
/// | `Heading(level)` | `[1, level]` |
/// | `ListItem { ordered, indent, number }` | `[2, ordered as u8 (0/1), indent, number 的 8 字节小端]`（无序列表不写 number） |
/// | `CodeBlock { lang: None }` | `[3, 0]` |
/// | `CodeBlock { lang: Some(l) }` | `[3, 1, l 的 UTF-8 字节..., 0]`（末尾 0 是分隔符，避免 `lang` 与 `text` 拼接歧义） |
/// | `Quote` | `[4]` |
/// | `Divider` | `[5]` |
/// | `Table` | `[6]` |
///
/// 之后直接拼接 `text.as_bytes()`。
pub fn content_hash(block: &Block) -> u64 {
    let mut buf = Vec::with_capacity(8 + block.text.len());
    encode_kind_prefix(&block.kind, &mut buf);
    buf.extend_from_slice(block.text.as_bytes());
    fnv1a64(&buf)
}

fn encode_kind_prefix(kind: &BlockKind, out: &mut Vec<u8>) {
    out.push(kind_tag(kind));
    match kind {
        BlockKind::Paragraph | BlockKind::Quote | BlockKind::Divider | BlockKind::Table => {}
        BlockKind::Heading(level) => out.push(*level),
        BlockKind::ListItem {
            ordered,
            indent,
            number,
        } => {
            out.push(u8::from(*ordered));
            out.push(*indent);
            if *ordered {
                out.extend_from_slice(&number.to_le_bytes());
            }
        }
        BlockKind::CodeBlock { lang } => match lang {
            None => out.push(0),
            Some(l) => {
                out.push(1);
                out.extend_from_slice(l.as_bytes());
                out.push(0);
            }
        },
    }
}

#[cfg(test)]
#[path = "block_tests.rs"]
mod tests;
