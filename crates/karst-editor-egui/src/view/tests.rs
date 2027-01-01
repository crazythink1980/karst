use super::show::is_editing_event;
use super::*;
use crate::measurer::layout_galley;
use crate::render;
use crate::render::font_and_line_height;
use crate::rendered::RenderPalette;
use karst_core::{Selection, content_hash};
use karst_editor::Viewport;
use karst_markdown::parse_fragment;

impl EditorView {
    fn refresh_layout_with_measurer(
        &mut self,
        measurer: &dyn karst_editor::TextMeasurer,
        layout_width: f32,
        pixels_per_point: f32,
    ) {
        let environment_changed = self.layout_width != Some(layout_width)
            || self.layout_pixels_per_point != Some(pixels_per_point);
        if environment_changed {
            self.layout_cache.clear();
            self.layout_hashes.clear();
            self.layout_width = Some(layout_width);
            self.layout_pixels_per_point = Some(pixels_per_point);
        }
        let order: Vec<BlockId> = self
            .session
            .document()
            .blocks
            .iter()
            .map(|b| b.id)
            .collect();
        if self.layout_cache.ordered_ids() != order.as_slice() {
            self.layout_cache.set_document_order(&order);
            let valid: std::collections::HashSet<BlockId> = order.iter().copied().collect();
            self.layout_hashes.retain(|id, _| valid.contains(id));
        }
        let style = self.style.clone();
        let mut dirty = Vec::new();
        for block in &self.session.document().blocks {
            let hash = content_hash(block);
            if self.layout_hashes.get(&block.id).copied() != Some(hash) {
                dirty.push(block.id);
                self.layout_hashes.insert(block.id, hash);
            }
        }
        self.layout_cache.invalidate_many(dirty.iter().copied());
        let dirty: std::collections::HashSet<BlockId> = dirty.into_iter().collect();
        for block in &self.session.document().blocks {
            if dirty.contains(&block.id) {
                let width = (layout_width - render::text_offset_x(block)).max(1.0);
                self.layout_cache
                    .ensure_block_layout(block, width, &style, measurer);
            }
        }
        self.layout_cache.flush_prefix();
    }
}
use egui::{pos2, vec2};
use karst_core::{Block, BlockId, BlockKind, CalloutKind, Document, Frontmatter};
use karst_editor::{FixedWidthMeasurer, MeasuredText, Style, TextMeasurer, TextStyle};
use std::cell::Cell;
use std::sync::Mutex;

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

fn list_item(id: u64, ordered: bool, indent: u8, number: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::ListItem {
            ordered,
            indent,
            number,
            checked: None,
        },
        text: text.to_owned(),
    }
}

fn doc(blocks: Vec<Block>) -> Document {
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

fn view(blocks: Vec<Block>) -> EditorView {
    EditorView::new(doc(blocks), BlockIdAllocator::new(100), Style::default())
}

fn run_editor_frame(
    ctx: &egui::Context,
    v: &mut EditorView,
    screen_rect: egui::Rect,
    events: Vec<egui::Event>,
) {
    let out = ctx.run_pass(
        egui::RawInput {
            events,
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    out.drop_without_applying_deltas();
}

fn double_click_at(
    ctx: &egui::Context,
    v: &mut EditorView,
    screen_rect: egui::Rect,
    pos: egui::Pos2,
) {
    for (time, pressed) in [(0.0, true), (0.05, false), (0.10, true), (0.15, false)] {
        let out = ctx.run_pass(
            egui::RawInput {
                time: Some(time),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                screen_rect: Some(screen_rect),
                focused: true,
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    let _ = v.show(ui);
                });
            },
        );
        out.drop_without_applying_deltas();
    }
}

struct CountingMeasurer {
    inner: FixedWidthMeasurer,
    calls: Cell<usize>,
}

impl CountingMeasurer {
    fn new() -> Self {
        Self {
            inner: FixedWidthMeasurer::new(8.0),
            calls: Cell::new(0),
        }
    }
}

impl TextMeasurer for CountingMeasurer {
    fn measure(&self, text: &str, style: &TextStyle, max_width: f32) -> MeasuredText {
        self.calls.set(self.calls.get() + 1);
        self.inner.measure(text, style, max_width)
    }
}

#[test]
fn layout_cache_reuses_unchanged_blocks_and_invalidates_changed_ones() {
    let mut v = view(vec![para(1, "hello"), para(2, "world")]);
    let measurer = CountingMeasurer::new();
    v.refresh_layout_with_measurer(&measurer, 500.0, 1.0);
    let first = measurer.calls.get();
    assert!(first > 0, "首次布局应测量文本");
    v.refresh_layout_with_measurer(&measurer, 500.0, 1.0);
    assert_eq!(
        measurer.calls.get(),
        first,
        "文档与布局环境未变时不应重复测量"
    );

    v.apply_and_report(vec![Command::InsertText {
        at: Cursor {
            block: BlockId(1),
            offset: 5,
        },
        text: "!".to_owned(),
    }]);
    v.refresh_layout_with_measurer(&measurer, 500.0, 1.0);
    let after_text_change = measurer.calls.get();
    assert!(after_text_change > first, "文本变化应触发对应块重新布局");

    v.refresh_layout_with_measurer(&measurer, 400.0, 1.0);
    assert!(
        measurer.calls.get() > after_text_change,
        "可用宽度变化应触发全部块重新布局"
    );
}

#[test]
fn lazy_layout_skips_offscreen_blocks_and_measures_on_scroll() {
    let mut blocks = vec![para(1, "first")];
    for i in 2..=300u64 {
        blocks.push(para(i, "line"));
    }
    let mut v = view(blocks);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    run_editor_frame(&ctx, &mut v, rect, Vec::new());

    assert!(v.layout_cache.block_layout(BlockId(1)).is_some());
    assert!(
        v.layout_cache.block_layout(BlockId(300)).is_none(),
        "视口外块不应在首帧全量测量"
    );
    assert!(v.layout_cache.total_height() > 0.0, "估算高度应撑起滚动区");

    let palette = RenderPalette::from_render_style(&v.render_style);
    let reveal = v.reveal_state();
    let active = v.source_block_id();
    let total = v.layout_cache.total_height();
    v.refresh_layout(
        &ctx,
        Viewport {
            scroll_y: total - 600.0,
            height: 600.0,
            width: 500.0,
        },
        active,
        palette,
        reveal,
    );
    assert!(
        v.layout_cache.block_layout(BlockId(300)).is_some(),
        "滚动到文档末尾后应按需测量末块"
    );
}

#[test]
fn visible_text_rect_restores_scrolled_screen_viewport() {
    // content_rect 已随内容上移 100；viewport.min.y=100 表示滚动了 100。
    // 屏幕可见区域应从 0 到 300，而不是直接从 -100 的 content_rect 取。
    let content_rect = egui::Rect::from_min_size(pos2(10.0, -100.0), vec2(200.0, 500.0));
    let viewport = egui::Rect::from_min_size(pos2(0.0, 100.0), vec2(200.0, 300.0));
    let layout_width = render::layout_width_for(content_rect.width());
    let hit_rect = EditorView::visible_text_rect(content_rect, viewport, layout_width);
    assert_eq!(layout_width, 152.0);
    assert_eq!(hit_rect.left(), 34.0);
    assert_eq!(hit_rect.right(), 186.0);
    assert_eq!(hit_rect.top(), 0.0);
    assert_eq!(hit_rect.bottom(), 300.0);
}

#[test]
fn new_places_cursor_at_first_block_start() {
    let v = view(vec![para(1, "ab"), para(2, "cd")]);
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    assert_eq!(v.cursor().selection, None);
    assert!(!v.can_undo());
    assert!(!v.can_redo());
    assert!(!v.is_focused());
}

#[test]
fn apply_batch_updates_document_cursor_and_undo_stack() {
    let mut v = view(vec![para(1, "ab")]);
    let effects = v
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 2,
            },
            text: "c".to_owned(),
        }])
        .expect("apply_batch 应成功");
    assert_eq!(effects.len(), 1);
    assert_eq!(v.document().blocks[0].text, "abc");
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
    assert!(v.can_undo());

    let undone = v.undo().expect("undo 应成功").expect("应有记录");
    assert_eq!(undone.len(), 1);
    assert_eq!(v.document().blocks[0].text, "ab");
    // undo 恢复 cursor_before（apply 之前的光标 = new() 初始的首块 offset 0）
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    assert!(v.can_redo());

    let redone = v.redo().expect("redo 应成功").expect("应有记录");
    assert_eq!(redone.len(), 1);
    assert_eq!(v.document().blocks[0].text, "abc");
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
    assert!(!v.can_redo());
}

#[test]
fn undo_and_redo_with_empty_history_return_none() {
    let mut v = view(vec![para(1, "a")]);
    assert!(v.undo().expect("undo 空栈不报错").is_none());
    assert!(v.redo().expect("redo 空栈不报错").is_none());
}

#[test]
fn set_cursor_sanitizes_unknown_block_and_clamps_offset() {
    let mut v = view(vec![para(1, "abc"), para(2, "de")]);
    // 未知块（如 journal 回放后 session 的旧 BlockId）→ 回退首块 offset 0，清空选区
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(999),
            offset: 5,
        }),
        selection: Some(karst_core::Selection {
            anchor: Cursor {
                block: BlockId(999),
                offset: 0,
            },
            focus: Cursor {
                block: BlockId(999),
                offset: 5,
            },
        }),
    });
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    assert_eq!(v.cursor().selection, None);

    // 偏移越界 → 截断到块尾（"abc" 3 字符）
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 99,
        }),
        selection: None,
    });
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
    // 合法光标原样保留
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 1,
        }),
        selection: None,
    });
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(2),
            offset: 1
        })
    );
    // 不产生命令/撤销记录
    assert!(!v.can_undo());
}

#[test]
fn set_cursor_and_restore_cursor_snapshot() {
    let mut v = view(vec![para(1, "abcd")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    // 无命令产生
    assert!(!v.can_undo());
}

#[test]
fn journal_records_carry_allocator_next_for_replay() {
    let mut v = view(vec![para(1, "ab")]); // BlockIdAllocator::new(100)
    v.apply_batch(vec![Command::SplitBlock {
        at: Cursor {
            block: BlockId(1),
            offset: 1,
        },
    }])
    .unwrap();
    let records = v.take_journal_records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].cmds.len(), 1);
    assert_eq!(
        records[0].next_block_id, 101,
        "SplitBlock 分配 id=100 后 next=101"
    );
    assert!(v.take_journal_records().is_empty());

    // undo 回退 SplitBlock 的分配 → next 回到 100；undo 批次本身也被记录
    v.undo().unwrap();
    let records = v.take_journal_records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].next_block_id, 100);
    assert!(matches!(
        records[0].cmds.last(),
        Some(Command::DeleteBlock { block }) if *block == BlockId(100)
    ));
}

#[test]
fn enter_preallocates_block_id_only_for_divider_shortcut() {
    // "---" / "***" 的 Paragraph 且光标在块尾 → 需要预分配
    for text in ["---", "***"] {
        let v = view(vec![para(1, text)]);
        assert!(v.enter_needs_new_block_id(&Cursor {
            block: BlockId(1),
            offset: 3
        }));
        // 光标不在块尾 → 不预分配
        assert!(!v.enter_needs_new_block_id(&Cursor {
            block: BlockId(1),
            offset: 1
        }));
    }
    // 普通段落 / 非 Paragraph / 其它文本 → 不预分配（不再每个 Enter 白耗 ID）
    assert!(
        !view(vec![para(1, "ab")]).enter_needs_new_block_id(&Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    assert!(
        !view(vec![para(1, "----")]).enter_needs_new_block_id(&Cursor {
            block: BlockId(1),
            offset: 4
        })
    );
    let heading = Block {
        id: BlockId(1),
        kind: BlockKind::Heading(1),
        text: "---".to_owned(),
    };
    assert!(!view(vec![heading]).enter_needs_new_block_id(&Cursor {
        block: BlockId(1),
        offset: 3
    }));
}

#[test]
fn journal_batches_collect_apply_undo_redo_for_ui() {
    let mut v = view(vec![para(1, "ab")]);
    let cmd = Command::InsertText {
        at: Cursor {
            block: BlockId(1),
            offset: 2,
        },
        text: "c".to_owned(),
    };
    v.apply_batch(vec![cmd.clone()]).unwrap();
    let batches = v.take_journal_batches();
    assert_eq!(batches, vec![vec![cmd.clone()]]);
    assert!(v.take_journal_batches().is_empty(), "取走后队列清空");

    v.undo().unwrap();
    let batches = v.take_journal_batches();
    assert_eq!(
        batches,
        vec![vec![Command::DeleteRange {
            start: Cursor {
                block: BlockId(1),
                offset: 2
            },
            end: Cursor {
                block: BlockId(1),
                offset: 3
            },
        }]]
    );
    v.redo().unwrap();
    assert_eq!(v.take_journal_batches(), vec![vec![cmd.clone()]]);

    // 无操作/失败不产生 journal 批次
    v.apply_batch(vec![Command::InsertText {
        at: Cursor {
            block: BlockId(1),
            offset: 0,
        },
        text: String::new(),
    }])
    .unwrap();
    assert!(v.take_journal_batches().is_empty());
    assert!(
        v.apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(999),
                offset: 0
            },
            text: "x".to_owned(),
        }])
        .is_err()
    );
    assert!(v.take_journal_batches().is_empty());
}

