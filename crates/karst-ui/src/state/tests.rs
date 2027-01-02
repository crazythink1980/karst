use super::*;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{Key, Modifiers, Pos2, Vec2};
use karst_core::{
    AiProposal, AiSource, Block, BlockId, BlockKind, Command, Cursor, DiffHunk, DiffOp, Document,
    Frontmatter, NoteId, NoteSummary, ProposalId, SearchHit, SessionState, now_utc, serde_json,
};
use karst_editor::BlockIdAllocator;
use karst_editor_egui::{EditorViewOutput, WindowHost};

use crate::backend::{
    AiConfigView, AiControl, AiMode, Backend, BackendEvent, ChangeKind, ClipperControl,
    ClipperStatus, Intent, UiError,
};
use crate::design::{self};

type OpenFn = Box<dyn Fn(&Path) -> Result<(Document, BlockIdAllocator), UiError> + Send + Sync>;
type FirstFn = Box<dyn Fn() -> Result<PathBuf, UiError> + Send + Sync>;

#[derive(Default)]
struct MockInner {
    session: Option<SessionState>,
    saved_session: Option<SessionState>,
    saved_note: Option<(NoteId, Frontmatter, Vec<Block>)>,
    saved_path: Option<PathBuf>,
    journal: Vec<(NoteId, Vec<Command>)>,
    discarded: Vec<NoteId>,
    note_list: Vec<NoteSummary>,
    calls: Vec<&'static str>,
    open: Option<OpenFn>,
    first: Option<FirstFn>,
    save_note_error: Option<UiError>,
    save_session_error: Option<UiError>,
    journal_error: Option<UiError>,
    events: Vec<BackendEvent>,
    defer_open: bool,
    vault_root: Option<PathBuf>,
    stored_attachments: Vec<(Vec<u8>, String)>,
    orphan_attachments: Vec<PathBuf>,
    deleted_attachments: Vec<PathBuf>,
    create_result: Option<(NoteId, PathBuf)>,
    deleted_note_ids: Vec<NoteId>,
    renamed_titles: Vec<(NoteId, String)>,
    tags_updates: Vec<(NoteId, Vec<String>)>,
    property_updates: Vec<(NoteId, String, serde_json::Value)>,
    notebooks: Vec<karst_core::NotebookInfo>,
    created_notebooks: Vec<(String, String)>,
    clipper_status: ClipperStatus,
    clipper_token: String,
    ai_config: AiConfigView,
    saved_ai_config: Option<AiConfigView>,
}

struct MockBackend {
    inner: Mutex<MockInner>,
}

impl MockBackend {
    fn new() -> Self {
        Self {
            inner: Mutex::new(MockInner::default()),
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, MockInner> {
        self.inner.lock().expect("mock 锁可用")
    }
}

impl Backend for MockBackend {
    fn open_note(&self, path: &Path) -> Result<(Document, BlockIdAllocator), UiError> {
        let mut guard = self.lock();
        guard.calls.push("open_note");
        if let Some(open) = &guard.open {
            open(path)
        } else {
            Err(UiError::new("未配置 open_note"))
        }
    }
    fn first_or_create_note_path(&self) -> Result<PathBuf, UiError> {
        let mut guard = self.lock();
        guard.calls.push("first_or_create_note_path");
        if let Some(first) = &guard.first {
            first()
        } else {
            Err(UiError::new("未配置 first_or_create"))
        }
    }
    fn list_notes(&self) -> Result<Vec<NoteSummary>, UiError> {
        self.lock().calls.push("list_notes");
        Ok(self.lock().note_list.clone())
    }

    fn load_session(&self, _window_id: &str) -> Result<Option<SessionState>, UiError> {
        self.lock().calls.push("load_session");
        Ok(self.lock().session.clone())
    }
    fn save_session(&self, _window_id: &str, state: &SessionState) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("save_session");
        if let Some(e) = guard.save_session_error.take() {
            guard.save_session_error = Some(e.clone());
            return Err(e);
        }
        guard.saved_session = Some(state.clone());
        Ok(())
    }
    fn record_applied(
        &self,
        note_id: &NoteId,
        batch: &[Command],
        _next_block_id: Option<u64>,
    ) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("record_applied");
        if let Some(e) = guard.journal_error.clone() {
            return Err(e);
        }
        guard.journal.push((note_id.clone(), batch.to_vec()));
        Ok(())
    }
    fn save_note_now(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("save_note_now");
        if let Some(e) = guard.save_note_error.clone() {
            return Err(e);
        }
        guard.saved_note = Some((note_id.clone(), fm.clone(), blocks.to_vec()));
        guard.saved_path = Some(path.to_path_buf());
        Ok(())
    }
    fn discard_unsaved(&self, note_id: &NoteId) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("discard_unsaved");
        guard.discarded.push(note_id.clone());
        Ok(())
    }
    fn submit(&self, intent: Intent) {
        self.lock().calls.push("submit");
        if self.lock().defer_open {
            return;
        }
        match intent {
            Intent::OpenNote { path, request_id } => {
                let result = self.open_note(&path);
                self.lock().events.push(BackendEvent::NoteLoaded {
                    request_id,
                    path,
                    result,
                });
            }
            Intent::OpenInitialNote { request_id } => {
                let path = self.first_or_create_note_path().unwrap_or_default();
                let result = if path.as_os_str().is_empty() {
                    Err(UiError::new("未配置 first_or_create"))
                } else {
                    self.open_note(&path)
                };
                self.lock().events.push(BackendEvent::NoteLoaded {
                    request_id,
                    path,
                    result,
                });
            }
            _ => {}
        }
    }
    fn set_waker(&self, _waker: crate::backend::Waker) {
        self.lock().calls.push("set_waker");
    }
    fn poll_events(&self) -> Vec<BackendEvent> {
        let mut guard = self.lock();
        guard.calls.push("poll_events");
        std::mem::take(&mut guard.events)
    }
    fn vault_root(&self) -> Option<PathBuf> {
        self.lock().vault_root.clone()
    }
    fn store_attachment(&self, bytes: &[u8], ext: &str) -> Result<PathBuf, UiError> {
        let mut guard = self.lock();
        guard.calls.push("store_attachment");
        guard
            .stored_attachments
            .push((bytes.to_vec(), ext.to_owned()));
        Ok(PathBuf::from(format!("attachments/hash.{ext}")))
    }
    fn list_orphan_attachments(&self) -> Result<Vec<PathBuf>, UiError> {
        let mut guard = self.lock();
        guard.calls.push("list_orphan_attachments");
        Ok(guard.orphan_attachments.clone())
    }
    fn delete_attachments(&self, paths: &[PathBuf]) -> Result<usize, UiError> {
        let mut guard = self.lock();
        guard.calls.push("delete_attachments");
        guard.deleted_attachments.extend(paths.iter().cloned());
        Ok(paths.len())
    }
}

impl crate::backend::NoteStore for MockBackend {
    fn create_new_note(&self) -> Result<(NoteId, PathBuf), UiError> {
        let mut guard = self.lock();
        guard.calls.push("create_new_note");
        let Some((id, path)) = guard.create_result.clone() else {
            return Err(UiError::new("未配置 create_result"));
        };
        guard.note_list.push(NoteSummary {
            id: id.clone(),
            title: String::new(),
            path: path.clone(),
            updated: karst_core::parse_rfc3339_utc("2026-12-25T01:00:00Z").unwrap(),
            tags: Vec::new(),
            notebook: None,
        });
        Ok((id, path))
    }

    fn delete_note(&self, note_id: &NoteId) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("delete_note");
        guard.deleted_note_ids.push(note_id.clone());
        guard.note_list.retain(|note| &note.id != note_id);
        Ok(())
    }

    fn rename_note_title(&self, note_id: &NoteId, new_title: &str) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("rename_note_title");
        guard
            .renamed_titles
            .push((note_id.clone(), new_title.to_owned()));
        if let Some(note) = guard.note_list.iter_mut().find(|note| &note.id == note_id) {
            note.title = new_title.to_owned();
        }
        Ok(())
    }

    fn open_trash_dir(&self) -> Result<(), UiError> {
        self.lock().calls.push("open_trash_dir");
        Ok(())
    }

    fn list_notebooks(&self) -> Result<Vec<karst_core::NotebookInfo>, UiError> {
        self.lock().calls.push("list_notebooks");
        Ok(self.lock().notebooks.clone())
    }

    fn create_notebook(&self, name: &str, icon: &str) -> Result<karst_core::NotebookInfo, UiError> {
        let mut guard = self.lock();
        guard.calls.push("create_notebook");
        guard
            .created_notebooks
            .push((name.to_owned(), icon.to_owned()));
        let info = karst_core::NotebookInfo {
            name: name.to_owned(),
            icon: icon.to_owned(),
        };
        guard.notebooks.push(info.clone());
        Ok(info)
    }
}

impl crate::backend::Annotations for MockBackend {
    fn set_tags(&self, note_id: &NoteId, tags: Vec<String>) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("set_tags");
        guard.tags_updates.push((note_id.clone(), tags));
        Ok(())
    }

    fn set_property(
        &self,
        note_id: &NoteId,
        key: &str,
        value: serde_json::Value,
    ) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("set_property");
        guard
            .property_updates
            .push((note_id.clone(), key.to_owned(), value));
        Ok(())
    }
}

struct MockHost {
    size: (f32, f32),
    ime_allowed: Mutex<Option<bool>>,
    opened_urls: Mutex<Vec<String>>,
}

impl MockHost {
    fn new(size: (f32, f32)) -> Self {
        Self {
            size,
            ime_allowed: Mutex::new(None),
            opened_urls: Mutex::new(Vec::new()),
        }
    }
}

impl WindowHost for MockHost {
    fn set_ime_allowed(&self, allowed: bool) {
        *self.ime_allowed.lock().expect("锁可用") = Some(allowed);
    }
    fn set_ime_cursor_area(&self, _pos: Pos2, _size: Vec2) {}
    fn window_size(&self) -> (f32, f32) {
        self.size
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.opened_urls
            .lock()
            .expect("锁可用")
            .push(url.to_owned());
        Ok(())
    }
}

fn sample_doc(text: &str) -> Document {
    let meta = Frontmatter {
        id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        ..Frontmatter::default()
    };
    Document {
        meta,
        blocks: vec![Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: text.to_owned(),
        }],
    }
}

impl AiControl for MockBackend {
    fn ai_config(&self) -> Result<AiConfigView, UiError> {
        Ok(self.lock().ai_config.clone())
    }

    fn set_ai_config(&self, config: &AiConfigView) -> Result<(), UiError> {
        let mut guard = self.lock();
        guard.calls.push("set_ai_config");
        guard.ai_config = config.clone();
        guard.saved_ai_config = Some(config.clone());
        Ok(())
    }
}

impl ClipperControl for MockBackend {
    fn start_clipper(&self) -> Result<ClipperStatus, UiError> {
        let mut guard = self.lock();
        guard.calls.push("start_clipper");
        if guard.clipper_token.is_empty() {
            guard.clipper_token = "0123456789abcdef0123456789abcdef".to_owned();
        }
        guard.clipper_status = ClipperStatus {
            running: true,
            port: Some(41184),
            reason: None,
        };
        Ok(guard.clipper_status.clone())
    }

    fn stop_clipper(&self) -> Result<ClipperStatus, UiError> {
        let mut guard = self.lock();
        guard.calls.push("stop_clipper");
        guard.clipper_status = ClipperStatus::stopped();
        Ok(guard.clipper_status.clone())
    }

    fn clipper_status(&self) -> ClipperStatus {
        self.lock().clipper_status.clone()
    }

    fn clipper_token(&self) -> Result<String, UiError> {
        Ok(self.lock().clipper_token.clone())
    }

    fn regenerate_clipper_token(&self) -> Result<String, UiError> {
        let mut guard = self.lock();
        guard.calls.push("regenerate_clipper_token");
        guard.clipper_token = "fedcba9876543210fedcba9876543210".to_owned();
        Ok(guard.clipper_token.clone())
    }

    fn set_clipper_port(&self, port: Option<u16>) -> Result<ClipperStatus, UiError> {
        let mut guard = self.lock();
        guard.calls.push("set_clipper_port");
        if let Some(port) = port
            && !(41184..=41194).contains(&port)
        {
            return Err(UiError::new("剪藏端口必须在 41184–41194 之间"));
        }
        if guard.clipper_status.running {
            guard.clipper_status.port = Some(port.unwrap_or(41184));
        }
        Ok(guard.clipper_status.clone())
    }
}

fn host() -> Arc<MockHost> {
    Arc::new(MockHost::new((1400.0, 900.0)))
}

/// 两篇笔记的 mock（session 打开 a.md；open 按文件名返回不同文本）
fn mock_with_two_notes() -> Arc<MockBackend> {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|path: &Path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .to_owned();
            let mut doc = sample_doc(&name);
            doc.blocks[0].text = name;
            Ok((doc, BlockIdAllocator::new(5)))
        }));
        inner.first = Some(Box::new(|| Ok(PathBuf::from("/vault/notes/first.md"))));
        inner.note_list = vec![
            NoteSummary {
                id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
                title: "笔记甲".to_owned(),
                path: PathBuf::from("/vault/notes/a.md"),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
                tags: vec!["rust".to_owned()],
                notebook: None,
            },
            NoteSummary {
                id: NoteId::parse("11111111111111111111111111111111").unwrap(),
                title: "笔记乙".to_owned(),
                path: PathBuf::from("/vault/notes/b.md"),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
                tags: vec!["设计".to_owned()],
                notebook: None,
            },
        ];
    }
    mock
}

// ---------- M1 init / flush 测试 ----------

#[test]
fn init_opens_session_note_and_restores_cursor() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let state = init(&backend, host());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
    assert!(state.error_message.is_none());
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
    assert_eq!(state.note_list.len(), 2);
}

#[test]
fn init_uses_first_or_create_when_no_session() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.first = Some(Box::new(|| Ok(PathBuf::from("/vault/notes/first.md"))));
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("from-first"), BlockIdAllocator::new(9)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let state = init(&backend, host());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/first.md"))
    );
    assert!(state.error_message.is_none());
}

#[test]
fn init_never_fails_when_all_backend_calls_fail() {
    let backend: Arc<dyn Backend> = Arc::new(MockBackend::new());
    let state = init(&backend, host());
    assert_eq!(state.current_note_path, None);
    assert!(state.error_message.is_some());
    assert_eq!(state.editor.document().blocks.len(), 1);
}

#[test]
fn flush_saves_note_then_session_with_window_size_and_cursor() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 3,
        }),
        selection: None,
    });

    state.flush(&backend).expect("flush 应成功");
    assert!(!state.is_dirty());

    let calls = mock
        .lock()
        .calls
        .iter()
        .rev()
        .take(2)
        .rev()
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(calls, vec!["save_note_now", "save_session"]);

    let saved = mock.lock().saved_session.clone().expect("应写 session");
    assert_eq!(saved.window.width, 1400.0);
    assert_eq!(saved.window.height, 900.0);
    assert_eq!(saved.sidebar_width, 260.0, "默认侧边栏宽度");
    assert_eq!(
        mock.lock().saved_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
}

#[test]
fn flush_note_failure_skips_session_and_returns_error() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.save_note_error = Some(UiError::new("磁盘只读"));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    let err = state.flush(&backend).unwrap_err();
    assert!(err.to_string().contains("磁盘只读"));
    assert!(mock.lock().saved_session.is_none());
}

#[test]
fn flush_without_note_still_writes_session() {
    let backend: Arc<dyn Backend> = Arc::new(MockBackend::new());
    let mut state = init(&backend, host());
    state.flush(&backend).expect("无笔记时仍应写 session");
}

#[test]
fn window_size_fallback_to_default_when_host_reports_zero() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let zero_host: Arc<MockHost> = Arc::new(MockHost::new((0.0, 0.0)));

    let mut state = init(&backend, zero_host);
    state.flush(&backend).unwrap();
}

#[test]
fn show_error_and_stub_helpers() {
    let backend: Arc<dyn Backend> = Arc::new(MockBackend::new());
    let mut state = init(&backend, host());
    state.show_error("磁盘错误");
    assert_eq!(state.error_message.as_deref(), Some("磁盘错误"));
    state.handle_backend_events(&backend, Vec::new());
    assert!(!state.is_dirty());
}

// ---------- M2：switch_note / auto_save / 事件 / 过滤 ----------

#[test]
fn switch_note_saves_dirty_then_opens_new() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    state.dirty = true;
    state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .expect("切换应成功");

    assert_eq!(mock.lock().saved_note.as_ref().unwrap().2[0].text, "a.md");
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md"))
    );
    assert_eq!(state.editor.document().blocks[0].text, "b.md");
    assert!(!state.is_dirty());
    assert_eq!(state.search_query, "");
    assert!(state.search_results.is_none());
    assert!(state.last_doc_changed.is_none());
}

#[test]
fn switch_note_save_failure_keeps_current_note() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.save_note_error = Some(UiError::new("磁盘只读"));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.dirty = true;

    let err = state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap_err();
    assert!(err.to_string().contains("磁盘只读"));
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
    assert!(state.is_dirty());
}

#[test]
fn switch_note_open_failure_keeps_current_note() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|path: &Path| {
            if path.ends_with("missing.md") {
                Err(UiError::new("文件不存在"))
            } else {
                Ok((sample_doc("a.md"), BlockIdAllocator::new(5)))
            }
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    let err = state
        .switch_note(&backend, PathBuf::from("/vault/notes/missing.md"))
        .unwrap_err();
    assert!(err.to_string().contains("文件不存在"));
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
}

#[test]
fn switch_note_reuses_cached_editor_without_reopening() {
    let mock = mock_with_two_notes();
    let open_calls = Arc::new(AtomicUsize::new(0));
    let calls = open_calls.clone();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(move |path: &Path| {
            calls.fetch_add(1, Ordering::SeqCst);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .to_owned();
            let mut doc = sample_doc(&name);
            doc.blocks[0].text = name;
            Ok((doc, BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(open_calls.load(Ordering::SeqCst), 1);

    state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap();
    assert_eq!(state.editor.document().blocks[0].text, "b.md");
    assert_eq!(open_calls.load(Ordering::SeqCst), 2);

    state
        .switch_note(&backend, PathBuf::from("/vault/notes/a.md"))
        .unwrap();
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
    assert_eq!(
        open_calls.load(Ordering::SeqCst),
        2,
        "切回最近文档应命中缓存，不再调用 open_note"
    );
}

#[test]
fn note_cache_keeps_at_most_two_documents() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.note_cache.clear();
    for index in 0..4 {
        state.current_note_path = Some(PathBuf::from(format!("/vault/notes/cached-{index}.md")));
        state.pending_open = None;
        state.push_current_to_cache();
    }
    assert_eq!(state.note_cache.len(), 2, "note cache 容量应为 2");
    assert_eq!(
        state.note_cache[0].0,
        PathBuf::from("/vault/notes/cached-2.md")
    );
    assert_eq!(
        state.note_cache[1].0,
        PathBuf::from("/vault/notes/cached-3.md")
    );
}

#[test]
fn cached_editor_drops_visual_caches_but_keeps_document() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state)
    });
    out.drop_without_applying_deltas();
    let before = state.editor.document().blocks[0].text.clone();
    state.push_current_to_cache();
    let cached = &state.note_cache[0].1;
    assert_eq!(cached.document().blocks[0].text, before);
}

#[test]
fn palette_note_entries_show_notebook_prefix() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.note_list[1].title = "周报".to_owned();
    state.note_list[1].notebook = Some("工作".to_owned());
    state.open_palette();
    state.palette_query = "周报".to_owned();
    state.palette_selected = 0;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
            render(ctx, &backend, &mut state)
        });
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state)
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(
        texts.iter().any(|text| text.contains("工作 / 周报")),
        "命令面板应显示 笔记本 / 标题: {texts:?}"
    );
}

