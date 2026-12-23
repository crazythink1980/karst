use super::*;

#[test]
fn repaint_decision_is_immediate_only_for_zero_delay() {
    assert!(should_request_redraw(Duration::ZERO));
    assert!(!should_request_redraw(Duration::from_millis(16)));
    assert!(!should_request_redraw(Duration::MAX));
}

#[test]
fn shell_event_variants_are_debug_and_clone() {
    let e = ShellEvent::Wake;
    assert_eq!(e.clone(), ShellEvent::Wake);
    assert!(format!("{e:?}").contains("Wake"));
}
