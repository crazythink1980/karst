use super::*;
use karst_core::BlockId;

fn cur() -> Cursor {
    Cursor {
        block: BlockId(1),
        offset: 3,
    }
}

#[test]
fn new_state_is_idle() {
    let s = ImeState::new();
    assert!(!s.is_composing());
    assert_eq!(s.preedit(), "");
    assert_eq!(s.preedit_cursor(), None);
}

#[test]
fn preedit_enters_composing_and_emits_no_commands() {
    let mut s = ImeState::new();
    let out = s.handle(
        ImeEvent::Preedit {
            text: "ni".to_owned(),
            cursor: Some(2),
        },
        &cur(),
    );
    assert!(out.is_empty());
    assert!(s.is_composing());
    assert_eq!(s.preedit(), "ni");
    assert_eq!(s.preedit_cursor(), Some(2));
}

#[test]
fn preedit_update_while_composing_replaces_text() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "ni".to_owned(),
            cursor: Some(2),
        },
        &cur(),
    );
    let out = s.handle(
        ImeEvent::Preedit {
            text: "你".to_owned(),
            cursor: Some(1),
        },
        &cur(),
    );
    assert!(out.is_empty());
    assert!(s.is_composing());
    assert_eq!(s.preedit(), "你");
    assert_eq!(s.preedit_cursor(), Some(1));
}

#[test]
fn empty_preedit_cancels_composition() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "ni".to_owned(),
            cursor: Some(2),
        },
        &cur(),
    );
    let out = s.handle(
        ImeEvent::Preedit {
            text: String::new(),
            cursor: None,
        },
        &cur(),
    );
    assert!(out.is_empty());
    assert!(!s.is_composing());
    assert_eq!(s.preedit(), "");
    assert_eq!(s.preedit_cursor(), None);
}

#[test]
fn commit_while_composing_clears_preedit_and_inserts_text() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "nihao".to_owned(),
            cursor: Some(5),
        },
        &cur(),
    );
    let out = s.handle(ImeEvent::Commit("你好".to_owned()), &cur());
    assert_eq!(
        out,
        vec![Command::InsertText {
            at: cur(),
            text: "你好".to_owned()
        }]
    );
    assert!(!s.is_composing());
    assert_eq!(s.preedit(), "");
    assert_eq!(s.preedit_cursor(), None);
}

#[test]
fn commit_while_idle_also_translates_to_insert_text() {
    let mut s = ImeState::new();
    let out = s.handle(ImeEvent::Commit("a".to_owned()), &cur());
    assert_eq!(
        out,
        vec![Command::InsertText {
            at: cur(),
            text: "a".to_owned()
        }]
    );
    assert!(!s.is_composing());
}

#[test]
fn empty_commit_emits_no_commands() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "x".to_owned(),
            cursor: None,
        },
        &cur(),
    );
    let out = s.handle(ImeEvent::Commit(String::new()), &cur());
    assert!(out.is_empty());
    assert!(!s.is_composing());
    assert_eq!(s.preedit(), "");
}

#[test]
fn disabled_and_focus_lost_discard_preedit_without_commit() {
    for ev in [ImeEvent::Disabled, ImeEvent::FocusLost] {
        let mut s = ImeState::new();
        let _ = s.handle(
            ImeEvent::Preedit {
                text: "ni".to_owned(),
                cursor: Some(1),
            },
            &cur(),
        );
        let out = s.handle(ev, &cur());
        assert!(out.is_empty(), "取消组合不得产生命令");
        assert!(!s.is_composing());
        assert_eq!(s.preedit(), "");
        assert_eq!(s.preedit_cursor(), None);
    }
}

#[test]
fn preedit_cursor_is_clamped_to_char_count() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "中文".to_owned(), // 2 个 char（6 字节）
            cursor: Some(99),
        },
        &cur(),
    );
    assert_eq!(s.preedit_cursor(), Some(2));

    let _ = s.handle(
        ImeEvent::Preedit {
            text: "中文".to_owned(),
            cursor: None,
        },
        &cur(),
    );
    assert_eq!(s.preedit_cursor(), None);
}

#[test]
fn commit_after_cancel_is_treated_as_idle_commit() {
    let mut s = ImeState::new();
    let _ = s.handle(
        ImeEvent::Preedit {
            text: "ni".to_owned(),
            cursor: None,
        },
        &cur(),
    );
    // 取消组合后（空 preedit）再做 Commit，仍是正常提交
    let _ = s.handle(
        ImeEvent::Preedit {
            text: String::new(),
            cursor: None,
        },
        &cur(),
    );
    let out = s.handle(ImeEvent::Commit("你".to_owned()), &cur());
    assert_eq!(
        out,
        vec![Command::InsertText {
            at: cur(),
            text: "你".to_owned()
        }]
    );
}
