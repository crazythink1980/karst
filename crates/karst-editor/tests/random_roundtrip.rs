//! M0 Step 4：固定种子随机命令序列的 `apply → undo* → 原文档相等` 与
//! `apply → undo* → redo* → 最终文档相等` 往返测试。
//!
//! - PRNG：自写 xorshift64（不引外部 crate），种子固定。
//! - 命令生成器按当前文档状态生成“尝试性”命令（可能非法，`apply` 返回 `Err` 时只统计）。
//! - 文档比较忽略 `meta.updated`（时间戳不进 inverse，undo 不回滚时间；只断言单调不减）。

use karst_core::serde_json::{Value, json};
use karst_core::{
    Block, BlockId, BlockKind, Command, CommandHandler, Cursor, Document, Frontmatter,
};
use karst_editor::{BlockIdAllocator, DocHandler, check_invariants};

/// 固定种子（用例 A/B/C/D 共用）
const SEEDS: [u64; 5] = [42, 12345, 0xDEAD_BEEF, 7, 2026];

/// 自写 xorshift64 PRNG（种子为 0 时替换为非零常量）
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// [lo, hi) 的均匀整数；hi <= lo 时返回 lo
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        if hi <= lo {
            return lo;
        }
        lo + (self.next() as usize % (hi - lo))
    }

    /// 以 percent% 的概率返回 true
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

// ---------- 初始文档 ----------

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text: text.to_owned(),
    }
}

fn para(id: u64, text: &str) -> Block {
    block(id, BlockKind::Paragraph, text)
}

fn doc(blocks: Vec<Block>) -> Document {
    Document {
        meta: Frontmatter::default(),
        blocks,
    }
}

/// 全 Paragraph（5 块）
fn initial_paragraphs() -> Document {
    doc(vec![
        para(1, "alpha"),
        para(2, "你好世界"),
        para(3, ""),
        para(4, "last block"),
        para(5, "emoji 🙂"),
    ])
}

/// 混合 6 种 BlockKind 各至少一块（7 块）
fn initial_mixed() -> Document {
    doc(vec![
        block(1, BlockKind::Heading(1), "Title"),
        para(2, "para **bold**"),
        block(
            3,
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "item",
        ),
        block(
            4,
            BlockKind::CodeBlock {
                lang: Some("rs".to_owned()),
            },
            "fn main() {}\n",
        ),
        block(5, BlockKind::Quote { callout: None }, "q1\nq2"),
        block(6, BlockKind::Divider, ""),
        para(7, "after divider"),
    ])
}

/// 单块文档
fn initial_single() -> Document {
    doc(vec![para(1, "只有一块")])
}

// ---------- 生成器 ----------

const ALPHABET: [char; 7] = ['a', 'b', 'c', '中', '文', 'x', '🙂'];

fn random_short_text(rng: &mut Rng) -> String {
    let len = rng.range(1, 6); // 1..=5 个字符
    let mut s = String::new();
    for _ in 0..len {
        s.push(ALPHABET[rng.range(0, ALPHABET.len())]);
    }
    s
}

/// 在随机 char 位置插入一个 `\n`（含开头/结尾位置）
fn insert_newline_at_random(text: &str, rng: &mut Rng) -> String {
    let chars: Vec<char> = text.chars().collect();
    let pos = rng.range(0, chars.len() + 1);
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i == pos {
            out.push('\n');
        }
        out.push(*c);
    }
    if pos == chars.len() {
        out.push('\n');
    }
    out
}

/// 随机游标：通常合法，约 5% 故意越界（测试 CursorOutOfBounds 路径）
fn random_cursor(doc: &Document, rng: &mut Rng) -> Cursor {
    let b = &doc.blocks[rng.range(0, doc.blocks.len())];
    let len = b.text.chars().count();
    let offset = if rng.chance(5) {
        len + 1 + rng.range(0, 3)
    } else {
        rng.range(0, len + 1)
    };
    Cursor {
        block: b.id,
        offset,
    }
}

