//! 块模型：`BlockKind`、`Block` 与内容哈希（DESIGN.md §7.3、§7.5）。

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::hash::fnv1a64;
use crate::ids::BlockId;

fn default_list_number() -> u64 {
    1
}

/// 引用块类型（GFM alert / Callout；M3a）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl CalloutKind {
    /// 按序列化/展示顺序列出全部核心类型。
    pub const ALL: [Self; 5] = [
        Self::Note,
        Self::Tip,
        Self::Important,
        Self::Warning,
        Self::Caution,
    ];

    /// Markdown 标记中的大写标签（`[!NOTE]` 等）。
    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "NOTE",
            Self::Tip => "TIP",
            Self::Important => "IMPORTANT",
            Self::Warning => "WARNING",
            Self::Caution => "CAUTION",
        }
    }

    /// 从 `[!TYPE]` 的 TYPE 文本解析（大小写不敏感）；不支持的标签返回 `None`。
    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim().to_ascii_uppercase().as_str() {
            "NOTE" => Some(Self::Note),
            "TIP" => Some(Self::Tip),
            "IMPORTANT" => Some(Self::Important),
            "WARNING" => Some(Self::Warning),
            "CAUTION" => Some(Self::Caution),
            _ => None,
        }
    }
}

/// 块类型（M2 起 7 类块；新增 `Table` 以保留 Markdown 表格源码；M3a 扩展任务列表与 Callout）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
    ///
    /// `checked` 为任务列表状态：`None` = 普通列表项，`Some(bool)` = 任务项
    /// （仅无序列表；旧版数据缺省为 `None`）。
    ListItem {
        ordered: bool,
        indent: u8,
        #[serde(default = "default_list_number")]
        number: u64,
        #[serde(default)]
        checked: Option<bool>,
    },
    /// 代码块；`lang` 为可选语言标记
    CodeBlock { lang: Option<String> },
    /// 引用；`callout` 为 `Some` 时渲染为对应类型的 Callout（GFM alert）
    Quote { callout: Option<CalloutKind> },
    /// 分隔线（`text` 必须为空）
    Divider,
    /// 表格：`text` 保留原始 Markdown 表格源码（含换行，可直接序列化）
    Table,
    /// 独立图片块：`url` 为图片地址（本地附件相对路径或远程 URL），`alt` 为替代文本。
    ///
    /// `text` 保留原始 Markdown 图片源码（如 `![alt](attachments/x.png)`），便于源码编辑与往返。
    Image { url: String, alt: String },
    /// 脚注定义（`[^label]: 内容`；M4）：`text` 为定义正文（可多行）。
    FootnoteDef { label: String },
    /// 数学公式块（`$$ ... $$`；M5）：`text` 保留 LaTeX 源码。
    MathBlock,
}

#[derive(Deserialize)]
struct ListItemPayload {
    ordered: bool,
    indent: u8,
    #[serde(default = "default_list_number")]
    number: u64,
    #[serde(default)]
    checked: Option<bool>,
}

#[derive(Deserialize)]
struct CodeBlockPayload {
    #[serde(default)]
    lang: Option<String>,
}

#[derive(Deserialize)]
struct QuotePayload {
    #[serde(default)]
    callout: Option<CalloutKind>,
}

#[derive(Deserialize)]
struct ImagePayload {
    url: String,
    #[serde(default)]
    alt: String,
}

#[derive(Deserialize)]
struct FootnoteDefPayload {
    label: String,
}

