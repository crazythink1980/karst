use super::ParseOptions;

#[test]
fn default_options_preserve_existing_behavior() {
    let options = ParseOptions::default();
    assert!(options.tables);
    assert!(options.strikethrough);
    assert!(options.highlight);
    assert!(options.superscript);
    assert!(options.subscript);
    assert!(options.task_lists);
    assert!(options.footnotes);
    assert!(options.math);
    assert!(options.wikilinks);
    assert!(options.callouts);
}

#[test]
fn options_declare_supported_partial_and_reserved_matrix() {
    assert_eq!(
        ParseOptions::FULLY_SUPPORTED,
        &[
            "tables",
            "strikethrough",
            "highlight",
            "superscript",
            "subscript",
            "task_lists",
            "footnotes",
            "callouts",
            "math",
            "wikilinks",
        ]
    );
    assert!(ParseOptions::PARTIAL.is_empty());
    assert!(ParseOptions::RESERVED.is_empty());
}