fn doc_order(doc: &Document, c: &Cursor) -> (usize, usize) {
    let idx = doc
        .blocks
        .iter()
        .position(|b| b.id == c.block)
        .unwrap_or(usize::MAX);
    (idx, c.offset)
}

fn gen_insert_text(doc: &Document, rng: &mut Rng) -> Command {
    let b = &doc.blocks[rng.range(0, doc.blocks.len())];
    let len = b.text.chars().count();
    let offset = if rng.chance(5) {
        len + 1
    } else {
        rng.range(0, len + 1)
    };
    let mut text = random_short_text(rng);
    if rng.chance(50) {
        text = insert_newline_at_random(&text, rng);
    }
    Command::InsertText {
        at: Cursor {
            block: b.id,
            offset,
        },
        text,
    }
}

fn gen_delete_range(doc: &Document, rng: &mut Rng) -> Command {
    let a = random_cursor(doc, rng);
    let b = random_cursor(doc, rng);
    let (s, e) = if doc_order(doc, &a) <= doc_order(doc, &b) {
        (a, b)
    } else {
        (b, a)
    };
    // 约 15% 故意发逆序（测试拒绝路径）
    if rng.chance(15) {
        Command::DeleteRange { start: e, end: s }
    } else {
        Command::DeleteRange { start: s, end: e }
    }
}

fn gen_set_block_kind(doc: &Document, rng: &mut Rng) -> Command {
    let b = &doc.blocks[rng.range(0, doc.blocks.len())];
    let kind = match rng.range(0, 12) {
        0 => BlockKind::Heading(0),
        1 => BlockKind::Heading(7),
        2 => BlockKind::Paragraph,
        3 => BlockKind::Quote { callout: None },
        4 => BlockKind::CodeBlock { lang: None },
        5 => BlockKind::CodeBlock {
            lang: Some("rs".to_owned()),
        },
        6 => BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: None,
        },
        7 => BlockKind::ListItem {
            ordered: false,
            indent: 1,
            number: 0,
            checked: None,
        },
        8 => BlockKind::Divider,
        9 => BlockKind::Heading(1),
        10 => BlockKind::Heading(6),
        _ => BlockKind::Heading(rng.range(1, 7) as u8),
    };
    Command::SetBlockKind { block: b.id, kind }
}

fn gen_insert_block(doc: &Document, rng: &mut Rng, next_insert_id: &mut u64) -> Command {
    // 约 10% 故意用文档里已有的 ID（测试重复 ID 拒绝）
    let id = if rng.chance(10) {
        doc.blocks[rng.range(0, doc.blocks.len())].id
    } else {
        let id = BlockId(*next_insert_id);
        *next_insert_id += 1;
        id
    };
    let kind = match rng.range(0, 10) {
        0 => BlockKind::Heading(0),
        1 => BlockKind::Heading(7),
        2 => BlockKind::Heading(rng.range(1, 7) as u8),
        3 => BlockKind::Quote { callout: None },
        4 => BlockKind::CodeBlock { lang: None },
        5 => BlockKind::CodeBlock {
            lang: Some("rs".to_owned()),
        },
        6 => {
            let ordered = rng.chance(50);
            BlockKind::ListItem {
                ordered,
                indent: rng.range(0, 3) as u8,
                number: u64::from(ordered),
                checked: None,
            }
        }
        7 => BlockKind::Heading(2),
        8 => BlockKind::Divider,
        _ => BlockKind::Paragraph,
    };
    let mut text = random_short_text(rng);
    match &kind {
        // Divider：约 70% 给空文本（合法），30% 给非空（非法）
        BlockKind::Divider => {
            if rng.chance(30) {
                text = "non-empty".to_owned();
            } else {
                text.clear();
            }
        }
        // 不允许换行的块：约 30% 故意塞入 \n（非法）
        BlockKind::Paragraph
        | BlockKind::Heading(_)
        | BlockKind::ListItem { .. }
        | BlockKind::Image { .. } => {
            if rng.chance(30) {
                text = insert_newline_at_random(&text, rng);
            }
        }
        BlockKind::CodeBlock { .. }
        | BlockKind::Quote { .. }
        | BlockKind::Table
        | BlockKind::FootnoteDef { .. }
        | BlockKind::MathBlock => {
            if rng.chance(50) {
                text = insert_newline_at_random(&text, rng);
            }
        }
    }
    let after = if rng.chance(50) {
        None
    } else if rng.chance(5) {
        Some(BlockId(9_999_999))
    } else {
        Some(doc.blocks[rng.range(0, doc.blocks.len())].id)
    };
    Command::InsertBlock {
        after,
        block: Block { id, kind, text },
    }
}

