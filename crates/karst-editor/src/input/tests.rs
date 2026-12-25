use super::*;
use karst_core::{BlockId, BlockKind, CalloutKind, Cursor};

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

fn cur(id: u64, offset: usize) -> Cursor {
    Cursor {
        block: BlockId(id),
        offset,
    }
}

fn ctx<'a>(block: &'a Block, cursor: &'a Cursor) -> InputContext<'a> {
    InputContext {
        block,
        cursor,
        selection: None,
        at_block_start: cursor.offset == 0,
        new_block_id: None,
        prev_block: None,
    }
}

fn translate(block: &Block, offset: usize, input: EditorInput) -> Option<Vec<Command>> {
    let c = cur(block.id.0, offset);
    let context = ctx(block, &c);
    translate_input(&context, input)
}

#[test]
fn plain_char_inserts_text_command() {
    let b = para(1, "ab");
    assert_eq!(
        translate(&b, 1, EditorInput::Char('X')),
        Some(vec![Command::InsertText {
            at: cur(1, 1),
            text: "X".to_owned()
        }])
    );
    assert_eq!(
        translate(&b, 1, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 1),
            text: " ".to_owned()
        }])
    );
}

#[test]
fn space_after_hash_turns_paragraph_into_heading_1() {
    let b = para(1, "#");
    let cmds = translate(&b, 1, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(1)
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 1)
            }
        ]
    );
}

#[test]
fn hash_counts_two_to_six_map_to_heading_levels() {
    for n in 2..=6usize {
        let b = para(1, &"#".repeat(n));
        let cmds = translate(&b, n, EditorInput::Char(' ')).unwrap();
        assert_eq!(cmds.len(), 2, "n={n}");
        assert_eq!(
            cmds[0],
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(n as u8)
            }
        );
        assert_eq!(
            cmds[1],
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, n)
            }
        );
    }
}

#[test]
fn space_after_marker_at_block_start_converts_existing_tail_text() {
    // 先输入正文 "hello"，再在行首补 "##"，光标位于 "##" 后；
    // 输入空格应把行首标记转为 Heading(2)，保留后面的正文。
    let b = para(1, "##hello");
    let cmds = translate(&b, 2, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(2)
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 2)
            }
        ]
    );
}

#[test]
fn backspace_at_heading_start_demotes_to_paragraph() {
    let b = block(1, BlockKind::Heading(3), "标题");
    assert_eq!(
        translate(&b, 0, EditorInput::Backspace),
        Some(vec![Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Paragraph
        }])
    );
}

#[test]
fn backspace_at_list_item_start_demotes_to_paragraph() {
    for kind in [
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        BlockKind::ListItem {
            ordered: true,
            indent: 2,
            number: 3,
            checked: None,
        },
    ] {
        let b = block(1, kind, "item");
        assert_eq!(
            translate(&b, 0, EditorInput::Backspace),
            Some(vec![Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Paragraph
            }])
        );
    }
}

#[test]
fn seven_hashes_do_not_trigger_heading() {
    let b = para(1, "#######");
    assert_eq!(
        translate(&b, 7, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 7),
            text: " ".to_owned()
        }])
    );
}

#[test]
fn dash_and_star_space_map_to_unordered_list_item() {
    for marker in ["-", "*"] {
        let b = para(1, marker);
        let cmds = translate(&b, 1, EditorInput::Char(' ')).unwrap();
        assert_eq!(
            cmds,
            vec![
                Command::SetBlockKind {
                    block: BlockId(1),
                    kind: BlockKind::ListItem {
                        ordered: false,
                        indent: 0,
                        number: 0,
                        checked: None,
                    }
                },
                Command::DeleteRange {
                    start: cur(1, 0),
                    end: cur(1, 1)
                }
            ]
        );
    }
}

#[test]
fn empty_ordered_list_item_switches_to_unordered_preserving_indent() {
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 2,
            checked: None,
        },
        "-",
    );
    let cmds = translate(&b, 1, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::ListItem {
                    ordered: false,
                    indent: 1,
                    number: 0,
                    checked: None,
                }
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 1)
            }
        ]
    );
}

