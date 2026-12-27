use super::meta::MAX_META_KEY_BYTES;
use super::validation::char_count;
use super::*;
use karst_core::serde_json;
use karst_core::{Block, BlockKind, Frontmatter, format_rfc3339};

fn doc_with(blocks: Vec<Block>) -> Document {
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text: text.to_owned(),
    }
}

fn handler(blocks: Vec<Block>) -> DocHandler {
    DocHandler::new(doc_with(blocks), BlockIdAllocator::new(100))
}

fn toggle_handler(blocks: Vec<Block>) -> DocHandler {
    handler(blocks)
}

fn cur(id: u64, offset: usize) -> Cursor {
    Cursor {
        block: BlockId(id),
        offset,
    }
}

fn ids(h: &DocHandler) -> Vec<u64> {
    h.document().blocks.iter().map(|b| b.id.0).collect()
}

fn texts(h: &DocHandler) -> Vec<&str> {
    h.document()
        .blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect()
}

fn kinds(h: &DocHandler) -> Vec<BlockKind> {
    h.document().blocks.iter().map(|b| b.kind.clone()).collect()
}

fn assert_inv(h: &DocHandler) {
    assert!(
        check_invariants(h.document()).is_ok(),
        "{:?}",
        check_invariants(h.document())
    );
}

// ---------- InsertText ----------

#[test]
fn insert_text_basic_effect_and_inverse() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let cmd = Command::InsertText {
        at: cur(1, 1),
        text: "XY".to_owned(),
    };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["aXYb"]);
    assert_eq!(effect.cursor_hint, Some(cur(1, 3)));
    assert!(effect.content_changed);
    assert!(effect.created_blocks.is_empty() && effect.removed_blocks.is_empty());
    assert_eq!(
        h.invert(&cmd),
        Some(Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 3)
        })
    );
    assert_inv(&h);
}

#[test]
fn insert_text_uses_char_offsets_for_multibyte_text() {
    let mut h = toggle_handler(vec![para(1, "你好")]);
    let cmd = Command::InsertText {
        at: cur(1, 1),
        text: "🙂".to_owned(),
    };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["你🙂好"]);
    assert_eq!(effect.cursor_hint, Some(cur(1, 2)));
    assert_eq!(
        h.invert(&cmd),
        Some(Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 2)
        })
    );
}

#[test]
fn insert_text_empty_text_is_noop() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let updated_before = h.document().meta.updated;
    let cmd = Command::InsertText {
        at: cur(1, 1),
        text: String::new(),
    };
    let effect = h.apply(&cmd).unwrap();
    assert!(!effect.content_changed);
    assert_eq!(effect.cursor_hint, Some(cur(1, 1)));
    assert_eq!(texts(&h), vec!["ab"]);
    assert_eq!(h.document().meta.updated, updated_before);
    assert_eq!(h.invert(&cmd), None, "空逆序列不产生单条逆");
    assert!(!h.can_undo(), "无操作命令不得入撤销栈");
}

#[test]
fn insert_text_into_divider_is_rejected() {
    // Divider 没有可编辑文本（不变量 3）：任何 InsertText（含空文本、含换行）都拒绝
    for text in ["x", "", "\n"] {
        let mut h = handler(vec![block(1, BlockKind::Divider, "")]);
        let updated_before = h.document().meta.updated;
        let err = h
            .apply(&Command::InsertText {
                at: cur(1, 0),
                text: text.to_owned(),
            })
            .unwrap_err();
        assert!(
            matches!(err, KarstError::InvalidCommand { .. }),
            "text={text:?}"
        );
        assert_eq!(texts(&h), vec![""]);
        assert_eq!(kinds(&h), vec![BlockKind::Divider]);
        assert_eq!(h.document().meta.updated, updated_before);
        assert!(!h.can_undo());
        assert_inv(&h);
    }
}

#[test]
fn insert_text_newline_only_in_code_block_and_quote() {
    // Heading / ListItem 拒绝（Paragraph 自 M2.5 起允许硬换行）
    for kind in [
        BlockKind::Heading(1),
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
    ] {
        let mut h = handler(vec![block(1, kind.clone(), "ab")]);
        let err = h
            .apply(&Command::InsertText {
                at: cur(1, 2),
                text: "x\ny".to_owned(),
            })
            .unwrap_err();
        assert!(
            matches!(err, KarstError::InvalidCommand { .. }),
            "kind={kind:?}"
        );
        assert_eq!(texts(&h), vec!["ab"], "失败不得改文档");
        assert_inv(&h);
    }
    // Paragraph / CodeBlock / Quote 允许
    for kind in [
        BlockKind::Paragraph,
        BlockKind::CodeBlock { lang: None },
        BlockKind::Quote { callout: None },
    ] {
        let mut h = handler(vec![block(1, kind, "ab")]);
        let effect = h
            .apply(&Command::InsertText {
                at: cur(1, 1),
                text: "\n".to_owned(),
            })
            .unwrap();
        assert_eq!(texts(&h), vec!["a\nb"]);
        assert_eq!(effect.cursor_hint, Some(cur(1, 2)));
        assert_inv(&h);
    }
}

#[test]
fn cursor_errors_are_reported_without_panic() {
    let mut h = toggle_handler(vec![para(1, "abc")]);
    let err = h
        .apply(&Command::InsertText {
            at: cur(1, 4),
            text: "x".to_owned(),
        })
        .unwrap_err();
    assert_eq!(
        err,
        KarstError::CursorOutOfBounds {
            block: BlockId(1),
            offset: 4,
            len: 3
        }
    );
    let err = h
        .apply(&Command::InsertText {
            at: cur(99, 0),
            text: "x".to_owned(),
        })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(99) });
    assert_eq!(texts(&h), vec!["abc"]);
}

// ---------- DeleteRange ----------

#[test]
fn delete_range_same_block() {
    let mut h = toggle_handler(vec![para(1, "hello")]);
    let cmd = Command::DeleteRange {
        start: cur(1, 1),
        end: cur(1, 4),
    };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["ho"]);
    assert_eq!(effect.cursor_hint, Some(cur(1, 1)));
    assert!(effect.content_changed);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::InsertText {
            at: cur(1, 1),
            text: "ell".to_owned()
        })
    );
    assert_inv(&h);
}

#[test]
fn delete_range_empty_is_noop() {
    let mut h = toggle_handler(vec![para(1, "hello")]);
    let cmd = Command::DeleteRange {
        start: cur(1, 2),
        end: cur(1, 2),
    };
    let effect = h.apply(&cmd).unwrap();
    assert!(!effect.content_changed);
    assert_eq!(texts(&h), vec!["hello"]);
    assert_eq!(h.invert(&cmd), None);
    assert!(!h.can_undo(), "空范围删除不得入撤销栈");
}