#[test]
fn pending_open_keeps_current_note_until_loaded_event() {
    let mock = mock_with_two_notes();
    mock.lock().defer_open = true;
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let before = state.editor.document().blocks[0].text.clone();

    state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap();
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md")),
        "后台打开完成前保留当前视图"
    );
    assert_eq!(state.editor.document().blocks[0].text, before);

    let mut doc = sample_doc("b loaded");
    doc.meta.id = NoteId::parse("11111111111111111111111111111111").unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteLoaded {
            request_id: state.pending_open.as_ref().unwrap().request_id,
            path: PathBuf::from("/vault/notes/b.md"),
            result: Ok((doc, BlockIdAllocator::new(5))),
        }],
    );
    assert_eq!(state.editor.document().blocks[0].text, "b loaded");
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md"))
    );
}

#[test]
fn save_failed_event_marks_current_note_dirty() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.dirty = false;
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SaveFailed {
            note_id,
            path: PathBuf::from("/vault/notes/a.md"),
            error: "磁盘已满".to_owned(),
        }],
    );
    assert!(state.is_dirty());
    assert!(
        state
            .error_message
            .as_deref()
            .is_some_and(|msg| msg.contains("磁盘已满"))
    );
}

#[test]
fn auto_save_only_when_dirty() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    assert!(!state.auto_save(&backend).unwrap());
    assert!(mock.lock().saved_note.is_none());

    state.dirty = true;
    state.last_doc_changed = Some(Instant::now());
    assert!(state.auto_save(&backend).unwrap());
    assert!(mock.lock().saved_note.is_some());
    assert!(!state.is_dirty());
    assert!(state.last_doc_changed.is_none());
}

#[test]
fn auto_save_failure_keeps_dirty() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.save_note_error = Some(UiError::new("写入失败"));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.dirty = true;
    state.last_doc_changed = Some(Instant::now());

    let before = Instant::now();
    assert!(state.auto_save(&backend).is_err());
    assert!(state.is_dirty(), "保存失败不应清 dirty");
    assert!(state.last_doc_changed.is_none());
    let retry_at = state.auto_save_retry_at.expect("失败后应设置重试 deadline");
    assert!(retry_at >= before + AUTO_SAVE_RETRY_DELAY);
    assert_eq!(state.next_auto_save_deadline(), Some(retry_at));

    // 重试成功：清 dirty 与 retry deadline
    mock.lock().save_note_error = None;
    assert!(state.auto_save(&backend).unwrap());
    assert!(!state.is_dirty());
    assert!(state.auto_save_retry_at.is_none());
    assert_eq!(state.next_auto_save_deadline(), None);
}

#[test]
fn next_auto_save_deadline_uses_earliest_of_debounce_and_retry() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(
        state.next_auto_save_deadline(),
        None,
        "非 dirty 无 deadline"
    );

    state.dirty = true;
    assert_eq!(state.next_auto_save_deadline(), None);

    let now = Instant::now();
    state.last_doc_changed = Some(now);
    assert_eq!(
        state.next_auto_save_deadline(),
        Some(now + AUTO_SAVE_DEBOUNCE)
    );

    let retry = now - Duration::from_secs(1);
    state.auto_save_retry_at = Some(retry);
    assert_eq!(
        state.next_auto_save_deadline(),
        Some(retry),
        "重试 deadline 更早时优先重试"
    );

    state.last_doc_changed = Some(now + Duration::from_secs(2));
    state.auto_save_retry_at = Some(now + Duration::from_secs(5));
    assert_eq!(
        state.next_auto_save_deadline(),
        Some(now + Duration::from_secs(2) + AUTO_SAVE_DEBOUNCE),
        "两者都有时取较早"
    );

    state.conflict = Some(ConflictState {
        note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部修改".to_owned(),
        is_deleted: false,
    });
    assert_eq!(
        state.next_auto_save_deadline(),
        None,
        "冲突期间不安排自动保存"
    );
}

#[test]
fn backend_events_update_note_list_and_search() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    let notes = vec![NoteSummary {
        id: NoteId::parse("22222222222222222222222222222222").unwrap(),
        title: "刷新后".to_owned(),
        path: PathBuf::from("/vault/notes/new.md"),
        updated: karst_core::parse_rfc3339_utc("2026-12-19T16:00:00Z").unwrap(),
        tags: Vec::new(),
        notebook: None,
    }];
    state.handle_backend_events(&backend, vec![BackendEvent::NoteList(notes.clone())]);
    assert_eq!(state.note_list, notes);

    state.pending_search_request_id = Some(1);
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SearchResults {
            request_id: 1,
            result: Ok(vec![SearchHit {
                note_id: NoteId::parse("22222222222222222222222222222222").unwrap(),
                path: PathBuf::from("/vault/notes/new.md"),
                title: "刷新后".to_owned(),
                snippet: "命中片段".to_owned(),
                score: 1.0,
            }]),
        }],
    );
    assert!(state.search_results.is_some());

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::Conflict {
            note: NoteId::parse("22222222222222222222222222222222").unwrap(),
            reason: "外部修改".to_owned(),
        }],
    );
    assert!(state.error_message.as_deref().unwrap().contains("外部修改"));
}

#[test]
fn search_results_drop_stale_requests_and_report_errors() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());

    state.pending_search_request_id = Some(2);
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SearchResults {
            request_id: 1,
            result: Ok(vec![]),
        }],
    );
    assert!(state.search_results.is_none(), "旧请求结果应被丢弃");
    assert_eq!(state.pending_search_request_id, Some(2));

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SearchResults {
            request_id: 2,
            result: Ok(vec![SearchHit {
                note_id: NoteId::parse("22222222222222222222222222222222").unwrap(),
                path: PathBuf::from("/vault/notes/new.md"),
                title: "新结果".to_owned(),
                snippet: "命中".to_owned(),
                score: 1.0,
            }]),
        }],
    );
    assert!(state.search_results.as_ref().unwrap()[0].title == "新结果");
    assert_eq!(state.pending_search_request_id, None);

    state.pending_search_request_id = Some(3);
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SearchResults {
            request_id: 3,
            result: Err("db unavailable".to_owned()),
        }],
    );
    assert!(
        state
            .error_message
            .as_deref()
            .is_some_and(|msg| msg.contains("搜索失败"))
    );
    assert_eq!(state.pending_search_request_id, None);
}

#[test]
fn clearing_search_invalidates_inflight_request() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.pending_search_request_id = Some(7);
    state.search_results = Some(Vec::new());
    state.search_query.clear();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));

    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert!(state.search_results.is_none());
    assert_eq!(state.pending_search_request_id, None);

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::SearchResults {
            request_id: 7,
            result: Ok(vec![]),
        }],
    );
    assert!(state.search_results.is_none(), "清空后在途结果不得回流");
}

#[test]
fn search_debounce_assigns_monotonic_request_ids() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();

    state.search_query = "first".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert_eq!(state.pending_search_request_id, Some(0));
    assert_eq!(state.next_search_request_id, 1);
    assert!(state.submitted.iter().any(|intent| matches!(
        intent,
        Intent::Search { query, request_id: 0, .. } if query == "first"
    )));

    state.search_query = "second".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert_eq!(state.pending_search_request_id, Some(1));
    assert_eq!(state.next_search_request_id, 2);
    assert!(state.submitted.iter().any(|intent| matches!(
        intent,
        Intent::Search { query, request_id: 1, .. } if query == "second"
    )));
}

#[test]
fn note_changed_externally_three_states() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");

    // 状态 A：当前笔记 + 无脏 → 重载
    let mut state = init(&backend, host());
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: note_id.clone(),
            path: path.clone(),
            kind: ChangeKind::Modified,
        }],
    );
    assert!(
        state
            .submitted
            .iter()
            .any(|i| matches!(i, Intent::RefreshNoteList))
    );
    assert!(!state.is_dirty());

    // 状态 B：当前笔记 + 有脏 → 进入冲突态，不重载
    let mut state = init(&backend, host());
    state.dirty = true;
    state.last_doc_changed = Some(Instant::now());
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: note_id.clone(),
            path: path.clone(),
            kind: ChangeKind::Modified,
        }],
    );
    assert!(state.has_conflict(), "有脏编辑时应进入冲突态");
    assert_eq!(state.conflict.as_ref().unwrap().note_id, note_id);
    assert!(state.is_dirty());
    assert!(
        !state.auto_save(&backend).unwrap(),
        "冲突期间自动保存不得写盘"
    );
    assert!(mock.lock().saved_note.is_none());

    // 状态 C：未打开的笔记 → 只刷新列表
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let mut state = init(&backend, host());
    let before = state.editor.document().blocks[0].text.clone();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: other_id,
            path: PathBuf::from("/vault/notes/b.md"),
            kind: ChangeKind::Modified,
        }],
    );
    assert_eq!(state.editor.document().blocks[0].text, before);
    assert!(
        state
            .submitted
            .iter()
            .any(|i| matches!(i, Intent::RefreshNoteList))
    );
}

#[test]
fn removed_note_three_states() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");

    // 当前笔记 + 无脏 + 删除 → 关闭当前并切到其它笔记
    let mut state = init(&backend, host());
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: note_id.clone(),
            path: path.clone(),
            kind: ChangeKind::Removed,
        }],
    );
    assert!(!state.has_conflict());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/first.md"))
    );
    assert!(!state.is_dirty());

    // 当前笔记 + 有脏 + 删除 → 删除冲突，不关闭
    let mut state = init(&backend, host());
    state.dirty = true;
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: note_id.clone(),
            path: path.clone(),
            kind: ChangeKind::Removed,
        }],
    );
    let conflict = state.conflict.as_ref().expect("应进入冲突态");
    assert!(conflict.is_deleted);
    assert_eq!(state.current_note_path.as_deref(), Some(path.as_path()));
    assert!(state.is_dirty());

    // 未打开的笔记 + 删除 → 只刷新列表，不切当前笔记
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let mut state = init(&backend, host());
    let before = state.current_note_path.clone();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: other_id,
            path: PathBuf::from("/vault/notes/b.md"),
            kind: ChangeKind::Removed,
        }],
    );
    assert_eq!(state.current_note_path, before);
    assert!(!state.has_conflict());
    assert!(
        state
            .submitted
            .iter()
            .any(|i| matches!(i, Intent::RefreshNoteList))
    );
}

#[test]
fn removed_conflict_a_discards_and_switches() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id: note_id.clone(),
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部删除".to_owned(),
        is_deleted: true,
    });

    state.resolve_conflict_reload(&backend).unwrap();

    assert!(!state.has_conflict());
    assert!(!state.is_dirty());
    assert_eq!(mock.lock().discarded, vec![note_id]);
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/first.md"))
    );
}

#[test]
fn removed_conflict_b_saves_local_to_recreate() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id,
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部删除".to_owned(),
        is_deleted: true,
    });

    state.resolve_conflict_keep_local(&backend).unwrap();

    assert!(!state.has_conflict());
    assert!(!state.is_dirty());
    assert!(mock.lock().saved_note.is_some());
    assert_eq!(
        mock.lock().saved_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
}

#[test]
fn external_reload_restores_cursor_for_unchanged_block() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id,
            path: PathBuf::from("/vault/notes/a.md"),
            kind: ChangeKind::Modified,
        }],
    );
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 2,
        })
    );
}

#[test]
fn external_reload_falls_back_when_cursor_block_disappears() {
    let mock = mock_with_two_notes();
    let open_calls = Arc::new(AtomicUsize::new(0));
    let calls = open_calls.clone();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(move |_path: &Path| {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            let mut doc = sample_doc(if n == 0 { "initial" } else { "changed" });
            if n > 0 {
                doc.blocks[0].id = BlockId(7);
            }
            Ok((doc, BlockIdAllocator::new(if n > 0 { 8 } else { 2 })))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteChangedExternally {
            note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
            path: PathBuf::from("/vault/notes/a.md"),
            kind: ChangeKind::Modified,
        }],
    );
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(7),
            offset: 0,
        }),
        "旧 BlockId 消失后应回退首块 offset0"
    );
}

#[test]
fn autosave_uses_current_note_path() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.current_note_path = Some(PathBuf::from("/vault/notes/renamed.md"));
    state.dirty = true;
    state.last_doc_changed = Some(Instant::now());
    assert!(state.auto_save(&backend).unwrap());
    assert_eq!(
        mock.lock().saved_path.as_deref(),
        Some(Path::new("/vault/notes/renamed.md"))
    );
}

#[test]
fn undo_and_redo_schedule_autosave() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "X".to_owned(),
        }])
        .unwrap();
    assert_eq!(state.editor.document().blocks[0].text, "Xa.md");
    assert!(state.last_doc_changed.is_none());

    let ctx = egui::Context::default();
    let undo = egui::Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![undo],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
    assert!(state.last_doc_changed.is_some(), "撤销应排期自动保存");
    assert!(state.is_dirty());

    state.last_doc_changed = None;
    let redo = egui::Event::Key {
        key: Key::Y,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![redo],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "Xa.md");
    assert!(state.last_doc_changed.is_some(), "重做应排期自动保存");
}

#[test]
fn conflict_blocks_auto_save_flush_and_switch_note() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.dirty = true;
    state.last_doc_changed = Some(Instant::now() - Duration::from_secs(2));
    state.conflict = Some(ConflictState {
        note_id: note_id.clone(),
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部修改".to_owned(),
        is_deleted: false,
    });
    let saves_before = mock
        .lock()
        .calls
        .iter()
        .filter(|call| **call == "save_note_now")
        .count();

    assert!(!state.auto_save(&backend).unwrap());
    let err = state.flush(&backend).unwrap_err();
    assert!(err.to_string().contains("冲突"));
    let err = state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap_err();
    assert!(err.to_string().contains("冲突"));
    assert_eq!(
        mock.lock()
            .calls
            .iter()
            .filter(|call| **call == "save_note_now")
            .count(),
        saves_before,
        "冲突未解决前任何路径都不得保存"
    );
    assert!(state.has_conflict());
    assert!(state.is_dirty());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
}

#[test]
fn conflict_resolution_a_reloads_disk_and_discards_journal() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id: note_id.clone(),
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部修改".to_owned(),
        is_deleted: false,
    });

    state.resolve_conflict_reload(&backend).unwrap();

    assert!(!state.has_conflict());
    assert!(!state.is_dirty());
    assert_eq!(mock.lock().discarded, vec![note_id]);
    assert!(mock.lock().calls.contains(&"discard_unsaved"));
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
}

#[test]
fn conflict_resolution_b_saves_local_and_clears_conflict() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id,
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部修改".to_owned(),
        is_deleted: false,
    });

    state.resolve_conflict_keep_local(&backend).unwrap();

    assert!(!state.has_conflict());
    assert!(!state.is_dirty());
    assert!(state.last_doc_changed.is_none());
    assert!(mock.lock().saved_note.is_some());
}

#[test]
fn conflict_b_writes_renamed_disk_path() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        disk_path: PathBuf::from("/vault/notes/renamed.md"),
        reason: "外部重命名".to_owned(),
        is_deleted: false,
    });

    state.resolve_conflict_keep_local(&backend).unwrap();

    assert_eq!(
        mock.lock().saved_path.as_deref(),
        Some(Path::new("/vault/notes/renamed.md"))
    );
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/renamed.md"))
    );
}

#[test]
fn render_with_conflict_draws_bar_without_writing() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.dirty = true;
    state.conflict = Some(ConflictState {
        note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        disk_path: PathBuf::from("/vault/notes/a.md"),
        reason: "外部修改".to_owned(),
        is_deleted: false,
    });

    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();

    assert!(state.has_conflict());
    assert!(mock.lock().saved_note.is_none());
}

#[test]
fn index_ready_submits_refresh_note_list() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.handle_backend_events(&backend, vec![BackendEvent::IndexReady]);
    assert!(
        state
            .submitted
            .iter()
            .any(|i| matches!(i, Intent::RefreshNoteList))
    );
}

#[test]
fn filter_notes_by_tags_empty_returns_all() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let state = init(&backend, host());
    assert_eq!(state.filter_notes_by_tags().len(), 2);
}

#[test]
fn filter_notes_by_tags_selects_matching() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.tags_filter = vec!["rust".to_owned()];
    let filtered = state.filter_notes_by_tags();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "笔记甲");
    state.tags_filter = vec!["不存在".to_owned()];
    assert!(state.filter_notes_by_tags().is_empty());
}

#[test]
fn init_async_submits_open_and_installs_note_loaded_with_cursor() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            cursor: Some(Cursor {
                block: BlockId(1),
                offset: 2,
            }),
            ..SessionState::default()
        });
        inner.defer_open = true;
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init_async(&backend, host());
    assert!(state.pending_open.is_some());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );

    let pending = state.pending_open.clone().unwrap();
    let mut doc = sample_doc("a loaded");
    doc.blocks[0].id = BlockId(1);
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::NoteLoaded {
            request_id: pending.request_id,
            path: pending.path,
            result: Ok((doc, BlockIdAllocator::new(5))),
        }],
    );
    assert_eq!(state.editor.document().blocks[0].text, "a loaded");
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 2,
        })
    );
    assert!(state.pending_open.is_none());
}

#[test]
fn init_async_without_session_requests_initial_note() {
    let mock = mock_with_two_notes();
    mock.lock().session = None;
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init_async(&backend, host());
    assert!(state.pending_open.is_some());
    assert!(state.current_note_path.is_none());
    let events = backend.poll_events();
    assert!(!events.is_empty(), "OpenInitialNote 应产生 NoteLoaded 事件");
    state.handle_backend_events(&backend, events);
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/first.md"))
    );
    assert_eq!(state.editor.document().blocks[0].text, "first.md");
    assert!(state.pending_open.is_none());
}

#[test]
fn init_loads_note_list_and_restores_sidebar_width() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            sidebar_width: 312.0,
            ..SessionState::default()
        });
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let state = init(&backend, host());
    assert_eq!(state.note_list.len(), 2);
    assert_eq!(state.sidebar_width, 312.0);
    assert!(state.search_results.is_none());
}

#[test]
fn editor_view_output_is_constructible() {
    let _o = EditorViewOutput::default();
}

#[test]
fn render_runs_headless_and_journals_typed_input() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            cursor: Some(Cursor {
                block: BlockId(1),
                offset: 2,
            }),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("ab"), BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(state.editor.document().blocks[0].text, "ab");

    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();

    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let input = egui::RawInput {
        events: vec![egui::Event::Text("x".to_owned())],
        focused: true,
        ..Default::default()
    };
    let out = ctx.run_pass(input, |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();

    assert_eq!(
        state.editor.document().blocks[0].text,
        "abx",
        "聚焦后 Text 事件应由 EditorView::show 应用"
    );
    assert!(state.is_dirty());
    let journal = mock.lock().journal.clone();
    assert_eq!(journal.len(), 1, "应写入一条 journal 批次");
    assert_eq!(journal[0].0.as_str(), "9f2c7a1b4e8d4f60a3c5b7d9e1f20304");
    assert!(matches!(
        &journal[0].1[..],
        [Command::InsertText { text, .. }] if text == "x"
    ));
}

#[test]
fn arrow_keys_do_not_move_focus_from_editor() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();

    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(ctx.memory(|m| m.focused()), Some(editor_id));
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 2,
        }),
        selection: None,
    });

    for _ in 0..2 {
        let arrow = egui::Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let out = ctx.run_pass(
            egui::RawInput {
                events: vec![arrow],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(editor_id),
            "方向键不得把焦点移到搜索框等控件"
        );
    }
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        }),
        "两次左键应把光标移两格"
    );
}

#[test]
fn heading_marker_sequence_keeps_focus_and_accepts_followup_input() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| Ok((sample_doc(""), BlockIdAllocator::new(2)))));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();

    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();

    // 输入 "### " 触发 Heading(3)，随后输入 "abc" 必须继续进入正文。
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![
                egui::Event::Text("#".to_owned()),
                egui::Event::Text("#".to_owned()),
                egui::Event::Text("#".to_owned()),
                egui::Event::Text(" ".to_owned()),
                egui::Event::Text("abc".to_owned()),
            ],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();

    let block = &state.editor.document().blocks[0];
    assert_eq!(
        block.kind,
        BlockKind::Heading(3),
        "text={:?} focused={:?}",
        block.text,
        ctx.memory(|m| m.focused())
    );
    assert_eq!(block.text, "abc", "标题转换后必须还能继续输入");
    assert_eq!(ctx.memory(|m| m.focused()), Some(editor_id));
}