#[test]
fn empty_unordered_list_item_switches_to_ordered_with_start_number() {
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 2,
            number: 0,
            checked: None,
        },
        "3.",
    );
    let cmds = translate(&b, 2, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::ListItem {
                    ordered: true,
                    indent: 2,
                    number: 3,
                    checked: None,
                }
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 2)
            }
        ]
    );
}

#[test]
fn list_item_type_switch_preserves_existing_text() {
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 2,
            checked: None,
        },
        "-hello",
    );
    let cmds = translate(&b, 1, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::ListItem {
                    ordered: false,
                    indent: 1,
                    number: 0,
                    checked: None,
                }
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 1)
            }
        ]
    );
}

#[test]
fn same_list_type_marker_is_not_converted() {
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        "-",
    );
    assert_eq!(
        translate(&b, 1, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 1),
            text: " ".to_owned()
        }])
    );
}

#[test]
fn quote_marker_maps_to_quote() {
    let b = para(1, ">");
    let cmds = translate(&b, 1, EditorInput::Char(' ')).unwrap();
    assert_eq!(
        cmds,
        vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Quote { callout: None }
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 1)
            }
        ]
    );
}

#[test]
fn ordered_list_markers_map_to_ordered_list_item() {
    for marker in ["1.", "12."] {
        let b = para(1, marker);
        let n = marker.chars().count();
        let number: u64 = marker.trim_end_matches('.').parse().unwrap();
        let cmds = translate(&b, n, EditorInput::Char(' ')).unwrap();
        assert_eq!(
            cmds,
            vec![
                Command::SetBlockKind {
                    block: BlockId(1),
                    kind: BlockKind::ListItem {
                        ordered: true,
                        indent: 0,
                        number,
                        checked: None,
                    }
                },
                Command::DeleteRange {
                    start: cur(1, 0),
                    end: cur(1, n)
                }
            ],
            "marker={marker}"
        );
    }
}

#[test]
fn non_list_markers_fall_back_to_plain_space() {
    for marker in ["a.", ".", "-x", "+", "1", "1.x"] {
        let b = para(1, marker);
        let n = marker.chars().count();
        assert_eq!(
            translate(&b, n, EditorInput::Char(' ')),
            Some(vec![Command::InsertText {
                at: cur(1, n),
                text: " ".to_owned()
            }]),
            "marker={marker}"
        );
    }
}

#[test]
fn markers_only_trigger_in_paragraph_at_block_end() {
    // 非 Paragraph 不触发
    for kind in [
        BlockKind::Heading(1),
        BlockKind::CodeBlock { lang: None },
        BlockKind::Quote { callout: None },
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
    ] {
        let b = block(1, kind, "#");
        assert_eq!(
            translate(&b, 1, EditorInput::Char(' ')),
            Some(vec![Command::InsertText {
                at: cur(1, 1),
                text: " ".to_owned()
            }])
        );
    }
    // 光标不在块尾不触发
    let b = para(1, "#");
    assert_eq!(
        translate(&b, 0, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 0),
            text: " ".to_owned()
        }])
    );
    // 文本不恰为标记不触发
    let b = para(1, "#x");
    assert_eq!(
        translate(&b, 2, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 2),
            text: " ".to_owned()
        }])
    );
    let b = para(1, "x#");
    assert_eq!(
        translate(&b, 2, EditorInput::Char(' ')),
        Some(vec![Command::InsertText {
            at: cur(1, 2),
            text: " ".to_owned()
        }])
    );
}

#[test]
fn enter_in_text_blocks_splits() {
    for kind in [
        BlockKind::Paragraph,
        BlockKind::Heading(2),
        BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 1,
            checked: None,
        },
    ] {
        let b = block(1, kind, "hello");
        assert_eq!(
            translate(&b, 5, EditorInput::Enter),
            Some(vec![Command::SplitBlock { at: cur(1, 5) }])
        );
    }
}

#[test]
fn enter_in_code_block_inserts_newline() {
    let b = block(
        1,
        BlockKind::CodeBlock {
            lang: Some("rs".into()),
        },
        "fn f() {",
    );
    assert_eq!(
        translate(&b, 7, EditorInput::Enter),
        Some(vec![Command::InsertText {
            at: cur(1, 7),
            text: "\n".to_owned()
        }])
    );
}