#[test]
fn delete_range_reversed_or_divider_endpoint_rejected() {
    let mut h = toggle_handler(vec![para(1, "abc"), para(2, "def")]);
    let err = h
        .apply(&Command::DeleteRange {
            start: cur(1, 2),
            end: cur(1, 1),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // 跨块但 start 在 end 之后
    let err = h
        .apply(&Command::DeleteRange {
            start: cur(2, 0),
            end: cur(1, 1),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // 端点在 Divider 上
    let mut h = handler(vec![
        para(1, "abc"),
        block(2, BlockKind::Divider, ""),
        para(3, "def"),
    ]);
    let err = h
        .apply(&Command::DeleteRange {
            start: cur(1, 1),
            end: cur(2, 0),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
    let err = h
        .apply(&Command::DeleteRange {
            start: cur(2, 0),
            end: cur(3, 1),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
    assert_eq!(texts(&h), vec!["abc", "", "def"]);
}

#[test]
fn delete_range_multi_block_merges_into_start_block_and_removes_rest() {
    let original_blocks = vec![
        para(1, "aHello"),
        para(2, "mid"),
        block(3, BlockKind::Divider, ""),
        para(4, "World尾"),
    ];
    let mut h = handler(original_blocks.clone());
    let cmd = Command::DeleteRange {
        start: cur(1, 1),
        end: cur(4, 5),
    };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["a尾"]);
    assert_eq!(ids(&h), vec![1]);
    assert_eq!(
        effect.removed_blocks,
        vec![BlockId(2), BlockId(3), BlockId(4)]
    );
    assert_eq!(effect.cursor_hint, Some(cur(1, 1)));
    assert_eq!(h.invert(&cmd), None, "跨块删除的逆是多条命令（复合逆）");
    assert_inv(&h);

    // 撤销：恢复原块（ID/顺序/类型/文本）并清空 redo 之后的状态
    assert!(h.can_undo());
    assert!(h.undo().unwrap().is_some());
    assert_eq!(h.document().blocks, original_blocks);
    assert_inv(&h);

    // 重做：回到删除后的状态
    assert!(h.redo().unwrap().is_some());
    assert_eq!(texts(&h), vec!["a尾"]);
    assert_eq!(ids(&h), vec![1]);
    assert_inv(&h);
}

#[test]
fn delete_range_multi_block_merged_text_newline_guard() {
    // end 块是 CodeBlock 且后缀含换行；start 块是 Paragraph → M2.5 起允许
    let mut h = handler(vec![
        para(1, "abc"),
        block(2, BlockKind::CodeBlock { lang: None }, "x\ny"),
    ]);
    h.apply(&Command::DeleteRange {
        start: cur(1, 1),
        end: cur(2, 0),
    })
    .unwrap();
    assert_eq!(texts(&h), vec!["ax\ny"]);
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);

    // start 块是 CodeBlock（允许换行）：合并允许
    let mut h = handler(vec![
        block(1, BlockKind::CodeBlock { lang: None }, "ab"),
        para(2, "cd"),
    ]);
    h.apply(&Command::DeleteRange {
        start: cur(1, 1),
        end: cur(2, 0),
    })
    .unwrap();
    assert_eq!(texts(&h), vec!["acd"]);
    assert_eq!(kinds(&h), vec![BlockKind::CodeBlock { lang: None }]);
    assert_inv(&h);
}

#[test]
fn delete_range_multi_block_with_empty_parts_and_undo() {
    let original = vec![para(1, "ab"), para(2, "cd")];
    let mut h = handler(original.clone());
    // 从块 1 末尾到块 2 开头：end 块的全部文本("cd")并入块 1，块 2 被移除
    h.apply(&Command::DeleteRange {
        start: cur(1, 2),
        end: cur(2, 0),
    })
    .unwrap();
    assert_eq!(texts(&h), vec!["abcd"]);
    assert_eq!(ids(&h), vec![1]);
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original);
}

// ---------- SplitBlock ----------

#[test]
fn split_block_paragraph_and_undo_redo() {
    let original = vec![para(1, "abcd")];
    let mut h = handler(original.clone());
    let cmd = Command::SplitBlock { at: cur(1, 2) };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["ab", "cd"]);
    assert_eq!(ids(&h), vec![1, 100]);
    assert_eq!(effect.created_blocks, vec![BlockId(100)]);
    assert_eq!(effect.cursor_hint, Some(cur(100, 0)));
    assert_eq!(
        h.invert(&cmd),
        None,
        "SplitBlock 逆为 InsertText + DeleteBlock（复合）"
    );
    assert_inv(&h);

    undo_and_check_original(&mut h, &original);
    assert_eq!(ids(&h), vec![1]);
    assert_eq!(texts(&h), vec!["abcd"]);

    // redo 重新生成 inverse；undo 时分配器计数已回退，redo 的 SplitBlock 重新得到 id=100
    h.redo().unwrap();
    assert_eq!(texts(&h), vec!["ab", "cd"]);
    assert_eq!(ids(&h), vec![1, 100]);
    // 再 undo 一次（验证 redo 重新生成的 inverse 可用）
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1]);
    assert_eq!(texts(&h), vec!["abcd"]);
    assert_inv(&h);
}

fn undo_and_check_original(h: &mut DocHandler, original: &[Block]) {
    assert!(h.undo().unwrap().is_some());
    assert_eq!(h.document().blocks, original);
}

#[test]
fn split_block_heading_new_block_is_paragraph() {
    let mut h = handler(vec![block(1, BlockKind::Heading(1), "Title")]);
    h.apply(&Command::SplitBlock { at: cur(1, 2) }).unwrap();
    assert_eq!(texts(&h), vec!["Ti", "tle"]);
    assert_eq!(kinds(&h), vec![BlockKind::Heading(1), BlockKind::Paragraph]);
}

#[test]
fn split_block_keeps_kind_for_code_and_list_item_and_exits_quote() {
    // CodeBlock 的文本可含换行，拆块保持 CodeBlock。
    let code_kind = BlockKind::CodeBlock {
        lang: Some("rs".to_owned()),
    };
    let mut h = handler(vec![block(1, code_kind.clone(), "ab\ncd")]);
    h.apply(&Command::SplitBlock { at: cur(1, 3) }).unwrap();
    assert_eq!(kinds(&h), vec![code_kind.clone(), code_kind]);
    assert_eq!(texts(&h), vec!["ab\n", "cd"]);
    assert_inv(&h);

    // Quote/Callout 的空行退出：拆出普通 Paragraph。
    for kind in [
        BlockKind::Quote { callout: None },
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Tip),
        },
    ] {
        let mut h = handler(vec![block(1, kind.clone(), "ab\ncd")]);
        h.apply(&Command::SplitBlock { at: cur(1, 3) }).unwrap();
        assert_eq!(kinds(&h), vec![kind, BlockKind::Paragraph]);
        assert_eq!(texts(&h), vec!["ab\n", "cd"]);
        assert_inv(&h);
    }
    // ListItem 不含换行
    let kind = BlockKind::ListItem {
        ordered: true,
        indent: 1,
        number: 1,
        checked: None,
    };
    let mut h = handler(vec![block(1, kind.clone(), "abcd")]);
    h.apply(&Command::SplitBlock { at: cur(1, 2) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![
            kind,
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 2,
                checked: None,
            }
        ]
    );
    assert_eq!(texts(&h), vec!["ab", "cd"]);
    assert_inv(&h);
}

#[test]
fn split_block_at_zero_and_at_end() {
    let mut h = toggle_handler(vec![para(1, "abc")]);
    h.apply(&Command::SplitBlock { at: cur(1, 0) }).unwrap();
    assert_eq!(texts(&h), vec!["", "abc"]);

    let mut h = toggle_handler(vec![para(1, "abc")]);
    h.apply(&Command::SplitBlock { at: cur(1, 3) }).unwrap();
    assert_eq!(texts(&h), vec!["abc", ""]);
}

#[test]
fn split_block_on_divider_or_bad_cursor_rejected() {
    let mut h = handler(vec![block(1, BlockKind::Divider, "")]);
    let err = h.apply(&Command::SplitBlock { at: cur(1, 0) }).unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    let mut h = toggle_handler(vec![para(1, "abc")]);
    let err = h.apply(&Command::SplitBlock { at: cur(1, 9) }).unwrap_err();
    assert!(matches!(err, KarstError::CursorOutOfBounds { .. }));

    let err = h.apply(&Command::SplitBlock { at: cur(9, 0) }).unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });
}

// ---------- MergeBlock ----------

#[test]
fn merge_block_appends_successor_and_undo_restores() {
    let original = vec![para(1, "ab"), para(2, "cd")];
    let mut h = handler(original.clone());
    let cmd = Command::MergeBlock { block: BlockId(1) };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["abcd"]);
    assert_eq!(ids(&h), vec![1]);
    assert_eq!(effect.removed_blocks, vec![BlockId(2)]);
    assert_eq!(effect.cursor_hint, Some(cur(1, 2)));
    assert_eq!(h.invert(&cmd), None, "MergeBlock 逆为复合");
    assert_inv(&h);

    h.undo().unwrap();
    assert_eq!(h.document().blocks, original);
}

#[test]
fn merge_block_with_divider_successor_only_deletes_divider() {
    let original = vec![para(1, "ab"), block(2, BlockKind::Divider, "")];
    let mut h = handler(original.clone());
    let cmd = Command::MergeBlock { block: BlockId(1) };
    let effect = h.apply(&cmd).unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
    assert_eq!(effect.removed_blocks, vec![BlockId(2)]);
    assert_eq!(effect.cursor_hint, Some(cur(1, 2)));
    assert_inv(&h);

    h.undo().unwrap();
    assert_eq!(h.document().blocks, original);
}

#[test]
fn merge_block_rejections() {
    // 无后继
    let mut h = toggle_handler(vec![para(1, "only")]);
    let err = h
        .apply(&Command::MergeBlock { block: BlockId(1) })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // 前块是 Divider
    let mut h = handler(vec![block(1, BlockKind::Divider, ""), para(2, "x")]);
    let err = h
        .apply(&Command::MergeBlock { block: BlockId(1) })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // 块不存在
    let err = h
        .apply(&Command::MergeBlock { block: BlockId(9) })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });

    // 合并把硬换行带入 Paragraph：M2.5 起允许
    let mut h = handler(vec![
        para(1, "a"),
        block(2, BlockKind::CodeBlock { lang: None }, "x\ny"),
    ]);
    h.apply(&Command::MergeBlock { block: BlockId(1) }).unwrap();
    assert_eq!(texts(&h), vec!["ax\ny"]);

    // 前块是 Quote（允许换行）：合并成功
    let mut h = handler(vec![
        block(1, BlockKind::Quote { callout: None }, "q"),
        block(2, BlockKind::CodeBlock { lang: None }, "x\ny"),
    ]);
    h.apply(&Command::MergeBlock { block: BlockId(1) }).unwrap();
    assert_eq!(texts(&h), vec!["qx\ny"]);
    assert_inv(&h);
}

// ---------- SetBlockKind ----------

#[test]
fn set_block_kind_changes_kind_and_keeps_text() {
    let mut h = toggle_handler(vec![para(1, "abc")]);
    let cmd = Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Heading(2),
    };
    let effect = h.apply(&cmd).unwrap();
    assert!(effect.content_changed);
    assert_eq!(kinds(&h), vec![BlockKind::Heading(2)]);
    assert_eq!(texts(&h), vec!["abc"]);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Paragraph
        })
    );

    // 同一 kind 再来一次：无操作，不入撤销栈、不更新 last_applied
    let effect = h.apply(&cmd).unwrap();
    assert!(!effect.content_changed);
    // last_applied 仍是上一次有变化的那条 SetBlockKind：单条逆查询仍返回它
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Paragraph
        })
    );
    // 撤销栈里只有第一次成功的那一条：undo 一次即回到 Paragraph
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert!(!h.can_undo(), "无操作命令不得入撤销栈");
}

#[test]
fn set_block_kind_to_divider_clears_text_and_undo_restores_text() {
    let mut h = toggle_handler(vec![para(1, "abc")]);
    let cmd = Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Divider,
    };
    h.apply(&cmd).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Divider]);
    assert_eq!(texts(&h), vec![""]);
    assert_eq!(h.invert(&cmd), None, "清空文本的逆为复合");
    assert_inv(&h);

    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec!["abc"]);

    // 原 kind 为 Quote 且文本含换行，也能被撤销恢复
    let mut h = handler(vec![block(1, BlockKind::Quote { callout: None }, "a\nb")]);
    h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Divider,
    })
    .unwrap();
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Quote { callout: None }]);
    assert_eq!(texts(&h), vec!["a\nb"]);
}

