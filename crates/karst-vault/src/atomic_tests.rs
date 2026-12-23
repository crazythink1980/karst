use super::*;
use crate::test_support::TempDir;

fn dir_has_tmp_files(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".tmp-")),
        Err(_) => false,
    }
}

#[test]
fn writes_new_file_and_cleans_temp_file() {
    let tmp = TempDir::new("atomic-new");
    let target = tmp.path().join("note.md");
    atomic_write(&target, b"hello").expect("原子写入应成功");
    assert_eq!(fs::read_to_string(&target).unwrap(), "hello");
    assert!(!dir_has_tmp_files(tmp.path()), "不得残留临时文件");
}

#[test]
fn overwrites_existing_file_atomically() {
    let tmp = TempDir::new("atomic-overwrite");
    let target = tmp.path().join("note.md");
    fs::write(&target, b"old content").unwrap();
    atomic_write(&target, b"new content longer").expect("覆盖写入应成功");
    assert_eq!(fs::read_to_string(&target).unwrap(), "new content longer");
    assert!(!dir_has_tmp_files(tmp.path()));
}

#[test]
fn missing_parent_dir_is_error_and_no_file_created() {
    let tmp = TempDir::new("atomic-noparent");
    let target = tmp.path().join("no-such-dir").join("note.md");
    let err = atomic_write(&target, b"x").unwrap_err();
    assert!(matches!(err, VaultError::Io { .. }));
    assert!(!target.exists());
}

#[test]
fn rename_failure_preserves_target_and_cleans_temp_file() {
    // 目标是一个非空目录：rename 文件覆盖目录会失败 → 原目录保持存在、临时文件被清理
    let tmp = TempDir::new("atomic-renamefail");
    let target = tmp.path().join("target-is-dir");
    fs::create_dir_all(target.join("inner")).unwrap();
    fs::write(target.join("inner").join("keep.txt"), b"keep").unwrap();

    let err = atomic_write(&target, b"data").unwrap_err();
    assert!(matches!(err, VaultError::Io { .. }));
    assert!(target.is_dir(), "目标目录不得被破坏");
    assert_eq!(
        fs::read_to_string(target.join("inner").join("keep.txt")).unwrap(),
        "keep"
    );
    assert!(!dir_has_tmp_files(tmp.path()), "失败时也应清理临时文件");
}

#[test]
fn writes_empty_bytes_ok() {
    let tmp = TempDir::new("atomic-empty");
    let target = tmp.path().join("empty.md");
    atomic_write(&target, b"").expect("空内容写入应成功");
    assert_eq!(fs::read(&target).unwrap().len(), 0);
}