#[test]
fn enter_on_divider_does_nothing() {
    let b = block(1, BlockKind::Divider, "");
    assert_eq!(translate(&b, 0, EditorInput::Enter), None);
}

#[test]
fn enter_on_code_fence_converts_to_code_block_without_lang() {
    let b = para(1, "```");
    assert_eq!(
        translate(&b, 3, EditorInput::Enter),
        Some(vec![
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 3)
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::CodeBlock { lang: None }
            }
        ])
    );
}

#[test]
fn enter_on_code_fence_with_lang_sets_lang() {
    let b = para(1, "```rust");
    assert_eq!(
        translate(&b, 7, EditorInput::Enter),
        Some(vec![
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 7)
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::CodeBlock {
                    lang: Some("rust".to_owned())
                }
            }
        ])
    );
}

#[test]
fn code_fence_conversion_requires_paragraph_and_cursor_at_end() {
    // 非 Paragraph：不转换，走普通 SplitBlock
    let b = block(1, BlockKind::Heading(1), "```rust");
    assert_eq!(
        translate(&b, 7, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: cur(1, 7) }])
    );
    // 光标不在块尾
    let b = para(1, "```rust");
    assert_eq!(
        translate(&b, 3, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: cur(1, 3) }])
    );
}

#[test]
fn dashed_line_becomes_divider_and_auto_inserts_empty_paragraph() {
    for marker in ["---", "***"] {
        let b = para(1, marker);
        let c = cur(1, 3);
        let context = InputContext {
            block: &b,
            cursor: &c,
            selection: None,
            at_block_start: false,
            new_block_id: Some(BlockId(50)),
            prev_block: None,
        };
        let cmds = translate_input(&context, EditorInput::Enter).unwrap();
        assert_eq!(
            cmds,
            vec![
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
                    block: Block {
                        id: BlockId(50),
                        kind: BlockKind::Paragraph,
                        text: String::new()
                    }
                }
            ],
            "marker={marker}"
        );
    }
}

#[test]
fn divider_without_new_block_id_omits_auto_paragraph() {
    let b = para(1, "---");
    let cmds = translate(&b, 3, EditorInput::Enter).unwrap();
    assert_eq!(cmds.len(), 2);
    assert_eq!(
        cmds[1],
        Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Divider
        }
    );
}

#[test]
fn four_dashes_is_not_a_divider_shortcut() {
    let b = para(1, "----");
    assert_eq!(
        translate(&b, 4, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: cur(1, 4) }])
    );
}

#[test]
fn backspace_mid_text_deletes_previous_char() {
    let b = para(1, "abc");
    assert_eq!(
        translate(&b, 2, EditorInput::Backspace),
        Some(vec![Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 2)
        }])
    );
}

#[test]
fn backspace_at_block_start_merges_into_previous_block() {
    let prev = para(1, "prev");
    let b = para(2, "curr");
    let c = cur(2, 0);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: true,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    assert_eq!(
        translate_input(&context, EditorInput::Backspace),
        Some(vec![Command::MergeBlock { block: BlockId(1) }])
    );
}

#[test]
fn backspace_at_first_block_start_does_nothing() {
    let b = para(2, "first");
    assert_eq!(translate(&b, 0, EditorInput::Backspace), None);
}

#[test]
fn backspace_after_divider_removes_the_divider_instead_of_merging() {
    let prev = block(1, BlockKind::Divider, "");
    let b = para(2, "text");
    let c = cur(2, 0);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: Some(&Selection {
            anchor: cur(2, 0),
            focus: cur(2, 0),
        }),
        at_block_start: true,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    // 有选区：不产生命令
    assert_eq!(translate_input(&context, EditorInput::Backspace), None);

    let context = InputContext {
        selection: None,
        ..context
    };
    assert_eq!(
        translate_input(&context, EditorInput::Backspace),
        Some(vec![Command::DeleteBlock { block: BlockId(1) }])
    );
}