impl<'de> Deserialize<'de> for BlockKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct BlockKindVisitor;

        impl<'de> Visitor<'de> for BlockKindVisitor {
            type Value = BlockKind;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("枚举变体字符串或 {variant: payload} 对象")
            }

            fn visit_str<E>(self, value: &str) -> Result<BlockKind, E>
            where
                E: de::Error,
            {
                match value {
                    "Paragraph" => Ok(BlockKind::Paragraph),
                    // 兼容 M2 索引中的旧形式 `"Quote"`（无 callout 字段）。
                    "Quote" => Ok(BlockKind::Quote { callout: None }),
                    "Divider" => Ok(BlockKind::Divider),
                    "Table" => Ok(BlockKind::Table),
                    "MathBlock" => Ok(BlockKind::MathBlock),
                    other => Err(E::custom(format!("未知 BlockKind 变体：{other}"))),
                }
            }

            fn visit_map<A>(self, mut map: A) -> Result<BlockKind, A::Error>
            where
                A: MapAccess<'de>,
            {
                let Some(key) = map.next_key::<String>()? else {
                    return Err(de::Error::custom("BlockKind 对象为空"));
                };
                let value: serde_json::Value = map.next_value()?;
                match key.as_str() {
                    "Heading" => {
                        let level: u8 = serde_json::from_value(value).map_err(de::Error::custom)?;
                        Ok(BlockKind::Heading(level))
                    }
                    "ListItem" => {
                        let payload: ListItemPayload =
                            serde_json::from_value(value).map_err(de::Error::custom)?;
                        Ok(BlockKind::ListItem {
                            ordered: payload.ordered,
                            indent: payload.indent,
                            number: payload.number,
                            checked: payload.checked,
                        })
                    }
                    "CodeBlock" => {
                        let payload: CodeBlockPayload =
                            serde_json::from_value(value).map_err(de::Error::custom)?;
                        Ok(BlockKind::CodeBlock { lang: payload.lang })
                    }
                    "Quote" => {
                        if value.is_null() {
                            Ok(BlockKind::Quote { callout: None })
                        } else {
                            let payload: QuotePayload =
                                serde_json::from_value(value).map_err(de::Error::custom)?;
                            Ok(BlockKind::Quote {
                                callout: payload.callout,
                            })
                        }
                    }
                    "Paragraph" => Ok(BlockKind::Paragraph),
                    "Divider" => Ok(BlockKind::Divider),
                    "Table" => Ok(BlockKind::Table),
                    "Image" => {
                        let payload: ImagePayload =
                            serde_json::from_value(value).map_err(de::Error::custom)?;
                        Ok(BlockKind::Image {
                            url: payload.url,
                            alt: payload.alt,
                        })
                    }
                    "FootnoteDef" => {
                        let payload: FootnoteDefPayload =
                            serde_json::from_value(value).map_err(de::Error::custom)?;
                        Ok(BlockKind::FootnoteDef {
                            label: payload.label,
                        })
                    }
                    "MathBlock" => Ok(BlockKind::MathBlock),
                    other => Err(de::Error::custom(format!("未知 BlockKind 变体：{other}"))),
                }
            }
        }

        deserializer.deserialize_any(BlockKindVisitor)
    }
}

impl BlockKind {
    /// 文本是否允许包含换行符 `\n`（段落/代码块/引用/表格）。
    pub fn allows_newline(&self) -> bool {
        matches!(
            self,
            Self::Paragraph
                | Self::CodeBlock { .. }
                | Self::Quote { .. }
                | Self::Table
                | Self::FootnoteDef { .. }
                | Self::MathBlock
        )
    }

    /// 是否为承载行内富文本的容器块（段落/标题/列表项/引用）。
    pub fn is_text_container(&self) -> bool {
        matches!(
            self,
            Self::Paragraph
                | Self::Heading(_)
                | Self::ListItem { .. }
                | Self::Quote { .. }
                | Self::FootnoteDef { .. }
        )
    }

    /// 是否为列表项。
    pub fn is_list_item(&self) -> bool {
        matches!(self, Self::ListItem { .. })
    }

    /// 是否为任务列表项（`ListItem` 且 `checked = Some(_)`）。
    pub fn is_task_list_item(&self) -> bool {
        matches!(
            self,
            Self::ListItem {
                checked: Some(_),
                ..
            }
        )
    }

    /// 是否为引用/Callout 容器块。
    pub fn is_quote(&self) -> bool {
        matches!(self, Self::Quote { .. })
    }

