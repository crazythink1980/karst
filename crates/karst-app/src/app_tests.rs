use super::*;
use std::path::{Path, PathBuf};

use karst_clipper::{ClipError, ClipSink};
use karst_core::serde_json;
use karst_core::{Block, BlockKind, Command, Frontmatter, NoteId, ParsedNote};
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{
    AiConfigView, AiControl, AiMode, Annotations, Backend, BackendEvent, ChangeKind,
    ClipperControl, ClipperStatus, Intent, NoteStore, UiError,
};
use karst_vault::{FileEvent, Vault, VaultWatcher};

use crate::backend::{restore_blocks_with_index, to_ui_error};
use crate::events::process_file_event;

#[allow(dead_code)]
impl App {
    /// 测试辅助：取走后台事件。
    #[allow(dead_code)]
    pub(crate) fn take_events(&self) -> Vec<BackendEvent> {
        std::mem::take(&mut self.events.lock().expect("events 锁可用"))
    }

    /// 测试辅助：设置 mock waker 并计数调用。
    #[allow(dead_code)]
    pub(crate) fn set_mock_waker(&self, counter: Arc<std::sync::atomic::AtomicUsize>) {
        let waker: Waker = Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        self.set_waker(waker);
    }

    /// 从路径读笔记并更新索引（`save_note_now`/notify 消费共用）。
    #[allow(dead_code)]
    fn update_note_index(&self, path: &Path) -> Result<NoteId, UiError> {
        let (fm, raw_blocks) = self.vault.read_note(path).map_err(to_ui_error)?;
        let content_hash = std::fs::read(path)
            .map(|b| karst_core::fnv1a64(&b))
            .map_err(|e| UiError::new(format!("读取笔记文件失败：{e}")))?;
        let mut db = self.index.lock().expect("index 锁可用");
        let old_blocks = db.note_old_blocks(&fm.id).map_err(to_ui_error)?;
        let blocks = restore_blocks_with_index(&mut db, &fm.id, &old_blocks, &raw_blocks)
            .map_err(to_ui_error)?;
        let parsed = ParsedNote {
            frontmatter: fm.clone(),
            blocks,
        };
        db.upsert_from_parsed(&fm.id, path, &parsed, content_hash)
            .map_err(to_ui_error)?;
        drop(db);
        Ok(fm.id)
    }
}
use crate::test_support::TempDir;
use karst_core::{BlockId, Cursor};

/// 创建一个 App（含 tokio runtime + index + watcher）
fn setup() -> (TempDir, App) {
    let tmp = TempDir::new("app-m2");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let app = App::new(vault, index).unwrap();
    // 启动事件（IndexReady）在测试主体开始前取走，避免干扰后续事件断言。
    let _ = app.poll_events();
    (tmp, app)
}

fn note_meta(id: &str, title: &str, updated: &str) -> Frontmatter {
    Frontmatter {
        id: NoteId::parse(id).unwrap(),
        title: title.to_owned(),
        created: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
        updated: karst_core::parse_rfc3339_utc(updated).unwrap(),
        tags: Vec::new(),
        source_url: None,
        extra: Default::default(),
    }
}

const ID_A: &str = "9f2c7a1b4e8d4f60a3c5b7d9e1f20304";

fn watcher_for(vault: &Vault) -> VaultWatcher {
    VaultWatcher::new(vault, |_| {}).unwrap()
}

// ---------- open_note BlockId 从 index 恢复 ----------

#[test]
fn open_note_first_time_assigns_sequential_ids() {
    let (_tmp, app) = setup();
    let vault = app.vault();
    let fm = note_meta(ID_A, "t", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    let blocks = vec![
        Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: "第一段".to_owned(),
        },
        Block {
            id: BlockId(0),
            kind: BlockKind::Heading(1),
            text: "标题".to_owned(),
        },
    ];
    vault.write_note(&path, &fm, &blocks).unwrap();

    let (doc, alloc) = app.open_note(&path).unwrap();
    let ids: Vec<u64> = doc.blocks.iter().map(|b| b.id.0).collect();
    assert_eq!(
        ids,
        vec![1, 2],
        "首次打开 index 无记录 → 全部新分配从 1 开始"
    );
    assert_eq!(alloc.current(), 3);
}

#[test]
fn open_note_second_time_reuses_unchanged_block_ids() {
    let (_tmp, app) = setup();
    let vault = app.vault();
    let fm = note_meta(ID_A, "t", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    vault
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Paragraph,
                text: "alpha".to_owned(),
            }],
        )
        .unwrap();

    // 第一次打开（分配 id=1）→ 索引更新
    let (doc1, _alloc1) = app.open_note(&path).unwrap();
    assert_eq!(doc1.blocks[0].id, BlockId(1));

    // 把索引更新（模拟 save_note_now 的索引更新）
    {
        let mut db = app.index.lock().unwrap();
        let parsed = ParsedNote {
            frontmatter: fm.clone(),
            blocks: doc1.blocks.clone(),
        };
        db.upsert_from_parsed(&fm.id, &path, &parsed, 100).unwrap();
    }

    // 第二次打开（index 有 old blocks）→ 复用 id=1
    let (doc2, alloc2) = app.open_note(&path).unwrap();
    assert_eq!(doc2.blocks[0].id, BlockId(1), "内容未变 → 复用旧 id");
    assert_eq!(alloc2.current(), 2);
}

#[test]
fn open_note_after_edit_reuses_partial_and_allocates_new() {
    let (_tmp, app) = setup();
    let vault = app.vault();
    let fm = note_meta(ID_A, "t", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    vault
        .write_note(
            &path,
            &fm,
            &[
                Block {
                    id: BlockId(0),
                    kind: BlockKind::Paragraph,
                    text: "keep".to_owned(),
                },
                Block {
                    id: BlockId(0),
                    kind: BlockKind::Paragraph,
                    text: "delete me".to_owned(),
                },
            ],
        )
        .unwrap();

    let (doc1, _alloc1) = app.open_note(&path).unwrap();
    assert_eq!(doc1.blocks[0].id, BlockId(1));
    assert_eq!(doc1.blocks[1].id, BlockId(2));

    {
        let mut db = app.index.lock().unwrap();
        let parsed = ParsedNote {
            frontmatter: fm.clone(),
            blocks: doc1.blocks.clone(),
        };
        db.upsert_from_parsed(&fm.id, &path, &parsed, 100).unwrap();
    }

    // 编辑：保留 "keep"，删 "delete me"，新增 "new"
    vault
        .write_note(
            &path,
            &fm,
            &[
                Block {
                    id: BlockId(0),
                    kind: BlockKind::Paragraph,
                    text: "keep".to_owned(),
                },
                Block {
                    id: BlockId(0),
                    kind: BlockKind::Paragraph,
                    text: "new".to_owned(),
                },
            ],
        )
        .unwrap();

    let (doc2, alloc2) = app.open_note(&path).unwrap();
    assert_eq!(doc2.blocks[0].id, BlockId(1), "未变块复用");
    assert_eq!(doc2.blocks[1].id, BlockId(3), "新块分配新 id");
    assert_eq!(alloc2.current(), 4);
}

// ---------- save_note_now 新顺序 ----------

#[test]
fn save_note_now_writes_md_state_clears_journal_updates_index() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "saved", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault.note_path(&id);

    // 先造 journal
    app.record_applied(
        &id,
        &[Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "x".to_owned(),
        }],
        Some(3),
    )
    .unwrap();
    app.flush_pending().unwrap();
    assert!(!app.vault.journal_read(&id).unwrap().is_empty());

    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "新内容".to_owned(),
    }];
    app.save_note_now(&id, &path, &fm, &blocks).unwrap();

    // .md 已写入
    assert_eq!(app.vault.read_note(&path).unwrap().1[0].text, "新内容");
    // journal 已清空
    assert!(app.vault.journal_read(&id).unwrap().is_empty());
    // .state 已生成
    let saved_state = app
        .vault
        .journal_state_read(&id)
        .unwrap()
        .expect(".state 应存在");
    assert_eq!(
        saved_state.saved_md_hash,
        karst_core::fnv1a64(&std::fs::read(&path).unwrap())
    );
    assert!(saved_state.saved_journal_hash.is_some());
    assert_eq!(saved_state.block_ids, vec![1]);
    assert!(saved_state.next_block_id.is_some());

    // 索引已更新
    let old_blocks = app.index.lock().unwrap().note_old_blocks(&id).unwrap();
    assert_eq!(old_blocks.len(), 1);
    assert_eq!(old_blocks[0].text, "新内容");
}

