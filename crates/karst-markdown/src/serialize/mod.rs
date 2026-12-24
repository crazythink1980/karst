//! Markdown 序列化入口。

use karst_core::{Block, BlockKind, Frontmatter, KarstError, yaml_bridge};

pub use list::list_item_numbers;

mod list;
mod rules;
#[cfg(test)]
mod tests;

use rules::block_markdown;

/// 序列化一篇笔记（frontmatter + 块列表）为 Markdown 全文（整篇重写）。
pub fn serialize(frontmatter: &Frontmatter, blocks: &[Block]) -> Result<String, KarstError> {
    let yaml = yaml_bridge::to_string(frontmatter)?;
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&yaml);
    if !yaml.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("---\n");

    out.push('\n');
    if !blocks.is_empty() {
        out.push_str(&serialize_body(blocks));
    }
    Ok(out)
}

/// 只序列化正文（不写 frontmatter），供渲染视图直接使用。
pub fn serialize_body(blocks: &[Block]) -> String {
    let list_numbers = list_item_numbers(blocks);
    let mut out = String::new();
    let mut prev_kind: Option<&BlockKind> = None;
    // 每层列表父项的实际标记宽度（有序按编号位数 + ". "，无序/任务按 "- "），
    // 子项缩进取所有祖先宽度之和：CommonMark 要求至少缩进到父项内容列，
    // 固定 2 空格会让有序列表（"1. " 宽 3）的嵌套在重新解析时丢失。
    let mut list_marker_widths: Vec<usize> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            // 相邻列表项之间只用一个换行（保持同一列表/嵌套关系）；其余块之间空一行
            let both_list_items =
                prev_kind.is_some_and(BlockKind::is_list_item) && block.kind.is_list_item();
            out.push_str(if both_list_items { "\n" } else { "\n\n" });
        }
        let indent_spaces = match &block.kind {
            BlockKind::ListItem {
                ordered, indent, ..
            } => {
                let depth = usize::from(*indent);
                list_marker_widths.truncate(depth);
                while list_marker_widths.len() < depth {
                    // 缺失祖先（例如用户直接缩进首项）：按最保守的 2 列补齐。
                    list_marker_widths.push(2);
                }
                let spaces = list_marker_widths.iter().sum();
                let width = if *ordered {
                    list_numbers[i].unwrap_or(1).to_string().len() + 2
                } else {
                    2
                };
                list_marker_widths.push(width);
                spaces
            }
            _ => {
                list_marker_widths.clear();
                0
            }
        };
        out.push_str(&block_markdown(block, list_numbers[i], indent_spaces));
        prev_kind = Some(&block.kind);
    }
    out.push('\n');
    out
}
