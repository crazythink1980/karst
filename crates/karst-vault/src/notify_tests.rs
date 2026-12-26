use super::*;

impl VaultWatcher {
    fn recent_writes_len(&self) -> usize {
        self.recent_writes
            .lock()
            .expect("锁可用")
            .values()
            .map(Vec::len)
            .sum()
    }
}
use crate::test_support::TempDir;
use karst_core::NoteId;
use notify::Event;

fn event(kind: notify::EventKind, path: &Path) -> Event {
    Event::new(kind).add_path(path.to_path_buf())
}

fn modify_data() -> notify::EventKind {
    notify::EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Any))
}

fn modify_metadata() -> notify::EventKind {
    notify::EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any))
}

fn empty_rw() -> RecentWrites {
    Arc::new(Mutex::new(HashMap::new()))
}

fn notes_dir_of(vault: &Vault) -> PathBuf {
    vault.notes_dir()
}

fn vault_with_note(vault_root: &Path, content: &[u8]) -> (Vault, PathBuf) {
    let vault = Vault::open(vault_root.to_path_buf()).expect("open 应成功");
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = vault.note_path(&id);
    std::fs::write(&path, content).expect("写测试文件应成功");
    (vault, path)
}

#[test]
fn non_notes_paths_are_filtered_out() {
    let tmp = TempDir::new("notify-filter");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let rw = empty_rw();

    // .karst/ 下（不在 notes/）→ None
    let karst_path = tmp.path().join("vault").join(".karst").join("x.log");
    assert_eq!(
        translate_event(
            &event(modify_data(), &karst_path),
            &rw,
            &notes_dir_of(&vault)
        ),
        None
    );
    // 完全无关路径 → None
    assert_eq!(
        translate_event(
            &event(modify_data(), Path::new("/elsewhere/a.md")),
            &rw,
            &notes_dir_of(&vault)
        ),
        None
    );
}

#[test]
fn non_md_and_temp_files_are_filtered_out() {
    let tmp = TempDir::new("notify-nonmd");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let rw = empty_rw();

    // 非 .md
    let txt = notes.join("readme.txt");
    assert_eq!(
        translate_event(&event(modify_data(), &txt), &rw, &notes),
        None
    );
    // 临时文件（`.` 开头）
    let tmpfile = notes.join(".note.md.tmp-123-0");
    assert_eq!(
        translate_event(&event(modify_data(), &tmpfile), &rw, &notes),
        None
    );
    // 空路径列表 → None
    let empty = Event::new(modify_data());
    assert_eq!(translate_event(&empty, &rw, &notes), None);
}

#[test]
fn notebook_paths_and_hidden_or_deep_directories_share_flat_filter() {
    let tmp = TempDir::new("notify-flat");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let rw = empty_rw();

    let notebook_note = notes.join("工作").join("a.md");
    assert_eq!(
        translate_event(&event(modify_data(), &notebook_note), &rw, &notes),
        Some(FileEvent::Changed(notebook_note))
    );
    // 深层目录不在扁平笔记模型内
    let deep = notes.join("工作").join("子目录").join("a.md");
    assert_eq!(
        translate_event(&event(modify_data(), &deep), &rw, &notes),
        None
    );
    // 隐藏目录组件与 list_notes 一样忽略
    let hidden = notes.join(".hidden").join("a.md");
    assert_eq!(
        translate_event(&event(modify_data(), &hidden), &rw, &notes),
        None
    );
    // 隐藏文件名同样忽略
    let hidden_file = notes.join("工作").join(".a.md");
    assert_eq!(
        translate_event(&event(modify_data(), &hidden_file), &rw, &notes),
        None
    );
}