#[test]
fn marker_at_line_start_with_existing_text_and_heading_demote() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("hello"), BlockIdAllocator::new(2)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();

    // 光标在行首，先有正文 "hello"，再补 "## " → Heading(2) + hello。
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![
                egui::Event::Text("#".to_owned()),
                egui::Event::Text("#".to_owned()),
                egui::Event::Text(" ".to_owned()),
            ],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Heading(2)
    );
    assert_eq!(state.editor.document().blocks[0].text, "hello");

    // 标题块首 Backspace 去掉标题格式，恢复普通段落。
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(state.editor.document().blocks[0].text, "hello");
}

#[test]
fn copy_selection_emits_clipboard_text() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("abcd"), BlockIdAllocator::new(2)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 3,
        }),
        selection: Some(karst_core::Selection {
            anchor: Cursor {
                block: BlockId(1),
                offset: 1,
            },
            focus: Cursor {
                block: BlockId(1),
                offset: 3,
            },
        }),
    });

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Copy],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    let copied = out.platform_output.commands.iter().find_map(|command| {
        if let egui::OutputCommand::CopyText(text) = command {
            Some(text.clone())
        } else {
            None
        }
    });
    out.drop_without_applying_deltas();
    assert_eq!(copied.as_deref(), Some("bc"));
}

#[test]
fn paste_inserts_at_cursor_and_replaces_selection() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("abcd"), BlockIdAllocator::new(2)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 4,
        }),
        selection: None,
    });

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Paste("XY".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "abcdXY");

    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 3,
        }),
        selection: Some(karst_core::Selection {
            anchor: Cursor {
                block: BlockId(1),
                offset: 1,
            },
            focus: Cursor {
                block: BlockId(1),
                offset: 3,
            },
        }),
    });
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Paste("-".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "a-dXY");
}

#[test]
fn theme_is_restored_from_session_and_flushed_back() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            theme: "dark".to_owned(),
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(state.theme, Theme::Dark);
    state.flush(&backend).unwrap();
    assert_eq!(
        mock.lock().saved_session.as_ref().unwrap().theme,
        "dark",
        "flush 应持久化主题"
    );
}

#[test]
fn theme_shortcut_toggles_theme() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(state.theme, Theme::Light);
    let mut modifiers = egui::Modifiers::COMMAND;
    modifiers.shift = true;
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::T,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.theme, Theme::Dark);
}

fn collect_text_colors(shape: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
    match shape {
        egui::Shape::Text(text) => out.push((
            text.galley.text().to_owned(),
            text.galley.job.sections[0].format.color,
        )),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_text_colors(shape, out);
            }
        }
        _ => {}
    }
}

fn render_text_colors(
    ctx: &egui::Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) -> Vec<(String, egui::Color32)> {
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, backend, state);
    });
    let mut colors = Vec::new();
    for clipped in &out.shapes {
        collect_text_colors(&clipped.shape, &mut colors);
    }
    out.drop_without_applying_deltas();
    colors
}

#[test]
fn theme_toggle_changes_rendered_text_colors() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let light = render_text_colors(&ctx, &backend, &mut state);
    let light_color = light
        .iter()
        .find(|(text, _)| text == "Karst")
        .map(|(_, color)| *color)
        .expect("应渲染 Karst 标题");
    state.theme = Theme::Dark;
    state.applied_theme = None;
    let dark = render_text_colors(&ctx, &backend, &mut state);
    let dark_color = dark
        .iter()
        .find(|(text, _)| text == "Karst")
        .map(|(_, color)| *color)
        .expect("应渲染 Karst 标题");
    assert_ne!(light_color, dark_color, "切换主题后标题文字颜色应改变");
}

#[test]
fn theme_toggle_changes_editor_text_colors() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((
                {
                    let mut doc = sample_doc("unique editor text");
                    doc.meta.title = "测试笔记".to_owned();
                    doc
                },
                BlockIdAllocator::new(5),
            ))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let light = render_text_colors(&ctx, &backend, &mut state);
    let light_color = light
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    state.theme = Theme::Dark;
    state.applied_theme = None;
    let dark = render_text_colors(&ctx, &backend, &mut state);
    let dark_color = dark
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    assert_ne!(light_color, dark_color, "切换主题后编辑区文字颜色应改变");
}

#[test]
fn switching_note_keeps_current_theme_render_style() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            theme: "dark".to_owned(),
            ..SessionState::default()
        });
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let _ = render_text_colors(&ctx, &backend, &mut state);
    assert_eq!(state.theme, Theme::Dark);

    state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap();
    assert_eq!(
        state.editor.render_style(),
        &design::render_style(&Theme::Dark.tokens()),
        "切换笔记后新 EditorView 必须继承当前深色主题，而不是回退到默认浅色 RenderStyle"
    );
    let dark = render_text_colors(&ctx, &backend, &mut state);
    assert!(
        dark.iter()
            .any(|(text, color)| text == "b.md"
                && *color == Theme::Dark.tokens().colors.text_primary),
        "切换后的编辑区正文应以深色主题正文颜色渲染，实际颜色：{dark:?}"
    );
}

#[test]
fn switching_to_cached_note_updates_theme_render_style() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let _ = render_text_colors(&ctx, &backend, &mut state);

    // 切到 b，a 进入缓存。
    state
        .switch_note(&backend, PathBuf::from("/vault/notes/b.md"))
        .unwrap();
    state.toggle_theme(&ctx);
    assert_eq!(state.theme, Theme::Dark);

    // 切回缓存的 a：必须使用当前深色主题，而不是缓存时的浅色 RenderStyle。
    state
        .switch_note(&backend, PathBuf::from("/vault/notes/a.md"))
        .unwrap();
    assert_eq!(
        state.editor.render_style(),
        &design::render_style(&Theme::Dark.tokens()),
        "缓存的 EditorView 安装时必须同步当前主题的 RenderStyle"
    );
}

#[test]
fn panel_borders_do_not_render_opaque_dark_separator_lines() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    fn is_opaque_dark_neutral(color: egui::Color32) -> bool {
        color.a() == 255 && color.r() < 128 && color.g() < 128 && color.b() < 128
    }
    fn walk(shape: &egui::Shape, dark_lines: &mut Vec<egui::Color32>) {
        match shape {
            egui::Shape::LineSegment { stroke, points } => {
                // 图标笔画也是短线段；面板分隔线通常较长，只检查长线。
                let len = points[0].distance(points[1]);
                if len > 60.0 && stroke.width > 0.0 && is_opaque_dark_neutral(stroke.color) {
                    dark_lines.push(stroke.color);
                }
            }
            egui::Shape::Rect(rect) => {
                if (rect.rect.width() > 60.0 || rect.rect.height() > 60.0)
                    && rect.stroke.width > 0.0
                    && is_opaque_dark_neutral(rect.stroke.color)
                {
                    dark_lines.push(rect.stroke.color);
                }
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, dark_lines);
                }
            }
            _ => {}
        }
    }
    let mut dark_lines = Vec::new();
    for clipped in &out.shapes {
        walk(&clipped.shape, &mut dark_lines);
    }
    out.drop_without_applying_deltas();
    assert!(
        dark_lines.is_empty(),
        "面板边框应使用低透明度 token，不应出现 egui 默认不透明分隔线：{dark_lines:?}"
    );
}

#[test]
fn editor_renders_gray_reveal_markers_for_cursor_run() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("**bold** text"), BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(
        texts.iter().any(|text| text.contains("**bold**")),
        "光标在 bold run 内应显示灰色标记: {texts:?}"
    );
}

fn collect_shape_texts_local(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_shape_texts_local(shape, out);
            }
        }
        _ => {}
    }
}

#[test]
fn toggle_theme_method_updates_editor_text_colors() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((
                {
                    let mut doc = sample_doc("unique editor text");
                    doc.meta.title = "测试笔记".to_owned();
                    doc
                },
                BlockIdAllocator::new(5),
            ))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let light = render_text_colors(&ctx, &backend, &mut state);
    let light_color = light
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    state.toggle_theme(&ctx);
    let dark = render_text_colors(&ctx, &backend, &mut state);
    let dark_color = dark
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    assert_ne!(
        light_color, dark_color,
        "toggle_theme 后编辑区文字颜色应改变"
    );
}

#[test]
fn clicking_theme_button_toggles_theme_and_editor_colors() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.open = Some(Box::new(|_| {
            Ok((
                {
                    let mut doc = sample_doc("unique editor text");
                    doc.meta.title = "测试笔记".to_owned();
                    doc
                },
                BlockIdAllocator::new(5),
            ))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    let rect = state
        .theme_button_rect
        .expect("应记录主题按钮矩形（图标按钮无文本）");
    let pos = rect.center();
    let press = egui::RawInput {
        events: vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        ..Default::default()
    };
    let out = ctx.run_pass(press, |ctx| render(ctx, &backend, &mut state));
    out.drop_without_applying_deltas();
    let release = egui::RawInput {
        events: vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let out = ctx.run_pass(release, |ctx| render(ctx, &backend, &mut state));
    let mut release_colors = Vec::new();
    for clipped in &out.shapes {
        collect_text_colors(&clipped.shape, &mut release_colors);
    }
    out.drop_without_applying_deltas();
    assert_eq!(state.theme, Theme::Dark, "点击主题按钮应切到暗色");
    let dark_color = release_colors
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("点击帧应渲染编辑区正文");
    // 再渲染一帧读取编辑区文字颜色
    let colors = render_text_colors(&ctx, &backend, &mut state);
    let next_color = colors
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    assert_eq!(dark_color, next_color, "点击帧与下一帧文字颜色应一致");
    state.toggle_theme(&ctx);
    let colors = render_text_colors(&ctx, &backend, &mut state);
    let light_color = colors
        .iter()
        .find(|(text, _)| text == "unique editor text")
        .map(|(_, color)| *color)
        .expect("应渲染编辑区正文");
    assert_ne!(dark_color, light_color, "按钮切换后编辑区文字颜色应改变");
}

#[test]
fn theme_toggle_recolors_list_item_text_not_only_current_block() {
    use crate::design::Theme;
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            theme: "dark".to_owned(),
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_| {
            let mut doc = sample_doc("placeholder");
            doc.blocks = vec![
                Block {
                    id: BlockId(1),
                    kind: BlockKind::ListItem {
                        ordered: false,
                        indent: 0,
                        number: 0,
                        checked: None,
                    },
                    text: "inao".to_owned(),
                },
                Block {
                    id: BlockId(2),
                    kind: BlockKind::Heading(3),
                    text: "*没有*".to_owned(),
                },
            ];
            Ok((doc, BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(state.theme, Theme::Dark);
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 2,
        }),
        selection: None,
    });
    let ctx = egui::Context::default();
    let dark = render_text_colors(&ctx, &backend, &mut state);
    let dark_color = dark
        .iter()
        .find(|(text, _)| text == "inao")
        .map(|(_, color)| *color)
        .expect("暗色应渲染列表文字");
    state.toggle_theme(&ctx);
    let light = render_text_colors(&ctx, &backend, &mut state);
    let light_color = light
        .iter()
        .find(|(text, _)| text == "inao")
        .map(|(_, color)| *color)
        .expect("亮色应渲染列表文字");
    assert_ne!(
        dark_color, light_color,
        "列表文字颜色应随主题变化，而不是只更新当前块"
    );
}

#[test]
fn search_box_focus_allows_ime() {
    let host = host();
    let backend: Arc<dyn Backend> = mock_with_two_notes();
    let mut state = init(&backend, host.clone());
    state.search_open = true;
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("karst_search")));
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert!(state.search_focused, "搜索框应持有焦点");
    assert!(!state.editor.is_focused(), "编辑器不应抢占搜索框焦点");
    assert_eq!(
        *host.ime_allowed.lock().expect("锁可用"),
        Some(true),
        "搜索框聚焦时必须允许 IME，才能输入中文"
    );
}
#[test]
fn editing_heading_updates_sidebar_title_live() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.note_list[0].title = "旧标题".to_owned();
        inner.open = Some(Box::new(|_| {
            let mut doc = sample_doc("");
            doc.blocks = vec![Block {
                id: BlockId(1),
                kind: BlockKind::Heading(1),
                text: "初始标题".to_owned(),
            }];
            Ok((doc, BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert_eq!(state.note_list[0].title, "初始标题");

    let block = state.editor.document().blocks[0].id;
    let len = state.editor.document().blocks[0].text.chars().count();
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor { block, offset: len },
            text: "改".to_owned(),
        }])
        .unwrap();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert_eq!(state.note_list[0].title, "初始标题改");
    assert!(
        texts.iter().filter(|text| *text == "初始标题改").count() >= 2,
        "编辑 H1 后顶栏与左侧列表都应显示新标题: {texts:?}"
    );
}

#[test]
fn untitled_note_uses_first_heading_as_title() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.note_list[0].title.clear();
        inner.open = Some(Box::new(|_| {
            let mut doc = sample_doc("");
            doc.blocks = vec![Block {
                id: BlockId(1),
                kind: BlockKind::Heading(1),
                text: "Karst Markdown 编辑器设计规范".to_owned(),
            }];
            Ok((doc, BlockIdAllocator::new(5)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(
        texts
            .iter()
            .any(|text| text == "Karst Markdown 编辑器设计规范"),
        "frontmatter title 缺失时顶栏/侧栏应使用首个 Heading: {texts:?}"
    );
}

#[derive(Debug)]
struct TestDroppedFile {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.path
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(self.bytes.clone())
    }
}

#[test]
fn dropped_image_file_is_stored_as_attachment_and_inserted_as_image_block() {
    let backend = Arc::new(MockBackend::new());
    {
        let mut inner = backend.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc(""), BlockIdAllocator::new(5)))
        }));
    }
    let backend_trait: Arc<dyn Backend> = backend.clone();
    let mut state = init(&backend_trait, host());
    let ctx = egui::Context::default();
    let dropped: Vec<egui::DroppedFileHandle> = vec![Arc::new(TestDroppedFile {
        path: PathBuf::from("/tmp/photo.png"),
        bytes: vec![1, 2, 3],
    })];
    let raw = egui::RawInput {
        dropped_files: dropped,
        ..Default::default()
    };
    let out = ctx.run_pass(raw, |ctx| {
        state.handle_dropped_files(ctx, &backend_trait);
    });
    out.drop_without_applying_deltas();

    let stored = &backend.lock().stored_attachments;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, vec![1, 2, 3]);
    assert_eq!(stored[0].1, "png");
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Image {
            url: "attachments/hash.png".to_owned(),
            alt: "photo".to_owned(),
        }
    );
    assert!(state.dirty);
}

#[test]
fn clipboard_image_paste_event_stores_attachment_and_inserts_image_block() {
    let backend = Arc::new(MockBackend::new());
    {
        let mut inner = backend.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc(""), BlockIdAllocator::new(5)))
        }));
    }
    let backend_trait: Arc<dyn Backend> = backend.clone();
    let mut state = init(&backend_trait, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend_trait, &mut state);
    });
    out.drop_without_applying_deltas();
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend_trait, &mut state),
    );
    out.drop_without_applying_deltas();

    let image = egui::ColorImage::from_rgba_unmultiplied(
        [2, 2],
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ],
    );
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::PasteImage(Arc::new(image))],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend_trait, &mut state),
    );
    out.drop_without_applying_deltas();

    let stored = &backend.lock().stored_attachments;
    assert_eq!(stored.len(), 1, "应把粘贴图片写入附件");
    assert_eq!(stored[0].1, "png");
    assert!(stored[0].0.starts_with(b"\x89PNG"), "附件应为 PNG 编码");
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Image {
            url: "attachments/hash.png".to_owned(),
            alt: "剪贴板图片".to_owned(),
        }
    );
    assert!(state.dirty);
}

#[test]
fn html_paste_prefers_plain_markdown_over_code_wrapper() {
    let backend = Arc::new(MockBackend::new());
    {
        let mut inner = backend.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc(""), BlockIdAllocator::new(5)))
        }));
    }
    let backend_trait: Arc<dyn Backend> = backend.clone();
    let mut state = init(&backend_trait, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend_trait, &mut state);
    });
    out.drop_without_applying_deltas();
    let plain = "# 标题\n\n## 小节\n\n- 项\n";
    let html = "<pre><code># 标题<br><br>## 小节<br><br>- 项</code></pre>";
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Paste(plain.to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| {
            state.apply_html_paste(ctx, html);
            let text = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                })
            });
            assert_eq!(
                text.as_deref(),
                Some(plain),
                "HTML 仅用代码块包裹 Markdown 文档时，应保留纯文本 Markdown"
            );
        },
    );
    out.drop_without_applying_deltas();
}

#[test]
fn html_paste_replaces_paste_event_with_markdown() {
    let backend = Arc::new(MockBackend::new());
    {
        let mut inner = backend.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc(""), BlockIdAllocator::new(5)))
        }));
    }
    let backend_trait: Arc<dyn Backend> = backend.clone();
    let mut state = init(&backend_trait, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend_trait, &mut state);
    });
    out.drop_without_applying_deltas();
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Paste("plain".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| {
            state.apply_html_paste(ctx, "<p>Hello <strong>bold</strong></p>");
            let replaced = ctx.input(|input| {
                input.events.iter().any(
                    |event| matches!(event, egui::Event::Paste(text) if text.contains("**bold**")),
                )
            });
            assert!(replaced, "Paste 事件应被替换为 Markdown");
        },
    );
    out.drop_without_applying_deltas();
}

#[test]
fn command_palette_opens_with_ctrl_p_and_runs_filtered_command() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert!(!state.palette_open);

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::P,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(state.palette_open, "Ctrl/Cmd+P 应打开命令面板");

    state.palette_query = "主题".to_owned();
    state.palette_selected = 0;
    let before = state.theme;
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_ne!(state.theme, before, "过滤后 Enter 应执行切换主题");
    assert!(!state.palette_open, "执行命令后应关闭命令面板");
}

#[test]
fn open_wikilink_switches_to_matching_note_title() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state
        .open_wikilink(&backend, "笔记乙")
        .expect("应找到匹配标题的笔记");
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md"))
    );
    assert!(state.open_wikilink(&backend, "不存在的笔记").is_err());
}

#[test]
fn orphan_attachment_palette_command_scans_and_confirm_deletes() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc(""), BlockIdAllocator::new(5)))
        }));
        inner.orphan_attachments = vec![
            PathBuf::from("attachments/orphan1.png"),
            PathBuf::from("attachments/orphan2.png"),
        ];
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.palette_open = true;
    state.palette_query = "孤儿".to_owned();
    state.palette_selected = 0;
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.orphan_attachments.as_deref(),
        Some(
            [
                PathBuf::from("attachments/orphan1.png"),
                PathBuf::from("attachments/orphan2.png")
            ]
            .as_slice()
        )
    );
    assert!(
        mock.lock().calls.contains(&"list_orphan_attachments"),
        "应调用后端扫描孤儿附件"
    );

    crate::state::attachments::confirm_orphan_cleanup(&backend, &mut state);
    assert!(state.orphan_attachments.is_none());
    assert_eq!(mock.lock().deleted_attachments.len(), 2);
}

#[test]
fn wikilink_completion_popup_accepts_enter() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_path: &Path| {
            Ok((sample_doc("[[笔"), BlockIdAllocator::new(5)))
        }));
        inner.note_list = vec![
            NoteSummary {
                id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
                title: "笔记甲".to_owned(),
                path: PathBuf::from("/vault/notes/a.md"),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
                tags: Vec::new(),
                notebook: None,
            },
            NoteSummary {
                id: NoteId::parse("11111111111111111111111111111111").unwrap(),
                title: "笔记乙".to_owned(),
                path: PathBuf::from("/vault/notes/b.md"),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
                tags: Vec::new(),
                notebook: None,
            },
        ];
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_editor")));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 3,
        }),
        selection: None,
    });
    state.refresh_wikilink_suggestions();
    assert_eq!(state.wikilink_suggestions, vec!["笔记乙"]);
    assert!(state.wikilink_popup_open);

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "[[笔记乙]]");
    assert!(!state.wikilink_popup_open);
}

