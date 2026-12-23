//! Paragraph 捕获规则。

use crate::block::capture::finish_text;
use crate::block::state::{TextAcc, TopCapture};

pub(crate) fn new_paragraph_capture() -> TopCapture {
    let mut acc = TextAcc::new();
    acc.preserve_breaks = true;
    TopCapture::Paragraph(acc)
}

pub(crate) fn finish_paragraph(top: Option<TopCapture>) -> Option<String> {
    match top {
        Some(TopCapture::Paragraph(acc)) => Some(finish_text(&acc.text)),
        _ => None,
    }
}
