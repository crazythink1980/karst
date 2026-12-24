//! 表格单元格内联编辑（M5 收尾）。
//!
//! 表格默认渲染为网格；点击单元格进入单元格编辑（网格保持不变，活动单元格用
//! 单行编辑器覆盖），提交时把单元格内容替换为一个命令批次（撤销/journal 正常）。
//! 整表源码编辑仍保留为键盘/创建表格时的逃生通道。

use egui::{Key, Modifiers, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use karst_core::{BlockId, Command, Cursor, EditorSelectionSnapshot};

use crate::render;
use crate::rendered::RenderedPaint;

use super::{EditorView, EditorViewOutput};

/// 正在编辑的表格单元格。
#[derive(Clone, Debug)]
pub(crate) struct TableCellEdit {
    pub block: BlockId,
    pub row: usize,
    pub col: usize,
    /// 单元格内容在表格源码中的 char 范围（已去掉两侧空白）。
    pub char_start: usize,
    pub char_end: usize,
    /// 当前编辑中的原始 Markdown 单元格内容。
    pub buffer: String,
    /// 下一帧需要把焦点交给单元格编辑器。
    pub request_focus: bool,
}

fn cell_editor_id(edit: &TableCellEdit) -> egui::Id {
    egui::Id::unique(("karst_table_cell_editor", edit.block.0, edit.row, edit.col))
}

impl EditorView {
    /// 当前是否正在编辑表格单元格（供 IME 允许状态判断）。
    pub fn is_editing_table_cell(&self) -> bool {
        self.table_cell_edit.is_some()
    }

    /// 活动单元格的屏幕矩形（用于绘制覆盖编辑器与点击外部判断）。
    pub(crate) fn table_cell_edit_rect(&self, content_rect: Rect, text_left: f32) -> Option<Rect> {
        let edit = self.table_cell_edit.as_ref()?;
        let block = self.block_by_id(edit.block)?;
        let paint = self.rendered_paints.get(&edit.block)?;
        let RenderedPaint::Table(table) = paint else {
            return None;
        };
        let top = self.layout_cache.block_top(edit.block)?;
        let row = table.rows.get(edit.row)?;
        let col_x = *table.col_xs.get(edit.col)?;
        let col_width = row
            .cells
            .get(edit.col)
            .map(|cell| cell.col_width)
            .unwrap_or(0.0);
        let x_off = render::text_offset_x(block);
        Some(Rect::from_min_size(
            pos2(text_left + x_off + col_x, content_rect.top() + top + row.y),
            vec2(col_width, row.height),
        ))
    }

    /// 进入某个表格单元格的编辑态。
    pub(crate) fn begin_table_cell_edit(&mut self, block: BlockId, row: usize, col: usize) -> bool {
        let Some(paint) = self.rendered_paints.get(&block) else {
            return false;
        };
        let RenderedPaint::Table(table) = paint else {
            return false;
        };
        let Some(cell) = table.rows.get(row).and_then(|r| r.cells.get(col)) else {
            return false;
        };
        let Some(block_ref) = self.block_by_id(block) else {
            return false;
        };
        let chars: Vec<char> = block_ref.text.chars().collect();
        let start = cell.char_start.min(chars.len());
        let end = cell.char_end.min(chars.len()).max(start);
        let buffer: String = chars[start..end].iter().collect();
        self.table_cell_edit = Some(TableCellEdit {
            block,
            row,
            col,
            char_start: start,
            char_end: end,
            buffer,
            request_focus: true,
        });
        self.table_edit_source = None;
        self.pointer_anchor = None;
        self.pointer_gesture_consumed = true;
        self.session.set_cursor(EditorSelectionSnapshot {
            cursor: Some(Cursor {
                block,
                offset: start,
            }),
            selection: None,
        });
        true
    }

    /// 提交当前单元格编辑：以 `DeleteRange + InsertText` 批次替换单元格内容。
    pub(crate) fn commit_table_cell_edit(&mut self, output: &mut EditorViewOutput) -> bool {
        let Some(edit) = self.table_cell_edit.take() else {
            return false;
        };
        let Some(block) = self.block_by_id(edit.block) else {
            self.request_focus();
            return false;
        };
        let chars: Vec<char> = block.text.chars().collect();
        let start = edit.char_start.min(chars.len());
        let end = edit.char_end.min(chars.len()).max(start);
        let current: String = chars[start..end].iter().collect();
        let mut changed = false;
        if current != edit.buffer {
            changed = self.apply_and_report(vec![
                Command::DeleteRange {
                    start: Cursor {
                        block: edit.block,
                        offset: start,
                    },
                    end: Cursor {
                        block: edit.block,
                        offset: end,
                    },
                },
                Command::InsertText {
                    at: Cursor {
                        block: edit.block,
                        offset: start,
                    },
                    text: edit.buffer.clone(),
                },
            ]);
            if changed {
                self.mark_doc_changed(output);
                self.session.set_cursor(EditorSelectionSnapshot {
                    cursor: Some(Cursor {
                        block: edit.block,
                        offset: start + edit.buffer.chars().count(),
                    }),
                    selection: None,
                });
            }
        }
        self.request_focus();
        changed
    }

    /// 取消单元格编辑（不写入文档）。
    pub(crate) fn cancel_table_cell_edit(&mut self) {
        self.table_cell_edit = None;
        self.request_focus();
    }

    /// 表格块被删除/改成其它类型时清理单元格编辑状态。
    pub(crate) fn sync_table_cell_edit(&mut self) {
        if let Some(edit) = &self.table_cell_edit
            && !self.is_table_block(edit.block)
        {
            self.table_cell_edit = None;
        }
    }

    /// 绘制并驱动当前活动单元格的单行编辑器。
    pub(crate) fn paint_table_cell_editor(
        &mut self,
        ui: &mut Ui,
        content_rect: Rect,
        text_left: f32,
        output: &mut EditorViewOutput,
    ) {
        if self.table_cell_edit.is_none() {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.cancel_table_cell_edit();
            return;
        }
        let Some(edit) = self.table_cell_edit.as_ref() else {
            return;
        };
        let edit_id = cell_editor_id(edit);
        let request_focus = edit.request_focus;
        // 焦点已离开单元格编辑器（例如点击其它块/其它控件）：提交并退出。
        if !request_focus && !ui.memory(|m| m.has_focus(edit_id)) {
            self.commit_table_cell_edit(output);
            return;
        }
        let Some(rect) = self.table_cell_edit_rect(content_rect, text_left) else {
            self.table_cell_edit = None;
            return;
        };
        let bg = self.render_style.bg_content;
        let accent = self.render_style.accent;
        ui.painter().rect_filled(rect, 2.0, bg);
        ui.painter().rect_stroke(
            rect,
            2.0,
            Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
        // 编辑器覆盖整个单元格（含内边距），点击单元格任意位置都能保持焦点。
        let Some(edit) = self.table_cell_edit.as_mut() else {
            return;
        };
        let response = ui
            .scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.add_sized(
                        rect.size(),
                        egui::TextEdit::singleline(&mut edit.buffer)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(12, 8)),
                    )
                },
            )
            .inner;
        if edit.request_focus {
            response.request_focus();
            edit.request_focus = false;
        }
        if response.lost_focus() {
            self.commit_table_cell_edit(output);
        }
    }
}
