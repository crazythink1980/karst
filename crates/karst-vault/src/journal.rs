//! Journal：`.karst/journal/<note-id>.log` 的追加、读取与清空（DESIGN.md §10.3）。
//!
//! 每行一个批次：`{"seq":n,"cmds":[...Command...]}`；`seq` 从 1 单调递增。
//! M2：`.state` 保存 md 哈希、已落盘 journal 指纹、按 md 顺序的 BlockId 列表与
//! 分配器高水位；`journal_append` 每次追加后 `sync_all`。
//! 读取遇到第一处残缺行（无换行 / JSON 解析失败 / 空行）即停止并丢弃其后内容。

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use karst_core::{Command, NoteId, fnv1a64};
use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write;
use crate::error::{VaultError, io_err};
use crate::vault::{Vault, safe_file_stem};

/// journal 文件的一行（一次原子批次，或一条撤销/重做批次）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// 单调递增序号（从 1 开始，仅用于调试/对齐）
    pub seq: u64,
    /// 该批次的命令（与 `AppliedRecord::forward` 或撤销时的 `inverse` 同形）
    pub cmds: Vec<Command>,
    /// 应用该批次之后 `BlockId` 分配器的下一个值（回放时用来对齐分配器）。
    ///
    /// 可选：旧 journal（或不需要对齐的调用）没有该字段，`None` 时回放按默认规则
    /// （`SplitBlock` 顺序分配）继续。新增 M1 修复后 `karst-app` 总是写入 `Some`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_block_id: Option<u64>,
}

impl Vault {
    /// `root/.karst/journal/<note-id>.log`
    pub fn journal_path(&self, note_id: &NoteId) -> PathBuf {
        self.journal_dir()
            .join(format!("{}.log", safe_file_stem(note_id.as_str())))
    }

    /// 追加一批命令为一行 JSON（空批次为 no-op，不创建文件）。
    ///
    /// - 现有文件结构完好（每行完整 JSON 且以 `\n` 结尾）：以 append 模式追加一行，
    ///   `flush` + `sync_all`；
    /// - 现有文件有残缺/坏行：丢弃坏行及之后，用有效条目 + 新条目原子重写整个文件
    ///   （避免在坏行后面继续追加导致后续读取错位）。
    pub fn journal_append(&self, note_id: &NoteId, batch: &[Command]) -> Result<(), VaultError> {
        self.journal_append_with_next(note_id, batch, None)
    }

    /// 同 [`Vault::journal_append`]，并记录应用批次后 `BlockId` 分配器的下一值
    /// （`next_block_id`；回放时用于对齐分配器，见 `karst-editor::DocHandler::sync_block_id_allocator`）。
    pub fn journal_append_with_next(
        &self,
        note_id: &NoteId,
        batch: &[Command],
        next_block_id: Option<u64>,
    ) -> Result<(), VaultError> {
        if batch.is_empty() {
            return Ok(());
        }
        let dir = self.journal_dir();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        let path = self.journal_path(note_id);

        let (mut entries, clean) = read_entries(&path)?;
        let saved_seq = self
            .journal_state_read(note_id)?
            .map(|state| state.saved_journal_seq)
            .unwrap_or(0);
        let seq = entries
            .last()
            .map(|entry| entry.seq)
            .unwrap_or(0)
            .max(saved_seq)
            .saturating_add(1);
        let entry = JournalEntry {
            seq,
            cmds: batch.to_vec(),
            next_block_id,
        };

        if clean {
            let line = to_line(&entry)?;
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|e| io_err(&path, e))?;
            file.write_all(line.as_bytes())
                .map_err(|e| io_err(&path, e))?;
            file.write_all(b"\n").map_err(|e| io_err(&path, e))?;
            file.flush().map_err(|e| io_err(&path, e))?;
            // M1：每次 append 后也 fsync（journal 是崩溃恢复的最后防线）
            file.sync_all().map_err(|e| io_err(&path, e))?;
            return Ok(());
        }

