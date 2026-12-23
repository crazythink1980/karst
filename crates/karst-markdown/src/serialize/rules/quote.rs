//! Quote / Callout 序列化规则。

use karst_core::{Block, CalloutKind};

pub(crate) fn markdown(block: &Block, callout: Option<CalloutKind>) -> String {
    let Some(kind) = callout else {
        return block
            .text
            .split('\n')
            .map(|line| format!("> {line}"))
            .collect::<Vec<_>>()
            .join("\n");
    };
    let mut out = format!("> [!{}]", kind.label());
    if !block.text.is_empty() {
        for line in block.text.split('\n') {
            out.push_str("\n> ");
            out.push_str(line);
        }
    }
    out
}