fn gen_move_block(doc: &Document, rng: &mut Rng) -> Command {
    let block = doc.blocks[rng.range(0, doc.blocks.len())].id;
    // 约 10% 越界（to >= len），其余 [0, len)（含原位 to == idx）
    let to = if rng.chance(10) {
        doc.blocks.len() + rng.range(0, 3)
    } else {
        rng.range(0, doc.blocks.len())
    };
    Command::MoveBlock { block, to }
}

fn gen_set_meta(rng: &mut Rng) -> Command {
    let key = match rng.range(0, 10) {
        0 => "id".to_owned(),
        1 => "updated".to_owned(),
        2 => "title".to_owned(),
        3 => "tags".to_owned(),
        4 => "source_url".to_owned(),
        5 => "created".to_owned(),
        6 => "aliases".to_owned(),
        7 => "custom_flag".to_owned(),
        8 => format!("k{}", rng.range(0, 5)),
        _ => "aliases".to_owned(),
    };
    let value: Value = match rng.range(0, 10) {
        0 => json!("新标题"),
        1 => json!("https://example.com/x"),
        2 => json!(["a", "b"]),
        3 => json!(["x", 3]),
        4 => Value::Null,
        5 => json!(42),
        6 => json!("2027-01-02T03:04:05Z"),
        7 => json!("not-a-time"),
        8 => json!({"nested": [1, 2, true]}),
        _ => json!("2026-01-01T00:00:00+08:00"),
    };
    Command::SetMeta { key, value }
}

/// 按当前文档状态生成一条“尝试性”命令（分布见 Step 4 指导）
fn gen_command(doc: &Document, rng: &mut Rng, next_insert_id: &mut u64) -> Command {
    match rng.range(0, 100) {
        0..=24 => gen_insert_text(doc, rng),
        25..=39 => gen_delete_range(doc, rng),
        40..=49 => Command::SplitBlock {
            at: random_cursor(doc, rng),
        },
        50..=59 => {
            let block = if rng.chance(5) {
                BlockId(9_999_999)
            } else {
                doc.blocks[rng.range(0, doc.blocks.len())].id
            };
            Command::MergeBlock { block }
        }
        60..=69 => gen_set_block_kind(doc, rng),
        70..=79 => gen_insert_block(doc, rng, next_insert_id),
        80..=84 => Command::DeleteBlock {
            block: doc.blocks[rng.range(0, doc.blocks.len())].id,
        },
        85..=94 => gen_move_block(doc, rng),
        _ => gen_set_meta(rng),
    }
}

// ---------- 比较与回放辅助 ----------

/// 文档相等（忽略 `meta.updated`：时间戳不进 inverse，undo 不回滚时间）
fn doc_eq_ignoring_updated(a: &Document, b: &Document) -> bool {
    let mut a = a.clone();
    a.meta.updated = b.meta.updated;
    a == *b
}

