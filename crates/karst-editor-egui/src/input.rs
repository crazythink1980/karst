//! egui 事件 → 编辑器动作的翻译（M1 最小集）。
//!
//! 覆盖（M1）：字符输入（`Event::Text`）、Enter/Backspace/Delete、上下左右方向键、
//! IME（`Preedit`/`Commit`；`DeleteSurrounding` 忽略）。其余事件（鼠标、滚轮、剪贴板、
//! 带修饰键的按键）不在这里处理：修饰键组合由 `karst-ui` 的应用级快捷键层消费
//! （`ctx.input_mut(|i| i.consume_key(..))`）；鼠标点击定位由 `EditorView` 调 `hit_test`。
//!
//! **IME 单位验证（egui-winit 0.37.0 `src/lib.rs:764–829` 的 `on_ime`）**：
//! winit 的 `Ime::Preedit(text, Option<(usize, usize)>)` 的 range 是字节偏移
//! （winit 0.30.13 源码注释“The cursor position is byte-wise indexed”）；
//! egui-winit 在 `on_ime` 里用
//! `text.get(..start_bytes).map(|s| s.chars().count())` 与
//! `text.get(start_bytes..end_bytes).map(|s| s.chars().count())` 换算为
//! `Some(start_chars..start_chars + middle_chars)`，存进
//! `egui::ImeEvent::Preedit { text, active_range_chars }`（**char 偏移**）。
//! 因此本模块直接把 `active_range_chars.start` 作为 `ImeState` 的 `preedit_cursor`（char 偏移），
//! **不需要再次做 byte→char 换算**。另外 egui-winit 对 `winit::event::Ime::Enabled/Disabled`
//! 不产生 egui 事件（`=> {}`），所以 `karst_editor::ImeEvent::Disabled` 在 M1 实际不会被
//! 事件翻译层触发（`ImeState` 仍支持它）。
//!
//! 多字符 `Event::Text(s)`（如输入法直接提交、粘贴文本）：M1 决策——不逐 char 尝试块级拦截，
//! 直接作为一条 `InsertText` 命令（`s.chars().count() > 1`）。

use egui::Event;
use karst_core::{
    Block, BlockId, BlockKind, Command, Cursor, Document, strip_ai_marker, visible_char_len,
};
use karst_editor::{EditorInput, ImeEvent, ImeState, InputContext, translate_input};

/// 行内格式快捷键（M2.5）：Ctrl/Cmd+B/I/E/K、Ctrl/Cmd+Shift+X。
pub fn inline_format_shortcut(event: &Event) -> Option<karst_core::InlineKind> {
    let Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.alt || !modifiers.command {
        return None;
    }
    let cmd = !modifiers.shift || matches!(key, egui::Key::X | egui::Key::H);
    if !cmd {
        return None;
    }
    match (key, modifiers.shift) {
        (egui::Key::B, false) => Some(karst_core::InlineKind::Bold),
        (egui::Key::I, false) => Some(karst_core::InlineKind::Italic),
        (egui::Key::E, false) => Some(karst_core::InlineKind::Code),
        (egui::Key::K, false) => Some(karst_core::InlineKind::Link),
        (egui::Key::X, true) => Some(karst_core::InlineKind::Strikethrough),
        (egui::Key::H, true) => Some(karst_core::InlineKind::Highlight),
        _ => None,
    }
}

/// 输入事件翻译后的动作（由 `EditorView` 顺序执行）。
#[derive(Clone, Debug, PartialEq)]
pub enum EditorAction {
    /// 原子命令批次（交给 `EditorView::apply_batch`）
    ApplyBatch(Vec<Command>),
    /// 仅移动光标（不产生 Command）
    SetCursor(Cursor),
    /// 多行文本插入（IME `Commit` 含 `\n` 且当前块不允许换行）：由 `EditorView` 逐段
    /// `InsertText`/`SplitBlock`（`SplitBlock` 产生的新块 ID 只有 `DocHandler` 知道，
    /// 纯翻译层无法预先拼好批次）
    InsertText(String),
    /// 上下方向键：垂直移动光标（需要行盒布局，由 `EditorView` 用 `MemoryLayoutCache`
    /// 计算目标 `Cursor`，翻译层只表达“向上/向下”）
    MoveCursorVertical { up: bool },
}

