//! Table 原始源码捕获规则。

use std::ops::Range;

pub(crate) fn raw_table_source(body: &str, range: Range<usize>) -> String {
    body.get(range).unwrap_or_default().trim_end().to_owned()
}
