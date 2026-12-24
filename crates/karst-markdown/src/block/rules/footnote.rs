//! 脚注定义识别辅助（事件循环内直接捕获）。

use crate::block::state::TextAcc;

/// 为脚注定义创建文本累加器（保留换行）。
pub(crate) fn new_footnote_acc() -> TextAcc {
    let mut acc = TextAcc::new();
    acc.preserve_breaks = true;
    acc
}