#[test]
fn backspace_at_start_of_divider_after_paragraph_merges_into_paragraph() {
    let prev = para(1, "text");
    let b = block(2, BlockKind::Divider, "");
    let c = cur(2, 0);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: true,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    assert_eq!(
        translate_input(&context, EditorInput::Backspace),
        Some(vec![Command::MergeBlock { block: BlockId(1) }])
    );
}

#[test]
fn backspace_between_two_dividers_deletes_current_divider() {
    let prev = block(1, BlockKind::Divider, "");
    let b = block(2, BlockKind::Divider, "");
    let c = cur(2, 0);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: true,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    assert_eq!(
        translate_input(&context, EditorInput::Backspace),
        Some(vec![Command::DeleteBlock { block: BlockId(2) }])
    );
}

#[test]
fn delete_mid_deletes_next_char_and_at_end_returns_none() {
    let b = para(1, "abc");
    assert_eq!(
        translate(&b, 1, EditorInput::Delete),
        Some(vec![Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 2)
        }])
    );
    assert_eq!(translate(&b, 3, EditorInput::Delete), None);
}

#[test]
fn selection_present_returns_none_for_editing_inputs() {
    let b = para(1, "abc");
    let c = cur(1, 1);
    let sel = Selection {
        anchor: cur(1, 0),
        focus: cur(1, 2),
    };
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: Some(&sel),
        at_block_start: false,
        new_block_id: None,
        prev_block: None,
    };
    for input in [
        EditorInput::Char('x'),
        EditorInput::Enter,
        EditorInput::Backspace,
        EditorInput::Delete,
    ] {
        assert_eq!(translate_input(&context, input), None, "input={input:?}");
    }
}

#[test]
fn mismatched_cursor_block_or_out_of_bounds_offset_returns_none() {
    let b = para(1, "abc");
    let wrong_block = cur(2, 0);
    let context = ctx(&b, &wrong_block);
    assert_eq!(translate_input(&context, EditorInput::Char('x')), None);

    let too_far = cur(1, 4);
    let context = ctx(&b, &too_far);
    assert_eq!(translate_input(&context, EditorInput::Char('x')), None);
}

#[test]
fn char_offset_is_counted_in_chars_not_bytes() {
    // "你好" = 6 字节 2 个 char；offset 1 是第二个字符前
    let b = para(1, "你好");
    assert_eq!(
        translate(&b, 1, EditorInput::Backspace),
        Some(vec![Command::DeleteRange {
            start: cur(1, 0),
            end: cur(1, 1)
        }])
    );
}

#[test]
fn enter_on_pipe_header_row_converts_to_table_with_delimiter() {
    let b = para(1, "| a | b |");
    assert_eq!(
        translate(&b, 9, EditorInput::Enter),
        Some(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Table,
            },
            Command::InsertText {
                at: cur(1, 9),
                text: "\n| --- | --- |\n|  |  |".to_owned(),
            },
        ])
    );
}

#[test]
fn enter_on_three_pipes_creates_two_column_table() {
    let b = para(1, "|||");
    assert_eq!(
        translate(&b, 3, EditorInput::Enter),
        Some(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Table,
            },
            Command::InsertText {
                at: cur(1, 3),
                text: "\n| --- | --- |\n|  |  |".to_owned(),
            },
        ])
    );
}

#[test]
fn enter_on_separator_row_after_header_merges_into_table() {
    let prev = para(1, "| a | b |");
    let b = para(2, "|---|---|");
    let c = cur(2, 9);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: false,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    assert_eq!(
        translate_input(&context, EditorInput::Enter),
        Some(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Table,
            },
            Command::InsertText {
                at: cur(1, 9),
                text: "\n|---|---|\n|  |  |".to_owned(),
            },
            Command::DeleteBlock { block: BlockId(2) },
            Command::InsertText {
                at: cur(1, 27),
                text: String::new(),
            },
        ])
    );
}