#[test]
fn create_note_installs_document_and_refreshes_list() {
    let mock = mock_with_two_notes();
    let new_id = NoteId::parse("22222222222222222222222222222222").unwrap();
    let new_doc = Document {
        meta: Frontmatter {
            id: new_id.clone(),
            title: "新笔记".to_owned(),
            updated: karst_core::parse_rfc3339_utc("2026-12-25T01:00:00Z").unwrap(),
            ..Frontmatter::default()
        },
        blocks: vec![Block {
            id: BlockId(7),
            kind: BlockKind::Paragraph,
            text: String::new(),
        }],
    };
    {
        let mut inner = mock.lock();
        inner.create_result = Some((new_id.clone(), PathBuf::from("/vault/notes/new.md")));
        let opened_doc = new_doc.clone();
        inner.open = Some(Box::new(move |_| {
            Ok((opened_doc.clone(), BlockIdAllocator::new(8)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.create_note(&backend).unwrap();
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/new.md"))
    );
    assert_eq!(state.editor.document().id(), &new_id);
    assert!(
        state
            .note_list
            .iter()
            .any(|note| note.path == Path::new("/vault/notes/new.md"))
    );
    assert!(!state.dirty);
    assert_eq!(state.error_message, None);
}

#[test]
fn delete_current_note_switches_to_remaining_note() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.delete_note(&backend, &note_id).unwrap();
    assert_eq!(mock.lock().deleted_note_ids, vec![note_id]);
    assert!(
        state
            .note_list
            .iter()
            .all(|note| note.path != Path::new("/vault/notes/a.md"))
    );
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md"))
    );
    assert!(state.confirm_delete_note.is_none());
}

#[test]
fn save_note_properties_applies_set_meta_commands() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state
        .save_note_properties(
            "新标题",
            &[
                "#rust".to_owned(),
                "设计".to_owned(),
                "rust".to_owned(),
                " ".to_owned(),
            ],
            "https://example.com",
        )
        .unwrap();
    let meta = &state.editor.document().meta;
    assert_eq!(meta.title, "新标题");
    assert_eq!(meta.tags, vec!["rust".to_owned(), "设计".to_owned()]);
    assert_eq!(meta.source_url.as_deref(), Some("https://example.com"));
    assert!(state.dirty);
    assert_eq!(
        state
            .note_list
            .iter()
            .find(|note| note.path == Path::new("/vault/notes/a.md"))
            .map(|note| note.title.as_str()),
        Some("新标题")
    );
    state.editor.undo().unwrap();
    let meta = &state.editor.document().meta;
    assert_eq!(meta.title, "");
    assert_eq!(meta.tags, Vec::<String>::new());
    assert_eq!(meta.source_url, None);
}

#[test]
fn normalize_tag_list_trims_dedupes_and_strips_hash() {
    assert_eq!(
        super::notes::normalize_tag_list(&[
            "#rust".to_owned(),
            " 设计 ".to_owned(),
            "rust".to_owned(),
            " ".to_owned(),
            "#karst".to_owned(),
        ]),
        vec!["rust".to_owned(), "设计".to_owned(), "karst".to_owned()]
    );
}

#[test]
fn ctrl_n_creates_new_note_through_shortcut() {
    let mock = mock_with_two_notes();
    let new_id = NoteId::parse("33333333333333333333333333333333").unwrap();
    let new_doc = Document {
        meta: Frontmatter {
            id: new_id.clone(),
            title: "快捷键新建".to_owned(),
            ..Frontmatter::default()
        },
        blocks: vec![Block {
            id: BlockId(21),
            kind: BlockKind::Paragraph,
            text: String::new(),
        }],
    };
    {
        let mut inner = mock.lock();
        inner.create_result = Some((new_id.clone(), PathBuf::from("/vault/notes/shortcut.md")));
        let opened_doc = new_doc.clone();
        inner.open = Some(Box::new(move |_| {
            Ok((opened_doc.clone(), BlockIdAllocator::new(22)))
        }));
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::N,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/shortcut.md"))
    );
    assert_eq!(state.editor.document().id(), &new_id);
}

#[test]
fn delete_dirty_current_note_discards_and_leaves_empty_vault() {
    let mock = mock_with_two_notes();
    mock.lock()
        .note_list
        .retain(|note| note.path == Path::new("/vault/notes/a.md"));
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.mark_content_changed();
    assert!(state.dirty);
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.delete_note(&backend, &id).unwrap();
    assert_eq!(mock.lock().discarded, vec![id]);
    assert!(mock.lock().deleted_note_ids.len() == 1);
    assert!(state.note_list.is_empty());
    assert_eq!(state.current_note_id, None);
    assert_eq!(state.current_note_path, None);
    assert!(!state.dirty);
    assert_eq!(state.editor.document().blocks[0].text, "");
}

#[test]
fn non_current_rename_uses_backend_and_updates_list() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let other = NoteId::parse("11111111111111111111111111111111").unwrap();
    state.open_rename_note(other.clone());
    assert_eq!(state.rename_note_id, Some(other.clone()));
    state.rename_title = "新名字".to_owned();
    state.save_rename_note(&backend, "新名字").unwrap();
    assert_eq!(
        mock.lock().renamed_titles,
        vec![(other.clone(), "新名字".to_owned())]
    );
    assert_eq!(
        state
            .note_list
            .iter()
            .find(|note| note.id == other)
            .map(|note| note.title.as_str()),
        Some("新名字")
    );
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
}

#[test]
fn current_rename_uses_set_meta_and_undo_restores() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let current = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.open_rename_note(current);
    state.save_rename_note(&backend, "当前新标题").unwrap();
    assert_eq!(state.editor.document().meta.title, "当前新标题");
    assert!(state.dirty);
    state.editor.undo().unwrap();
    assert_eq!(state.editor.document().meta.title, "");
}

#[test]
fn sidebar_delete_shortcut_requires_sidebar_focus_and_editor_delete_still_works() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.sidebar_focused = true;
    state.sidebar_selected = Some(id.clone());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.confirm_delete_note, Some(id));

    // 侧栏未聚焦时 Delete 必须落到编辑器，不能弹出删除确认。
    let mock2 = mock_with_two_notes();
    let backend2: Arc<dyn Backend> = mock2.clone();
    let mut state2 = init(&backend2, host());
    state2.sidebar_focused = false;
    state2.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 0,
        }),
        selection: None,
    });
    let ctx2 = egui::Context::default();
    let out = ctx2.run_pass(
        egui::RawInput {
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend2, &mut state2),
    );
    out.drop_without_applying_deltas();
    let out = ctx2.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend2, &mut state2),
    );
    out.drop_without_applying_deltas();
    assert!(state2.confirm_delete_note.is_none());
    assert_ne!(state2.editor.document().blocks[0].text, "a.md");
}

#[test]
fn sidebar_keyboard_navigation_opens_selected_note() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.sidebar_focused = true;
    state.sidebar_selected = Some(NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.sidebar_selected,
        Some(NoteId::parse("11111111111111111111111111111111").unwrap())
    );
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md"))
    );
    assert!(!state.sidebar_focused);
}

#[test]
fn f2_and_ctrl_shift_p_open_note_dialogs() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::P,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::COMMAND
                },
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(state.properties_open);
    state.properties_open = false;

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::F2,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.rename_note_id,
        Some(NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap())
    );
}

#[test]
fn save_state_tracks_unsaved_saving_saved_error_and_conflict() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let path = state.current_note_path.clone().unwrap();
    assert_eq!(state.save_state, SaveState::Saved);

    state.mark_content_changed();
    assert_eq!(state.save_state, SaveState::Unsaved);

    super::persistence::save_current_note_async(&backend, &mut state).unwrap();
    assert_eq!(state.save_state, SaveState::Saving);
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::Saved {
            note_id: note_id.clone(),
            path: path.clone(),
        }],
    );
    assert_eq!(state.save_state, SaveState::Saved);

    // 保存进行中又有新编辑：迟到的 Saved 不能把未保存状态覆盖成已保存。
    state.mark_content_changed();
    super::persistence::save_current_note_async(&backend, &mut state).unwrap();
    state.mark_content_changed();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::Saved {
            note_id: note_id.clone(),
            path: path.clone(),
        }],
    );
    assert_eq!(state.save_state, SaveState::Unsaved);

    mock.lock().save_note_error = Some(UiError::new("磁盘只读"));
    assert!(super::persistence::save_current_note(&backend, &mut state).is_err());
    assert!(matches!(state.save_state, SaveState::Error(ref e) if e.contains("磁盘只读")));

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::Conflict {
            note: note_id,
            reason: "外部修改".to_owned(),
        }],
    );
    assert_eq!(state.save_state, SaveState::Conflict);
}

#[test]
fn toast_queue_keeps_order_and_caps_length() {
    let backend: Arc<dyn Backend> = Arc::new(MockBackend::new());
    let mut state = init(&backend, host());
    for i in 0..8 {
        state.push_toast(format!("toast-{i}"), ToastLevel::Info);
    }
    assert_eq!(state.toasts.len(), 5);
    assert_eq!(state.toasts.front().unwrap().message, "toast-3");
    assert_eq!(state.toasts.back().unwrap().message, "toast-7");
    assert!(state.toasts.iter().any(|toast| toast.message == "toast-3"));
}

#[test]
fn settings_and_empty_state_render_without_panic() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.settings_open = true;
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    out.drop_without_applying_deltas();
    assert!(state.settings_open);

    let empty_backend: Arc<dyn Backend> = Arc::new(MockBackend::new());
    let mut empty = init(&empty_backend, host());
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &empty_backend, &mut empty);
    });
    out.drop_without_applying_deltas();
    assert!(empty.current_note_id.is_none());
}

#[test]
fn settings_esc_closes_even_on_short_window() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.settings_open = true;
    let ctx = egui::Context::default();
    let screen_rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 520.0));
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen_rect),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(state.settings_open);
    let escape = egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![escape],
            screen_rect: Some(screen_rect),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(!state.settings_open, "Esc 应关闭设置弹窗");
}

#[test]
fn opening_any_modal_closes_other_modals() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = state.current_note_id.clone().unwrap();

    state.open_note_properties();
    assert!(state.properties_open && !state.settings_open);
    state.open_settings();
    assert!(state.settings_open && !state.properties_open);
    state.open_rename_note(id.clone());
    assert_eq!(state.rename_note_id, Some(id.clone()));
    assert!(!state.settings_open);
    state.begin_delete_note(id.clone());
    assert_eq!(state.confirm_delete_note, Some(id));
    assert!(state.rename_note_id.is_none());
    state.open_palette();
    assert!(state.palette_open);
    assert!(state.confirm_delete_note.is_none());
    state.open_settings();
    assert!(state.settings_open && !state.palette_open);
}

#[test]
fn modal_blocks_main_shortcuts_and_delete_confirm_needs_explicit_choice() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = state.current_note_id.clone().unwrap();
    let ctx = egui::Context::default();
    let ctrl_n = egui::Event::Key {
        key: Key::N,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let escape = egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let before = state.note_list.len();

    state.open_note_properties();
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![ctrl_n.clone()],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(state.properties_open);
    assert_eq!(
        state.note_list.len(),
        before,
        "模态打开时 Ctrl/Cmd+N 不应生效"
    );

    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![escape.clone()],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(!state.properties_open, "Esc 应关闭属性弹窗");

    state.begin_delete_note(id);
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![escape],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(
        state.confirm_delete_note.is_some(),
        "删除确认不能用 Esc 关闭，必须明确取消/确认"
    );
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![ctrl_n],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.note_list.len(),
        before,
        "删除确认打开时主快捷键不应生效"
    );
}

#[test]
fn local_datetime_format_is_readable() {
    let dt = karst_core::parse_rfc3339_utc("2026-12-25T11:30:47.898410851+00:00").unwrap();
    let text = super::format::format_local_datetime(&dt);
    assert_eq!(text.len(), 16, "应为 YYYY-MM-DD HH:MM: {text}");
    assert!(
        text.contains('-') && text.contains(':') && !text.contains('T'),
        "{text}"
    );
}

#[test]
fn clicking_modal_backdrop_does_not_close_dialog() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..2 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(state.settings_open);
    let pos = Pos2::new(10.0, 10.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        state.settings_open,
        "点击遮罩只拦截背景交互，不应关闭设置弹窗；关闭应使用 Esc/X/按钮"
    );
}

#[test]
fn delete_confirm_buttons_are_right_aligned_and_ordered() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = state.current_note_id.clone().unwrap();
    state.begin_delete_note(id);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn collect_text_positions(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text_positions(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut positions = Vec::new();
    for clipped in &out.shapes {
        collect_text_positions(&clipped.shape, &mut positions);
    }
    out.drop_without_applying_deltas();
    let cancel = positions
        .iter()
        .find(|(text, _)| text == "取消")
        .map(|(_, pos)| *pos)
        .expect("应渲染取消按钮");
    let delete = positions
        .iter()
        .find(|(text, _)| text == "移到垃圾箱")
        .map(|(_, pos)| *pos)
        .expect("应渲染删除按钮");
    assert!(delete.x > cancel.x, "危险按钮应在取消右侧: {positions:?}");
    assert!(cancel.x > 500.0, "按钮组应右对齐: {positions:?}");
}

#[test]
fn modal_suspends_editor_keyboard_input() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let before = state.editor.document().blocks[0].text.clone();
    state.open_note_properties();
    let ctx = egui::Context::default();
    let editor_id = egui::Id::unique("karst_editor");
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Text("x".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(
        state.editor.document().blocks[0].text,
        before,
        "模态打开时编辑器不应接收键盘文本"
    );
}

#[test]
fn modal_blocks_background_search_text_input() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let search_id = egui::Id::unique("karst_search");
    ctx.memory_mut(|m| m.request_focus(search_id));
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Text("x".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.search_query, "", "模态打开时背景搜索框不应接收文本");
}

#[test]
fn opening_modal_does_not_immediately_close_from_opening_click() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let pos = Pos2::new(10.0, 10.0);
    // 打开弹窗的点击按下发生在菜单上。
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    // 菜单项被激活，弹窗打开；同一帧稍后到达的是这次点击的 release。
    state.open_settings();
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(
        state.settings_open,
        "打开弹窗的点击不应被当成遮罩点击而立即关闭"
    );
}

#[test]
fn delete_confirm_footer_buttons_are_vertically_centered() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = state.current_note_id.clone().unwrap();
    state.begin_delete_note(id);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..2 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn collect(shape: &egui::Shape, texts: &mut Vec<(String, Pos2)>, rects: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Rect(rect) => rects.push(rect.rect),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, texts, rects);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    let mut rects = Vec::new();
    for clipped in &out.shapes {
        collect(&clipped.shape, &mut texts, &mut rects);
    }
    out.drop_without_applying_deltas();
    let modal = rects
        .iter()
        .copied()
        .find(|rect| (rect.width() - 420.0).abs() < 8.0 && rect.height() > 100.0)
        .expect("应找到删除确认弹窗矩形");
    let cancel_y = texts
        .iter()
        .find(|(text, _)| text == "取消")
        .map(|(_, pos)| pos.y)
        .expect("应渲染取消按钮");
    let footer_center = modal.bottom() - 28.0;
    assert!(
        (cancel_y + 8.0 - footer_center).abs() < 10.0,
        "footer 按钮应垂直居中: button_y={cancel_y}, footer_center={footer_center}, modal={modal:?}"
    );
}

#[test]
fn settings_values_align_in_one_column() {
    let mock = mock_with_two_notes();
    mock.lock().vault_root = Some(PathBuf::from("/vault"));
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    state.settings_section = SettingsSection::General;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let o = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        o.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn pos_of(shapes: &[egui::epaint::ClippedShape], pred: impl Fn(&str) -> bool) -> f32 {
        fn walk(shape: &egui::Shape, pred: &impl Fn(&str) -> bool) -> Option<f32> {
            match shape {
                egui::Shape::Text(text) if pred(text.galley.text()) => Some(text.pos.x),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, pred)),
                _ => None,
            }
        }
        shapes
            .iter()
            .find_map(|c| walk(&c.shape, &pred))
            .unwrap_or_else(|| panic!("应找到匹配文本"))
    }
    let value_x = pos_of(&out.shapes, |t| t == "2 篇");
    let vault_x = pos_of(&out.shapes, |t| t.contains("/vault"));
    assert!(
        (vault_x - value_x).abs() < 1.0,
        "Vault 路径应与笔记数量值左对齐: value_x={value_x} vault_x={vault_x}"
    );
    out.drop_without_applying_deltas();
}

#[test]
fn help_window_is_separate_from_settings() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();

    state.open_settings();
    assert!(state.settings_open && !state.help_open);
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(
        !texts.iter().any(|t| t == "Ctrl/Cmd+N"),
        "设置窗口不应再直接显示快捷键列表"
    );

    state.open_help();
    assert!(
        state.help_open && !state.settings_open,
        "打开帮助应关闭设置"
    );
    for _ in 0..2 {
        let warm = ctx.run_pass(egui::RawInput::default(), |ctx| {
            render(ctx, &backend, &mut state);
        });
        warm.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    fn pos_of(shapes: &[egui::epaint::ClippedShape], target: &str) -> Option<f32> {
        fn walk(shape: &egui::Shape, target: &str) -> Option<f32> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == target => Some(text.pos.x),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, target)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| walk(&c.shape, target))
    }
    let title = pos_of(&out.shapes, "快捷键与帮助");
    let first = pos_of(&out.shapes, "Ctrl/Cmd+N");
    assert!(
        title.is_some() && first.is_some(),
        "帮助窗口应显示快捷键列表"
    );
    let desc_x = pos_of(&out.shapes, "新建笔记").unwrap();
    let desc_x2 = pos_of(&out.shapes, "保存当前笔记").unwrap();
    assert!((desc_x - desc_x2).abs() < 1.0, "帮助窗口快捷键说明列应对齐");
    out.drop_without_applying_deltas();

    let escape = egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![escape],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(
        !state.help_open && !state.settings_open,
        "Esc 只关闭帮助窗口"
    );
}

#[test]
fn menu_popup_draws_backdrop_and_backdrop_click_only_closes_menu() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let menu_id = egui::Id::unique("karst_topbar_more_menu");

    // 先打开顶栏菜单并预热两帧。
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::Popup::open_id(ctx, menu_id);
                render(ctx, &backend, &mut state);
            },
        );
        out.drop_without_applying_deltas();
    }
    assert!(egui::Popup::is_any_open(&ctx), "菜单应保持打开");
    assert!(!state.has_modal(), "菜单不是模态框");

    // 检查遮罩图层低于菜单图层，且绘制了覆盖全屏的半透明遮罩。
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            egui::Popup::open_id(ctx, menu_id);
            render(ctx, &backend, &mut state);
        },
    );
    let backdrop_color = state.tokens.colors.backdrop;
    fn has_fill(shape: &egui::Shape, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) if r.fill == color && r.rect.width() >= 990.0 => true,
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| has_fill(s, color)),
            _ => false,
        }
    }
    let has_backdrop = out
        .shapes
        .iter()
        .any(|c| has_fill(&c.shape, backdrop_color));
    out.drop_without_applying_deltas();
    assert!(has_backdrop, "弹出菜单时主窗口上方应绘制遮罩");

    // 点击远离菜单的遮罩位置：菜单关闭，模态弹窗不打开。
    let pos = Pos2::new(500.0, 620.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        !egui::Popup::is_any_open(&ctx),
        "点击菜单遮罩应关闭弹出菜单"
    );
    assert!(!state.has_modal(), "关闭菜单不应触发任何模态弹窗");
}

#[test]
fn settings_segmented_theme_button_switches_theme() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    assert_eq!(state.theme, Theme::Light);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    fn text_pos(shapes: &[egui::epaint::ClippedShape], target: &str) -> Option<Pos2> {
        fn walk(shape: &egui::Shape, target: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == target => {
                    let rect = text.galley.rect;
                    Some(Pos2::new(
                        text.pos.x + rect.width() * 0.5,
                        text.pos.y + rect.height() * 0.5,
                    ))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, target)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| walk(&c.shape, target))
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    let pos = text_pos(&out.shapes, "暗色").expect("应渲染暗色分段按钮");
    out.drop_without_applying_deltas();

    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert_eq!(state.theme, Theme::Dark, "点击暗色分段按钮应切换主题");
}

