//! `Vault`：Vault 目录结构与笔记文件读写（DESIGN.md §7.1、§9.4、§10.1）。
//!
//! M1 简化：
//! - 文件名直接使用 `NoteId`（`notes/<note-id>.md`），不生成 slug（slug 规则推到 M2）；
//! - `read_note` / `write_note` 直接复用 `karst_markdown` 的 `parse_markdown` /
//!   `serialize_markdown`（vault 只是文件层，不做命令流）。

use std::fs;
use std::path::{Path, PathBuf};

use karst_core::{Block, Frontmatter, NoteId, NotebookInfo};
use karst_markdown::{inline_display, parse_inline, parse_markdown, serialize_markdown};

pub use karst_core::NoteSummary;

use crate::atomic::atomic_write;
use crate::error::{VaultError, io_err};

/// Vault 根目录句柄。
#[derive(Clone, Debug)]
pub struct Vault {
    root: PathBuf,
}

impl Vault {
    /// 打开（必要时创建）Vault 目录结构：
    /// `root/`、`notes/`、`attachments/`、`.karst/`、`.karst/journal/`、`.karst/sessions/`。
    pub fn open(root: PathBuf) -> Result<Self, VaultError> {
        let vault = Self { root };
        for dir in [
            vault.root().to_path_buf(),
            vault.notes_dir(),
            vault.attachments_dir(),
            vault.karst_dir(),
            vault.journal_dir(),
            vault.sessions_dir(),
        ] {
            fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        }
        Ok(vault)
    }