#[test]
fn async_save_flushes_and_rejects_external_modification() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "async", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault().note_path(&id);
    let base = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "base".to_owned(),
    }];
    app.vault().write_note(&path, &fm, &base).unwrap();
    let _ = app.open_note(&path).unwrap();

    let saved = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "saved async".to_owned(),
    }];
    app.save_note_now_async(&id, &path, &fm, &saved).unwrap();
    app.flush_pending().unwrap();
    let (_, read_back) = app.vault().read_note(&path).unwrap();
    assert_eq!(read_back[0].text, "saved async");

    // 外部直接改文件后，下一次保存必须拒绝覆盖并保留外部版本。
    let external = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "external".to_owned(),
    }];
    app.vault().write_note(&path, &fm, &external).unwrap();
    let err = app.save_note_now(&id, &path, &fm, &saved).unwrap_err();
    assert!(err.to_string().contains("外部修改"), "{err}");
    let (_, after) = app.vault().read_note(&path).unwrap();
    assert_eq!(after[0].text, "external");
}

#[test]
fn buffered_journal_appends_survive_flush_with_increasing_seq() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "journal", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault().note_path(&id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "ab".to_owned(),
            }],
        )
        .unwrap();
    let _ = app.open_note(&path).unwrap();
    app.record_applied(
        &id,
        &[Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 2,
            },
            text: "c".to_owned(),
        }],
        Some(2),
    )
    .unwrap();
    app.record_applied(
        &id,
        &[Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 3,
            },
            text: "d".to_owned(),
        }],
        Some(2),
    )
    .unwrap();
    app.flush_pending().unwrap();
    let entries = app.vault.journal_read(&id).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].seq, 1);
    assert_eq!(entries[1].seq, 2);
}

#[test]
fn queued_async_save_does_not_false_positive_on_followup_save() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "queued", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault().note_path(&id);
    let base = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "base".to_owned(),
    }];
    app.vault().write_note(&path, &fm, &base).unwrap();
    let _ = app.open_note(&path).unwrap();

    let first = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "first".to_owned(),
    }];
    let second = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "second".to_owned(),
    }];
    app.save_note_now_async(&id, &path, &fm, &first).unwrap();
    app.save_note_now(&id, &path, &fm, &second).unwrap();
    app.flush_pending().unwrap();

    let (_, blocks) = app.vault().read_note(&path).unwrap();
    assert_eq!(blocks[0].text, "second");
    assert!(
        !app.take_events()
            .iter()
            .any(|event| matches!(event, karst_ui::BackendEvent::Conflict { .. })),
        "排队中的连续保存不应被误判为外部修改"
    );
}

#[test]
fn force_save_overwrites_external_modification() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "force", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault().note_path(&id);
    let base = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "base".to_owned(),
    }];
    app.vault().write_note(&path, &fm, &base).unwrap();
    let _ = app.open_note(&path).unwrap();

    let external = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "external".to_owned(),
    }];
    app.vault().write_note(&path, &fm, &external).unwrap();
    let local = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "local wins".to_owned(),
    }];
    app.save_note_now_force(&id, &path, &fm, &local).unwrap();
    let (_, blocks) = app.vault().read_note(&path).unwrap();
    assert_eq!(blocks[0].text, "local wins");
}

#[test]
fn save_note_now_failure_keeps_journal() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "fail", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = app.vault.note_path(&id);
    app.record_applied(
        &id,
        &[Command::InsertText {
            at: Cursor {
                block: BlockId(1),
                offset: 0,
            },
            text: "x".to_owned(),
        }],
        Some(3),
    )
    .unwrap();

    // 让 write_note 失败：目标路径占成非空目录
    std::fs::create_dir_all(path.join("inner")).unwrap();
    std::fs::write(path.join("inner").join("keep"), b"k").unwrap();

    let err = app
        .save_note_now(
            &id,
            &path,
            &fm,
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "y".to_owned(),
            }],
        )
        .unwrap_err();
    assert!(!err.0.is_empty());
    assert!(
        !app.vault.journal_read(&id).unwrap().is_empty(),
        "写盘失败时 journal 必须保留"
    );
}

// ---------- submit 后台任务 ----------

#[test]
fn submit_search_returns_results_via_poll_events() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "searchable", "2026-12-19T15:00:00Z");
    let path = app.vault.note_path(&fm.id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Paragraph,
                text: "hello world unique".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();

    // 设置 mock waker
    let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    app.set_mock_waker(counter.clone());

    // 提交搜索
    app.submit(Intent::Search {
        query: "unique".to_owned(),
        request_id: 42,
        allowed_note_ids: None,
    });

    // 等 tokio 任务完成（阻塞在 runtime handle 上）
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });

    let events = app.poll_events();
    assert!(!events.is_empty(), "应有 SearchResults 事件");
    match &events[0] {
        BackendEvent::SearchResults { request_id, result } => {
            assert_eq!(*request_id, 42);
            let hits = result.as_ref().expect("搜索应成功");
            assert_eq!(hits.len(), 1);
            assert!(hits[0].snippet.contains("unique"));
        }
        other => panic!("期望 SearchResults，得到 {other:?}"),
    }
    assert!(
        counter.load(std::sync::atomic::Ordering::Relaxed) >= 1,
        "waker 应被调用"
    );
}

#[test]
fn submit_refresh_note_list_returns_note_list() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "list-note", "2026-12-19T15:00:00Z");
    let path = app.vault.note_path(&fm.id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Paragraph,
                text: "x".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();

    app.submit(Intent::RefreshNoteList);
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });

    let events = app.poll_events();
    assert!(!events.is_empty());
    match &events[0] {
        BackendEvent::NoteList(notes) => assert_eq!(notes.len(), 1),
        other => panic!("期望 NoteList，得到 {other:?}"),
    }
}

