//! 行内 run 模型与解析辅助。

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};

/// 行内样式位标志。
///
/// 使用位标志而非不断增加的布尔字段，后续新增高亮、上标/下标等样式只需加一个标志。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InlineStyle(u16);

impl InlineStyle {
    pub const BOLD: Self = Self(1 << 0);
    pub const ITALIC: Self = Self(1 << 1);
    pub const STRIKE: Self = Self(1 << 2);
    pub const CODE: Self = Self(1 << 3);
    pub const LINK: Self = Self(1 << 4);
    pub const HIGHLIGHT: Self = Self(1 << 5);
    pub const SUPERSCRIPT: Self = Self(1 << 6);
    pub const SUBSCRIPT: Self = Self(1 << 7);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn bits(self) -> u16 {
        self.0
    }
}

/// 行内 run 的语义类型（与样式位标志正交）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InlineRunKind {
    #[default]
    Text,
    /// 任务列表标记（`☐` / `☑`）。
    TaskListMarker(bool),
    /// 渲染层插入的灰色揭示标记（非文档内容）。
    RevealMarker,
    /// 行内公式（未来扩展）。
    Math,
    /// Wikilink（未来扩展）。
    WikiLink,
    /// 脚注引用（未来扩展）。
    FootnoteRef,
    /// 图片（`![alt](url)`；M3b）。
    Image,
    /// 注释（`%%...%%` / `<!--...-->`；源码保留，渲染层按活动状态隐藏或灰色显示）。
    Comment,
    /// 行内标签（`#tag` / `#父/子`）。
    Tag,
}

/// 行内图片的 URL 与替代文本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineImage {
    pub url: String,
    pub alt: String,
}

/// 单个标记 token 的源码范围与显示文本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerSpan {
    pub text: String,
    pub source_start: usize,
    pub source_end: usize,
}

/// 行内 run 前后 Markdown 标记的源码范围（用于光标进入时灰显）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerInfo {
    pub before: MarkerSpan,
    pub after: MarkerSpan,
}

/// 行内文本片段（已去掉 Markdown 标记）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineRun {
    /// 渲染文本（不含标记）
    pub text: String,
    /// 行内样式位标志
    pub style: InlineStyle,
    /// 语义类型
    pub kind: InlineRunKind,
    /// 行内图片元数据（仅 `InlineRunKind::Image` 为 `Some`）
    pub image: Option<InlineImage>,
    /// 该 run 前后标记的源码信息（解析时填充，渲染层按需使用）
    pub marker: Option<MarkerInfo>,
    /// 该片段在源码中的起始 char 偏移（含）
    pub source_start: usize,
    /// 该片段在源码中的结束 char 偏移（不含）
    pub source_end: usize,
}

impl InlineRun {
    pub fn is_reveal_marker(&self) -> bool {
        self.kind == InlineRunKind::RevealMarker
    }

    pub fn has_style(&self, style: InlineStyle) -> bool {
        self.style.contains(style)
    }

    pub fn is_styled(&self) -> bool {
        !self.style.is_empty()
    }

    /// 是否可在光标进入时揭示源码标记。
    pub fn is_revealable(&self) -> bool {
        !self.is_reveal_marker()
            && (!self.style.is_empty()
                || matches!(
                    self.kind,
                    InlineRunKind::Math
                        | InlineRunKind::WikiLink
                        | InlineRunKind::FootnoteRef
                        | InlineRunKind::Image
                ))
    }
}

pub(super) fn char_offset(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    text[..byte].chars().count()
}

/// 把一段源码中的字节范围转换为 char 范围。
pub(super) fn char_range(text: &str, range: &std::ops::Range<usize>) -> (usize, usize) {
    let start = char_offset(text, range.start);
    let end = char_offset(text, range.end);
    (start.min(end), end)
}

/// 行内事件状态机（供整段行内文本与表格单元格共用）。
#[derive(Default)]
pub(super) struct InlineBuilder {
    pub(super) runs: Vec<InlineRun>,
    bold: u32,
    italic: u32,
    strike: u32,
    link: u32,
    superscript: u32,
    subscript: u32,
    wiki_links: u32,
    link_stack: Vec<bool>,
    pending_image: Option<PendingImage>,
}

struct PendingImage {
    url: String,
    alt: String,
    source_start: usize,
    source_end: usize,
}

impl InlineBuilder {
    fn current_style(&self) -> InlineStyle {
        let mut style = InlineStyle::empty();
        if self.bold > 0 {
            style.insert(InlineStyle::BOLD);
        }
        if self.italic > 0 {
            style.insert(InlineStyle::ITALIC);
        }
        if self.strike > 0 {
            style.insert(InlineStyle::STRIKE);
        }
        if self.link > 0 {
            style.insert(InlineStyle::LINK);
        }
        if self.superscript > 0 {
            style.insert(InlineStyle::SUPERSCRIPT);
        }
        if self.subscript > 0 {
            style.insert(InlineStyle::SUBSCRIPT);
        }
        style
    }

    fn push(
        &mut self,
        text: String,
        style: InlineStyle,
        kind: InlineRunKind,
        source_start: usize,
        source_end: usize,
    ) {
        self.runs.push(InlineRun {
            text,
            style,
            kind,
            image: None,
            marker: None,
            source_start,
            source_end,
        });
    }

    fn push_image(&mut self, image: InlineImage, source_start: usize, source_end: usize) {
        let text = if image.alt.is_empty() {
            "image".to_owned()
        } else {
            image.alt.clone()
        };
        self.runs.push(InlineRun {
            text,
            style: InlineStyle::empty(),
            kind: InlineRunKind::Image,
            image: Some(image),
            marker: None,
            source_start,
            source_end,
        });
    }

