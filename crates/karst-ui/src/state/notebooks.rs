//! 笔记本（`notes/<folder>/`）与笔记路径的辅助函数。

use std::path::Path;

/// 从笔记路径推导所属笔记本：`<vault>/notes/<notebook>/<file>.md` → `Some(notebook)`；
/// 根目录旧笔记（`<vault>/notes/<file>.md`）→ `None`（显示为“未分类”）。
pub(crate) fn notebook_from_path(path: &Path, vault_root: Option<&Path>) -> Option<String> {
    let root = vault_root?;
    let rel = path.strip_prefix(root.join("notes")).ok()?;
    let mut components = rel.components();
    let first = components.next()?.as_os_str().to_str()?.to_owned();
    // 必须还有第二段（文件名）才是笔记子目录；根目录文件只有一个 component。
    components.next()?;
    Some(first)
}

/// 默认笔记本名称（没有显式笔记本时用于根目录旧笔记展示）。
pub(crate) const UNFILED_NOTEBOOK: &str = "未分类";
