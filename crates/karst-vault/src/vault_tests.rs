use super::*;
use crate::test_support::TempDir;
use karst_core::{BlockId, BlockKind, Frontmatter, NoteId, parse_rfc3339_utc};

fn note_id(hex: &str) -> NoteId {
    NoteId::parse(hex).expect("测试用 NoteId 应合法")
}

fn id_a() -> NoteId {
    note_id("9f2c7a1b4e8d4f60a3c5b7d9e1f20304")
}

fn fm_with(title: &str, updated: &str) -> Frontmatter {
    Frontmatter {
        id: id_a(),
        title: title.to_owned(),
        created: parse_rfc3339_utc("2026-12-19T14:30:00Z").unwrap(),
        updated: parse_rfc3339_utc(updated).unwrap(),
        tags: Vec::new(),
        source_url: None,
        extra: Default::default(),
    }
}

#[test]
fn open_creates_full_directory_structure() {
    let tmp = TempDir::new("vault-open");
    let root = tmp.path().join("my-vault");
    let vault = Vault::open(root.clone()).unwrap();
    assert_eq!(vault.root(), root.as_path());
    for dir in [
        root.clone(),
        root.join("notes"),
        root.join("attachments"),
        root.join(".karst"),
        root.join(".karst").join("journal"),
        root.join(".karst").join("sessions"),
    ] {
        assert!(dir.is_dir(), "缺少目录 {}", dir.display());
    }
    // 再次 open 幂等
    let vault2 = Vault::open(root.clone()).unwrap();
    assert_eq!(vault2.root(), root.as_path());
}

#[test]
fn note_path_uses_note_id_as_file_name() {
    let tmp = TempDir::new("vault-notepath");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let p = vault.note_path(&id_a());
    assert_eq!(
        p,
        tmp.path()
            .join("notes")
            .join("9f2c7a1b4e8d4f60a3c5b7d9e1f20304.md")
    );
}

#[test]
fn safe_file_stem_neutralizes_path_separators() {
    assert_eq!(safe_file_stem("main"), "main");
    assert_eq!(safe_file_stem("a/b\\c.."), "a_b_c__");
    assert_eq!(safe_file_stem("note-id_1"), "note-id_1");
}

#[test]
fn write_then_read_note_roundtrips_frontmatter_and_blocks() {
    let tmp = TempDir::new("vault-roundtrip");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("我的标题", "2026-12-19T15:00:00Z");
    let blocks = vec![
        Block {
            id: BlockId(0),
            kind: BlockKind::Heading(1),
            text: "标题 Title".to_owned(),
        },
        Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: "正文 **粗体** 与 `code`".to_owned(),
        },
        Block {
            id: BlockId(0),
            kind: BlockKind::CodeBlock {
                lang: Some("rust".to_owned()),
            },
            text: "fn main() {}\n".to_owned(),
        },
        Block {
            id: BlockId(0),
            kind: BlockKind::Quote { callout: None },
            text: "引用一\n引用二".to_owned(),
        },
        Block {
            id: BlockId(0),
            kind: BlockKind::Divider,
            text: String::new(),
        },
    ];
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &blocks).expect("写笔记应成功");
    assert!(path.is_file());

    let (fm2, blocks2) = vault.read_note(&path).expect("读笔记应成功");
    assert_eq!(fm2, fm);
    let pairs = |bs: &[Block]| -> Vec<(BlockKind, String)> {
        bs.iter()
            .map(|b| (b.kind.clone(), b.text.clone()))
            .collect()
    };
    assert_eq!(pairs(&blocks2), pairs(&blocks));
    // 解析出的块 ID 是占位 BlockId(0)
    assert!(blocks2.iter().all(|b| b.id == BlockId(0)));
}

#[test]
fn read_missing_note_is_io_error() {
    let tmp = TempDir::new("vault-readmissing");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let err = vault.read_note(&tmp.path().join("nope.md")).unwrap_err();
    assert!(matches!(err, VaultError::Io { .. }));
}