#[test]
fn set_waker_and_call_it() {
    let (_tmp, app) = setup();
    let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    app.set_mock_waker(counter.clone());
    // 手动触发
    if let Ok(w) = app.waker.lock()
        && let Some(f) = w.as_ref()
    {
        f();
    }
    assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn first_or_create_note_updates_index() {
    let (_tmp, app) = setup();
    let path = app.first_or_create_note_path().unwrap();
    assert!(path.is_file());

    // 索引有该笔记
    let parsed = app.vault.read_note(&path).unwrap();
    let id = parsed.0.id.clone();
    let old_blocks = app.index.lock().unwrap().note_old_blocks(&id).unwrap();
    assert_eq!(old_blocks.len(), 1, "新建笔记应被索引");
}

#[test]
fn first_created_note_split_save_reopen_uses_unique_ids() {
    let (_tmp, app) = setup();
    let path = app.first_or_create_note_path().unwrap();
    let (doc, mut alloc) = app.open_note(&path).unwrap();
    let first = doc.blocks[0].clone();
    assert_eq!(first.id, BlockId(1));
    assert_eq!(alloc.current(), 2);

    let new_id = alloc.alloc();
    assert_eq!(new_id, BlockId(2), "新建笔记的 ID1 必须已登记");
    let blocks = vec![
        first,
        Block {
            id: new_id,
            kind: BlockKind::Paragraph,
            text: "second".to_owned(),
        },
    ];
    let fm = doc.meta.clone();
    app.save_note_now(&doc.meta.id, &path, &fm, &blocks)
        .unwrap();

    let (doc2, mut alloc2) = app.open_note(&path).unwrap();
    assert_eq!(
        doc2.blocks
            .iter()
            .map(|block| block.id.0)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(alloc2.current(), 3, "保存后的高水位不能倒退");
    assert_eq!(alloc2.alloc(), BlockId(3));
}

#[test]
fn save_note_now_uses_current_path_and_recreates_deleted_file() {
    let (_tmp, app) = setup();
    let original = app.first_or_create_note_path().unwrap();
    let (doc, _) = app.open_note(&original).unwrap();
    let note_id = doc.meta.id.clone();
    let renamed = app.vault().notes_dir().join("renamed-note.md");
    std::fs::rename(&original, &renamed).unwrap();

    app.save_note_now(&note_id, &renamed, &doc.meta, &doc.blocks)
        .unwrap();
    assert!(renamed.is_file(), "保存必须写当前路径");
    assert!(!original.exists(), "不得在规范路径生成副本");
    assert_eq!(
        app.index.lock().unwrap().note_id_by_path(&renamed).unwrap(),
        Some(note_id.clone())
    );
    assert_eq!(
        app.index
            .lock()
            .unwrap()
            .note_id_by_path(&original)
            .unwrap(),
        None
    );

    std::fs::remove_file(&renamed).unwrap();
    app.save_note_now(&note_id, &renamed, &doc.meta, &doc.blocks)
        .unwrap();
    assert!(renamed.is_file(), "保存应可重新创建被删除的文件");
}

#[test]
fn deleted_index_rebuild_restores_ids_and_keeps_editing_workable() {
    let (tmp, app) = setup();
    let path = app.first_or_create_note_path().unwrap();
    let (doc, mut alloc) = app.open_note(&path).unwrap();
    let new_id = alloc.alloc();
    let blocks = vec![
        doc.blocks[0].clone(),
        Block {
            id: new_id,
            kind: BlockKind::Paragraph,
            text: "second".to_owned(),
        },
    ];
    let note_id = doc.meta.id.clone();
    app.save_note_now(&note_id, &path, &doc.meta, &blocks)
        .unwrap();
    let vault = app.vault().clone();
    drop(app);

    let index_path = tmp.path().join("index.db");
    std::fs::remove_file(&index_path).unwrap();
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", index_path.display()));
        let _ = std::fs::remove_file(sidecar);
    }

    let index = IndexDb::open(&index_path).unwrap();
    let app2 = App::new(vault, index).unwrap();
    let (reopened, mut alloc2) = app2.open_note(&path).unwrap();
    assert_eq!(
        reopened
            .blocks
            .iter()
            .map(|block| block.id.0)
            .collect::<Vec<_>>(),
        vec![1, 2],
        "索引重建应从 .state 恢复 md 顺序的 BlockId"
    );
    let third_id = alloc2.alloc();
    assert_eq!(third_id, BlockId(3));
    let mut next_blocks = reopened.blocks.clone();
    next_blocks.push(Block {
        id: third_id,
        kind: BlockKind::Paragraph,
        text: "third".to_owned(),
    });
    app2.open_note(&path).unwrap();
    app2.save_note_now(&note_id, &path, &reopened.meta, &next_blocks)
        .unwrap();
    assert_eq!(
        app2.index
            .lock()
            .unwrap()
            .note_old_blocks(&note_id)
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn poll_events_returns_empty_when_no_events() {
    let (_tmp, app) = setup();
    assert!(app.poll_events().is_empty());
}

#[test]
fn app_new_queues_index_ready_once() {
    let tmp = TempDir::new("app-index-ready");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let app = App::new(vault, index).unwrap();
    let events = app.poll_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::IndexReady)),
        "启动完成后应发出 IndexReady"
    );
    assert!(app.poll_events().is_empty(), "IndexReady 只发一次");
}

#[test]
fn removed_event_uses_index_path_lookup_not_filename() {
    let tmp = TempDir::new("app-removed-path");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let mut index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let fm = note_meta(ID_A, "renamed", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let renamed = vault.notes_dir().join("not-a-note-id.md");
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "content".to_owned(),
    }];
    vault.write_note(&renamed, &fm, &blocks).unwrap();
    let parsed = ParsedNote {
        frontmatter: fm,
        blocks,
    };
    index.upsert_from_parsed(&id, &renamed, &parsed, 1).unwrap();
    std::fs::remove_file(&renamed).unwrap();

    let index = Arc::new(Mutex::new(index));
    let events = Arc::new(Mutex::new(Vec::new()));
    let watcher = watcher_for(&vault);
    process_file_event(
        FileEvent::Removed(renamed.clone()),
        &vault,
        &index,
        &events,
        &watcher,
    );

    let events = events.lock().unwrap();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::NoteChangedExternally {
            note_id,
            kind: ChangeKind::Removed,
            ..
        } if note_id == &id
    )));
    assert!(
        index
            .lock()
            .unwrap()
            .note_id_by_path(&renamed)
            .unwrap()
            .is_none()
    );
}

#[test]
fn removed_event_unknown_path_still_refreshes_note_list() {
    let tmp = TempDir::new("app-removed-unknown");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = Arc::new(Mutex::new(
        IndexDb::open(&tmp.path().join("index.db")).unwrap(),
    ));
    let events = Arc::new(Mutex::new(Vec::new()));
    let watcher = watcher_for(&vault);
    process_file_event(
        FileEvent::Removed(vault.notes_dir().join("unknown.md")),
        &vault,
        &index,
        &events,
        &watcher,
    );
    let events = events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::NoteList(_)))
    );
}

#[test]
fn consumer_second_check_drops_self_write() {
    let tmp = TempDir::new("app-self-write");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = Arc::new(Mutex::new(
        IndexDb::open(&tmp.path().join("index.db")).unwrap(),
    ));
    let events = Arc::new(Mutex::new(Vec::new()));
    let watcher = watcher_for(&vault);
    let fm = note_meta(ID_A, "self", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "self write".to_owned(),
    }];
    let hash = vault.write_note(&path, &fm, &blocks).unwrap();
    watcher.register_recent_write(&path, hash);

    process_file_event(FileEvent::Changed(path), &vault, &index, &events, &watcher);

    assert!(events.lock().unwrap().is_empty());
    assert!(index.lock().unwrap().is_empty().unwrap());
}

#[test]
fn created_note_with_frontmatter_is_indexed_and_reported() {
    let tmp = TempDir::new("app-created-note");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = Arc::new(Mutex::new(
        IndexDb::open(&tmp.path().join("index.db")).unwrap(),
    ));
    let events = Arc::new(Mutex::new(Vec::new()));
    let watcher = watcher_for(&vault);
    let fm = note_meta(ID_A, "external", "2026-12-19T15:00:00Z");
    let id = fm.id.clone();
    let path = vault.note_path(&id);
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "from outside".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();

    process_file_event(FileEvent::Created(path), &vault, &index, &events, &watcher);

    assert!(events.lock().unwrap().iter().any(|event| matches!(
        event,
        BackendEvent::NoteChangedExternally {
            note_id,
            kind: ChangeKind::Modified,
            ..
        } if note_id == &id
    )));
    assert_eq!(index.lock().unwrap().note_old_blocks(&id).unwrap().len(), 1);
}

#[test]
fn create_note_returns_id_and_indexes_it() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    assert!(path.is_file());
    let (doc, mut alloc) = app.open_note(&path).unwrap();
    assert_eq!(doc.meta.id, id);
    assert_eq!(doc.blocks.len(), 1);
    assert_eq!(doc.blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(doc.blocks[0].text, "");
    let old_blocks = app.index.lock().unwrap().note_old_blocks(&id).unwrap();
    assert_eq!(old_blocks.len(), 1, "新笔记应写入索引");
    assert_eq!(alloc.alloc(), BlockId(2));
    assert!(app.list_notes().unwrap().iter().any(|n| n.id == id));
}

#[test]
fn delete_note_moves_file_to_trash_and_clears_index() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    app.delete_note(&id).unwrap();
    assert!(!path.exists(), "原笔记应被移走");
    let trash = app.vault.root().join(".karst").join("trash");
    let entries: Vec<_> = std::fs::read_dir(&trash).unwrap().collect();
    assert_eq!(entries.len(), 1, "应有一份 trash 备份");
    let old_blocks = app.index.lock().unwrap().note_old_blocks(&id).unwrap();
    assert!(old_blocks.is_empty(), "索引应移除该笔记");
    assert!(app.list_notes().unwrap().is_empty());
    assert!(
        !app.vault.journal_state_path(&id).exists(),
        "删除应清理 journal .state"
    );
}

#[test]
fn rename_title_and_annotations_update_frontmatter_and_index() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    app.rename_note_title(&id, "新标题").unwrap();
    let (fm, _) = app.vault.read_note(&path).unwrap();
    assert_eq!(fm.title, "新标题");
    assert_eq!(
        app.list_notes()
            .unwrap()
            .iter()
            .find(|note| note.id == id)
            .map(|note| note.title.as_str()),
        Some("新标题")
    );
    app.set_tags(
        &id,
        vec![
            " #rust ".to_owned(),
            "rust".to_owned(),
            "设计".to_owned(),
            "".to_owned(),
        ],
    )
    .unwrap();
    let (fm, _) = app.vault.read_note(&path).unwrap();
    assert_eq!(fm.tags, vec!["rust".to_owned(), "设计".to_owned()]);
    app.set_property(
        &id,
        "source_url",
        karst_core::serde_json::json!("https://example.com/a"),
    )
    .unwrap();
    let (fm, _) = app.vault.read_note(&path).unwrap();
    assert_eq!(fm.source_url.as_deref(), Some("https://example.com/a"));
    assert!(
        app.set_property(&id, "id", karst_core::serde_json::json!("x"))
            .is_err(),
        "id 仍受保护"
    );
}