    pub(super) fn handle(
        &mut self,
        event: Event<'_>,
        text: &str,
        source_start: usize,
        source_end: usize,
    ) {
        if self.pending_image.is_some() {
            match event {
                Event::End(TagEnd::Image) => {
                    if let Some(pending) = self.pending_image.take() {
                        let alt = pending.alt.trim().to_owned();
                        self.push_image(
                            InlineImage {
                                url: pending.url,
                                alt,
                            },
                            pending.source_start,
                            pending.source_end,
                        );
                    }
                }
                Event::Text(value) | Event::Code(value) => {
                    if let Some(pending) = self.pending_image.as_mut() {
                        pending.alt.push_str(&value);
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some(pending) = self.pending_image.as_mut() {
                        pending.alt.push(' ');
                    }
                }
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                self.pending_image = Some(PendingImage {
                    url: dest_url.into_string(),
                    alt: String::new(),
                    source_start,
                    source_end,
                });
            }
            Event::Start(Tag::Strong) => self.bold += 1,
            Event::End(TagEnd::Strong) => self.bold = self.bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => self.italic += 1,
            Event::End(TagEnd::Emphasis) => self.italic = self.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => self.strike += 1,
            Event::End(TagEnd::Strikethrough) => self.strike = self.strike.saturating_sub(1),
            Event::Start(Tag::Superscript) => self.superscript += 1,
            Event::End(TagEnd::Superscript) => {
                self.superscript = self.superscript.saturating_sub(1)
            }
            Event::Start(Tag::Subscript) => self.subscript += 1,
            Event::End(TagEnd::Subscript) => self.subscript = self.subscript.saturating_sub(1),
            Event::Start(Tag::Link { link_type, .. }) => {
                self.link += 1;
                let is_wiki = matches!(link_type, LinkType::WikiLink { .. });
                if is_wiki {
                    self.wiki_links += 1;
                }
                self.link_stack.push(is_wiki);
            }
            Event::End(TagEnd::Link) => {
                self.link = self.link.saturating_sub(1);
                if self.link_stack.pop().unwrap_or(false) {
                    self.wiki_links = self.wiki_links.saturating_sub(1);
                }
            }
            Event::FootnoteReference(label) => {
                self.push(
                    label.into_string(),
                    InlineStyle::empty(),
                    InlineRunKind::FootnoteRef,
                    source_start,
                    source_end,
                );
            }
            Event::Text(value) => {
                let style = self.current_style();
                let kind = if self.wiki_links > 0 {
                    InlineRunKind::WikiLink
                } else {
                    InlineRunKind::Text
                };
                self.push(value.into_string(), style, kind, source_start, source_end);
            }
            Event::InlineMath(value) | Event::DisplayMath(value) => {
                let style = self.current_style();
                self.push(
                    value.into_string(),
                    style,
                    InlineRunKind::Math,
                    source_start,
                    source_end,
                );
            }
            Event::Code(value) => {
                // 行内代码的 offset 范围包含反引号；去掉首尾反引号后映射到内容。
                let (mut start, mut end) = (source_start, source_end);
                let chars: Vec<char> = text.chars().collect();
                while start < end && chars.get(start) == Some(&'`') {
                    start += 1;
                }
                while end > start && chars.get(end - 1) == Some(&'`') {
                    end -= 1;
                }
                let mut style = self.current_style();
                style.insert(InlineStyle::CODE);
                self.push(value.into_string(), style, InlineRunKind::Text, start, end);
            }
            Event::InlineHtml(value) => {
                if value.trim_start().starts_with("<!--") {
                    // HTML 注释先作为普通文本保留，交给 comments 后处理统一识别
                    //（这样跨行/跨事件的注释也能正确配对并覆盖内部语义）。
                    let style = self.current_style();
                    self.push(
                        value.into_string(),
                        style,
                        InlineRunKind::Text,
                        source_start,
                        source_end,
                    );
                } else {
                    // 兼容既有行为：非注释行内 HTML 按代码样式显示原文。
                    let (mut start, mut end) = (source_start, source_end);
                    let chars: Vec<char> = text.chars().collect();
                    while start < end && chars.get(start) == Some(&'`') {
                        start += 1;
                    }
                    while end > start && chars.get(end - 1) == Some(&'`') {
                        end -= 1;
                    }
                    let mut style = self.current_style();
                    style.insert(InlineStyle::CODE);
                    self.push(value.into_string(), style, InlineRunKind::Text, start, end);
                }
            }
            Event::SoftBreak => {
                let style = self.current_style();
                self.push(
                    " ".to_owned(),
                    style,
                    InlineRunKind::Text,
                    source_start,
                    source_end,
                );
            }
            Event::HardBreak => {
                let style = self.current_style();
                self.push(
                    "\n".to_owned(),
                    style,
                    InlineRunKind::Text,
                    source_start,
                    source_end,
                );
            }
            Event::TaskListMarker(checked) => {
                let style = self.current_style();
                self.push(
                    if checked { "☑ " } else { "☐ " }.to_owned(),
                    style,
                    InlineRunKind::TaskListMarker(checked),
                    source_start,
                    source_end,
                );
            }
            _ => {}
        }
    }
}

/// 行内解析保护前缀：pulldown-cmark 没有“只按行内解析”的模式；若把行内文本直接
/// 交给块解析器，行首的 `1. `、`- `、`# `、`> `、`---`、围栏等会被当成块级语法并
/// 从文本中丢弃。在输入前加上一个普通文字前缀使整段处于段落中间，解析后再把前缀
/// 从文本与源码偏移中剔除。
pub(super) const INLINE_GUARD: &str = "x ";
pub(super) const INLINE_GUARD_CHARS: usize = 2;