#[test]
fn write_note_with_empty_blocks_roundtrips_to_single_empty_paragraph() {
    // 空块列表可写入；读回时为空段落（不变量 1）
    let tmp = TempDir::new("vault-emptyblocks");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("空", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[]).expect("空块列表可写入");
    let (_, blocks) = vault.read_note(&path).unwrap();
    assert_eq!(blocks.len(), 1); // 读回时为空段落（不变量 1）
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].text, "");
}

#[test]
fn list_notes_empty_dir_returns_empty() {
    let tmp = TempDir::new("vault-list-empty");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    assert!(vault.list_notes().unwrap().is_empty());
}

#[test]
fn list_notes_returns_one_note() {
    let tmp = TempDir::new("vault-list-one");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("唯一的笔记", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    vault
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Paragraph,
                text: "内容".to_owned(),
            }],
        )
        .unwrap();
    let list = vault.list_notes().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, fm.id);
    assert_eq!(list[0].title, "唯一的笔记");
    assert_eq!(list[0].path, path);
    assert_eq!(list[0].updated, fm.updated);
}

#[test]
fn list_notes_derives_title_from_heading_when_frontmatter_title_missing() {
    let tmp = TempDir::new("vault-list-derived-title");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    vault
        .write_note(
            &path,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Heading(1),
                text: "**Karst** Markdown 编辑器设计规范".to_owned(),
            }],
        )
        .unwrap();
    let list = vault.list_notes().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "Karst Markdown 编辑器设计规范");
}

#[test]
fn list_notes_sorted_by_updated_desc_and_ignores_non_md() {
    let tmp = TempDir::new("vault-list-three");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let ids = [
        "9f2c7a1b4e8d4f60a3c5b7d9e1f20304",
        "11111111111111111111111111111111",
        "22222222222222222222222222222222",
    ];
    let times = [
        "2026-12-19T12:00:00Z",
        "2026-12-19T16:00:00Z",
        "2026-12-19T14:00:00Z",
    ];
    let titles = ["oldest", "newest", "middle"];
    for i in 0..3 {
        let mut fm = fm_with(titles[i], times[i]);
        fm.id = note_id(ids[i]);
        let path = vault.note_path(&fm.id);
        vault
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
    }
    // 非 .md 文件与隐藏文件不应出现在列表
    fs::write(vault.notes_dir().join("readme.txt"), b"ignore").unwrap();
    fs::write(vault.notes_dir().join(".hidden.md.tmp-1-0"), b"ignore").unwrap();
    // 解析失败（无 frontmatter）的 .md 被跳过
    fs::write(vault.notes_dir().join("broken.md"), b"# no frontmatter\n").unwrap();

    let list = vault.list_notes().unwrap();
    let titles_out: Vec<&str> = list.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles_out, vec!["newest", "middle", "oldest"]);
    // 路径是 notes 下的完整路径
    assert!(list.iter().all(|n| n.path.starts_with(vault.notes_dir())));
}

#[test]
fn list_notes_missing_directory_returns_empty() {
    let tmp = TempDir::new("vault-list-missing");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    // 打开后删除 notes/ 模拟目录缺失
    std::fs::remove_dir_all(vault.notes_dir()).unwrap();
    assert!(vault.list_notes().unwrap().is_empty());
}

#[test]
fn store_attachment_is_content_addressed_and_deduplicated() {
    let tmp = TempDir::new("vault-attach");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let bytes = b"\x89PNG\r\n\x1a\n fake image bytes";
    let rel = vault.store_attachment(bytes, "PNG").unwrap();
    assert_eq!(rel.parent().unwrap(), std::path::Path::new("attachments"));
    let name = rel.file_name().unwrap().to_string_lossy();
    assert!(name.ends_with(".png"), "扩展名应规范化为小写: {name}");
    assert_eq!(
        name.len(),
        64 + 1 + 3,
        "文件名应为 sha256 hex + 扩展名: {name}"
    );
    let full = vault.root().join(&rel);
    assert_eq!(std::fs::read(&full).unwrap(), bytes);

    // 相同内容复用同一路径，不重复写盘
    let rel2 = vault.store_attachment(bytes, "png").unwrap();
    assert_eq!(rel2, rel);
    // 不同内容生成不同路径
    let rel3 = vault.store_attachment(b"other", "png").unwrap();
    assert_ne!(rel3, rel);
}

