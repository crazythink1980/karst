//! 单测临时目录辅助（仅 `cfg(test)`；不引 `tempfile`）。

use std::path::{Path, PathBuf};

use crate::IndexDb;
use karst_core::{Block, BlockId, NoteId, ParsedNote};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// 测试结束（Drop）时递归删除的临时目录。
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("karst-index-test-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("应能创建测试临时目录");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn upsert_test_note(db: &mut IndexDb, n: u64, title: &str, text: &str) {
    use karst_core::{BlockKind, Frontmatter};

    let id = NoteId::parse(&format!("{n:032x}")).unwrap();
    let parsed = ParsedNote {
        frontmatter: Frontmatter {
            id: id.clone(),
            title: title.to_owned(),
            created: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
            updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
            tags: Vec::new(),
            source_url: None,
            extra: Default::default(),
        },
        blocks: vec![Block {
            id: BlockId(n),
            kind: BlockKind::Paragraph,
            text: text.to_owned(),
        }],
    };
    db.upsert_from_parsed(
        &id,
        &PathBuf::from(format!("/vault/notes/{n:032x}.md")),
        &parsed,
        karst_core::fnv1a64(text.as_bytes()),
    )
    .unwrap();
}