#[test]
fn deleted_note_trash_name_uses_note_id() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    app.delete_note(&id).unwrap();
    assert!(!path.exists());
    let entries: Vec<_> = std::fs::read_dir(app.vault.trash_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0].starts_with(id.as_str()),
        "trash 文件名应以 NoteId 开头: {:?}",
        entries
    );
}

#[test]
fn create_note_fault_injection_rolls_back_file_index_and_journal_state() {
    use crate::backend::{CreateFailPoint, create_note_with_meta_failing};
    for fail in [
        CreateFailPoint::AfterFileWrite,
        CreateFailPoint::AfterIndexUpsert,
    ] {
        let (_tmp, app) = setup();
        let mut meta = Frontmatter::new().unwrap();
        meta.title = "rollback".to_owned();
        let id = meta.id.clone();
        let path = app.vault.note_path(&id);
        let err = create_note_with_meta_failing(
            &app.vault,
            &app.index,
            &app.watcher,
            &app.known_hashes,
            meta,
            fail,
        )
        .unwrap_err();
        assert!(err.to_string().contains("注入故障"), "{err}");
        assert!(!path.exists(), "失败后笔记文件应回滚: {fail:?}");
        assert!(
            app.index
                .lock()
                .unwrap()
                .note_old_blocks(&id)
                .unwrap()
                .is_empty(),
            "失败后索引应回滚: {fail:?}"
        );
        assert!(
            !app.vault.journal_state_path(&id).exists(),
            "失败后 journal state 应回滚: {fail:?}"
        );
        assert!(
            app.known_hashes.lock().unwrap().get(&id).is_none(),
            "失败后 known hash 应清理: {fail:?}"
        );
    }
}

#[test]
fn delete_note_keeps_attachment_files() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    let attachment = app.vault.root().join("attachments").join("keep.png");
    std::fs::create_dir_all(attachment.parent().unwrap()).unwrap();
    std::fs::write(&attachment, b"png-bytes").unwrap();
    app.delete_note(&id).unwrap();
    assert!(!path.exists());
    assert!(attachment.exists(), "删除笔记不应删除附件");
}

#[test]
fn index_search_tracks_note_create_update_delete() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    let (mut fm, _) = app.vault.read_note(&path).unwrap();
    fm.title = "needle note".to_owned();
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "needle body".to_owned(),
    }];
    app.save_note_now(&id, &path, &fm, &blocks).unwrap();
    {
        let db = app.index.lock().unwrap();
        let hits = db.search("needle", 10).unwrap();
        assert!(
            hits.iter().any(|hit| hit.note_id == id),
            "命中应包含新建笔记"
        );
    }
    app.delete_note(&id).unwrap();
    let hits = app.index.lock().unwrap().search("needle", 10).unwrap();
    assert!(hits.iter().all(|hit| hit.note_id != id), "删除后索引应清理");
}

#[test]
fn async_save_emits_saved_event() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    let (doc, _) = app.open_note(&path).unwrap();
    app.save_note_now_async(&id, &path, &doc.meta, &doc.blocks)
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut saw_saved = false;
    while std::time::Instant::now() < deadline {
        let events = app.poll_events();
        if events.iter().any(|event| {
            matches!(event, BackendEvent::Saved { note_id, path: saved_path }
                if note_id == &id && saved_path == &path)
        }) {
            saw_saved = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(saw_saved, "异步保存成功后应发出 BackendEvent::Saved");
}

#[test]
fn create_notebook_and_note_in_notebook_folder() {
    let (_tmp, app) = setup();
    let info = app.create_notebook("项目", "star").unwrap();
    assert_eq!(info.name, "项目");
    assert_eq!(info.icon, "star");
    assert_eq!(
        app.list_notebooks()
            .unwrap()
            .iter()
            .map(|n| (n.name.as_str(), n.icon.as_str()))
            .collect::<Vec<_>>(),
        vec![("项目", "star")]
    );
    let (id, path) = app.create_new_note_in_notebook(Some("项目")).unwrap();
    assert_eq!(
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str()),
        Some("项目")
    );
    assert!(path.is_file());
    assert!(app.list_notes().unwrap().iter().any(|n| n.id == id));
    assert!(app.open_note(&path).is_ok());
}

#[test]
fn create_note_none_uses_root_and_missing_notebook_is_rejected() {
    let (_tmp, app) = setup();
    let (id, path) = app.create_new_note().unwrap();
    assert_eq!(
        path.parent(),
        Some(app.vault().notes_dir().as_path()),
        "None 应落在 notes/ 根目录（未分类）"
    );
    assert_eq!(
        app.list_notes()
            .unwrap()
            .into_iter()
            .find(|note| note.id == id)
            .and_then(|note| note.notebook),
        None
    );
    assert!(app.create_new_note_in_notebook(Some("不存在")).is_err());
    assert!(app.create_new_note_in_notebook(Some("../escape")).is_err());
    assert!(app.create_notebook("a..b", "folder").is_err());
}

// ---------- M6b：ClipSinkImpl / ClipperControl ----------

fn clip_frontmatter() -> Frontmatter {
    let mut fm = Frontmatter::new().unwrap();
    fm.title = "剪藏测试".to_owned();
    fm.tags = vec!["rust".to_owned()];
    fm.source_url = Some("https://example.com/page".to_owned());
    fm
}

fn clip_blocks(texts: &[(&str, BlockKind)]) -> Vec<Block> {
    texts
        .iter()
        .map(|(text, kind)| Block {
            id: BlockId(0),
            kind: kind.clone(),
            text: (*text).to_owned(),
        })
        .collect()
}

#[test]
fn clip_sink_creates_loads_lists_and_deletes_note() {
    let (_tmp, app) = setup();
    let sink = app.clip_sink();
    let fm = clip_frontmatter();
    let id = fm.id.clone();
    let blocks = clip_blocks(&[
        ("标题", BlockKind::Heading(1)),
        ("正文", BlockKind::Paragraph),
    ]);
    let created = sink.create_clip(None, fm, blocks).unwrap();
    assert_eq!(created, id);

    let record = sink.load_clip(&id).unwrap().expect("应能读到剪藏笔记");
    assert_eq!(record.title, "剪藏测试");
    assert!(record.body.contains("标题"), "body={:?}", record.body);
    assert!(record.body.contains("正文"), "body={:?}", record.body);
    assert!(!record.body.contains("title:"), "body 不应含 frontmatter");
    assert_eq!(
        record.source_url.as_deref(),
        Some("https://example.com/page")
    );
    assert_eq!(record.tags, vec!["rust".to_owned()]);
    assert!(record.created_time > 0);
    assert!(record.updated_time > 0);
    assert!(sink.note_exists(&id).unwrap());

    let list = sink.list_clips(None).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, id);
    assert_eq!(
        list[0].source_url.as_deref(),
        Some("https://example.com/page")
    );
    assert_eq!(sink.list_clips(Some(0)).unwrap().len(), 0);

    let path = app.vault().note_path_for_id(&id).unwrap().unwrap();
    assert!(path.is_file(), "剪藏应落盘到 .md");
    let hash = karst_core::fnv1a64(&std::fs::read(&path).unwrap());
    assert!(
        app.watcher.is_recent_write(&path, hash),
        "剪藏写入应登记 recent write 供 notify 去重"
    );

    sink.notify_clip_imported(&id);
    let events = app.poll_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::ClipImported { note_id } if note_id == &id))
    );

    sink.delete_clip(&id).unwrap();
    assert!(sink.load_clip(&id).unwrap().is_none());
    assert!(!path.exists(), "原笔记应被移走");
    let trash = app.vault().trash_dir();
    let trashed = std::fs::read_dir(&trash)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().contains(id.as_str()))
        .count();
    assert!(trashed >= 1, "删除应移入 .karst/trash/");
}