#[test]
fn store_attachment_sanitizes_extension() {
    let tmp = TempDir::new("vault-attach-ext");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let rel = vault.store_attachment(b"x", "../evil\0").unwrap();
    let name = rel.file_name().unwrap().to_string_lossy();
    assert!(name.ends_with(".evil"), "应只保留字母数字: {name}");
    assert!(!name.contains('/') && !name.contains('\\'));
    let rel = vault.store_attachment(b"y", "").unwrap();
    assert!(rel.file_name().unwrap().to_string_lossy().ends_with(".bin"));
}

#[test]
fn orphan_attachments_detects_unreferenced_and_deletes_only_valid_paths() {
    let tmp = TempDir::new("vault-orphans");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("note", "2026-12-19T15:00:00Z");
    let referenced = vault.store_attachment(b"used", "png").unwrap();
    let orphan = vault.store_attachment(b"orphan", "png").unwrap();
    let referenced_name = referenced
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let note = vault.note_path(&fm.id);
    vault
        .write_note(
            &note,
            &fm,
            &[Block {
                id: BlockId(0),
                kind: BlockKind::Image {
                    url: referenced.to_string_lossy().replace('\\', "/"),
                    alt: "图".to_owned(),
                },
                text: format!("![图]({})", referenced.to_string_lossy().replace('\\', "/")),
            }],
        )
        .unwrap();
    let orphans = vault.orphan_attachments().unwrap();
    assert_eq!(orphans, vec![orphan.clone()]);
    assert!(vault.root().join(&referenced).is_file());
    assert!(referenced_name.ends_with(".png"));

    let deleted = vault
        .delete_attachments(&[
            orphan.clone(),
            std::path::PathBuf::from("notes/evil.md"),
            std::path::PathBuf::from("attachments/../notes/evil.md"),
        ])
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(!vault.root().join(&orphan).is_file());
    assert!(vault.root().join(&referenced).is_file());
}

#[test]
fn notebooks_create_folders_and_list_notes_flat_top_level() {
    let tmp = TempDir::new("vault-notebooks");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let info = vault.create_notebook("工作", "briefcase").unwrap();
    assert_eq!(info.name, "工作");
    assert_eq!(info.icon, "briefcase");
    assert_eq!(
        vault.list_notebooks().unwrap(),
        vec![karst_core::NotebookInfo {
            name: "工作".to_owned(),
            icon: "briefcase".to_owned(),
        }]
    );

    let fm = fm_with("嵌套笔记", "2026-12-19T15:00:00Z");
    let path = vault.note_path_in(Some("工作"), &fm.id).unwrap();
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "在笔记本里的正文".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();
    assert!(path.starts_with(vault.notebook_dir("工作").unwrap()));

    let notes = vault.list_notes().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "嵌套笔记");
    assert_eq!(notes[0].path, path);
    assert_eq!(notes[0].notebook.as_deref(), Some("工作"));
    assert!(matches!(
        vault.create_notebook("工作", "folder"),
        Err(VaultError::NotebookExists(name)) if name == "工作"
    ));
    assert!(matches!(
        vault.create_notebook("../escape", "folder"),
        Err(VaultError::InvalidNotebookName(_))
    ));
    assert!(matches!(
        vault.create_notebook("a..b", "folder"),
        Err(VaultError::InvalidNotebookName(_))
    ));
}

