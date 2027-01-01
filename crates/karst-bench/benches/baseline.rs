//! Karst 性能基线基准（无外部依赖；`cargo bench -p karst-bench` 或 `-- --quick`）。
//!
//! 覆盖 11 个基线场景：10k 块文档打开 + 首次布局、文档切换（LRU 缓存命中 + 渲染帧）、
//! 大段 Markdown 粘贴、SQLite 索引重建与搜索、UI 启动（init + 首帧）、长文档滚动重排；
//! 以及 5 个针对性场景：侧栏 1000 笔记/1000 标签、10k 行代码块重绘、4K PNG 首帧、
//! 1000 篇正文标签提取、长块 RevealState 计算。输出中位数/最小值，便于跨版本对比。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Event, Pos2, RawInput, Rect, Vec2};
use karst_core::{
    Block, BlockId, BlockKind, Cursor, Document, EditorSelectionSnapshot, Frontmatter, NoteId,
    NoteSummary, ParsedNote, SessionState, fnv1a64, parse_rfc3339_utc,
};
use karst_editor::{BlockIdAllocator, Style, parse_fragment};
use karst_editor_egui::render::RevealState;
use karst_editor_egui::{EditorView, WindowHost};
use karst_index::IndexDb;
use karst_ui::backend::{Annotations, Backend, BackendEvent, Intent, NoteStore, UiError, Waker};
use karst_ui::{AiControl, ClipperControl, init, render};
use karst_vault::Vault;

fn fmt_duration(d: Duration) -> String {
    let us = d.as_secs_f64() * 1_000_000.0;
    if us >= 1_000.0 {
        format!("{:.2} ms", us / 1_000.0)
    } else {
        format!("{:.1} µs", us)
    }
}

fn report(label: &str, times: &mut [Duration]) {
    if times.is_empty() {
        return;
    }
    times.sort();
    let median = times[times.len() / 2];
    let min = times[0];
    let max = times[times.len() - 1];
    println!(
        "  {label:<40} median {:<10} min {:<10} max {:<10} (n={})",
        fmt_duration(median),
        fmt_duration(min),
        fmt_duration(max),
        times.len()
    );
}

fn measure<F: FnMut()>(iterations: usize, mut f: F) -> Vec<Duration> {
    let mut times = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let started = Instant::now();
        f();
        times.push(started.elapsed());
    }
    times
}

/// 生成确定性的 Markdown：大约 `blocks` 个块，混合标题、段落、列表项、引用与行内标记。
fn markdown_with_blocks(blocks: usize, seed: usize) -> String {
    let mut out = String::with_capacity(blocks * 96);
    for i in 0..blocks {
        if i > 0 {
            out.push_str("\n\n");
        }
        let n = seed * 1_000_003 + i;
        match i % 11 {
            0 => out.push_str(&format!("## Section {n}")),
            1..=3 => out.push_str(&format!(
                "Paragraph {n} with **bold {n}** and `code_{n}` plus lorem ipsum dolor sit amet."
            )),
            4 => out.push_str(&format!("- item {n} alpha beta gamma delta")),
            5 => out.push_str(&format!(
                "{}. ordered item {n} with a little more text so it wraps across lines",
                i + 1
            )),
            10 => out.push_str(&format!("> quote {n} with some quoted text")),
            _ => out.push_str(&format!(
                "Another paragraph {n} discussing markdown rendering and layout performance."
            )),
        }
    }
    out.push('\n');
    out
}

fn assign_block_ids(blocks: Vec<Block>, next: &mut u64) -> Document {
    let blocks = blocks
        .into_iter()
        .map(|block| {
            let id = BlockId(*next);
            *next += 1;
            Block { id, ..block }
        })
        .collect();
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))
}

fn make_view(markdown: &str) -> (EditorView, usize) {
    let blocks = parse_fragment(markdown);
    let count = blocks.len();
    let mut next = 1u64;
    let document = assign_block_ids(blocks, &mut next);
    let view = EditorView::new(document, BlockIdAllocator::new(next), Style::default());
    (view, count)
}