#[test]
fn apply_batch_invalid_command_maps_to_editor_error_without_change() {
    let mut v = view(vec![para(1, "ab")]);
    let err = v
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(99),
                offset: 0,
            },
            text: "x".to_owned(),
        }])
        .unwrap_err();
    assert!(err.to_string().contains("编辑器命令失败"));
    assert_eq!(v.document().blocks[0].text, "ab");
    assert!(!v.can_undo());
}

/// 记录调用的 WindowHost（测试 set_window_host 的可替换性）
struct MockHost {
    allowed: Mutex<Option<bool>>,
    size: (f32, f32),
}

impl WindowHost for MockHost {
    fn set_ime_allowed(&self, allowed: bool) {
        *self.allowed.lock().expect("锁可用") = Some(allowed);
    }
    fn set_ime_cursor_area(&self, _pos: Pos2, _size: Vec2) {}
    fn window_size(&self) -> (f32, f32) {
        self.size
    }
    fn open_url(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn window_host_can_be_injected() {
    let mut v = view(vec![para(1, "ab")]);
    let host = Arc::new(MockHost {
        allowed: Mutex::new(None),
        size: (1000.0, 700.0),
    });
    v.set_window_host(host);
    // 通过 trait 对象读窗口逻辑尺寸
    let size = v.window_host.as_ref().map(|h| h.window_size());
    assert_eq!(size, Some((1000.0, 700.0)));
}

#[test]
fn view_is_send_and_sync_able_via_trait_object_host() {
    fn assert_send_sync<T: Send>() {}
    assert_send_sync::<EditorView>();
}

// 注：`EditorView::show` 需要真实 `egui::Ui`，M1 不做 headless 渲染测试（手工验收）。
// 此处保留一个编译期的类型占位，确保 `EditorViewOutput` 可构造。
/// 用 FixedWidthMeasurer 为 view 的文档建布局缓存（每 char 10px、行高 10、块间距 0）
fn layout_cache_for(blocks: &[karst_core::Block], width: f32) -> MemoryLayoutCache {
    let style = Style {
        font_size: 10.0,
        line_height: 10.0,
        paragraph_gap: 0.0,
        heading_gap_before: 0.0,
        list_gap: 0.0,
        heading_scale: [1.0; 6],
        code_font_size: 10.0,
    };
    let measurer = karst_editor::FixedWidthMeasurer::new(10.0);
    let mut cache = MemoryLayoutCache::new();
    let order: Vec<BlockId> = blocks.iter().map(|b| b.id).collect();
    cache.set_document_order(&order);
    for b in blocks {
        cache.layout_block(b, width, &style, &measurer);
    }
    cache
}

#[test]
fn vertical_cursor_moves_between_blocks_keeping_fraction() {
    // 两块各一行（4 字符）；第三块为空段落（1 个空行）
    let blocks = vec![para(1, "abcd"), para(2, "efgh"), para(3, "")];
    let d = doc(blocks.clone());
    let cache = layout_cache_for(&blocks, 100.0);

    // 块 2 offset 2（行内比例 0.5）向上 → 块 1 offset 2
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(2),
                offset: 2
            },
            true
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    // 块 1 offset 2 向下 → 块 2 offset 2
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 2
            },
            false
        ),
        Some(Cursor {
            block: BlockId(2),
            offset: 2
        })
    );
    // 块 2 offset 1 向下 → 空段落块 3 offset 0
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(2),
                offset: 1
            },
            false
        ),
        Some(Cursor {
            block: BlockId(3),
            offset: 0
        })
    );
    // 空段落向上 → 块 2 行首（空行比例 0）
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(3),
                offset: 0
            },
            true
        ),
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );
    // 顶/底无处可去 → None
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 1
            },
            true
        ),
        None
    );
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(3),
                offset: 0
            },
            false
        ),
        None
    );
}

#[test]
fn vertical_cursor_moves_within_multiline_block() {
    // width 30、每 char 10px → 3 char/行："abc"、"def"、"gh"
    let blocks = vec![para(1, "abcdefgh")];
    let d = doc(blocks.clone());
    let cache = layout_cache_for(&blocks, 30.0);
    let layout = cache.block_layout(BlockId(1)).unwrap();
    assert_eq!(layout.lines.len(), 3);

    // 第 2 行 offset 4（inside 1/3）向上 → 第 1 行 offset round(1/3*3)=1
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 4
            },
            true
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 1
        })
    );
    // 第 1 行 offset 1（inside 1/3）向下 → 第 2 行 offset 3+1=4
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 1
            },
            false
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 4
        })
    );
    // 第 2 行向下 → 第 3 行（2 字符，比例 1/3 → round 1）= 7
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 4
            },
            false
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 7
        })
    );
    // 末行向下 → None
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 7
            },
            false
        ),
        None
    );
}

#[test]
fn vertical_cursor_skips_divider_blocks() {
    let blocks = vec![
        para(1, "abcd"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Divider,
            text: String::new(),
        },
        para(3, "wxyz"),
    ];
    let d = doc(blocks.clone());
    let cache = layout_cache_for(&blocks, 100.0);
    // 块 3 offset 2 向上 → 跳过 Divider 到块 1 offset 2
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(3),
                offset: 2
            },
            true
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );
    // 块 1 向下 → 跳过 Divider 到块 3
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(1),
                offset: 2
            },
            false
        ),
        Some(Cursor {
            block: BlockId(3),
            offset: 2
        })
    );
    // 光标在 Divider 上：向上到块 1 末行（比例 0 → offset 0）
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(2),
                offset: 0
            },
            true
        ),
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        })
    );
    // 光标在 Divider 上：向下到块 3 首行
    assert_eq!(
        vertical_cursor(
            &d,
            &cache,
            &Cursor {
                block: BlockId(2),
                offset: 0
            },
            false
        ),
        Some(Cursor {
            block: BlockId(3),
            offset: 0
        })
    );
}

#[test]
fn editing_event_classification_for_focus_reclaim() {
    use egui::{Event, Key, Modifiers};
    assert!(is_editing_event(&Event::Text("a".into())));
    assert!(!is_editing_event(&Event::Text(String::new())));
    for key in [
        Key::Enter,
        Key::Backspace,
        Key::Delete,
        Key::ArrowLeft,
        Key::ArrowRight,
    ] {
        assert!(is_editing_event(&Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }));
    }
    // 修饰键组合与未按下的按键不算编辑输入
    assert!(!is_editing_event(&Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    }));
    assert!(!is_editing_event(&Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }));
    assert!(!is_editing_event(&Event::PointerMoved(egui::pos2(
        0.0, 0.0
    ))));
}

#[test]
fn editor_view_output_defaults() {
    let o = EditorViewOutput::default();
    assert!(!o.doc_changed && !o.cursor_moved);
    let o = EditorViewOutput {
        doc_changed: true,
        cursor_moved: true,
    };
    assert!(o.doc_changed && o.cursor_moved);
}

// 消除未使用导入（pos2/vec2 在其他测试分支中未用到时）
#[test]
fn geometry_constants_are_positive() {
    let r = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
    assert!(r.width() > 0.0);
}

#[test]
fn caret_x_uses_galley_positions() {
    let ctx = egui::Context::default();
    let mut v = view(vec![para(1, "iW")]);
    let full = ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = v.show(ui);
    });
    full.drop_without_applying_deltas();

    let snapshot = EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 1,
        }),
        selection: None,
    };
    let content_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 500.0));
    let caret = v
        .caret_rect(&snapshot, content_rect, 0.0, &ctx)
        .expect("光标矩形应存在");

    let block = &v.document().blocks[0];
    let layout = v.layout_cache.block_layout(BlockId(1)).unwrap();
    let (font_id, line_height) = font_and_line_height(block, &v.style);
    let galley = layout_galley(
        &ctx,
        &block.text,
        font_id,
        line_height,
        layout.width.max(1.0),
        egui::Color32::from_gray(30),
    );
    let expected = galley.pos_from_cursor(egui::text::CCursor {
        index: egui::text::CharIndex(1),
        prefer_next_row: false,
    });
    let expected_x = render::text_offset_x(block) + expected.left();
    assert!(
        (caret.left() - expected_x).abs() < 0.01,
        "caret x={} expected={}",
        caret.left(),
        expected_x
    );
}

#[test]
fn markdown_paste_unwraps_outer_placeholder_fence_for_markdown_document() {
    let mut v = view(vec![para(1, "")]);
    let pasted = "```\n# 内存\n\n## 1. 强制规则\n\n- a\n- b\n```";
    assert!(v.paste_text(pasted));
    let kinds: Vec<BlockKind> = v
        .document()
        .blocks
        .iter()
        .map(|block| block.kind.clone())
        .collect();
    assert_eq!(
        kinds[0],
        BlockKind::Heading(1),
        "应拆掉外层占位围栏: {kinds:?}"
    );
    assert!(kinds.contains(&BlockKind::Heading(2)));
    assert!(
        !kinds
            .iter()
            .any(|kind| matches!(kind, BlockKind::CodeBlock { .. }))
    );
    assert_eq!(v.document().blocks[0].text, "内存");
}

#[test]
fn markdown_paste_keeps_real_code_fence() {
    let mut v = view(vec![para(1, "")]);
    let pasted = "```rust\n# comment\n\nfn x() {}\n```";
    assert!(v.paste_text(pasted));
    // 代码块位于文件末尾时按既有策略追加一个可编辑空段落。
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::CodeBlock {
            lang: Some("rust".to_owned())
        }
    );
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
}

#[test]
fn markdown_paste_parses_blocks_in_one_journal_batch() {
    let mut v = view(vec![para(1, "")]);
    let changed = v.paste_text("# Title\n\n- a\n- b\n\n```rust\nfn x() {}\n```");
    assert!(changed);
    let kinds: Vec<BlockKind> = v
        .document()
        .blocks
        .iter()
        .map(|block| block.kind.clone())
        .collect();
    assert_eq!(
        kinds,
        vec![
            BlockKind::Heading(1),
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            BlockKind::CodeBlock {
                lang: Some("rust".to_owned())
            },
            BlockKind::Paragraph,
        ]
    );
    let texts: Vec<&str> = v
        .document()
        .blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(texts, vec!["Title", "a", "b", "fn x() {}", ""]);
    let records = v.take_journal_records();
    assert_eq!(records.len(), 1, "整段 Markdown 粘贴应是一个 journal 批次");
    assert!(records[0].cmds.len() > 1);
}

#[test]
fn markdown_paste_preserves_prefix_and_suffix() {
    let mut v = view(vec![para(1, "hello")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });
    let changed = v.paste_text("# X\n\nY");
    assert!(changed);
    let blocks: Vec<(&BlockKind, &str)> = v
        .document()
        .blocks
        .iter()
        .map(|block| (&block.kind, block.text.as_str()))
        .collect();
    assert_eq!(
        blocks,
        vec![
            (&BlockKind::Paragraph, "he"),
            (&BlockKind::Heading(1), "X"),
            (&BlockKind::Paragraph, "Y"),
            (&BlockKind::Paragraph, "llo"),
        ]
    );
}

fn collect_shape_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_shape_texts(shape, out);
            }
        }
        _ => {}
    }
}

