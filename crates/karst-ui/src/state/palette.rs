//! 命令面板（M5）：Ctrl/Cmd+P 打开，过滤并执行应用命令或切换笔记。

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, Key, Modifiers};
use karst_core::NoteSummary;

use crate::backend::Backend;
use crate::widgets;

use super::persistence::save_current_note;
use super::{ToastLevel, UiState};

#[derive(Clone, Debug, PartialEq, Eq)]
enum PaletteAction {
    NewNote,
    NewNotebook,
    NoteProperties,
    RenameNote,
    DeleteNote,
    Settings,
    Help,
    Save,
    ToggleTheme,
    Undo,
    Redo,
    CleanOrphans,
    AiProposal,
    ToggleAiPanel,
    RemoveAiMarkers,
    OpenNote(PathBuf),
}

#[derive(Clone, Debug)]
struct PaletteEntry {
    label: String,
    action: PaletteAction,
}

/// 命令面板最多显示的匹配笔记条数（其余用“还有 N 篇”提示，避免大列表）。
const MAX_PALETTE_NOTE_MATCHES: usize = 8;

/// 返回 `(可选条目, 匹配笔记总数)`；空查询只返回命令，不罗列全部笔记。
fn palette_entries(state: &UiState) -> (Vec<PaletteEntry>, usize) {
    let query = state.palette_query.trim().to_lowercase();
    let compact_query: String = query.chars().filter(|c| !c.is_whitespace()).collect();
    let matches = |text: &str| {
        if query.is_empty() || text.to_lowercase().contains(&query) {
            return true;
        }
        // 忽略空格匹配：例如输入 "AI排版" 也能命中 "AI 排版建议"。
        let compact: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        !compact_query.is_empty() && compact.contains(&compact_query)
    };
    let mut entries = Vec::new();
    let commands = [
        ("新建笔记", "创建一篇空笔记并打开", PaletteAction::NewNote),
        (
            "新建笔记本",
            "创建带图标的笔记本文件夹",
            PaletteAction::NewNotebook,
        ),
        (
            "笔记属性",
            "编辑标题、标签与来源 URL",
            PaletteAction::NoteProperties,
        ),
        ("重命名标题", "修改当前笔记标题", PaletteAction::RenameNote),
        (
            "删除笔记",
            "把当前笔记移入垃圾箱（需确认）",
            PaletteAction::DeleteNote,
        ),
        ("设置", "打开外观与笔记设置", PaletteAction::Settings),
        (
            "帮助与快捷键",
            "查看已实现快捷键与帮助",
            PaletteAction::Help,
        ),
        ("保存", "保存当前笔记", PaletteAction::Save),
        ("切换主题", "切换亮色/暗色主题", PaletteAction::ToggleTheme),
        ("撤销", "撤销上一步编辑", PaletteAction::Undo),
        ("重做", "重做上一步编辑", PaletteAction::Redo),
        (
            "清理孤儿附件",
            "扫描未被笔记引用的附件并手动确认删除",
            PaletteAction::CleanOrphans,
        ),
        (
            "AI 排版建议",
            "为当前笔记生成排版建议（需先在设置中配置 Ollama 或远程 API）",
            PaletteAction::AiProposal,
        ),
        (
            "AI 提案面板",
            "打开/收起右侧 AI 提案面板（Ctrl/Cmd+Shift+\\）",
            PaletteAction::ToggleAiPanel,
        ),
        (
            "移除当前笔记的 AI 标记",
            "删除所有块末尾的 <!-- karst:ai --> 标记（可撤销）",
            PaletteAction::RemoveAiMarkers,
        ),
    ];
    for (label, hint, action) in commands {
        if matches(label) || matches(hint) {
            entries.push(PaletteEntry {
                label: format!("{label}  ·  {hint}"),
                action,
            });
        }
    }
    if query.is_empty() {
        return (entries, 0);
    }
    // 只有输入查询后才搜索笔记；按“标题/笔记本优先、文件名其次”排序并限量，
    // 避免几百/几千篇笔记时列表不可用。
    let mut matched_notes: Vec<(bool, &NoteSummary, String)> = Vec::new();
    for note in &state.note_list {
        let title = if note.title.trim().is_empty() {
            "无标题笔记"
        } else {
            note.title.as_str()
        };
        let display = super::format::note_display_title(note.notebook.as_deref(), title);
        let file_name = note
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let title_hit = matches(title) || matches(&display);
        if title_hit || matches(file_name) {
            matched_notes.push((!title_hit, note, display));
        }
    }
    let total = matched_notes.len();
    matched_notes.sort_by_key(|(path_only, _, _)| *path_only);
    for (_, note, display) in matched_notes.into_iter().take(MAX_PALETTE_NOTE_MATCHES) {
        entries.push(PaletteEntry {
            label: format!("打开笔记：{display}"),
            action: PaletteAction::OpenNote(note.path.clone()),
        });
    }
    (entries, total)
}