#[test]
fn set_block_kind_from_divider_to_text_kind_and_back() {
    let mut h = handler(vec![block(1, BlockKind::Divider, "")]);
    let cmd = Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Paragraph,
    };
    h.apply(&cmd).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Divider
        })
    );
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Divider]);
}

#[test]
fn set_block_kind_validations() {
    // 非法 Heading 级别
    for level in [0u8, 7, 255] {
        let mut h = toggle_handler(vec![para(1, "abc")]);
        let err = h
            .apply(&Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(level),
            })
            .unwrap_err();
        assert!(matches!(err, KarstError::InvalidCommand { .. }));
        assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    }
    // 含换行文本转入 Paragraph / Quote：M2.5 起允许
    let mut h = handler(vec![block(1, BlockKind::CodeBlock { lang: None }, "a\nb")]);
    h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Paragraph,
    })
    .unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Quote { callout: None },
    })
    .unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Quote { callout: None }]);
    assert_eq!(texts(&h), vec!["a\nb"]);
    assert_inv(&h);

    // 块不存在
    let err = h
        .apply(&Command::SetBlockKind {
            block: BlockId(9),
            kind: BlockKind::Quote { callout: None },
        })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });
}

// ---------- InsertBlock ----------

#[test]
fn insert_block_at_front_middle_and_end() {
    let mut h = toggle_handler(vec![para(1, "mid")]);
    let effect = h
        .apply(&Command::InsertBlock {
            after: None,
            block: para(50, "head"),
        })
        .unwrap();
    assert_eq!(ids(&h), vec![50, 1]);
    assert_eq!(effect.created_blocks, vec![BlockId(50)]);
    assert_eq!(effect.cursor_hint, Some(cur(50, 0)));

    h.apply(&Command::InsertBlock {
        after: Some(BlockId(1)),
        block: para(51, "tail"),
    })
    .unwrap();
    assert_eq!(ids(&h), vec![50, 1, 51]);

    // 撤销两次回到起点
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![50, 1]);
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1]);
    assert_inv(&h);
}

#[test]
fn insert_block_rejections() {
    let mut h = toggle_handler(vec![para(1, "x")]);
    // ID 重复
    let err = h
        .apply(&Command::InsertBlock {
            after: Some(BlockId(1)),
            block: para(1, "dup"),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // after 指向不存在的块
    let err = h
        .apply(&Command::InsertBlock {
            after: Some(BlockId(9)),
            block: para(2, "b"),
        })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });

    // 非法块形状
    for bad in [
        block(2, BlockKind::Heading(0), "x"),
        block(2, BlockKind::Heading(7), "x"),
        block(2, BlockKind::Divider, "not empty"),
        block(2, BlockKind::Heading(1), "a\nb"),
        block(
            2,
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "a\nb",
        ),
    ] {
        let err = h
            .apply(&Command::InsertBlock {
                after: None,
                block: bad,
            })
            .unwrap_err();
        assert!(matches!(err, KarstError::InvalidCommand { .. }));
    }
    assert_eq!(texts(&h), vec!["x"]);
    assert_inv(&h);
}

// ---------- DeleteBlock ----------

#[test]
fn delete_block_middle_and_first_with_undo_redo() {
    let original = vec![para(1, "a"), para(2, "b"), para(3, "c")];
    let mut h = handler(original.clone());
    let effect = h
        .apply(&Command::DeleteBlock { block: BlockId(2) })
        .unwrap();
    assert_eq!(ids(&h), vec![1, 3]);
    assert_eq!(effect.removed_blocks, vec![BlockId(2)]);
    assert!(effect.content_changed);
    // 多块文档的 DeleteBlock 逆是单条 InsertBlock（插回原位置、原内容）
    assert_eq!(
        h.invert(&Command::DeleteBlock { block: BlockId(2) }),
        Some(Command::InsertBlock {
            after: Some(BlockId(1)),
            block: para(2, "b")
        })
    );

    h.undo().unwrap();
    assert_eq!(h.document().blocks, original);
    h.redo().unwrap();
    assert_eq!(ids(&h), vec![1, 3]);

    // 删除首块后撤销（after: None 的逆）
    let mut h = toggle_handler(vec![para(1, "a"), para(2, "b")]);
    h.apply(&Command::DeleteBlock { block: BlockId(1) })
        .unwrap();
    assert_eq!(ids(&h), vec![2]);
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1, 2]);
    assert_eq!(texts(&h), vec!["a", "b"]);
}

#[test]
fn delete_block_single_block_degrades_to_empty_paragraph() {
    // Heading + 文本
    let mut h = handler(vec![block(1, BlockKind::Heading(1), "abc")]);
    let effect = h
        .apply(&Command::DeleteBlock { block: BlockId(1) })
        .unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec![""]);
    assert!(effect.content_changed);
    assert!(effect.removed_blocks.is_empty());
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Heading(1)]);
    assert_eq!(texts(&h), vec!["abc"]);

    // Divider（空文本）
    let mut h = handler(vec![block(1, BlockKind::Divider, "")]);
    h.apply(&Command::DeleteBlock { block: BlockId(1) })
        .unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec![""]);
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Divider]);

    // 单块原本就是空 Paragraph：无操作
    let mut h = toggle_handler(vec![para(1, "")]);
    let effect = h
        .apply(&Command::DeleteBlock { block: BlockId(1) })
        .unwrap();
    assert!(!effect.content_changed);
    assert_eq!(texts(&h), vec![""]);
    assert_eq!(h.invert(&Command::DeleteBlock { block: BlockId(1) }), None);
    assert!(!h.can_undo(), "无操作命令不得入撤销栈");

    // 单块 CodeBlock 含换行：撤销需先恢复 kind 再插文本
    let mut h = handler(vec![block(
        1,
        BlockKind::CodeBlock {
            lang: Some("rs".to_owned()),
        },
        "a\nb",
    )]);
    h.apply(&Command::DeleteBlock { block: BlockId(1) })
        .unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec![""]);
    h.undo().unwrap();
    assert_eq!(
        kinds(&h),
        vec![BlockKind::CodeBlock {
            lang: Some("rs".to_owned())
        }]
    );
    assert_eq!(texts(&h), vec!["a\nb"]);
    assert_inv(&h);
}

#[test]
fn delete_block_missing_block_is_error() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    let err = h
        .apply(&Command::DeleteBlock { block: BlockId(9) })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });
}

// ---------- MoveBlock ----------

#[test]
fn move_block_forward_backward_and_undo() {
    let original = vec![para(1, "1"), para(2, "2"), para(3, "3"), para(4, "4")];
    let mut h = handler(original.clone());
    let cmd = Command::MoveBlock {
        block: BlockId(2),
        to: 3,
    };
    let effect = h.apply(&cmd).unwrap();
    assert!(effect.content_changed);
    assert_eq!(ids(&h), vec![1, 3, 4, 2]);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::MoveBlock {
            block: BlockId(2),
            to: 1
        })
    );
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original);

    // 从后往前
    h.apply(&Command::MoveBlock {
        block: BlockId(4),
        to: 0,
    })
    .unwrap();
    assert_eq!(ids(&h), vec![4, 1, 2, 3]);
    assert_inv(&h);
}

#[test]
fn move_block_validation_and_same_index() {
    let mut h = toggle_handler(vec![para(1, "1"), para(2, "2")]);
    let err = h
        .apply(&Command::MoveBlock {
            block: BlockId(1),
            to: 2,
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
    let err = h
        .apply(&Command::MoveBlock {
            block: BlockId(9),
            to: 0,
        })
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(9) });

    // 移到原位：无操作（content_changed = false、逆为空、不入撤销栈、不改 updated）
    let updated_before = h.document().meta.updated;
    let effect = h
        .apply(&Command::MoveBlock {
            block: BlockId(1),
            to: 0,
        })
        .unwrap();
    assert!(!effect.content_changed);
    assert_eq!(
        h.invert(&Command::MoveBlock {
            block: BlockId(1),
            to: 0
        }),
        None
    );
    assert!(!h.can_undo(), "原位移动不得入撤销栈");
    assert_eq!(h.document().meta.updated, updated_before);
    assert_eq!(ids(&h), vec![1, 2]);
    assert_inv(&h);
}

// ---------- SetMeta ----------