#[test]
fn list_items_paint_bullets_and_derived_ordered_numbers() {
    let mut v = view(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            text: "bullet".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            text: "first".to_owned(),
        },
        Block {
            id: BlockId(3),
            kind: BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            text: "second".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(400.0, 300.0),
        )),
        ..Default::default()
    };
    let out = ctx.run_pass(input, |ctx| {
        ctx.root_ui(|ui| {
            let _ = v.show(ui);
        });
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(texts.iter().any(|text| text == "•"), "texts={texts:?}");
    assert!(texts.iter().any(|text| text == "1."), "texts={texts:?}");
    assert!(texts.iter().any(|text| text == "2."), "texts={texts:?}");
}

fn frame_texts(ctx: &egui::Context, v: &mut EditorView, screen_rect: egui::Rect) -> Vec<String> {
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    texts
}

#[test]
fn inactive_blocks_render_inline_markdown_active_block_shows_source() {
    let mut v = view(vec![para(1, "**one**"), para(2, "**two** and `code`")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text == "**one**"),
        "当前块应显示源码: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "two and code"),
        "非当前块应渲染行内样式并隐藏标记: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("**two**")),
        "非当前块不应显示行内标记: {texts:?}"
    );
}

#[test]
fn clicking_inactive_block_activates_it_and_shows_source() {
    let mut v = view(vec![para(1, "**one**"), para(2, "**two**")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    let events = vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    run_editor_frame(&ctx, &mut v, screen_rect, events);
    // 松开鼠标，避免下一帧仍被视为按住点击表格而重新进入源码编辑。
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(BlockId(2)),
        "点击后应激活被点击的块"
    );
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text == "**two**"),
        "激活后应显示源码: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "one"),
        "离开的块应恢复渲染: {texts:?}"
    );
}

#[test]
fn parsed_markdown_table_renders_when_cursor_on_paragraph() {
    let mut blocks = parse_fragment("intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].kind, BlockKind::Table);
    for (i, block) in blocks.iter_mut().enumerate() {
        block.id = BlockId(i as u64 + 1);
    }
    let mut v = view(blocks);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "解析出的表格应渲染单元格 {cell}: {texts:?}"
        );
    }
}

#[test]
fn table_renders_by_default_when_cursor_is_on_table() {
    let mut blocks = parse_fragment("| A | B |\n|---|---|\n| 1 | 2 |\n");
    for (i, block) in blocks.iter_mut().enumerate() {
        block.id = BlockId(i as u64 + 1);
    }
    let mut v = view(blocks);
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(BlockId(1)),
        "初始光标应落在表格块"
    );
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "光标在表格上但未进入源码编辑时仍应渲染网格 {cell}: {texts:?}"
        );
    }
    assert!(
        !texts.iter().any(|text| text.contains("|---|---|")),
        "默认不应显示表格源码: {texts:?}"
    );
}

#[test]
fn pasting_table_into_empty_note_renders_grid() {
    let mut v = view(vec![para(1, "")]);
    assert!(v.paste_text("| A | B |\n|---|---|\n| 1 | 2 |"));
    assert_eq!(v.document().blocks[0].kind, BlockKind::Table);
    assert_eq!(v.document().blocks.len(), 2, "文件末尾表格后应补一个空段落");
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(v.document().blocks[1].id),
        "粘贴表格后光标应落到新增空段落以便继续输入"
    );
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "粘贴表格后应渲染网格 {cell}: {texts:?}"
        );
    }
}

#[test]
fn escape_leaves_table_cell_editing_and_restores_grid() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    double_click_at(&ctx, &mut v, screen_rect, pos);
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(BlockId(2)),
        "双击表格后应进入表格单元格编辑"
    );
    assert!(v.table_cell_edit.is_some(), "双击单元格应进入内联编辑");
    assert_eq!(v.table_edit_source, None, "不应切换到整表源码");
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "单元格编辑时网格仍应渲染 {cell}: {texts:?}"
        );
    }
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(v.table_cell_edit.is_none(), "Esc 应退出单元格编辑");
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "Esc 后应恢复表格网格 {cell}: {texts:?}"
        );
    }
}

#[test]
fn typing_pipe_header_and_enter_converts_to_table_and_selects_grid() {
    let mut v = view(vec![para(1, "")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    for ch in "|||".chars() {
        run_editor_frame(
            &ctx,
            &mut v,
            screen_rect,
            vec![egui::Event::Text(ch.to_string())],
        );
    }
    assert_eq!(v.document().blocks[0].text, "|||");
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks.len(), 2, "文件末尾表格后应补一个空段落");
    assert_eq!(v.document().blocks[0].kind, BlockKind::Table);
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.document().blocks[0].text,
        "|||\n| --- | --- |\n|  |  |",
        "回车应自动补分隔行和空数据行并保留用户表头"
    );
    assert_eq!(
        v.table_edit_source, None,
        "手工创建表格后不应自动进入整表源码"
    );
    assert_eq!(v.selected_block, None, "光标已落到新增空段落");
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(v.document().blocks[1].id)
    );
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        !texts.iter().any(|text| text.contains("| --- | --- |")),
        "手工创建表格后应显示网格而非整表源码: {texts:?}"
    );
    assert!(v.undo().unwrap().is_some(), "手工创建表格应可撤销");
    assert_eq!(v.document().blocks.len(), 1);
    assert_eq!(v.document().blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[0].text, "|||");
}

#[test]
fn manual_header_then_separator_row_on_enter_merges_to_table() {
    let mut v = view(vec![para(1, "| a | b |"), para(2, "")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 0,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    // 第二行是手工输入的分隔行（光标由 set_cursor 放在第二行，手动跳到末尾）。
    let snapshot = EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: "|---|---|".chars().count(),
        }),
        selection: None,
    };
    v.session.set_cursor(EditorSelectionSnapshot {
        cursor: snapshot.cursor,
        selection: None,
    });
    v.session
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(2),
                offset: 0,
            },
            text: "|---|---|".to_owned(),
        }])
        .unwrap();
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks.len(), 2, "文件末尾表格后应补一个空段落");
    assert_eq!(v.document().blocks[0].id, BlockId(1));
    assert_eq!(v.document().blocks[0].kind, BlockKind::Table);
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.document().blocks[0].text,
        "| a | b |\n|---|---|\n|  |  |",
        "分隔行应合并进表头表格并补空数据行"
    );
}

#[test]
fn inline_format_shortcut_wraps_selection_and_undoes() {
    let mut v = view(vec![para(1, "hello")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 5,
        }),
        selection: Some(Selection {
            anchor: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            focus: Cursor {
                block: BlockId(1),
                offset: 5,
            },
        }),
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::B,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    assert_eq!(v.document().blocks[0].text, "**hello**");
    v.undo().unwrap();
    assert_eq!(v.document().blocks[0].text, "hello");
}

#[test]
fn changing_render_style_recolors_rendered_text() {
    let mut v = view(vec![para(1, "plain text")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let light = render::RenderStyle {
        text_primary: egui::Color32::from_rgb(0x11, 0x11, 0x11),
        ..render::RenderStyle::default()
    };
    v.set_render_style(light);
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    let mut color_light = None;
    for clipped in &out.shapes {
        collect_text_color(&clipped.shape, "plain text", &mut color_light);
    }
    out.drop_without_applying_deltas();

    let dark = render::RenderStyle {
        text_primary: egui::Color32::from_rgb(0xEE, 0xEE, 0xEE),
        ..light
    };
    v.set_render_style(dark);
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    let mut color_dark = None;
    for clipped in &out.shapes {
        collect_text_color(&clipped.shape, "plain text", &mut color_dark);
    }
    out.drop_without_applying_deltas();
    assert_ne!(
        color_light, color_dark,
        "RenderStyle 变化后已渲染文本应重新着色"
    );
}

fn collect_text_color(shape: &egui::Shape, target: &str, out: &mut Option<egui::Color32>) {
    match shape {
        egui::Shape::Text(text) if text.galley.text() == target => {
            *out = Some(text.galley.job.sections[0].format.color);
        }
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_text_color(shape, target, out);
            }
        }
        _ => {}
    }
}

#[test]
fn clicking_bold_text_reveals_markers() {
    let mut v = view(vec![para(1, "plain"), para(2, "**bold**")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    let events = vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    run_editor_frame(&ctx, &mut v, screen_rect, events);
    assert_eq!(v.cursor().cursor.map(|c| c.block), Some(BlockId(2)));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text.contains("**bold**")),
        "点击粗体文本后应显示灰色标记: {texts:?}"
    );
}

#[test]
fn gray_reveal_markers_appear_inside_run_and_disappear_outside() {
    let mut v = view(vec![para(1, "**bold** plain")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 4,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text.contains("**bold**")),
        "光标在 run 内应显示灰色标记（渲染文本包含 **bold**）: {texts:?}"
    );

    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 10,
        }),
        selection: None,
    });
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text.contains("bold plain")),
        "光标离开 run 后应只显示渲染文本: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("**bold**")),
        "离开 run 后不应显示标记: {texts:?}"
    );
}

#[test]
fn heading_gray_reveal_markers_appear() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Heading(3),
        text: "*没有*".to_owned(),
    }]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text.contains("*没有*")),
        "标题光标在斜体 run 内应显示灰色标记: {texts:?}"
    );
}

#[test]
fn rendered_headings_keep_list_like_prefixes_and_following_lists_render() {
    let mut blocks = parse_fragment("## 1. 标题\n- 无序项\n\n# - 标题二\n1. 有序项\n");
    for (i, block) in blocks.iter_mut().enumerate() {
        block.id = BlockId(i as u64 + 1);
    }
    let mut v = view(blocks);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 0,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for expected in ["1. 标题", "- 标题二", "•", "无序项", "1.", "有序项"] {
        assert!(
            texts.iter().any(|text| text == expected),
            "缺少渲染文本 {expected:?}: {texts:?}"
        );
    }
}

#[test]
fn holding_mouse_on_tall_table_grid_does_not_toggle_between_grid_and_source() {
    let long = "abcdefghijklmnopqrstuvwxyz0123456789";
    let table = Block {
        id: BlockId(2),
        kind: BlockKind::Table,
        text: format!("| A | B |\n|---|---|\n| {long} | x |"),
    };
    let mut v = view(vec![para(1, "before"), table, para(3, "after")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let grid_height = v.layout_cache.block_layout(BlockId(2)).unwrap().height;
    assert!(grid_height > 100.0, "grid_height={grid_height}");
    // 点击表格网格靠下位置：源码布局比网格矮得多，按住鼠标时旧坐标会落到表格下方。
    let pos = pos2(40.0, top2 + grid_height - 14.0);
    let events = vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    run_editor_frame(&ctx, &mut v, screen_rect, events);
    assert_eq!(v.cursor().cursor.map(|c| c.block), Some(BlockId(2)));
    assert_eq!(v.table_edit_source, None);
    for _ in 0..4 {
        run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
        assert_eq!(v.table_edit_source, None);
        assert!(
            v.table_cell_edit.is_none(),
            "按住阶段不应提前进入单元格编辑"
        );
        assert_eq!(
            v.cursor().cursor.map(|c| c.block),
            Some(BlockId(2)),
            "光标不应跳到表格下方块"
        );
    }
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(2)), "单击应选中整个表格");
    assert!(v.table_cell_edit.is_none(), "单击不应进入单元格编辑");
    assert_eq!(v.table_edit_source, None);
}

#[test]
fn inactive_table_renders_grid_and_click_edits_cell() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "非当前表格应渲染单元格 {cell}: {texts:?}"
        );
    }
    assert!(
        !texts.iter().any(|text| text.contains("|---|---|")),
        "非当前表格不应显示源码分隔行: {texts:?}"
    );

    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    double_click_at(&ctx, &mut v, screen_rect, pos);
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(BlockId(2)),
        "点击表格后应激活表格块"
    );
    assert!(v.table_cell_edit.is_some(), "双击单元格应进入单元格编辑");
    assert_eq!(v.table_edit_source, None, "不应切换到整表源码");
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    for cell in ["A", "B", "1", "2"] {
        assert!(
            texts.iter().any(|text| text == cell),
            "单元格编辑时网格仍应渲染 {cell}: {texts:?}"
        );
    }
}

#[test]
fn enter_at_bottom_scrolls_new_caret_into_view() {
    let mut v = view((1..=60).map(|id| para(id, "line")).collect());
    let last = v.document().blocks.last().unwrap();
    let last_id = last.id;
    let last_len = last.text.chars().count();
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: last_id,
            offset: last_len,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let before = v.document().blocks.len();
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks.len(), before + 1);
    // 滚动目标在 ScrollArea 收尾时应用，第三帧读取新的 scroll_y。
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    assert!(v.scroll_y() > 0.0, "回车后应滚动，而不是停留文档顶部");
    let new_last = v.document().blocks.last().unwrap().id;
    let top = v.layout_cache.block_top(new_last).unwrap();
    assert!(
        top >= v.scroll_y() && top < v.scroll_y() + screen_rect.height(),
        "新光标行应在视口内：top={top}, scroll_y={}",
        v.scroll_y()
    );
}

