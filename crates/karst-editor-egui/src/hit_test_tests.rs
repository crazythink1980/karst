use super::*;
use egui::{pos2, vec2};
use karst_core::BlockKind;
use karst_core::{Block, BlockId, Document, Frontmatter};
use karst_editor::{FixedWidthMeasurer, LayoutCache, Style};

use crate::measurer::{EguiTextMeasurer, layout_galley};
use crate::render::font_and_line_height;

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

fn divider(id: u64) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Divider,
        text: String::new(),
    }
}

/// 用 FixedWidthMeasurer（每 char 10px、行高 10）建立布局缓存
fn cache_for_with_gap(blocks: &[Block], width: f32, paragraph_gap: f32) -> MemoryLayoutCache {
    let style = Style {
        font_size: 10.0,
        line_height: 10.0,
        paragraph_gap,
        heading_gap_before: 0.0,
        list_gap: 0.0,
        heading_scale: [1.0; 6],
        code_font_size: 10.0,
    };
    let measurer = FixedWidthMeasurer::new(10.0);
    let mut cache = MemoryLayoutCache::new();
    let order: Vec<BlockId> = blocks.iter().map(|b| b.id).collect();
    cache.set_document_order(&order);
    for b in blocks {
        cache.layout_block(b, width, &style, &measurer);
    }
    cache
}

/// 块间距 0 的缓存（段落高度 = 行数 × 10）
fn cache_for(blocks: &[Block], width: f32) -> MemoryLayoutCache {
    cache_for_with_gap(blocks, width, 0.0)
}

fn doc(blocks: Vec<Block>) -> Document {
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

/// 文本列：x ∈ [0, 100)、y ∈ [0, 100)
fn rect() -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0))
}