/// undo 全部 → 等于初始；redo 全部 → 等于最后一次变更后的快照。
/// 同时验证 undo/redo 层数等于成功且有变化的 apply 次数。
fn undo_redo_roundtrip(
    h: &mut DocHandler,
    initial: &Document,
    expected_records: usize,
    last_changed: &Document,
) {
    let mut undo_steps = 0usize;
    while h.undo().expect("undo 不应失败").is_some() {
        undo_steps += 1;
        assert!(
            check_invariants(h.document()).is_ok(),
            "undo 后文档不变量被破坏"
        );
        // 时间戳单调不减
        assert!(h.document().meta.updated >= initial.meta.updated);
    }
    assert_eq!(
        undo_steps, expected_records,
        "undo 层数应等于成功且有变化的 apply 次数"
    );
    assert!(
        doc_eq_ignoring_updated(h.document(), initial),
        "undo 全部后应回到初始文档（忽略 updated）"
    );
    assert!(!h.can_undo());

    let mut redo_steps = 0usize;
    while h.redo().expect("redo 不应失败").is_some() {
        redo_steps += 1;
        assert!(
            check_invariants(h.document()).is_ok(),
            "redo 后文档不变量被破坏"
        );
    }
    assert_eq!(redo_steps, expected_records, "redo 层数应等于 undo 层数");
    assert!(
        doc_eq_ignoring_updated(h.document(), last_changed),
        "redo 全部后应等于最后一次变更后的快照"
    );
    assert!(!h.can_redo());
}

// ---------- 用例 A：单条 apply 序列 ----------

fn run_single_apply_sequence(seed: u64, initial: &Document) {
    let mut h = DocHandler::new(initial.clone(), BlockIdAllocator::new(100));
    let mut rng = Rng::new(seed);
    let mut next_insert_id = 500_000u64;
    let mut expected_records = 0usize;
    let mut last_changed = initial.clone();

    for _ in 0..50 {
        let cmd = gen_command(h.document(), &mut rng, &mut next_insert_id);
        let before = h.document().clone();
        match h.apply(&cmd) {
            Ok(effect) => {
                assert!(
                    check_invariants(h.document()).is_ok(),
                    "apply 成功后不变量被破坏：cmd={cmd:?}"
                );
                if effect.content_changed {
                    expected_records += 1;
                    last_changed = h.document().clone();
                    assert!(h.can_undo(), "有变化的 apply 应使 undo 可用：cmd={cmd:?}");
                } else {
                    assert_eq!(h.document(), &before, "无操作命令不得改文档：cmd={cmd:?}");
                }
            }
            Err(_) => {
                assert_eq!(
                    h.document(),
                    &before,
                    "失败的 apply 不得改文档：cmd={cmd:?}"
                );
            }
        }
    }

    assert!(
        expected_records > 0,
        "seed={seed}：50 条命令里应至少有一次成功变更"
    );
    undo_redo_roundtrip(&mut h, initial, expected_records, &last_changed);
}

#[test]
fn case_a_single_apply_sequence_roundtrip() {
    let initial = initial_paragraphs();
    for seed in SEEDS {
        run_single_apply_sequence(seed, &initial);
    }
}

// ---------- 用例 B：apply_batch 序列 ----------

fn run_batch_sequence(seed: u64, initial: &Document) {
    let mut h = DocHandler::new(initial.clone(), BlockIdAllocator::new(100));
    let mut rng = Rng::new(seed);
    let mut next_insert_id = 500_000u64;
    let mut expected_records = 0usize;
    let mut last_changed = initial.clone();

    for _ in 0..30 {
        // 每批 1..=3 条命令；命令都基于批次开始时的文档快照生成
        let count = 1 + rng.range(0, 3);
        let snapshot = h.document().clone();
        let mut commands = Vec::with_capacity(count);
        for _ in 0..count {
            commands.push(gen_command(&snapshot, &mut rng, &mut next_insert_id));
        }
        let before = h.document().clone();
        match h.apply_batch(commands.clone()) {
            Ok(effects) => {
                assert_eq!(effects.len(), commands.len());
                assert!(check_invariants(h.document()).is_ok());
                if effects.iter().any(|e| e.content_changed) {
                    expected_records += 1;
                    last_changed = h.document().clone();
                    assert!(h.can_undo());
                } else {
                    assert_eq!(
                        h.document(),
                        &before,
                        "整批无操作不得改文档：commands={commands:?}"
                    );
                }
            }
            Err(_) => {
                assert_eq!(
                    h.document(),
                    &before,
                    "失败批次不得改文档（原子回滚）：commands={commands:?}"
                );
            }
        }
    }

    assert!(
        expected_records > 0,
        "seed={seed}：30 个批次里应至少有一次成功变更"
    );
    undo_redo_roundtrip(&mut h, initial, expected_records, &last_changed);
}