#[test]
fn set_meta_protected_fields_and_key_limits() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    for key in ["id", "updated"] {
        let err = h
            .apply(&Command::SetMeta {
                key: key.to_owned(),
                value: serde_json::json!("x"),
            })
            .unwrap_err();
        assert!(
            matches!(err, KarstError::InvalidCommand { .. }),
            "key={key}"
        );
    }
    let err = h
        .apply(&Command::SetMeta {
            key: String::new(),
            value: serde_json::json!(1),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    let long_key = "k".repeat(MAX_META_KEY_BYTES + 1);
    let err = h
        .apply(&Command::SetMeta {
            key: long_key,
            value: serde_json::json!(1),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
    assert_eq!(h.document().meta.title, "");
    assert_inv(&h);
}

#[test]
fn set_meta_known_fields_validate_and_invert() {
    let mut h = toggle_handler(vec![para(1, "a")]);

    // title
    let cmd = Command::SetMeta {
        key: "title".to_owned(),
        value: serde_json::json!("新标题"),
    };
    h.apply(&cmd).unwrap();
    assert_eq!(h.document().meta.title, "新标题");
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetMeta {
            key: "title".to_owned(),
            value: serde_json::json!("")
        })
    );
    // title 类型错误
    let err = h
        .apply(&Command::SetMeta {
            key: "title".to_owned(),
            value: serde_json::json!(123),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
    assert_eq!(h.document().meta.title, "新标题");

    // tags
    let cmd = Command::SetMeta {
        key: "tags".to_owned(),
        value: serde_json::json!(["rust", "设计"]),
    };
    h.apply(&cmd).unwrap();
    assert_eq!(h.document().meta.tags, vec!["rust", "设计"]);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetMeta {
            key: "tags".to_owned(),
            value: serde_json::json!([])
        })
    );
    for bad in [serde_json::json!("rust"), serde_json::json!([1, 2])] {
        let err = h
            .apply(&Command::SetMeta {
                key: "tags".to_owned(),
                value: bad,
            })
            .unwrap_err();
        assert!(matches!(err, KarstError::InvalidCommand { .. }));
    }
    assert_eq!(h.document().meta.tags, vec!["rust", "设计"]);

    // source_url
    let cmd = Command::SetMeta {
        key: "source_url".to_owned(),
        value: serde_json::json!("https://example.com"),
    };
    h.apply(&cmd).unwrap();
    assert_eq!(
        h.document().meta.source_url.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetMeta {
            key: "source_url".to_owned(),
            value: serde_json::Value::Null
        })
    );
    let cmd = Command::SetMeta {
        key: "source_url".to_owned(),
        value: serde_json::Value::Null,
    };
    h.apply(&cmd).unwrap();
    assert_eq!(h.document().meta.source_url, None);
    let err = h
        .apply(&Command::SetMeta {
            key: "source_url".to_owned(),
            value: serde_json::json!(5),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));

    // created
    let cmd = Command::SetMeta {
        key: "created".to_owned(),
        value: serde_json::json!("2027-01-02T03:04:05Z"),
    };
    h.apply(&cmd).unwrap();
    let created = format_rfc3339(&h.document().meta.created);
    assert!(
        created.starts_with("2027-01-02T03:04:05"),
        "created={created}"
    );
    // 撤销恢复原 created（Format 可能为 +00:00 形式，解析后值相等即可）
    h.undo().unwrap();
    assert!(format_rfc3339(&h.document().meta.created).starts_with("20"));
    let err = h
        .apply(&Command::SetMeta {
            key: "created".to_owned(),
            value: serde_json::json!("not-a-time"),
        })
        .unwrap_err();
    assert!(matches!(err, KarstError::InvalidCommand { .. }));
}

#[test]
fn set_meta_unknown_keys_go_to_extra_and_null_deletes() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    let cmd = Command::SetMeta {
        key: "aliases".to_owned(),
        value: serde_json::json!(["a", "b"]),
    };
    h.apply(&cmd).unwrap();
    assert_eq!(
        h.document().meta.extra.get("aliases"),
        Some(&serde_json::json!(["a", "b"]))
    );
    // 原来不存在 → 逆为 null（删除字段）
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetMeta {
            key: "aliases".to_owned(),
            value: serde_json::Value::Null
        })
    );
    h.undo().unwrap();
    assert!(!h.document().meta.extra.contains_key("aliases"));

    // 重做后值回来；再设置新值，逆应为旧值
    h.redo().unwrap();
    assert_eq!(
        h.document().meta.extra.get("aliases"),
        Some(&serde_json::json!(["a", "b"]))
    );
    let cmd2 = Command::SetMeta {
        key: "aliases".to_owned(),
        value: serde_json::json!(["c"]),
    };
    h.apply(&cmd2).unwrap();
    assert_eq!(
        h.invert(&cmd2),
        Some(Command::SetMeta {
            key: "aliases".to_owned(),
            value: serde_json::json!(["a", "b"])
        })
    );

    // null 删除字段
    h.apply(&Command::SetMeta {
        key: "aliases".to_owned(),
        value: serde_json::Value::Null,
    })
    .unwrap();
    assert!(!h.document().meta.extra.contains_key("aliases"));
    assert!(h.document().meta.extra.is_empty());
}

#[test]
fn set_meta_marks_content_changed_and_updates_timestamp() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    let before = h.document().meta.updated;
    let effect = h
        .apply(&Command::SetMeta {
            key: "title".to_owned(),
            value: serde_json::json!("t"),
        })
        .unwrap();
    assert!(effect.content_changed);
    assert!(h.document().meta.updated >= before);
}

// ---------- 批次 / 撤销 / 重做 / invert ----------

#[test]
fn apply_batch_is_atomic_and_rolls_back_on_failure() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let err = h
        .apply_batch(vec![
            Command::InsertText {
                at: cur(1, 1),
                text: "X".to_owned(),
            },
            Command::InsertText {
                at: cur(99, 0),
                text: "Y".to_owned(),
            },
        ])
        .unwrap_err();
    assert_eq!(err, KarstError::BlockNotFound { block: BlockId(99) });
    assert_eq!(texts(&h), vec!["ab"], "批次失败后文档不得改变");
    assert!(!h.can_undo(), "失败批次不得入撤销栈");
    assert!(h.undo().unwrap().is_none());
}

#[test]
fn apply_batch_success_is_one_undo_record() {
    let original = vec![para(1, "ab")];
    let mut h = handler(original.clone());
    let commands = vec![
        Command::InsertText {
            at: cur(1, 2),
            text: "cd".to_owned(),
        },
        Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Heading(2),
        },
        Command::InsertBlock {
            after: Some(BlockId(1)),
            block: para(100, "next"),
        },
    ];
    let effects = h.apply_batch(commands.clone()).unwrap();
    assert_eq!(effects.len(), 3);
    assert_eq!(texts(&h), vec!["abcd", "next"]);
    assert_eq!(kinds(&h)[0], BlockKind::Heading(2));
    // 多命令批次后单条 invert 不可用
    assert_eq!(h.invert(&commands[0]), None);

    // 一次撤销撤销整个批次
    assert!(h.undo().unwrap().is_some());
    assert_eq!(h.document().blocks, original);
    assert!(!h.can_undo());
    assert!(h.can_redo());

    // 重做
    assert!(h.redo().unwrap().is_some());
    assert_eq!(texts(&h), vec!["abcd", "next"]);
    assert_inv(&h);
}

#[test]
fn apply_batch_empty_does_nothing() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    assert!(h.apply_batch(Vec::new()).unwrap().is_empty());
    assert_eq!(texts(&h), vec!["ab"]);
    assert!(!h.can_undo());
}

#[test]
fn apply_batch_all_noop_does_not_push_undo() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let effects = h
        .apply_batch(vec![
            Command::InsertText {
                at: cur(1, 0),
                text: String::new(),
            },
            Command::DeleteRange {
                start: cur(1, 1),
                end: cur(1, 1),
            },
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Paragraph,
            },
        ])
        .unwrap();
    assert_eq!(effects.len(), 3);
    assert!(effects.iter().all(|e| !e.content_changed));
    assert_eq!(texts(&h), vec!["ab"]);
    assert!(!h.can_undo(), "整批无变化不得入撤销栈");
    assert_eq!(
        h.invert(&Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Paragraph
        }),
        None
    );

    // 混合批次：有 1 条有变化 → 整批入栈，一次 undo 撤销整个批次（包括其中的 no-op 部分）
    let updated_before = h.document().meta.updated;
    let effects = h
        .apply_batch(vec![
            Command::InsertText {
                at: cur(1, 1),
                text: "X".to_owned(),
            },
            Command::InsertText {
                at: cur(1, 2),
                text: String::new(),
            },
        ])
        .unwrap();
    assert_eq!(effects.len(), 2);
    assert!(effects[0].content_changed);
    assert!(!effects[1].content_changed);
    assert_eq!(texts(&h), vec!["aXb"]);
    assert!(h.can_undo());
    assert!(h.document().meta.updated >= updated_before);
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
    assert!(!h.can_undo());
}

#[test]
fn noop_apply_does_not_clear_redo_or_push_undo() {
    // 真实变更 → undo（redo 可用）→ 施加无操作命令：redo 仍可用，undo 栈不变
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "b".to_owned(),
    })
    .unwrap();
    h.undo().unwrap();
    assert!(h.can_redo());
    assert!(!h.can_undo());

    let effect = h
        .apply(&Command::InsertText {
            at: cur(1, 0),
            text: String::new(),
        })
        .unwrap();
    assert!(!effect.content_changed);
    assert!(!h.can_undo(), "无操作不得入撤销栈");
    assert!(h.can_redo(), "无操作不得清空 redo");
    assert_eq!(texts(&h), vec!["a"]);

    // redo 仍按原 forward 执行
    assert!(h.redo().unwrap().is_some());
    assert_eq!(texts(&h), vec!["ab"]);
}

#[test]
fn noop_apply_preserves_previous_last_applied_for_invert() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let a = Command::InsertText {
        at: cur(1, 2),
        text: "c".to_owned(),
    };
    h.apply(&a).unwrap();
    // 无操作命令不改 last_applied：invert(a) 仍返回 a 的逆
    let _ = h
        .apply(&Command::InsertText {
            at: cur(1, 0),
            text: String::new(),
        })
        .unwrap();
    assert_eq!(
        h.invert(&a),
        Some(Command::DeleteRange {
            start: cur(1, 2),
            end: cur(1, 3)
        })
    );
    // 一次 undo 即撤销真实的 a（无操作未占撤销栈位置）
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
}

#[test]
fn redo_of_split_block_then_edit_on_new_block_keeps_same_ids() {
    // SplitBlock 产生新块 id=100，之后的 forward 命令引用 id=100；
    // undo 全部后 redo 必须重新分配同一个 id=100，否则第二条 redo 会失败。
    let mut h = toggle_handler(vec![para(1, "ab")]);
    h.apply(&Command::SplitBlock { at: cur(1, 1) }).unwrap();
    assert_eq!(ids(&h), vec![1, 100]);
    assert_eq!(texts(&h), vec!["a", "b"]);

    h.apply(&Command::InsertText {
        at: cur(100, 1),
        text: "c".to_owned(),
    })
    .unwrap();
    assert_eq!(texts(&h), vec!["a", "bc"]);

    h.undo().unwrap();
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1]);
    assert_eq!(texts(&h), vec!["ab"]);
    assert!(h.can_redo());

    h.redo().unwrap();
    assert_eq!(
        ids(&h),
        vec![1, 100],
        "redo 的 SplitBlock 必须复用同一个 BlockId"
    );
    assert_eq!(texts(&h), vec!["a", "b"]);
    h.redo().unwrap();
    assert_eq!(texts(&h), vec!["a", "bc"]);
    assert_eq!(ids(&h), vec![1, 100]);
    assert!(!h.can_redo());
    assert_inv(&h);
}

