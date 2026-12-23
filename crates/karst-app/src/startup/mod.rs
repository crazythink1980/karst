//! 启动时索引重建与 journal 回放（DESIGN.md §10.3 / §11.2）。
//!
//! 顺序约定：先打开索引；若索引为空则用 `.state.block_ids` 恢复能信任的 ID 后重建；
//! 再回放 journal（优先使用索引旧块 ID），回放成功后更新 `.state` 与索引。
//!
//! 回放失败的笔记保留 journal、本次跳过并告警（不静默写错位数据）；同一坏 journal 会在
//! 下次启动再次尝试并同样失败，直到用户手动处理。回放产生的 BlockId 与 session 中旧
//! BlockId 可能不同，session 光标因此可能失效（`EditorView::set_cursor` 会回退首块）。

mod index;
mod reconcile;
mod replay;

#[cfg(test)]
mod tests;

use karst_index::IndexDb;
use karst_vault::Vault;

use crate::error::AppError;

pub use index::rebuild_index_if_empty;
pub use reconcile::{ReconcileReport, reconcile_index_with_disk};
pub use replay::replay_journals;

use index::index_err;

/// 按索引现状选择全量重建或增量对账（空索引重建，非空索引对账）。
pub fn prepare_index(vault: &Vault, index: &mut IndexDb) -> Result<(), AppError> {
    if index.is_empty().map_err(index_err)? {
        rebuild_index_if_empty(vault, index)
    } else {
        let report = reconcile_index_with_disk(vault, index)?;
        eprintln!(
            "karst-app: 索引对账完成，新增 {}、更新 {}、未变 {}、移除 {}",
            report.added, report.updated, report.unchanged, report.removed
        );
        Ok(())
    }
}
