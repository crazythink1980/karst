//! 独立图片块序列化规则。

use karst_core::Block;

/// 优先保留块内原始 Markdown 源码；源码为空时按 `url`/`alt` 重建语法。
pub(crate) fn markdown(block: &Block, url: &str, alt: &str) -> String {
    if block.text.trim().is_empty() {
        format!("![{alt}]({url})")
    } else {
        block.text.clone()
    }
}
