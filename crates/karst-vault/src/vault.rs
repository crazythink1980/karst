//! `Vault`：Vault 目录结构与笔记文件读写（DESIGN.md §7.1、§9.4、§10.1）。
//!
//! M1 简化：
//! - 文件名直接使用 `NoteId`（`notes/<note-id>.md`），不生成 slug（slug 规则推到 M2）；
//! - `read_note` / `write_note` 直接复用 `karst_markdown` 的 `parse_markdown` /
//!   `serialize_markdown`（vault 只是文件层，不做命令流）。

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use karst_core::{Block, Frontmatter, NoteId, NotebookInfo};
use karst_markdown::{inline_display, parse_inline, parse_markdown, serialize_markdown};

pub use karst_core::NoteSummary;

use crate::atomic::atomic_write;
use crate::error::{VaultError, io_err};

/// Vault 根目录句柄。
#[derive(Clone, Debug)]
pub struct Vault {
    root: PathBuf,
    /// 正文行内标签缓存（按 `(PathBuf, content_hash)` 复用；键为路径，hash 变化即失效）。
    tag_cache: Arc<Mutex<TagCache>>,
    #[cfg(test)]
    tag_parse_count: Arc<std::sync::atomic::AtomicUsize>,
}

const TAG_CACHE_CAPACITY: usize = 2048;

#[derive(Debug)]
struct TagCacheEntry {
    content_hash: u64,
    tags: Vec<String>,
    last_used: u64,
}

#[derive(Debug, Default)]
struct TagCache {
    entries: HashMap<PathBuf, TagCacheEntry>,
    /// LRU 顺序：tick -> path（tick 单调递增）。
    order: BTreeMap<u64, PathBuf>,
    tick: u64,
    capacity: usize,
}

impl TagCache {
    fn new() -> Self {
        Self::with_capacity(TAG_CACHE_CAPACITY)
    }

    fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            ..Self::default()
        }
    }

    fn get(&mut self, path: &Path, content_hash: u64) -> Option<Vec<String>> {
        let (tags, old_tick) = {
            let entry = self.entries.get(path)?;
            if entry.content_hash != content_hash {
                return None;
            }
            (entry.tags.clone(), entry.last_used)
        };
        self.order.remove(&old_tick);
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.order.insert(tick, path.to_path_buf());
        if let Some(entry) = self.entries.get_mut(path) {
            entry.last_used = tick;
        }
        Some(tags)
    }

    fn insert(&mut self, path: &Path, content_hash: u64, tags: Vec<String>) {
        if let Some(old) = self.entries.remove(path) {
            self.order.remove(&old.last_used);
        }
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.order.insert(tick, path.to_path_buf());
        self.entries.insert(
            path.to_path_buf(),
            TagCacheEntry {
                content_hash,
                tags,
                last_used: tick,
            },
        );
        while self.entries.len() > self.capacity {
            let Some((_, old_path)) = self.order.pop_first() else {
                break;
            };
            self.entries.remove(&old_path);
        }
    }

    fn remove(&mut self, path: &Path) {
        if let Some(entry) = self.entries.remove(path) {
            self.order.remove(&entry.last_used);
        }
    }
}

impl Vault {
    /// 打开（必要时创建）Vault 目录结构：
    /// `root/`、`notes/`、`attachments/`、`.karst/`、`.karst/journal/`、`.karst/sessions/`。
    pub fn open(root: PathBuf) -> Result<Self, VaultError> {
        let vault = Self {
            root,
            tag_cache: Arc::new(Mutex::new(TagCache::new())),
            #[cfg(test)]
            tag_parse_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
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

    /// 指定笔记本内的笔记路径：`notes/<notebook>/<note-id>.md`；`None` 为根目录未分类。
    pub fn note_path_in(
        &self,
        notebook: Option<&str>,
        note_id: &NoteId,
    ) -> Result<PathBuf, VaultError> {
        match notebook {
            Some(name) => {
                let dir = self.notebook_dir(name)?;
                Ok(dir.join(format!("{}.md", safe_file_stem(note_id.as_str()))))
            }
            None => Ok(self.note_path(note_id)),
        }
    }

    /// 笔记本文件夹路径（校验名称；不检查目录是否存在）。
    pub fn notebook_dir(&self, name: &str) -> Result<PathBuf, VaultError> {
        Ok(self.notes_dir().join(validate_notebook_name(name)?))
    }

    /// 校验并返回已存在的笔记本目录。
    pub fn require_notebook(&self, name: &str) -> Result<PathBuf, VaultError> {
        let name = validate_notebook_name(name)?;
        let dir = self.notes_dir().join(&name);
        if dir.is_dir() {
            Ok(dir)
        } else {
            Err(VaultError::NotebookNotFound(name))
        }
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
            return Err(VaultError::NotebookExists(name));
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

    /// 读取 `.md` 并返回去掉 frontmatter 后的原始正文文本（不做往返序列化）。
    pub fn read_note_body(&self, path: &Path) -> Result<String, VaultError> {
        let text = fs::read_to_string(path).map_err(|e| io_err(path, e))?;
        let (_frontmatter, body) =
            karst_markdown::split_frontmatter(&text).map_err(VaultError::Markdown)?;
        Ok(body.to_owned())
    }

    /// 按 `NoteId` 查找笔记路径（扫描 `list_notes()`；不存在返回 `Ok(None)`）。
    pub fn note_path_for_id(&self, note_id: &NoteId) -> Result<Option<PathBuf>, VaultError> {
        Ok(self
            .list_notes()?
            .into_iter()
            .find(|note| &note.id == note_id)
            .map(|note| note.path))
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
            let notebook = notebook_for_note_path(&notes_dir, &path);
            // 参考 Hortus / Obsidian：正文 `#tag`（含 `#父/子`）与 frontmatter tags 一并
            // 作为笔记标签，供侧栏标签筛选与搜索框 `#标签` 使用。
            let content_hash = karst_core::fnv1a64(text.as_bytes());
            let inline_tags = match self.cached_inline_tags(&path, body, content_hash) {
                Some(tags) => tags,
                None => {
                    #[cfg(test)]
                    self.tag_parse_count
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let tags = karst_markdown::extract_inline_tags(body);
                    self.store_inline_tags(&path, content_hash, tags.clone());
                    tags
                }
            };
            let mut tags = fm.tags;
            for raw in inline_tags {
                let tag = raw.trim().trim_start_matches('#').trim().to_owned();
                if tag.is_empty()
                    || tags
                        .iter()
                        .any(|existing| existing.trim().trim_start_matches('#').trim() == tag)
                {
                    continue;
                }
                tags.push(tag);
            }
            summaries.push(NoteSummary {
                id: fm.id,
                title,
                path,
                updated: fm.updated,
                tags,
                notebook,
            });
        }

        summaries.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.path.cmp(&b.path)));
        Ok(summaries)
    }

