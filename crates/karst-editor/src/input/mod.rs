//! 块级输入拦截（DESIGN.md §8.5）：纯函数，不依赖 egui。
//!
//! 输入事件 → 命令批次；`None` 表示“不产生命令，交给调用方处理”。
//! 子模块按输入类型拆分：`text`（字符/删除）、`enter`（回车/退格与块转换）、
//! `table`（手工表格识别辅助）。

use karst_core::{Block, BlockId, Command, Cursor, Selection};

mod enter;
mod table;
mod text;

#[cfg(test)]
mod tests;

/// 编辑器输入事件（M0 仅这些；粘贴/剪贴板在 M1 UI 层）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorInput {
    /// 字符输入（含空格）
    Char(char),
    /// 回车
    Enter,
    /// 退格
    Backspace,
    /// 向前删除
    Delete,
}

/// 输入拦截的上下文。
pub struct InputContext<'a> {
    /// 光标所在块
    pub block: &'a Block,
    /// 当前光标（`block` 必须等于 `cursor.block`，`offset` 为 char 偏移）
    pub cursor: &'a Cursor,
    /// 当前选区（`Some` 时本函数一律返回 `None`）
    pub selection: Option<&'a Selection>,
    /// 调用方判断光标是否位于块首（与 `cursor.offset == 0` 等价）
    pub at_block_start: bool,
    /// 需要时可供自动插入新块使用的 `BlockId`
    /// （`Divider` 后自动补一个空 `Paragraph`，替换为 `None` 时只做分隔线转换）
    pub new_block_id: Option<BlockId>,
    /// 当前块的前一块（文档首块为 `None`）；用于 `Backspace` 在块首的合并
    pub prev_block: Option<&'a Block>,
}

/// 把一次输入翻译为命令批次。
///
/// 返回 `Some(cmds)` 时调用方应把 `cmds` 作为一个原子批次交给 `DocHandler::apply_batch`；
/// 返回 `None` 表示本层不产生命令（光标移动、无操作、或需上层先行处理选区等）。
pub fn translate_input(ctx: &InputContext<'_>, input: EditorInput) -> Option<Vec<Command>> {
    // 选区存在：交给上层先删除选区
    if ctx.selection.is_some() {
        return None;
    }
    // 光标与块不一致：调用方传错上下文，安全地不产生命令
    if ctx.cursor.block != ctx.block.id {
        return None;
    }
    let text_len = ctx.block.text.chars().count();
    if ctx.cursor.offset > text_len {
        return None;
    }

    match input {
        EditorInput::Char(c) => text::translate_char(ctx, c),
        EditorInput::Enter => enter::translate_enter(ctx, text_len),
        EditorInput::Backspace => enter::translate_backspace(ctx),
        EditorInput::Delete => text::translate_delete(ctx, text_len),
    }
}

fn cursor_at(block: BlockId, offset: usize) -> Cursor {
    Cursor { block, offset }
}