fn editor_frame(ctx: &egui::Context, view: &mut EditorView, events: Vec<Event>) {
    let out = ctx.run_pass(
        RawInput {
            events,
            screen_rect: Some(screen()),
            focused: true,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = view.show(ui);
            });
        },
    );
    out.drop_without_applying_deltas();
}

fn bench_open_and_layout(quick: bool) {
    println!("\n[1] 10k 块文档打开 + 首次布局");
    let blocks = 10_000usize;
    let markdown = markdown_with_blocks(blocks, 1);
    let parsed_block_count = parse_fragment(&markdown).len();
    println!(
        "  markdown={} bytes, parsed blocks={parsed_block_count}",
        markdown.len()
    );

    let ctx = egui::Context::default();
    // 预热 egui 字体/上下文，避免把首次字体加载计入布局。
    editor_frame(&ctx, &mut make_view("warmup\n").0, Vec::new());

    let iterations = if quick { 2 } else { 5 };
    let mut parse_times = measure(iterations, || {
        let blocks = parse_fragment(&markdown);
        std::hint::black_box(blocks);
    });
    report("parse_fragment (body parse)", &mut parse_times);

    let mut open_times = measure(iterations, || {
        let (mut view, _) = make_view(&markdown);
        editor_frame(&ctx, &mut view, Vec::new());
    });
    report("open + first frame (parse+view+layout)", &mut open_times);
}

fn bench_document_switch(quick: bool) {
    println!("\n[2] 文档切换（LRU 缓存命中 + 渲染帧，4 篇文档）");
    let doc_blocks = if quick { 400 } else { 2_000 };
    let doc_count = 4usize;
    let mut docs: Vec<(PathBuf, Document, BlockIdAllocator)> = Vec::new();
    let mut summaries = Vec::new();
    for i in 0..doc_count {
        let markdown = markdown_with_blocks(doc_blocks, 100 + i);
        let blocks = parse_fragment(&markdown);
        let mut next = 1u64;
        let document = assign_block_ids(blocks, &mut next);
        let path = PathBuf::from(format!("/bench/notes/doc-{i}.md"));
        summaries.push(NoteSummary {
            id: document.meta.id.clone(),
            title: format!("Bench {i}"),
            path: path.clone(),
            updated: parse_rfc3339_utc("2026-12-19T15:00:00Z").expect("time"),
            tags: Vec::new(),
            notebook: None,
        });
        docs.push((path, document, BlockIdAllocator::new(next)));
    }
    let paths: Vec<PathBuf> = docs.iter().map(|(p, _, _)| p.clone()).collect();
    let session = SessionState {
        active_note_path: Some(paths[0].clone()),
        ..SessionState::default()
    };
    let backend: Arc<dyn Backend> = Arc::new(BenchBackend::new(docs, summaries, session));
    let host: Arc<dyn WindowHost> = Arc::new(BenchHost);
    let mut state = init(&backend, host);
    let ctx = egui::Context::default();
    let input = RawInput {
        screen_rect: Some(screen()),
        focused: true,
        ..Default::default()
    };

    // 预热：先让 4 篇文档都进入 LRU 缓存（容量 4），再交替切换。
    for path in &paths[1..] {
        state.switch_note(&backend, path.clone()).expect("switch");
    }
    state
        .switch_note(&backend, paths[0].clone())
        .expect("switch back");
    for _ in 0..2 {
        let out = ctx.run_pass(input.clone(), |ctx| {
            render(ctx, &backend, &mut state);
        });
        out.drop_without_applying_deltas();
    }

    let iterations = if quick { 20 } else { 100 };
    let mut switch_times = Vec::new();
    let mut frame_times = Vec::new();
    for i in 0..iterations {
        let target = paths[i % 2].clone();
        let t0 = Instant::now();
        state.switch_note(&backend, target).expect("switch");
        switch_times.push(t0.elapsed());
        let t1 = Instant::now();
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| {
                render(ctx, &backend, &mut state);
            },
        );
        out.drop_without_applying_deltas();
        frame_times.push(t1.elapsed());
    }
    report("switch_note (LRU hit)", &mut switch_times);
    report("render frame after switch", &mut frame_times);
}