    /// Vault 根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `root/notes`
    pub fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }

    /// `root/attachments`
    pub fn attachments_dir(&self) -> PathBuf {
        self.root.join("attachments")
    }

    /// `root/.karst`
    pub fn karst_dir(&self) -> PathBuf {
        self.root.join(".karst")
    }

    /// `root/.karst/journal`
    pub fn journal_dir(&self) -> PathBuf {
        self.karst_dir().join("journal")
    }

    /// `root/.karst/sessions`
    pub fn sessions_dir(&self) -> PathBuf {
        self.karst_dir().join("sessions")
    }

    /// `root/.karst/trash`（删除笔记的回收目录；按需创建）
    pub fn trash_dir(&self) -> PathBuf {
        self.karst_dir().join("trash")
    }

    /// 笔记路径：`notes/<note-id>.md`（M1 直接用 NoteId 作文件名，不做 slug）。
    pub fn note_path(&self, note_id: &NoteId) -> PathBuf {
        self.notes_dir()
            .join(format!("{}.md", safe_file_stem(note_id.as_str())))
    }

    /// 指定笔记本内的笔记路径：`notes/<notebook>/<note-id>.md`；`None` 为根目录旧笔记。
    pub fn note_path_in(&self, notebook: Option<&str>, note_id: &NoteId) -> PathBuf {
        match notebook {
            Some(name) => self
                .notebook_dir(name)
                .join(format!("{}.md", safe_file_stem(note_id.as_str()))),
            None => self.note_path(note_id),
        }
    }

    /// 笔记本文件夹路径（名称已校验/清洗）。
    pub fn notebook_dir(&self, name: &str) -> PathBuf {
        self.notes_dir().join(notebook_dir_name(name))
    }

    /// 列出 `notes/` 下的所有笔记本文件夹（按名称排序）；文件夹可包含任意 `.md` 笔记。
    pub fn list_notebooks(&self) -> Result<Vec<NotebookInfo>, VaultError> {
        let notes_dir = self.notes_dir();
        let rd = match fs::read_dir(&notes_dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(&notes_dir, e)),
        };
        let mut notebooks = Vec::new();
        for entry in rd {
            let entry = entry.map_err(|e| io_err(&notes_dir, e))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let icon = fs::read_to_string(path.join(NOTEBOOK_META_FILE))
                .ok()
                .and_then(|text| serde_json::from_str::<NotebookMeta>(&text).ok())
                .and_then(|meta| meta.icon)
                .filter(|icon| !icon.trim().is_empty())
                .unwrap_or_else(|| "folder".to_owned());
            notebooks.push(NotebookInfo {
                name: name.to_owned(),
                icon,
            });
        }
        notebooks.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(notebooks)
    }

    /// 创建一个笔记本文件夹（可指定图标），返回笔记本信息；名称非法/重复时返回错误。
    pub fn create_notebook(&self, name: &str, icon: &str) -> Result<NotebookInfo, VaultError> {
        let name = validate_notebook_name(name)?;
        let dir = self.notes_dir().join(&name);
        if dir.exists() {
            return Err(VaultError::Io {
                path: dir,
                source: std::io::Error::new(std::io::ErrorKind::AlreadyExists, "笔记本已存在"),
            });
        }
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        let icon = if icon.trim().is_empty() {
            "folder"
        } else {
            icon.trim()
        };
        let meta = NotebookMeta {
            icon: Some(icon.to_owned()),
        };
        let text = serde_json::to_vec(&meta).map_err(|e| VaultError::Io {
            path: dir.join(NOTEBOOK_META_FILE),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        atomic_write(&dir.join(NOTEBOOK_META_FILE), &text)?;
        Ok(NotebookInfo {
            name,
            icon: icon.to_owned(),
        })
    }

    /// 把附件字节写入 `attachments/<sha256>.<ext>`（内容寻址、去重、原子写）。
    ///
    /// 返回相对 vault 根目录的路径（如 `attachments/<hash>.png`），供 Markdown 引用。
    /// 相同内容已存在时直接复用，不重复写盘。
    pub fn store_attachment(&self, bytes: &[u8], ext: &str) -> Result<PathBuf, VaultError> {
        use sha2::{Digest, Sha256};

        let digest = Sha256::digest(bytes);
        let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        let ext = sanitize_attachment_ext(ext);
        let rel = PathBuf::from("attachments").join(format!("{hash}.{ext}"));
        let full = self.root.join(&rel);
        if full.is_file() {
            return Ok(rel);
        }
        let dir = self.attachments_dir();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        atomic_write(&full, bytes)?;
        Ok(rel)
    }

    /// 列出未被任何笔记（`notes/*.md` 源文本）引用的附件，返回相对 vault 的
    /// `attachments/<file>` 路径（按路径排序）。
    pub fn orphan_attachments(&self) -> Result<Vec<PathBuf>, VaultError> {
        let mut note_texts: Vec<String> = Vec::new();
        let notes_dir = self.notes_dir();
        let mut paths = Vec::new();
        collect_note_files(&notes_dir, &mut paths)?;
        for path in paths {
            if let Ok(text) = fs::read_to_string(&path) {
                note_texts.push(text);
            }
        }
        let attachments_dir = self.attachments_dir();
        let mut orphans = Vec::new();
        match fs::read_dir(&attachments_dir) {
            Ok(rd) => {
                for entry in rd {
                    let entry = entry.map_err(|e| io_err(&attachments_dir, e))?;
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                        continue;
                    };
                    if !note_texts.iter().any(|text| text.contains(name)) {
                        orphans.push(PathBuf::from("attachments").join(name));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(&attachments_dir, e)),
        }
        orphans.sort();
        Ok(orphans)
    }

    /// 删除指定的附件（只接受 `attachments/<file>` 相对路径）；返回实际删除数量。
    pub fn delete_attachments(&self, rel_paths: &[PathBuf]) -> Result<usize, VaultError> {
        let mut deleted = 0usize;
        for rel in rel_paths {
            let mut components = rel.components();
            let valid = matches!(
                components.next(),
                Some(std::path::Component::Normal(first)) if first == "attachments"
            ) && matches!(components.next(), Some(std::path::Component::Normal(_)))
                && components.next().is_none();
            if !valid {
                continue;
            }
            let full = self.root.join(rel);
            if full.is_file() {
                fs::remove_file(&full).map_err(|e| io_err(&full, e))?;
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// 读取一篇笔记：Markdown → `(Frontmatter, Vec<Block>)`。
    /// 解析出的块 `id` 是占位 `BlockId(0)`（调用方用 `match_block_ids` 重写）。
    pub fn read_note(&self, path: &Path) -> Result<(Frontmatter, Vec<Block>), VaultError> {
        let text = fs::read_to_string(path).map_err(|e| io_err(path, e))?;
        let parsed = parse_markdown(&text).map_err(VaultError::Markdown)?;
        Ok((parsed.frontmatter, parsed.blocks))
    }

    /// 读取笔记并同时返回文件字节哈希（一次读盘，供打开/对账/索引写回共用）。
    pub fn read_note_with_hash(
        &self,
        path: &Path,
    ) -> Result<(Frontmatter, Vec<Block>, u64), VaultError> {
        let bytes = fs::read(path).map_err(|e| io_err(path, e))?;
        let hash = karst_core::fnv1a64(&bytes);
        let text = String::from_utf8(bytes).map_err(|e| VaultError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        let parsed = parse_markdown(&text).map_err(VaultError::Markdown)?;
        Ok((parsed.frontmatter, parsed.blocks, hash))
    }

    /// 写入一篇笔记：`serialize_markdown(fm, blocks)` → 原子写入。
    ///
    /// M2 起返回写入字节的 `fnv1a64` 内容哈希（供 watcher 去重登记与 `.state` 防重）。
    pub fn write_note(
        &self,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<u64, VaultError> {
        let text = serialize_markdown(fm, blocks).map_err(VaultError::Markdown)?;
        let bytes = text.as_bytes();
        let hash = karst_core::fnv1a64(bytes);
        self.write_note_bytes(path, bytes)?;
        Ok(hash)
    }

    /// 内部：建父目录 + 原子写字节。
    fn write_note_bytes(&self, path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        }
        atomic_write(path, bytes)
    }

    /// 列出 `notes/*.md`：只读 frontmatter，按 `updated` 降序（倒序后时间新的在前；
    /// 相同时间按路径升序保证确定性）。解析失败的文件被跳过；目录 IO 错误上抛。
    pub fn list_notes(&self) -> Result<Vec<NoteSummary>, VaultError> {
        let notes_dir = self.notes_dir();
        let mut paths = Vec::new();
        collect_note_files(&notes_dir, &mut paths)?;

        let mut summaries = Vec::new();
        for path in paths {
            let text = fs::read_to_string(&path).map_err(|e| io_err(&path, e))?;
            let Ok((fm, body)) = karst_markdown::split_frontmatter(&text) else {
                // 无法解析 frontmatter 的文件不纳入列表（不阻断整体列举）
                continue;
            };
            let title = if fm.title.trim().is_empty() {
                derive_title_from_body(body)
            } else {
                fm.title
            };
            summaries.push(NoteSummary {
                id: fm.id,
                title,
                path,
                updated: fm.updated,
                tags: fm.tags,
            });
        }

        summaries.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.path.cmp(&b.path)));
        Ok(summaries)
    }
}

const NOTEBOOK_META_FILE: &str = ".karst-notebook.json";

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct NotebookMeta {
    #[serde(default)]
    icon: Option<String>,
}

/// 笔记本名称清洗：trim、拒绝空/路径分隔符/隐藏名；允许中文与空格。
fn validate_notebook_name(raw: &str) -> Result<String, VaultError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(VaultError::Io {
            path: PathBuf::new(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "笔记本名称不能为空"),
        });
    }
    if name.len() > 80
        || name.starts_with('.')
        || name.contains(['/', '\\', '\0'])
        || name == "."
        || name == ".."
    {
        return Err(VaultError::Io {
            path: PathBuf::new(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "笔记本名称非法（不能包含 / \\ 或以 . 开头）",
            ),
        });
    }
    Ok(name.to_owned())
}

fn notebook_dir_name(raw: &str) -> String {
    validate_notebook_name(raw).unwrap_or_else(|_| "_".to_owned())
}

/// 递归收集 `notes/` 下所有 `.md` 笔记（忽略隐藏目录/文件）。
fn collect_note_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), VaultError> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err(dir, e)),
    };
    for entry in rd {
        let entry = entry.map_err(|e| io_err(dir, e))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_note_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
    Ok(())
}