#[test]
fn enter_on_table_trailing_empty_line_exits_to_paragraph() {
    let b = block(1, BlockKind::Table, "| a | b |\n|---|---|\n| 1 | 2 |\n");
    let c = cur(1, b.text.chars().count());
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: false,
        new_block_id: Some(BlockId(99)),
        prev_block: None,
    };
    assert_eq!(
        translate_input(&context, EditorInput::Enter),
        Some(vec![
            Command::DeleteRange {
                start: cur(1, b.text.chars().count() - 1),
                end: c,
            },
            Command::InsertBlock {
                after: Some(BlockId(1)),
                block: Block {
                    id: BlockId(99),
                    kind: BlockKind::Paragraph,
                    text: String::new(),
                },
            },
        ])
    );
}

#[test]
fn enter_on_table_without_trailing_empty_line_inserts_newline() {
    let b = block(1, BlockKind::Table, "| a | b |\n|---|---|\n| 1 | 2 |");
    assert_eq!(
        translate(&b, b.text.chars().count(), EditorInput::Enter),
        Some(vec![Command::InsertText {
            at: cur(1, b.text.chars().count()),
            text: "\n".to_owned(),
        }])
    );
}

#[test]
fn enter_on_pipe_text_without_outer_pipes_does_not_auto_convert() {
    let b = para(1, "a | b");
    assert_eq!(
        translate(&b, 5, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: cur(1, 5) }])
    );
}

#[test]
fn enter_on_separator_without_header_does_not_merge() {
    let prev = para(1, "hello");
    let b = para(2, "|---|---|");
    let c = cur(2, 9);
    let context = InputContext {
        block: &b,
        cursor: &c,
        selection: None,
        at_block_start: false,
        new_block_id: None,
        prev_block: Some(&prev),
    };
    assert_eq!(
        translate_input(&context, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: c }])
    );
}

#[test]
fn space_after_task_marker_sets_task_checked_state() {
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 2,
            number: 0,
            checked: None,
        },
        "[ ]",
    );
    assert_eq!(
        translate(&b, 3, EditorInput::Char(' ')),
        Some(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::ListItem {
                    ordered: false,
                    indent: 2,
                    number: 0,
                    checked: Some(false),
                },
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 3),
            },
        ])
    );
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        "[x]",
    );
    assert_eq!(
        translate(&b, 3, EditorInput::Char(' ')),
        Some(vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::ListItem {
                    ordered: false,
                    indent: 0,
                    number: 0,
                    checked: Some(true),
                },
            },
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 3),
            },
        ])
    );
}

#[test]
fn enter_after_callout_tag_converts_quote_or_paragraph_to_callout() {
    let quote = block(1, BlockKind::Quote { callout: None }, "[!NOTE]");
    assert_eq!(
        translate(&quote, 7, EditorInput::Enter),
        Some(vec![
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 7),
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Quote {
                    callout: Some(CalloutKind::Note),
                },
            },
        ])
    );
    let para_block = block(1, BlockKind::Paragraph, "> [!WARNING]");
    assert_eq!(
        translate(&para_block, 12, EditorInput::Enter),
        Some(vec![
            Command::DeleteRange {
                start: cur(1, 0),
                end: cur(1, 12),
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Quote {
                    callout: Some(CalloutKind::Warning),
                },
            },
        ])
    );
}

#[test]
fn backspace_at_callout_or_quote_start_demotes_to_paragraph() {
    for kind in [
        BlockKind::Quote { callout: None },
        BlockKind::Quote {
            callout: Some(CalloutKind::Warning),
        },
    ] {
        let b = block(1, kind, "content");
        assert_eq!(
            translate(&b, 0, EditorInput::Backspace),
            Some(vec![Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Paragraph,
            }])
        );
    }
}

#[test]
fn enter_in_quote_or_callout_inserts_newline() {
    for kind in [
        BlockKind::Quote { callout: None },
        BlockKind::Quote {
            callout: Some(CalloutKind::Warning),
        },
    ] {
        let b = block(1, kind.clone(), "line one");
        assert_eq!(
            translate(&b, 8, EditorInput::Enter),
            Some(vec![Command::InsertText {
                at: cur(1, 8),
                text: "\n".to_owned(),
            }]),
            "kind={kind:?}"
        );
        let b = block(1, kind, "line one");
        assert_eq!(
            translate(&b, 4, EditorInput::Enter),
            Some(vec![Command::InsertText {
                at: cur(1, 4),
                text: "\n".to_owned(),
            }])
        );
        let b = block(1, BlockKind::Quote { callout: None }, "line1\nline2");
        assert_eq!(
            translate(&b, 6, EditorInput::Enter),
            Some(vec![Command::InsertText {
                at: cur(1, 6),
                text: "\n".to_owned(),
            }])
        );
    }
}