    /// 若为 Callout，返回其类型。
    pub fn callout_kind(&self) -> Option<CalloutKind> {
        match self {
            Self::Quote { callout } => *callout,
            _ => None,
        }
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

    /// 是否为独立图片块。
    pub fn is_image(&self) -> bool {
        matches!(self, Self::Image { .. })
    }

    /// 是否为脚注定义块。
    pub fn is_footnote_def(&self) -> bool {
        matches!(self, Self::FootnoteDef { .. })
    }

    /// 是否为数学公式块。
    pub fn is_math_block(&self) -> bool {
        matches!(self, Self::MathBlock)
    }

    /// 是否始终以源码布局/绘制显示（代码块、分隔线、图片与数学块）。
    ///
    /// 图片在非当前块时由渲染层按纹理/占位绘制；光标进入后显示原始 Markdown 源码。
    pub fn is_source_render(&self) -> bool {
        matches!(
            self,
            Self::CodeBlock { .. } | Self::Divider | Self::Image { .. } | Self::MathBlock
        )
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

/// 块类型标签（一字节）：Paragraph=0, Heading=1, ListItem=2, CodeBlock=3, Quote=4, Divider=5, Table=6, Image=7, FootnoteDef=8, MathBlock=9。
pub fn kind_tag(kind: &BlockKind) -> u8 {
    match kind {
        BlockKind::Paragraph => 0,
        BlockKind::Heading(_) => 1,
        BlockKind::ListItem { .. } => 2,
        BlockKind::CodeBlock { .. } => 3,
        BlockKind::Quote { .. } => 4,
        BlockKind::Divider => 5,
        BlockKind::Table => 6,
        BlockKind::Image { .. } => 7,
        BlockKind::FootnoteDef { .. } => 8,
        BlockKind::MathBlock => 9,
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
/// | `ListItem { ordered, indent, number, checked }` | `[2, ordered as u8 (0/1), indent, number 的 8 字节小端（仅有序）, checked_tag]`（checked_tag：0=None,1=Some(false),2=Some(true)） |
/// | `CodeBlock { lang: None }` | `[3, 0]` |
/// | `CodeBlock { lang: Some(l) }` | `[3, 1, l 的 UTF-8 字节..., 0]`（末尾 0 是分隔符，避免 `lang` 与 `text` 拼接歧义） |
/// | `Quote { callout }` | `[4, callout_tag]`（0=None, 1..=5 对应 CalloutKind 顺序） |
/// | `Divider` | `[5]` |
/// | `Table` | `[6]` |
/// | `Image { url, alt }` | `[7, url 的 UTF-8 字节..., 0, alt 的 UTF-8 字节..., 0]` |
/// | `FootnoteDef { label }` | `[8, label 的 UTF-8 字节..., 0]` |
/// | `MathBlock` | `[9]` |
///
/// 之后直接拼接 `text.as_bytes()`。
pub fn content_hash(block: &Block) -> u64 {
    let mut buf = Vec::with_capacity(8 + block.text.len());
    encode_kind_prefix(&block.kind, &mut buf);
    buf.extend_from_slice(block.text.as_bytes());
    fnv1a64(&buf)
}

pub(crate) fn encode_kind_prefix(kind: &BlockKind, out: &mut Vec<u8>) {
    out.push(kind_tag(kind));
    match kind {
        BlockKind::Paragraph | BlockKind::Divider | BlockKind::Table => {}
        BlockKind::Heading(level) => out.push(*level),
        BlockKind::ListItem {
            ordered,
            indent,
            number,
            checked,
        } => {
            out.push(u8::from(*ordered));
            out.push(*indent);
            if *ordered {
                out.extend_from_slice(&number.to_le_bytes());
            }
            out.push(match checked {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            });
        }
        BlockKind::Quote { callout } => {
            let tag = match callout {
                None => 0,
                Some(CalloutKind::Note) => 1,
                Some(CalloutKind::Tip) => 2,
                Some(CalloutKind::Important) => 3,
                Some(CalloutKind::Warning) => 4,
                Some(CalloutKind::Caution) => 5,
            };
            out.push(tag);
        }
        BlockKind::CodeBlock { lang } => match lang {
            None => out.push(0),
            Some(l) => {
                out.push(1);
                out.extend_from_slice(l.as_bytes());
                out.push(0);
            }
        },
        BlockKind::Image { url, alt } => {
            out.extend_from_slice(url.as_bytes());
            out.push(0);
            out.extend_from_slice(alt.as_bytes());
            out.push(0);
        }
        BlockKind::FootnoteDef { label } => {
            out.extend_from_slice(label.as_bytes());
            out.push(0);
        }
        BlockKind::MathBlock => {}
    }
}

#[cfg(test)]
#[path = "block_tests.rs"]
mod tests;