#[test]
fn tab_indents_list_subtree_and_shift_tab_outdents() {
    let mut v = view(vec![
        list_item(1, true, 0, 1, "a"),
        list_item(2, true, 0, 2, "b"),
        list_item(3, true, 1, 1, "c"),
        list_item(4, true, 1, 2, "d"),
        list_item(5, true, 0, 3, "e"),
    ]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 0,
        }),
        selection: None,
    });
    assert!(v.indent_list_item(1));
    let kinds: Vec<BlockKind> = v
        .document()
        .blocks
        .iter()
        .map(|block| block.kind.clone())
        .collect();
    assert_eq!(
        kinds,
        vec![
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 1,
                checked: None,
            },
            BlockKind::ListItem {
                ordered: true,
                indent: 2,
                number: 1,
                checked: None,
            },
            BlockKind::ListItem {
                ordered: true,
                indent: 2,
                number: 2,
                checked: None,
            },
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 3,
                checked: None,
            },
        ]
    );
    assert!(!v.indent_list_item(1), "前面没有同层项时不能继续缩进");
    assert!(v.indent_list_item(-1));
    let indents: Vec<u8> = v
        .document()
        .blocks
        .iter()
        .map(|block| match block.kind {
            BlockKind::ListItem { indent, .. } => indent,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(indents, vec![0, 0, 1, 1, 0]);
}

#[test]
fn tab_and_shift_tab_key_events_change_list_indent() {
    let mut v = view(vec![
        list_item(1, true, 0, 1, "a"),
        list_item(2, true, 0, 2, "b"),
    ]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 0,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.document().blocks[1].kind,
        BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 1,
            checked: None,
        }
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        }],
    );
    assert_eq!(
        v.document().blocks[1].kind,
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: None,
        }
    );
}

#[test]
fn keyboard_creates_ordered_list_with_nested_unordered_list() {
    let mut v = view(vec![para(1, "")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    run_editor_frame(&ctx, &mut v, screen_rect, Vec::new());
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::Text("1".to_owned()),
            egui::Event::Text(".".to_owned()),
            egui::Event::Text(" ".to_owned()),
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Text("outer".to_owned())],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::Text("-".to_owned()),
            egui::Event::Text(" ".to_owned()),
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Text("inner".to_owned())],
    );
    let blocks: Vec<(&BlockKind, &str)> = v
        .document()
        .blocks
        .iter()
        .map(|block| (&block.kind, block.text.as_str()))
        .collect();
    assert_eq!(
        blocks,
        vec![
            (
                &BlockKind::ListItem {
                    ordered: true,
                    indent: 0,
                    number: 1,
                    checked: None,
                },
                "outer",
            ),
            (
                &BlockKind::ListItem {
                    ordered: false,
                    indent: 1,
                    number: 0,
                    checked: None,
                },
                "inner",
            ),
        ]
    );
}

fn task_item(id: u64, checked: bool, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(checked),
        },
        text: text.to_owned(),
    }
}

fn collect_shape_fills(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
    match shape {
        egui::Shape::Rect(rect) => out.push(rect.fill),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_shape_fills(shape, out);
            }
        }
        _ => {}
    }
}

fn frame_fills(
    ctx: &egui::Context,
    v: &mut EditorView,
    screen_rect: egui::Rect,
) -> Vec<egui::Color32> {
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    let mut fills = Vec::new();
    for clipped in &out.shapes {
        collect_shape_fills(&clipped.shape, &mut fills);
    }
    out.drop_without_applying_deltas();
    fills
}

fn checkbox_center(v: &EditorView, id: BlockId, screen_rect: egui::Rect) -> egui::Pos2 {
    let layout_width = render::layout_width_for(screen_rect.width());
    let text_left = render::column_left(screen_rect.left(), screen_rect.width(), layout_width);
    let top = v.layout_cache.block_top(id).expect("block top");
    let block = v.block_by_id(id).expect("block");
    let BlockKind::ListItem { indent, .. } = block.kind else {
        panic!("not list item");
    };
    let block_pos = pos2(text_left, top);
    render::task_checkbox_rect(block_pos, indent, v.style.line_height).center()
}

#[test]
fn task_items_render_checkbox_instead_of_bullet_and_use_accent_when_checked() {
    let mut v = view(vec![
        para(1, "intro"),
        task_item(2, false, "open task"),
        task_item(3, true, "done task"),
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(texts.iter().any(|t| t == "open task"), "texts={texts:?}");
    assert!(texts.iter().any(|t| t == "done task"), "texts={texts:?}");
    assert!(
        !texts.iter().any(|t| t == "•"),
        "任务项不应画圆点: {texts:?}"
    );
    let fills = frame_fills(&ctx, &mut v, screen_rect);
    let accent = RenderPalette::from_render_style(v.render_style()).accent;
    assert!(
        fills.contains(&accent),
        "已勾选任务项应使用 accent 填充 checkbox: {fills:?}"
    );
}

#[test]
fn clicking_task_checkbox_toggles_checked_state_and_undo_restores() {
    let mut v = view(vec![para(1, "intro"), task_item(2, false, "task")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let pos = checkbox_center(&v, BlockId(2), screen_rect);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.document().blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        },
        "点击 checkbox 应切换为已勾选"
    );
    v.undo().unwrap();
    assert_eq!(
        v.document().blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        },
        "撤销应恢复未勾选"
    );
}

#[test]
fn ctrl_shift_enter_toggles_current_task_item() {
    let mut v = view(vec![task_item(1, false, "task")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift: true,
                ..egui::Modifiers::COMMAND
            },
        }],
    );
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        },
        "Ctrl/Cmd+Shift+Enter 应切换当前任务项"
    );
}

#[test]
fn callout_renders_typed_background_and_border() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Quote {
                callout: Some(CalloutKind::Warning),
            },
            text: "careful".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let fills = frame_fills(&ctx, &mut v, screen_rect);
    let palette = RenderPalette::from_render_style(v.render_style());
    assert!(
        fills.contains(&palette.warning_bg),
        "Warning callout 应绘制 warning 背景: {fills:?}"
    );
    assert!(
        fills.contains(&palette.warning),
        "Warning callout 应绘制 warning 左边框: {fills:?}"
    );
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(texts.iter().any(|t| t == "careful"), "texts={texts:?}");
    assert!(
        !texts.iter().any(|t| t.contains("[!WARNING]")),
        "渲染态不应显示 callout 源码标记: {texts:?}"
    );
}

#[test]
fn typing_dash_bracket_sequence_creates_task_item() {
    for chars in [
        vec!["-", " ", "[", " ", "]"],
        vec!["-", " ", "[", " ", "]", " "],
        vec!["-", " ", "[", "x", "]"],
    ] {
        let mut v = view(vec![para(1, "")]);
        let ctx = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        let _ = frame_texts(&ctx, &mut v, screen_rect);
        for ch in &chars {
            run_editor_frame(
                &ctx,
                &mut v,
                screen_rect,
                vec![egui::Event::Text((*ch).to_owned())],
            );
        }
        assert_eq!(
            v.document().blocks[0].kind,
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(chars.contains(&"x")),
            },
            "chars={chars:?} blocks={:?}",
            v.document().blocks
        );
        assert_eq!(v.document().blocks[0].text, "", "chars={chars:?}");
    }
}

fn image_block(id: u64, url: &str, alt: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Image {
            url: url.to_owned(),
            alt: alt.to_owned(),
        },
        text: format!("![{alt}]({url})"),
    }
}

fn temp_image_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("karst-image-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("attachments")).unwrap();
    dir
}

/// 等待后台图片解码完成（轮询帧直到 Ready，再跑一帧让布局使用新尺寸）。
fn wait_for_image_ready(ctx: &egui::Context, v: &mut EditorView, rect: egui::Rect, url: &str) {
    for _ in 0..4_000 {
        run_editor_frame(ctx, v, rect, Vec::new());
        if matches!(
            v.image_cache.get(url),
            Some(super::image::ImageState::Ready { .. })
        ) {
            run_editor_frame(ctx, v, rect, Vec::new());
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("图片应在超时前完成后台解码: {url}");
}

#[test]
fn local_image_block_decodes_and_uses_aspect_ratio() {
    let dir = temp_image_dir("local");
    let path = dir.join("attachments/a.png");
    let image = ::image::RgbaImage::from_pixel(40, 20, ::image::Rgba([255, 0, 0, 255]));
    image.save(&path).unwrap();

    let mut v = view(vec![
        para(1, "intro"),
        image_block(2, "attachments/a.png", "图"),
    ]);
    v.set_attachment_root(Some(dir.clone()));
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    wait_for_image_ready(&ctx, &mut v, rect, "attachments/a.png");

    assert!(
        matches!(
            v.image_cache.get("attachments/a.png"),
            Some(super::image::ImageState::Ready { .. })
        ),
        "本地 PNG 应解码并缓存纹理"
    );
    let layout = v
        .layout_cache
        .block_layout(BlockId(2))
        .expect("图片块应完成布局");
    let expected = 20.0 + v.style.paragraph_gap;
    assert!(
        (layout.height - expected).abs() < 1.0,
        "40x20 图片应按宽高比得到 20 高（加上块间距），实际 {}",
        layout.height
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_and_remote_images_fall_back_to_placeholders() {
    let dir = temp_image_dir("missing");
    let mut v = view(vec![
        para(1, "intro"),
        image_block(2, "attachments/missing.png", "缺失图"),
        image_block(3, "https://example.com/remote.png", "远程图"),
    ]);
    v.set_attachment_root(Some(dir.clone()));
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    run_editor_frame(&ctx, &mut v, rect, Vec::new());

    assert!(matches!(
        v.image_cache.get("attachments/missing.png"),
        Some(super::image::ImageState::Missing)
    ));
    assert!(matches!(
        v.image_cache.get("https://example.com/remote.png"),
        Some(super::image::ImageState::Remote)
    ));
    let layout = v.layout_cache.block_layout(BlockId(2)).unwrap();
    let expected = v.style.line_height * 3.0 + v.style.paragraph_gap;
    assert!((layout.height - expected).abs() < 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_block_shows_rendered_until_ctrl_enter_source() {
    let mut v = view(vec![image_block(1, "attachments/a.png", "图")]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    let layout = v.layout_cache.block_layout(BlockId(1)).unwrap();
    assert!(
        layout.lines.is_empty(),
        "光标所在图片块默认仍应渲染图片，而非整图源码"
    );
    assert!(!v.image_cache.is_empty(), "渲染态应加载图片纹理或占位状态");
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ..egui::Modifiers::NONE
            },
        }],
    );
    let layout = v.layout_cache.block_layout(BlockId(1)).unwrap();
    assert!(
        !layout.lines.is_empty(),
        "Ctrl/Cmd+Enter 后图片块才显示整图源码布局"
    );
}

#[test]
fn insert_markdown_turns_empty_paragraph_into_image_block() {
    let mut v = view(vec![para(1, "")]);
    let changed = v.insert_markdown("![图](attachments/a.png)");
    assert!(changed);
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "图".to_owned(),
        }
    );
    assert_eq!(v.document().blocks[0].text, "![图](attachments/a.png)");
    assert_eq!(v.document().blocks.len(), 2, "文件末尾图片后应补一个空段落");
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(v.document().blocks[1].id),
        "插入图片后光标应落到新增空段落"
    );
}

#[test]
fn home_end_shift_arrows_and_ctrl_a_selection() {
    let mut v = view(vec![para(1, "ab\ncd"), para(2, "efgh")]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    // Home 在 "ab" 行首；End 到行尾（换行前）。
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 4,
        }),
        selection: None,
    });
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 5
        })
    );

    // Shift+右 扩展选区（同块），继续跨到下一块开头。
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 3,
        }),
        selection: None,
    });
    for _ in 0..3 {
        run_editor_frame(
            &ctx,
            &mut v,
            rect,
            vec![egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }],
        );
    }
    assert_eq!(v.selected_text().as_deref(), Some("cd"));

    // Ctrl/Cmd+A 全选并复制全部块；Backspace 跨块删除。
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    assert_eq!(v.selected_text().as_deref(), Some("ab\ncd\n\nefgh"));
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks.len(), 1);
    assert_eq!(v.document().blocks[0].text, "");
    assert!(v.cursor().selection.is_none());
}

