//! HTML 块降级规则。

use crate::block::EMPTY_PARAGRAPH_MARKER;
use crate::block::capture::collapse_lines;

pub(crate) enum HtmlBlock {
    EmptyParagraph,
    Text(String),
}

pub(crate) fn classify(raw: &str) -> HtmlBlock {
    if raw.trim() == EMPTY_PARAGRAPH_MARKER {
        HtmlBlock::EmptyParagraph
    } else {
        HtmlBlock::Text(collapse_lines(raw))
    }
}
