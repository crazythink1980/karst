use super::*;

#[test]
fn alloc_increments_from_start() {
    let mut a = BlockIdAllocator::new(1);
    assert_eq!(a.current(), 1);
    assert_eq!(a.alloc(), BlockId(1));
    assert_eq!(a.alloc(), BlockId(2));
    assert_eq!(a.alloc(), BlockId(3));
    assert_eq!(a.current(), 4);
}

#[test]
fn alloc_from_zero_and_nonzero_start() {
    let mut zero = BlockIdAllocator::new(0);
    assert_eq!(zero.alloc(), BlockId(0));
    assert_eq!(zero.alloc(), BlockId(1));

    let mut big = BlockIdAllocator::new(1_000_000);
    assert_eq!(big.alloc(), BlockId(1_000_000));
    assert_eq!(big.current(), 1_000_001);
}

#[test]
fn rewind_undoes_allocations_for_deterministic_redo() {
    let mut a = BlockIdAllocator::new(10);
    assert_eq!(a.alloc(), BlockId(10));
    assert_eq!(a.alloc(), BlockId(11));
    assert_eq!(a.current(), 12);

    a.rewind(2);
    assert_eq!(a.current(), 10);
    // 回退后再次分配得到与原先相同的 ID
    assert_eq!(a.alloc(), BlockId(10));
    assert_eq!(a.alloc(), BlockId(11));

    // rewind(0) 不变
    a.rewind(0);
    assert_eq!(a.current(), 12);
}