// ---------- 光标状态（M1：current_cursor / cursor_before / cursor_after） ----------

fn snap(cursor: Option<Cursor>) -> EditorSelectionSnapshot {
    EditorSelectionSnapshot {
        cursor,
        selection: None,
    }
}

#[test]
fn cursor_advances_with_cursor_hint_on_apply_and_undo_redo_restores_it() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    assert_eq!(h.cursor(), &EditorSelectionSnapshot::default());
    h.set_cursor(snap(Some(cur(1, 0))));

    let effect = h
        .apply(&Command::InsertText {
            at: cur(1, 2),
            text: "c".to_owned(),
        })
        .unwrap();
    assert_eq!(effect.cursor_hint, Some(cur(1, 3)));
    assert_eq!(h.cursor(), &snap(Some(cur(1, 3))));

    h.undo().unwrap();
    assert_eq!(
        h.cursor(),
        &snap(Some(cur(1, 0))),
        "undo 恢复 cursor_before"
    );
    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 3))), "redo 恢复 cursor_after");
}

#[test]
fn cursor_before_tracks_set_cursor_between_commands() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    h.set_cursor(snap(Some(cur(1, 0))));
    h.apply(&Command::InsertText {
        at: cur(1, 0),
        text: "X".to_owned(),
    })
    .unwrap(); // "Xab"，cursor_after = (1,1)
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));

    // 用户移动光标（不入栈），再应用一条命令
    h.set_cursor(snap(Some(cur(1, 3))));
    h.apply(&Command::InsertText {
        at: cur(1, 3),
        text: "Y".to_owned(),
    })
    .unwrap(); // "XabY"，cursor_before=(1,3)、cursor_after=(1,4)
    assert_eq!(h.cursor(), &snap(Some(cur(1, 4))));

    h.undo().unwrap();
    assert_eq!(
        h.cursor(),
        &snap(Some(cur(1, 3))),
        "恢复第二条命令的 cursor_before"
    );
    h.undo().unwrap();
    assert_eq!(
        h.cursor(),
        &snap(Some(cur(1, 0))),
        "恢复第一条命令的 cursor_before"
    );
    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));
    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 4))));
}

#[test]
fn apply_without_cursor_hint_keeps_cursor_and_snapshots_are_equal() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.set_cursor(snap(Some(cur(1, 0))));
    let effect = h
        .apply(&Command::SetMeta {
            key: "title".to_owned(),
            value: serde_json::json!("t"),
        })
        .unwrap();
    assert!(effect.content_changed);
    assert_eq!(effect.cursor_hint, None);
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));

    // cursor_before == cursor_after == (1,0)：undo/redo 后光标都不变
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
}

#[test]
fn batch_cursor_uses_last_effect_hint_only() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.set_cursor(snap(Some(cur(1, 0))));
    // 第一条有 hint，最后一条（SetMeta）无 hint → 光标保持不变
    let effects = h
        .apply_batch(vec![
            Command::InsertText {
                at: cur(1, 1),
                text: "b".to_owned(),
            },
            Command::SetMeta {
                key: "title".to_owned(),
                value: serde_json::json!("t"),
            },
        ])
        .unwrap();
    assert_eq!(effects[0].cursor_hint, Some(cur(1, 2)));
    assert_eq!(effects[1].cursor_hint, None);
    assert_eq!(texts(&h), vec!["ab"]);
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));

    // 最后一条有 hint → 光标跟随最后一条的 hint
    h.set_cursor(snap(Some(cur(1, 0))));
    let effects = h
        .apply_batch(vec![
            Command::SetMeta {
                key: "title".to_owned(),
                value: serde_json::json!("t2"),
            },
            Command::InsertText {
                at: cur(1, 0),
                text: "X".to_owned(),
            },
        ])
        .unwrap();
    assert_eq!(effects.last().and_then(|e| e.cursor_hint), Some(cur(1, 1)));
    assert_eq!(texts(&h), vec!["Xa"]);
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
}

#[test]
fn noop_apply_or_batch_does_not_change_cursor() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    h.set_cursor(snap(Some(cur(1, 1))));

    let effect = h
        .apply(&Command::InsertText {
            at: cur(1, 0),
            text: String::new(),
        })
        .unwrap();
    assert!(!effect.content_changed);
    assert_eq!(effect.cursor_hint, Some(cur(1, 0)));
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))), "无操作 apply 不改光标");

    let _ = h
        .apply_batch(vec![Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 1),
        }])
        .unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))), "整批无操作不改光标");
}

#[test]
fn set_cursor_does_not_push_undo_or_touch_last_applied() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    h.set_cursor(snap(Some(cur(1, 0))));
    let cmd = Command::InsertText {
        at: cur(1, 2),
        text: "c".to_owned(),
    };
    h.apply(&cmd).unwrap();
    assert!(h.invert(&cmd).is_some());

    h.set_cursor(snap(Some(cur(1, 1))));
    assert!(h.invert(&cmd).is_some(), "set_cursor 不更新 last_applied");
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));

    // 撤销栈里只有命令那一条：undo 一次即空，且恢复记录里的 cursor_before（不是刚才 set 的值）
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
    assert!(!h.can_undo());
}

#[test]
fn cursor_sequence_across_apply_undo_redo_with_hintless_command() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    h.set_cursor(snap(Some(cur(1, 0))));
    h.apply(&Command::InsertText {
        at: cur(1, 0),
        text: "1".to_owned(),
    })
    .unwrap(); // cursor_after = (1,1)
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "2".to_owned(),
    })
    .unwrap(); // cursor_after = (1,2)
    h.set_cursor(snap(Some(cur(1, 0))));
    h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Heading(2),
    })
    .unwrap(); // 无 hint：cursor_before = cursor_after = (1,0)

    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));
    h.undo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 0))));

    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 1))));
    h.redo().unwrap();
    assert_eq!(h.cursor(), &snap(Some(cur(1, 2))));
    h.redo().unwrap();
    assert_eq!(
        h.cursor(),
        &snap(Some(cur(1, 0))),
        "无 hint 命令的 cursor_after 等于 cursor_before"
    );
    assert!(!h.can_redo());
}

#[test]
fn apply_batch_single_command_supports_invert() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let cmd = Command::InsertText {
        at: cur(1, 2),
        text: "c".to_owned(),
    };
    h.apply_batch(vec![cmd.clone()]).unwrap();
    assert_eq!(
        h.invert(&cmd),
        Some(Command::DeleteRange {
            start: cur(1, 2),
            end: cur(1, 3)
        })
    );
}

#[test]
fn invert_only_for_last_single_command_and_not_after_undo() {
    let mut h = toggle_handler(vec![para(1, "ab")]);
    let a = Command::InsertText {
        at: cur(1, 2),
        text: "c".to_owned(),
    };
    let b = Command::InsertText {
        at: cur(1, 3),
        text: "d".to_owned(),
    };
    h.apply(&a).unwrap();
    assert!(h.invert(&a).is_some());
    h.apply(&b).unwrap();
    assert_eq!(h.invert(&a), None, "历史命令不可再查询单条逆");
    assert!(h.invert(&b).is_some());

    h.undo().unwrap();
    assert_eq!(h.invert(&b), None, "undo 之后 last_applied 已清空");
}

#[test]
fn undo_redo_multi_step_sequence() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "b".to_owned(),
    })
    .unwrap();
    h.apply(&Command::InsertText {
        at: cur(1, 2),
        text: "c".to_owned(),
    })
    .unwrap();
    h.apply(&Command::SplitBlock { at: cur(1, 2) }).unwrap();
    assert_eq!(texts(&h), vec!["ab", "c"]);
    assert_eq!(ids(&h), vec![1, 100]);

    // 撤销 3 次回到最初
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["abc"]);
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["a"]);
    assert!(!h.can_undo());
    assert!(h.undo().unwrap().is_none());
    assert!(h.can_redo());

    // 重做 2 次
    h.redo().unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
    h.redo().unwrap();
    assert_eq!(texts(&h), vec!["abc"]);
    assert!(h.can_redo());
    h.redo().unwrap();
    assert_eq!(texts(&h), vec!["ab", "c"]);
    assert!(!h.can_redo());
    assert!(h.redo().unwrap().is_none());
    assert_inv(&h);
}

#[test]
fn new_command_after_undo_clears_redo() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "b".to_owned(),
    })
    .unwrap();
    h.undo().unwrap();
    assert!(h.can_redo());
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "X".to_owned(),
    })
    .unwrap();
    assert!(!h.can_redo(), "撤销后的新命令必须清空 redo 栈");
    assert_eq!(texts(&h), vec!["aX"]);
}

#[test]
fn undo_depth_limit_is_enforced_by_handler() {
    let mut h =
        DocHandler::with_undo_depth(doc_with(vec![para(1, "")]), BlockIdAllocator::new(100), 2);
    for ch in ["a", "b", "c"] {
        let off = char_count(&h.document().blocks[0].text);
        h.apply(&Command::InsertText {
            at: cur(1, off),
            text: ch.to_owned(),
        })
        .unwrap();
    }
    assert_eq!(texts(&h), vec!["abc"]);
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["ab"]);
    h.undo().unwrap();
    assert_eq!(texts(&h), vec!["a"]);
    assert!(!h.can_undo(), "最旧的记录已被丢弃");
    assert_eq!(texts(&h), vec!["a"]);
}