/// 构造 `karst_editor::InputContext` 并调用 `translate_input`。
///
/// 当前块由 `cursor.block` 在 `document` 中查找；找不到返回 `None`。
/// 选区：M1 事件翻译层没有选区输入，一律 `selection: None`。
fn translate_with_context(
    document: &Document,
    cursor: &Cursor,
    input: EditorInput,
    new_block_id: Option<BlockId>,
) -> Option<Vec<Command>> {
    let idx = document.blocks.iter().position(|b| b.id == cursor.block)?;
    let block = &document.blocks[idx];
    // 输入规则只看可见文本（AI 标记后缀不参与块级拦截/边界判断）；命令偏移仍是
    // 原文本前缀偏移，对原始文本同样有效。
    let visible_block = Block {
        id: block.id,
        kind: block.kind.clone(),
        text: strip_ai_marker(&block.text).to_owned(),
    };
    let visible_prev = if idx > 0 {
        let prev = &document.blocks[idx - 1];
        Some(Block {
            id: prev.id,
            kind: prev.kind.clone(),
            text: strip_ai_marker(&prev.text).to_owned(),
        })
    } else {
        None
    };
    let context = InputContext {
        block: &visible_block,
        cursor,
        selection: None,
        at_block_start: cursor.offset == 0,
        new_block_id,
        prev_block: visible_prev.as_ref(),
    };
    translate_input(&context, input)
}

fn single_batch(cmds: Option<Vec<Command>>) -> Vec<EditorAction> {
    match cmds {
        Some(cmds) if !cmds.is_empty() => vec![EditorAction::ApplyBatch(cmds)],
        _ => Vec::new(),
    }
}

/// 把单个 egui 事件翻译为编辑器动作。
///
/// `new_block_id`：仅在 Enter 触发的 `Divider` 自动补空段落时使用（调用方可预分配一个）。
pub fn translate_event(
    event: &Event,
    document: &Document,
    cursor: &Cursor,
    new_block_id: Option<BlockId>,
    ime: &mut ImeState,
) -> Vec<EditorAction> {
    match event {
        Event::Text(text) => translate_text(text, document, cursor),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            // 带修饰键的组合（Ctrl+S/Z/Y 等）交给 karst-ui 的快捷键层；M1 在此忽略
            if !modifiers.is_none() {
                return Vec::new();
            }
            match key {
                egui::Key::Enter => single_batch(translate_with_context(
                    document,
                    cursor,
                    EditorInput::Enter,
                    new_block_id,
                )),
                egui::Key::Backspace => single_batch(translate_with_context(
                    document,
                    cursor,
                    EditorInput::Backspace,
                    None,
                )),
                egui::Key::Delete => single_batch(translate_with_context(
                    document,
                    cursor,
                    EditorInput::Delete,
                    None,
                )),
                egui::Key::ArrowLeft => move_cursor_left(document, cursor)
                    .map(|c| vec![EditorAction::SetCursor(c)])
                    .unwrap_or_default(),
                egui::Key::ArrowRight => move_cursor_right(document, cursor)
                    .map(|c| vec![EditorAction::SetCursor(c)])
                    .unwrap_or_default(),
                egui::Key::ArrowUp => vec![EditorAction::MoveCursorVertical { up: true }],
                egui::Key::ArrowDown => vec![EditorAction::MoveCursorVertical { up: false }],
                // Home/End/PageUp/PageDown/Shift+方向键等 M1 不做（M2 加）
                _ => Vec::new(),
            }
        }
        Event::Ime(ime_event) => translate_ime(ime_event, document, cursor, ime),
        _ => Vec::new(),
    }
}

/// 事件列表的便捷翻译：对每个事件都用**同一份** `document`/`cursor` 快照调用
/// [`translate_event`]。
///
/// 注意：`EditorView` 在实际处理时是**逐事件**调用 `translate_event` 并在每个动作后
/// 重新读取文档与光标（这样同一帧内的 `"#"` + 空格等序列才能正确触发块级拦截）。
/// 本函数主要供测试/调用方一次性翻译。
pub fn translate_events(
    events: &[Event],
    document: &Document,
    cursor: &Cursor,
    ime: &mut ImeState,
) -> Vec<EditorAction> {
    let mut actions = Vec::new();
    for event in events {
        actions.extend(translate_event(event, document, cursor, None, ime));
    }
    actions
}

