//! IME（输入法）状态机（DESIGN.md §9.3）。
//!
//! - 只处理 IME 事件；方向键、点击等非 IME 输入不进入本状态机——`composing`
//!   期间的光标移动/选区变更由调用方（`karst-editor-egui` 的事件翻译层）丢弃，
//!   以保证“Preedit 期间暂停光标移动和选区”（§9.3）。
//! - `ImeEvent::Preedit` 的 `cursor` 是 **char 偏移**（相对 preedit 文本）；
//!   winit/egui 事件单位的转换（R10）由调用方在事件翻译层完成。

use karst_core::{Command, Cursor};

/// 交给 IME 状态机的事件（已从 winit/egui 事件翻译而来）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    /// 组合文本更新：`text` 非空进入/保持组合；`text` 为空表示取消/退出组合。
    Preedit {
        text: String,
        /// preedit 文本内的 char 光标偏移
        cursor: Option<usize>,
    },
    /// 提交最终文本。
    Commit(String),
    /// 输入法被禁用（egui 的 `ImeEvent::Disabled` 等）。
    Disabled,
    /// 窗口失焦（`WindowEvent::Focused(false)` 等）。
    FocusLost,
}

/// IME 状态机。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeState {
    composing: bool,
    preedit: String,
    preedit_cursor: Option<usize>,
}

impl ImeState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 是否正在组合（`composing`）。
    pub fn is_composing(&self) -> bool {
        self.composing
    }

    /// 当前 preedit 文本（不进入 `Block.text`，不产生命令）。
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// preedit 内的 char 光标偏移（已截断到 `0..=preedit 字符数`）。
    pub fn preedit_cursor(&self) -> Option<usize> {
        self.preedit_cursor
    }

    /// 处理一个 IME 事件，返回应产生的命令（0 条或 1 条）。
    ///
    /// - `Preedit { text: 非空 }` → 进入/保持 Composing，无命令；
    /// - `Preedit { text: 空 }` → 回到 Idle，无命令；
    /// - `Commit(text 非空)` → 回到 Idle，产生 `InsertText { at, text }`；
    /// - `Commit(text 空)` → 回到 Idle，无命令；
    /// - `Disabled` / `FocusLost` → 回到 Idle，丢弃 preedit，无命令。
    ///
    /// 换行拆分（普通块中插入 `\n` 要拆成 `SplitBlock`）不在这里处理，
    /// 留给 M1 的输入翻译层（多行提交/粘贴由上层按 §8.5 拆批次）；本状态机只产出 `InsertText`。
    pub fn handle(&mut self, event: ImeEvent, cursor: &Cursor) -> Vec<Command> {
        match event {
            ImeEvent::Preedit { text, cursor: pc } => {
                if text.is_empty() {
                    self.reset();
                } else {
                    let chars = text.chars().count();
                    self.composing = true;
                    self.preedit = text;
                    // 调用方给的 char 偏移；越界时截断到文本末尾
                    self.preedit_cursor = pc.map(|c| c.min(chars));
                }
                Vec::new()
            }
            ImeEvent::Commit(text) => {
                self.reset();
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![Command::InsertText { at: *cursor, text }]
                }
            }
            ImeEvent::Disabled | ImeEvent::FocusLost => {
                self.reset();
                Vec::new()
            }
        }
    }

    fn reset(&mut self) {
        self.composing = false;
        self.preedit.clear();
        self.preedit_cursor = None;
    }
}

#[cfg(test)]
#[path = "ime_tests.rs"]
mod tests;
