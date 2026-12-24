use super::*;
use egui::{Event, ImeEvent, Key, Modifiers};
use karst_core::{Block, BlockId, BlockKind, Document, Frontmatter, Selection};

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text: text.to_owned(),
    }
}

fn para(id: u64, text: &str) -> Block {
    block(id, BlockKind::Paragraph, text)
}

fn doc(blocks: Vec<Block>) -> Document {
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

fn cur(id: u64, offset: usize) -> Cursor {
    Cursor {
        block: BlockId(id),
        offset,
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn key_with(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn fresh_ime() -> ImeState {
    ImeState::new()
}

#[test]
fn single_char_text_inserts_via_insert_text() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_event(&Event::Text("x".into()), &d, &cur(1, 1), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 1),
            text: "x".to_owned()
        }])]
    );
}

#[test]
fn multi_char_text_is_a_single_insert_text_without_marker_interception() {
    // "#" 会触发拦截检查，但多字符 "##" 不逐 char 检查，直接插入整段文本
    let d = doc(vec![para(1, "")]);
    let mut ime = fresh_ime();
    let actions = translate_event(&Event::Text("你好".into()), &d, &cur(1, 0), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 0),
            text: "你好".to_owned()
        }])]
    );
    // 多字符包含 "#" 也不触发
    let actions = translate_event(&Event::Text("##".into()), &d, &cur(1, 0), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 0),
            text: "##".to_owned()
        }])]
    );
}

#[test]
fn space_after_hash_in_block_text_triggers_heading_shortcut() {
    // 文档当前块文本为 "#"、光标在块尾：输入空格 → 拦截为 SetBlockKind + DeleteRange
    let d = doc(vec![para(1, "#")]);
    let mut ime = fresh_ime();
    let actions = translate_event(&Event::Text(" ".into()), &d, &cur(1, 1), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(1)
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 1)
            }
        ])]
    );
    // 普通空格（文本不是标记）仍为 InsertText
    let d2 = doc(vec![para(1, "a")]);
    let actions = translate_event(&Event::Text(" ".into()), &d2, &cur(1, 1), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 1),
            text: " ".to_owned()
        }])]
    );
}

#[test]
fn enter_maps_to_translate_input_with_new_block_id() {
    let d = doc(vec![para(1, "---")]);
    let mut ime = fresh_ime();
    let actions = translate_event(
        &key(Key::Enter),
        &d,
        &cur(1, 3),
        Some(BlockId(50)),
        &mut ime,
    );
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 3)
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Divider
            },
            Command::InsertBlock {
                after: Some(BlockId(1)),
                block: block(50, BlockKind::Paragraph, "")
            }
        ])]
    );
    // 普通段落 Enter → SplitBlock
    let d2 = doc(vec![para(1, "ab")]);
    let actions = translate_event(&key(Key::Enter), &d2, &cur(1, 2), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::SplitBlock {
            at: cur(1, 2)
        }])]
    );
}

#[test]
fn enter_in_code_block_inserts_newline() {
    let d = doc(vec![block(1, BlockKind::CodeBlock { lang: None }, "fn f")]);
    let mut ime = fresh_ime();
    let actions = translate_event(&key(Key::Enter), &d, &cur(1, 4), None, &mut ime);
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 4),
            text: "\n".to_owned()
        }])]
    );
}

#[test]
fn backspace_and_delete_map_to_translate_input() {
    let d = doc(vec![para(1, "abc")]);
    let mut ime = fresh_ime();
    assert_eq!(
        translate_event(&key(Key::Backspace), &d, &cur(1, 2), None, &mut ime),
        vec![EditorAction::ApplyBatch(vec![Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 2)
        }])]
    );
    assert_eq!(
        translate_event(&key(Key::Delete), &d, &cur(1, 0), None, &mut ime),
        vec![EditorAction::ApplyBatch(vec![Command::DeleteRange {
            start: cur(1, 0),
            end: cur(1, 1)
        }])]
    );
    // Backspace 在首块块首 → 无动作
    assert!(translate_event(&key(Key::Backspace), &d, &cur(1, 0), None, &mut ime).is_empty());
    // Delete 在块尾 → 无动作
    assert!(translate_event(&key(Key::Delete), &d, &cur(1, 3), None, &mut ime).is_empty());
}

