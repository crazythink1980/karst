//! ListItem 序列化规则。

use karst_core::Block;

pub(crate) fn markdown(
    block: &Block,
    ordered: bool,
    indent: u8,
    list_number: Option<u64>,
    checked: Option<bool>,
) -> String {
    let marker = match checked {
        Some(true) => "- [x] ".to_owned(),
        Some(false) => "- [ ] ".to_owned(),
        None if ordered => format!("{}. ", list_number.unwrap_or(1)),
        None => "- ".to_owned(),
    };
    format!(
        "{}{}{}",
        "  ".repeat(usize::from(indent)),
        marker,
        block.text
    )
}
