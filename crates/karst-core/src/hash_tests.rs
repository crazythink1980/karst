use super::*;

/// 固定输入 → 固定输出（标准 FNV-1a 64 测试向量）
#[test]
fn known_vectors() {
    // 空输入就是 offset basis 本身
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    // 单字节
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    // 多字节长字符串
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    assert_eq!(fnv1a64(b"hello world"), 0x779a_65e7_023c_d2e7);
}

#[test]
fn incremental_bytes_match_slice() {
    // 等价性检查：按字节累积的结果与一次性传切片一致
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in &b"abc"[..] {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    assert_eq!(h, fnv1a64(b"abc"));
}