#[test]
fn open_menu_suspends_editor_input_and_closing_restores_it() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let menu_id = egui::Id::unique("karst_topbar_more_menu");
    for _ in 0..2 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::Popup::open_id(ctx, menu_id);
                render(ctx, &backend, &mut state);
            },
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        state.editor.is_input_suspended(),
        "菜单打开时编辑器应挂起输入，避免鼠标移动/滚轮穿透"
    );
    egui::Popup::close_all(&ctx);
    for _ in 0..2 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        !state.editor.is_input_suspended(),
        "菜单关闭后编辑器应恢复输入"
    );
}

#[test]
fn settings_navigation_is_vertical_and_content_sits_to_the_right() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn pos_of(shapes: &[egui::epaint::ClippedShape], target: &str) -> Pos2 {
        fn walk(shape: &egui::Shape, target: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == target => Some(t.pos),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, target)),
                _ => None,
            }
        }
        shapes
            .iter()
            .find_map(|c| walk(&c.shape, target))
            .unwrap_or_else(|| panic!("应渲染 {target}"))
    }
    let appearance = pos_of(&out.shapes, "外观");
    let general = pos_of(&out.shapes, "常规");
    let features = pos_of(&out.shapes, "剪藏与 AI");
    let content = pos_of(&out.shapes, "主题外观");
    out.drop_without_applying_deltas();
    assert!(
        (appearance.x - general.x).abs() < 1.0 && (general.x - features.x).abs() < 1.0,
        "导航项应垂直排列、左对齐: {:?} {:?} {:?}",
        appearance,
        general,
        features
    );
    assert!(
        general.y > appearance.y && features.y > general.y,
        "导航项纵向顺序错误"
    );
    assert!(
        content.x > appearance.x + 140.0,
        "右侧内容应在导航栏右侧: nav={appearance:?} content={content:?}"
    );
}

#[test]
fn note_display_title_prefixes_notebook_when_present() {
    assert_eq!(
        super::format::note_display_title(Some("工作"), "周报"),
        "工作 / 周报"
    );
    assert_eq!(super::format::note_display_title(None, "周报"), "周报");
    assert_eq!(
        super::format::note_display_title(Some("工作"), "  "),
        "工作 / 无标题笔记"
    );
}

#[test]
fn sidebar_renders_notebook_tree_recycle_bin_and_tags() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.vault_root = Some(PathBuf::from("/vault"));
        let work = karst_core::parse_rfc3339_utc("2026-12-25T15:00:00Z").unwrap();
        inner.note_list = vec![
            NoteSummary {
                id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
                title: "工作计划".to_owned(),
                path: PathBuf::from("/vault/notes/工作/plan.md"),
                updated: work,
                tags: vec!["工作".to_owned()],
                notebook: Some("工作".to_owned()),
            },
            NoteSummary {
                id: NoteId::parse("11111111111111111111111111111111").unwrap(),
                title: "周报".to_owned(),
                path: PathBuf::from("/vault/notes/工作/weekly.md"),
                updated: work,
                tags: vec!["工作".to_owned(), "每周".to_owned()],
                notebook: Some("工作".to_owned()),
            },
            NoteSummary {
                id: NoteId::parse("22222222222222222222222222222222").unwrap(),
                title: "旧笔记".to_owned(),
                path: PathBuf::from("/vault/notes/legacy.md"),
                updated: work,
                tags: vec!["旧".to_owned()],
                notebook: None,
            },
        ];
        inner.notebooks = vec![karst_core::NotebookInfo {
            name: "工作".to_owned(),
            icon: "briefcase".to_owned(),
        }];
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        render(ctx, &backend, &mut state);
    });
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_shape_texts_local(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    for expected in [
        "笔记本",
        "工作",
        "工作计划",
        "周报",
        "未分类",
        "旧笔记",
        "回收站",
        "标签",
        "全部笔记",
        "每周",
    ] {
        assert!(
            texts.iter().any(|t| t == expected),
            "侧栏应渲染 {expected}: {texts:?}"
        );
    }
}

#[test]
fn new_notebook_modal_creates_with_selected_icon() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_new_notebook();
    state.new_notebook_name = "项目".to_owned();
    state.new_notebook_icon = "star".to_owned();
    state
        .create_notebook(&backend, "项目", "star")
        .expect("应创建笔记本");
    assert_eq!(
        mock.lock().created_notebooks,
        vec![("项目".to_owned(), "star".to_owned())]
    );
    assert!(
        state
            .notebook_list
            .iter()
            .any(|n| n.name == "项目" && n.icon == "star")
    );
    assert!(!state.new_notebook_open);
}

#[test]
fn stable_modal_does_not_request_continuous_repaint() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let mut delays = Vec::new();
    for index in 0..4 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(index as f64 * 0.2),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        delays.push(
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|viewport| viewport.repaint_delay)
                .unwrap_or(std::time::Duration::ZERO),
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        delays.iter().skip(2).all(|delay| !delay.is_zero()),
        "模态淡入完成后的稳定帧不应持续请求立即重绘: {delays:?}"
    );
}

#[test]
fn idle_editor_does_not_request_continuous_repaint() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let mut delays = Vec::new();
    for index in 0..5 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                time: Some(index as f64 * 0.2),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        delays.push(
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|viewport| viewport.repaint_delay)
                .unwrap_or(std::time::Duration::ZERO),
        );
        out.drop_without_applying_deltas();
    }
    assert!(
        delays
            .iter()
            .skip(2)
            .all(|delay| *delay >= std::time::Duration::from_millis(500)),
        "空闲编辑器稳定后不应以动画频率重绘: {delays:?}"
    );
}

#[test]
fn settings_dialog_size_is_fixed_across_sections() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    fn footer_close_pos(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
    ) -> Pos2 {
        for _ in 0..3 {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        fn walk(shape: &egui::Shape, out: &mut Vec<Pos2>) {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == "关闭" => out.push(text.pos),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut matches = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut matches);
        }
        let pos = matches
            .into_iter()
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("应渲染设置弹窗关闭按钮");
        out.drop_without_applying_deltas();
        pos
    }

    let appearance = footer_close_pos(&ctx, &backend, &mut state, screen);
    state.settings_section = SettingsSection::General;
    let general = footer_close_pos(&ctx, &backend, &mut state, screen);
    state.settings_section = SettingsSection::Features;
    let features = footer_close_pos(&ctx, &backend, &mut state, screen);
    assert!(
        (appearance.y - general.y).abs() < 0.1
            && (general.y - features.y).abs() < 0.1
            && (appearance.x - general.x).abs() < 0.1
            && (general.x - features.x).abs() < 0.1,
        "设置窗口应在不同分组间保持固定尺寸: appearance={appearance:?} general={general:?} features={features:?}"
    );
}

#[test]
fn modal_title_bar_drag_moves_dialog() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    fn title_pos(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
    ) -> Pos2 {
        for _ in 0..3 {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        fn walk(shape: &egui::Shape) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == "设置" => Some(text.pos),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(walk),
                _ => None,
            }
        }
        let pos = out.shapes.iter().find_map(|clipped| walk(&clipped.shape));
        out.drop_without_applying_deltas();
        pos.expect("应渲染设置弹窗标题")
    }

    let before = title_pos(&ctx, &backend, &mut state, screen);
    let start = before + Vec2::new(24.0, 10.0);
    let end = start + Vec2::new(70.0, 35.0);
    let press = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    press.drop_without_applying_deltas();
    let drag = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerMoved(end)],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    drag.drop_without_applying_deltas();
    let release = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    release.drop_without_applying_deltas();
    let after = title_pos(&ctx, &backend, &mut state, screen);
    assert!(
        (after.x - before.x - 70.0).abs() < 1.0 && (after.y - before.y - 35.0).abs() < 1.0,
        "拖动标题栏应移动弹窗: before={before:?} after={after:?}"
    );
    assert!(state.settings_open, "拖动标题栏不应关闭弹窗");
}

#[test]
fn modal_close_button_still_closes_settings() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn walk(shape: &egui::Shape) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == "设置" => Some(text.pos),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(walk),
            _ => None,
        }
    }
    let title = out
        .shapes
        .iter()
        .find_map(|clipped| walk(&clipped.shape))
        .expect("应渲染设置标题");
    out.drop_without_applying_deltas();
    // 固定宽度 760，标题左内边距 20，X 按钮 28px 且距右 20px。
    let close = Pos2::new(title.x + 760.0 - 20.0 - 20.0 - 14.0, title.y + 10.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(close),
                    egui::Event::PointerButton {
                        pos: close,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(!state.settings_open, "点击标题栏关闭按钮应关闭设置窗口");
}

#[test]
fn properties_dialog_uses_derived_title_and_aligns_form_values() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert_eq!(state.editor.document().meta.title, "");
    state.open_note_properties();
    assert_eq!(
        state.properties_title, "a.md",
        "frontmatter title 为空时应显示与侧栏一致的正文派生标题"
    );
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn collect_text(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_text(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    let x_of = |target: &str| {
        texts
            .iter()
            .find(|(text, _)| text == target)
            .map(|(_, pos)| pos.x)
            .unwrap_or_else(|| panic!("应渲染 {target}"))
    };
    let label_x = x_of("标题");
    for label in ["来源 URL", "创建时间", "更新时间"] {
        assert!(
            (x_of(label) - label_x).abs() < 0.5,
            "标签列应统一左对齐: {label} x={} title_x={label_x}",
            x_of(label)
        );
    }
    let value_x = x_of("https://...");
    let created_label = super::format::format_local_datetime(&state.editor.document().meta.created);
    let readonly_x = texts
        .iter()
        .find(|(text, _)| text == &created_label)
        .map(|(_, pos)| pos.x)
        .expect("应渲染创建/更新时间");
    assert!(
        (value_x - readonly_x).abs() < 0.5,
        "输入框文字与只读值应左对齐: input_x={value_x} readonly_x={readonly_x}"
    );
}

#[test]
fn properties_modal_can_edit_title_and_save_via_ui() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_note_properties();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(!state.properties_needs_focus);
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Text(" 新标题".to_owned())],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(
        state.properties_title.contains("新标题"),
        "属性弹窗标题输入框应可编辑: {:?}",
        state.properties_title
    );
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    fn walk(shape: &egui::Shape) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == "保存属性" => Some(text.pos),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(walk),
            _ => None,
        }
    }
    let save_pos = out
        .shapes
        .iter()
        .find_map(|clipped| walk(&clipped.shape))
        .expect("应渲染保存属性按钮");
    out.drop_without_applying_deltas();
    let click = save_pos + Vec2::new(10.0, 8.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click),
                    egui::Event::PointerButton {
                        pos: click,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let meta = &state.editor.document().meta;
    assert!(
        meta.title.contains("新标题"),
        "点击保存属性应写回 frontmatter title: {:?}",
        meta.title
    );
    assert!(!state.properties_open, "保存后应关闭属性弹窗");
}

#[test]
fn clip_imported_event_shows_toast_and_refreshes_list() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    state.handle_backend_events(&backend, vec![BackendEvent::ClipImported { note_id: id }]);
    assert!(
        state.toasts.iter().any(|toast| toast.message == "已剪藏"),
        "剪藏成功应显示 Toast: {:?}",
        state.toasts
    );
    assert!(
        state
            .submitted
            .iter()
            .any(|intent| matches!(intent, Intent::RefreshNoteList)),
        "剪藏成功应刷新笔记列表"
    );
}

#[test]
fn settings_clipper_card_controls_start_stop_and_regenerate() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.clipper_token = "0123456789abcdef0123456789abcdef".to_owned();
        inner.clipper_status = ClipperStatus::stopped();
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    state.settings_section = SettingsSection::Features;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_texts(shape, out);
                }
            }
            _ => {}
        }
    }
    fn run(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
    ) -> Vec<(String, Pos2)> {
        let mut texts = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        texts
    }
    fn click(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
        target: &str,
    ) {
        let texts = run(ctx, backend, state, screen);
        let pos = texts
            .iter()
            .find(|(text, _)| text == target)
            .map(|(_, pos)| *pos)
            .unwrap_or_else(|| {
                panic!(
                    "找不到按钮文本 {target}: {:?}",
                    texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
                )
            });
        let click = pos + Vec2::new(4.0, 6.0);
        for pressed in [true, false] {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(click),
                        egui::Event::PointerButton {
                            pos: click,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    focused: true,
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
    }

    let texts = run(&ctx, &backend, &mut state, screen);
    let has = |target: &str| texts.iter().any(|(text, _)| text == target);
    assert!(
        has("已停止"),
        "初始应显示已停止: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    assert!(
        texts.iter().any(|(text, _)| text.starts_with("01234567")),
        "应显示 token 前 8 位"
    );

    click(&ctx, &backend, &mut state, screen, "启用剪藏服务");
    assert!(
        mock.lock().calls.contains(&"start_clipper"),
        "点击启用应调用 start_clipper"
    );
    let texts = run(&ctx, &backend, &mut state, screen);
    assert!(
        texts.iter().any(|(text, _)| text.starts_with("运行中")),
        "启动后应显示运行中: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    assert!(texts.iter().any(|(text, _)| text == "停用剪藏服务"));

    click(&ctx, &backend, &mut state, screen, "停用剪藏服务");
    assert!(
        mock.lock().calls.contains(&"stop_clipper"),
        "点击停用应调用 stop_clipper"
    );

    // 重新生成 token：先点“重新生成”出现确认文案，再点“确认重新生成”。
    click(&ctx, &backend, &mut state, screen, "重新生成");
    let texts = run(&ctx, &backend, &mut state, screen);
    assert!(
        texts
            .iter()
            .any(|(text, _)| text.contains("旧 Token 立即失效")),
        "应显示重新生成确认提示"
    );
    click(&ctx, &backend, &mut state, screen, "确认重新生成");
    assert!(mock.lock().calls.contains(&"regenerate_clipper_token"));
    assert_eq!(state.clipper_token, "fedcba9876543210fedcba9876543210");
}

// ---------- M7a：AI 提案确认层 ----------

fn ai_test_proposal() -> AiProposal {
    AiProposal {
        id: ProposalId::new(1),
        summary: "规范标题层级并补充演示标签 ai-demo".to_owned(),
        commands: vec![
            Command::SetBlockKind {
                block: BlockId(1),
                kind: BlockKind::Heading(2),
            },
            Command::SetMeta {
                key: "tags".to_owned(),
                value: serde_json::json!(["ai-demo"]),
            },
        ],
        diff_preview: vec![
            DiffHunk {
                block: BlockId(1),
                before: "段落：a.md".to_owned(),
                after: "H2：a.md".to_owned(),
                op: DiffOp::KindChange,
            },
            DiffHunk {
                block: BlockId(0),
                before: String::new(),
                after: "ai-demo".to_owned(),
                op: DiffOp::Insert,
            },
        ],
        source: AiSource::LocalModel {
            model: "mock-m7a".to_owned(),
        },
        created_at: now_utc(),
        base_content_hash: karst_core::document_content_hash(&sample_doc("a.md")),
    }
}

#[test]
fn request_ai_proposal_submits_intent() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.request_ai_proposal(&backend);
    assert!(
        state.submitted.iter().any(
            |intent| matches!(intent, Intent::RequestAiProposal { note_id: id, .. } if id == &note_id)
        ),
        "应提交 RequestAiProposal: {:?}",
        state.submitted
    );
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("正在生成"))
    );
}

#[test]
fn ai_proposal_accept_applies_batch_journal_autosave_and_undo() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    assert!(state.ai_proposal.is_some());
    assert!(state.has_modal());
    let revision_before = state.editor.document_revision();

    state.accept_ai_proposal().unwrap();
    assert!(state.ai_proposal.is_none());
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Heading(2)
    );
    assert_eq!(
        state.editor.document().meta.tags,
        vec!["ai-demo".to_owned()]
    );
    assert!(state.editor.document_revision() > revision_before);
    assert!(state.dirty);
    assert_eq!(state.save_state, SaveState::Unsaved);
    let listed = state
        .note_list
        .iter()
        .find(|note| note.id == note_id)
        .unwrap();
    assert_eq!(listed.tags, vec!["ai-demo".to_owned()]);

    // 既有 journal 通道：批次写入一条记录
    super::persistence::record_journal_batches(&backend, &mut state);
    let journal = mock.lock().journal.clone();
    assert_eq!(journal.len(), 1, "journal={journal:?}");
    assert_eq!(journal[0].0, note_id);
    assert!(journal[0].1.iter().any(|cmd| matches!(
        cmd,
        Command::SetBlockKind {
            block: BlockId(1),
            kind: BlockKind::Heading(2)
        }
    )));

    // 既有自动保存通道
    assert!(state.auto_save(&backend).unwrap());
    let (saved_id, saved_fm, saved_blocks) = mock.lock().saved_note.clone().unwrap();
    assert_eq!(saved_id, note_id);
    assert_eq!(saved_fm.tags, vec!["ai-demo".to_owned()]);
    assert_eq!(saved_blocks[0].kind, BlockKind::Heading(2));

    // 作为一个原子撤销批次可撤销
    let undone = state.editor.undo().unwrap().expect("应有撤销记录");
    assert!(undone.iter().any(|effect| effect.content_changed));
    assert_eq!(state.editor.document().blocks[0].kind, BlockKind::Paragraph);
    assert!(state.editor.document().meta.tags.is_empty());
    assert!(state.editor.can_redo());
}

#[test]
fn ai_proposal_reject_and_invalid_are_zero_change() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let revision = state.editor.document_revision();

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    state.reject_ai_proposal();
    assert!(state.ai_proposal.is_none());
    assert!(!state.dirty);
    assert_eq!(state.editor.document_revision(), revision);
    assert_eq!(state.editor.document().blocks[0].kind, BlockKind::Paragraph);
    assert!(state.editor.document().meta.tags.is_empty());
    assert!(!state.editor.can_undo());
    assert!(mock.lock().journal.is_empty());

    // 非法命令（块不存在）：事件到达即丢弃
    let mut invalid = ai_test_proposal();
    invalid.commands = vec![Command::SetBlockKind {
        block: BlockId(999),
        kind: BlockKind::Heading(2),
    }];
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id,
            proposal: invalid,
        }],
    );
    assert!(state.ai_proposal.is_none(), "非法提案不应打开确认卡片");
    assert_eq!(state.editor.document_revision(), revision);
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("AI 建议无效")),
        "应提示无效建议: {:?}",
        state.toasts
    );
}

#[test]
fn stale_ai_proposal_is_rejected_without_change() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id,
            proposal: ai_test_proposal(),
        }],
    );
    // 提案生成后文档被编辑（revision 变化）
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "x".to_owned(),
        }])
        .unwrap();
    let revision = state.editor.document_revision();
    let err = state.accept_ai_proposal().unwrap_err();
    assert!(err.to_string().contains("过期"), "err={err}");
    assert_eq!(state.editor.document_revision(), revision);
    assert_eq!(state.editor.document().blocks[0].kind, BlockKind::Paragraph);
    assert!(state.editor.document().meta.tags.is_empty());
    assert!(state.ai_proposal.is_none());
}

#[test]
fn ai_proposal_diff_card_renders_and_accept_button_applies() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id,
            proposal: ai_test_proposal(),
        }],
    );
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_texts(shape, out);
                }
            }
            _ => {}
        }
    }
    fn run_texts(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
    ) -> Vec<(String, Pos2)> {
        let mut texts = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        texts
    }

    let texts = run_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.contains("规范标题层级")),
        "texts={flat:?}"
    );
    assert!(flat.contains(&"类型变更"), "texts={flat:?}");
    assert!(
        flat.iter().any(|text| text.contains("H2：a.md")),
        "texts={flat:?}"
    );
    assert!(flat.contains(&"接受建议"), "texts={flat:?}");
    assert!(flat.contains(&"拒绝"), "texts={flat:?}");

    let pos = texts
        .iter()
        .find(|(text, _)| text == "接受建议")
        .map(|(_, pos)| *pos)
        .unwrap();
    let click = pos + Vec2::new(4.0, 6.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click),
                    egui::Event::PointerButton {
                        pos: click,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    assert!(state.ai_proposal.is_none(), "点击接受后应关闭卡片");
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Heading(2)
    );
    assert_eq!(
        state.editor.document().meta.tags,
        vec!["ai-demo".to_owned()]
    );
}