#[derive(Default)]
struct BenchBackend {
    docs: Mutex<HashMap<PathBuf, (Document, BlockIdAllocator)>>,
    summaries: Mutex<Vec<NoteSummary>>,
    session: Mutex<Option<SessionState>>,
    events: Mutex<Vec<BackendEvent>>,
}

impl BenchBackend {
    fn new(
        docs: Vec<(PathBuf, Document, BlockIdAllocator)>,
        summaries: Vec<NoteSummary>,
        session: SessionState,
    ) -> Self {
        Self {
            docs: Mutex::new(docs.into_iter().map(|(p, d, a)| (p, (d, a))).collect()),
            summaries: Mutex::new(summaries),
            session: Mutex::new(Some(session)),
            events: Mutex::new(Vec::new()),
        }
    }
}

impl NoteStore for BenchBackend {}
impl Annotations for BenchBackend {}
impl ClipperControl for BenchBackend {}
impl AiControl for BenchBackend {}

impl Backend for BenchBackend {
    fn open_note(&self, path: &Path) -> Result<(Document, BlockIdAllocator), UiError> {
        self.docs
            .lock()
            .expect("bench docs")
            .get(path)
            .cloned()
            .ok_or_else(|| UiError::new(format!("缺少 bench 文档：{}", path.display())))
    }
    fn first_or_create_note_path(&self) -> Result<PathBuf, UiError> {
        Ok(self
            .summaries
            .lock()
            .expect("bench summaries")
            .first()
            .map(|s| s.path.clone())
            .unwrap_or_default())
    }
    fn list_notes(&self) -> Result<Vec<NoteSummary>, UiError> {
        Ok(self.summaries.lock().expect("bench summaries").clone())
    }
    fn load_session(&self, _window_id: &str) -> Result<Option<SessionState>, UiError> {
        Ok(self.session.lock().expect("bench session").clone())
    }
    fn save_session(&self, _window_id: &str, _state: &SessionState) -> Result<(), UiError> {
        Ok(())
    }
    fn record_applied(
        &self,
        _note_id: &NoteId,
        _batch: &[karst_core::Command],
        _next_block_id: Option<u64>,
    ) -> Result<(), UiError> {
        Ok(())
    }
    fn save_note_now(
        &self,
        _note_id: &NoteId,
        _path: &Path,
        _fm: &Frontmatter,
        _blocks: &[Block],
    ) -> Result<(), UiError> {
        Ok(())
    }
    fn discard_unsaved(&self, _note_id: &NoteId) -> Result<(), UiError> {
        Ok(())
    }
    fn submit(&self, intent: Intent) {
        match intent {
            Intent::OpenNote { path, request_id } => {
                let result = self.open_note(&path);
                self.events
                    .lock()
                    .expect("bench events")
                    .push(BackendEvent::NoteLoaded {
                        request_id,
                        path,
                        result,
                    });
            }
            Intent::OpenInitialNote { request_id } => {
                let path = self.first_or_create_note_path().unwrap_or_default();
                let result = self.open_note(&path);
                self.events
                    .lock()
                    .expect("bench events")
                    .push(BackendEvent::NoteLoaded {
                        request_id,
                        path,
                        result,
                    });
            }
            Intent::RefreshNoteList => {
                let notes = self.list_notes().unwrap_or_default();
                self.events
                    .lock()
                    .expect("bench events")
                    .push(BackendEvent::NoteList(notes));
            }
            Intent::Search { request_id, .. } => {
                self.events
                    .lock()
                    .expect("bench events")
                    .push(BackendEvent::SearchResults {
                        request_id,
                        result: Ok(Vec::new()),
                    });
            }
            Intent::RequestAiProposal { .. } => {}
        }
    }
    fn set_waker(&self, _waker: Waker) {}
    fn poll_events(&self) -> Vec<BackendEvent> {
        std::mem::take(&mut self.events.lock().expect("bench events"))
    }
}

