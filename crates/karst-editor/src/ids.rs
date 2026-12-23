//! `BlockIdAllocator`：`BlockId` 的进程内单调递增分配器。
//!
//! M0 只提供起始值由调用方给定的进程内分配器；M2 接入 `.karst/index.db`
//! 的 `block_ids` 旁路表后，由外部把读到的起始值传给 `new(start)` 即可。

use karst_core::BlockId;

/// `BlockId` 分配器：`alloc()` 依次返回 `start, start+1, start+2, ...`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockIdAllocator {
    next: u64,
}

impl BlockIdAllocator {
    /// 以 `start` 作为第一个会被分配的 ID。
    pub fn new(start: u64) -> Self {
        Self { next: start }
    }

    /// 分配下一个 ID（wrapping 加法，避免 `u64::MAX` 时 panic）。
    pub fn alloc(&mut self) -> BlockId {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        BlockId(id)
    }

    /// 下一次将分配的原始计数值（便于测试与持久化起始值）。
    pub fn current(&self) -> u64 {
        self.next
    }

    /// 直接把下一个待分配值设为 `next`（journal 回放同步分配器状态用）。
    /// 正常分配请用 `alloc`；调用方需保证 `next` 大于文档现有最大 BlockId。
    pub fn set_next(&mut self, next: u64) {
        self.next = next;
    }

    /// 回退分配计数（撤销时用）：把 `next` 减回 `count` 次分配之前的值。
    ///
    /// 仅用于“撤销回到应用前状态”：保证 redo 重放 `forward` 时 `SplitBlock`
    /// 重新得到与原先相同的 `BlockId`（后续 forward 命令可能引用该 ID）。
    /// 与 `alloc` 的 wrapping 语义一致（wrapping_sub）。
    pub fn rewind(&mut self, count: u64) {
        self.next = self.next.wrapping_sub(count);
    }
}

#[cfg(test)]
#[path = "ids_tests.rs"]
mod tests;