#[test]
fn redo_regenerates_inverse_for_composite_commands() {
    // DeleteBlock（两块文档）的逆是 InsertBlock；redo 后应能再次 undo
    let mut h = toggle_handler(vec![para(1, "a"), para(2, "b")]);
    h.apply(&Command::DeleteBlock { block: BlockId(2) })
        .unwrap();
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1, 2]);
    h.redo().unwrap();
    assert_eq!(ids(&h), vec![1]);
    assert!(h.can_undo(), "redo 后必须推回 undo 栈");
    h.undo().unwrap();
    assert_eq!(ids(&h), vec![1, 2]);
    assert_eq!(texts(&h), vec!["a", "b"]);
}

#[test]
fn reset_history_clears_stacks() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.apply(&Command::InsertText {
        at: cur(1, 1),
        text: "b".to_owned(),
    })
    .unwrap();
    h.reset_history();
    assert!(!h.can_undo());
    assert!(!h.can_redo());
    assert!(h.undo().unwrap().is_none());
}

#[test]
fn document_mut_replaces_document() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    h.document_mut().blocks.push(para(2, "b"));
    assert_eq!(texts(&h), vec!["a", "b"]);
}

#[test]
fn every_successful_content_change_updates_updated_timestamp_only() {
    let mut h = toggle_handler(vec![para(1, "a")]);
    let before = h.document().meta.updated;
    let effect = h
        .apply(&Command::InsertText {
            at: cur(1, 1),
            text: "b".to_owned(),
        })
        .unwrap();
    assert!(effect.content_changed);
    assert!(h.document().meta.updated >= before);
    // 无操作命令不改时间戳
    let after_insert = h.document().meta.updated;
    let effect = h
        .apply(&Command::DeleteRange {
            start: cur(1, 1),
            end: cur(1, 1),
        })
        .unwrap();
    assert!(!effect.content_changed);
    assert_eq!(h.document().meta.updated, after_insert);
}

#[test]
fn check_invariants_reports_violations() {
    let empty = doc_with(Vec::new());
    assert!(matches!(
        check_invariants(&empty),
        Err(KarstError::InvariantViolation { .. })
    ));

    let dup = doc_with(vec![para(1, "a"), para(1, "b")]);
    assert!(matches!(
        check_invariants(&dup),
        Err(KarstError::InvariantViolation { .. })
    ));

    let bad_heading = doc_with(vec![block(1, BlockKind::Heading(7), "x")]);
    assert!(matches!(
        check_invariants(&bad_heading),
        Err(KarstError::InvariantViolation { .. })
    ));

    let bad_divider = doc_with(vec![block(1, BlockKind::Divider, "x")]);
    assert!(matches!(
        check_invariants(&bad_divider),
        Err(KarstError::InvariantViolation { .. })
    ));

    let bad_newline = doc_with(vec![block(1, BlockKind::Heading(1), "a\nb")]);
    assert!(matches!(
        check_invariants(&bad_newline),
        Err(KarstError::InvariantViolation { .. })
    ));

    let ok = doc_with(vec![
        block(1, BlockKind::Heading(6), "x"),
        para(2, "y"),
        block(3, BlockKind::CodeBlock { lang: None }, "a\nb"),
        block(4, BlockKind::Quote { callout: None }, "a\nb"),
        block(5, BlockKind::Divider, ""),
    ]);
    assert!(check_invariants(&ok).is_ok());
}

mod last_batch_tests {
    use super::super::*;
    use crate::ids::BlockIdAllocator;
    use karst_core::{Block, BlockId, BlockKind, Command, Cursor, Document, Frontmatter};

    fn handler() -> DocHandler {
        let doc = Document {
            meta: Frontmatter::default(),
            blocks: vec![Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "ab".to_owned(),
            }],
        };
        DocHandler::new(doc, BlockIdAllocator::new(100))
    }

    #[test]
    fn last_applied_batch_tracks_apply_batch_undo_redo() {
        let mut h = handler();
        let cmd = Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 2,
            },
            text: "c".to_owned(),
        };
        h.apply_batch(vec![cmd.clone()]).unwrap();
        assert_eq!(h.last_applied_batch(), Some(&[cmd.clone()][..]));
        h.undo().unwrap();
        // undo 实际应用的是 inverse 批次
        assert_eq!(
            h.last_applied_batch(),
            Some(
                &[Command::DeleteRange {
                    start: Cursor {
                        block: BlockId(1),
                        offset: 2
                    },
                    end: Cursor {
                        block: BlockId(1),
                        offset: 3
                    }
                }][..]
            )
        );
        h.redo().unwrap();
        assert_eq!(h.last_applied_batch(), Some(&[cmd][..]));
    }

    #[test]
    fn last_applied_batch_none_for_empty_or_failed_apply() {
        let mut h = handler();
        assert_eq!(h.last_applied_batch(), None);
        h.apply_batch(Vec::new()).unwrap();
        assert_eq!(h.last_applied_batch(), None);
        let err = h.apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(99),
                offset: 0,
            },
            text: "x".to_owned(),
        }]);
        assert!(err.is_err());
        assert_eq!(h.last_applied_batch(), None);
    }
}

mod allocator_sync_tests {
    use super::super::*;
    use crate::ids::BlockIdAllocator;
    use karst_core::{
        Block, BlockId, BlockKind, Command, Cursor, Document, EditorSelectionSnapshot, Frontmatter,
        InlineKind,
    };
    fn cur(id: u64, offset: usize) -> Cursor {
        Cursor {
            block: BlockId(id),
            offset,
        }
    }

    fn handler() -> DocHandler {
        let doc = Document {
            meta: Frontmatter::default(),
            blocks: vec![Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "ab".to_owned(),
            }],
        };
        DocHandler::new(doc, BlockIdAllocator::new(2))
    }

    fn para(id: u64, text: &str) -> Block {
        Block {
            id: BlockId(id),
            kind: BlockKind::Paragraph,
            text: text.to_owned(),
        }
    }

    fn toggle_handler(blocks: Vec<Block>) -> DocHandler {
        DocHandler::new(
            Document {
                meta: Frontmatter::default(),
                blocks,
            },
            BlockIdAllocator::new(100),
        )
    }

    #[test]
    fn next_block_id_tracks_allocations_and_undo_rewind() {
        let mut h = handler();
        assert_eq!(h.next_block_id(), 2);
        h.apply_batch(vec![Command::SplitBlock {
            at: Cursor {
                block: BlockId(1),
                offset: 1,
            },
        }])
        .unwrap();
        assert_eq!(h.next_block_id(), 3, "SplitBlock 消耗 1 个 ID");
        h.undo().unwrap();
        assert_eq!(h.next_block_id(), 2, "undo 回退 SplitBlock 的 ID");
    }

    #[test]
    fn sync_block_id_allocator_sets_exact_and_respects_existing_max() {
        let mut h = handler();
        h.sync_block_id_allocator(50);
        assert_eq!(h.next_block_id(), 50);
        // 不低于现有最大 ID + 1（现有最大 = 1 → 最小 2）
        h.sync_block_id_allocator(0);
        assert_eq!(h.next_block_id(), 2);
    }

    #[test]
    fn toggle_inline_format_wraps_selection_and_undoes() {
        let mut h = toggle_handler(vec![para(1, "text")]);
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 4)),
            selection: Some(karst_core::Selection {
                anchor: cur(1, 0),
                focus: cur(1, 4),
            }),
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Bold,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "**text**");
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Bold,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "text");
        h.undo().unwrap();
        assert_eq!(h.document().blocks[0].text, "**text**");
        h.undo().unwrap();
        assert_eq!(h.document().blocks[0].text, "text");
    }

    #[test]
    fn toggle_inline_format_wraps_word_under_cursor() {
        let mut h = toggle_handler(vec![para(1, "hello world")]);
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 8)),
            selection: None,
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Italic,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "hello *world*");
    }

    #[test]
    fn toggle_inline_format_link_inserts_brackets_and_places_cursor_inside() {
        let mut h = toggle_handler(vec![para(1, "")]);
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 0)),
            selection: None,
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Link,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "[]()");
        assert_eq!(h.cursor().cursor, Some(cur(1, 1)));
        // 再按一次取消空链接
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 1)),
            selection: None,
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Link,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "");
    }

    #[test]
    fn toggle_inline_format_strikethrough_and_code() {
        let mut h = toggle_handler(vec![para(1, "abc")]);
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 3)),
            selection: Some(karst_core::Selection {
                anchor: cur(1, 0),
                focus: cur(1, 3),
            }),
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Strikethrough,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "~~abc~~");
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Code,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "~~`abc`~~");
    }

    #[test]
    fn toggle_inline_format_highlight() {
        let mut h = toggle_handler(vec![para(1, "abc")]);
        h.set_cursor(EditorSelectionSnapshot {
            cursor: Some(cur(1, 3)),
            selection: Some(karst_core::Selection {
                anchor: cur(1, 0),
                focus: cur(1, 3),
            }),
        });
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Highlight,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "==abc==");
        h.apply(&Command::ToggleInlineFormat {
            kind: InlineKind::Highlight,
        })
        .unwrap();
        assert_eq!(h.document().blocks[0].text, "abc");
    }
}

// ---------- 任务列表（M3a） ----------