#[test]
fn arrow_keys_move_cursor_within_and_across_blocks_skipping_divider() {
    let d = doc(vec![
        para(1, "ab"),
        block(2, BlockKind::Divider, ""),
        para(3, "xyz"),
    ]);
    let mut ime = fresh_ime();
    // 块内左/右
    assert_eq!(
        translate_event(&key(Key::ArrowLeft), &d, &cur(1, 1), None, &mut ime),
        vec![EditorAction::SetCursor(cur(1, 0))]
    );
    assert_eq!(
        translate_event(&key(Key::ArrowRight), &d, &cur(1, 0), None, &mut ime),
        vec![EditorAction::SetCursor(cur(1, 1))]
    );
    // 块首左移：跳过 Divider？从块 3 开头左移应落到块 1（跳过 Divider）末尾
    assert_eq!(
        translate_event(&key(Key::ArrowLeft), &d, &cur(3, 0), None, &mut ime),
        vec![EditorAction::SetCursor(cur(1, 2))]
    );
    // 块尾右移：从块 1 末尾右移到下一个非 Divider 块开头
    assert_eq!(
        translate_event(&key(Key::ArrowRight), &d, &cur(1, 2), None, &mut ime),
        vec![EditorAction::SetCursor(cur(3, 0))]
    );
    // 文档首 block 左端 / 末 block 右端 → 无动作
    assert!(translate_event(&key(Key::ArrowLeft), &d, &cur(1, 0), None, &mut ime).is_empty());
    assert!(translate_event(&key(Key::ArrowRight), &d, &cur(3, 3), None, &mut ime).is_empty());
}

#[test]
fn vertical_arrows_emit_move_cursor_vertical() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    assert_eq!(
        translate_event(&key(Key::ArrowUp), &d, &cur(1, 1), None, &mut ime),
        vec![EditorAction::MoveCursorVertical { up: true }]
    );
    assert_eq!(
        translate_event(&key(Key::ArrowDown), &d, &cur(1, 1), None, &mut ime),
        vec![EditorAction::MoveCursorVertical { up: false }]
    );
    // 带修饰键的 Up/Down 仍交给 UI 层
    assert!(
        translate_event(
            &key_with(Key::ArrowUp, Modifiers::SHIFT),
            &d,
            &cur(1, 1),
            None,
            &mut ime
        )
        .is_empty()
    );
}

#[test]
fn modified_keys_are_left_for_ui_shortcut_layer() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    for (k, m) in [
        (Key::Z, Modifiers::CTRL),
        (Key::Y, Modifiers::CTRL),
        (Key::S, Modifiers::CTRL),
        (Key::S, Modifiers::COMMAND),
    ] {
        assert!(
            translate_event(&key_with(k, m), &d, &cur(1, 1), None, &mut ime).is_empty(),
            "{k:?} + {m:?} 应交给 UI 层"
        );
    }
}

#[test]
fn ime_preedit_updates_state_without_commands() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_event(
        &Event::Ime(ImeEvent::Preedit {
            text: "nihao".to_owned(),
            active_range_chars: Some(3..5),
        }),
        &d,
        &cur(1, 2),
        None,
        &mut ime,
    );
    assert!(actions.is_empty());
    assert!(ime.is_composing());
    assert_eq!(ime.preedit(), "nihao");
    // active_range_chars 是 char 偏移；取起点 3 作为 preedit cursor
    assert_eq!(ime.preedit_cursor(), Some(3));
    // 没有 active range → preedit_cursor 为 None
    let actions = translate_event(
        &Event::Ime(ImeEvent::Preedit {
            text: "ni".to_owned(),
            active_range_chars: None,
        }),
        &d,
        &cur(1, 2),
        None,
        &mut ime,
    );
    assert!(actions.is_empty());
    assert_eq!(ime.preedit_cursor(), None);
    // 空 preedit 取消组合
    let actions = translate_event(
        &Event::Ime(ImeEvent::Preedit {
            text: String::new(),
            active_range_chars: None,
        }),
        &d,
        &cur(1, 2),
        None,
        &mut ime,
    );
    assert!(actions.is_empty());
    assert!(!ime.is_composing());
}

