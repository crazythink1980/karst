use super::*;
use crate::test_support::TempDir;
use karst_core::{BlockId, Cursor, NoteId, Selection};

fn vault() -> (TempDir, Vault) {
    let tmp = TempDir::new("session");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    (tmp, vault)
}

fn sample_state() -> SessionState {
    SessionState {
        window: WindowSession {
            width: 1280.0,
            height: 800.0,
        },
        active_note: Some(NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap()),
        active_note_path: Some(PathBuf::from("/tmp/vault/notes/x.md")),
        cursor: Some(Cursor {
            block: BlockId(42),
            offset: 3,
        }),
        selection: Some(Selection {
            anchor: Cursor {
                block: BlockId(42),
                offset: 1,
            },
            focus: Cursor {
                block: BlockId(42),
                offset: 3,
            },
        }),
        sidebar_width: 240.0,
        right_panel_open: true,
        sidebar_scroll: 12.5,
        editor_scroll: 33.0,
        theme: "light".to_owned(),
    }
}

#[test]
fn session_path_is_sessions_window_id_json() {
    let (_tmp, v) = vault();
    assert_eq!(v.session_path("main"), v.sessions_dir().join("main.json"));
    // window_id 中的路径分隔符被安全化
    assert_eq!(v.session_path("a/b"), v.sessions_dir().join("a_b.json"));
}

#[test]
fn missing_session_returns_none() {
    let (_tmp, v) = vault();
    assert_eq!(v.session_read("main").unwrap(), None);
}

#[test]
fn write_then_read_roundtrip() {
    let (_tmp, v) = vault();
    let state = sample_state();
    v.session_write("main", &state).unwrap();
    let back = v.session_read("main").unwrap().expect("应能读回");
    assert_eq!(back, state);
}

#[test]
fn overwrite_replaces_previous_session() {
    let (_tmp, v) = vault();
    let s1 = sample_state();
    v.session_write("main", &s1).unwrap();
    let mut s2 = s1.clone();
    s2.editor_scroll = 99.0;
    s2.cursor = None;
    v.session_write("main", &s2).unwrap();
    let back = v.session_read("main").unwrap().unwrap();
    assert_eq!(back, s2);
}

#[test]
fn corrupt_json_returns_none() {
    let (_tmp, v) = vault();
    let path = v.session_path("main");
    fs::write(&path, b"{ not valid json").unwrap();
    assert_eq!(v.session_read("main").unwrap(), None);
}

#[test]
fn partial_json_uses_defaults_for_missing_fields() {
    let (_tmp, v) = vault();
    let path = v.session_path("main");
    fs::write(&path, b"{}").unwrap();
    let back = v.session_read("main").unwrap().expect("空对象应能解析");
    assert_eq!(back, SessionState::default());
    // 只给 window 的一部分字段，另一个字段用默认值
    fs::write(&path, br#"{"window":{"width":800.0}}"#).unwrap();
    let back = v.session_read("main").unwrap().unwrap();
    assert_eq!(back.window.width, 800.0);
    assert_eq!(back.window.height, WindowSession::default().height);
}

#[test]
fn defaults_are_sensible() {
    let s = SessionState::default();
    assert_eq!(s.window.width, 1000.0);
    assert_eq!(s.window.height, 700.0);
    assert_eq!(s.active_note, None);
    assert_eq!(s.active_note_path, None);
    assert_eq!(s.cursor, None);
    assert_eq!(s.selection, None);
    assert!(!s.right_panel_open);
}

#[test]
fn write_creates_missing_sessions_directory() {
    let (_tmp, v) = vault();
    fs::remove_dir_all(v.sessions_dir()).unwrap();
    v.session_write("main", &SessionState::default()).unwrap();
    assert!(v.session_path("main").is_file());
}

#[test]
fn sessions_of_different_windows_are_isolated() {
    let (_tmp, v) = vault();
    let a = SessionState {
        editor_scroll: 1.0,
        ..SessionState::default()
    };
    let b = SessionState {
        editor_scroll: 2.0,
        ..SessionState::default()
    };
    v.session_write("win-a", &a).unwrap();
    v.session_write("win-b", &b).unwrap();
    assert_eq!(v.session_read("win-a").unwrap().unwrap().editor_scroll, 1.0);
    assert_eq!(v.session_read("win-b").unwrap().unwrap().editor_scroll, 2.0);
}
