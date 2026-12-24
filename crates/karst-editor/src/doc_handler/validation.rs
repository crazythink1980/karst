//! 文档不变量校验与字符偏移辅助。

use karst_core::{Block, BlockKind, Document, KarstError};

/// 检查文档不变量：
/// 1. `blocks` 非空；
/// 2. `Heading(n)` 的 `n ∈ 1..=6`；
/// 3. `Divider` 文本为空，且仅 `CodeBlock`/`Quote` 的文本可含 `\n`；
/// 4. `BlockId` 唯一。
///
/// 不变量 5、6 针对光标/选区，不在文档中存储，由编辑器状态负责。
pub fn check_invariants(doc: &Document) -> Result<(), KarstError> {
    if doc.blocks.is_empty() {
        return Err(KarstError::InvariantViolation {
            reason: "blocks 不能为空".to_owned(),
        });
    }
    let mut seen = std::collections::HashSet::with_capacity(doc.blocks.len());
    for block in &doc.blocks {
        if !seen.insert(block.id) {
            return Err(KarstError::InvariantViolation {
                reason: format!("BlockId {} 重复", block.id),
            });
        }
        validate_block_shape(block).map_err(|e| KarstError::InvariantViolation {
            reason: e.to_string(),
        })?;
    }
    Ok(())
}

/// 校验单个块的形状是否满足不变量（供 `InsertBlock` 与 `check_invariants` 共用）。
pub(crate) fn validate_block_shape(block: &Block) -> Result<(), KarstError> {
    match &block.kind {
        BlockKind::Heading(level) => {
            if !(1..=6).contains(level) {
                return Err(KarstError::InvalidCommand {
                    reason: format!("Heading 级别必须在 1..=6，得到 {level}"),
                });
            }
            if block.text.contains('\n') {
                return Err(KarstError::InvalidCommand {
                    reason: "Heading 块的文本不能含换行".to_owned(),
                });
            }
        }
        BlockKind::Divider => {
            if !block.text.is_empty() {
                return Err(KarstError::InvalidCommand {
                    reason: "Divider 的 text 必须为空".to_owned(),
                });
            }
        }
        BlockKind::Paragraph
        | BlockKind::CodeBlock { .. }
        | BlockKind::Quote { .. }
        | BlockKind::Table
        | BlockKind::FootnoteDef { .. }
        | BlockKind::MathBlock => {}
        BlockKind::Image { .. } => {
            if block.text.contains('\n') {
                return Err(KarstError::InvalidCommand {
                    reason: "Image 块的文本不能含换行".to_owned(),
                });
            }
        }
        BlockKind::ListItem {
            ordered, checked, ..
        } => {
            if checked.is_some() && *ordered {
                return Err(KarstError::InvalidCommand {
                    reason: "任务列表项必须是无序列表项（checked 仅用于 ordered = false）"
                        .to_owned(),
                });
            }
            if block.text.contains('\n') {
                return Err(KarstError::InvalidCommand {
                    reason: "该块类型的文本不能含换行（仅 Paragraph/CodeBlock/Quote/Table 允许）"
                        .to_owned(),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn char_count(s: &str) -> usize {
    s.chars().count()
}

/// 字符偏移 → 字节偏移（`offset` 必须 <= 字符数；越界时返回 `s.len()`）。
pub(crate) fn byte_pos(s: &str, char_offset: usize) -> usize {
    s.char_indices()
        .nth(char_offset)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// 按字符偏移切分字符串：返回 `(前缀, 后缀)`。
pub(crate) fn split_at_char(s: &str, char_offset: usize) -> (&str, &str) {
    let b = byte_pos(s, char_offset);
    (&s[..b], &s[b..])
}
