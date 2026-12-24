//! 数学公式块识别规则。

/// 独立段落是否为 `$$ ... $$` 数学块（允许跨行）。
pub(crate) fn is_standalone_math(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.len() >= 4 && trimmed.starts_with("$$") && trimmed.ends_with("$$")
}
