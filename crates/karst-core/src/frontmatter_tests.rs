use super::*;

#[test]
fn rfc3339_helpers_roundtrip() {
    let dt = parse_rfc3339_utc("2026-12-19T14:30:00Z").expect("应能解析 RFC 3339");
    let text = format_rfc3339(&dt);
    let back = parse_rfc3339_utc(&text).expect("格式化结果应可再解析");
    assert_eq!(dt, back);
    assert_eq!(format_rfc3339(&dt), "2026-12-19T14:30:00+00:00".to_owned());
    // 非法文本返回 None
    assert!(parse_rfc3339_utc("not-a-time").is_none());
    assert!(parse_rfc3339_utc("2026-12-19").is_none());
}

#[test]
fn now_utc_is_later_than_fixed_past_time() {
    let past = parse_rfc3339_utc("2020-01-01T00:00:00Z").unwrap();
    assert!(now_utc() > past);
}

#[test]
fn unix_millis_helpers_handle_zero_negative_and_large_values() {
    assert_eq!(
        unix_millis_from_datetime(&datetime_from_unix_millis(0).unwrap()),
        0
    );
    let negative = datetime_from_unix_millis(-1_000).unwrap();
    assert_eq!(unix_millis_from_datetime(&negative), -1_000);
    let dt = parse_rfc3339_utc("2026-12-26T14:51:04.054Z").unwrap();
    let ms = unix_millis_from_datetime(&dt);
    assert_eq!(ms, 1_798_296_664_054);
    assert_eq!(
        unix_millis_from_datetime(&datetime_from_unix_millis(ms).unwrap()),
        ms
    );
    assert!(datetime_from_unix_millis(i64::MAX).is_none());
    assert!(datetime_from_unix_millis(i64::MIN).is_none());
}
