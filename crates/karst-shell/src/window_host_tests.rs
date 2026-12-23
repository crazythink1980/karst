use super::*;

#[test]
fn logical_size_divides_by_scale_factor() {
    assert_eq!(to_logical_size(2000, 1400, 2.0), (1000.0, 700.0));
    assert_eq!(to_logical_size(1000, 700, 1.0), (1000.0, 700.0));
    assert_eq!(to_logical_size(1500, 1050, 1.5), (1000.0, 700.0));
}

#[test]
fn logical_size_falls_back_for_invalid_scale() {
    assert_eq!(to_logical_size(800, 600, 0.0), (800.0, 600.0));
    assert_eq!(to_logical_size(800, 600, -1.0), (800.0, 600.0));
    assert_eq!(to_logical_size(800, 600, f64::NAN), (800.0, 600.0));
}
