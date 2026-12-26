//! 原子写入（DESIGN.md §10.1）：临时文件 → fsync → rename（→ Unix 父目录 fsync）。
//!
//! 失败时尽量清理临时文件、不覆盖目标原文件。

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{VaultError, io_err};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 原子地把 `bytes` 写入 `path`。
///
/// 步骤（DESIGN.md §10.1）：
/// 1. 同目录临时文件 `.{filename}.tmp-{pid}-{counter}`，`create_new` 打开；
/// 2. `write_all` + `sync_all`；
/// 3. `rename(tmp, path)`（Windows 失败重试 3 次 × 50ms；Unix 一次）；
/// 4. Unix：父目录 `File::open(dir)?.sync_all()`（目录 fsync）；Windows 跳过；
/// 5. 任一步失败：尽力删除临时文件，返回错误（不覆盖原文件）。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    atomic_write_impl(path, bytes, false)
}

/// 原子写入并确保目标文件权限为 0600（Unix；用于含 token 的 `config.json`）。
///
/// 权限在临时文件阶段设置后再 rename，避免目标文件出现短暂的 0644 可读窗口。
pub fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    atomic_write_impl(path, bytes, true)
}

fn atomic_write_impl(path: &Path, bytes: &[u8], private: bool) -> Result<(), VaultError> {
    let parent: PathBuf = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let file_name = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("file"));

    // 同目录临时文件名：.{filename}.tmp-{pid}-{counter}
    let mut tmp_name = OsString::from(".");
    tmp_name.push(&file_name);
    tmp_name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp_path = parent.join(tmp_name);

    // 1) 创建并写入临时文件（create_new 避免覆盖任何已有文件）
    let write_result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        let mut f = options.open(&tmp_path)?;
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(source) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&tmp_path, source));
    }

    // 2) rename 到目标
    if let Err(source) = rename_with_retry(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(path, source));
    }

    // 3) Unix：fsync 父目录；Windows 跳过（无目录 fsync）
    #[cfg(unix)]
    {
        if let Err(source) = File::open(&parent).and_then(|dir| dir.sync_all()) {
            return Err(io_err(&parent, source));
        }
    }

    Ok(())
}

/// Unix：直接 `rename`（原子覆盖）。
#[cfg(not(windows))]
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

/// Windows：目标被其他进程打开时 `rename` 可能失败 → 重试 3 次、间隔 50ms。
#[cfg(windows)]
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last: Option<std::io::Error> = None;
    for _ in 0..3 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    match last {
        Some(e) => Err(e),
        None => Err(std::io::Error::other("rename 失败且无错误信息")),
    }
}

#[cfg(test)]
#[path = "atomic_tests.rs"]
mod tests;