#[test]
fn list_notes_supports_root_and_top_level_and_ignores_deep_and_hidden() {
    let tmp = TempDir::new("vault-flat");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    vault.create_notebook("工作", "folder").unwrap();

    let root_fm = fm_with("根笔记", "2026-12-19T15:00:00Z");
    let root_path = vault.note_path(&root_fm.id);
    vault
        .write_note(
            &root_path,
            &root_fm,
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "root".to_owned(),
            }],
        )
        .unwrap();

    let note_fm = fm_with("笔记本笔记", "2026-12-19T15:01:00Z");
    let note_path = vault.note_path_in(Some("工作"), &note_fm.id).unwrap();
    vault
        .write_note(
            &note_path,
            &note_fm,
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "note".to_owned(),
            }],
        )
        .unwrap();

    // deeper than two levels must be ignored
    let deep_fm = fm_with("深层笔记", "2026-12-19T15:02:00Z");
    let deep_path = vault
        .notes_dir()
        .join("工作")
        .join("子目录")
        .join("deep.md");
    vault
        .write_note(
            &deep_path,
            &deep_fm,
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "deep".to_owned(),
            }],
        )
        .unwrap();
    // hidden file in notebook must be ignored
    let hidden_path = vault.notes_dir().join("工作").join(".hidden.md");
    vault
        .write_note(
            &hidden_path,
            &fm_with("隐藏笔记", "2026-12-19T15:03:00Z"),
            &[Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "hidden".to_owned(),
            }],
        )
        .unwrap();

    let notes = vault.list_notes().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(
        notes
            .iter()
            .find(|note| note.title == "根笔记")
            .and_then(|note| note.notebook.clone()),
        None
    );
    assert_eq!(
        notes
            .iter()
            .find(|note| note.title == "笔记本笔记")
            .and_then(|note| note.notebook.clone()),
        Some("工作".to_owned())
    );
    assert!(!notes.iter().any(|note| note.title == "深层笔记"));
    assert!(!notes.iter().any(|note| note.title == "隐藏笔记"));
    assert!(!is_valid_note_path(&vault.notes_dir(), &deep_path));
    assert!(!is_valid_note_path(&vault.notes_dir(), &hidden_path));
}

#[test]
fn require_notebook_rejects_missing_and_invalid_names() {
    let tmp = TempDir::new("vault-require-notebook");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    vault.create_notebook("工作", "folder").unwrap();
    assert!(vault.require_notebook("工作").is_ok());
    assert!(matches!(
        vault.require_notebook("不存在"),
        Err(VaultError::NotebookNotFound(name)) if name == "不存在"
    ));
    assert!(matches!(
        vault.require_notebook("../escape"),
        Err(VaultError::InvalidNotebookName(_))
    ));
}

#[test]
fn orphan_attachments_scans_notes_in_notebooks() {
    let tmp = TempDir::new("vault-notebook-orphans");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    vault.create_notebook("工作", "folder").unwrap();
    let fm = fm_with("附件", "2026-12-19T15:00:00Z");
    let path = vault.note_path_in(Some("工作"), &fm.id).unwrap();
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "![图](attachments/used.png)".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();
    let attachments = vault.attachments_dir();
    fs::create_dir_all(&attachments).unwrap();
    fs::write(attachments.join("used.png"), b"used").unwrap();
    fs::write(attachments.join("unused.png"), b"unused").unwrap();
    let orphans = vault.orphan_attachments().unwrap();
    assert_eq!(orphans, vec![PathBuf::from("attachments/unused.png")]);
}

