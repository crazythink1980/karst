//! 稳定哈希：采用自己对实现的 64 位 FNV-1a。
//!
//! 不用 `std::collections::hash_map::DefaultHasher`：其输出跨 Rust 版本不稳定，
//! 不能用于持久化/索引哈希（见 DESIGN.md §7.5）。

/// 64 位 FNV-1a 哈希。
///
/// 参数：offset basis = `0xcbf29ce484222325`，prime = `0x100000001b3`，
/// 逐字节：`hash ^= byte; hash = hash.wrapping_mul(prime)`。
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

#[cfg(test)]
#[path = "hash_tests.rs"]
mod tests;