#[test]
fn ai_proposal_unavailable_shows_toast_without_changes() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let revision = state.editor.document_revision();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalUnavailable {
            note_id,
            reason: "没有可应用的演示建议".to_owned(),
        }],
    );
    assert!(state.ai_proposal.is_none());
    assert_eq!(state.editor.document_revision(), revision);
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("AI 建议不可用")),
        "toasts={:?}",
        state.toasts
    );
}

#[test]
fn clip_import_auto_requests_ai_and_pending_proposal_shows_on_open() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let revision = state.editor.document_revision();

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::ClipImported {
            note_id: other_id.clone(),
        }],
    );
    assert!(
        state.submitted.iter().any(|intent| matches!(
            intent,
            Intent::RequestAiProposal {
                note_id,
                auto: true,
                ..
            } if note_id == &other_id
        )),
        "剪藏事件应自动请求 AI 建议: {:?}",
        state.submitted
    );

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: other_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    assert!(state.ai_proposal.is_none(), "非当前笔记的提案不应直接弹出");
    assert!(state.pending_ai_proposals.contains_key(&other_id));
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("打开笔记后查看")),
        "toasts={:?}",
        state.toasts
    );
    assert_eq!(state.editor.document_revision(), revision);
    assert!(!state.dirty);

    let doc = Document {
        meta: Frontmatter {
            id: other_id.clone(),
            ..Default::default()
        },
        blocks: vec![Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "b.md".to_owned(),
        }],
    };
    state.install_note(
        PathBuf::from("/vault/notes/b.md"),
        doc,
        BlockIdAllocator::new(2),
    );
    assert!(state.ai_proposal.is_some(), "打开对应笔记后应展示暂存提案");
    assert!(!state.pending_ai_proposals.contains_key(&other_id));
    assert!(
        state
            .ai_proposal
            .as_ref()
            .is_some_and(|pending| pending.base_revision == state.editor.document_revision())
    );
}

#[test]
fn settings_ai_card_saves_selected_provider() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_settings();
    state.settings_section = SettingsSection::Features;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_texts(shape, out);
                }
            }
            _ => {}
        }
    }
    fn run(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
    ) -> Vec<(String, Pos2)> {
        let mut texts = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        texts
    }
    fn click(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
        target: &str,
    ) {
        let texts = run(ctx, backend, state, screen);
        let pos = texts
            .iter()
            .find(|(text, _)| text == target)
            .map(|(_, pos)| *pos)
            .unwrap_or_else(|| {
                panic!(
                    "找不到按钮文本 {target}: {:?}",
                    texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
                )
            });
        let click = pos + Vec2::new(4.0, 6.0);
        for pressed in [true, false] {
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(click),
                        egui::Event::PointerButton {
                            pos: click,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    focused: true,
                    ..Default::default()
                },
                |ctx| render(ctx, backend, state),
            );
            out.drop_without_applying_deltas();
        }
    }

    let texts = run(&ctx, &backend, &mut state, screen);
    let has = |target: &str| texts.iter().any(|(text, _)| text == target);
    assert!(has("Ollama"), "应渲染 AI 提供方选项");
    assert_eq!(state.ai_config.mode, AiMode::Off);
    click(&ctx, &backend, &mut state, screen, "Ollama");
    assert_eq!(state.ai_config.mode, AiMode::Ollama);
    let pointer = Pos2::new(600.0, 400.0);
    for _ in 0..8 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pointer),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -160.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let texts = run(&ctx, &backend, &mut state, screen);
    assert!(
        texts.iter().any(|(text, _)| text == "保存 AI 设置"),
        "滚动后应渲染保存按钮: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    click(&ctx, &backend, &mut state, screen, "保存 AI 设置");
    let saved = mock
        .lock()
        .saved_ai_config
        .clone()
        .expect("应调用 set_ai_config");
    assert_eq!(saved.mode, AiMode::Ollama);
    assert!(saved.auto_on_clip);
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("AI 设置已保存")),
        "toasts={:?}",
        state.toasts
    );
}

#[test]
fn palette_ai_entry_matches_without_space_and_requests_proposal() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let ctx = egui::Context::default();
    state.palette_open = true;
    state.palette_query = "AI排版".to_owned();
    state.palette_selected = 0;
    for _ in 0..2 {
        let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
            render(ctx, &backend, &mut state);
        });
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(!state.palette_open, "执行 AI 命令后应关闭命令面板");
    assert!(
        state.submitted.iter().any(|intent| matches!(
            intent,
            Intent::RequestAiProposal {
                note_id: id,
                auto: false,
                ..
            } if id == &note_id
        )),
        "应提交 RequestAiProposal: {:?}",
        state.submitted
    );
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("正在生成 AI 排版建议"))
    );
}

#[test]
fn manual_ai_request_failure_sets_persistent_error_banner() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.request_ai_proposal(&backend);
    assert!(state.ai_request.is_some());
    let revision = state.editor.document_revision();

    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalUnavailable {
            note_id,
            reason: "远程 AI 请求失败（HTTP 401：Incorrect API key provided）".to_owned(),
        }],
    );
    assert!(state.ai_request.is_none());
    let banner = state
        .error_message
        .clone()
        .expect("手动请求失败应写入持久错误条");
    assert!(
        banner.contains("HTTP 401") && banner.contains("Incorrect API key provided"),
        "banner={banner}"
    );
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("AI 建议不可用")),
        "toasts={:?}",
        state.toasts
    );
    assert_eq!(state.editor.document_revision(), revision);
    assert!(!state.dirty);
}

#[test]
fn auto_ai_failure_sets_error_banner_but_no_suggestion_does_not() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    state.error_message = None;
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalUnavailable {
            note_id: other_id.clone(),
            reason: "远程 AI 连接失败（请检查网络、代理或服务地址）".to_owned(),
        }],
    );
    assert!(
        state
            .error_message
            .as_deref()
            .is_some_and(|message| message.contains("连接失败"))
    );

    state.error_message = None;
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalUnavailable {
            note_id: other_id,
            reason: "没有可应用的 AI 建议".to_owned(),
        }],
    );
    assert!(
        state.error_message.is_none(),
        "无建议不是错误，不应写持久错误条"
    );
}

#[test]
fn ai_proposal_with_long_diff_text_stays_inside_window() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let long_text = "非常长的剪藏正文段落，用来验证弹窗不会因为单行文本而被撑到整屏。".repeat(8);
    let mut proposal = ai_test_proposal();
    proposal.diff_preview[0].before = long_text.clone();
    proposal.diff_preview[0].after = long_text.clone();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady { note_id, proposal }],
    );
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

    fn collect(shape: &egui::Shape, out: &mut Vec<(String, Pos2, Vec2)>) {
        match shape {
            egui::Shape::Text(text) => {
                out.push((text.galley.text().to_owned(), text.pos, text.galley.size()))
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        texts.clear();
        for clipped in &out.shapes {
            collect(&clipped.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
    }

    // 长文本必须折行：任何文本 shape 都不应超出窗口右边界（也不能把弹窗撑到整屏宽）。
    for (text, pos, size) in &texts {
        assert!(
            pos.x >= -0.5 && pos.x + size.x <= screen.width() + 0.5,
            "文本超出窗口宽度: {text:?} pos={pos:?} size={size:?}"
        );
    }
    let accept = texts
        .iter()
        .find(|(text, _, _)| text == "接受建议")
        .unwrap_or_else(|| {
            panic!(
                "长 diff 时仍应显示接受按钮: {:?}",
                texts.iter().map(|(t, _, _)| t).collect::<Vec<_>>()
            )
        });
    assert!(
        accept.1.x < screen.width() && accept.1.y < screen.height(),
        "接受按钮应在窗口内可见: {:?}",
        accept.1
    );
}

// ---------- M7c：AI 标记 / 右侧面板 / 双校验过期 / 历史 ----------

fn collect_texts_with_pos(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
    match shape {
        egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), text.pos)),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts_with_pos(shape, out);
            }
        }
        _ => {}
    }
}

fn render_texts(
    ctx: &egui::Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
    screen: egui::Rect,
) -> Vec<(String, Pos2)> {
    let mut texts = Vec::new();
    for _ in 0..2 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        out.drop_without_applying_deltas();
    }
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| render(ctx, backend, state),
    );
    for clipped in &out.shapes {
        collect_texts_with_pos(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    texts
}

fn click_text(
    ctx: &egui::Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
    screen: egui::Rect,
    target: &str,
) {
    let texts = render_texts(ctx, backend, state, screen);
    let pos = texts
        .iter()
        .find(|(text, _)| text == target)
        .map(|(_, pos)| *pos)
        .unwrap_or_else(|| {
            panic!(
                "找不到按钮文本 {target}: {:?}",
                texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
            )
        });
    let click = pos + Vec2::new(4.0, 6.0);
    for pressed in [true, false] {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click),
                    egui::Event::PointerButton {
                        pos: click,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        out.drop_without_applying_deltas();
    }
}

#[test]
fn ai_proposal_accept_writes_markers_history_journal_and_undo() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    state.accept_ai_proposal().unwrap();
    assert_eq!(
        state.editor.document().blocks[0].text,
        "a.md<!-- karst:ai -->",
        "接受的 AI 修改块应追加标记"
    );
    assert!(
        state
            .ai_proposal_history
            .iter()
            .any(|entry| entry.note_id == note_id && entry.status == AiProposalStatus::Accepted),
        "history={:?}",
        state.ai_proposal_history
    );
    assert!(
        !state.pending_ai_proposals.contains_key(&note_id),
        "接受后不能同时留在 pending"
    );

    // journal 批次包含标记命令（回放可重现）
    super::persistence::record_journal_batches(&backend, &mut state);
    let journal = mock.lock().journal.clone();
    assert!(
        journal.iter().any(|(id, cmds)| id == &note_id
            && cmds.iter().any(|cmd| matches!(
                cmd,
                Command::InsertText { text, .. } if text == "<!-- karst:ai -->"
            ))),
        "journal 应记录标记命令: {journal:?}"
    );

    // 一次撤销恢复无标记原文
    state.editor.undo().unwrap();
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
    // 重做恢复标记
    state.editor.redo().unwrap();
    assert_eq!(
        state.editor.document().blocks[0].text,
        "a.md<!-- karst:ai -->"
    );

    // 再次接受针对当前内容的新提案不会产生重复标记
    let mut second = ai_test_proposal();
    second.commands = vec![Command::SetBlockKind {
        block: BlockId(1),
        kind: BlockKind::Heading(3),
    }];
    second.base_content_hash = karst_core::document_content_hash(state.editor.document());
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: second,
        }],
    );
    state.accept_ai_proposal().unwrap();
    assert_eq!(
        state.editor.document().blocks[0].text,
        "a.md<!-- karst:ai -->",
        "连续 AI 修改只保留一个标记"
    );
    assert_eq!(
        state.editor.document().blocks[0].kind,
        BlockKind::Heading(3)
    );
}

#[test]
fn ai_proposal_stale_by_content_hash_is_marked_expired_and_accept_errors() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    // 先编辑文档（revision 与内容哈希都变化），再到达提案
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "x".to_owned(),
        }])
        .unwrap();
    let before = state.editor.document().clone();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    // 结构合法 → 仍展示卡片（过期标注），不是静默丢弃
    let pending = state.ai_proposal.clone().expect("过期提案仍应展示卡片");
    assert!(
        state.ai_proposal_is_stale(&pending),
        "内容哈希不一致应标为过期"
    );
    let err = state.accept_ai_proposal().unwrap_err();
    assert!(err.to_string().contains("过期"), "err={err}");
    assert_eq!(state.editor.document(), &before, "过期提案不得改动文档");
    assert!(
        state
            .ai_proposal_history
            .iter()
            .any(|entry| entry.note_id == note_id && entry.status == AiProposalStatus::Expired),
        "history={:?}",
        state.ai_proposal_history
    );
}

#[test]
fn ai_proposal_invalid_batch_is_recorded_in_history_not_silently_dropped() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let mut invalid = ai_test_proposal();
    invalid.commands = vec![Command::SetBlockKind {
        block: BlockId(999),
        kind: BlockKind::Heading(2),
    }];
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: invalid,
        }],
    );
    assert!(state.ai_proposal.is_none());
    assert!(
        state
            .ai_proposal_history
            .iter()
            .any(|entry| entry.note_id == note_id && entry.status == AiProposalStatus::Invalid),
        "history={:?}",
        state.ai_proposal_history
    );
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("AI 建议无效"))
    );
}

#[test]
fn ai_history_capacity_and_pending_history_exclusivity() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    for _ in 0..25 {
        state.handle_backend_events(
            &backend,
            vec![BackendEvent::AiProposalReady {
                note_id: note_id.clone(),
                proposal: ai_test_proposal(),
            }],
        );
        assert!(state.ai_proposal.is_some());
        assert!(!state.pending_ai_proposals.contains_key(&note_id));
        state.reject_ai_proposal();
        assert!(state.ai_proposal.is_none());
        assert!(!state.pending_ai_proposals.contains_key(&note_id));
    }
    assert_eq!(
        state.ai_proposal_history.len(),
        super::AI_PROPOSAL_HISTORY_CAPACITY,
        "历史容量应为 20"
    );
    assert!(
        state
            .ai_proposal_history
            .iter()
            .all(|entry| entry.status == AiProposalStatus::Rejected)
    );
}

#[test]
fn manual_ai_request_carries_editor_snapshot() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    // 模拟未保存编辑：编辑器中内容与磁盘不同
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 4,
            },
            text: " 未保存".to_owned(),
        }])
        .unwrap();
    state.request_ai_proposal(&backend);
    let intent = state
        .submitted
        .iter()
        .rev()
        .find(|intent| matches!(intent, Intent::RequestAiProposal { .. }))
        .cloned()
        .expect("应提交 RequestAiProposal");
    match intent {
        Intent::RequestAiProposal {
            note_id: id,
            auto,
            snapshot,
        } => {
            assert_eq!(id, note_id);
            assert!(!auto);
            let snapshot = snapshot.expect("手动请求应携带编辑器快照");
            assert_eq!(snapshot.blocks[0].text, "a.md 未保存");
            assert_eq!(snapshot.meta.id, note_id, "快照应属于当前笔记");
        }
        _ => unreachable!(),
    }
}

#[test]
fn right_panel_renders_current_note_proposals_and_request_button() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.right_panel_open = true;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));

    // 无提案时：显示面板标题、请求按钮与空态
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(flat.contains(&"AI 提案"), "texts={flat:?}");
    assert!(flat.contains(&"请求 AI 建议"), "texts={flat:?}");

    // 点击手动请求按钮 → 提交 snapshot 意图
    click_text(&ctx, &backend, &mut state, screen, "请求 AI 建议");
    assert!(
        state.submitted.iter().any(|intent| matches!(
            intent,
            Intent::RequestAiProposal {
                auto: false,
                snapshot: Some(_),
                ..
            }
        )),
        "submitted={:?}",
        state.submitted
    );

    // 过期提案：面板标“已过期”，卡片同样标过期
    let note_id = state.current_note_id.clone().unwrap();
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "x".to_owned(),
        }])
        .unwrap();
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id,
            proposal: ai_test_proposal(),
        }],
    );
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.contains("已过期")),
        "面板/卡片应标注已过期: {flat:?}"
    );
}

#[test]
fn right_panel_filters_to_current_note_and_has_palette_marker_removal() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let mut other = ai_test_proposal();
    other.summary = "其他笔记的提案摘要".to_owned();
    state.record_ai_history(other_id, &other, AiProposalStatus::Rejected);
    let mut mine = ai_test_proposal();
    mine.summary = "当前笔记的提案摘要".to_owned();
    state.record_ai_history(note_id.clone(), &mine, AiProposalStatus::Accepted);

    state.right_panel_open = true;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let all = texts
        .iter()
        .map(|(t, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("|");
    assert!(all.contains("当前笔记的提案摘要"), "{all}");
    assert!(!all.contains("其他笔记的提案摘要"), "{all}");

    // 命令面板移除当前笔记 AI 标记
    state
        .editor
        .apply_batch(vec![Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 4,
            },
            text: "<!-- karst:ai -->".to_owned(),
        }])
        .unwrap();
    assert_eq!(
        state.editor.document().blocks[0].text,
        "a.md<!-- karst:ai -->"
    );
    state.palette_open = true;
    state.palette_query = "移除".to_owned();
    state.palette_selected = 0;
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.editor.document().blocks[0].text, "a.md");
    assert!(state.dirty);
    super::persistence::record_journal_batches(&backend, &mut state);
    let journal = mock.lock().journal.clone();
    assert!(
        journal.iter().any(|(id, cmds)| id == &note_id
            && cmds.iter().any(|cmd| matches!(
                cmd,
                Command::DeleteRange { start, end }
                    if start.block == BlockId(1)
                        && start.offset == 4
                        && end.block == BlockId(1)
                        && end.offset == 4 + "<!-- karst:ai -->".chars().count()
            ))),
        "移除标记应写入 journal: {journal:?}"
    );
    state.editor.undo().unwrap();
    assert_eq!(
        state.editor.document().blocks[0].text,
        "a.md<!-- karst:ai -->"
    );
}

#[test]
fn right_panel_regenerate_for_expired_history_requests_new_snapshot() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let note_id = state.current_note_id.clone().unwrap();
    let mut expired = ai_test_proposal();
    expired.summary = "过期提案".to_owned();
    state.record_ai_history(note_id.clone(), &expired, AiProposalStatus::Expired);
    state.right_panel_open = true;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.contains("过期提案")),
        "面板应显示过期历史: {flat:?}"
    );
    assert!(flat.iter().any(|text| text.contains("已过期")), "{flat:?}");
    click_text(&ctx, &backend, &mut state, screen, "重新生成");
    assert!(
        state.submitted.iter().any(|intent| matches!(
            intent,
            Intent::RequestAiProposal {
                note_id: id,
                auto: false,
                snapshot: Some(_),
            } if id == &note_id
        )),
        "重新生成应以当前文档快照发起手动请求: {:?}",
        state.submitted
    );
    assert!(
        state
            .toasts
            .iter()
            .any(|toast| toast.message.contains("正在生成 AI 排版建议"))
    );
}

#[test]
fn right_panel_shortcut_and_session_roundtrip() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/a.md")),
            right_panel_open: true,
            ..SessionState::default()
        });
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert!(state.right_panel_open, "session 应恢复右侧面板展开状态");
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    let toggle = |ctx: &egui::Context, state: &mut UiState| {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: Key::Backslash,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::COMMAND
                    },
                }],
                focused: true,
                ..Default::default()
            },
            |ctx| render(ctx, &backend, state),
        );
        out.drop_without_applying_deltas();
    };
    toggle(&ctx, &mut state);
    assert!(!state.right_panel_open, "Ctrl/Cmd+Shift+\\ 应折叠右侧面板");
    toggle(&ctx, &mut state);
    assert!(state.right_panel_open, "再次按下应展开");
    state.flush(&backend).unwrap();
    let saved = mock.lock().saved_session.clone().unwrap();
    assert!(saved.right_panel_open, "flush 应写入 right_panel_open");
}

// ---------- 命令面板：仅按查询搜索笔记 + 限量 + 截断 ----------

#[test]
fn palette_empty_query_lists_commands_only() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_palette();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.starts_with("新建笔记")),
        "空查询应显示命令: {flat:?}"
    );
    assert!(
        !flat.iter().any(|text| text.starts_with("打开笔记：")),
        "空查询不应罗列全部笔记: {flat:?}"
    );
    assert!(
        flat.iter()
            .any(|text| text.contains("输入关键词可搜索笔记")),
        "应提示输入关键词搜索笔记: {flat:?}"
    );
}

