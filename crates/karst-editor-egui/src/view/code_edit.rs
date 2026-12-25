//! 代码块整块选中后的语言编辑（选中时揭示围栏源码）。

use egui::{FontId, Rect, TextEdit, Ui, UiBuilder, pos2, vec2};
use karst_core::{BlockId, BlockKind, Command};

use crate::render;

use super::{EditorView, EditorViewOutput};

#[derive(Clone, Debug)]
pub(crate) struct CodeLangEdit {
    pub block: BlockId,
    pub buffer: String,
}

fn lang_editor_id(block: BlockId) -> egui::Id {
    egui::Id::unique(("karst_code_lang_editor", block.0))
}

impl EditorView {
    /// 同步当前选中代码块的语言编辑缓冲；选中块变化/取消时提交旧缓冲。
    pub(crate) fn sync_code_lang_edit(&mut self, output: &mut EditorViewOutput) {
        let selected_code = self.selected_block.filter(|id| {
            self.block_by_id(*id)
                .is_some_and(|block| matches!(block.kind, BlockKind::CodeBlock { .. }))
        });
        if self.code_lang_edit.as_ref().map(|edit| edit.block) == selected_code {
            return;
        }
        if let Some(edit) = self.code_lang_edit.take() {
            self.commit_code_lang_buffer(output, edit.block, &edit.buffer);
        }
        if let Some(block_id) = selected_code {
            let buffer = self
                .block_by_id(block_id)
                .and_then(|block| match &block.kind {
                    BlockKind::CodeBlock { lang: Some(lang) } => Some(lang.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            self.code_lang_edit = Some(CodeLangEdit {
                block: block_id,
                buffer,
            });
        }
    }

    fn commit_code_lang_buffer(
        &mut self,
        output: &mut EditorViewOutput,
        block: BlockId,
        buffer: &str,
    ) -> bool {
        let Some(current) = self.block_by_id(block).and_then(|b| match &b.kind {
            BlockKind::CodeBlock { lang } => Some(lang.clone()),
            _ => None,
        }) else {
            return false;
        };
        let trimmed = buffer.trim();
        let next = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        };
        if current == next {
            return false;
        }
        let changed = self.apply_and_report(vec![Command::SetBlockKind {
            block,
            kind: BlockKind::CodeBlock { lang: next },
        }]);
        if changed {
            self.mark_doc_changed(output);
        }
        changed
    }

    /// 编辑代码块语言：Enter/失焦提交，Esc 取消；语言为空表示无语言标记。
    pub(crate) fn paint_code_lang_editor(
        &mut self,
        ui: &mut Ui,
        content_rect: Rect,
        text_left: f32,
        output: &mut EditorViewOutput,
    ) {
        let Some(edit) = self.code_lang_edit.as_ref() else {
            return;
        };
        let block_id = edit.block;
        if self.selected_block != Some(block_id) {
            return;
        }
        let Some(block) = self.block_by_id(block_id) else {
            self.code_lang_edit = None;
            return;
        };
        if !matches!(block.kind, BlockKind::CodeBlock { .. }) {
            return;
        }
        let Some(top) = self.layout_cache.block_top(block_id) else {
            return;
        };
        let line_height = self.style.line_height;
        let code_font = self.style.code_font_size;
        let text_color = self.render_style.text_primary;
        let prefix_w = ui
            .painter()
            .layout_no_wrap(
                "```".to_owned(),
                FontId::monospace(code_font),
                self.render_style.text_secondary,
            )
            .size()
            .x;
        let x = text_left + render::text_offset_x(block) + prefix_w;
        let y = content_rect.top() + top;
        let max_w = (content_rect.right() - x - 8.0).max(60.0);
        let rect = Rect::from_min_size(pos2(x, y), vec2(max_w.min(220.0), line_height));
        let edit_id = lang_editor_id(block_id);
        let response = {
            let edit = self.code_lang_edit.as_mut().expect("checked above");
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.add_sized(
                        rect.size(),
                        TextEdit::singleline(&mut edit.buffer)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .hint_text("language")
                            .font(FontId::monospace(code_font))
                            .text_color(text_color),
                    )
                },
            )
            .inner
        };
        let escape = response.has_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape {
            // 放弃本次语言编辑，保留原语言；下一次选中态会重新从块读取。
            self.code_lang_edit = None;
            self.request_focus();
            return;
        }
        let enter = response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter || response.lost_focus() {
            let Some(edit) = self.code_lang_edit.take() else {
                return;
            };
            self.commit_code_lang_buffer(output, edit.block, &edit.buffer);
            self.request_focus();
        }
    }
}
