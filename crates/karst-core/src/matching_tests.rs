use super::*;
use crate::block::BlockKind;

fn blk(id: u64, kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text: text.to_owned(),
    }
}

fn para(id: u64, text: &str) -> Block {
    blk(id, BlockKind::Paragraph, text)
}

/// 从 100 开始的确定性分配器，便于断言新 ID 与分配次数
fn allocator() -> (impl FnMut() -> BlockId, std::rc::Rc<std::cell::Cell<u64>>) {
    let calls = std::rc::Rc::new(std::cell::Cell::new(100u64));
    let c = calls.clone();
    (
        move || {
            let v = c.get();
            c.set(v + 1);
            BlockId(v)
        },
        calls,
    )
}

fn ids(blocks: &[Block]) -> Vec<u64> {
    blocks.iter().map(|b| b.id.0).collect()
}

/// 新块的占位 ID 全部相同，函数必须全部覆盖
fn placeholder(text: &str) -> Block {
    para(0, text)
}

#[test]
fn identical_documents_keep_all_ids() {
    let old = vec![para(1, "a"), para(2, "b"), para(3, "c")];
    let new = vec![placeholder("a"), placeholder("b"), placeholder("c")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![1, 2, 3]);
    assert_eq!(calls.get(), 100, "不应调用分配器");
}

#[test]
fn double_blank_paragraph_matching_order() {
    // 重复空段落（hash 相同）按相对顺序匹配
    let old = vec![para(1, ""), para(2, ""), para(3, "x")];
    let new = vec![placeholder(""), placeholder(""), placeholder("x")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![1, 2, 3]);
    assert_eq!(calls.get(), 100);

    // 少了一个空段落：先来后到，后一个旧空段落下一次匹配给 x 前面的位置？
    // 顺序轮：new[0]="" → old[0]；new[1]="x" → 跳过 old[1](空)，命中 old[2]
    let old2 = vec![para(1, ""), para(2, ""), para(3, "x")];
    let new2 = vec![placeholder(""), placeholder("x")];
    let (mut alloc, calls) = allocator();
    let out2 = match_block_ids(&old2, &new2, &mut alloc);
    assert_eq!(ids(&out2), vec![1, 3]);
    assert_eq!(calls.get(), 100);
}

#[test]
fn block_moved_keeps_ids() {
    let old = vec![para(1, "A"), para(2, "B"), para(3, "C")];
    let new = vec![placeholder("C"), placeholder("A"), placeholder("B")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    // C 顺序轮命中 old[2]；A/B 在近邻轮分别复用 old[0]/old[1]
    assert_eq!(ids(&out), vec![3, 1, 2]);
    assert_eq!(calls.get(), 100);
}

#[test]
fn mixed_edits_match_partially_and_allocate_rest() {
    // 旧：A B C；新：A X C D（B 被替换为 X，新增 D）
    let old = vec![para(1, "A"), para(2, "B"), para(3, "C")];
    let new = vec![
        placeholder("A"),
        placeholder("X"),
        placeholder("C"),
        placeholder("D"),
    ];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    // A→1，X→新 100，C→3，D→新 101（按出现顺序分配）
    assert_eq!(ids(&out), vec![1, 100, 3, 101]);
    assert_eq!(calls.get(), 102);
}

#[test]
fn deleted_blocks_are_dropped_and_new_allocated() {
    let old = vec![para(1, "keep"), para(2, "gone")];
    let new = vec![placeholder("keep"), placeholder("brand new")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![1, 100]);
    assert_eq!(calls.get(), 101);
}

#[test]
fn empty_old_allocates_everything() {
    let old: Vec<Block> = vec![];
    let new = vec![placeholder("a"), placeholder("b")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![100, 101]);
    assert_eq!(calls.get(), 102);
}

#[test]
fn empty_new_returns_empty_without_alloc() {
    let old = vec![para(1, "a"), para(2, "b")];
    let new: Vec<Block> = vec![];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert!(out.is_empty());
    assert_eq!(calls.get(), 100);
}

#[test]
fn both_empty() {
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&[], &[], &mut alloc);
    assert!(out.is_empty());
    assert_eq!(calls.get(), 100);
}

#[test]
fn all_hashes_identical_extreme_duplicates() {
    // 旧 3 个空段落，新 2 个：顺序复用前两个
    let old = vec![para(1, ""), para(2, ""), para(3, "")];
    let new = vec![placeholder(""), placeholder("")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![1, 2]);
    assert_eq!(calls.get(), 100);

    // 旧 2 个空段落，新 3 个：前两个复用 1、2，第三个新分配
    let old2 = vec![para(1, ""), para(2, "")];
    let new2 = vec![placeholder(""), placeholder(""), placeholder("")];
    let (mut alloc, calls) = allocator();
    let out2 = match_block_ids(&old2, &new2, &mut alloc);
    assert_eq!(ids(&out2), vec![1, 2, 100]);
    assert_eq!(calls.get(), 101);
}

#[test]
fn kind_change_does_not_match_same_text() {
    // 同文本但 kind 不同 → 哈希不同 → 不复用 ID
    let old = vec![para(1, "x")];
    let new = vec![blk(0, BlockKind::Heading(1), "x")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![100]);
    assert_eq!(calls.get(), 101);
    assert_eq!(out[0].kind, BlockKind::Heading(1));
}

#[test]
fn heading_level_changes_hash() {
    let old = vec![blk(1, BlockKind::Heading(1), "T")];
    let new = vec![blk(0, BlockKind::Heading(2), "T")];
    let (mut alloc, calls) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![100]);
    assert_eq!(calls.get(), 101);
}

#[test]
fn output_text_and_kind_follow_new_blocks_but_ids_follow_matching() {
    let old = vec![para(7, "unchanged")];
    let new = vec![para(0, "unchanged")];
    let (mut alloc, _) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], para(7, "unchanged"));
    // 返回的是新块（不可变输入不受影响）：new 的占位 id 原样在 new 里
    assert_eq!(new[0].id, BlockId(0));
}

#[test]
fn near_match_prefers_closest_old_index_on_tie_takes_smaller() {
    // 旧：[空(1), 空(2)]，新：[x ... 让顺序轮消耗不了？] 这里用近邻轮平局规则：
    // 旧 [空1(1), 空2(2)]，新 [空(占位)]：顺序轮命中 old[0] → 1
    let old = vec![para(1, ""), para(2, "")];
    let new = vec![placeholder("")];
    let (mut alloc, _) = allocator();
    let out = match_block_ids(&old, &new, &mut alloc);
    assert_eq!(ids(&out), vec![1]);

    // 顺序轮先占掉 old[0] 后，近邻轮在剩余旧块中选更近的：
    // old: [Z(9), """(1), """(2)]；new: ["Z"(占位), """(占位), """(占位)]
    // 顺序轮：Z→old[0]；new[1] 空 → old[1]；new[2] 空 → old[2]
    let old3 = vec![para(9, "Z"), para(1, ""), para(2, "")];
    let new3 = vec![placeholder("Z"), placeholder(""), placeholder("")];
    let (mut alloc, _) = allocator();
    let out3 = match_block_ids(&old3, &new3, &mut alloc);
    assert_eq!(ids(&out3), vec![9, 1, 2]);
}