#[test]
fn access_open_events_are_ignored_before_hash_read() {
    let tmp = TempDir::new("notify-access");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let md = notes.join("a.md");
    std::fs::write(&md, b"hello").unwrap();
    let rw = empty_rw();
    // 文件存在且可读：Access 事件仍必须在读取 hash 前返回 None（否则读本身会再次
    // 触发 OPEN/CLOSE_NOWRITE，形成 inotify 自激循环）。
    for kind in [
        notify::EventKind::Access(notify::event::AccessKind::Open(
            notify::event::AccessMode::Any,
        )),
        notify::EventKind::Access(notify::event::AccessKind::Close(
            notify::event::AccessMode::Read,
        )),
    ] {
        assert_eq!(
            translate_event(&event(kind, &md), &rw, &notes),
            None,
            "Access 事件应在读 hash 之前被过滤"
        );
    }
}

#[test]
fn modify_metadata_is_ignored() {
    let tmp = TempDir::new("notify-meta");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let md = notes.join("a.md");
    assert_eq!(
        translate_event(&event(modify_metadata(), &md), &empty_rw(), &notes),
        None
    );
}

#[test]
fn modify_any_and_other_kinds_map_to_changed() {
    let tmp = TempDir::new("notify-modify");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let md = notes.join("a.md");
    let rw = empty_rw();

    assert_eq!(
        translate_event(
            &event(notify::EventKind::Modify(ModifyKind::Any), &md),
            &rw,
            &notes
        ),
        Some(FileEvent::Changed(md.clone()))
    );
    assert_eq!(
        translate_event(
            &event(notify::EventKind::Modify(ModifyKind::Other), &md),
            &rw,
            &notes
        ),
        Some(FileEvent::Changed(md.clone()))
    );
    assert_eq!(
        translate_event(&event(modify_data(), &md), &rw, &notes),
        Some(FileEvent::Changed(md.clone()))
    );
}

#[test]
fn create_and_remove_map_correctly() {
    let tmp = TempDir::new("notify-create-remove");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let notes = notes_dir_of(&vault);
    let md = notes.join("new.md");
    let rw = empty_rw();

    // Create：文件不存在也发（跳过 hash 比较）
    assert_eq!(
        translate_event(
            &event(
                notify::EventKind::Create(notify::event::CreateKind::File),
                &md
            ),
            &rw,
            &notes
        ),
        Some(FileEvent::Created(md.clone()))
    );
    // Remove：文件不存在 → 不读盘，直接发
    assert_eq!(
        translate_event(
            &event(
                notify::EventKind::Remove(notify::event::RemoveKind::File),
                &md
            ),
            &rw,
            &notes
        ),
        Some(FileEvent::Removed(md.clone()))
    );
}

#[test]
fn recent_write_with_matching_hash_is_deduplicated() {
    let tmp = TempDir::new("notify-dedupe");
    let (vault, path) = vault_with_note(&tmp.path().join("vault"), b"hello");
    let notes = notes_dir_of(&vault);
    let rw = empty_rw();
    let hash = fnv1a64(b"hello");
    rw.lock()
        .unwrap()
        .insert(path.clone(), vec![(hash, Instant::now())]);

    // 匹配 → None
    assert_eq!(
        translate_event(&event(modify_data(), &path), &rw, &notes),
        None
    );

    // 内容被外部改了 → hash 不匹配 → Some(Changed)
    std::fs::write(&path, b"external edit").unwrap();
    assert_eq!(
        translate_event(&event(modify_data(), &path), &rw, &notes),
        Some(FileEvent::Changed(path.clone()))
    );

    // hash 匹配但 TTL 过期 → Some（外部修改）
    let expired: RecentWrites = Arc::new(Mutex::new(HashMap::new()));
    expired.lock().unwrap().insert(
        path.clone(),
        vec![(
            hash,
            Instant::now() - RECENT_WRITE_TTL - Duration::from_secs(1),
        )],
    );
    std::fs::write(&path, b"hello").unwrap();
    assert_eq!(
        translate_event(&event(modify_data(), &path), &expired, &notes),
        Some(FileEvent::Changed(path.clone()))
    );
}

