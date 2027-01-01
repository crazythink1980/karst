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

#[test]
fn ime_area_key_quantizes_and_clamps_size() {
    assert_eq!(
        ime_area_key(egui::pos2(10.4, 20.6), egui::vec2(2.2, 18.7)),
        (10, 21, 2, 19)
    );
    assert_eq!(
        ime_area_key(egui::pos2(10.0, 20.0), egui::vec2(0.0, 0.0)),
        (10, 20, 1, 1)
    );
}

#[test]
fn ime_area_cache_only_reports_real_changes() {
    let cache = ImeAreaCache::default();
    assert!(cache.changed(egui::pos2(10.0, 20.0), egui::vec2(2.0, 18.0)));
    assert!(!cache.changed(egui::pos2(10.2, 19.8), egui::vec2(2.1, 18.1)));
    assert!(cache.changed(egui::pos2(10.0, 21.0), egui::vec2(2.0, 18.0)));
}

#[test]
fn open_url_with_system_rejects_empty_url() {
    assert!(open_url_with_system("   ").is_err());
}
