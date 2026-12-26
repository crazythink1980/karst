use super::*;
use std::path::{Path, PathBuf};

use karst_core::{Block, BlockKind, Command, Frontmatter, NoteId, ParsedNote};
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{Annotations, Backend, BackendEvent, ChangeKind, Intent, NoteStore, UiError};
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