#[test]
fn palette_note_search_caps_matches_and_truncates_long_titles() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/active.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("doc"), BlockIdAllocator::new(5)))
        }));
        inner.first = Some(Box::new(|| Ok(PathBuf::from("/vault/notes/active.md"))));
        for index in 0..25 {
            inner.note_list.push(NoteSummary {
                id: NoteId::parse(&format!("{index:032x}")).unwrap(),
                title: format!(
                    "周报第{index:02}篇：一个非常非常长的笔记标题用于验证命令面板截断与数量限制"
                ),
                path: PathBuf::from(format!("/vault/notes/note-{index}.md")),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
                tags: Vec::new(),
                notebook: None,
            });
        }
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_palette();
    state.palette_query = "周报".to_owned();
    state.palette_selected = 0;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let note_entries: Vec<&str> = texts
        .iter()
        .map(|(t, _)| t.as_str())
        .filter(|text| text.starts_with("打开笔记："))
        .collect();
    assert_eq!(
        note_entries.len(),
        8,
        "最多显示 8 篇匹配笔记: {note_entries:?}"
    );
    assert!(
        note_entries.iter().all(|text| text.ends_with('…')),
        "超长笔记标题应截断: {note_entries:?}"
    );
    assert!(
        note_entries.iter().all(|text| text.chars().count() <= 60),
        "截断后的标签长度应受控: {note_entries:?}"
    );
    let all = texts
        .iter()
        .map(|(t, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("|");
    assert!(
        all.contains("还有 17 篇匹配笔记"),
        "应提示剩余匹配数量: {all}"
    );
}

#[test]
fn palette_note_query_matches_notebook_name() {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.note_list[1].title = "项目计划".to_owned();
        inner.note_list[1].notebook = Some("工作".to_owned());
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.open_palette();
    state.palette_query = "工作".to_owned();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    assert!(
        texts
            .iter()
            .any(|(text, _)| text.starts_with("打开笔记：") && text.contains("工作 / 项目计划")),
        "输入笔记本名应匹配该笔记本下的笔记: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
}

// ---------- AI 生成中持续 UI 指示 ----------

#[test]
fn ai_generating_indicator_persists_until_request_finishes() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.right_panel_open = true;
    let note_id = state.current_note_id.clone().unwrap();
    let other_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));

    // 手动请求：进入生成中，顶栏与右侧面板都显示持续指示
    state.request_ai_proposal(&backend);
    assert!(state.ai_inflight.contains(&note_id));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.contains("AI 生成中…")),
        "顶栏应显示持续生成中指示: {flat:?}"
    );
    assert!(
        flat.iter()
            .any(|text| text.contains("正在为当前笔记生成 AI 建议")),
        "面板应显示当前笔记生成中状态: {flat:?}"
    );
    assert!(
        flat.contains(&"正在生成…"),
        "生成中按钮应显示进行时文案: {flat:?}"
    );
    assert!(
        !flat.contains(&"请求 AI 建议"),
        "生成中不应再显示可点击的请求按钮: {flat:?}"
    );

    // 请求结束（即使静默结束）：指示消失、按钮恢复
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiRequestFinished {
            note_id: note_id.clone(),
        }],
    );
    assert!(!state.ai_inflight.contains(&note_id));
    assert!(state.ai_request.is_none());
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        !flat.iter().any(|text| text.contains("AI 生成中")),
        "结束后不应继续显示生成中: {flat:?}"
    );
    assert!(flat.contains(&"请求 AI 建议"), "结束后按钮应恢复: {flat:?}");

    // 剪藏自动请求（非当前笔记）：顶栏仍显示生成中，面板提示其他笔记
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::ClipImported {
            note_id: other_id.clone(),
        }],
    );
    assert!(state.ai_inflight.contains(&other_id));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        flat.iter().any(|text| text.contains("AI 生成中…")),
        "自动请求也应显示生成中: {flat:?}"
    );
    assert!(
        flat.iter()
            .any(|text| text.contains("正在为其他 1 篇笔记生成 AI 建议")),
        "面板应提示其他笔记正在生成: {flat:?}"
    );

    // 自动请求结束：清除
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiRequestFinished {
            note_id: other_id.clone(),
        }],
    );
    assert!(state.ai_inflight.is_empty());
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let flat: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(!flat.iter().any(|text| text.contains("AI 生成中")));

    // AiProposalReady 同样清除生成中状态
    state.request_ai_proposal(&backend);
    assert!(state.ai_inflight.contains(&note_id));
    state.handle_backend_events(
        &backend,
        vec![BackendEvent::AiProposalReady {
            note_id: note_id.clone(),
            proposal: ai_test_proposal(),
        }],
    );
    assert!(!state.ai_inflight.contains(&note_id), "Ready 应清除生成中");
    assert!(state.ai_proposal.is_some());
}

#[test]
fn palette_can_toggle_right_ai_panel() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    assert!(!state.right_panel_open, "AI 面板默认折叠");
    state.open_palette();
    state.palette_query = "AI 提案面板".to_owned();
    state.palette_selected = 0;
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert!(state.right_panel_open, "命令面板应能打开右侧 AI 面板");
    let _ = render_texts(&ctx, &backend, &mut state, screen);
}

// ---------- 搜索 @笔记本 / #标签（AND）+ 自动补全 + 侧栏标签滚动 ----------

fn setup_search_notes() -> Arc<MockBackend> {
    let mock = mock_with_two_notes();
    {
        let mut inner = mock.lock();
        inner.note_list[0].title = "笔记甲".to_owned();
        inner.note_list[0].notebook = Some("工作".to_owned());
        inner.note_list[0].tags = vec!["a".to_owned(), "b".to_owned()];
        inner.note_list[1].title = "笔记乙".to_owned();
        inner.note_list[1].notebook = Some("工作".to_owned());
        inner.note_list[1].tags = vec!["a".to_owned(), "设计".to_owned()];
        inner.notebooks = vec![karst_core::NotebookInfo {
            name: "工作".to_owned(),
            icon: "folder".to_owned(),
        }];
    }
    mock
}

#[test]
fn search_filter_only_uses_metadata_and_tags_all_must_match() {
    let mock = setup_search_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    state.search_open = true;

    state.search_query = "#a #b".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let results = state
        .search_results
        .clone()
        .expect("仅过滤条件应直接得到结果");
    assert_eq!(results.len(), 1, "多个 #标签 应 AND: {results:?}");
    assert_eq!(results[0].title, "笔记甲");

    state.search_query = "@工作 #a".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(state.search_results.as_ref().unwrap().len(), 2);

    state.search_query = "@未分类".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(
        state.search_results.as_ref().unwrap().is_empty(),
        "两篇笔记都在“工作”笔记本，@未分类 应无结果"
    );
    // 无关键词的过滤不需要请求后端全文搜索
    assert!(
        !state
            .submitted
            .iter()
            .any(|intent| matches!(intent, Intent::Search { .. })),
        "仅过滤条件不应提交 Intent::Search"
    );
}

#[test]
fn search_keyword_with_filters_sends_allowed_note_ids() {
    let mock = setup_search_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    state.search_open = true;
    state.search_query = "#b hello @工作".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let intent = state
        .submitted
        .iter()
        .rev()
        .find(|intent| matches!(intent, Intent::Search { .. }))
        .cloned()
        .expect("应提交过滤后的全文搜索");
    match intent {
        Intent::Search {
            query,
            allowed_note_ids,
            ..
        } => {
            assert_eq!(query, "hello", "关键词应剥离 @/# 过滤 token");
            let ids = allowed_note_ids.expect("有过滤条件时应携带白名单");
            assert_eq!(
                ids,
                vec![NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap()],
                "只有同时满足 @工作 与 #b 的笔记"
            );
        }
        _ => unreachable!(),
    }

    // 过滤白名单为空：不请求后端，直接空结果
    state.submitted.clear();
    state.search_query = "@不存在 hello".to_owned();
    state.search_deadline = Some(Instant::now() - Duration::from_millis(1));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(
        !state
            .submitted
            .iter()
            .any(|intent| matches!(intent, Intent::Search { .. }))
    );
    assert!(state.search_results.as_ref().unwrap().is_empty());
}

#[test]
fn search_completion_popup_completes_tag_and_notebook() {
    let mock = setup_search_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    state.search_open = true;
    state.search_query = "#设".to_owned();

    // 第一帧创建搜索框，第二帧前请求焦点，使补全弹窗出现
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
    let mut out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    // 新 Area 首帧只注册图层，下一帧才真正绘制
    out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_texts_with_pos(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(state.search_focused, "搜索框应持有焦点");
    assert!(
        texts.iter().any(|(t, _)| t == "#设计"),
        "输入 #设 应弹出标签补全候选: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    assert!(
        !texts.iter().any(|(t, _)| t == "#rust"),
        "不匹配前缀的标签不应出现"
    );

    // Enter 接受补全：替换为 "#设计 " 并触发搜索
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.search_query, "#设计 ", "Enter 应补全标签并加空格");
    assert!(state.search_deadline.is_some(), "补全后应触发搜索防抖");

    // 笔记本补全：输入 @工，Tab 接受
    state.search_deadline = None;
    state.search_query = "@工".to_owned();
    state.search_completion_dismissed = false;
    let _ = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    let mut out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    let mut texts = Vec::new();
    for clipped in &out.shapes {
        collect_texts_with_pos(&clipped.shape, &mut texts);
    }
    out.drop_without_applying_deltas();
    assert!(
        texts.iter().any(|(t, _)| t == "@工作"),
        "输入 @工 应弹出笔记本补全候选: {:?}",
        texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.search_query, "@工作 ", "Tab 应补全笔记本并加空格");
}

#[test]
fn sidebar_many_tags_scroll_while_all_notes_row_stays_fixed() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/active.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("doc"), BlockIdAllocator::new(5)))
        }));
        inner.first = Some(Box::new(|| Ok(PathBuf::from("/vault/notes/active.md"))));
        for index in 0..30 {
            inner.note_list.push(NoteSummary {
                id: NoteId::parse(&format!("{:032x}", index + 1)).unwrap(),
                title: format!("笔记{index:02}"),
                path: PathBuf::from(format!("/vault/notes/n-{index}.md")),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
                tags: vec![format!("tag{index:02}")],
                notebook: None,
            });
        }
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let find = |name: &str| {
        texts
            .iter()
            .find(|(t, _)| t == name)
            .map(|(_, p)| *p)
            .unwrap_or_else(|| panic!("找不到文本 {name}"))
    };
    let all_pos = find("全部笔记");
    let first_tag = find("tag00");
    let tag_positions = |texts: &[(String, Pos2)]| -> Vec<(String, f32)> {
        texts
            .iter()
            .filter(|(text, _)| text.starts_with("tag") && text.len() == 5)
            .map(|(text, pos)| (text.clone(), pos.y))
            .collect()
    };
    let before_tags = tag_positions(&texts);
    assert!(
        before_tags.len() < 30,
        "虚拟化后不应一次渲染全部标签: {}",
        before_tags.len()
    );
    // 在标签行上滚动滚轮
    let pointer = first_tag + Vec2::new(20.0, 6.0);
    for _ in 0..3 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pointer),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -120.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let find_after = |name: &str| {
        texts
            .iter()
            .find(|(t, _)| t == name)
            .map(|(_, p)| *p)
            .unwrap_or_else(|| panic!("找不到文本 {name}"))
    };
    assert!(
        (find_after("全部笔记").y - all_pos.y).abs() < 0.5,
        "“全部笔记”行应固定不随标签滚动"
    );
    let after_tags = tag_positions(&texts);
    let max_before = before_tags
        .iter()
        .filter_map(|(tag, _)| tag[3..].parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    assert!(
        after_tags.iter().any(|(tag, _)| {
            tag[3..]
                .parse::<usize>()
                .is_ok_and(|index| index > max_before)
        }),
        "标签列表应可独立滚动并显示后续标签: before={before_tags:?} after={after_tags:?}"
    );
}

// ---------- 侧栏 SidebarModel 缓存与虚拟化（评审后第一批） ----------

#[test]
fn sidebar_model_cache_hits_and_invalidates_on_filter_collapse_and_note_list() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));

    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let builds = state.sidebar_model_build_count;
    assert_eq!(builds, 1, "首次渲染应构建 SidebarModel");
    let model = state.sidebar_model_snapshot().expect("模型应存在");
    assert_eq!(model.total_notes, 2);
    assert_eq!(model.rows.len(), 3, "未分类标题 + 2 篇笔记");
    assert!(model.unique_tags.contains(&"rust".to_owned()));

    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.sidebar_model_build_count, builds,
        "输入不变时应命中缓存、不重复构建"
    );

    state.tags_filter.push("rust".to_owned());
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let builds = state.sidebar_model_build_count;
    assert_eq!(builds, 2, "tags_filter 变化应重建模型");
    let model = state.sidebar_model_snapshot().expect("模型应存在");
    assert_eq!(model.rows.len(), 2, "过滤后只剩未分类标题 + 1 篇命中笔记");
    let filtered_notes = model
        .rows
        .iter()
        .filter(|row| matches!(&row.kind, super::sidebar_model::SidebarRowKind::Note { .. }))
        .count();
    assert_eq!(filtered_notes, 1, "只有带 rust 标签的笔记应保留");

    state.collapsed_notebooks.insert(String::new());
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let builds = state.sidebar_model_build_count;
    assert_eq!(builds, 3, "collapsed_notebooks 变化应重建 flat_rows");
    let model = state.sidebar_model_snapshot().expect("模型应存在");
    assert_eq!(model.rows.len(), 1, "折叠后只保留未分类标题行");
    assert!(matches!(
        model.rows[0].kind,
        super::sidebar_model::SidebarRowKind::Notebook { .. }
    ));

    // 模拟 NoteList 事件（note_list 写入点）→ revision 递增并重建模型。
    let new_note = NoteSummary {
        id: NoteId::parse("22222222222222222222222222222222").unwrap(),
        title: "新笔记".to_owned(),
        path: PathBuf::from("/vault/notes/new.md"),
        updated: karst_core::parse_rfc3339_utc("2026-12-20T15:00:00Z").unwrap(),
        tags: vec!["rust".to_owned()],
        notebook: None,
    };
    let mut notes = state.note_list.clone();
    notes.push(new_note);
    state.handle_backend_events(&backend, vec![BackendEvent::NoteList(notes)]);
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(
        state.sidebar_model_build_count > builds,
        "note_list 变化应触发模型重建"
    );
}

#[test]
fn sidebar_virtualization_renders_only_visible_rows() {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        inner.session = Some(SessionState {
            active_note_path: Some(PathBuf::from("/vault/notes/active.md")),
            ..SessionState::default()
        });
        inner.open = Some(Box::new(|_| {
            Ok((sample_doc("doc"), BlockIdAllocator::new(5)))
        }));
        inner.first = Some(Box::new(|| Ok(PathBuf::from("/vault/notes/active.md"))));
        inner.notebooks = vec![karst_core::NotebookInfo {
            name: "工作".to_owned(),
            icon: "folder".to_owned(),
        }];
        for index in 0..200 {
            inner.note_list.push(NoteSummary {
                id: NoteId::parse(&format!("{:032x}", index + 1)).unwrap(),
                title: format!("笔记{index:03}"),
                path: PathBuf::from(format!("/vault/notes/work-{index}.md")),
                updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
                tags: vec![format!("标签{index:03}")],
                notebook: Some("工作".to_owned()),
            });
        }
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let model = state.sidebar_model_snapshot().expect("模型应存在");
    assert_eq!(model.rows.len(), 201, "工作标题 + 200 篇笔记");
    assert!(
        model.total_height > 6_000.0,
        "虚拟化内容总高应覆盖全部行: {}",
        model.total_height
    );
    let rendered_notes = texts
        .iter()
        .filter(|(text, _)| text.starts_with("笔记") && text.len() == 5)
        .count();
    assert!(
        rendered_notes < 50,
        "笔记树只应渲染视口内的笔记行，实际渲染 {rendered_notes} 行"
    );
    assert!(texts.iter().any(|(text, _)| text == "笔记000"));
    assert!(
        !texts.iter().any(|(text, _)| text == "笔记199"),
        "视口外的笔记行不应被构造/绘制"
    );
    let rendered_tags = texts
        .iter()
        .filter(|(text, _)| text.starts_with("标签") && text.len() == 5)
        .count();
    assert!(
        rendered_tags < 50,
        "标签区也应按视口虚拟化，实际渲染 {rendered_tags} 行"
    );
}

// ---------- 搜索键盘导航 / 命中高亮 / 过滤 chip（评审后第二批 A） ----------

#[test]
fn search_highlight_ranges_are_case_insensitive_and_merged() {
    let ranges = super::sidebar::search_highlight_ranges(
        "Hello world, hello Rust",
        &["hello".to_owned(), "rust".to_owned()],
    );
    assert_eq!(ranges, vec![(0, 5), (13, 18), (19, 23)]);
    assert!(
        super::sidebar::search_highlight_ranges("abc", &[" ".to_owned()]).is_empty(),
        "空/空白词不应产生高亮"
    );
}

#[test]
fn search_result_keyboard_navigation_opens_selected_and_escape_closes() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.search_open = true;
    state.search_query = "hello".to_owned();
    state.search_deadline = None;
    let hit = |id: &str, path: &str, title: &str| karst_core::SearchHit {
        note_id: NoteId::parse(id).unwrap(),
        path: PathBuf::from(path),
        title: title.to_owned(),
        snippet: "hello snippet".to_owned(),
        score: 0.0,
    };
    state.search_results = Some(vec![
        hit(
            "9f2c7a1b4e8d4f60a3c5b7d9e1f20304",
            "/vault/notes/a.md",
            "笔记甲",
        ),
        hit(
            "11111111111111111111111111111111",
            "/vault/notes/b.md",
            "笔记乙",
        ),
    ]);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(state.search_focused, "搜索框应聚焦");

    fn press_key(
        ctx: &egui::Context,
        backend: &Arc<dyn Backend>,
        state: &mut UiState,
        screen: egui::Rect,
        press: egui::Key,
    ) {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::Key {
                    key: press,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| render(ctx, backend, state),
        );
        out.drop_without_applying_deltas();
    }
    press_key(&ctx, &backend, &mut state, screen, egui::Key::ArrowDown);
    assert_eq!(state.search_result_selected, 1);
    press_key(&ctx, &backend, &mut state, screen, egui::Key::ArrowUp);
    assert_eq!(state.search_result_selected, 0);
    press_key(&ctx, &backend, &mut state, screen, egui::Key::ArrowDown);
    press_key(&ctx, &backend, &mut state, screen, egui::Key::Enter);
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md")),
        "Enter 应打开当前选中的搜索结果"
    );

    // 重新打开搜索并验证 Esc 关闭搜索、清空查询/结果。
    state.search_open = true;
    state.search_query = "hello".to_owned();
    state.search_results = Some(vec![hit(
        "11111111111111111111111111111111",
        "/vault/notes/b.md",
        "笔记乙",
    )]);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    press_key(&ctx, &backend, &mut state, screen, egui::Key::Escape);
    assert!(!state.search_open, "Esc 应关闭搜索框");
    assert!(state.search_query.is_empty(), "Esc 应清空查询");
    assert!(state.search_results.is_none(), "Esc 应清空结果");
}

#[test]
fn search_filter_chips_render_and_click_removes_filter() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.search_open = true;
    state.search_query = "#rust hello".to_owned();
    state.search_deadline = None;
    state.search_results = Some(vec![karst_core::SearchHit {
        note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        path: PathBuf::from("/vault/notes/a.md"),
        title: "笔记甲".to_owned(),
        snippet: "hello".to_owned(),
        score: 0.0,
    }]);
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    assert!(
        texts.iter().any(|(text, _)| text == "标签: rust ×"),
        "应渲染标签过滤 chip"
    );
    click_text(&ctx, &backend, &mut state, screen, "标签: rust ×");
    assert_eq!(
        state.search_query, "hello",
        "点击 chip 应只移除对应过滤条件"
    );
}

// ---------- 标准链接 / #标签点击（评审后第二批 A） ----------

#[test]
fn open_link_request_allows_safe_schemes_and_rejects_dangerous_ones() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let host = host();
    let mut state = init(&backend, host.clone());
    state.open_link_request(&backend, "https://example.com/path");
    state.open_link_request(&backend, "mailto:user@example.com");
    assert_eq!(
        *host.opened_urls.lock().expect("锁可用"),
        vec![
            "https://example.com/path".to_owned(),
            "mailto:user@example.com".to_owned()
        ]
    );
    state.open_link_request(&backend, "javascript:alert(1)");
    assert_eq!(
        host.opened_urls.lock().expect("锁可用").len(),
        2,
        "危险 scheme 不得调用 WindowHost::open_url"
    );
    assert!(
        state
            .toasts
            .iter()
            .rev()
            .any(|toast| toast.message.contains("已拒绝不安全的链接")),
        "危险 scheme 应给出 Toast"
    );
}