/// 列表快速路径：只扫描正文行找首个标题或首个非空文本行，避免为取标题解析整篇 Markdown。
fn derive_title_from_body(body: &str) -> String {
    let mut in_code = false;
    let mut first_text: Option<&str> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() || trimmed == "---" || trimmed == "***" {
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix('#') {
            let heading = heading.trim_start_matches('#').trim();
            if !heading.is_empty() {
                return title_from_inline(heading);
            }
        }
        if first_text.is_none() && !trimmed.starts_with('|') {
            first_text = Some(trimmed);
        }
    }
    first_text.map(title_from_inline).unwrap_or_default()
}

fn title_from_inline(line: &str) -> String {
    let mut line = line.trim();
    if let Some(rest) = line.strip_prefix('>') {
        line = rest.trim_start();
    }
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        line = rest;
    } else if let Some(dot) = line.find(". ")
        && !line[..dot].is_empty()
        && line[..dot].bytes().all(|b| b.is_ascii_digit())
    {
        line = &line[dot + 2..];
    }
    let runs = parse_inline(line);
    let (display, _) = inline_display(&runs, line.chars().count());
    let first_line = display.lines().next().unwrap_or("").trim();
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() > 80 {
        let mut title: String = chars[..80].iter().collect();
        title.push('…');
        title
    } else {
        first_line.to_owned()
    }
}

/// 文件名安全化：仅保留 ASCII 字母数字、`-`、`_`，其余字符替换为 `_`。
/// 对合法 `NoteId`（32 位小写 hex）与常规 window-id 无变化；主要防止路径分隔符等注入。
pub(crate) fn safe_file_stem(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "vault_tests.rs"]
mod tests;

/// 附件扩展名清洗：只保留 ASCII 字母/数字（小写），空或过长时回退 `bin`。
fn sanitize_attachment_ext(ext: &str) -> String {
    let cleaned: String = ext
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(16)
        .collect();
    if cleaned.is_empty() {
        "bin".to_owned()
    } else {
        cleaned
    }
}