#[test]
fn clip_sink_create_validates_notebook_and_empty_blocks() {
    let (_tmp, app) = setup();
    let sink = app.clip_sink();
    let fm = clip_frontmatter();
    let id = fm.id.clone();
    let blocks = clip_blocks(&[("x", BlockKind::Paragraph)]);
    let err = sink
        .create_clip(Some("不存在的笔记本"), fm.clone(), blocks.clone())
        .unwrap_err();
    assert!(matches!(err, ClipError::InvalidInput(_)), "err={err:?}");
    assert!(app.vault().note_path_for_id(&id).unwrap().is_none());

    let id2 = sink.create_clip(None, fm.clone(), Vec::new()).unwrap();
    let record = sink.load_clip(&id2).unwrap().unwrap();
    assert!(
        record.body.contains("karst:empty"),
        "空 blocks 应兜底一个空段落: {:?}",
        record.body
    );
    let path = app.vault().note_path_for_id(&id2).unwrap().unwrap();
    let (doc, _alloc) = app.open_note(&path).unwrap();
    assert!(
        doc.blocks.len() == 1 && doc.blocks.iter().all(|block| block.id.0 != 0),
        "空 blocks 应兜底一个空段落并分配 BlockId"
    );
}

#[test]
fn clip_sink_update_reuses_block_ids_noop_and_preserves_meta() {
    let (_tmp, app) = setup();
    let sink = app.clip_sink();
    let mut fm = clip_frontmatter();
    fm.extra
        .insert("custom".to_owned(), serde_json::json!("keep"));
    let id = fm.id.clone();
    let created = sink
        .create_clip(
            None,
            fm.clone(),
            clip_blocks(&[("A", BlockKind::Paragraph), ("B", BlockKind::Paragraph)]),
        )
        .unwrap();
    assert_eq!(created, id);
    let path = app.vault().note_path_for_id(&id).unwrap().unwrap();
    let (old_doc, _alloc) = app.open_note(&path).unwrap();
    let old_fm = old_doc.meta.clone();
    let old_ids: Vec<u64> = old_doc.blocks.iter().map(|block| block.id.0).collect();
    let old_created = old_fm.created;
    let _ = app.poll_events();

    let target = Frontmatter {
        id: id.clone(),
        title: "更新后".to_owned(),
        created: karst_core::now_utc(),
        updated: karst_core::now_utc(),
        tags: vec!["rust".to_owned()],
        source_url: Some("https://example.com/page".to_owned()),
        extra: Default::default(),
    };
    let target_blocks = clip_blocks(&[
        ("A", BlockKind::Paragraph),
        ("B", BlockKind::Paragraph),
        ("C", BlockKind::Paragraph),
    ]);
    sink.update_clip(&id, target.clone(), target_blocks)
        .unwrap();
    let (new_doc, _alloc) = app.open_note(&path).unwrap();
    let new_fm = new_doc.meta.clone();
    let new_blocks = new_doc.blocks.clone();
    assert_eq!(new_fm.title, "更新后");
    assert_eq!(new_fm.created, old_created, "created 应保留旧值");
    assert_eq!(
        new_fm.extra.get("custom"),
        Some(&serde_json::json!("keep")),
        "extra 应保留"
    );
    assert_eq!(new_blocks.len(), 3);
    assert_eq!(new_blocks[0].id.0, old_ids[0], "未变块应复用旧 BlockId");
    assert_eq!(new_blocks[1].id.0, old_ids[1], "未变块应复用旧 BlockId");
    assert_ne!(new_blocks[2].id.0, 0);
    let hash = karst_core::fnv1a64(&std::fs::read(&path).unwrap());
    assert!(app.watcher.is_recent_write(&path, hash));
    let events = app.poll_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::NoteChangedExternally { note_id, kind: ChangeKind::Modified, .. } if note_id == &id
    )), "剪藏更新成功应主动通知 UI 重载: {events:?}");

    // 无变化（元数据 + blocks 内容一致）→ no-op，不更新 updated。
    let before_hash = karst_core::fnv1a64(&std::fs::read(&path).unwrap());
    let noop_fm = Frontmatter {
        id: id.clone(),
        title: target.title.clone(),
        created: karst_core::now_utc(),
        updated: karst_core::now_utc(),
        tags: target.tags.clone(),
        source_url: target.source_url.clone(),
        extra: Default::default(),
    };
    sink.update_clip(
        &id,
        noop_fm,
        clip_blocks(&[
            ("A", BlockKind::Paragraph),
            ("B", BlockKind::Paragraph),
            ("C", BlockKind::Paragraph),
        ]),
    )
    .unwrap();
    let after_hash = karst_core::fnv1a64(&std::fs::read(&path).unwrap());
    assert_eq!(before_hash, after_hash, "无变化 PUT 不应重写文件");
    let events = app.poll_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BackendEvent::NoteChangedExternally { .. })),
        "no-op 不应触发 UI 重载"
    );
}

