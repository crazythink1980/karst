//! ListItem 序列化规则。

use karst_core::Block;

pub(crate) fn markdown(
    block: &Block,
    ordered: bool,
    indent: u8,
    list_number: Option<u64>,
) -> String {
    let marker = if ordered {
        format!("{}. ", list_number.unwrap_or(1))
    } else {
        "- ".to_owned()
    };
    format!(
        "{}{}{}",
        "  ".repeat(usize::from(indent)),
        marker,
        block.text
    )
}