/// 处理 Ctrl/Cmd+P 打开命令面板（编辑器处理按键前调用）。
pub(crate) fn handle_palette_shortcut(
    ctx: &Context,
    _backend: &Arc<dyn Backend>,
    state: &mut UiState,
) {
    let toggle = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P));
    if toggle {
        if state.palette_open {
            state.palette_open = false;
        } else {
            state.open_palette();
        }
    }
}

/// 命令面板打开时的键盘导航（Esc 由统一 Modal 处理）。
pub(crate) fn handle_palette_modal_keys(
    ctx: &Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) {
    if !state.palette_open {
        return;
    }
    let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
    let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
    let entries = palette_entries(state).0;
    let len = entries.len();
    if len > 0 {
        if down {
            state.palette_selected = (state.palette_selected + 1) % len;
        }
        if up {
            state.palette_selected = state.palette_selected.saturating_sub(1);
        }
        state.palette_selected = state.palette_selected.min(len - 1);
    } else {
        state.palette_selected = 0;
    }
    let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    if enter && let Some(entry) = entries.get(state.palette_selected).cloned() {
        state.palette_open = false;
        state.editor.request_focus();
        run_palette_action(ctx, backend, state, entry.action);
    }
}

fn run_palette_action(
    ctx: &Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
    action: PaletteAction,
) {
    match action {
        PaletteAction::NewNote => {
            if let Err(e) = state.create_note(backend) {
                state.error_message = Some(format!("新建笔记失败：{e}"));
            }
        }
        PaletteAction::NewNotebook => state.open_new_notebook(),
        PaletteAction::NoteProperties => state.open_note_properties(),
        PaletteAction::RenameNote => {
            if let Some(id) = state.current_note_id.clone() {
                state.open_rename_note(id);
            }
        }
        PaletteAction::DeleteNote => {
            if let Some(id) = state.current_note_id.clone() {
                state.begin_delete_note(id);
            }
        }
        PaletteAction::Settings => {
            state.open_settings();
        }
        PaletteAction::Help => {
            state.open_help();
        }
        PaletteAction::Save => match save_current_note(backend, state) {
            Ok(()) => {
                state.dirty = false;
                state.last_doc_changed = None;
                state.push_toast("已保存", ToastLevel::Info);
            }
            Err(e) => state.error_message = Some(format!("保存失败：{e}")),
        },
        PaletteAction::ToggleTheme => state.toggle_theme(ctx),
        PaletteAction::Undo => match state.editor.undo() {
            Ok(Some(effects)) if effects.iter().any(|e| e.content_changed) => {
                state.mark_content_changed();
            }
            Ok(_) => {}
            Err(e) => state.error_message = Some(format!("撤销失败：{e}")),
        },
        PaletteAction::Redo => match state.editor.redo() {
            Ok(Some(effects)) if effects.iter().any(|e| e.content_changed) => {
                state.mark_content_changed();
            }
            Ok(_) => {}
            Err(e) => state.error_message = Some(format!("重做失败：{e}")),
        },
        PaletteAction::CleanOrphans => super::attachments::start_orphan_cleanup(backend, state),
        PaletteAction::AiProposal => state.request_ai_proposal(backend),
        PaletteAction::ToggleAiPanel => {
            state.right_panel_open = !state.right_panel_open;
        }
        PaletteAction::RemoveAiMarkers => {
            if let Err(e) = state.remove_ai_markers() {
                state.error_message = Some(e.to_string());
            }
        }
        PaletteAction::OpenNote(path) => {
            if let Err(e) = state.switch_note(backend, path) {
                state.error_message = Some(format!("打开笔记失败：{e}"));
            }
        }
    }
}