#[test]
fn word_range_and_wikilink_target_helpers() {
    assert_eq!(super::hit_test::word_range_at("hello world", 2), (0, 5));
    assert_eq!(super::hit_test::word_range_at("hello world", 5), (0, 5));
    assert_eq!(super::hit_test::word_range_at("汉字 test", 1), (0, 2));
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "see [[Note Name|Display]] end".to_owned(),
    };
    let offset = block.text.find("Display").unwrap() + 2;
    assert_eq!(
        super::hit_test::wikilink_target_at(&block, offset).as_deref(),
        Some("Note Name")
    );
    let block = Block {
        id: BlockId(2),
        kind: BlockKind::Paragraph,
        text: "[[Page]]".to_owned(),
    };
    assert_eq!(
        super::hit_test::wikilink_target_at(&block, 3).as_deref(),
        Some("Page")
    );
}

#[test]
fn complete_wikilink_replaces_open_query_and_moves_cursor() {
    let mut v = view(vec![para(1, "hi [[No")]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 7,
        }),
        selection: None,
    });
    assert!(v.complete_wikilink("Note"));
    assert_eq!(v.document().blocks[0].text, "hi [[Note]]");
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 11
        })
    );
}

#[test]
fn mouse_drag_selects_text_in_paragraph() {
    let mut v = view(vec![para(1, "hello world")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let start = pos2(40.0, 8.0);
    let end = pos2(160.0, 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerMoved(end)],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(v.selected_text().is_some(), "mouse drag should select text");
}

#[test]
fn mouse_drag_crosses_blocks() {
    let mut v = view(vec![para(1, "first block"), para(2, "second block")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let start = pos2(40.0, 8.0);
    let end = pos2(60.0, top2 + 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerMoved(end)],
    );
    let selection = v
        .cursor()
        .selection
        .clone()
        .expect("拖到下一块应形成跨块选区");
    assert_eq!(selection.anchor.block, BlockId(1));
    assert_eq!(selection.focus.block, BlockId(2));
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(v.selected_text().is_some());
}

#[test]
fn dragging_over_image_and_table_keeps_render_mode_stable() {
    let mut v = view(vec![
        para(1, "before"),
        image_block(2, "attachments/missing.png", "图"),
        Block {
            id: BlockId(3),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
        para(4, "after"),
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let top3 = v.layout_cache.block_top(BlockId(3)).unwrap();
    let start = pos2(40.0, 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let image_pos = pos2(60.0, top2 + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerMoved(image_pos)],
    );
    for _ in 0..3 {
        run_editor_frame(
            &ctx,
            &mut v,
            screen_rect,
            vec![egui::Event::PointerMoved(image_pos)],
        );
        assert_eq!(
            v.cursor().cursor.map(|c| c.block),
            Some(BlockId(2)),
            "拖到图片块时焦点应稳定在图片块"
        );
        assert_eq!(
            v.cursor().selection.as_ref().map(|s| s.focus.block),
            Some(BlockId(2))
        );
        assert!(
            v.layout_cache
                .block_layout(BlockId(2))
                .is_some_and(|layout| layout.lines.is_empty()),
            "拖选经过图片块时不应切换为源码布局"
        );
        assert_eq!(v.source_block_id(), None);
    }

    let table_pos = pos2(60.0, top3 + 10.0);
    for _ in 0..3 {
        run_editor_frame(
            &ctx,
            &mut v,
            screen_rect,
            vec![egui::Event::PointerMoved(table_pos)],
        );
        assert_eq!(
            v.cursor().cursor.map(|c| c.block),
            Some(BlockId(3)),
            "拖到表格时焦点应稳定在表格块"
        );
        assert_eq!(v.table_edit_source, None);
        assert_eq!(v.source_block_id(), None);
    }
}

#[test]
fn selected_text_serializes_blocks_as_markdown_source() {
    let blocks = vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Heading(1),
            text: "Title".to_owned(),
        },
        para(2, "para"),
        list_item(3, false, 0, 0, "one"),
        list_item(4, false, 0, 0, "two"),
        Block {
            id: BlockId(5),
            kind: BlockKind::CodeBlock {
                lang: Some("rust".to_owned()),
            },
            text: "fn main() {}".to_owned(),
        },
        Block {
            id: BlockId(6),
            kind: BlockKind::Quote {
                callout: Some(CalloutKind::Note),
            },
            text: "note line".to_owned(),
        },
        Block {
            id: BlockId(7),
            kind: BlockKind::Table,
            text: "| a | b |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
        image_block(8, "attachments/a.png", "图"),
        Block {
            id: BlockId(9),
            kind: BlockKind::Divider,
            text: String::new(),
        },
        Block {
            id: BlockId(10),
            kind: BlockKind::FootnoteDef {
                label: "1".to_owned(),
            },
            text: "footnote text".to_owned(),
        },
    ];
    let mut v = view(blocks);
    assert!(v.select_all());
    let copied = v.selected_text().expect("全选应可复制");
    assert!(copied.contains("# Title"), "copied={copied}");
    assert!(copied.contains("- one\n- two"), "copied={copied}");
    assert!(
        copied.contains("```rust\nfn main() {}\n```"),
        "copied={copied}"
    );
    assert!(copied.contains("> [!NOTE]\n> note line"), "copied={copied}");
    assert!(
        copied.contains("| a | b |\n|---|---|\n| 1 | 2 |"),
        "copied={copied}"
    );
    assert!(
        copied.contains("![图](attachments/a.png)"),
        "copied={copied}"
    );
    assert!(copied.contains("---"), "copied={copied}");
    assert!(copied.contains("[^1]: footnote text"), "copied={copied}");

    // 单块全选同样输出 Markdown 源码（标题带 #）。
    v.set_cursor(karst_core::EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 5,
        }),
        selection: Some(Selection {
            anchor: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            focus: Cursor {
                block: BlockId(1),
                offset: 5,
            },
        }),
    });
    assert_eq!(v.selected_text().as_deref(), Some("# Title"));
}

#[test]
fn selecting_image_or_table_draws_block_highlight() {
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));

    let mut v = view(vec![
        para(1, "before"),
        image_block(2, "attachments/missing.png", "图"),
        para(3, "after"),
    ]);
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let image_len = v.document().blocks[1].text.chars().count();
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: image_len,
        }),
        selection: Some(Selection {
            anchor: Cursor {
                block: BlockId(2),
                offset: 0,
            },
            focus: Cursor {
                block: BlockId(2),
                offset: image_len,
            },
        }),
    });
    let palette = RenderPalette::from_render_style(v.render_style());
    let fills = frame_fills(&ctx, &mut v, screen_rect);
    assert!(
        fills.contains(&palette.accent_weak),
        "选中图片块应绘制 accent_weak 高亮底色: {fills:?}"
    );

    let mut v = view(vec![
        para(1, "before"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
        para(3, "after"),
    ]);
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let table_len = v.document().blocks[1].text.chars().count();
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: table_len,
        }),
        selection: Some(Selection {
            anchor: Cursor {
                block: BlockId(2),
                offset: 0,
            },
            focus: Cursor {
                block: BlockId(2),
                offset: table_len,
            },
        }),
    });
    let palette = RenderPalette::from_render_style(v.render_style());
    let fills = frame_fills(&ctx, &mut v, screen_rect);
    assert!(
        fills.contains(&palette.accent_weak),
        "选中表格块应绘制 accent_weak 高亮底色: {fills:?}"
    );
}

#[test]
fn footnote_click_helper_and_jump_back() {
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "text[^note] more".to_owned(),
    };
    let offset = block.text.find("note").unwrap() + 1;
    assert_eq!(
        super::hit_test::footnote_label_at(&block, offset).as_deref(),
        Some("note")
    );
    assert_eq!(super::hit_test::footnote_label_at(&block, 0), None);

    let mut v = view(vec![
        para(1, "text[^note]"),
        Block {
            id: BlockId(2),
            kind: BlockKind::FootnoteDef {
                label: "note".to_owned(),
            },
            text: "definition body".to_owned(),
        },
    ]);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 8,
        }),
        selection: None,
    });
    assert!(v.jump_to_footnote("note"));
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );
    assert!(v.navigate_back());
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 8
        })
    );
    assert!(!v.jump_to_footnote("missing"));
}

#[test]
fn wikilink_pothole_chinese_target_and_click_request() {
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "[[Karst 测试目标|打开目标笔记]]".to_owned(),
    };
    let start_byte = block.text.find("打开目标笔记").unwrap();
    let display_offset = block.text[..start_byte].chars().count() + 2;
    assert_eq!(
        super::hit_test::wikilink_target_at(&block, display_offset).as_deref(),
        Some("Karst 测试目标")
    );

    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "[[Karst 测试目标|打开目标笔记]]".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(45.0, top2 + 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        screen_rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        v.take_wikilink_request().as_deref(),
        Some("Karst 测试目标"),
        "点击带显示文本的 Wikilink 应产生跳转请求而不是激活块"
    );
}

#[test]
fn task_checkbox_hit_accounts_for_scrolled_content_rect() {
    let mut v = view(vec![para(1, "intro"), task_item(2, false, "task")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let id = BlockId(2);
    let top = v.layout_cache.block_top(id).unwrap();
    let indent = match &v.block_by_id(id).unwrap().kind {
        BlockKind::ListItem { indent, .. } => *indent,
        _ => panic!("task item expected"),
    };
    let layout_width = render::layout_width_for(400.0);
    let text_left = render::column_left(0.0, 400.0, layout_width);
    let scroll = 100.0;
    let content_rect = egui::Rect::from_min_size(pos2(0.0, -scroll), vec2(400.0, 300.0));
    let block_pos = pos2(text_left, content_rect.top() + top);
    let pointer = render::task_checkbox_rect(block_pos, indent, v.style.line_height).center();
    assert_eq!(
        v.task_checkbox_at(pointer, content_rect, text_left),
        Some(id)
    );
}

#[test]
fn callout_enter_multiline_then_empty_line_exits_to_paragraph() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Quote {
            callout: Some(CalloutKind::Note),
        },
        text: "line".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let _ = frame_texts(&ctx, &mut v, rect);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 4,
        }),
        selection: None,
    });
    let enter = || {
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    // 第一行非空：Enter 插入换行，仍在 Callout。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert_eq!(v.document().blocks.len(), 1);
    assert_eq!(v.document().blocks[0].text, "line\n");
    assert!(matches!(
        v.document().blocks[0].kind,
        BlockKind::Quote {
            callout: Some(CalloutKind::Note)
        }
    ));
    // 输入第二行文本。
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Text("second".to_owned())],
    );
    assert_eq!(v.document().blocks[0].text, "line\nsecond");
    // 第二行非空：Enter 再插入换行（停在末尾空行）。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert_eq!(v.document().blocks[0].text, "line\nsecond\n");
    assert_eq!(v.document().blocks.len(), 1);
    // 末尾空行再 Enter：退出为普通段落，引用内容保留两行。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(v.document().blocks[0].text, "line\nsecond");
    assert!(matches!(
        v.document().blocks[0].kind,
        BlockKind::Quote {
            callout: Some(CalloutKind::Note)
        }
    ));
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: v.document().blocks[1].id,
            offset: 0
        })
    );
}

#[test]
fn backspace_at_second_line_in_callout_merges_previous_line() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Quote {
            callout: Some(CalloutKind::Warning),
        },
        text: "line1\nline2".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let _ = frame_texts(&ctx, &mut v, rect);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 6,
        }),
        selection: None,
    });
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks[0].text, "line1line2");
    assert!(matches!(
        v.document().blocks[0].kind,
        BlockKind::Quote {
            callout: Some(CalloutKind::Warning)
        }
    ));
}

#[test]
fn enter_on_empty_nested_list_item_retreats_level_then_exits() {
    let mut v = view(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            text: "parent".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: Some(false),
            },
            text: String::new(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let _ = frame_texts(&ctx, &mut v, rect);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 0,
        }),
        selection: None,
    });
    let enter = || {
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    // 空嵌套项 → 回退到父级无序列表（普通列表项，不再是任务项）。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(
        v.document().blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        }
    );
    // 顶层空项 → 转为普通段落。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
}