#[test]
fn click_within_first_line_maps_to_char_proportionally() {
    let blocks = vec![para(1, "abcd")];
    let d = doc(blocks.clone());
    // 宽度 25 → 每行 2 char（"ab"、"cd"），行高 10、宽 20
    let cache = cache_for(&blocks, 25.0);
    // 行 0：x=10 → frac 0.5 → round(1) = 1
    assert_eq!(
        hit_test(pos2(10.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 1
        })
    );
    // 行 0 左边缘 → 0
    assert_eq!(
        hit_test(pos2(0.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    // 行 0 超出右边缘 → 行末 2
    assert_eq!(
        hit_test(pos2(80.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    // 行 1（y=15）：offset = 2 + 1 = 3（x=10） / 2（x=0） / 4（x 超右）
    assert_eq!(
        hit_test(pos2(10.0, 15.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
    assert_eq!(
        hit_test(pos2(0.0, 15.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    assert_eq!(
        hit_test(pos2(80.0, 15.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 4
        })
    );
}

#[test]
fn click_in_second_block_uses_cumulative_heights() {
    let blocks = vec![para(1, "ab"), para(2, "wxyz")];
    let d = doc(blocks.clone());
    // 每块 1 行高 10；width 100 → 每行 10 char
    let cache = cache_for(&blocks, 100.0);
    assert_eq!(cache.total_height(), 20.0);
    // y=15 → 第二块（top=10），rel_y=5；x=30 → 4 char 行宽 40 → frac 0.75 → round(3)
    assert_eq!(
        hit_test(pos2(30.0, 15.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(2),
            offset: 3
        })
    );
}

#[test]
fn scroll_offsets_content_y() {
    let blocks = vec![para(1, "ab"), para(2, "wxyz")];
    let d = doc(blocks.clone());
    let cache = cache_for(&blocks, 100.0);
    // scroll_y=10：屏幕 top y=0..10 对应内容 y=10..20 → 第二块
    assert_eq!(
        hit_test(pos2(0.0, 5.0), rect(), 10.0, &d, &cache),
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );
    // scroll_y=10、屏幕 y=15 → 内容 y=25，超出总高 20 → block_at_y 取末块（block 2），
    // rel_y = 25 - 10 = 15 → 超出最后一行 → 取最后一行
    assert_eq!(
        hit_test(pos2(0.0, 15.0), rect(), 10.0, &d, &cache),
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );
}

#[test]
fn click_outside_editor_rect_is_none() {
    let blocks = vec![para(1, "abcd")];
    let d = doc(blocks.clone());
    let cache = cache_for(&blocks, 100.0);
    assert_eq!(hit_test(pos2(-1.0, 5.0), rect(), 0.0, &d, &cache), None);
    assert_eq!(hit_test(pos2(101.0, 5.0), rect(), 0.0, &d, &cache), None);
    assert_eq!(hit_test(pos2(5.0, -1.0), rect(), 0.0, &d, &cache), None);
    assert_eq!(hit_test(pos2(5.0, 101.0), rect(), 0.0, &d, &cache), None);
}

#[test]
fn click_on_divider_goes_to_previous_text_block_end() {
    let blocks = vec![para(1, "abc"), divider(2), para(3, "de")];
    let d = doc(blocks.clone());
    // 用块间距 8：p1 高 18、divider 高 8、p3 高 18 → prefix [0,18,26,44]
    let cache = cache_for_with_gap(&blocks, 100.0, 8.0);
    // y=22 落在 divider（18..26）
    assert_eq!(
        hit_test(pos2(5.0, 22.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
}

#[test]
fn click_on_leading_divider_goes_to_next_text_block_start() {
    let blocks = vec![divider(1), para(2, "de")];
    let d = doc(blocks.clone());
    // divider 高 8（0..8），p2 高 18（8..26）
    let cache = cache_for_with_gap(&blocks, 100.0, 8.0);
    assert_eq!(
        hit_test(pos2(5.0, 4.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );
}

#[test]
fn click_on_document_with_only_divider_returns_divider_cursor() {
    let blocks = vec![divider(1)];
    let d = doc(blocks.clone());
    let cache = cache_for_with_gap(&blocks, 100.0, 8.0);
    assert_eq!(
        hit_test(pos2(5.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
}

#[test]
fn cjk_chars_counted_as_single_char_offsets() {
    // "你好世界" 4 char；FixedWidth width 100 → 一行；每 char 10px，行宽 40
    let blocks = vec![para(1, "你好世界")];
    let d = doc(blocks.clone());
    let cache = cache_for(&blocks, 100.0);
    // x=30 → frac 0.75 → round(3)
    assert_eq!(
        hit_test(pos2(30.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
}

#[test]
fn list_item_indent_shifts_text_column() {
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::ListItem {
            ordered: false,
            indent: 2,
            number: 0,
            checked: None,
        },
        text: "abcd".to_owned(),
    }];
    let d = doc(blocks.clone());
    let cache = cache_for(&blocks, 100.0);
    // text_offset_x = 2 * 16 + 26（标记列）= 58；
    // x=58 → offset 0；x=68 → 行宽 42 的约 0.24 → round(1)
    assert_eq!(
        hit_test(pos2(58.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    assert_eq!(
        hit_test(pos2(68.0, 5.0), rect(), 0.0, &d, &cache),
        Some(Cursor {
            block: BlockId(1),
            offset: 1
        })
    );
}

#[test]
fn empty_cache_returns_none() {
    let d = doc(vec![]);
    let cache = MemoryLayoutCache::new();
    assert_eq!(hit_test(pos2(5.0, 5.0), rect(), 0.0, &d, &cache), None);
}

#[test]
fn galley_hit_test_matches_real_cursor_positions() {
    let ctx = egui::Context::default();
    let blocks = vec![para(1, "iW中")];
    let d = doc(blocks.clone());
    let style = Style::default();
    let mut checked = false;
    let full = ctx.run_ui(egui::RawInput::default(), |_ui| {
        let mut cache = MemoryLayoutCache::new();
        cache.set_document_order(&[BlockId(1)]);
        let measurer = EguiTextMeasurer::new(ctx.clone());
        cache.layout_block(&blocks[0], 100.0, &style, &measurer);

        let (font_id, line_height) = font_and_line_height(&blocks[0], &style);
        let galley = layout_galley(
            &ctx,
            &blocks[0].text,
            font_id,
            line_height,
            100.0,
            egui::Color32::from_gray(30),
        );
        let target = galley.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(1),
            prefer_next_row: false,
        });
        let hit = hit_test_galley(
            pos2(target.left(), target.top() + 1.0),
            rect(),
            0.0,
            &d,
            &cache,
            &ctx,
            &style,
        );
        assert_eq!(
            hit,
            Some(Cursor {
                block: BlockId(1),
                offset: 1
            })
        );
        checked = true;
    });
    full.drop_without_applying_deltas();
    assert!(checked);
}