#[test]
fn set_list_item_checked_toggles_and_undo_redo() {
    let open = BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: Some(false),
    };
    let done = BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: Some(true),
    };
    let mut h = handler(vec![block(1, open.clone(), "task")]);
    let cmd = Command::SetListItemChecked {
        block: BlockId(1),
        checked: true,
    };
    let effect = h.apply(&cmd).unwrap();
    assert!(effect.content_changed);
    assert_eq!(kinds(&h), vec![done.clone()]);
    assert_eq!(
        h.invert(&cmd),
        Some(Command::SetListItemChecked {
            block: BlockId(1),
            checked: false,
        })
    );
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![open]);
    h.redo().unwrap();
    assert_eq!(kinds(&h), vec![done]);
    assert_inv(&h);
}

#[test]
fn set_list_item_checked_rejects_non_task_and_ordered_task() {
    let mut h = handler(vec![
        block(
            1,
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "plain",
        ),
        block(
            2,
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "ordered",
        ),
    ]);
    assert!(
        h.apply(&Command::SetListItemChecked {
            block: BlockId(1),
            checked: true,
        })
        .is_err()
    );
    assert!(
        h.apply(&Command::SetListItemChecked {
            block: BlockId(2),
            checked: true,
        })
        .is_err()
    );
    // 不变量：任务项必须无序
    let bad = block(
        3,
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: Some(false),
        },
        "bad",
    );
    assert!(
        h.apply(&Command::InsertBlock {
            after: None,
            block: bad,
        })
        .is_err()
    );
    assert_inv(&h);
}

#[test]
fn split_task_list_item_creates_unchecked_task_item() {
    let task = BlockKind::ListItem {
        ordered: false,
        indent: 1,
        number: 0,
        checked: Some(true),
    };
    let mut h = handler(vec![block(1, task.clone(), "ab")]);
    h.apply(&Command::SplitBlock { at: cur(1, 1) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![
            task,
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: Some(false),
            }
        ]
    );
    assert_eq!(texts(&h), vec!["a", "b"]);
    assert_inv(&h);
}

#[test]
fn set_block_kind_rejects_ordered_task_item() {
    let mut h = handler(vec![block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        },
        "task",
    )]);
    let err = h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: Some(true),
        },
    });
    assert!(err.is_err());
    assert_inv(&h);
}

#[test]
fn split_callout_creates_paragraph_block() {
    let callout = BlockKind::Quote {
        callout: Some(karst_core::CalloutKind::Note),
    };
    let mut h = handler(vec![block(1, callout.clone(), "line")]);
    h.apply(&Command::SplitBlock { at: cur(1, 4) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![callout, BlockKind::Paragraph],
        "Callout 回车应退出为普通段落"
    );
    assert_eq!(texts(&h), vec!["line", ""]);
    assert_inv(&h);
}

#[test]
fn split_image_creates_paragraph_block() {
    let image = BlockKind::Image {
        url: "attachments/a.png".to_owned(),
        alt: "图".to_owned(),
    };
    let mut h = handler(vec![block(1, image.clone(), "![图](attachments/a.png)")]);
    h.apply(&Command::SplitBlock { at: cur(1, 23) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![image, BlockKind::Paragraph],
        "图片块回车应退出为普通段落"
    );
    assert_inv(&h);
}

#[test]
fn set_block_kind_to_image_rejects_multiline_text() {
    let mut h = handler(vec![para(1, "a\nb")]);
    let err = h.apply(&Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Image {
            url: "a".to_owned(),
            alt: "b".to_owned(),
        },
    });
    assert!(err.is_err(), "Image 不允许换行文本");
    assert_inv(&h);
}

#[test]
fn split_math_block_creates_paragraph_block() {
    let mut h = handler(vec![block(1, BlockKind::MathBlock, "$$x$$")]);
    h.apply(&Command::SplitBlock { at: cur(1, 5) }).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::MathBlock, BlockKind::Paragraph]);
    assert_inv(&h);
}

#[test]
fn exit_list_item_empty_top_level_becomes_paragraph() {
    for kind in [
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 2,
            checked: None,
        },
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        },
    ] {
        let mut h = handler(vec![block(1, kind.clone(), "")]);
        h.apply(&Command::ExitBlock { block: BlockId(1) }).unwrap();
        assert_eq!(kinds(&h), vec![BlockKind::Paragraph], "kind={kind:?}");
        assert_inv(&h);
        // 撤销恢复原列表项。
        h.undo().unwrap();
        assert_eq!(kinds(&h), vec![kind]);
    }
}

#[test]
fn exit_list_item_nested_retreats_to_parent_list_type() {
    let unordered_parent = BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: None,
    };
    let ordered_parent = BlockKind::ListItem {
        ordered: true,
        indent: 0,
        number: 1,
        checked: None,
    };
    let task_parent = BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: Some(true),
    };
    let nested_unordered = BlockKind::ListItem {
        ordered: false,
        indent: 1,
        number: 0,
        checked: None,
    };
    let nested_ordered = BlockKind::ListItem {
        ordered: true,
        indent: 2,
        number: 1,
        checked: None,
    };
    let nested_task = BlockKind::ListItem {
        ordered: false,
        indent: 1,
        number: 0,
        checked: Some(false),
    };

    // 无序父级 ← 无序子项：回退到无序同层。
    let mut h = handler(vec![
        block(1, unordered_parent.clone(), "parent"),
        block(2, nested_unordered.clone(), ""),
    ]);
    h.apply(&Command::ExitBlock { block: BlockId(2) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![
            unordered_parent.clone(),
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            }
        ]
    );

    // 有序父级 ← 无序子项：回退到父级有序列表。
    let mut h = handler(vec![
        block(1, ordered_parent.clone(), "parent"),
        block(2, nested_unordered.clone(), ""),
    ]);
    h.apply(&Command::ExitBlock { block: BlockId(2) }).unwrap();
    assert!(matches!(
        &kinds(&h)[1],
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            ..
        }
    ));

    // 任务父级 ← 子项：回退为未勾选任务项。
    let mut h = handler(vec![
        block(1, task_parent.clone(), "parent"),
        block(2, nested_task.clone(), ""),
    ]);
    h.apply(&Command::ExitBlock { block: BlockId(2) }).unwrap();
    assert_eq!(
        kinds(&h)[1],
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        }
    );

    // 多级：二级项先回退到一级，再回退到顶层，再退出为 Paragraph。
    let mut h = handler(vec![
        block(1, unordered_parent.clone(), "parent"),
        block(2, nested_unordered.clone(), "child"),
        block(3, nested_ordered.clone(), ""),
    ]);
    h.apply(&Command::ExitBlock { block: BlockId(3) }).unwrap();
    assert!(matches!(
        &kinds(&h)[2],
        BlockKind::ListItem {
            ordered: false,
            indent: 1,
            ..
        }
    ));
    h.apply(&Command::ExitBlock { block: BlockId(3) }).unwrap();
    assert!(matches!(
        &kinds(&h)[2],
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            ..
        }
    ));
    h.apply(&Command::ExitBlock { block: BlockId(3) }).unwrap();
    assert_eq!(kinds(&h)[2], BlockKind::Paragraph);
    assert_inv(&h);
}

#[test]
fn exit_list_item_rejects_non_list_or_non_empty() {
    let mut h = handler(vec![para(1, "text")]);
    assert!(h.apply(&Command::ExitBlock { block: BlockId(1) }).is_err());
    let mut h = handler(vec![block(
        1,
        BlockKind::ListItem {
            ordered: false,
            indent: 1,
            number: 0,
            checked: None,
        },
        "not empty",
    )]);
    assert!(h.apply(&Command::ExitBlock { block: BlockId(1) }).is_err());
}

#[test]
fn exit_quote_block_trims_empty_line_and_creates_paragraph_with_undo_redo() {
    // 空引用：直接转 Paragraph。
    let mut h = handler(vec![block(
        1,
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Tip),
        },
        "",
    )]);
    h.apply(&Command::ExitBlock { block: BlockId(1) }).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    h.undo().unwrap();
    assert_eq!(
        kinds(&h),
        vec![BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Tip)
        }]
    );

    // 只有一个空行：删掉换行并退回 Paragraph，撤销恢复换行与类型。
    let mut h = handler(vec![block(1, BlockKind::Quote { callout: None }, "\n")]);
    h.apply(&Command::ExitBlock { block: BlockId(1) }).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec![""]);
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Quote { callout: None }]);
    assert_eq!(texts(&h), vec!["\n"]);

    // 有内容 + 尾随空行：保留引用内容，去掉尾部换行，在其后拆出普通段落。
    let mut h = handler(vec![block(
        1,
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Note),
        },
        "line1\nline2\n",
    )]);
    let next_before = h.next_block_id();
    let effect = h.apply(&Command::ExitBlock { block: BlockId(1) }).unwrap();
    assert_eq!(
        kinds(&h),
        vec![
            BlockKind::Quote {
                callout: Some(karst_core::CalloutKind::Note)
            },
            BlockKind::Paragraph
        ]
    );
    assert_eq!(texts(&h), vec!["line1\nline2", ""]);
    let new_id = h.document().blocks[1].id;
    assert_eq!(new_id.0, next_before);
    assert_eq!(effect.created_blocks, vec![new_id]);
    assert_eq!(
        h.cursor().cursor,
        Some(Cursor {
            block: new_id,
            offset: 0
        })
    );
    assert_eq!(h.next_block_id(), next_before + 1);
    assert_inv(&h);

    // 撤销：恢复单块与原始文本，并回退分配器。
    h.undo().unwrap();
    assert_eq!(
        kinds(&h),
        vec![BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Note)
        }]
    );
    assert_eq!(texts(&h), vec!["line1\nline2\n"]);
    assert_eq!(h.next_block_id(), next_before);

    // 重做：复用同一 BlockId。
    h.redo().unwrap();
    assert_eq!(h.document().blocks[1].id, new_id);
    assert_eq!(texts(&h), vec!["line1\nline2", ""]);
    assert_eq!(h.next_block_id(), next_before + 1);
    assert_inv(&h);
}