#[test]
fn clip_sink_update_rejects_when_journal_has_unsaved_edits() {
    let (_tmp, app) = setup();
    let sink = app.clip_sink();
    let fm = clip_frontmatter();
    let id = fm.id.clone();
    sink.create_clip(None, fm, clip_blocks(&[("old", BlockKind::Paragraph)]))
        .unwrap();
    let path = app.vault().note_path_for_id(&id).unwrap().unwrap();
    let before = std::fs::read(&path).unwrap();
    app.vault()
        .journal_append(
            &id,
            &[karst_core::Command::InsertText {
                at: karst_core::Cursor {
                    block: BlockId(1),
                    offset: 0,
                },
                text: "unsaved".to_owned(),
            }],
        )
        .unwrap();
    let target = Frontmatter {
        id: id.clone(),
        title: "should-not-write".to_owned(),
        created: karst_core::now_utc(),
        updated: karst_core::now_utc(),
        tags: Vec::new(),
        source_url: None,
        extra: Default::default(),
    };
    let err = sink
        .update_clip(&id, target, clip_blocks(&[("new", BlockKind::Paragraph)]))
        .unwrap_err();
    assert!(
        matches!(err, ClipError::Conflict(_)),
        "有未落盘 journal 应返回 Conflict: {err:?}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before, "冲突时不得写盘");
    app.vault().journal_clear(&id).unwrap();
    // 清空 journal 后允许更新
    sink.update_clip(
        &id,
        Frontmatter {
            id: id.clone(),
            title: "now-ok".to_owned(),
            created: karst_core::now_utc(),
            updated: karst_core::now_utc(),
            tags: Vec::new(),
            source_url: None,
            extra: Default::default(),
        },
        clip_blocks(&[("new", BlockKind::Paragraph)]),
    )
    .unwrap();
    let (fm, _) = app.vault().read_note(&path).unwrap();
    assert_eq!(fm.title, "now-ok");
}

#[test]
fn clipper_control_start_stop_generates_token_and_persists_config() {
    let (_tmp, app) = setup();
    assert_eq!(app.clipper_status(), ClipperStatus::stopped());
    let status = app.start_clipper().unwrap();
    assert!(status.running, "应成功启动: {status:?}");
    let port = status.port.expect("运行中应有实际端口");
    assert!((41184..=41194).contains(&port));
    assert_eq!(app.clipper_status().port, Some(port));
    let config = app
        .vault()
        .config_read()
        .unwrap()
        .expect("应写入 config.json");
    assert!(config.clipper.enabled);
    assert_eq!(config.clipper.token.len(), 32);
    assert_eq!(app.clipper_token().unwrap(), config.clipper.token);

    let stopped = app.stop_clipper().unwrap();
    assert!(!stopped.running);
    let config = app.vault().config_read().unwrap().unwrap();
    assert!(!config.clipper.enabled);

    // 端口越界报错且不写 config
    assert!(app.set_clipper_port(Some(41183)).is_err());
    assert!(app.set_clipper_port(Some(41195)).is_err());
    let config = app.vault().config_read().unwrap().unwrap();
    assert_eq!(config.clipper.port, None);
}

#[test]
fn clipper_control_set_port_and_regenerate_token_restarts_service() {
    let (_tmp, app) = setup();
    let status = app.start_clipper().unwrap();
    assert!(status.running);
    let old_token = app.clipper_token().unwrap();

    let new_token = app.regenerate_clipper_token().unwrap();
    assert_ne!(new_token, old_token);
    assert_eq!(new_token.len(), 32);
    assert_eq!(app.clipper_token().unwrap(), new_token);
    assert!(
        app.clipper_status().running,
        "重新生成 token 后服务应仍运行"
    );

    let status = app.set_clipper_port(Some(41186)).unwrap();
    assert!(status.running);
    assert!(
        status
            .port
            .is_some_and(|port| (41186..=41194).contains(&port)),
        "应从 41186 起协商: {status:?}"
    );
    let config = app.vault().config_read().unwrap().unwrap();
    assert_eq!(config.clipper.port, Some(41186));
    let status = app.set_clipper_port(None).unwrap();
    assert!(status.running);
    assert!(
        status
            .port
            .is_some_and(|port| (41184..=41194).contains(&port))
    );
    assert_eq!(
        app.vault().config_read().unwrap().unwrap().clipper.port,
        None
    );
    app.stop_clipper().unwrap();
}

#[test]
fn app_new_auto_starts_enabled_clipper_and_generates_missing_token() {
    let tmp = TempDir::new("app-clipper-autostart");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let mut config = karst_vault::AppConfig::default();
    config.clipper.enabled = true;
    config.clipper.token = String::new();
    vault.config_write(&config).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let app = App::new(vault, index).unwrap();
    let status = app.clipper_status();
    assert!(status.running, "config enabled=true 应自动启动: {status:?}");
    let token = app.clipper_token().unwrap();
    assert_eq!(token.len(), 32, "缺失 token 应自动生成并写回 config");
    let config = app.vault().config_read().unwrap().unwrap();
    assert_eq!(config.clipper.token, token);
    assert!(config.clipper.enabled);
    app.stop_clipper().unwrap();
}

fn http_request(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut raw =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if !body.is_empty() {
        raw.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    raw.push_str("\r\n");
    raw.push_str(body);
    stream.write_all(raw.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    (status, body.to_owned())
}

#[test]
fn clip_http_end_to_end_with_app_auto_start() {
    let tmp = TempDir::new("app-clip-e2e");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    vault.create_notebook("工作", "folder").unwrap();
    let mut config = karst_vault::AppConfig::default();
    config.clipper.enabled = true;
    config.clipper.token = "test-token".to_owned();
    config.clipper.port = None;
    vault.config_write(&config).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let app = App::new(vault, index).unwrap();
    let _ = app.poll_events();
    let status = app.clipper_status();
    assert!(status.running, "config enabled 应自动启动: {status:?}");
    let port = status.port.unwrap();
    let token = app.clipper_token().unwrap();

    // GET /folders：包含根目录“未分类”和真实笔记本
    let (code, body) = http_request(
        port,
        "GET",
        &format!("/folders?as_tree=1&token={token}"),
        "",
    );
    assert_eq!(code, 200, "body={body}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    let items = value["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == "__karst_unfiled__" && item["title"] == "未分类")
    );
    assert!(
        items
            .iter()
            .any(|item| item["id"] == "工作" && item["title"] == "工作")
    );

    // POST /notes（HTML 清洗 + 落盘到指定笔记本 + 索引 + ClipImported）
    let (code, body) = http_request(
        port,
        "POST",
        &format!("/notes?token={token}"),
        r##"{"title":"Web Clip","body":"<h1>Clip Heading</h1><p>Hello <strong>bold</strong></p><p><a href=\"https://example.com/ref\">Ref</a><br><img src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==\" alt=\"inline\"></p><table><thead><tr><th>K</th><th>V</th></tr></thead><tbody><tr><td>a</td><td>b</td></tr></tbody></table><script>alert(1)</script><div style=\"display:none\">hidden</div>","source_url":"https://example.com/page","tags":["clip"],"parent_id":"工作"}"##,
    );
    assert_eq!(code, 201, "body={body}");
    let created: serde_json::Value = serde_json::from_str(&body).unwrap();
    let id = NoteId::parse(created["id"].as_str().unwrap()).unwrap();
    let summary = app
        .list_notes()
        .unwrap()
        .into_iter()
        .find(|note| note.id == id)
        .expect("剪藏笔记应出现在笔记列表");
    assert_eq!(summary.title, "Web Clip");
    assert_eq!(summary.notebook.as_deref(), Some("工作"));
    let path = app.vault().note_path_for_id(&id).unwrap().unwrap();
    assert!(path.is_file(), "剪藏应落盘");
    assert_eq!(
        path.parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str()),
        Some("工作"),
        "剪藏笔记应落在 notes/工作/ 下: {}",
        path.display()
    );
    let (fm, blocks) = app.vault().read_note(&path).unwrap();
    assert_eq!(fm.title, "Web Clip");
    assert_eq!(fm.source_url.as_deref(), Some("https://example.com/page"));
    assert_eq!(fm.tags, vec!["clip".to_owned()]);
    let all_text: String = blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all_text.contains("Clip Heading") && all_text.contains("Hello"),
        "正文应保留: {all_text}"
    );
    assert!(
        !all_text.contains("alert") && !all_text.contains("hidden"),
        "脚本/隐藏元素应清洗: {all_text}"
    );
    let has_local_image_block = blocks.iter().any(|block| {
        matches!(&block.kind, BlockKind::Image { url, .. } if url.starts_with("attachments/"))
    });
    assert!(
        has_local_image_block,
        "剪藏图片应解析为 BlockKind::Image 块并引用本地附件: {blocks:?}"
    );
    let table = blocks
        .iter()
        .find(|block| matches!(block.kind, BlockKind::Table))
        .expect("HTML 表格应转换为 Markdown 表格块");
    assert!(table.text.contains("| K | V |"), "table={:?}", table.text);
    assert!(table.text.contains("| a | b |"), "table={:?}", table.text);
    let attachment_files: Vec<_> = std::fs::read_dir(app.vault().root().join("attachments"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .collect();
    assert!(
        !attachment_files.is_empty(),
        "剪藏图片应写入 vault/attachments/"
    );
    let events = app.poll_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::ClipImported { note_id } if note_id == &id)),
        "应发出 ClipImported 事件: {events:?}"
    );
    let hits = app.index.lock().unwrap().search("Hello", 10).unwrap();
    assert!(hits.iter().any(|hit| hit.note_id == id), "剪藏正文应可搜索");

    // GET 单篇 flat
    let (code, body) = http_request(
        port,
        "GET",
        &format!("/notes/{}?token={token}", id.as_str()),
        "",
    );
    assert_eq!(code, 200, "body={body}");
    let note: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(note["id"], id.as_str());
    assert_eq!(note["title"], "Web Clip");
    assert_eq!(note["source_url"], "https://example.com/page");
    assert_eq!(note["parent_id"], "工作");
    assert!(note["created_time"].as_i64().unwrap() > 0);
    let note_body = note["body"].as_str().unwrap();
    assert!(
        note_body.contains("attachments/"),
        "剪藏正文应引用本地附件: {note_body}"
    );

    // PUT 更新：BlockId 复用 + 主动通知 UI
    let _ = app.open_note(&path).unwrap();
    let old_ids: Vec<u64> = app
        .open_note(&path)
        .unwrap()
        .0
        .blocks
        .iter()
        .map(|b| b.id.0)
        .collect();
    let _ = app.poll_events();
    let (code, body) = http_request(
        port,
        "PUT",
        &format!("/notes/{}?token={token}", id.as_str()),
        r##"{"title":"Updated Clip","body":"# Clip Heading\n\nnew body"}"##,
    );
    assert_eq!(code, 204, "body={body}");
    let (updated_fm, updated_blocks) = app.vault().read_note(&path).unwrap();
    assert_eq!(updated_fm.title, "Updated Clip");
    let new_text: String = updated_blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(new_text.contains("new body"), "更新正文应写盘: {new_text}");
    let (restored_doc, _) = app.open_note(&path).unwrap();
    let new_ids: Vec<u64> = restored_doc.blocks.iter().map(|b| b.id.0).collect();
    assert!(
        new_ids.iter().any(|id| old_ids.contains(id)),
        "未变块的 BlockId 应复用: old={old_ids:?} new={new_ids:?}"
    );
    let events = app.poll_events();
    assert!(
        events.iter().any(|event| matches!(event, BackendEvent::NoteChangedExternally { note_id, kind: ChangeKind::Modified, .. } if note_id == &id)),
        "剪藏更新应主动通知 UI: {events:?}"
    );

    // PUT 有未落盘 journal → 409，且不写盘
    app.vault()
        .journal_append(
            &id,
            &[Command::InsertText {
                at: karst_core::Cursor {
                    block: BlockId(1),
                    offset: 0,
                },
                text: "unsaved".to_owned(),
            }],
        )
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    let (code, body) = http_request(
        port,
        "PUT",
        &format!("/notes/{}?token={token}", id.as_str()),
        r#"{"title":"Blocked","body":"blocked"}"#,
    );
    assert_eq!(code, 409, "有 journal 未落盘编辑应返回 409: body={body}");
    assert_eq!(std::fs::read(&path).unwrap(), before, "409 时不得修改文件");
    app.vault().journal_clear(&id).unwrap();

    // DELETE → trash
    let (code, _) = http_request(
        port,
        "DELETE",
        &format!("/notes/{}?token={token}", id.as_str()),
        "",
    );
    assert_eq!(code, 204);
    assert!(!path.exists());
    let trashed = std::fs::read_dir(app.vault().trash_dir())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().contains(id.as_str()))
        .count();
    assert!(trashed >= 1, "删除应进入 trash");
    app.stop_clipper().unwrap();
}

