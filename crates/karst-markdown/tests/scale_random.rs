//! 规模与随机回归测试（非 bench）：超长注释/标签/高亮、固定种子随机往返、复杂嵌套语义。

use karst_markdown::{InlineRunKind, InlineStyle, parse_fragment, parse_inline, serialize_body};

#[test]
fn long_comments_tags_and_highlights_roundtrip() {
    let comment_body = "注".repeat(20_000);
    let tags: String = (0..1_000).map(|i| format!("#t{i} ")).collect();
    let body = format!("前 %%{comment_body}%% {tags}==高亮== 后\n\n```text\n#not-a-tag\n```\n");
    let blocks = parse_fragment(&body);
    assert_eq!(blocks.len(), 2, "应解析为段落 + 代码块");
    let runs = parse_inline(&blocks[0].text);
    let comment = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::Comment)
        .expect("超长注释应保留为 Comment run");
    assert_eq!(
        comment.text.chars().count(),
        comment_body.chars().count() + 4
    );
    assert_eq!(
        runs.iter()
            .filter(|run| run.kind == InlineRunKind::Tag)
            .count(),
        1_000
    );
    assert!(
        runs.iter()
            .any(|run| run.has_style(InlineStyle::HIGHLIGHT) && run.text == "高亮")
    );

    let s1 = serialize_body(&blocks);
    let blocks2 = parse_fragment(&s1);
    let s2 = serialize_body(&blocks2);
    assert_eq!(s1, s2, "长注释/标签/高亮文档应往返稳定");
    assert!(s2.contains(&comment_body), "注释源码必须保留");
}

#[test]
fn fixed_seed_random_markdown_roundtrip_is_idempotent() {
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
        fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
            items[(self.next() as usize) % items.len()]
        }
    }

    let snippets = [
        "Paragraph with **bold**, *italic*, `code`, ==highlight==, #tag{i} and %%comment {i}%%.",
        "## Heading {i}",
        "- item {i} with [link](https://example.com/{i})",
        "- [ ] task {i} with **bold** and #todo",
        "> quote {i} with [^fn{i}] and `inline`",
        "```rust\nfn main() {{ let x = {i}; }}\n```",
        "| A | B |\n| --- | --- |\n| {i} | `x` |",
        "Text with [[WikiPage{i}|Alias]] and ~~strike~~ and $x^{i}$.",
    ];
    let mut rng = Rng(0x5eed_1234_abcd_9876);
    for doc in 0..80usize {
        let block_count = 2 + (rng.next() as usize % 6);
        let mut parts: Vec<String> = Vec::new();
        for i in 0..block_count {
            let snippet = rng.pick(&snippets);
            parts.push(snippet.replace("{i}", &format!("{doc}_{i}")));
        }
        let body = format!("{}\n", parts.join("\n\n"));
        let blocks = parse_fragment(&body);
        assert!(!blocks.is_empty(), "随机文档 {doc} 应产生块");
        let first = serialize_body(&blocks);
        let reparsed = parse_fragment(&first);
        let second = serialize_body(&reparsed);
        assert_eq!(second, first, "随机文档 {doc} 序列化应幂等:\n{body}");
    }
}

#[test]
fn complex_nested_comments_tags_highlights_semantics() {
    let runs = parse_inline(
        "%%#hidden ==not== [^f] **粗**%% #real ==hit== `#code` [[#wiki]] [x](https://e/%%u%%)",
    );
    assert_eq!(
        runs.iter()
            .filter(|run| run.kind == InlineRunKind::Comment)
            .count(),
        1
    );
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#hidden")
    );
    assert!(
        !runs
            .iter()
            .any(|run| run.has_style(InlineStyle::HIGHLIGHT) && run.text == "not")
    );
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::FootnoteRef)
    );
    assert!(!runs.iter().any(|run| run.has_style(InlineStyle::BOLD)));
    assert_eq!(
        runs.iter()
            .filter(|run| run.kind == InlineRunKind::Tag)
            .map(|run| run.text.as_str())
            .collect::<Vec<_>>(),
        vec!["#real"]
    );
    assert!(
        runs.iter()
            .any(|run| run.has_style(InlineStyle::HIGHLIGHT) && run.text == "hit")
    );

    let runs = parse_inline("**%%comment%% #tag**");
    assert!(runs.iter().any(|run| run.kind == InlineRunKind::Comment));
    assert!(
        runs.iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#tag")
    );
}