#[test]
fn enter_on_trailing_empty_line_in_quote_exits_to_paragraph() {
    for kind in [
        BlockKind::Quote { callout: None },
        BlockKind::Quote {
            callout: Some(CalloutKind::Note),
        },
    ] {
        let b = block(1, kind.clone(), "line\n");
        assert_eq!(
            translate(&b, 5, EditorInput::Enter),
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
            "kind={kind:?}"
        );
        let b = block(1, kind.clone(), "");
        assert_eq!(
            translate(&b, 0, EditorInput::Enter),
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
            "kind={kind:?}"
        );
        let b = block(1, kind.clone(), "\n");
        assert_eq!(
            translate(&b, 1, EditorInput::Enter),
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
            "kind={kind:?}"
        );
    }
}

#[test]
fn backspace_at_second_line_start_in_quote_merges_previous_line() {
    for kind in [
        BlockKind::Quote { callout: None },
        BlockKind::Quote {
            callout: Some(CalloutKind::Tip),
        },
    ] {
        let b = block(1, kind, "line1\nline2");
        assert_eq!(
            translate(&b, 6, EditorInput::Backspace),
            Some(vec![Command::DeleteRange {
                start: cur(1, 5),
                end: cur(1, 6),
            }])
        );
    }
}

#[test]
fn enter_on_empty_list_item_exits_item_state() {
    for kind in [
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 3,
            checked: None,
        },
        BlockKind::ListItem {
            ordered: false,
            indent: 2,
            number: 0,
            checked: Some(false),
        },
    ] {
        let b = block(1, kind.clone(), "");
        assert_eq!(
            translate(&b, 0, EditorInput::Enter),
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
            "kind={kind:?}"
        );
    }
    // 非空列表项仍拆分并延续列表状态。
    let b = block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 1,
            number: 0,
            checked: Some(true),
        },
        "task",
    );
    assert_eq!(
        translate(&b, 4, EditorInput::Enter),
        Some(vec![Command::SplitBlock { at: cur(1, 4) }])
    );
}

#[test]
fn enter_policy_matrix_across_block_kinds() {
    let list_item = BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: None,
    };
    let cases: Vec<(BlockKind, &str, usize, Option<Vec<Command>>)> = vec![
        (
            BlockKind::Paragraph,
            "a",
            1,
            Some(vec![Command::SplitBlock { at: cur(1, 1) }]),
        ),
        (
            BlockKind::Heading(2),
            "a",
            1,
            Some(vec![Command::SplitBlock { at: cur(1, 1) }]),
        ),
        (
            BlockKind::CodeBlock { lang: None },
            "a",
            1,
            Some(vec![Command::InsertText {
                at: cur(1, 1),
                text: "\n".to_owned(),
            }]),
        ),
        (
            BlockKind::Quote { callout: None },
            "a",
            1,
            Some(vec![Command::InsertText {
                at: cur(1, 1),
                text: "\n".to_owned(),
            }]),
        ),
        (
            BlockKind::Quote { callout: None },
            "a\n",
            2,
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
        ),
        (
            BlockKind::Quote {
                callout: Some(CalloutKind::Warning),
            },
            "",
            0,
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
        ),
        (
            list_item.clone(),
            "a",
            1,
            Some(vec![Command::SplitBlock { at: cur(1, 1) }]),
        ),
        (
            list_item,
            "",
            0,
            Some(vec![Command::ExitBlock { block: BlockId(1) }]),
        ),
        (BlockKind::Divider, "", 0, None),
    ];
    for (kind, text, offset, expected) in cases {
        let b = block(1, kind.clone(), text);
        assert_eq!(
            translate(&b, offset, EditorInput::Enter),
            expected,
            "kind={kind:?} text={text:?} offset={offset}"
        );
    }
}