#[test]
fn list_notes_merges_frontmatter_and_inline_tags() {
    let tmp = TempDir::new("vault-inline-tags");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let mut fm = fm_with("含标签", "2026-12-19T15:00:00Z");
    fm.tags = vec!["front".to_owned(), "#shared".to_owned()];
    let blocks = vec![
        karst_core::Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: "正文 #alpha #beta/child #shared #alpha 和 #123".to_owned(),
        },
        karst_core::Block {
            id: BlockId(2),
            kind: BlockKind::CodeBlock {
                lang: Some("text".to_owned()),
            },
            text: "#ignored".to_owned(),
        },
    ];
    vault
        .write_note(&vault.note_path(&fm.id), &fm, &blocks)
        .unwrap();
    let notes = vault.list_notes().unwrap();
    assert_eq!(notes.len(), 1);
    let tags = &notes[0].tags;
    assert!(tags.iter().any(|tag| tag == "front"));
    assert!(tags.iter().any(|tag| tag == "alpha"));
    assert!(tags.iter().any(|tag| tag == "beta/child"));
    assert!(
        !tags.iter().any(|tag| tag == "ignored"),
        "代码块中的 #ignored 不应成为标签: {tags:?}"
    );
    assert!(!tags.iter().any(|tag| tag == "123"));
    assert_eq!(
        tags.iter()
            .filter(|tag| tag.trim_start_matches('#') == "shared")
            .count(),
        1,
        "frontmatter 与正文重复标签应去重: {tags:?}"
    );
}

#[test]
fn list_notes_tag_cache_hits_skips_parse_and_invalidates_on_change_and_clear() {
    let tmp = TempDir::new("vault-tag-cache");
    let vault = Vault::open(tmp.path().to_path_buf()).unwrap();
    let fm = fm_with("缓存测试", "2026-12-19T15:00:00Z");
    let path = vault.note_path(&fm.id);
    let blocks = vec![karst_core::Block {
        id: BlockId(1),
        kind: BlockKind::Paragraph,
        text: "正文 #alpha".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();

    let notes = vault.list_notes().unwrap();
    assert!(notes[0].tags.iter().any(|tag| tag == "alpha"));
    assert_eq!(vault.tag_parse_count(), 1, "首次应解析正文标签");

    let notes = vault.list_notes().unwrap();
    assert!(notes[0].tags.iter().any(|tag| tag == "alpha"));
    assert_eq!(
        vault.tag_parse_count(),
        1,
        "内容 hash 未变时应命中缓存，跳过正文解析"
    );

    // 显式清理（删除/改名路径）后应重新解析。
    vault.clear_tag_cache_for_path(&path);
    let _ = vault.list_notes().unwrap();
    assert_eq!(vault.tag_parse_count(), 2);

    // 内容变化（hash 变化）必须使缓存失效并重新提取。
    let blocks = vec![karst_core::Block {
        id: BlockId(2),
        kind: BlockKind::Paragraph,
        text: "正文改成了 #beta 并且内容长度也变了".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();
    let notes = vault.list_notes().unwrap();
    assert!(notes[0].tags.iter().any(|tag| tag == "beta"));
    assert!(!notes[0].tags.iter().any(|tag| tag == "alpha"));
    assert_eq!(vault.tag_parse_count(), 3, "hash 变化应重算标签");
}

#[test]
fn tag_cache_lru_evicts_oldest_and_remove_clears_entry() {
    let mut cache = TagCache::with_capacity(2);
    cache.insert(std::path::Path::new("/a.md"), 1, vec!["a".to_owned()]);
    cache.insert(std::path::Path::new("/b.md"), 1, vec!["b".to_owned()]);
    assert!(cache.get(std::path::Path::new("/a.md"), 1).is_some());
    cache.insert(std::path::Path::new("/c.md"), 1, vec!["c".to_owned()]);
    assert_eq!(cache.entries.len(), 2, "容量上限为 2");
    assert!(
        cache.get(std::path::Path::new("/b.md"), 1).is_none(),
        "最久未使用的 b 应被淘汰"
    );
    assert!(cache.get(std::path::Path::new("/a.md"), 1).is_some());
    assert!(cache.get(std::path::Path::new("/c.md"), 1).is_some());

    cache.remove(std::path::Path::new("/a.md"));
    assert!(cache.get(std::path::Path::new("/a.md"), 1).is_none());
    assert_eq!(cache.entries.len(), 1);
}