        // 残缺文件：重写为干净内容（原子写）
        entries.push(entry);
        let mut content = String::new();
        for e in &entries {
            content.push_str(&to_line(e)?);
            content.push('\n');
        }
        atomic_write(&path, content.as_bytes())
    }

    /// 读取 journal：返回所有完整、可解析的行；残缺/坏行及其之后的全部丢弃。
    /// 文件不存在返回空 `Vec`。
    pub fn journal_read(&self, note_id: &NoteId) -> Result<Vec<JournalEntry>, VaultError> {
        let path = self.journal_path(note_id);
        let (entries, _clean) = read_entries(&path)?;
        Ok(entries)
    }

    /// journal 是否为空：文件不存在或字节长度为 0 视为空；有内容（包括残缺行）视为非空。
    ///
    /// 用于剪藏 PUT 前检查目标笔记是否有未落盘的编辑，宁可保守拒绝也不静默覆盖。
    pub fn journal_is_empty(&self, note_id: &NoteId) -> Result<bool, VaultError> {
        let path = self.journal_path(note_id);
        match fs::metadata(&path) {
            Ok(meta) => Ok(meta.len() == 0),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(err) => Err(io_err(&path, err)),
        }
    }

    /// 清空 journal（删除文件；不存在视为成功）。
    pub fn journal_clear(&self, note_id: &NoteId) -> Result<(), VaultError> {
        let path = self.journal_path(note_id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_err(&path, e)),
        }
    }

    /// 删除 `.karst/journal/<note-id>.state`（笔记删除时清理；不存在视为成功）。
    pub fn journal_state_clear(&self, note_id: &NoteId) -> Result<(), VaultError> {
        let path = self.journal_state_path(note_id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_err(&path, e)),
        }
    }

    /// `.karst/journal/<note-id>.state`：自动保存防重文件（DESIGN.md §10.3 的 M2 形态）。
    pub fn journal_state_path(&self, note_id: &NoteId) -> PathBuf {
        self.journal_dir()
            .join(format!("{}.state", safe_file_stem(note_id.as_str())))
    }

    /// 读取 journal 原始字节的指纹（不存在返回 `None`）。
    ///
    /// 该指纹由 `.state` 记录：只有当前 journal 内容与上次保存时纳入 md 的内容
    /// 完全一致，才能安全地跳过回放。仅比较 md 哈希无法区分「保存后未清 journal」
    /// 与「正常未保存编辑」。
    pub fn journal_fingerprint(&self, note_id: &NoteId) -> Result<Option<u64>, VaultError> {
        let path = self.journal_path(note_id);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(fnv1a64(&bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io_err(&path, e)),
        }
    }

    /// 原子写 `.state`。
    ///
    /// 顺序约定（调用方）：写 `.md` 成功 → 写 `.state`（记录刚写入的 md 字节哈希）→
    /// `journal_clear`。写 `.state` 失败时保留 journal（重启回放，可接受）。
    /// `.state` 一直存在（下次保存覆盖），M2 不提供清除方法。
    pub fn journal_state_write(
        &self,
        note_id: &NoteId,
        state: &JournalState,
    ) -> Result<(), VaultError> {
        let dir = self.journal_dir();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        let path = self.journal_state_path(note_id);
        let text = serde_json::to_vec(state).map_err(|e| VaultError::Json {
            context: "序列化 journal state".to_owned(),
            source: e,
        })?;
        atomic_write(&path, &text)
    }

    /// 读 `.state`：缺失或坏 JSON → `Ok(None)`（不阻断启动）。
    pub fn journal_state_read(&self, note_id: &NoteId) -> Result<Option<JournalState>, VaultError> {
        let path = self.journal_state_path(note_id);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_err(&path, e)),
        };
        Ok(serde_json::from_str::<JournalState>(&text).ok())
    }
}

/// `.state` 文件内容。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JournalState {
    /// 上次成功写入 `.md` 的字节哈希（`karst_core::fnv1a64`）
    pub saved_md_hash: u64,
    /// 已写入 md 的 journal 最大 seq（journal 清空后继续使用更大的 seq）。
    /// 这是判断「journal 是否已落盘」的权威标记；seq 单调递增，避免重复内容误判。
    #[serde(default)]
    pub saved_journal_seq: u64,
    /// 写入该 md 时 journal 的原始字节指纹；用于区分正常未保存编辑与保存提交窗口。
    /// 旧版 `.state` 没有该字段，缺失时按保守策略回放。
    #[serde(default)]
    pub saved_journal_hash: Option<u64>,
    /// 写盘时按 md 顺序排列的 BlockId 列表（用于索引删除后的恢复）。
    #[serde(default)]
    pub block_ids: Vec<u64>,
    /// 写盘时 BlockId 分配器的下一个值（全局高水位；用于索引删除后的回放）。
    #[serde(default)]
    pub next_block_id: Option<u64>,
}

/// 缓冲 journal 写入器：单写线程使用，避免每次按键都重新读取并 fsync 整个 journal。
///
/// 写入直接落到文件（OS 页缓存），按 `sync_interval` 合并 `sync_all`；保存、清空和
/// 关闭屏障会强制同步。崩溃时最多丢失最近一个同步窗口内的 journal 记录。
pub struct BufferedJournal {
    vault: Vault,
    notes: HashMap<NoteId, NoteJournalBuffer>,
    sync_interval: Duration,
}

struct NoteJournalBuffer {
    seq: u64,
    file: File,
    dirty: bool,
    last_sync: Instant,
}

impl BufferedJournal {
    pub fn new(vault: &Vault) -> Self {
        Self {
            vault: vault.clone(),
            notes: HashMap::new(),
            sync_interval: Duration::from_millis(100),
        }
    }