#[test]
fn table_cell_edit_commits_on_enter_and_undo_restores() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    double_click_at(&ctx, &mut v, rect, pos);
    assert!(v.table_cell_edit.is_some());
    run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("Z".to_owned())]);
    assert!(
        v.table_cell_edit
            .as_ref()
            .is_some_and(|edit| edit.buffer.contains('Z')),
        "缓冲区应收到键入字符"
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(v.table_cell_edit.is_none(), "Enter 应提交并退出单元格编辑");
    assert_eq!(
        v.document().blocks[1].text,
        "| AZ | B |\n|---|---|\n| 1 | 2 |"
    );
    assert_eq!(v.table_edit_source, None);
    v.undo().unwrap();
    assert_eq!(
        v.document().blocks[1].text,
        "| A | B |\n|---|---|\n| 1 | 2 |"
    );
}

#[test]
fn table_cell_edit_escapes_pipe_so_columns_are_not_split() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    double_click_at(&ctx, &mut v, rect, pos2(60.0, top2 + 8.0));
    assert!(v.table_cell_edit.is_some());
    run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("|".to_owned())]);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        v.document().blocks[1].text.contains("A\\|"),
        "单元格内的 | 应被转义而不是拆出新列: {}",
        v.document().blocks[1].text
    );
    let table = karst_markdown::parse_table(&v.document().blocks[1].text).unwrap();
    assert_eq!(table.headers.len(), 2, "表格列数保持不变");
}

#[test]
fn table_cell_tab_moves_right_and_enter_moves_down() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    double_click_at(&ctx, &mut v, rect, pos);
    assert!(
        v.table_cell_edit
            .as_ref()
            .is_some_and(|e| (e.row, e.col) == (0, 0))
    );
    // Tab → 右侧单元格。
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    assert!(
        v.table_cell_edit
            .as_ref()
            .is_some_and(|e| (e.row, e.col) == (0, 1)),
        "Tab 应移动到右侧单元格: {:?}",
        v.table_cell_edit
    );
    // Enter → 下一行同列。
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    assert!(
        v.table_cell_edit
            .as_ref()
            .is_some_and(|e| (e.row, e.col) == (1, 1)),
        "Enter 应移动到下一行同列: {:?}",
        v.table_cell_edit
    );
    // 最后一行 Enter → 结束编辑回到网格。
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    assert!(v.table_cell_edit.is_none(), "越过表尾应结束单元格编辑");
    assert_eq!(v.table_edit_source, None);
}

#[test]
fn ctrl_enter_opens_whole_table_source_mode() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    assert!(v.table_edit_source.is_none());
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ..egui::Modifiers::NONE
            },
        }],
    );
    assert_eq!(v.table_edit_source, Some(BlockId(1)));
    let texts = frame_texts(&ctx, &mut v, rect);
    assert!(
        texts.iter().any(|text| text.contains("| A | B |")),
        "Ctrl+Enter 应切到整表源码: {texts:?}"
    );
}

#[test]
fn clicking_image_selects_without_source_and_ctrl_enter_opens_source() {
    let mut v = view(vec![
        para(1, "intro"),
        image_block(2, "attachments/missing.png", "图"),
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.cursor().cursor.map(|c| c.block), Some(BlockId(2)));
    assert_eq!(v.source_block_id(), None, "点击图片只选中，不显示源码");
    assert!(
        v.layout_cache
            .block_layout(BlockId(2))
            .is_some_and(|layout| layout.lines.is_empty()),
        "点击图片后仍应为图片渲染布局"
    );
    // 再点击表格空白/边框也不应进入整表源码。
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ..egui::Modifiers::NONE
            },
        }],
    );
    assert_eq!(v.source_block_id(), Some(BlockId(2)));
}

#[test]
fn selected_table_has_no_caret_delete_and_undo_and_markdown_copy() {
    let mut v = view(vec![
        para(1, "before"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
        para(3, "after"),
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(2)), "单击选中整个表格");
    let _ = frame_texts(&ctx, &mut v, rect);
    assert!(v.caret_screen_rect().is_none(), "整块选中时不应显示光标");
    assert_eq!(
        v.selected_block_markdown().as_deref(),
        Some("| A | B |\n|---|---|\n| 1 | 2 |")
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(
        !v.document().blocks.iter().any(|b| b.id == BlockId(2)),
        "Delete 应删除选中的表格块"
    );
    v.undo().unwrap();
    assert!(v.document().blocks.iter().any(|b| b.id == BlockId(2)));
}

#[test]
fn selected_block_paste_replaces_table_and_image() {
    let mut v = view(vec![image_block(1, "attachments/a.png", "图")]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let pos = pos2(60.0, 10.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)));
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Paste("![新图](attachments/b.png)".to_owned())],
    );
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::Image {
            url: "attachments/b.png".to_owned(),
            alt: "新图".to_owned()
        }
    );
    assert!(v.selected_block.is_none());

    // 表格选中后粘贴 Markdown 表格替换原块（使用新 ctx 避免与前一段点击形成双击）。
    let ctx = egui::Context::default();
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    }]);
    let _ = frame_texts(&ctx, &mut v, rect);
    let pos = pos2(60.0, 10.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)), "表格单击应选中块");
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Paste(
            "| X | Y |\n|---|---|\n| 3 | 4 |".to_owned(),
        )],
    );
    assert_eq!(
        v.document().blocks[0].text,
        "| X | Y |\n|---|---|\n| 3 | 4 |"
    );
    assert_eq!(v.document().blocks[0].kind, BlockKind::Table);
}

#[test]
fn single_click_table_exits_source_mode_and_selects_block() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    // 先进入整表源码态（模拟 Ctrl+Enter 或手工创建表格后的状态）。
    v.table_edit_source = Some(BlockId(1));
    let _ = frame_texts(&ctx, &mut v, rect);
    assert_eq!(v.source_block_id(), Some(BlockId(1)));
    // 单击表格任意位置：应退出源码并选中整个表格。
    let pos = pos2(60.0, 10.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.table_edit_source, None);
    assert_eq!(v.selected_block, Some(BlockId(1)));
    assert_eq!(v.source_block_id(), None, "单击后应回到网格选中态");
}

#[test]
fn clicking_another_cell_while_editing_switches_cell_without_source_mode() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let first = pos2(60.0, top2 + 8.0);
    double_click_at(&ctx, &mut v, rect, first);
    assert!(v.table_cell_edit.is_some());
    run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("Z".to_owned())]);
    // 点击另一个单元格（第二列）。
    let second = pos2(260.0, top2 + 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(second),
            egui::Event::PointerButton {
                pos: second,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos: second,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = frame_texts(&ctx, &mut v, rect);
    assert_eq!(
        v.table_edit_source, None,
        "点击另一个单元格不应进入整表源码"
    );
    assert!(
        v.table_cell_edit
            .as_ref()
            .is_some_and(|e| (e.row, e.col) == (0, 1)),
        "应把编辑态切到目标单元格: {:?}",
        v.table_cell_edit
    );
}

#[test]
fn escape_and_outside_click_from_cell_edit_keep_grid() {
    for outside in [false, true] {
        let mut v = view(vec![
            para(1, "intro above this paragraph line"),
            Block {
                id: BlockId(2),
                kind: BlockKind::Table,
                text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
            },
            para(3, "after paragraph"),
        ]);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
        let _ = frame_texts(&ctx, &mut v, rect);
        let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
        let first = pos2(60.0, top2 + 8.0);
        double_click_at(&ctx, &mut v, rect, first);
        assert!(v.table_cell_edit.is_some());
        run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("Z".to_owned())]);
        if outside {
            let outside_pos = pos2(60.0, top2 - 8.0);
            run_editor_frame(
                &ctx,
                &mut v,
                rect,
                vec![
                    egui::Event::PointerMoved(outside_pos),
                    egui::Event::PointerButton {
                        pos: outside_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            run_editor_frame(
                &ctx,
                &mut v,
                rect,
                vec![egui::Event::PointerButton {
                    pos: outside_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        } else {
            run_editor_frame(
                &ctx,
                &mut v,
                rect,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        for _ in 0..3 {
            let _ = frame_texts(&ctx, &mut v, rect);
        }
        let texts = frame_texts(&ctx, &mut v, rect);
        assert!(
            v.table_edit_source.is_none(),
            "outside={outside}: 退出单元格编辑后不应残留整表源码状态"
        );
        assert!(
            v.source_block_id().is_none(),
            "outside={outside}: 应回到网格渲染"
        );
        assert_eq!(
            v.selected_block,
            Some(BlockId(2)),
            "outside={outside}: 退出后应回到选中整个表格的网格态"
        );
        // 退出后再输入普通字符也不能被表格输入拦截切成整表源码。
        run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("q".to_owned())]);
        let _ = frame_texts(&ctx, &mut v, rect);
        assert!(
            v.table_edit_source.is_none() && v.source_block_id().is_none(),
            "outside={outside}: 退出后输入不应重新进入整表源码"
        );
        assert!(
            texts.iter().any(|text| text.contains('A'))
                && texts.iter().any(|text| text == "B")
                && !texts.iter().any(|text| text.contains("|---|")),
            "outside={outside}: 应渲染表格网格而非源码: {texts:?}"
        );
    }
}

#[test]
fn table_source_enter_twice_exits_to_normal_paragraph() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let ctrl_enter = || {
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ..egui::Modifiers::NONE
            },
        }]
    };
    run_editor_frame(&ctx, &mut v, rect, ctrl_enter());
    assert_eq!(v.table_edit_source, Some(BlockId(1)));
    let enter = || {
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    // 第一次回车：末尾产生空行，仍在表格源码中。
    run_editor_frame(&ctx, &mut v, rect, enter());
    assert!(v.document().blocks[0].text.ends_with('\n'));
    assert_eq!(v.table_edit_source, Some(BlockId(1)));
    // 第二次回车：退出表格，下面生成空普通段落。
    run_editor_frame(&ctx, &mut v, rect, enter());
    let _ = frame_texts(&ctx, &mut v, rect);
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(v.document().blocks[0].kind, BlockKind::Table);
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(v.document().blocks[1].text, "");
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(v.document().blocks[1].id)
    );
    assert_eq!(v.table_edit_source, None);
    assert_eq!(v.source_block_id(), None, "退出后应回到普通文本输入");
}

#[test]
fn code_block_creation_at_end_appends_paragraph_and_keeps_cursor_in_code() {
    let mut v = view(vec![para(1, "")]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    for ch in "```".chars() {
        run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text(ch.to_string())]);
    }
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.document().blocks.len(), 2);
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::CodeBlock { lang: None }
    );
    assert_eq!(v.document().blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(
        v.cursor().cursor.map(|c| c.block),
        Some(v.document().blocks[0].id),
        "创建代码块后光标应留在代码块内"
    );
}

#[test]
fn clicking_code_block_selects_block_with_fences_no_caret() {
    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::CodeBlock {
                lang: Some("rust".to_owned()),
            },
            text: "fn main() {}".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let pos = pos2(60.0, top2 + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(2)), "单击代码块应整块选中");
    assert_eq!(v.source_block_id(), None, "选中态不应进入源码光标编辑");
    let texts = frame_texts(&ctx, &mut v, rect);
    assert!(
        texts.iter().any(|text| text == "```"),
        "选中代码块应揭示围栏源码: {texts:?}"
    );
    assert!(
        v.caret_screen_rect().is_none(),
        "整块选中代码块不应显示光标"
    );
    assert_eq!(
        v.code_lang_edit.as_ref().map(|edit| edit.buffer.as_str()),
        Some("rust"),
        "选中代码块应初始化语言编辑缓冲"
    );
}

#[test]
fn code_lang_editor_commits_enter_and_updates_language() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: "fn main() {}".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top = v.layout_cache.block_top(BlockId(1)).unwrap();
    let pos = pos2(60.0, top + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)));
    let editor_id = egui::Id::unique(("karst_code_lang_editor", 1));
    ctx.memory_mut(|m| m.request_focus(editor_id));
    // 模拟语言字段被聚焦并输入了新语言。
    v.code_lang_edit.as_mut().unwrap().buffer = "python".to_owned();
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = frame_texts(&ctx, &mut v, rect);
    assert_eq!(
        v.document().blocks[0].kind,
        BlockKind::CodeBlock {
            lang: Some("python".to_owned())
        }
    );
}

#[test]
fn clicking_code_language_field_focuses_language_editor() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: "fn main() {}".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top = v.layout_cache.block_top(BlockId(1)).unwrap();
    let select_pos = pos2(50.0, top + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(select_pos),
            egui::Event::PointerButton {
                pos: select_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos: select_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)));
    let _ = frame_texts(&ctx, &mut v, rect);
    let lang_pos = pos2(75.0, top + 8.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(lang_pos),
            egui::Event::PointerButton {
                pos: lang_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos: lang_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let lang_id = egui::Id::unique(("karst_code_lang_editor", 1));
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(lang_id),
        "点击语言字段应聚焦代码块语言编辑器"
    );
}

