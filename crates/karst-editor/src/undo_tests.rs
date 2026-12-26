use super::*;
use karst_core::{AppliedRecord, BlockId, Command, EditorSelectionSnapshot};

/// 构造一条仅用 `inverse` 区分身份的记录
fn rec(tag: u64) -> AppliedRecord {
    AppliedRecord {
        forward: Vec::new(),
        inverse: vec![Command::DeleteBlock {
            block: BlockId(tag),
        }],
        cursor_before: EditorSelectionSnapshot::default(),
        cursor_after: EditorSelectionSnapshot::default(),
        allocated_block_ids: 0,
    }
}

fn tag_of(r: &AppliedRecord) -> u64 {
    match r.inverse.first() {
        Some(Command::DeleteBlock { block }) => block.0,
        _ => u64::MAX,
    }
}

#[test]
fn new_stack_is_empty() {
    let mut s = UndoStack::new(4);
    assert!(!s.can_undo());
    assert!(!s.can_redo());
    assert_eq!(s.undo_len(), 0);
    assert_eq!(s.redo_len(), 0);
    assert!(s.pop_undo().is_none());
    assert!(s.pop_redo().is_none());
}

#[test]
fn push_then_pop_undo() {
    let mut s = UndoStack::new(4);
    s.push(rec(1));
    assert!(s.can_undo());
    assert_eq!(s.last_undo().map(tag_of), Some(1));
    let popped = s.pop_undo().expect("应有记录");
    assert_eq!(tag_of(&popped), 1);
    assert!(!s.can_undo());
}

#[test]
fn push_clears_redo() {
    let mut s = UndoStack::new(4);
    s.push(rec(1));
    let r = s.pop_undo().unwrap();
    s.push_redo(r);
    assert!(s.can_redo());

    s.push(rec(2));
    assert!(!s.can_redo(), "新记录 push 必须清空 redo 栈");
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn overflow_drops_oldest() {
    let mut s = UndoStack::new(2);
    s.push(rec(1));
    s.push(rec(2));
    s.push(rec(3));
    assert_eq!(s.undo_len(), 2);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 3);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 2);
    assert!(!s.can_undo(), "最旧的记录 1 应已被丢弃");
}

#[test]
fn zero_depth_is_clamped_to_one() {
    let mut s = UndoStack::new(0);
    s.push(rec(1));
    s.push(rec(2));
    assert_eq!(s.undo_len(), 1);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 2);
}

#[test]
fn redo_is_lifo_and_push_after_redo_keeps_remaining_redo() {
    let mut s = UndoStack::new(4);
    s.push_redo(rec(1));
    s.push_redo(rec(2));

    let r2 = s.pop_redo().expect("redo 栈非空");
    assert_eq!(tag_of(&r2), 2);
    assert_eq!(s.redo_len(), 1);
    assert_eq!(tag_of(s.last_redo().unwrap()), 1);

    // redo 后把重新生成 inverse 的记录推回 undo；redo 栈剩余记录保留
    s.push_after_redo(rec(20));
    assert_eq!(s.undo_len(), 1);
    assert_eq!(tag_of(s.last_undo().unwrap()), 20);
    assert_eq!(s.redo_len(), 1);
    assert_eq!(s.redo_len(), 1, "同一条记录不能留在 redo 栈中重复 redo");

    let r1 = s.pop_redo().unwrap();
    assert_eq!(tag_of(&r1), 1);
    assert!(!s.can_redo());
}

#[test]
fn push_after_redo_respects_max_depth_without_clearing_redo() {
    let mut s = UndoStack::new(2);
    s.push_redo(rec(9));
    s.push_after_redo(rec(1));
    s.push_after_redo(rec(2));
    s.push_after_redo(rec(3));
    assert_eq!(s.undo_len(), 2);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 3);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 2);
    assert!(s.can_redo(), "push_after_redo 不应清空 redo");
}

#[test]
fn clear_empties_both_stacks() {
    let mut s = UndoStack::new(4);
    s.push(rec(1));
    s.push_redo(rec(2));
    s.clear();
    assert!(!s.can_undo());
    assert!(!s.can_redo());
}

#[test]
fn default_depth_is_bounded_and_undo_respects_byte_budget() {
    assert_eq!(DEFAULT_UNDO_DEPTH, 256);

    // 预算极小：每次 push 后最多保留最新一条（第一条件 len>1）。
    let mut s = UndoStack::with_budget(10, 1);
    s.push(rec(1));
    s.push(rec(2));
    assert_eq!(s.undo_len(), 1);
    assert_eq!(tag_of(&s.pop_undo().unwrap()), 2);
    assert_eq!(s.estimated_bytes(), 0, "弹出最后一条后字节预算应归零");

    // 常规预算下，大量带文本的记录会从最旧开始淘汰，同时保留最新记录。
    let mut s = UndoStack::with_budget(100, 2048);
    for tag in 0..20u64 {
        s.push(AppliedRecord {
            forward: vec![Command::InsertText {
                at: karst_core::Cursor {
                    block: BlockId(tag),
                    offset: 0,
                },
                text: "x".repeat(512),
            }],
            inverse: Vec::new(),
            cursor_before: EditorSelectionSnapshot::default(),
            cursor_after: EditorSelectionSnapshot::default(),
            allocated_block_ids: 0,
        });
    }
    assert!(s.undo_len() < 20, "字节预算应淘汰旧命令");
    assert!(s.estimated_bytes() < 4096, "字节数应保持在预算附近");
    assert!(
        matches!(
            s.last_undo().and_then(|record| record.forward.first()),
            Some(Command::InsertText { at, .. }) if at.block == BlockId(19)
        ),
        "最新记录必须保留"
    );
}