    /// 追加一批命令；只写 OS 页缓存，按时间窗合并 fsync。
    pub fn append(
        &mut self,
        note_id: &NoteId,
        batch: &[Command],
        next_block_id: Option<u64>,
    ) -> Result<(), VaultError> {
        if batch.is_empty() {
            return Ok(());
        }
        if !self.notes.contains_key(note_id) {
            let path = self.vault.journal_path(note_id);
            let (entries, clean) = read_entries(&path)?;
            let saved_seq = self
                .vault
                .journal_state_read(note_id)?
                .map(|state| state.saved_journal_seq)
                .unwrap_or(0);
            let last_seq = entries
                .last()
                .map(|entry| entry.seq)
                .unwrap_or(0)
                .max(saved_seq);
            if !clean {
                // 残缺尾行：交给既有原子重写路径修复一次，然后重建缓冲。
                self.vault
                    .journal_append_with_next(note_id, batch, next_block_id)?;
                let file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .map_err(|e| io_err(&path, e))?;
                self.notes.insert(
                    note_id.clone(),
                    NoteJournalBuffer {
                        seq: last_seq.saturating_add(1),
                        file,
                        dirty: false,
                        last_sync: Instant::now(),
                    },
                );
                return Ok(());
            }
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|e| io_err(&path, e))?;
            self.notes.insert(
                note_id.clone(),
                NoteJournalBuffer {
                    seq: last_seq,
                    file,
                    dirty: false,
                    last_sync: Instant::now(),
                },
            );
        }

        let buffer = self.notes.get_mut(note_id).expect("缓冲已初始化");
        buffer.seq = buffer.seq.saturating_add(1);
        let entry = JournalEntry {
            seq: buffer.seq,
            cmds: batch.to_vec(),
            next_block_id,
        };
        let line = to_line(&entry)?;
        let path = self.vault.journal_path(note_id);
        buffer
            .file
            .write_all(line.as_bytes())
            .map_err(|e| io_err(&path, e))?;
        buffer.file.write_all(b"\n").map_err(|e| io_err(&path, e))?;
        buffer.dirty = true;
        if buffer.last_sync.elapsed() >= self.sync_interval {
            buffer.file.sync_all().map_err(|e| io_err(&path, e))?;
            buffer.dirty = false;
            buffer.last_sync = Instant::now();
        }
        Ok(())
    }

    /// 强制同步单篇笔记的 journal（保存前/清空前调用）。
    pub fn sync_note(&mut self, note_id: &NoteId) -> Result<(), VaultError> {
        if let Some(buffer) = self.notes.get_mut(note_id)
            && buffer.dirty
        {
            let path = self.vault.journal_path(note_id);
            buffer.file.sync_all().map_err(|e| io_err(&path, e))?;
            buffer.dirty = false;
            buffer.last_sync = Instant::now();
        }
        Ok(())
    }

    /// 同步所有脏 journal（关闭/屏障调用）。
    pub fn sync_all(&mut self) -> Result<(), VaultError> {
        for (note_id, buffer) in &mut self.notes {
            if buffer.dirty {
                let path = self.vault.journal_path(note_id);
                buffer.file.sync_all().map_err(|e| io_err(&path, e))?;
                buffer.dirty = false;
                buffer.last_sync = Instant::now();
            }
        }
        Ok(())
    }

    /// 删除 journal 并丢弃内存缓冲。
    pub fn clear(&mut self, note_id: &NoteId) -> Result<(), VaultError> {
        self.notes.remove(note_id);
        self.vault.journal_clear(note_id)
    }
}

fn to_line(entry: &JournalEntry) -> Result<String, VaultError> {
    serde_json::to_string(entry).map_err(|e| VaultError::Json {
        context: "序列化 journal 条目".to_owned(),
        source: e,
    })
}

/// 读取并解析 journal。返回 `(有效条目, 文件是否“干净”)`。
///
/// 干净 = 每个非空行都以 `\n` 结尾、非空、且 JSON 解析成功（空文件视为干净）。
fn read_entries(path: &Path) -> Result<(Vec<JournalEntry>, bool), VaultError> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), true)),
        Err(e) => return Err(io_err(path, e)),
    };

    let mut entries = Vec::new();
    let mut clean = true;
    for raw in content.split_inclusive('\n') {
        // 最后一行没有换行符 → 不完整（可能写到一半崩溃），丢弃该行及之后
        if !raw.ends_with('\n') {
            clean = false;
            break;
        }
        let line = raw.trim_end_matches('\n').trim_end_matches('\r');
        if line.is_empty() {
            clean = false;
            break;
        }
        match serde_json::from_str::<JournalEntry>(line) {
            Ok(entry) => entries.push(entry),
            Err(_) => {
                clean = false;
                break;
            }
        }
    }
    Ok((entries, clean))
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
