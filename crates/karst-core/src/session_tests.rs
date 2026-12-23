use super::*;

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
fn serde_missing_fields_use_defaults() {
    let back: SessionState = serde_json::from_str(r#"{"window":{"width":800.0}}"#).unwrap();
    assert_eq!(back.window.width, 800.0);
    assert_eq!(back.window.height, 700.0);
    assert_eq!(back.cursor, None);
}
