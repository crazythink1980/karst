use super::*;
use crate::measure::FixedWidthMeasurer;
use std::cell::RefCell;

fn style() -> Style {
    Style {
        font_size: 10.0,
        line_height: 10.0,
        paragraph_gap: 0.0,
        heading_gap_before: 0.0,
        list_gap: 0.0,
        heading_scale: [1.0; 6],
        code_font_size: 10.0,
    }
}

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

fn vp(scroll_y: f32, height: f32) -> Viewport {
    Viewport {
        scroll_y,
        height,
        width: 100.0,
    }
}

/// 记录收到的 TextStyle 并按 line_height 返回单行结果
struct RecordingMeasurer {
    seen: RefCell<Vec<TextStyle>>,
}

impl RecordingMeasurer {
    fn new() -> Self {
        Self {
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl TextMeasurer for RecordingMeasurer {
    fn measure(
        &self,
        text: &str,
        style: &TextStyle,
        _max_width: f32,
    ) -> crate::measure::MeasuredText {
        self.seen.borrow_mut().push(*style);
        let chars = text.chars().count();
        crate::measure::MeasuredText {
            lines: vec![crate::measure::MeasuredLine {
                text: text.to_owned(),
                char_start: 0,
                char_end: chars,
                width: 1.0,
            }],
            total_width: 1.0,
            total_height: style.line_height,
        }
    }
}

#[test]
fn paragraph_layout_and_cache_hit() {
    let mut cache = MemoryLayoutCache::new();
    let m = FixedWidthMeasurer::new(10.0);
    let b = para(1, "abcd");
    // width 25 → 每行 2 char → 2 行 × 10 = 20
    let layout = cache.layout_block(&b, 25.0, &style(), &m).clone();
    assert_eq!(layout.lines.len(), 2);
    assert_eq!(layout.height, 20.0);
    assert_eq!(layout.width, 25.0);
    assert_eq!(layout.lines[0].y, 0.0);
    assert_eq!(layout.lines[1].y, 10.0);
    assert_eq!(layout.lines[1].char_start, 2);
    assert_eq!(layout.lines[1].char_end, 4);
    assert_eq!(cache.total_height(), 20.0);

    // 缓存命中：内容变了但未 invalidate，仍返回旧布局
    let changed = para(1, "ab");
    let cached = cache.layout_block(&changed, 25.0, &style(), &m).clone();
    assert_eq!(cached.height, 20.0);

    // invalidate 后重算
    cache.invalidate(BlockId(1));
    let fresh = cache.layout_block(&changed, 25.0, &style(), &m).clone();
    assert_eq!(fresh.lines.len(), 1);
    assert_eq!(fresh.height, 10.0);
    assert_eq!(cache.total_height(), 10.0);
}

#[test]
fn heading_scale_and_code_font_are_passed_to_measurer() {
    let mut cache = MemoryLayoutCache::new();
    let rec = RecordingMeasurer::new();

    let heading = Block {
        id: BlockId(1),
        kind: BlockKind::Heading(1),
        text: "T".to_owned(),
    };
    let mut st = style();
    st.heading_scale = [2.0, 1.5, 1.25, 1.0, 1.0, 1.0];
    st.code_font_size = 8.0;
    let l = cache.layout_block(&heading, 100.0, &st, &rec).clone();
    assert_eq!(l.height, 20.0); // line_height 10 × scale 2.0
    assert_eq!(l.lines[0].height, 20.0);

    let code = Block {
        id: BlockId(2),
        kind: BlockKind::CodeBlock { lang: None },
        text: "x".to_owned(),
    };
    let l2 = cache.layout_block(&code, 100.0, &st, &rec).clone();
    assert_eq!(l2.height, 10.0);

    let seen = rec.seen.borrow();
    assert_eq!(seen.len(), 2);
    // Heading(1)：字号 = 10 × 2.0，行高 = 10 × 2.0
    assert_eq!(
        seen[0],
        TextStyle {
            font_size: 20.0,
            line_height: 20.0,
            monospace: false
        }
    );
    // CodeBlock：字号 = code_font_size，行高 = style.line_height，等宽 = true
    assert_eq!(
        seen[1],
        TextStyle {
            font_size: 8.0,
            line_height: 10.0,
            monospace: true
        }
    );
}

#[test]
fn heading_levels_use_matching_scale() {
    let mut cache = MemoryLayoutCache::new();
    let rec = RecordingMeasurer::new();
    let mut st = style();
    st.heading_scale = [3.0, 2.0, 1.0, 1.0, 1.0, 1.0];
    let h2 = Block {
        id: BlockId(7),
        kind: BlockKind::Heading(2),
        text: "T".to_owned(),
    };
    let l = cache.layout_block(&h2, 100.0, &st, &rec).clone();
    assert_eq!(l.height, 20.0); // scale 2.0 × line_height 10
}

#[test]
fn table_source_layout_uses_body_font_not_code_font() {
    let mut cache = MemoryLayoutCache::new();
    let rec = RecordingMeasurer::new();
    let mut st = style();
    st.code_font_size = 8.0;
    let table = Block {
        id: BlockId(8),
        kind: BlockKind::Table,
        text: "| a | b |".to_owned(),
    };
    let _ = cache.layout_block(&table, 100.0, &st, &rec).clone();
    let seen = rec.seen.borrow();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        seen[0],
        TextStyle {
            font_size: st.font_size,
            line_height: st.line_height,
            monospace: false
        },
        "表格源码布局应与渲染表格一致，使用正文比例字体"
    );
}

#[test]
fn divider_has_gap_height_and_no_lines() {
    let mut cache = MemoryLayoutCache::new();
    let m = FixedWidthMeasurer::new(10.0);
    let mut st = style();
    st.paragraph_gap = 12.0;
    let d = Block {
        id: BlockId(3),
        kind: BlockKind::Divider,
        text: String::new(),
    };
    let l = cache.layout_block(&d, 100.0, &st, &m).clone();
    assert!(l.lines.is_empty());
    assert_eq!(l.height, 12.0);
    assert_eq!(cache.total_height(), 12.0);
}

#[test]
fn paragraph_gap_is_added_to_block_height() {
    let mut cache = MemoryLayoutCache::new();
    let m = FixedWidthMeasurer::new(10.0);
    let mut st = style();
    st.paragraph_gap = 4.0;
    let l = cache.layout_block(&para(1, "abcd"), 25.0, &st, &m).clone();
    assert_eq!(l.height, 20.0 + 4.0);
}

fn five_block_cache() -> (MemoryLayoutCache, FixedWidthMeasurer) {
    let mut cache = MemoryLayoutCache::new();
    let m = FixedWidthMeasurer::new(10.0);
    for i in 1..=5u64 {
        cache.layout_block(&para(i, "a"), 100.0, &style(), &m);
    }
    (cache, m)
}

fn id_nums(ids: &[BlockId]) -> Vec<u64> {
    ids.iter().map(|b| b.0).collect()
}

#[test]
fn visible_blocks_middle_viewport_with_buffers() {
    let (cache, _) = five_block_cache();
    assert_eq!(cache.total_height(), 50.0);
    // 视口 [15, 25) 覆盖块 1、2（索引）；上下各扩 1 → 索引 0..4
    let v = cache.visible_blocks(&vp(15.0, 10.0));
    assert_eq!(id_nums(v), vec![1, 2, 3, 4]);
}

#[test]
fn visible_blocks_at_top_has_only_lower_buffer() {
    let (cache, _) = five_block_cache();
    // 视口 [0, 10) 覆盖块 0；下扩 1 → 索引 0..2
    assert_eq!(id_nums(cache.visible_blocks(&vp(0.0, 10.0))), vec![1, 2]);
}

#[test]
fn visible_blocks_at_bottom_has_only_upper_buffer() {
    let (cache, _) = five_block_cache();
    // 视口 [40, 50) 覆盖块 4；上扩 1 → 索引 3..5
    assert_eq!(id_nums(cache.visible_blocks(&vp(40.0, 10.0))), vec![4, 5]);
}

#[test]
fn visible_blocks_viewport_beyond_end_returns_last_block_as_buffer() {
    let (cache, _) = five_block_cache();
    assert_eq!(id_nums(cache.visible_blocks(&vp(100.0, 10.0))), vec![5]);
}

#[test]
fn visible_blocks_viewport_taller_than_document_returns_all() {
    let (cache, _) = five_block_cache();
    assert_eq!(
        id_nums(cache.visible_blocks(&vp(0.0, 500.0))),
        vec![1, 2, 3, 4, 5]
    );
}

#[test]
fn visible_blocks_viewport_covering_whole_doc_between_boundaries() {
    let (cache, _) = five_block_cache();
    // 视口 [10, 40) 覆盖块 1,2,3；缓冲区扩到全部 5 个
    assert_eq!(
        id_nums(cache.visible_blocks(&vp(10.0, 30.0))),
        vec![1, 2, 3, 4, 5]
    );
}

#[test]
fn visible_blocks_empty_cache_and_cleared_cache() {
    let cache = MemoryLayoutCache::new();
    assert!(cache.visible_blocks(&vp(0.0, 100.0)).is_empty());
    assert_eq!(cache.total_height(), 0.0);

    let (mut cache, _) = five_block_cache();
    cache.clear();
    assert!(cache.visible_blocks(&vp(0.0, 100.0)).is_empty());
    assert_eq!(cache.total_height(), 0.0);
    // clear 后可以重新布局
    let m = FixedWidthMeasurer::new(10.0);
    cache.layout_block(&para(9, "a"), 100.0, &style(), &m);
    assert_eq!(id_nums(cache.visible_blocks(&vp(0.0, 5.0))), vec![9]);
}

#[test]
fn invalidate_reduces_total_height_until_re_layout() {
    let (mut cache, m) = five_block_cache();
    cache.invalidate(BlockId(2));
    // 未测量的块高度按 0 计
    assert_eq!(cache.total_height(), 40.0);
    cache.layout_block(&para(2, "a"), 100.0, &style(), &m);
    assert_eq!(cache.total_height(), 50.0);
}

#[test]
fn set_document_order_reorders_slices_and_drops_removed_ids() {
    let (mut cache, m) = five_block_cache();
    // 顺序调整为 [3, 1, 2]（5、4 被移除）
    cache.set_document_order(&[BlockId(3), BlockId(1), BlockId(2)]);
    assert_eq!(cache.total_height(), 30.0);
    // 视口 [0, 10) 覆盖索引 0（ID 3）+ 下缓冲 → [3, 1]
    assert_eq!(id_nums(cache.visible_blocks(&vp(0.0, 10.0))), vec![3, 1]);
    // 被丢弃的 ID 不在缓存中：重新布局会追加到末尾并重算
    cache.layout_block(&para(4, "a"), 100.0, &style(), &m);
    assert_eq!(cache.total_height(), 40.0);
    assert_eq!(
        id_nums(cache.visible_blocks(&vp(30.0, 10.0))),
        vec![2, 4] // 顺序 [3,1,2,4]：视口覆盖末尾 ID 4，上缓冲为 ID 2
    );
}

#[test]
fn layout_order_appends_unseen_blocks() {
    let mut cache = MemoryLayoutCache::new();
    let m = FixedWidthMeasurer::new(10.0);
    cache.layout_block(&para(20, "a"), 100.0, &style(), &m);
    cache.layout_block(&para(10, "a"), 100.0, &style(), &m);
    cache.layout_block(&para(30, "a"), 100.0, &style(), &m);
    // 顺序为调用顺序 20,10,30
    assert_eq!(
        id_nums(cache.visible_blocks(&vp(0.0, 30.0))),
        vec![20, 10, 30]
    );
}

#[test]
fn visible_blocks_works_through_trait_object() {
    let (cache, _) = five_block_cache();
    let dyn_cache: &dyn LayoutCache = &cache;
    assert_eq!(dyn_cache.total_height(), 50.0);
    assert_eq!(
        id_nums(dyn_cache.visible_blocks(&vp(0.0, 10.0))),
        vec![1, 2]
    );
}

#[test]
fn estimates_fill_unmeasured_height_and_are_replaced_by_measured_layout() {
    let mut cache = MemoryLayoutCache::new();
    cache.set_document_order_with_estimates(
        &[BlockId(1), BlockId(2)],
        &[(BlockId(1), 10.0), (BlockId(2), 20.0)],
    );
    assert_eq!(cache.total_height(), 30.0);
    assert_eq!(cache.block_top(BlockId(2)), Some(10.0));

    let m = FixedWidthMeasurer::new(10.0);
    cache.layout_block(&para(1, "a"), 100.0, &style(), &m);
    assert_eq!(cache.total_height(), 30.0, "实测高度替换同值估算");

    cache.invalidate(BlockId(1));
    assert_eq!(cache.total_height(), 20.0, "失效后回退到剩余估算");
}

#[test]
fn batch_layout_and_invalidate_only_need_one_prefix_rebuild() {
    let mut cache = MemoryLayoutCache::new();
    cache.set_document_order_with_estimates(
        &[BlockId(1), BlockId(2)],
        &[(BlockId(1), 10.0), (BlockId(2), 20.0)],
    );
    cache.set_block_layouts([
        (
            BlockId(1),
            BlockLayout {
                height: 5.0,
                lines: Vec::new(),
                width: 100.0,
            },
        ),
        (
            BlockId(2),
            BlockLayout {
                height: 7.0,
                lines: Vec::new(),
                width: 100.0,
            },
        ),
    ]);
    assert_eq!(cache.total_height(), 12.0);

    // 顺序未变时不应丢弃已有布局
    cache.set_document_order(&[BlockId(1), BlockId(2)]);
    assert_eq!(cache.total_height(), 12.0);

    cache.invalidate_many([BlockId(1), BlockId(2)]);
    assert_eq!(cache.total_height(), 0.0);
}

#[test]
fn block_top_and_block_at_y_and_block_layout() {
    let (cache, _) = five_block_cache();
    assert_eq!(cache.ordered_ids().len(), 5);
    assert_eq!(cache.block_top(BlockId(1)), Some(0.0));
    assert_eq!(cache.block_top(BlockId(3)), Some(20.0));
    assert_eq!(cache.block_top(BlockId(5)), Some(40.0));
    assert_eq!(cache.block_top(BlockId(99)), None);

    // y 落在哪个块（每块高 10）
    assert_eq!(cache.block_at_y(-5.0), Some((BlockId(1), 0.0)));
    assert_eq!(cache.block_at_y(0.0), Some((BlockId(1), 0.0)));
    assert_eq!(cache.block_at_y(9.99), Some((BlockId(1), 0.0)));
    assert_eq!(cache.block_at_y(10.0), Some((BlockId(2), 10.0)));
    assert_eq!(cache.block_at_y(25.0), Some((BlockId(3), 20.0)));
    assert_eq!(cache.block_at_y(49.0), Some((BlockId(5), 40.0)));
    // 超出文档末尾 → 末块
    assert_eq!(cache.block_at_y(500.0), Some((BlockId(5), 40.0)));

    // block_layout 返回缓存布局，未布局 ID 为 None
    let l = cache.block_layout(BlockId(2)).expect("块 2 已布局");
    assert_eq!(l.height, 10.0);
    assert_eq!(cache.block_layout(BlockId(99)), None);

    let empty = MemoryLayoutCache::new();
    assert_eq!(empty.block_at_y(0.0), None);
}