fn translate_text(text: &str, document: &Document, cursor: &Cursor) -> Vec<EditorAction> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut chars = text.chars();
    let first = chars.next();
    // 单 char：尝试块级标记拦截（#、-、>、数字. 后接空格；由 karst_editor::translate_input 判定）
    if let Some(c) = first
        && chars.next().is_none()
        && let Some(cmds) = translate_with_context(document, cursor, EditorInput::Char(c), None)
    {
        return vec![EditorAction::ApplyBatch(cmds)];
    }
    // 多 char（或单 char 无拦截）：直接插入一条 InsertText
    vec![EditorAction::ApplyBatch(vec![Command::InsertText {
        at: *cursor,
        text: text.to_owned(),
    }])]
}

fn translate_ime(
    event: &egui::ImeEvent,
    document: &Document,
    cursor: &Cursor,
    ime: &mut ImeState,
) -> Vec<EditorAction> {
    match event {
        egui::ImeEvent::Preedit {
            text,
            active_range_chars,
        } => {
            // egui-winit 已换算成 char 偏移（见模块文档）；取 active range 的起点作为 preedit 光标
            let _ = ime.handle(
                ImeEvent::Preedit {
                    text: text.clone(),
                    cursor: active_range_chars.as_ref().map(|r| r.start),
                },
                cursor,
            );
            Vec::new()
        }
        egui::ImeEvent::Commit(text) => {
            let cmds = ime.handle(ImeEvent::Commit(text.clone()), cursor);
            if cmds.is_empty() {
                return Vec::new();
            }
            // 含 \n 且当前块不允许换行：交给 EditorView 逐段拆（InsertText / SplitBlock）
            if text.contains('\n') {
                let allows_newline = document
                    .blocks
                    .iter()
                    .find(|b| b.id == cursor.block)
                    .is_some_and(|b| b.kind.allows_newline());
                if !allows_newline {
                    return vec![EditorAction::InsertText(text.clone())];
                }
            }
            cmds.into_iter()
                .map(|c| EditorAction::ApplyBatch(vec![c]))
                .collect()
        }
        // `DeleteSurrounding` 忽略（D-M1-5）；`Enabled`/`Disabled`（deprecated）忽略
        _ => Vec::new(),
    }
}

fn block_index(document: &Document, block: BlockId) -> Option<usize> {
    document.blocks.iter().position(|b| b.id == block)
}

/// 左方向键：块内左移 1 char；块首则跳到前一个非 `Divider` 块的末尾；无处可去返回 `None`。
pub fn move_cursor_left(document: &Document, cursor: &Cursor) -> Option<Cursor> {
    let idx = block_index(document, cursor.block)?;
    let block = document.blocks.get(idx)?;
    let len = visible_char_len(&block.text);
    let off = cursor.offset.min(len);
    if off > 0 {
        return Some(Cursor {
            block: block.id,
            offset: off - 1,
        });
    }
    // 块首：跳过 Divider，落到前一个文本块末尾（AI 标记前）
    document.blocks[..idx]
        .iter()
        .rev()
        .find(|b| !matches!(b.kind, BlockKind::Divider))
        .map(|prev| Cursor {
            block: prev.id,
            offset: visible_char_len(&prev.text),
        })
}

/// 右方向键：块内右移 1 char；块尾则跳到下一个非 `Divider` 块开头；无处可去返回 `None`。
pub fn move_cursor_right(document: &Document, cursor: &Cursor) -> Option<Cursor> {
    let idx = block_index(document, cursor.block)?;
    let block = document.blocks.get(idx)?;
    let len = visible_char_len(&block.text);
    let off = cursor.offset.min(len);
    if off < len {
        return Some(Cursor {
            block: block.id,
            offset: off + 1,
        });
    }
    document.blocks[idx + 1..]
        .iter()
        .find(|b| !matches!(b.kind, BlockKind::Divider))
        .map(|next| Cursor {
            block: next.id,
            offset: 0,
        })
}

/// 判断一个块是否允许文本含 `\n`（见 [`BlockKind::allows_newline`]）。
pub(crate) fn block_allows_newline(block: &Block) -> bool {
    block.kind.allows_newline()
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
