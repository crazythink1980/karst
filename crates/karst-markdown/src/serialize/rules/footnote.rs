//! 脚注定义序列化规则。

use karst_core::Block;

pub(crate) fn markdown(block: &Block, label: &str) -> String {
    let mut lines = block.text.split('\n');
    let first = lines.next().unwrap_or("");
    let mut out = format!("[^{label}]: {first}");
    for line in lines {
        out.push('\n');
        out.push_str("    ");
        out.push_str(line);
    }
    out
}