#[test]
fn case_b_batch_sequence_roundtrip() {
    for seed in SEEDS {
        run_batch_sequence(seed, &initial_paragraphs());
        run_batch_sequence(seed, &initial_mixed());
        run_batch_sequence(seed, &initial_single());
    }
}

// ---------- 用例 C：部分 undo 后继续 apply ----------

fn run_partial_undo_case(seed: u64, initial: &Document) {
    let mut h = DocHandler::new(initial.clone(), BlockIdAllocator::new(100));
    let mut rng = Rng::new(seed);
    let mut next_insert_id = 500_000u64;

    // 先积累 10 次成功且有变化的 apply
    let mut applied = 0usize;
    let mut attempts = 0usize;
    while applied < 10 && attempts < 2000 {
        attempts += 1;
        let cmd = gen_command(h.document(), &mut rng, &mut next_insert_id);
        if let Ok(effect) = h.apply(&cmd)
            && effect.content_changed
        {
            applied += 1;
        }
    }
    assert_eq!(applied, 10, "seed={seed}：应能产生 10 次成功变更");

    // undo 3 次，然后 redo 3 次回到原状态，再 undo 2 次
    for _ in 0..3 {
        assert!(h.undo().expect("undo 不应失败").is_some());
    }
    assert!(h.can_redo());
    for _ in 0..3 {
        assert!(h.redo().expect("redo 不应失败").is_some());
        assert!(check_invariants(h.document()).is_ok());
    }
    assert!(!h.can_redo());
    for _ in 0..2 {
        assert!(h.undo().expect("undo 不应失败").is_some());
    }
    assert!(h.can_redo(), "undo 后应可 redo");

    // 再 apply 5 次成功变化 → must 清空 redo
    let mut more = 0usize;
    attempts = 0;
    while more < 5 && attempts < 2000 {
        attempts += 1;
        let cmd = gen_command(h.document(), &mut rng, &mut next_insert_id);
        if let Ok(effect) = h.apply(&cmd)
            && effect.content_changed
        {
            more += 1;
        }
    }
    assert_eq!(more, 5, "seed={seed}：应能产生 5 次成功变更");
    assert!(!h.can_redo(), "undo 之后的新 apply 必须清空 redo 栈");

    // undo 全部 → 回到初始文档
    let mut steps = 0usize;
    while h.undo().expect("undo 不应失败").is_some() {
        steps += 1;
        assert!(check_invariants(h.document()).is_ok());
    }
    assert!(steps > 0);
    assert!(
        doc_eq_ignoring_updated(h.document(), initial),
        "seed={seed}：undo 全部后应回到初始文档（忽略 updated）"
    );
    assert!(!h.can_undo());
    assert!(h.can_redo(), "undo 全部后应可 redo");
}

#[test]
fn case_c_partial_undo_then_new_apply_clears_redo_and_undo_all_returns_initial() {
    for seed in SEEDS {
        run_partial_undo_case(seed, &initial_mixed());
    }
}

// ---------- 用例 D：初始文档的多样性 ----------

#[test]
fn case_d_multiple_initial_documents() {
    for seed in SEEDS {
        run_single_apply_sequence(seed, &initial_paragraphs());
        run_single_apply_sequence(seed, &initial_mixed());
        run_single_apply_sequence(seed, &initial_single());
    }
}

#[test]
fn initial_documents_satisfy_invariants() {
    for d in [initial_paragraphs(), initial_mixed(), initial_single()] {
        assert!(check_invariants(&d).is_ok());
    }
}