#[test]
fn recent_write_ttl_entries_are_cleaned_on_event() {
    let tmp = TempDir::new("notify-ttl");
    let (vault, path) = vault_with_note(&tmp.path().join("vault"), b"data");
    let notes = notes_dir_of(&vault);
    let rw = empty_rw();
    let hash = fnv1a64(b"data");
    rw.lock().unwrap().insert(
        path.clone(),
        vec![(
            hash,
            Instant::now() - RECENT_WRITE_TTL - Duration::from_secs(1),
        )],
    );
    assert_eq!(rw.lock().unwrap().len(), 1);

    // 事件触发 retain 清理过期条目
    let _ = translate_event(&event(modify_data(), &path), &rw, &notes);
    assert_eq!(rw.lock().unwrap().len(), 0);
}

#[test]
fn watcher_new_success_and_register() {
    let tmp = TempDir::new("notify-new");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<FileEvent>();
    let watcher = VaultWatcher::new(&vault, move |ev| {
        let _ = tx.send(ev);
    })
    .expect("notes/ 存在，new 应成功");
    assert_eq!(watcher.recent_writes_len(), 0);

    let path = vault.note_path(&NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap());
    // register 只改登记表；真实文件系统事件是否到达 channel 依赖 OS 时序（不做断言）
    watcher.register_recent_write(&path, fnv1a64(b"abc"));
    assert_eq!(watcher.recent_writes_len(), 1);
    watcher.register_recent_write(&path, fnv1a64(b"def"));
    assert_eq!(watcher.recent_writes_len(), 2, "同路径保留多个 hash");
    assert!(watcher.is_recent_write(&path, fnv1a64(b"abc")));
    assert!(watcher.is_recent_write(&path, fnv1a64(b"def")));
    // rx 仍绑定（证明回调可向 channel 发送；不做 try_recv 断言，事件时序依赖 OS）
    let _ = &rx;
}

#[test]
fn translate_event_checks_all_recent_hashes_for_path() {
    let tmp = TempDir::new("notify-multi-hash");
    let (vault, path) = vault_with_note(&tmp.path().join("vault"), b"hello");
    let notes = notes_dir_of(&vault);
    let rw = empty_rw();
    let hash = fnv1a64(b"hello");
    rw.lock().unwrap().insert(
        path.clone(),
        vec![(fnv1a64(b"old"), Instant::now()), (hash, Instant::now())],
    );

    assert_eq!(
        translate_event(&event(modify_data(), &path), &rw, &notes),
        None,
        "多个登记 hash 中任意一个匹配都应去重"
    );
}

#[test]
fn is_recent_write_handles_multiple_hashes_and_expiry() {
    let tmp = TempDir::new("notify-is-recent");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let watcher = VaultWatcher::new(&vault, |_| {}).unwrap();
    let path = vault.notes_dir().join("a.md");
    watcher.register_recent_write(&path, 11);
    watcher.register_recent_write(&path, 22);
    assert!(watcher.is_recent_write(&path, 11));
    assert!(watcher.is_recent_write(&path, 22));
    assert!(!watcher.is_recent_write(&path, 33));

    watcher.recent_writes.lock().unwrap().insert(
        path.clone(),
        vec![(
            11,
            Instant::now() - RECENT_WRITE_TTL - Duration::from_secs(1),
        )],
    );
    assert!(!watcher.is_recent_write(&path, 11));
}

#[test]
fn watcher_new_fails_when_notes_dir_missing() {
    // 不经 Vault::open：直接创建一个空 Vault 根（root 是私有字段，用 open 后手动删 notes/）
    let tmp = TempDir::new("notify-missing");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    std::fs::remove_dir_all(vault.notes_dir()).unwrap();
    let result = VaultWatcher::new(&vault, |_| {});
    assert!(result.is_err());
}

#[test]
fn file_event_is_debug_and_clone() {
    let e = FileEvent::Changed(PathBuf::from("/x.md"));
    assert_eq!(e.clone(), e);
    assert!(format!("{e:?}").contains("Changed"));
}
