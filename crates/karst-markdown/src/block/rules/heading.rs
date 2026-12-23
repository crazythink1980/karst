//! Heading 捕获规则。

use crate::block::capture::finish_text;
use crate::block::state::{TextAcc, TopCapture};

pub(crate) fn new_heading_capture(level: u8) -> TopCapture {
    TopCapture::Heading(level, TextAcc::new())
}

pub(crate) fn finish_heading(top: Option<TopCapture>) -> Option<(u8, String)> {
    match top {
        Some(TopCapture::Heading(level, acc)) => Some((level, finish_text(&acc.text))),
        _ => None,
    }
}