#[test]
fn selected_code_block_markdown_delete_and_paste_replace() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: "fn main() {}".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top = v.layout_cache.block_top(BlockId(1)).unwrap();
    let pos = pos2(50.0, top + 12.0);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)));
    assert_eq!(
        v.selected_block_markdown().as_deref(),
        Some("```rust\nfn main() {}\n```"),
        "选中代码块应复制为完整围栏源码"
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Paste("```python\nprint(1)\n```".to_owned())],
    );
    let blocks = &v.document().blocks;
    assert_eq!(
        blocks[0].kind,
        BlockKind::CodeBlock {
            lang: Some("python".to_owned())
        }
    );
    assert_eq!(blocks[0].text, "print(1)");
    assert_eq!(blocks.len(), 2, "文件末尾粘贴代码块后应补空段落");
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);

    // 再选中代码块并删除整块，撤销可恢复（新 ctx 避免与上一次点击形成双击）。
    let ctx = egui::Context::default();
    let top = v.layout_cache.block_top(BlockId(1)).unwrap_or(0.0);
    let pos = pos2(50.0, top + 12.0);
    let _ = frame_texts(&ctx, &mut v, rect);
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(v.selected_block, Some(BlockId(1)));
    run_editor_frame(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(!v.document().blocks.iter().any(|b| b.id == BlockId(1)));
    v.undo().unwrap();
    assert!(v.document().blocks.iter().any(|b| b.id == BlockId(1)));
}

#[test]
fn double_click_code_block_enters_code_editing() {
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: "fn main() {}".to_owned(),
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let top = v.layout_cache.block_top(BlockId(1)).unwrap();
    double_click_at(&ctx, &mut v, rect, pos2(50.0, top + 12.0));
    assert_eq!(v.selected_block, None, "双击后应进入代码内容编辑");
    assert_eq!(
        v.source_block_id(),
        Some(BlockId(1)),
        "代码块编辑态应显示源码/光标"
    );
}

#[test]
fn suspended_editor_does_not_hover_highlight_table_rows() {
    fn rect_fills(
        ctx: &egui::Context,
        v: &mut EditorView,
        screen_rect: egui::Rect,
        events: Vec<egui::Event>,
    ) -> Vec<egui::Color32> {
        let out = ctx.run_pass(
            egui::RawInput {
                events,
                screen_rect: Some(screen_rect),
                focused: true,
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    let _ = v.show(ui);
                });
            },
        );
        fn walk(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(rect) => out.push(rect.fill),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut fills = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut fills);
        }
        out.drop_without_applying_deltas();
        fills
    }

    let mut v = view(vec![
        para(1, "intro"),
        Block {
            id: BlockId(2),
            kind: BlockKind::Table,
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
        },
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let _ = frame_texts(&ctx, &mut v, rect);
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let hover_pos = pos2(60.0, top2 + 44.0);
    let hover_bg = v.render_style.hover_bg;
    let fills = rect_fills(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerMoved(hover_pos)],
    );
    assert!(fills.contains(&hover_bg), "未挂起时应绘制表格行 hover 底色");

    v.set_input_suspended(true);
    let _ = rect_fills(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerMoved(hover_pos)],
    );
    let fills = rect_fills(
        &ctx,
        &mut v,
        rect,
        vec![egui::Event::PointerMoved(hover_pos)],
    );
    assert!(
        !fills.contains(&hover_bg),
        "编辑器挂起时（菜单/模态打开）不应响应全局指针绘制表格行 hover"
    );
}

#[test]
fn image_cache_evicts_by_entry_and_pixel_budget_lru() {
    let ctx = egui::Context::default();
    let make_ready = |name: &str, pixels: usize| {
        let texture = ctx.load_texture(
            name,
            egui::ColorImage::from_rgba_unmultiplied([pixels, 1], &vec![255; pixels * 4]),
            egui::TextureOptions::LINEAR,
        );
        super::image::ImageState::Ready {
            texture,
            size: vec2(pixels as f32, 1.0),
        }
    };
    let mut cache = super::image::ImageCache::with_limits(3, 1000);
    cache.insert("a".to_owned(), make_ready("a", 100));
    cache.insert("b".to_owned(), make_ready("b", 100));
    cache.insert("c".to_owned(), make_ready("c", 100));
    // 访问 a，使 b 成为最久未使用；插入 d 后按数量上限淘汰 b。
    assert!(cache.get("a").is_some());
    cache.insert("d".to_owned(), make_ready("d", 100));
    assert!(cache.get("b").is_none(), "最久未使用的 b 应被淘汰");
    assert!(cache.get("a").is_some(), "最近访问的 a 应保留");
    assert!(cache.get("c").is_some());
    assert!(cache.get("d").is_some());
    assert_eq!(cache.len(), 3);

    let mut tiny = super::image::ImageCache::with_limits(3, 250);
    tiny.insert("x".to_owned(), make_ready("x", 100));
    tiny.insert("y".to_owned(), make_ready("y", 100));
    tiny.insert("z".to_owned(), make_ready("z", 100));
    assert!(
        tiny.len() <= 2,
        "像素预算应淘汰最旧纹理到 250 以内: len={}",
        tiny.len()
    );
}

#[test]
fn offscreen_blocks_release_render_paints_but_keep_total_height() {
    let mut blocks = vec![para(1, "first")];
    for i in 2..=300u64 {
        blocks.push(para(i, "line"));
    }
    let mut v = view(blocks);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    run_editor_frame(&ctx, &mut v, rect, Vec::new());
    let before_total = v.layout_cache.total_height();
    let before_top = v.layout_cache.block_top(BlockId(1));
    assert!(
        v.rendered_paints.contains_key(&BlockId(1)),
        "首屏首块应有渲染缓存"
    );
    // 光标移到末尾，避免首块因 active/cursor 保留。
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(300),
            offset: 0,
        }),
        selection: None,
    });
    let palette = RenderPalette::from_render_style(&v.render_style);
    let reveal = v.reveal_state();
    let active = v.source_block_id();
    v.refresh_layout(
        &ctx,
        Viewport {
            scroll_y: before_total - 600.0,
            height: 600.0,
            width: 500.0,
        },
        active,
        palette,
        reveal,
    );
    assert!(
        !v.rendered_paints.contains_key(&BlockId(1)),
        "离屏块应释放 rendered_paints"
    );
    assert!(
        v.layout_cache.block_layout(BlockId(1)).is_none(),
        "离屏块应释放行盒布局"
    );
    let after_total = v.layout_cache.total_height();
    let after_top = v.layout_cache.block_top(BlockId(1));
    assert!(
        (after_total - before_total).abs() < 1.0,
        "总高应保持稳定: before={before_total} after={after_total}"
    );
    assert_eq!(before_top, after_top, "块顶部位置应保持稳定");
    assert!(
        v.layout_cache.block_layout(BlockId(300)).is_some(),
        "视口内块应保留布局"
    );
}

#[test]
fn paste_guidelines_document_into_empty_paragraph_keeps_markdown_blocks() {
    let doc = include_str!("../../../../docs/PERFORMANCE-GUIDELINES.md");
    let mut v = view(vec![para(1, "")]);
    assert!(v.paste_text(doc));
    let kinds: Vec<String> = v
        .document()
        .blocks
        .iter()
        .take(12)
        .map(|b| format!("{:?}", b.kind))
        .collect();
    eprintln!("first blocks: {kinds:?}");
    assert!(
        matches!(v.document().blocks[0].kind, BlockKind::Heading(1)),
        "first={:?}",
        v.document().blocks[0]
    );
}

#[test]
fn large_local_image_downscales_texture_but_preserves_display_aspect() {
    let dir = temp_image_dir("downscale");
    let path = dir.join("attachments/large.png");
    let image = ::image::RgbaImage::from_pixel(4096, 1024, ::image::Rgba([20, 120, 220, 255]));
    image.save(&path).unwrap();

    let mut v = view(vec![
        para(1, "intro"),
        image_block(2, "attachments/large.png", "大图"),
    ]);
    v.set_attachment_root(Some(dir.clone()));
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    wait_for_image_ready(&ctx, &mut v, rect, "attachments/large.png");

    match v.image_cache.get("attachments/large.png") {
        Some(super::image::ImageState::Ready { texture, size }) => {
            assert_eq!(
                texture.size(),
                [2048, 512],
                "4096×1024 纹理应按最大边长 2048 等比缩到 2048×512"
            );
            assert_eq!(*size, vec2(4096.0, 1024.0), "布局应保留原图尺寸比例");
        }
        _ => panic!("大图应成功解码并缓存"),
    }
    let layout = v.layout_cache.block_layout(BlockId(2)).unwrap();
    let expected = 1024.0 * (layout.width / 4096.0) + v.style.paragraph_gap;
    assert!(
        (layout.height - expected).abs() < 1.0,
        "显示高度仍应按原图比例计算: expected={expected}, actual={}",
        layout.height
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validate_batch_does_not_mutate_document_revision_or_history() {
    let mut v = view(vec![para(1, "ab")]);
    let revision = v.document_revision();
    let effects = v
        .validate_batch(&[Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 2,
            },
            text: "c".to_owned(),
        }])
        .expect("合法批次应通过试算");
    assert_eq!(effects.len(), 1);
    assert!(effects[0].content_changed);
    assert_eq!(v.document().blocks[0].text, "ab", "试算不得修改真实文档");
    assert_eq!(v.document_revision(), revision);
    assert!(!v.can_undo());
    assert!(v.take_journal_records().is_empty());

    let err = v
        .validate_batch(&[Command::InsertText {
            at: Cursor {
                block: BlockId(99),
                offset: 0,
            },
            text: "x".to_owned(),
        }])
        .unwrap_err();
    assert!(err.to_string().contains("块"), "err={err}");
    assert_eq!(v.document().blocks[0].text, "ab");
    assert_eq!(v.document_revision(), revision);
}

// ---------- M7c：AI 标记渲染与光标 ----------

#[test]
fn ai_marker_is_hidden_in_rendered_block_and_gray_in_active_source() {
    let mut v = view(vec![para(1, "**one**"), para(2, "two<!-- karst:ai -->")]);
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let texts = frame_texts(&ctx, &mut v, screen_rect);
    assert!(
        texts.iter().any(|text| text == "**one**"),
        "当前块应显示源码: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "two"),
        "非当前块应渲染并剔除 AI 标记: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("karst:ai")),
        "非当前块不应显示 AI 标记: {texts:?}"
    );

    // 点击激活第 2 块：源码模式显示完整文本（含灰色标记）
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    let click = pos2(60.0, top2 + 8.0);
    for pressed in [true, false] {
        run_editor_frame(
            &ctx,
            &mut v,
            screen_rect,
            vec![
                egui::Event::PointerMoved(click),
                egui::Event::PointerButton {
                    pos: click,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let dbg_texts = frame_texts(&ctx, &mut v, screen_rect);
    eprintln!(
        "AFTER CLICK TEXTS: {dbg_texts:?} cursor={:?} top2={top2} focus={}",
        v.cursor().cursor,
        v.focused
    );
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = v.show(ui);
            });
        },
    );
    let mut marker_sections = None;
    fn find_marker(shape: &egui::Shape, out: &mut Option<usize>) {
        match shape {
            egui::Shape::Text(text) if text.galley.text().contains("karst:ai") => {
                *out = Some(text.galley.job.sections.len());
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    find_marker(shape, out);
                }
            }
            _ => {}
        }
    }
    for clipped in &out.shapes {
        find_marker(&clipped.shape, &mut marker_sections);
    }
    out.drop_without_applying_deltas();
    assert_eq!(
        marker_sections,
        Some(2),
        "当前编辑块应以独立颜色段（灰色）绘制 AI 标记"
    );
}