#[test]
fn submit_ai_proposal_uses_mock_provider_and_emits_event() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "ai-note", "2026-12-19T15:00:00Z");
    let path = app.vault().note_path(&fm.id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Heading(2),
                text: "标题".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();
    let mut config = karst_vault::AppConfig::default();
    config.ai.provider = "mock".to_owned();
    app.vault().config_write(&config).unwrap();

    app.submit(Intent::RequestAiProposal {
        note_id: fm.id.clone(),
        auto: false,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });
    let events = app.poll_events();
    let proposal = events
        .iter()
        .find_map(|event| match event {
            BackendEvent::AiProposalReady { note_id, proposal } if note_id == &fm.id => {
                Some(proposal.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("应产生 AiProposalReady 事件: {events:?}"));
    assert!(proposal.summary.contains("ai-demo") || !proposal.summary.is_empty());
    assert_eq!(proposal.diff_preview.len(), 2);
    assert!(proposal.commands.iter().any(|cmd| matches!(
        cmd,
        Command::SetBlockKind {
            kind: BlockKind::Heading(1),
            ..
        }
    )));
    assert!(proposal.commands.iter().any(|cmd| matches!(
        cmd,
        Command::SetMeta { key, .. } if key == "tags"
    )));
    assert!(matches!(
        proposal.source,
        karst_core::AiSource::LocalModel { ref model } if model == "mock-m7a"
    ));
}

#[test]
fn ai_control_roundtrips_config_and_validates_inputs() {
    let (_tmp, app) = setup();
    let defaults = app.ai_config().unwrap();
    assert_eq!(defaults.mode, AiMode::Off);
    assert_eq!(defaults.ollama_host, "http://127.0.0.1:11434");
    assert!(defaults.auto_on_clip);

    let remote = AiConfigView {
        mode: AiMode::Remote,
        ollama_host: "http://127.0.0.1:11434".to_owned(),
        ollama_model: String::new(),
        remote_base_url: "https://api.example.com/v1".to_owned(),
        remote_model: "example-model".to_owned(),
        remote_api_key: "sk-test-secret".to_owned(),
        auto_on_clip: false,
    };
    app.set_ai_config(&remote).unwrap();
    let stored = app.vault().config_read().unwrap().unwrap();
    assert_eq!(stored.ai.provider, "remote");
    assert_eq!(stored.ai.remote_base_url, "https://api.example.com/v1");
    assert_eq!(stored.ai.remote_model, "example-model");
    assert_eq!(stored.ai.remote_api_key, "sk-test-secret");
    assert!(!stored.ai.auto_on_clip);
    assert_eq!(app.ai_config().unwrap(), remote);

    let bad_remote = AiConfigView {
        remote_base_url: "file:///etc/passwd".to_owned(),
        ..remote.clone()
    };
    assert!(app.set_ai_config(&bad_remote).is_err());
    assert_eq!(
        app.vault()
            .config_read()
            .unwrap()
            .unwrap()
            .ai
            .remote_base_url,
        "https://api.example.com/v1"
    );

    let empty_ollama = AiConfigView {
        mode: AiMode::Ollama,
        ollama_host: "   ".to_owned(),
        ..remote.clone()
    };
    assert!(app.set_ai_config(&empty_ollama).is_err());
    assert_eq!(
        app.vault().config_read().unwrap().unwrap().ai.provider,
        "remote"
    );

    let ollama = AiConfigView {
        mode: AiMode::Ollama,
        ollama_host: "http://127.0.0.1:11435".to_owned(),
        ollama_model: "qwen2.5:3b".to_owned(),
        ..remote
    };
    app.set_ai_config(&ollama).unwrap();
    assert_eq!(app.ai_config().unwrap(), ollama);
    assert_eq!(
        app.vault().config_read().unwrap().unwrap().ai.provider,
        "ollama"
    );
}

#[test]
fn auto_ai_request_respects_provider_and_auto_on_clip() {
    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "ai-auto", "2026-12-19T15:00:00Z");
    let path = app.vault().note_path(&fm.id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Heading(2),
                text: "标题".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();

    // 未配置模型：自动请求静默 no-op。
    app.submit(Intent::RequestAiProposal {
        note_id: fm.id.clone(),
        auto: true,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    });
    let events = app.poll_events();
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BackendEvent::AiProposalReady { .. } | BackendEvent::AiProposalUnavailable { .. }
        )),
        "未配置模型不应产生 AI 提案/错误事件: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::AiRequestFinished { .. })),
        "静默跳过也应发 AiRequestFinished 以清除生成中指示: {events:?}"
    );

    // 配置 mock 但关闭自动建议：仍然静默 no-op。
    let mut config = karst_vault::AppConfig::default();
    config.ai.provider = "mock".to_owned();
    config.ai.auto_on_clip = false;
    app.vault().config_write(&config).unwrap();
    app.submit(Intent::RequestAiProposal {
        note_id: fm.id.clone(),
        auto: true,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    });
    assert!(
        !app.poll_events()
            .iter()
            .any(|event| matches!(event, BackendEvent::AiProposalReady { .. })),
        "关闭自动建议不应产生 AI 提案"
    );

    // 开启自动建议后，剪藏式自动请求应产生提案。
    config.ai.auto_on_clip = true;
    app.vault().config_write(&config).unwrap();
    app.submit(Intent::RequestAiProposal {
        note_id: fm.id.clone(),
        auto: true,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });
    let events = app.poll_events();
    assert!(
        events.iter().any(|event| matches!(
            event,
            BackendEvent::AiProposalReady { note_id, .. } if note_id == &fm.id
        )),
        "应产生自动提案事件: {events:?}"
    );
}