#[test]
fn exit_block_rejects_quote_without_trailing_empty_line() {
    let mut h = handler(vec![block(1, BlockKind::Quote { callout: None }, "line")]);
    assert!(h.apply(&Command::ExitBlock { block: BlockId(1) }).is_err());
}

#[test]
fn exit_table_block_trims_trailing_empty_line_and_creates_paragraph() {
    let mut h = handler(vec![block(
        1,
        BlockKind::Table,
        "| a | b |\n|---|---|\n| 1 | 2 |\n",
    )]);
    let next_before = h.next_block_id();
    let effect = h.apply(&Command::ExitBlock { block: BlockId(1) }).unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Table, BlockKind::Paragraph]);
    assert_eq!(texts(&h), vec!["| a | b |\n|---|---|\n| 1 | 2 |", ""]);
    let new_id = h.document().blocks[1].id;
    assert_eq!(new_id.0, next_before);
    assert_eq!(effect.created_blocks, vec![new_id]);
    assert_eq!(
        h.cursor().cursor,
        Some(Cursor {
            block: new_id,
            offset: 0
        })
    );
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Table]);
    assert_eq!(texts(&h), vec!["| a | b |\n|---|---|\n| 1 | 2 |\n"]);
    assert_eq!(h.next_block_id(), next_before);
    h.redo().unwrap();
    assert_eq!(kinds(&h), vec![BlockKind::Table, BlockKind::Paragraph]);
    assert_eq!(h.document().blocks[1].id, new_id);
    assert_inv(&h);
}

// ---------- M7c：AI 来源标记 ----------

#[test]
fn apply_ai_batch_marks_changed_blocks_and_undo_redo_journal_replay() {
    let mut h = handler(vec![
        para(1, "alpha"),
        block(2, BlockKind::Heading(2), "beta"),
        para(3, "gamma"),
    ]);
    let original = h.document().clone();
    let commands = vec![
        Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Heading(2),
        },
        Command::InsertText {
            at: cur(1, 5),
            text: "!".to_owned(),
        },
        Command::DeleteBlock { block: BlockId(3) },
    ];
    let effects = h.apply_ai_batch(commands.clone()).unwrap();
    assert!(effects.iter().any(|e| e.content_changed));
    assert_inv(&h);
    assert_eq!(
        h.document().blocks[0].text,
        "alpha!<!-- karst:ai -->",
        "被 AI 修改的块应追加标记"
    );
    assert_eq!(
        h.document().blocks[1].text,
        "beta",
        "未被 AI 触碰的块不应有标记"
    );
    assert_eq!(h.document().blocks.len(), 2, "删除块不产生标记");
    let applied_batch = h.last_applied_batch().unwrap().to_vec();
    assert!(
        applied_batch
            .iter()
            .any(|c| matches!(c, Command::InsertText { text, .. } if text == "<!-- karst:ai -->")),
        "journal 批次应包含标记命令: {applied_batch:?}"
    );

    // 一次撤销恢复原文与原文类型
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);
    assert_inv(&h);
    // 重做恢复标记
    h.redo().unwrap();
    assert_eq!(h.document().blocks[0].text, "alpha!<!-- karst:ai -->");
    assert_eq!(h.document().blocks.len(), 2);

    // journal 回放：对原始文档重放记录的批次得到相同结果
    let mut replay = handler(original.blocks.clone());
    replay.apply_batch(applied_batch).unwrap();
    assert_eq!(replay.document().blocks, h.document().blocks);
}

#[test]
fn apply_ai_batch_dedupes_existing_marker_and_skips_empty_meta_and_unsupported() {
    // 已有标记：再次 AI 修改不应出现两个标记
    let mut h = handler(vec![para(1, "ab<!-- karst:ai -->")]);
    h.apply_ai_batch(vec![Command::InsertText {
        at: cur(1, 1),
        text: "X".to_owned(),
    }])
    .unwrap();
    assert_eq!(h.document().blocks[0].text, "aXb<!-- karst:ai -->");

    // 仅元数据：不产生任何标记
    let mut h = handler(vec![para(1, "plain")]);
    h.apply_ai_batch(vec![Command::SetMeta {
        key: "tags".to_owned(),
        value: serde_json::json!(["ai"]),
    }])
    .unwrap();
    assert_eq!(texts(&h), vec!["plain"]);

    // 目标块类型不支持标记（转为 CodeBlock）：不追加标记
    let mut h = handler(vec![para(1, "code")]);
    h.apply_ai_batch(vec![Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::CodeBlock { lang: None },
    }])
    .unwrap();
    assert_eq!(h.document().blocks[0].text, "code");

    // 替换为空文本：不追加标记
    let mut h = handler(vec![para(1, "abc")]);
    h.apply_ai_batch(vec![Command::DeleteRange {
        start: cur(1, 0),
        end: cur(1, 3),
    }])
    .unwrap();
    assert_eq!(h.document().blocks[0].text, "");
}

#[test]
fn split_block_marker_semantics_for_user_and_ai_batches() {
    // 用户拆分带标记的块：原块保留标记，新块不带标记，撤销精确
    let mut h = handler(vec![para(1, "hello<!-- karst:ai -->")]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::SplitBlock { at: cur(1, 2) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["he<!-- karst:ai -->", "llo"]);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);

    // AI split：原块与新块都带标记（标记块类型允许）
    let mut h = handler(vec![para(1, "hello")]);
    let original = h.document().clone();
    h.apply_ai_batch(vec![Command::SplitBlock { at: cur(1, 2) }])
        .unwrap();
    assert_eq!(
        texts(&h),
        vec!["he<!-- karst:ai -->", "llo<!-- karst:ai -->"]
    );
    assert!(h.document().blocks[1].id.0 != 1);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);

    // 已带标记的块被 AI 再拆分：两边各保留一个标记
    let mut h = handler(vec![para(1, "hello<!-- karst:ai -->")]);
    h.apply_ai_batch(vec![Command::SplitBlock { at: cur(1, 2) }])
        .unwrap();
    assert_eq!(
        texts(&h),
        vec!["he<!-- karst:ai -->", "llo<!-- karst:ai -->"]
    );

    // 在可见文本末尾（标记之前）拆块：相当于块尾拆出空段落，标记留原块
    let mut h = handler(vec![para(1, "hello<!-- karst:ai -->")]);
    h.apply_batch(vec![Command::SplitBlock { at: cur(1, 5) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["hello<!-- karst:ai -->", ""]);
}

#[test]
fn merge_and_cross_block_delete_preserve_single_marker_and_undo() {
    // 前块带标记
    let mut h = handler(vec![para(1, "a<!-- karst:ai -->"), para(2, "b")]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::MergeBlock { block: BlockId(1) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["ab<!-- karst:ai -->"]);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);

    // 后块带标记
    let mut h = handler(vec![para(1, "a"), para(2, "b<!-- karst:ai -->")]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::MergeBlock { block: BlockId(1) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["ab<!-- karst:ai -->"]);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);

    // 两块都带标记：合并后只保留一个
    let mut h = handler(vec![
        para(1, "a<!-- karst:ai -->"),
        para(2, "b<!-- karst:ai -->"),
    ]);
    h.apply_batch(vec![Command::MergeBlock { block: BlockId(1) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["ab<!-- karst:ai -->"]);

    // 跨块删除：end 块的标记保留在合并结果末尾，撤销精确
    let mut h = handler(vec![para(1, "abc<!-- karst:ai -->"), para(2, "def")]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::DeleteRange {
        start: cur(1, 1),
        end: cur(2, 1),
    }])
    .unwrap();
    assert_eq!(texts(&h), vec!["aef<!-- karst:ai -->"]);
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);
}

#[test]
fn insert_text_before_marker_and_reject_inside_marker() {
    let mut h = handler(vec![para(1, "ab<!-- karst:ai -->")]);
    h.apply_batch(vec![Command::InsertText {
        at: cur(1, 2),
        text: "X".to_owned(),
    }])
    .unwrap();
    assert_eq!(texts(&h), vec!["abX<!-- karst:ai -->"]);
    let err = h
        .apply_batch(vec![Command::InsertText {
            at: cur(1, 5),
            text: "Y".to_owned(),
        }])
        .unwrap_err();
    assert!(err.to_string().contains("AI 标记"), "err={err}");
    // 原文本未被破坏
    assert_eq!(texts(&h), vec!["abX<!-- karst:ai -->"]);
}

#[test]
fn set_block_kind_and_exit_block_preserve_or_strip_marker_with_exact_undo() {
    // 支持标记的类型之间转换：保留标记
    let mut h = handler(vec![para(1, "x<!-- karst:ai -->")]);
    h.apply_batch(vec![Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Heading(1),
    }])
    .unwrap();
    assert_eq!(texts(&h), vec!["x<!-- karst:ai -->"]);
    // 转入不支持标记的类型：剥离标记，撤销恢复
    let mut h = handler(vec![para(1, "x<!-- karst:ai -->")]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::CodeBlock { lang: None },
    }])
    .unwrap();
    assert_eq!(texts(&h), vec!["x"]);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);

    // 引用块含尾随空行 + 标记：ExitBlock 去掉换行并在后拆出段落，原块保留标记
    let mut h = handler(vec![block(
        1,
        BlockKind::Quote { callout: None },
        "quoted\n<!-- karst:ai -->",
    )]);
    let original = h.document().clone();
    h.apply_batch(vec![Command::ExitBlock { block: BlockId(1) }])
        .unwrap();
    assert_eq!(texts(&h), vec!["quoted<!-- karst:ai -->", ""]);
    assert!(matches!(h.document().blocks[1].kind, BlockKind::Paragraph));
    assert_inv(&h);
    h.undo().unwrap();
    assert_eq!(h.document().blocks, original.blocks);
}