struct BenchHost;

impl WindowHost for BenchHost {
    fn set_ime_allowed(&self, _allowed: bool) {}
    fn set_ime_cursor_area(&self, _pos: Pos2, _size: Vec2) {}
    fn window_size(&self) -> (f32, f32) {
        (1200.0, 900.0)
    }
    fn open_url(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }
}

fn bench_large_paste(quick: bool) {
    println!("\n[3] 大段 Markdown 粘贴（解析成块 + 单批次写入 + 重排）");
    let paste_blocks = if quick { 200 } else { 1_000 };
    let pasted = markdown_with_blocks(paste_blocks, 7);
    let ctx = egui::Context::default();
    // 预热上下文。
    let mut warm = make_view("warmup\n").0;
    editor_frame(&ctx, &mut warm, Vec::new());

    let iterations = if quick { 3 } else { 10 };
    let mut times = measure(iterations, || {
        let (mut view, _) = make_view("");
        // 第一帧获取焦点；第二帧递交 Paste 事件（与真实的 Ctrl/Cmd+V 路径一致）。
        editor_frame(&ctx, &mut view, Vec::new());
        editor_frame(&ctx, &mut view, vec![Event::Paste(pasted.clone())]);
        assert!(
            view.document().blocks.len() > 1,
            "粘贴后应形成多个块（block count={}）",
            view.document().blocks.len()
        );
    });
    report("paste + layout (whole frame)", &mut times);
    println!(
        "  pasted markdown={} bytes, blocks≈{}",
        pasted.len(),
        paste_blocks
    );
}

fn bench_index(quick: bool) {
    println!("\n[4] 索引重建与搜索");
    let note_count = if quick { 40 } else { 200 };
    let blocks_per_note = 50usize;
    let mut items: Vec<(NoteId, PathBuf, ParsedNote, u64)> = Vec::with_capacity(note_count);
    let timestamp = parse_rfc3339_utc("2026-12-19T15:00:00Z").expect("time");
    for i in 0..note_count {
        let markdown = markdown_with_blocks(blocks_per_note, 300 + i);
        let parsed_blocks = parse_fragment(&markdown);
        let note_id = NoteId::parse(&format!("{:032x}", i + 1)).expect("note id");
        let blocks = parsed_blocks
            .into_iter()
            .enumerate()
            .map(|(j, block)| Block {
                id: BlockId((i as u64) * 10_000 + (j as u64) + 1),
                kind: block.kind,
                text: block.text,
            })
            .collect();
        let parsed = ParsedNote {
            frontmatter: Frontmatter {
                id: note_id.clone(),
                title: format!("Bench note {i}"),
                created: timestamp,
                updated: timestamp,
                tags: Vec::new(),
                source_url: None,
                extra: Default::default(),
            },
            blocks,
        };
        let path = PathBuf::from(format!("/bench/notes/{note_id}.md"));
        items.push((note_id, path, parsed, fnv1a64(markdown.as_bytes())));
    }

    let dir = std::env::temp_dir().join(format!("karst-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db_path = dir.join("index.db");
    let rebuild_iters = if quick { 1 } else { 3 };
    let mut rebuild_times = Vec::new();
    for _ in 0..rebuild_iters {
        let _ = std::fs::remove_file(&db_path);
        let mut index = IndexDb::open(&db_path).expect("open index");
        let started = Instant::now();
        let report = index
            .rebuild_from_parsed(items.clone())
            .expect("rebuild index");
        rebuild_times.push(started.elapsed());
        assert_eq!(report.indexed, note_count);
    }
    report("rebuild_from_parsed (notes)", &mut rebuild_times);

    let index = IndexDb::open(&db_path).expect("open index");
    let query_iters = if quick { 10 } else { 50 };
    let mut long_times = measure(query_iters, || {
        let hits = index.search("performance", 50).expect("search");
        std::hint::black_box(hits);
    });
    report("search 3+ chars (FTS/trigram)", &mut long_times);
    let mut short_times = measure(query_iters, || {
        let hits = index.search("pa", 50).expect("search");
        std::hint::black_box(hits);
    });
    report("search <3 chars (LIKE fallback)", &mut short_times);

    let _ = std::fs::remove_dir_all(&dir);
}

fn bench_startup(quick: bool) {
    println!("\n[5] 启动（UI init + 首帧）");
    let doc_blocks = if quick { 800 } else { 3_000 };
    let markdown = markdown_with_blocks(doc_blocks, 500);
    let blocks = parse_fragment(&markdown);
    let mut next = 1u64;
    let document = assign_block_ids(blocks, &mut next);
    let path = PathBuf::from("/bench/notes/startup.md");
    let summary = NoteSummary {
        id: document.meta.id.clone(),
        title: "Startup Bench".to_owned(),
        path: path.clone(),
        updated: parse_rfc3339_utc("2026-12-19T15:00:00Z").expect("time"),
        tags: Vec::new(),
        notebook: None,
    };
    let session = SessionState {
        active_note_path: Some(path.clone()),
        ..SessionState::default()
    };
    let backend: Arc<dyn Backend> = Arc::new(BenchBackend::new(
        vec![(path, document, BlockIdAllocator::new(next))],
        vec![summary],
        session,
    ));
    let host: Arc<dyn WindowHost> = Arc::new(BenchHost);
    let ctx = egui::Context::default();
    // 预热字体/上下文，避免把首次字体加载计入启动首帧。
    {
        let mut warm = init(&backend, host.clone());
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut warm),
        );
        out.drop_without_applying_deltas();
    }

    let iterations = if quick { 3 } else { 10 };
    let mut init_times = measure(iterations, || {
        let state = init(&backend, host.clone());
        std::hint::black_box(state);
    });
    report("ui init (session+open+list)", &mut init_times);

    let mut first_frame_times = measure(iterations, || {
        let mut state = init(&backend, host.clone());
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
        std::hint::black_box(state);
    });
    report("ui init + first render frame", &mut first_frame_times);
}

