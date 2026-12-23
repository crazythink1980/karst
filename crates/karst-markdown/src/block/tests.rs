use super::*;
use crate::options::ParseOptions;
use karst_core::BlockKind;

#[test]
fn parse_fragment_with_default_options_parses_tables() {
    let blocks = parse_fragment("| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert!(
        blocks
            .iter()
            .any(|block| matches!(block.kind, BlockKind::Table))
    );
}

#[test]
fn parse_fragment_with_options_can_disable_tables() {
    let options = ParseOptions {
        tables: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("| a | b |\n|---|---|\n| 1 | 2 |\n", &options);
    assert!(
        blocks
            .iter()
            .all(|block| !matches!(block.kind, BlockKind::Table))
    );
}