#[test]
fn open_link_request_relative_md_switches_note_without_opening_url() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let host = host();
    let mut state = init(&backend, host.clone());
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/a.md"))
    );
    state.open_link_request(&backend, "b.md");
    assert_eq!(
        state.current_note_path.as_deref(),
        Some(Path::new("/vault/notes/b.md")),
        "相对 .md 应走内部 switch_note 而不是外部打开"
    );
    assert!(
        host.opened_urls.lock().expect("锁可用").is_empty(),
        "内部笔记跳转不应调用系统 open_url"
    );
}

#[test]
fn toggle_tag_filter_adds_and_removes_tag_multiselect() {
    let mock = mock_with_two_notes();
    let backend: Arc<dyn Backend> = mock.clone();
    let mut state = init(&backend, host());
    state.toggle_tag_filter("rust");
    assert_eq!(state.tags_filter, vec!["rust".to_owned()]);
    state.toggle_tag_filter("#设计");
    assert_eq!(
        state.tags_filter,
        vec!["rust".to_owned(), "设计".to_owned()]
    );
    state.toggle_tag_filter("rust");
    assert_eq!(state.tags_filter, vec!["设计".to_owned()]);
}

// ---------- 文内查找替换（评审后第二批 A） ----------

fn state_with_find_blocks(blocks: Vec<Block>) -> (UiState, Arc<MockBackend>) {
    let mock = Arc::new(MockBackend::new());
    {
        let mut inner = mock.lock();
        let path = PathBuf::from("/vault/notes/find.md");
        inner.session = Some(SessionState {
            active_note_path: Some(path.clone()),
            ..SessionState::default()
        });
        let blocks_for_open = blocks.clone();
        inner.open = Some(Box::new(move |_| {
            let meta = Frontmatter {
                id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
                ..Frontmatter::default()
            };
            Ok((
                Document {
                    meta,
                    blocks: blocks_for_open.clone(),
                },
                BlockIdAllocator::new(20),
            ))
        }));
        inner.first = Some(Box::new(move || Ok(PathBuf::from("/vault/notes/find.md"))));
        inner.note_list = vec![NoteSummary {
            id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
            title: "find".to_owned(),
            path: PathBuf::from("/vault/notes/find.md"),
            updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
            tags: vec![],
            notebook: None,
        }];
    }
    let backend: Arc<dyn Backend> = mock.clone();
    let state = init(&backend, host());
    (state, mock)
}

#[test]
fn find_matches_scan_blocks_respect_case_and_do_not_cross_blocks() {
    let meta = Frontmatter {
        id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        ..Frontmatter::default()
    };
    let doc = Document {
        meta,
        blocks: vec![
            Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "Hello world hello".to_owned(),
            },
            Block {
                id: BlockId(2),
                kind: BlockKind::Paragraph,
                text: "say hello".to_owned(),
            },
            Block {
                id: BlockId(3),
                kind: BlockKind::Paragraph,
                text: "wor\nsay".to_owned(),
            },
        ],
    };
    let insensitive = super::find::find_matches_in_document(&doc, "hello", false);
    assert_eq!(insensitive.len(), 3);
    assert_eq!(
        insensitive[0],
        super::find::FindMatch {
            block: BlockId(1),
            start: 0,
            end: 5
        }
    );
    assert_eq!(
        insensitive[1],
        super::find::FindMatch {
            block: BlockId(1),
            start: 12,
            end: 17
        }
    );
    assert_eq!(insensitive[2].block, BlockId(2));
    let sensitive = super::find::find_matches_in_document(&doc, "Hello", true);
    assert_eq!(sensitive.len(), 1, "大小写敏感只匹配 Hello");
    assert!(
        super::find::find_matches_in_document(&doc, "hello\nsay", false).is_empty(),
        "匹配不应跨块边界的隐式换行"
    );
    assert!(
        super::find::find_matches_in_document(&doc, "wor\nsay", false).len() == 1,
        "同一块内可跨行匹配"
    );
}

#[test]
fn find_open_navigation_wraps_and_close_restores_cursor() {
    let (mut state, _mock) = state_with_find_blocks(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "hello world".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "say hello".to_owned(),
        },
    ]);
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(2),
            offset: 2,
        }),
        selection: None,
    });
    state.open_find(false);
    state.find_query = "hello".to_owned();
    state.ensure_find_matches();
    assert_eq!(state.find_matches.len(), 2);
    assert_eq!(state.find_current, 0);
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        }),
        "查询变化应跳到第一处匹配"
    );
    state.find_next(true);
    assert_eq!(state.find_current, 1);
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(2),
            offset: 4
        })
    );
    state.find_next(true);
    assert_eq!(state.find_current, 0, "next 应循环回第一处");
    state.find_next(false);
    assert_eq!(state.find_current, 1, "prev 从第一处循环到最后一处");
    state.close_find();
    assert!(!state.find_open);
    assert!(state.find_matches.is_empty());
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(2),
            offset: 2
        }),
        "关闭查找应恢复打开前光标"
    );
}

#[test]
fn find_replace_current_and_all_are_single_batches_and_undoable() {
    let (mut state, _mock) = state_with_find_blocks(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "hello world".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "say hello hello".to_owned(),
        },
    ]);
    state.open_find(false);
    state.find_query = "hello".to_owned();
    state.find_replace = "hi".to_owned();
    state.ensure_find_matches();
    state.replace_find_current();
    assert_eq!(state.editor.document().blocks[0].text, "hi world");
    assert_eq!(state.editor.document().blocks[1].text, "say hello hello");

    // 剩下两处都在第二块；全部替换应是一个批次（一次撤销全部恢复）。
    state.replace_find_all();
    assert_eq!(state.editor.document().blocks[1].text, "say hi hi");
    let _ = state.editor.undo().unwrap();
    assert_eq!(
        state.editor.document().blocks[1].text,
        "say hello hello",
        "一次撤销应恢复全部替换"
    );
    assert_eq!(
        state.editor.document().blocks[0].text,
        "hi world",
        "前一次单处替换应保持"
    );
}

#[test]
fn find_shortcuts_open_bar_and_escape_closes() {
    let (mut state, mock) = state_with_find_blocks(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "hello world".to_owned(),
    }]);
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let run_key = |ctx: &egui::Context, state: &mut UiState, key: egui::Key, mods: Modifiers| {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                }],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, state),
        );
        out.drop_without_applying_deltas();
    };
    let base_texts = render_texts(&ctx, &backend, &mut state, screen);
    let base_y = base_texts
        .iter()
        .filter(|(text, pos)| text == "hello world" && pos.x > 200.0)
        .map(|(_, pos)| pos.y)
        .fold(f32::MIN, f32::max);
    assert!(base_y.is_finite(), "应渲染正文");
    run_key(&ctx, &mut state, egui::Key::F, Modifiers::COMMAND);
    assert!(state.find_open, "Ctrl/Cmd+F 应打开查找");
    assert!(
        !state.find_replace_visible,
        "Ctrl/Cmd+F 默认只显示单行搜索框"
    );
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    let pushed_y = texts
        .iter()
        .filter(|(text, pos)| text == "hello world" && pos.x > 200.0)
        .map(|(_, pos)| pos.y)
        .fold(f32::MIN, f32::max);
    assert!(pushed_y.is_finite(), "查找栏打开后仍应渲染正文");
    assert!(
        pushed_y > base_y + 20.0,
        "查找栏应占用顶部面板将正文向下推，避免遮挡匹配内容: base={base_y}, pushed={pushed_y}"
    );
    // Ctrl/Cmd+H 聚焦替换框并展开替换行。
    run_key(&ctx, &mut state, egui::Key::H, Modifiers::COMMAND);
    assert!(state.find_open);
    assert!(state.find_replace_visible, "Ctrl/Cmd+H 应展开替换行");
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    // Esc 关闭查找并清空高亮。
    run_key(&ctx, &mut state, egui::Key::Escape, Modifiers::NONE);
    assert!(!state.find_open, "Esc 应关闭查找");
    assert!(state.find_query.is_empty());
}

// ---------- 大纲面板（评审后第二批 A） ----------

#[test]
fn outline_extracts_heading_tree_and_scroll_spy() {
    let blocks = vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "intro".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Heading(1),
            text: "第一章".to_owned(),
        },
        Block {
            id: BlockId(3),
            kind: BlockKind::Paragraph,
            text: "正文".to_owned(),
        },
        Block {
            id: BlockId(4),
            kind: BlockKind::Heading(2),
            text: "小节".to_owned(),
        },
        Block {
            id: BlockId(5),
            kind: BlockKind::Paragraph,
            text: "更多正文".to_owned(),
        },
    ];
    let meta = Frontmatter {
        id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        ..Frontmatter::default()
    };
    let doc = Document { meta, blocks };
    let entries = super::outline::extract_outline(&doc);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].level, 1);
    assert_eq!(entries[0].text, "第一章");
    assert_eq!(entries[1].level, 2);
    assert_eq!(entries[1].text, "小节");
    assert_eq!(
        super::outline::current_outline_index(&entries, Some(BlockId(1)), &doc),
        None,
        "首个标题之前不高亮"
    );
    assert_eq!(
        super::outline::current_outline_index(&entries, Some(BlockId(2)), &doc),
        Some(0)
    );
    assert_eq!(
        super::outline::current_outline_index(&entries, Some(BlockId(3)), &doc),
        Some(0),
        "第一章正文应高亮第一章"
    );
    assert_eq!(
        super::outline::current_outline_index(&entries, Some(BlockId(5)), &doc),
        Some(1),
        "小节正文应高亮小节"
    );
}

#[test]
fn outline_panel_renders_tabs_empty_state_and_click_jumps() {
    let (mut state, mock) = state_with_find_blocks(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "intro".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Heading(1),
            text: "第一章".to_owned(),
        },
        Block {
            id: BlockId(3),
            kind: BlockKind::Heading(2),
            text: "小节".to_owned(),
        },
    ]);
    state.right_panel_open = true;
    state.right_panel_tab = RightPanelTab::Outline;
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0));
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    assert!(texts.iter().any(|(text, _)| text == "大纲"));
    assert!(texts.iter().any(|(text, _)| text == "第一章"));
    assert!(texts.iter().any(|(text, _)| text == "小节"));
    click_text(&ctx, &backend, &mut state, screen, "小节");
    assert_eq!(
        state.editor.cursor().cursor.as_ref().map(|c| c.block),
        Some(BlockId(3)),
        "点击大纲标题应跳转到对应块"
    );

    // 切到 AI 标签页（chip 点击）后显示 AI 提案内容。
    click_text(&ctx, &backend, &mut state, screen, "AI 提案");
    assert_eq!(state.right_panel_tab, RightPanelTab::Ai);

    // 无标题内容时显示空状态。
    let (mut empty_state, empty_mock) = state_with_find_blocks(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "只有正文".to_owned(),
    }]);
    empty_state.right_panel_open = true;
    empty_state.right_panel_tab = RightPanelTab::Outline;
    let empty_backend: Arc<dyn Backend> = empty_mock.clone();
    let texts = render_texts(&ctx, &empty_backend, &mut empty_state, screen);
    assert!(
        texts.iter().any(|(text, _)| text == "无标题大纲"),
        "无标题时应显示空状态"
    );
}

#[test]
fn outline_scroll_spy_follows_viewport_without_moving_cursor() {
    let mut blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Heading(1),
        text: "第一章".to_owned(),
    }];
    let mut next_id = 2u64;
    for index in 0..6 {
        blocks.push(Block {
            id: BlockId(next_id),
            kind: BlockKind::Paragraph,
            text: format!("第一章正文段落 {index}"),
        });
        next_id += 1;
    }
    blocks.push(Block {
        id: BlockId(next_id),
        kind: BlockKind::Heading(2),
        text: "第二章".to_owned(),
    });
    next_id += 1;
    for index in 0..30 {
        blocks.push(Block {
            id: BlockId(next_id),
            kind: BlockKind::Paragraph,
            text: format!("第二章正文段落 {index}"),
        });
        next_id += 1;
    }
    let (mut state, mock) = state_with_find_blocks(blocks);
    state.right_panel_open = true;
    state.right_panel_tab = RightPanelTab::Outline;
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 0,
        }),
        selection: None,
    });
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 600.0));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.outline_active_index(),
        Some(0),
        "初始视口顶部为第一章时应高亮第一章"
    );
    let pointer = Pos2::new(500.0, 320.0);
    for _ in 0..12 {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pointer),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -160.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, &mut state),
        );
        out.drop_without_applying_deltas();
    }
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.editor.cursor().cursor,
        Some(Cursor {
            block: BlockId(1),
            offset: 0
        }),
        "仅滚轮滚动不应移动光标"
    );
    assert_ne!(
        state.editor.top_visible_block(),
        Some(BlockId(1)),
        "滚动后视口顶部块应变化"
    );
    assert_eq!(
        state.outline_active_index(),
        Some(1),
        "仅滚动、不移动光标时大纲高亮应跟随视口变为第二章"
    );
}

#[test]
fn find_next_scrolls_to_match_even_when_editor_not_focused() {
    let mut blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "start paragraph".to_owned(),
    }];
    for i in 1..40 {
        blocks.push(Block {
            id: BlockId(i + 1),
            kind: BlockKind::Paragraph,
            text: format!("filler paragraph {i}"),
        });
    }
    blocks.push(Block {
        id: BlockId(42),
        kind: BlockKind::Paragraph,
        text: "target match near bottom".to_owned(),
    });
    let (mut state, mock) = state_with_find_blocks(blocks);
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0));
    // 先渲染建立布局，再打开查找（查找框聚焦、编辑器不聚焦）。
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    state.open_find(false);
    state.find_query = "target".to_owned();
    state.ensure_find_matches();
    state.find_next(false); // 单匹配时循环回自身，触发 jump_to_current_find
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.editor.cursor().cursor.as_ref().map(|c| c.block),
        Some(BlockId(42))
    );
    assert!(
        state.editor.scroll_y() > 0.0,
        "焦点在查找框时，查找跳转仍应滚动编辑器到目标匹配（scroll_y={}）",
        state.editor.scroll_y()
    );
}

#[test]
fn outline_click_scrolls_clicked_heading_to_viewport_top() {
    let mut blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Heading(1),
        text: "第一章".to_owned(),
    }];
    let mut next_id = 2u64;
    for index in 0..6 {
        blocks.push(Block {
            id: BlockId(next_id),
            kind: BlockKind::Paragraph,
            text: format!("第一章正文段落 {index}"),
        });
        next_id += 1;
    }
    blocks.push(Block {
        id: BlockId(next_id),
        kind: BlockKind::Heading(2),
        text: "第二章".to_owned(),
    });
    next_id += 1;
    for index in 0..30 {
        blocks.push(Block {
            id: BlockId(next_id),
            kind: BlockKind::Paragraph,
            text: format!("第二章正文段落 {index}"),
        });
        next_id += 1;
    }
    let heading2 = BlockId(8);
    let (mut state, mock) = state_with_find_blocks(blocks);
    state.right_panel_open = true;
    state.right_panel_tab = RightPanelTab::Outline;
    state.editor.set_cursor(EditorSelectionSnapshot {
        cursor: Some(Cursor {
            block: BlockId(1),
            offset: 0,
        }),
        selection: None,
    });
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 600.0));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(state.outline_active_index(), Some(0));
    click_text(&ctx, &backend, &mut state, screen, "第二章");
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.editor.top_visible_block(),
        Some(heading2),
        "点击大纲标题后应滚动到该标题位于视口顶部，而不是仅保证可见"
    );
    assert_eq!(
        state.outline_active_index(),
        Some(1),
        "大纲高亮应与刚点击的标题一致"
    );
}

#[test]
fn search_result_open_highlights_matches_and_jumps_to_first() {
    let (mut state, mock) = state_with_find_blocks(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "prefix paragraph".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "first needle here".to_owned(),
        },
        Block {
            id: BlockId(3),
            kind: BlockKind::Paragraph,
            text: "second needle later".to_owned(),
        },
    ]);
    let backend: Arc<dyn Backend> = mock.clone();
    state.search_query = "needle".to_owned();
    state
        .open_search_result(&backend, PathBuf::from("/vault/notes/find.md"))
        .unwrap();
    assert_eq!(
        state.search_highlight_query.as_deref(),
        Some("needle"),
        "打开搜索结果后应保留关键词高亮"
    );
    assert_eq!(state.search_highlight_matches.len(), 2);
    assert_eq!(
        state
            .editor
            .cursor()
            .cursor
            .as_ref()
            .map(|c| (c.block, c.offset)),
        Some((BlockId(2), 6)),
        "应跳到第一处匹配"
    );
    assert!(state.search_query.is_empty(), "打开结果后侧栏搜索已清空");
    assert!(state.search_results.is_none());
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert_eq!(
        state.search_highlight_matches.len(),
        2,
        "渲染后搜索结果高亮仍应保持"
    );
}

#[test]
fn find_dynamic_search_updates_on_input_and_navigates_with_enter() {
    let (mut state, mock) = state_with_find_blocks(vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "one hello".to_owned(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "two hello".to_owned(),
        },
        Block {
            id: BlockId(3),
            kind: BlockKind::Paragraph,
            text: "four hello".to_owned(),
        },
    ]);
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    state.open_find(false);
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("karst_find_query")));
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    let send_text = |ctx: &egui::Context, state: &mut UiState, text: &str| {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::Text(text.to_owned())],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, state),
        );
        out.drop_without_applying_deltas();
    };
    // 每输入一个字符都立即动态搜索（无需按回车）。
    send_text(&ctx, &mut state, "h");
    assert_eq!(state.find_query, "h");
    assert_eq!(state.find_matches.len(), 3, "输入首字符即应搜索");
    send_text(&ctx, &mut state, "ello");
    assert_eq!(state.find_query, "hello");
    assert_eq!(state.find_matches.len(), 3);
    assert_eq!(state.find_current, 0);
    assert_eq!(
        state
            .editor
            .cursor()
            .cursor
            .as_ref()
            .map(|c| (c.block, c.offset)),
        Some((BlockId(1), 4)),
        "动态搜索应跳到第一处匹配"
    );
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    assert!(texts.iter().any(|(text, _)| text == "1/3"));

    let press_key = |ctx: &egui::Context, state: &mut UiState, key: egui::Key, mods: Modifiers| {
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                }],
                ..Default::default()
            },
            |ctx| render(ctx, &backend, state),
        );
        out.drop_without_applying_deltas();
    };
    press_key(&ctx, &mut state, egui::Key::Enter, Modifiers::NONE);
    assert_eq!(state.find_current, 1);
    assert_eq!(
        state.editor.cursor().cursor.as_ref().map(|c| c.block),
        Some(BlockId(2))
    );
    let texts = render_texts(&ctx, &backend, &mut state, screen);
    assert!(texts.iter().any(|(text, _)| text == "2/3"));
    press_key(
        &ctx,
        &mut state,
        egui::Key::Enter,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(state.find_current, 0, "Shift+Enter 应回到上一处");

    // 删除字符也触发一次搜索，删除到空则清空结果/高亮。
    let out = ctx.run_pass(
        egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            events: vec![egui::Event::Key {
                key: egui::Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| render(ctx, &backend, &mut state),
    );
    out.drop_without_applying_deltas();
    assert_eq!(state.find_query, "hell");
    assert_eq!(state.find_matches.len(), 3, "删除字符后应按新查询重新搜索");
    for _ in 0..4 {
        press_key(&ctx, &mut state, egui::Key::Backspace, Modifiers::NONE);
    }
    assert!(state.find_query.is_empty());
    assert!(state.find_matches.is_empty(), "清空查询应清空匹配");
}

#[test]
fn find_replace_mode_toggles_replace_row_visibility() {
    let (mut state, mock) = state_with_find_blocks(vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "hello world".to_owned(),
    }]);
    let backend: Arc<dyn Backend> = mock.clone();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    state.open_find(false);
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(!state.find_replace_visible);
    state.toggle_find_replace_mode();
    assert!(state.find_replace_visible);
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(state.find_replace_visible, "替换模式应显示替换行");
    state.toggle_find_replace_mode();
    assert!(!state.find_replace_visible);
    let _ = render_texts(&ctx, &backend, &mut state, screen);
    assert!(!state.find_replace_visible);
}
