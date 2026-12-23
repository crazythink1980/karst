//! notify 文件事件的防抖消费、索引更新与外部变更事件推送。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use karst_core::ParsedNote;
use karst_index::IndexDb;
use karst_ui::backend::Waker;
use karst_ui::{BackendEvent, ChangeKind};
use karst_vault::{FileEvent, Vault, VaultWatcher};

use crate::backend::restore_blocks_with_index;

/// notify 事件消费任务：200ms 防抖 → 按路径去重（同路径保留最后一个）→ 逐个处理 → waker 唤醒。
pub(crate) async fn consume_file_events(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<FileEvent>,
    vault: Vault,
    index: Arc<Mutex<IndexDb>>,
    events: Arc<Mutex<Vec<BackendEvent>>>,
    waker: Arc<Mutex<Option<Waker>>>,
    watcher: Arc<VaultWatcher>,
) {
    while let Some(first) = rx.recv().await {
        // 200ms 防抖：sleep 期间可能收到更多事件
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut batch = vec![first];
        while let Ok(next) = rx.try_recv() {
            batch.push(next);
        }
        // 按路径去重：同路径保留最后一个
        let mut by_path: HashMap<PathBuf, FileEvent> = HashMap::new();
        for ev in batch {
            let path = match &ev {
                FileEvent::Created(p) | FileEvent::Changed(p) | FileEvent::Removed(p) => p.clone(),
            };
            by_path.insert(path, ev);
        }
        for ev in by_path.into_values() {
            process_file_event(ev, &vault, &index, &events, &watcher);
        }
        // 唤醒 UI
        if let Ok(w) = waker.lock()
            && let Some(f) = w.as_ref()
        {
            f();
        }
    }
}

/// 处理单个文件事件：更新索引 + 推 `NoteChangedExternally`（UI 按 §10.5 三态矩阵处理）。
pub(crate) fn process_file_event(
    event: FileEvent,
    vault: &Vault,
    index: &Arc<Mutex<IndexDb>>,
    events: &Arc<Mutex<Vec<BackendEvent>>>,
    watcher: &VaultWatcher,
) {
    match event {
        FileEvent::Created(path) | FileEvent::Changed(path) => {
            // 读 .md（一次读盘同时得到解析结果与内容哈希）→ 去重 → 更新索引 → 推事件
            let (fm, raw_blocks, content_hash) = match vault.read_note_with_hash(&path) {
                Ok(note) => note,
                Err(e) => {
                    eprintln!(
                        "karst-app: 忽略无法解析的笔记文件（{}）：{e}",
                        path.display()
                    );
                    return;
                }
            };
            // 消费任务二次判定：watcher 回调可能因登记时序漏判自身写入。
            if watcher.is_recent_write(&path, content_hash) {
                return;
            }
            let mut db = index.lock().expect("index 锁可用");
            let old_blocks = match db.note_old_blocks(&fm.id) {
                Ok(blocks) => blocks,
                Err(e) => {
                    eprintln!("karst-app: 读取旧块失败，跳过索引更新：{e}");
                    return;
                }
            };
            let blocks = match restore_blocks_with_index(&mut db, &fm.id, &old_blocks, &raw_blocks)
            {
                Ok(blocks) => blocks,
                Err(e) => {
                    eprintln!("karst-app: 分配 BlockId 失败，跳过索引更新：{e}");
                    return;
                }
            };
            let parsed = ParsedNote {
                frontmatter: fm.clone(),
                blocks,
            };
            let _ = db.upsert_from_parsed(&fm.id, &path, &parsed, content_hash);
            drop(db);
            events
                .lock()
                .expect("events 锁可用")
                .push(BackendEvent::NoteChangedExternally {
                    note_id: fm.id,
                    path,
                    kind: ChangeKind::Modified,
                });
        }
        FileEvent::Removed(path) => {
            // 删除事件可能在文件被立即重建后才被消费：以当前文件状态为准，
            // 若路径已重新存在，按修改处理而不是误删索引。
            if path.is_file() {
                process_file_event(FileEvent::Changed(path), vault, index, events, watcher);
                return;
            }
            // 以索引中记录的 path → note_id 为准，支持手动重命名后的删除。
            let note_id = {
                let db = index.lock().expect("index 锁可用");
                match db.note_id_by_path(&path) {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("karst-app: 按路径查询 note_id 失败：{e}");
                        None
                    }
                }
            };
            let Some(note_id) = note_id else {
                // 索引尚无该路径（例如文件刚创建即被删）：仍刷新笔记列表。
                let notes = vault.list_notes().unwrap_or_default();
                events
                    .lock()
                    .expect("events 锁可用")
                    .push(BackendEvent::NoteList(notes));
                return;
            };
            {
                let mut db = index.lock().expect("index 锁可用");
                let _ = db.remove_note(&note_id);
            }
            events
                .lock()
                .expect("events 锁可用")
                .push(BackendEvent::NoteChangedExternally {
                    note_id,
                    path,
                    kind: ChangeKind::Removed,
                });
        }
    }
}