    fn cached_inline_tags(
        &self,
        path: &Path,
        body: &str,
        content_hash: u64,
    ) -> Option<Vec<String>> {
        let _ = body;
        self.tag_cache
            .lock()
            .expect("tag cache 锁可用")
            .get(path, content_hash)
    }

    fn store_inline_tags(&self, path: &Path, content_hash: u64, tags: Vec<String>) {
        self.tag_cache
            .lock()
            .expect("tag cache 锁可用")
            .insert(path, content_hash, tags);
    }

    /// 删除笔记后显式清理该路径的正文标签缓存，避免长期运行后残留。
    pub fn clear_tag_cache_for_path(&self, path: &Path) {
        if let Ok(mut cache) = self.tag_cache.lock() {
            cache.remove(path);
        }
    }

    #[cfg(test)]
    pub(crate) fn tag_parse_count(&self) -> usize {
        self.tag_parse_count
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

const NOTEBOOK_META_FILE: &str = ".karst-notebook.json";

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct NotebookMeta {
    #[serde(default)]
    icon: Option<String>,
}

/// 笔记本名称校验：trim、拒绝空/路径分隔符/`..`/隐藏名；允许中文与空格。
fn validate_notebook_name(raw: &str) -> Result<String, VaultError> {
    let name = raw.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || name.starts_with('.')
        || name.contains(['/', '\\', '\0'])
        || name.contains("..")
    {
        return Err(VaultError::InvalidNotebookName(raw.trim().to_owned()));
    }
    Ok(name.to_owned())
}

/// 决定一条笔记路径是否属于可索引的扁平笔记：
/// - 相对 `notes/` 仅允许 1 段（根目录笔记）或 2 段（`<notebook>/<file>.md`）；
/// - 任一路径组件以 `.` 开头忽略；
/// - 必须是 `.md` 文件。
pub(crate) fn is_valid_note_path(notes_dir: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(notes_dir) else {
        return false;
    };
    let components: Vec<Component<'_>> = relative.components().collect();
    if components.is_empty() || components.len() > 2 {
        return false;
    }
    if components.iter().any(|component| {
        component
            .as_os_str()
            .to_str()
            .is_some_and(|name| name.starts_with('.'))
    }) {
        return false;
    }
    path.extension().and_then(|ext| ext.to_str()) == Some("md")
}

/// 顶层笔记归属：`notes/<notebook>/<file>.md` → Some(notebook)；根目录 → None。
pub(crate) fn notebook_for_note_path(notes_dir: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(notes_dir).ok()?;
    let components: Vec<Component<'_>> = relative.components().collect();
    if components.len() != 2 {
        return None;
    }
    components
        .first()
        .and_then(|component| component.as_os_str().to_str())
        .map(str::to_owned)
}

/// 收集 `notes/*.md` 与 `notes/<notebook>/*.md`；不递归更深层目录。
fn collect_note_files(notes_dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), VaultError> {
    let rd = match fs::read_dir(notes_dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err(notes_dir, e)),
    };
    for entry in rd {
        let entry = entry.map_err(|e| io_err(notes_dir, e))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_notebook_note_files(notes_dir, &path, out)?;
        } else if is_valid_note_path(notes_dir, &path) {
            out.push(path);
        }
    }
    Ok(())
}

/// 扫描一个顶层笔记本，只接受直接子文件；深层目录忽略并告警。
fn collect_notebook_note_files(
    notes_dir: &Path,
    notebook_dir: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), VaultError> {
    let rd = fs::read_dir(notebook_dir).map_err(|e| io_err(notebook_dir, e))?;
    for entry in rd {
        let entry = entry.map_err(|e| io_err(notebook_dir, e))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            eprintln!(
                "karst-vault: 忽略深层目录（笔记本模型仅支持顶层文件夹）：{}",
                path.display()
            );
            continue;
        }
        if is_valid_note_path(notes_dir, &path) {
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
