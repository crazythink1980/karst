//! CodeBlock 序列化规则。

use karst_core::Block;

pub(crate) fn markdown(block: &Block, lang: Option<&str>) -> String {
    let fence = format!("```{}", lang.unwrap_or(""));
    if block.text.is_empty() {
        format!("{fence}\n```")
    } else {
        format!("{fence}\n{}\n```", block.text)
    }
}
