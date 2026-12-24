use super::*;
use karst_core::{BlockId, InlineKind};

fn para(text: &str) -> Block {
    Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

#[test]
fn reveal_inside_and_at_edge_of_bold_run() {
    let block = para("**bold** text");
    let inside = RevealState::compute(&block, 4);
    assert_eq!(inside.source_block, Some(BlockId(1)));
    assert_eq!(inside.reveal_kind, Some(InlineKind::Bold));
    assert_eq!(inside.inline_reveal, Some((2, 6)));

    // 光标在 run 之前边缘（|**bold**）也应揭示
    let edge_before = RevealState::compute(&block, 0);
    assert_eq!(edge_before.reveal_kind, Some(InlineKind::Bold));
    // 光标在 run 之后边缘
    let edge_after = RevealState::compute(&block, 8);
    assert_eq!(edge_after.reveal_kind, Some(InlineKind::Bold));
}

#[test]
fn reveal_none_when_cursor_leaves_inline_run() {
    let block = para("**bold** plain text");
    let state = RevealState::compute(&block, 3);
    assert!(state.inline_reveal.is_some(), "在 run 内应揭示");
    let outside = RevealState::compute(&block, block.text.chars().count() - 1);
    assert_eq!(outside.inline_reveal, None);
    assert_eq!(outside.reveal_kind, None);
}

#[test]
fn plain_text_has_no_inline_reveal() {
    let block = para("plain text");
    let state = RevealState::compute(&block, 3);
    assert_eq!(state.source_block, Some(BlockId(1)));
    assert_eq!(state.inline_reveal, None);
}

mod reading_column_tests {
    use super::super::*;

    #[test]
    fn reading_column_caps_and_centers() {
        assert_eq!(layout_width_for(1600.0), READING_MAX_WIDTH);
        assert_eq!(layout_width_for(600.0), 600.0 - 2.0 * H_PADDING);
        let layout_width = layout_width_for(1600.0);
        let left = column_left(0.0, 1600.0, layout_width);
        assert_eq!(left, (1600.0 - READING_MAX_WIDTH) / 2.0);
        let narrow = layout_width_for(600.0);
        assert_eq!(column_left(0.0, 600.0, narrow), H_PADDING);
    }
}

#[test]
fn reveal_highlight_maps_to_highlight_kind() {
    let block = para("a ==hi== b");
    let state = RevealState::compute(&block, 5);
    assert_eq!(state.reveal_kind, Some(InlineKind::Highlight));
    assert_eq!(state.inline_reveal, Some((4, 6)));
}