/// 渲染命令面板 Modal（在根 UI 之后调用，保证浮于编辑器/侧栏之上）。
pub(crate) fn render_palette(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if !state.palette_open {
        return;
    }
    let tokens = state.tokens.clone();
    let (entries, note_matches_total) = palette_entries(state);
    let len = entries.len();
    if len == 0 {
        state.palette_selected = 0;
    } else {
        state.palette_selected = state.palette_selected.min(len - 1);
    }
    let mut chosen: Option<PaletteAction> = None;
    let mut query_changed = false;
    let mut close = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_command_palette",
        "命令面板",
        560.0,
        true,
        |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.palette_query)
                    .id(egui::Id::unique("karst_palette_input"))
                    .hint_text("输入命令或笔记名...")
                    .desired_width(f32::INFINITY),
            );
            if state.palette_needs_focus {
                resp.request_focus();
                state.palette_needs_focus = false;
            }
            if resp.changed() {
                query_changed = true;
            }
            ui.add_space(8.0);
            if entries.is_empty() {
                ui.label(egui::RichText::new("无匹配结果").color(tokens.colors.text_tertiary));
                return;
            }
            // 弹窗固定宽 560，正文两侧各 20 内边距；预留滚动条与列表左内边距。
            let max_label_width = 478.0;
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (index, entry) in entries.iter().enumerate() {
                        let selected = index == state.palette_selected;
                        let mut shown = super::format::truncate_to_width(
                            ui.ctx(),
                            &entry.label,
                            egui::FontId::proportional(13.0),
                            max_label_width,
                        );
                        // 字体缺少 CJK 度量时按宽度截断可能失效；再加一层字符上限兜底。
                        const MAX_LABEL_CHARS: usize = 36;
                        if shown.chars().count() > MAX_LABEL_CHARS {
                            shown = shown.chars().take(MAX_LABEL_CHARS - 1).collect::<String>();
                            shown.push('…');
                        }
                        let resp = widgets::list_item(ui, &tokens, &shown, selected);
                        let resp = if shown != entry.label {
                            resp.on_hover_text(&entry.label)
                        } else {
                            resp
                        };
                        if resp.clicked() {
                            chosen = Some(entry.action.clone());
                        }
                    }
                });
            let hidden_notes = note_matches_total.saturating_sub(MAX_PALETTE_NOTE_MATCHES);
            if hidden_notes > 0 {
                ui.label(
                    egui::RichText::new(format!(
                        "还有 {hidden_notes} 篇匹配笔记，继续输入可缩小范围"
                    ))
                    .size(12.0)
                    .color(tokens.colors.text_tertiary),
                );
            }
            if state.palette_query.trim().is_empty() {
                ui.label(
                    egui::RichText::new("输入关键词可搜索笔记（标题/笔记本/文件名）")
                        .size(12.0)
                        .color(tokens.colors.text_tertiary),
                );
            }
        },
        |ui| {
            if widgets::button(ui, &tokens, "关闭", widgets::ButtonVariant::Secondary).clicked() {
                close = true;
            }
        },
    );
    if query_changed {
        // 查询变化后重新过滤，选中项回到第一条；下一帧生效。
        state.palette_selected = 0;
    }
    if response.close_requested || close {
        state.palette_open = false;
        state.editor.request_focus();
        return;
    }
    if let Some(action) = chosen {
        state.palette_open = false;
        state.editor.request_focus();
        run_palette_action(ctx, backend, state, action);
    }
}
