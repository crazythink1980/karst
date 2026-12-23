//! Quote / Callout 源切片规则。

use std::ops::Range;

use karst_core::CalloutKind;
use pulldown_cmark::BlockQuoteKind;

use crate::block::capture::{callout_text, quote_text};

pub(crate) fn quote_from_source(body: &str, range: Range<usize>) -> String {
    body.get(range).map(quote_text).unwrap_or_default()
}

pub(crate) fn callout_from_source(body: &str, range: Range<usize>) -> String {
    body.get(range).map(callout_text).unwrap_or_default()
}

/// pulldown-cmark 的 GFM blockquote 类型 → Karst CalloutKind。
pub(crate) fn callout_kind(kind: Option<BlockQuoteKind>) -> Option<CalloutKind> {
    match kind? {
        BlockQuoteKind::Note => Some(CalloutKind::Note),
        BlockQuoteKind::Tip => Some(CalloutKind::Tip),
        BlockQuoteKind::Important => Some(CalloutKind::Important),
        BlockQuoteKind::Warning => Some(CalloutKind::Warning),
        BlockQuoteKind::Caution => Some(CalloutKind::Caution),
    }
}
