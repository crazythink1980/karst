//! 块解析过程中的捕获状态。

/// 行内文本累加器：还原本地 `pulldown-cmark` 源切片，保留行内标记源码。
pub(crate) struct TextAcc {
    pub(crate) text: String,
    /// 处于行内容器（Strong/Emphasis/Link/Image/...）内部的深度；
    /// >0 时忽略其内部事件（外层已用源切片一把拼好整段标记）。
    pub(crate) inline_skip: usize,
    /// 是否保留软/硬换行（仅 Paragraph 为 true；M2.5/MD-7）。
    pub(crate) preserve_breaks: bool,
}

impl TextAcc {
    pub(crate) fn new() -> Self {
        Self {
            text: String::new(),
            inline_skip: 0,
            preserve_breaks: false,
        }
    }
}

pub(crate) enum TopCapture {
    /// Heading 捕获：`(level, 行内文本)`
    Heading(u8, TextAcc),
    Paragraph(TextAcc),
}

impl TopCapture {
    pub(crate) fn acc_mut(&mut self) -> &mut TextAcc {
        match self {
            TopCapture::Heading(_, acc) | TopCapture::Paragraph(acc) => acc,
        }
    }
}

pub(crate) struct ItemAcc {
    /// 对应 `blocks` 中的占位块下标（Start(Item) 时已 push 空文本的块）
    pub(crate) block_index: usize,
    pub(crate) acc: TextAcc,
}

pub(crate) struct CodeAcc {
    pub(crate) lang: Option<String>,
    pub(crate) text: String,
}

#[derive(Clone, Copy)]
pub(crate) struct ListState {
    pub(crate) ordered: bool,
    pub(crate) next_number: u64,
}