fn bench_scroll_reflow(quick: bool) {
    println!("\n[6] 长文档滚动重排（滚轮进入新视口后的布局+绘制帧）");
    let blocks = if quick { 1_500 } else { 5_000 };
    let markdown = markdown_with_blocks(blocks, 700);
    let ctx = egui::Context::default();
    // 预热字体/上下文。
    editor_frame(&ctx, &mut make_view("warmup\n").0, Vec::new());

    let (mut view, parsed) = make_view(&markdown);
    editor_frame(&ctx, &mut view, Vec::new());
    let iterations = if quick { 8 } else { 30 };
    let step = if quick { 240.0 } else { 360.0 };
    let center = screen().center();
    let mut frame_times = Vec::new();
    let mut scroll_moved = false;
    for _ in 0..iterations {
        let before = view.scroll_y();
        let started = Instant::now();
        editor_frame(
            &ctx,
            &mut view,
            vec![
                Event::PointerMoved(center),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -step),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        frame_times.push(started.elapsed());
        if view.scroll_y() > before {
            scroll_moved = true;
        }
    }
    report("scroll wheel + layout/redraw", &mut frame_times);
    println!(
        "  blocks={parsed}, scroll_y={:.1}, moved={scroll_moved}",
        view.scroll_y()
    );
    assert!(scroll_moved, "滚动基准应实际改变滚动位置");
}

fn bench_sidebar_1000_notes_1000_tags(quick: bool) {
    println!("\n[7] 侧栏 1000 篇笔记 + 1000 个唯一标签（首帧/缓存帧）");
    let note_count = if quick { 200 } else { 1_000 };
    let active_path = PathBuf::from("/bench/notes/sidebar-active.md");
    let blocks = parse_fragment("sidebar bench active note\n");
    let mut next = 1u64;
    let document = assign_block_ids(blocks, &mut next);
    let summaries: Vec<NoteSummary> = (0..note_count)
        .map(|i| NoteSummary {
            id: if i == 0 {
                document.meta.id.clone()
            } else {
                NoteId::parse(&format!("{:032x}", i + 1)).expect("id")
            },
            title: format!("侧栏笔记 {i:04}"),
            path: if i == 0 {
                active_path.clone()
            } else {
                PathBuf::from(format!("/bench/notes/sidebar-{i:04}.md"))
            },
            updated: parse_rfc3339_utc("2026-12-19T15:00:00Z").expect("time"),
            tags: vec![format!("tag-{i:04}")],
            notebook: Some("工作".to_owned()),
        })
        .collect();
    let session = SessionState {
        active_note_path: Some(active_path.clone()),
        ..SessionState::default()
    };
    let backend: Arc<dyn Backend> = Arc::new(BenchBackend::new(
        vec![(active_path, document, BlockIdAllocator::new(next))],
        summaries,
        session,
    ));
    let host: Arc<dyn WindowHost> = Arc::new(BenchHost);
    let ctx = egui::Context::default();
    // 预热字体/上下文。
    {
        let mut warm = init(&backend, host.clone());
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut warm),
        );
        out.drop_without_applying_deltas();
    }

    let first_iters = if quick { 2 } else { 5 };
    let mut first_times = measure(first_iters, || {
        let mut state = init(&backend, host.clone());
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
        std::hint::black_box(state);
    });
    report("sidebar first frame (cache miss)", &mut first_times);

    let mut state = init(&backend, host.clone());
    let out = ctx.run_pass(
        RawInput {
            screen_rect: Some(screen()),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    let steady_iters = if quick { 10 } else { 50 };
    let mut steady_times = measure(steady_iters, || {
        let out = ctx.run_pass(
            RawInput {
                screen_rect: Some(screen()),
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    });
    report("sidebar steady frame (cache hit)", &mut steady_times);
    println!("  notes={note_count}, unique_tags={note_count}");
}

fn bench_long_code_block_redraw(quick: bool) {
    println!("\n[8] 10k 行代码块重绘（非活动源码块每帧绘制）");
    let lines = if quick { 2_000 } else { 10_000 };
    let mut code = String::with_capacity(lines * 32);
    for i in 0..lines {
        code.push_str(&format!("    let value_{i} = {i}; // comment\n"));
    }
    let markdown = format!("intro paragraph\n\n```rust\n{code}```\n");
    let ctx = egui::Context::default();
    editor_frame(&ctx, &mut make_view("warmup\n").0, Vec::new());
    let (mut view, parsed) = make_view(&markdown);
    editor_frame(&ctx, &mut view, Vec::new());
    let iterations = if quick { 5 } else { 20 };
    let mut frame_times = measure(iterations, || {
        editor_frame(&ctx, &mut view, Vec::new());
    });
    report("long code block redraw frame", &mut frame_times);
    println!(
        "  code_lines={lines}, blocks={parsed}, code_bytes={}",
        code.len()
    );
}

fn bench_large_image_decode(quick: bool) {
    println!("\n[9] 4K PNG 打开笔记到首帧");
    let (width, height) = if quick {
        (1920u32, 1080u32)
    } else {
        (3840u32, 2160u32)
    };
    let dir = std::env::temp_dir().join(format!("karst-bench-image-{}", std::process::id()));
    let attachments = dir.join("attachments");
    std::fs::create_dir_all(&attachments).expect("create image dir");
    let path = attachments.join("large.png");
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([40, 120, 200, 255]));
    image.save(&path).expect("write 4K png");
    let markdown = "![4k](attachments/large.png)\n";
    let ctx = egui::Context::default();
    editor_frame(&ctx, &mut make_view("warmup\n").0, Vec::new());
    let iterations = if quick { 2 } else { 5 };
    let mut times = measure(iterations, || {
        let (mut view, _) = make_view(markdown);
        view.set_attachment_root(Some(dir.clone()));
        editor_frame(&ctx, &mut view, Vec::new());
    });
    report("open note + first frame (4K PNG)", &mut times);
    println!(
        "  image={width}x{height}, bytes={}",
        std::fs::metadata(&path).map_or(0, |m| m.len())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn bench_list_notes_tags_extraction(quick: bool) {
    println!("\n[10] 1000 篇带正文标签的 .md → list_notes 一次");
    let count = if quick { 100 } else { 1_000 };
    let dir = std::env::temp_dir().join(format!("karst-bench-vault-{}", std::process::id()));
    let vault = Vault::open(dir.clone()).expect("open bench vault");
    for i in 0..count {
        let id = NoteId::parse(&format!("{:032x}", i + 1)).expect("id");
        let fm = Frontmatter {
            id: id.clone(),
            title: format!("标签笔记 {i:04}"),
            created: parse_rfc3339_utc("2026-12-19T14:00:00Z").expect("time"),
            updated: parse_rfc3339_utc("2026-12-19T15:00:00Z").expect("time"),
            tags: Vec::new(),
            source_url: None,
            extra: Default::default(),
        };
        let body = format!("正文 #tag{i:04} #shared 与 ==高亮== 和 `#code`\n");
        let blocks = parse_fragment(&body);
        let text = karst_markdown::serialize_markdown(&fm, &blocks).expect("serialize");
        std::fs::write(vault.note_path(&id), text).expect("write note");
    }
    let started = Instant::now();
    let cold = vault.list_notes().expect("list_notes cold");
    let cold_time = started.elapsed();
    assert_eq!(cold.len(), count);
    let mut warm_times = {
        let iterations = if quick { 3 } else { 10 };
        measure(iterations, || {
            let notes = vault.list_notes().expect("list_notes warm");
            std::hint::black_box(notes);
        })
    };
    report("list_notes cold (first call)", &mut [cold_time]);
    report("list_notes warm (repeat)", &mut warm_times);
    println!("  notes={count}, sample_tags={:?}", cold[0].tags);
    let _ = std::fs::remove_dir_all(&dir);
}

fn bench_reveal_state_compute(quick: bool) {
    println!("\n[11] 长块 RevealState::compute（4 个光标位置）");
    let target_chars = if quick { 10_000 } else { 50_000 };
    let mut text = String::with_capacity(target_chars + 32);
    while text.chars().count() < target_chars {
        text.push_str("**bold** word `code` ==hit== ");
    }
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text,
    };
    let len = block.text.chars().count();
    let offsets = [0, len / 4, len / 2, len.saturating_sub(1)];
    let iterations = if quick { 5 } else { 20 };
    let mut times = measure(iterations, || {
        for offset in offsets {
            let reveal = RevealState::compute(&block, offset);
            std::hint::black_box(reveal);
        }
    });
    report("reveal_state::compute x4 offsets", &mut times);

    // 缓存命中路径：EditorView::reveal_state 在文本/光标/块不变时的每帧成本。
    let (mut view, _) = make_view(&block.text);
    let ctx = egui::Context::default();
    view.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: len / 2,
        }),
        selection: None,
    });
    editor_frame(&ctx, &mut view, Vec::new());
    editor_frame(&ctx, &mut view, Vec::new());
    let cache_iterations = if quick { 200 } else { 5_000 };
    let mut cache_times = measure(cache_iterations, || {
        let reveal = view.reveal_state();
        std::hint::black_box(reveal);
    });
    report("EditorView::reveal_state cache hit", &mut cache_times);
    println!("  chars={len}, offsets={offsets:?}");
}

fn main() {
    let quick = std::env::args().any(|arg| arg == "--quick");
    println!(
        "Karst baseline benchmark ({} profile{})",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "bench"
        },
        if quick { ", quick mode" } else { "" }
    );
    bench_open_and_layout(quick);
    bench_document_switch(quick);
    bench_large_paste(quick);
    bench_index(quick);
    bench_startup(quick);
    bench_scroll_reflow(quick);
    bench_sidebar_1000_notes_1000_tags(quick);
    bench_long_code_block_redraw(quick);
    bench_large_image_decode(quick);
    bench_list_notes_tags_extraction(quick);
    bench_reveal_state_compute(quick);
    println!("\n完成。数值受机器/后台负载影响；对比时请在同一环境用同一模式运行。");
}
