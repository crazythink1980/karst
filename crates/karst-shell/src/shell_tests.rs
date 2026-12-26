use super::*;

#[test]
fn repaint_decision_is_immediate_only_for_zero_delay() {
    assert!(should_request_redraw(Duration::ZERO));
    assert!(!should_request_redraw(Duration::from_millis(16)));
    assert!(!should_request_redraw(Duration::MAX));
}

#[test]
fn delayed_repaint_deadline_schedules_finite_delays_only() {
    let now = Instant::now();
    assert_eq!(delayed_repaint_deadline(Duration::ZERO, now), None);
    assert_eq!(
        delayed_repaint_deadline(Duration::from_millis(16), now),
        Some(now + Duration::from_millis(16))
    );
    assert_eq!(delayed_repaint_deadline(Duration::MAX, now), None);
    assert_eq!(
        delayed_repaint_deadline(Duration::from_secs(7200), now),
        None
    );
}

#[test]
fn redraw_requested_does_not_trigger_another_redraw_from_egui_response() {
    assert!(!should_request_redraw_for_event(
        &WindowEvent::RedrawRequested,
        true
    ));
    assert!(should_request_redraw_for_event(
        &WindowEvent::Focused(true),
        true
    ));
    assert!(!should_request_redraw_for_event(
        &WindowEvent::Focused(true),
        false
    ));
}

#[test]
fn shell_event_variants_are_debug_and_clone() {
    let e = ShellEvent::Wake;
    assert_eq!(e.clone(), ShellEvent::Wake);
    assert!(format!("{e:?}").contains("Wake"));
}