#[test]
fn ai_marker_cursor_skips_marker_and_end_jumps_to_visible_end() {
    use karst_core::{Cursor, EditorSelectionSnapshot};
    let mut v = view(vec![para(1, "two<!-- karst:ai -->"), para(2, "next")]);
    // 设置越界 offset：夹到可见长度（3）而不是原始长度（含标记）
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 100,
        }),
        selection: None,
    });
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );

    // End 跳到可见末尾（标记之前）
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 0,
        }),
        selection: None,
    });
    assert!(v.move_cursor_home_end(true, false));
    assert_eq!(
        v.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 3
        })
    );

    // 右方向键在可见末尾直接跳到下一块（不进入标记区间）
    let next = crate::input::move_cursor_right(
        v.document(),
        &Cursor {
            block: BlockId(1),
            offset: 3,
        },
    );
    assert_eq!(
        next,
        Some(Cursor {
            block: BlockId(2),
            offset: 0
        })
    );

    // 左方向键从可见末尾回到可见字符
    let prev = crate::input::move_cursor_left(
        v.document(),
        &Cursor {
            block: BlockId(1),
            offset: 3,
        },
    );
    assert_eq!(
        prev,
        Some(Cursor {
            block: BlockId(1),
            offset: 2
        })
    );

    // 点击文本行右侧（标记区之后）也夹到可见末尾
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, screen_rect);
    let top = v.layout_cache.block_top(BlockId(1)).unwrap();
    let pos = pos2(380.0, top + 8.0);
    let pointer = v.hit_test_pointer(pos, screen_rect, screen_rect, 0.0, Some(BlockId(1)), &ctx);
    let (cursor, _) = pointer.expect("应命中文本块");
    assert_eq!(cursor.offset, 3, "点击标记区之后应夹到可见末尾");
}

#[test]
fn source_paint_cache_hits_invalidates_on_edit_and_keeps_text_current() {
    let mut v = view(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::CodeBlock {
                lang: Some("rust".to_owned()),
            },
            text: "fn main() {}\n".to_owned(),
        },
        para(2, "tail"),
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let first = v
        .source_paints
        .get(&BlockId(1))
        .expect("源码块应建立 SourcePaint 缓存")
        .clone();
    assert!(
        first
            .galley
            .as_ref()
            .is_some_and(|g| g.text().contains("fn main")),
        "首帧应生成代码块 galley"
    );
    let _ = frame_texts(&ctx, &mut v, rect);
    let second = v
        .source_paints
        .get(&BlockId(1))
        .expect("缓存应保留")
        .clone();
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "无文本/宽度/主题变化时应命中 SourcePaint 缓存"
    );

    run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("x".to_owned())]);
    let _ = frame_texts(&ctx, &mut v, rect);
    let edited = v
        .source_paints
        .get(&BlockId(1))
        .expect("编辑后应重建缓存")
        .clone();
    assert!(
        !std::sync::Arc::ptr_eq(&second, &edited),
        "文本变化后应重建 SourcePaint"
    );
    assert!(
        edited
            .galley
            .as_ref()
            .is_some_and(|g| g.text().starts_with('x')),
        "新缓存应反映最新源码文本"
    );
    assert!(
        v.code_highlight_pending.is_empty(),
        "8KB 以内代码块编辑应立即高亮、不进入防抖"
    );
}

#[test]
fn source_paint_cache_is_pruned_when_block_scrolls_offscreen() {
    let mut blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: "fn main() {}\n".to_owned(),
    }];
    for i in 2..=300u64 {
        blocks.push(para(i, "line"));
    }
    let mut v = view(blocks);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    assert!(v.source_paints.contains_key(&BlockId(1)));
    let total = v.layout_cache.total_height();
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(300),
            offset: 0,
        }),
        selection: None,
    });
    let palette = RenderPalette::from_render_style(&v.render_style);
    let reveal = v.reveal_state();
    let active = v.source_block_id();
    v.refresh_layout(
        &ctx,
        Viewport {
            scroll_y: total - 400.0,
            height: 400.0,
            width: 500.0,
        },
        active,
        palette,
        reveal,
    );
    assert!(
        !v.source_paints.contains_key(&BlockId(1)),
        "离屏源码块应释放 SourcePaint 缓存"
    );
    assert!(!v.code_highlight_pending.contains_key(&BlockId(1)));
}

#[test]
fn large_code_block_highlight_debounces_only_while_editing() {
    let mut code = String::new();
    for i in 0..600 {
        code.push_str(&format!("let value_{i} = {i};\n"));
    }
    assert!(code.len() > 8 * 1024, "测试块应超过即时高亮阈值");
    let mut v = view(vec![Block {
        id: BlockId(1),
        kind: BlockKind::CodeBlock {
            lang: Some("rust".to_owned()),
        },
        text: code,
    }]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    assert!(
        v.code_highlight_pending.is_empty(),
        "首次打开/未编辑不应处于防抖"
    );

    run_editor_frame(&ctx, &mut v, rect, vec![egui::Event::Text("x".to_owned())]);
    assert!(
        v.code_highlight_pending.contains_key(&BlockId(1)),
        "大代码块编辑中应进入高亮防抖"
    );
    let deferred = v
        .source_paints
        .get(&BlockId(1))
        .expect("防抖期间仍应有纯文本布局缓存")
        .clone();
    assert!(
        deferred
            .galley
            .as_ref()
            .is_some_and(|g| g.text().starts_with('x')),
        "防抖只延迟高亮，文本必须立即更新"
    );

    std::thread::sleep(std::time::Duration::from_millis(60));
    let _ = frame_texts(&ctx, &mut v, rect);
    assert!(
        !v.code_highlight_pending.contains_key(&BlockId(1)),
        "deadline 到期后应清除防抖状态"
    );
    let highlighted = v.source_paints.get(&BlockId(1)).expect("缓存存在");
    assert!(
        !std::sync::Arc::ptr_eq(&deferred, highlighted),
        "deadline 到期后应重建带语法高亮的 SourcePaint"
    );
}

#[test]
fn reveal_state_cache_avoids_recompute_until_key_changes() {
    let mut v = view(vec![para(1, "**bold** text"), para(2, "**two**")]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 4,
        }),
        selection: None,
    });
    v.reveal_compute_count = 0;
    let first = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 1);
    let second = v.reveal_state();
    assert_eq!(second, first);
    assert_eq!(
        v.reveal_compute_count, 1,
        "光标/文本/块不变时不应重复 parse_inline"
    );

    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 10,
        }),
        selection: None,
    });
    let _ = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 2, "光标 offset 变化应重算");
    let _ = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 2);

    let len = v.document().blocks[0].text.chars().count();
    v.apply_batch(vec![Command::InsertText {
        at: Cursor {
            block: BlockId(1),
            offset: len,
        },
        text: "!".to_owned(),
    }])
    .unwrap();
    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 10,
        }),
        selection: None,
    });
    let _ = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 3, "文本变化应使缓存失效");

    v.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 2,
        }),
        selection: None,
    });
    let _ = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 4, "切换块应重算");
    let _ = v.reveal_state();
    assert_eq!(v.reveal_compute_count, 4);
}

#[test]
fn image_background_decode_loading_ready_cache_hit_and_mtime_invalidation() {
    use super::image::{ImageCache, ImageState, ensure_image_state};

    let dir = temp_image_dir("async");
    let path = dir.join("attachments/a.png");
    ::image::RgbaImage::from_pixel(20, 10, ::image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let ctx = egui::Context::default();
    let mut cache = ImageCache::new();

    // 首次 ensure：立即返回 Loading（主线程不做同步解码），后台队列只投递一次。
    let state = ensure_image_state(&mut cache, Some(&dir), "attachments/a.png", &ctx);
    assert!(
        matches!(state, ImageState::Loading),
        "首次加载应返回 Loading 占位而不是阻塞解码"
    );
    assert_eq!(cache.dispatched_jobs, 1);

    let mut ready = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        if cache.poll_results(&ctx) {
            ready = true;
            break;
        }
    }
    assert!(ready, "后台线程应完成解码并回传结果");
    assert!(matches!(
        cache.get("attachments/a.png"),
        Some(ImageState::Ready { .. })
    ));
    assert_eq!(cache.dispatched_jobs, 1);

    // (path, mtime, len) 未变化 → 命中 Ready，不重复投递。
    let state = ensure_image_state(&mut cache, Some(&dir), "attachments/a.png", &ctx);
    assert!(matches!(state, ImageState::Ready { .. }));
    assert_eq!(cache.dispatched_jobs, 1, "缓存命中不应重复解码");

    // 改写不同尺寸/内容 → mtime/len 变化，缓存失效并重新进入 Loading。
    ::image::RgbaImage::from_pixel(30, 20, ::image::Rgba([0, 255, 0, 255]))
        .save(&path)
        .unwrap();
    let state = ensure_image_state(&mut cache, Some(&dir), "attachments/a.png", &ctx);
    assert!(
        matches!(state, ImageState::Loading),
        "文件变化后应失效旧缓存并重新加载"
    );
    assert_eq!(cache.dispatched_jobs, 2);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        if cache.poll_results(&ctx) {
            break;
        }
    }
    match cache.get("attachments/a.png") {
        Some(ImageState::Ready { size, .. }) => {
            assert_eq!(*size, vec2(30.0, 20.0), "应使用重写后的新图片尺寸");
        }
        _ => panic!("改写后的图片应完成解码"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn link_and_tag_targets_detect_markdown_source_ranges() {
    use super::hit_test::{link_target_at, tag_at};
    let block = para(1, "[link](https://example.com/a_(b)) and #rust");
    let chars: Vec<char> = block.text.chars().collect();
    let link_pos = chars
        .windows(4)
        .position(|w| w == ['l', 'i', 'n', 'k'])
        .unwrap();
    assert_eq!(
        link_target_at(&block, link_pos + 1).as_deref(),
        Some("https://example.com/a_(b)")
    );
    let tag_pos = chars
        .windows(5)
        .position(|w| w == ['#', 'r', 'u', 's', 't'])
        .unwrap();
    assert_eq!(tag_at(&block, tag_pos + 2).as_deref(), Some("rust"));

    let auto = para(2, "see <https://example.com/x> end");
    assert_eq!(
        link_target_at(&auto, 10).as_deref(),
        Some("https://example.com/x")
    );
    assert!(link_target_at(&para(3, "plain text"), 2).is_none());
    assert!(tag_at(&para(4, "# 标题"), 1).is_none());
}

#[test]
fn ctrl_click_standard_link_and_tag_emit_editor_requests() {
    let mut v = view(vec![
        para(1, "[link](https://example.com) "),
        para(2, "#rust"),
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);
    let click = |ctx: &egui::Context, v: &mut EditorView, pos: egui::Pos2| {
        for pressed in [true, false] {
            let out = ctx.run_pass(
                egui::RawInput {
                    time: Some(if pressed { 0.0 } else { 0.05 }),
                    screen_rect: Some(rect),
                    focused: true,
                    events: vec![
                        egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::COMMAND,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    ctx.root_ui(|ui| {
                        let _ = v.show(ui);
                    });
                },
            );
            out.drop_without_applying_deltas();
        }
    };
    // 第一个块链接文本从文本列左缘开始；点击 “link” 区域。
    click(&ctx, &mut v, pos2(40.0, 10.0));
    assert_eq!(
        v.take_link_request().as_deref(),
        Some("https://example.com"),
        "Ctrl/Cmd+Click 标准链接应产生 link_request"
    );
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    click(&ctx, &mut v, pos2(40.0, top2 + 10.0));
    assert_eq!(
        v.take_tag_request().as_deref(),
        Some("rust"),
        "Ctrl/Cmd+Click #标签应产生 tag_request"
    );
}

#[test]
fn ctrl_click_same_frame_press_release_still_emits_link_and_tag_requests() {
    let mut v = view(vec![
        para(1, "[link](https://example.com) "),
        para(2, "#rust"),
    ]);
    let ctx = egui::Context::default();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let _ = frame_texts(&ctx, &mut v, rect);

    // 同一帧内同时投递按下与松开（真实快速点击/输入采样可能合并），并保持 Ctrl/Cmd 按下。
    let click_same_frame = |ctx: &egui::Context, v: &mut EditorView, pos: egui::Pos2| {
        let out = ctx.run_pass(
            egui::RawInput {
                time: Some(0.0),
                screen_rect: Some(rect),
                focused: true,
                events: vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    let _ = v.show(ui);
                });
            },
        );
        out.drop_without_applying_deltas();
    };
    click_same_frame(&ctx, &mut v, pos2(40.0, 10.0));
    assert_eq!(
        v.take_link_request().as_deref(),
        Some("https://example.com"),
        "同帧 press+release 的 Ctrl/Cmd+Click 链接仍应产生请求"
    );
    let top2 = v.layout_cache.block_top(BlockId(2)).unwrap();
    click_same_frame(&ctx, &mut v, pos2(40.0, top2 + 10.0));
    assert_eq!(
        v.take_tag_request().as_deref(),
        Some("rust"),
        "同帧 press+release 的 Ctrl/Cmd+Click 标签仍应产生请求"
    );
}
