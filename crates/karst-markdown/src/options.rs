//! 统一的 Markdown 解析配置。

use pulldown_cmark::Options;

/// Markdown 解析扩展配置。
///
/// 默认值保持历史行为：块级启用表格；行内启用删除线与任务列表。
/// 字段的端到端支持状态见 [`ParseOptions::FULLY_SUPPORTED`]、
/// [`ParseOptions::PARTIAL`] 与 [`ParseOptions::RESERVED`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    /// 表格（解析为 `BlockKind::Table` 原始源码 + 序列化原样保留）：已完整支持。
    pub tables: bool,
    /// 删除线（行内解析 + 渲染）：已完整支持。
    pub strikethrough: bool,
    /// 高亮（`==text==`；M4 行内解析 + 渲染 + 快捷键）：已完整支持。
    pub highlight: bool,
    /// 上标（`^text^`；M4 行内解析 + 渲染）：已完整支持。
    pub superscript: bool,
    /// 下标（`~text~`；M4 行内解析 + 渲染）：已完整支持。
    pub subscript: bool,
    /// 任务列表（`- [ ]` / `- [x]`；块级 ListItem.checked + 渲染/勾选交互）：已完整支持。
    pub task_lists: bool,
    /// 脚注（`[^label]` + 定义块；M4 已完整支持）。
    pub footnotes: bool,
    /// 数学公式（`$...$` / `$$...$$`；M5 降级显示源码）：已完整支持。
    pub math: bool,
    /// Wikilink（`[[页面]]` / `[[页面|显示]]`；M5 解析/渲染）：已完整支持。
    pub wikilinks: bool,
    /// Callout（`> [!NOTE]` 等 5 种 GFM alert；解析为 Quote.callout 并渲染）：已完整支持。
    pub callouts: bool,
    /// 注释（`%%...%%` 与 HTML `<!--...-->`；源码保留，非活动渲染块隐藏、当前块灰色显示）：已完整支持。
    pub comments: bool,
    /// 行内标签（`#tag` / `#父/子`；解析为 Tag run 并并入笔记标签）：已完整支持。
    pub inline_tags: bool,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            tables: true,
            strikethrough: true,
            highlight: true,
            superscript: true,
            subscript: true,
            task_lists: true,
            footnotes: true,
            math: true,
            wikilinks: true,
            callouts: true,
            comments: true,
            inline_tags: true,
        }
    }
}

impl ParseOptions {
    /// 已端到端支持的扩展（解析 → 模型 → 渲染/序列化）。
    pub const FULLY_SUPPORTED: &'static [&'static str] = &[
        "tables",
        "strikethrough",
        "highlight",
        "superscript",
        "subscript",
        "task_lists",
        "footnotes",
        "callouts",
        "math",
        "wikilinks",
        "comments",
        "inline_tags",
    ];
    /// 仅部分链路已接入的扩展。
    pub const PARTIAL: &'static [&'static str] = &[];
    /// 仅透传解析器开关、尚未接入模型/渲染/序列化的预留扩展。
    pub const RESERVED: &'static [&'static str] = &[];

    pub(crate) fn block_cmark_options(&self) -> Options {
        let mut options = Options::empty();
        if self.tables {
            options.insert(Options::ENABLE_TABLES);
        }
        if self.task_lists {
            options.insert(Options::ENABLE_TASKLISTS);
        }
        if self.footnotes {
            options.insert(Options::ENABLE_FOOTNOTES);
        }
        // math/wikilinks 是行内语法：块解析只需保留源码，交给行内渲染路径解析，
        // 避免块解析阶段启用额外扫描带来的基准开销。
        if self.callouts {
            options.insert(Options::ENABLE_GFM);
        }
        options
    }

    pub(crate) fn inline_cmark_options(&self) -> Options {
        let mut options = Options::empty();
        if self.strikethrough {
            options.insert(Options::ENABLE_STRIKETHROUGH);
        }
        if self.superscript {
            options.insert(Options::ENABLE_SUPERSCRIPT);
        }
        if self.subscript {
            options.insert(Options::ENABLE_SUBSCRIPT);
        }
        if self.task_lists {
            options.insert(Options::ENABLE_TASKLISTS);
        }
        if self.footnotes {
            options.insert(Options::ENABLE_FOOTNOTES);
        }
        if self.math {
            options.insert(Options::ENABLE_MATH);
        }
        if self.wikilinks {
            options.insert(Options::ENABLE_WIKILINKS);
        }
        options
    }

    pub(crate) fn table_cmark_options(&self) -> Options {
        let mut options = self.inline_cmark_options();
        if self.tables {
            options.insert(Options::ENABLE_TABLES);
        }
        options
    }
}

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
