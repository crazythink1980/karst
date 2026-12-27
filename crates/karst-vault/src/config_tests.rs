use super::*;
use crate::test_support::TempDir;
use crate::vault::Vault;
use karst_core::{Block, BlockId, BlockKind, NoteId};

fn temp_vault(tag: &str) -> (TempDir, Vault) {
    let tmp = TempDir::new(tag);
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    (tmp, vault)
}

#[test]
fn config_roundtrip_preserves_clipper_ai_and_extra() {
    let (_tmp, vault) = temp_vault("config-roundtrip");
    let mut config = AppConfig {
        clipper: ClipperSettings {
            port: Some(41185),
            token: "0123456789abcdef0123456789abcdef".to_owned(),
            enabled: true,
        },
        ..Default::default()
    };
    config
        .ai
        .extra
        .insert("embedding_enabled".to_owned(), serde_json::json!(true));
    config
        .extra
        .insert("notified_no_tray".to_owned(), serde_json::json!(true));
    config
        .extra
        .insert("legacy_field".to_owned(), serde_json::json!({"x": 1}));
    vault.config_write(&config).unwrap();
    let read = vault.config_read().unwrap().expect("配置应可读回");
    assert_eq!(read.clipper.port, Some(41185));
    assert_eq!(read.clipper.token, "0123456789abcdef0123456789abcdef");
    assert!(read.clipper.enabled);
    assert_eq!(
        read.ai.extra.get("embedding_enabled"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        read.extra.get("notified_no_tray"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        read.extra.get("legacy_field"),
        Some(&serde_json::json!({"x": 1}))
    );
}

#[test]
fn missing_or_corrupt_config_is_treated_as_default() {
    let (_tmp, vault) = temp_vault("config-default");
    assert!(vault.config_read().unwrap().is_none());
    std::fs::write(vault.config_path(), b"{ not json").unwrap();
    assert!(vault.config_read().unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn config_write_sets_0600_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let (_tmp, vault) = temp_vault("config-permissions");
    vault.config_write(&AppConfig::default()).unwrap();
    let mode = std::fs::metadata(vault.config_path())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "config.json 应为 0600，实际 {mode:#o}");
}

#[test]
fn journal_is_empty_tracks_append_and_clear() {
    let (_tmp, vault) = temp_vault("journal-empty");
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    assert!(
        vault.journal_is_empty(&id).unwrap(),
        "无 journal 文件应为空"
    );
    vault
        .journal_append(
            &id,
            &[karst_core::Command::InsertBlock {
                after: None,
                block: Block {
                    id: BlockId(1),
                    kind: BlockKind::Paragraph,
                    text: "x".to_owned(),
                },
            }],
        )
        .unwrap();
    assert!(!vault.journal_is_empty(&id).unwrap(), "有编辑命令应非空");
    vault.journal_clear(&id).unwrap();
    assert!(vault.journal_is_empty(&id).unwrap(), "清除后应为空");
}

#[test]
fn read_note_body_returns_original_body_without_frontmatter() {
    let (_tmp, vault) = temp_vault("read-body");
    let mut fm = karst_core::Frontmatter::new().unwrap();
    fm.title = "T".to_owned();
    let path = vault.note_path(&fm.id);
    let blocks = vec![Block {
        id: BlockId(1),
        kind: BlockKind::Heading(1),
        text: "Keep  formatting\n\nbody".to_owned(),
    }];
    vault.write_note(&path, &fm, &blocks).unwrap();
    let body = vault.read_note_body(&path).unwrap();
    // 原始正文文本（含 frontmatter 之后的精确内容），不经过 serialize_body 反向生成。
    assert!(body.contains("Keep  formatting"), "body={body:?}");
    assert!(
        !body.contains("---"),
        "body 不应含 frontmatter 分隔线: {body:?}"
    );
    assert!(
        !body.contains("title:"),
        "body 不应含 frontmatter: {body:?}"
    );
    assert_eq!(
        vault.note_path_for_id(&fm.id).unwrap().as_deref(),
        Some(path.as_path())
    );
    let missing = NoteId::parse("11111111111111111111111111111111").unwrap();
    assert!(vault.note_path_for_id(&missing).unwrap().is_none());
}

#[test]
fn ai_settings_defaults_and_roundtrip_preserve_unknown_fields() {
    let (_tmp, vault) = temp_vault("ai-config");
    let defaults = AiSettings::default();
    assert_eq!(defaults.provider, "off");
    assert_eq!(defaults.ollama_host, "http://127.0.0.1:11434");
    assert!(defaults.auto_on_clip);

    let mut config = AppConfig {
        ai: AiSettings {
            provider: "ollama".to_owned(),
            ollama_model: "qwen2.5:3b".to_owned(),
            auto_on_clip: false,
            ..AiSettings::default()
        },
        ..Default::default()
    };
    config
        .ai
        .extra
        .insert("future_flag".to_owned(), serde_json::json!({"a": 1}));
    vault.config_write(&config).unwrap();
    let read = vault.config_read().unwrap().unwrap();
    assert_eq!(read.ai.provider, "ollama");
    assert_eq!(read.ai.ollama_host, "http://127.0.0.1:11434");
    assert_eq!(read.ai.ollama_model, "qwen2.5:3b");
    assert!(!read.ai.auto_on_clip);
    assert_eq!(
        read.ai.extra.get("future_flag"),
        Some(&serde_json::json!({"a": 1}))
    );
}