#[test]
fn ime_commit_single_line_becomes_insert_text_command() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_event(
        &Event::Ime(ImeEvent::Commit("你好".to_owned())),
        &d,
        &cur(1, 2),
        None,
        &mut ime,
    );
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 2),
            text: "你好".to_owned()
        }])]
    );
    assert!(!ime.is_composing());
}

#[test]
fn ime_commit_with_newline_in_paragraph_inserts_directly() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_event(
        &Event::Ime(ImeEvent::Commit("a\nb".to_owned())),
        &d,
        &cur(1, 2),
        None,
        &mut ime,
    );
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 2),
            text: "a\nb".to_owned()
        }])]
    );

    // CodeBlock 允许含 \n → 直接一条 InsertText 命令
    let d2 = doc(vec![block(1, BlockKind::CodeBlock { lang: None }, "")]);
    let actions = translate_event(
        &Event::Ime(ImeEvent::Commit("a\nb".to_owned())),
        &d2,
        &cur(1, 0),
        None,
        &mut ime,
    );
    assert_eq!(
        actions,
        vec![EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 0),
            text: "a\nb".to_owned()
        }])]
    );
}

#[test]
fn ime_delete_surrounding_is_ignored() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_event(
        &Event::Ime(ImeEvent::DeleteSurrounding {
            before_chars: 1,
            after_chars: 1,
        }),
        &d,
        &cur(1, 1),
        None,
        &mut ime,
    );
    assert!(actions.is_empty());
}

#[test]
fn other_events_are_ignored() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    for ev in [
        Event::PointerMoved(egui::pos2(10.0, 10.0)),
        Event::Copy,
        Event::Paste("x".to_owned()),
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
    ] {
        assert!(translate_event(&ev, &d, &cur(1, 1), None, &mut ime).is_empty());
    }
}

#[test]
fn translate_events_accumulates_actions_with_same_snapshot() {
    let d = doc(vec![para(1, "ab")]);
    let mut ime = fresh_ime();
    let actions = translate_events(
        &[Event::Text("x".into()), key(Key::ArrowLeft)],
        &d,
        &cur(1, 2),
        &mut ime,
    );
    assert_eq!(actions.len(), 2);
    assert_eq!(
        actions[0],
        EditorAction::ApplyBatch(vec![Command::InsertText {
            at: cur(1, 2),
            text: "x".to_owned()
        }])
    );
    assert_eq!(actions[1], EditorAction::SetCursor(cur(1, 1)));
}

#[test]
fn selection_bearing_context_is_not_applicable_here() {
    // 事件翻译层固定 selection: None（M1 无选区输入）；这里确认 translate_with_context
    // 不依赖外部 Selection。
    let d = doc(vec![para(1, "abc")]);
    assert!(translate_with_context(&d, &cur(1, 1), EditorInput::Char('x'), None).is_some());
    // 光标块不存在 → None
    assert!(translate_with_context(&d, &cur(99, 0), EditorInput::Char('x'), None).is_none());
    // 确认 Selection 类型仍可用（编译期占位）
    let _ = Selection {
        anchor: cur(1, 0),
        focus: cur(1, 1),
    };
}

#[test]
fn block_allows_newline_helper() {
    assert!(block_allows_newline(&block(
        1,
        BlockKind::CodeBlock { lang: None },
        ""
    )));
    assert!(block_allows_newline(&block(
        1,
        BlockKind::Quote { callout: None },
        ""
    )));
    assert!(block_allows_newline(&block(1, BlockKind::Table, "")));
    assert!(block_allows_newline(&para(1, "")));
    assert!(!block_allows_newline(&block(1, BlockKind::Heading(1), "")));
    assert!(!block_allows_newline(&block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        ""
    )));
}

#[test]
fn ctrl_shift_h_maps_to_highlight_shortcut() {
    assert_eq!(
        inline_format_shortcut(&key_with(Key::H, Modifiers::COMMAND | Modifiers::SHIFT)),
        Some(karst_core::InlineKind::Highlight)
    );
    assert_eq!(
        inline_format_shortcut(&key_with(Key::X, Modifiers::COMMAND | Modifiers::SHIFT)),
        Some(karst_core::InlineKind::Strikethrough)
    );
}
