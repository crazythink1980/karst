//! Quote 源切片规则。

use std::ops::Range;

use crate::block::capture::quote_text;

pub(crate) fn quote_from_source(body: &str, range: Range<usize>) -> String {
    body.get(range).map(quote_text).unwrap_or_default()
}