#[test]
fn remote_ai_request_roundtrip_through_app_config() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    let (_tmp, app) = setup();
    let fm = note_meta(ID_A, "remote-note", "2026-12-19T15:00:00Z");
    let path = app.vault().note_path(&fm.id);
    app.vault()
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Heading(2),
                text: "标题".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();

    let proposal_json = serde_json::json!({
        "summary": "规范标题层级",
        "commands": [{"op": "set_block_kind", "block": 1, "kind": {"heading": 1}}]
    })
    .to_string();
    let response_body = serde_json::json!({
        "choices": [{"message": {"content": proposal_json}}]
    })
    .to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut data = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = stream.read(&mut tmp).unwrap_or(0);
            if n == 0 {
                break;
            }
            data.extend_from_slice(&tmp[..n]);
            if let Some(pos) = data.windows(4).position(|window| window == b"\r\n\r\n")
                && data.len() > pos + 4
            {
                break;
            }
        }
        captured
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(&data).into_owned());
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    });

    let mut config = karst_vault::AppConfig::default();
    config.ai.provider = "remote".to_owned();
    config.ai.remote_base_url = format!("http://127.0.0.1:{}/v1", addr.port());
    config.ai.remote_model = "remote-model".to_owned();
    config.ai.remote_api_key = "secret-key".to_owned();
    app.vault().config_write(&config).unwrap();

    app.submit(Intent::RequestAiProposal {
        note_id: fm.id.clone(),
        auto: false,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    });
    server.join().unwrap();
    let events = app.poll_events();
    let proposal = events
        .iter()
        .find_map(|event| match event {
            BackendEvent::AiProposalReady { note_id, proposal } if note_id == &fm.id => {
                Some(proposal.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("应产生 AiProposalReady 事件: {events:?}"));
    assert!(matches!(
        proposal.source,
        karst_core::AiSource::Remote { ref provider, ref model }
            if provider == "openai-compatible" && model == "remote-model"
    ));
    assert!(proposal.commands.iter().any(|cmd| matches!(
        cmd,
        Command::SetBlockKind {
            kind: BlockKind::Heading(1),
            ..
        }
    )));
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 1);
    assert!(
        captured[0].starts_with("POST /v1/chat/completions "),
        "{}",
        captured[0]
    );
    assert!(
        captured[0]
            .to_ascii_lowercase()
            .contains("bearer secret-key")
    );
}

#[test]
fn manual_ai_request_uses_snapshot_and_records_base_content_hash() {
    let (_tmp, app) = setup();
    let mut disk_fm = note_meta(ID_A, "disk-note", "2026-12-19T15:00:00Z");
    disk_fm.tags = vec!["ai-demo".to_owned()];
    let path = app.vault().note_path(&disk_fm.id);
    app.vault()
        .write_note(
            &path,
            &disk_fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Heading(1),
                text: "磁盘版本".to_owned(),
            }],
        )
        .unwrap();
    app.update_note_index(&path).unwrap();
    let mut config = karst_vault::AppConfig::default();
    config.ai.provider = "mock".to_owned();
    app.vault().config_write(&config).unwrap();

    // 编辑器快照（含未保存修改：H2 且无 ai-demo 标签，磁盘上是 H1 + ai-demo）
    let snapshot = karst_core::Document {
        meta: karst_core::Frontmatter {
            id: disk_fm.id.clone(),
            ..karst_core::Frontmatter::default()
        },
        blocks: vec![Block {
            id: BlockId(1),
            kind: BlockKind::Heading(2),
            text: "编辑器未保存版本".to_owned(),
        }],
    };
    let snapshot_hash = karst_core::document_content_hash(&snapshot);
    app.submit(Intent::RequestAiProposal {
        note_id: disk_fm.id.clone(),
        auto: false,
        snapshot: Some(snapshot),
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    });
    let events = app.poll_events();
    let proposal = events
        .iter()
        .find_map(|event| match event {
            BackendEvent::AiProposalReady { note_id, proposal } if note_id == &disk_fm.id => {
                Some(proposal.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("应产生 AiProposalReady 事件: {events:?}"));
    assert_eq!(
        proposal.base_content_hash, snapshot_hash,
        "base_content_hash 应基于编辑器快照"
    );
    assert!(
        proposal.commands.iter().any(|cmd| matches!(
            cmd,
            Command::SetBlockKind {
                kind: BlockKind::Heading(1),
                ..
            }
        )),
        "Mock 应基于快照中的 H2 生成建议（磁盘是 H1 不会生成）: {:?}",
        proposal.commands
    );
    assert!(
        proposal.commands.iter().any(|cmd| matches!(
            cmd,
            Command::SetMeta { key, .. } if key == "tags"
        )),
        "快照无 ai-demo 标签应生成补标签建议"
    );
}

fn run_clip_degrade_case(
    provider: &str,
    auto_on_clip: bool,
    ollama_host: &str,
) -> (u16, Vec<BackendEvent>, bool) {
    let tmp = TempDir::new("app-ai-degrade");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let mut config = karst_vault::AppConfig::default();
    config.clipper.enabled = true;
    config.clipper.token = "test-token".to_owned();
    config.clipper.port = None;
    config.ai.provider = provider.to_owned();
    config.ai.auto_on_clip = auto_on_clip;
    config.ai.ollama_host = ollama_host.to_owned();
    vault.config_write(&config).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let app = App::new(vault, index).unwrap();
    let _ = app.poll_events();
    let status = app.clipper_status();
    assert!(status.running, "剪藏服务应启动: {status:?}");
    let port = status.port.unwrap();
    let token = app.clipper_token().unwrap();
    let (code, body) = http_request(
        port,
        "POST",
        &format!("/notes?token={token}"),
        r#"{"title":"降级剪藏","body":"<p>降级测试正文</p>","tags":["degrade"]}"#,
    );
    assert_eq!(code, 201, "剪藏应成功落盘: {body}");
    let created: serde_json::Value = serde_json::from_str(&body).unwrap();
    let id = NoteId::parse(created["id"].as_str().unwrap()).unwrap();
    let _ = app.poll_events();

    // 模拟 UI 收到 ClipImported 后提交的自动请求
    app.submit(Intent::RequestAiProposal {
        note_id: id.clone(),
        auto: true,
        snapshot: None,
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    });
    let events = app.poll_events();
    let note_exists = app
        .vault()
        .note_path_for_id(&id)
        .unwrap()
        .is_some_and(|path| path.is_file());
    // 应用仍可正常读写：剪藏笔记内容可读取
    if note_exists {
        let path = app.vault().note_path_for_id(&id).unwrap().unwrap();
        let (fm, blocks) = app.vault().read_note(&path).unwrap();
        assert_eq!(fm.title, "降级剪藏");
        assert!(blocks.iter().any(|b| b.text.contains("降级测试正文")));
    }
    (code, events, note_exists)
}

#[test]
fn clip_auto_ai_degrades_cleanly_for_off_auto_off_and_ollama_down() {
    // 1) provider = off：剪藏 201，无提案、无不可用事件，不崩溃
    let (code, events, exists) = run_clip_degrade_case("off", true, "http://127.0.0.1:11434");
    assert_eq!(code, 201);
    assert!(exists, "剪藏笔记应落盘");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiRequestFinished { .. })),
        "自动请求静默结束也应发 Finished: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiProposalReady { .. })),
        "provider off 不应产生提案: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiProposalUnavailable { .. })),
        "自动请求在 off 时应静默: {events:?}"
    );

    // 2) auto_on_clip = false（即使配置了 mock）：剪藏 201，无提案
    let (code, events, exists) = run_clip_degrade_case("mock", false, "http://127.0.0.1:11434");
    assert_eq!(code, 201);
    assert!(exists);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiRequestFinished { .. })),
        "auto_on_clip=false 结束也应发 Finished: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiProposalReady { .. })),
        "关闭自动建议不应产生提案: {events:?}"
    );

    // 3) Ollama 未启动（指向未监听端口）：剪藏 201，无提案，事件提示不可用，不崩溃
    let (code, events, exists) = run_clip_degrade_case("ollama", true, "http://127.0.0.1:1");
    assert_eq!(code, 201);
    assert!(exists);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiRequestFinished { .. })),
        "Ollama 失败结束也应发 Finished: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackendEvent::AiProposalReady { .. })),
        "Ollama 不可用不应产生提案: {events:?}"
    );
    assert!(
        events.iter().any(|e| matches!(
            e,
            BackendEvent::AiProposalUnavailable { reason, .. } if reason.contains("Ollama")
        )),
        "应发出 Ollama 不可用事件: {events:?}"
    );
}

#[test]
fn submit_filtered_search_returns_only_allowed_note_ids() {
    let (_tmp, app) = setup();
    let id_a = NoteId::parse(ID_A).unwrap();
    let id_b = NoteId::parse("11111111111111111111111111111111").unwrap();
    for (id, title) in [(&id_a, "filter-a"), (&id_b, "filter-b")] {
        let mut fm = note_meta(id.as_str(), title, "2026-12-19T15:00:00Z");
        fm.id = id.clone();
        let path = app.vault().note_path(&fm.id);
        app.vault()
            .write_note(
                &path,
                &fm,
                &[Block {
                    id: BlockId(0),
                    kind: BlockKind::Paragraph,
                    text: "shared keyword".to_owned(),
                }],
            )
            .unwrap();
        app.update_note_index(&path).unwrap();
    }

    app.submit(Intent::Search {
        query: "shared".to_owned(),
        request_id: 7,
        allowed_note_ids: Some(vec![id_b.clone()]),
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });
    let events = app.poll_events();
    let hits = events
        .iter()
        .find_map(|event| match event {
            BackendEvent::SearchResults {
                request_id: 7,
                result,
            } => Some(result.clone().expect("搜索应成功")),
            _ => None,
        })
        .expect("应收到 SearchResults");
    assert_eq!(hits.len(), 1, "只应返回白名单内的笔记: {hits:?}");
    assert_eq!(hits[0].note_id, id_b);

    // 空白名单直接返回空结果
    app.submit(Intent::Search {
        query: "shared".to_owned(),
        request_id: 8,
        allowed_note_ids: Some(Vec::new()),
    });
    app.rt_handle.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    });
    let events = app.poll_events();
    let hits = events
        .iter()
        .find_map(|event| match event {
            BackendEvent::SearchResults {
                request_id: 8,
                result,
            } => Some(result.clone().expect("搜索应成功")),
            _ => None,
        })
        .expect("应收到 SearchResults");
    assert!(hits.is_empty());
}
