//! `pulldown-cmark` 事件循环：把块级事件归约为 `Block` 序列。

use karst_core::{Block, BlockId, BlockKind};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::block::capture::{collapse_lines, feed_inline, finish_text};
use crate::block::rules;
use crate::block::rules::html::HtmlBlock;
use crate::block::state::{CodeAcc, ItemAcc, ListState, TopCapture};
use crate::options::ParseOptions;

/// 段落收尾：整段独立数学/图片保持原行为；段落内以换行（如 HTML `<br>`）分隔的
/// 独立图片行拆成 `BlockKind::Image`，其余连续行仍为 `Paragraph`。
fn push_paragraph_blocks(blocks: &mut Vec<Block>, text: String, options: &ParseOptions) {
    if options.math && rules::math::is_standalone_math(&text) {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::MathBlock,
            text,
        });
        return;
    }
    if let Some((url, alt)) = rules::image::standalone_image(&text) {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Image { url, alt },
            text,
        });
        return;
    }
    let mut pending: Vec<&str> = Vec::new();
    let mut saw_image_line = false;
    for line in text.split('\n') {
        if let Some((url, alt)) = rules::image::standalone_image(line) {
            saw_image_line = true;
            flush_paragraph_lines(blocks, &mut pending);
            blocks.push(Block {
                id: BlockId(0),
                kind: BlockKind::Image { url, alt },
                text: line.trim().to_owned(),
            });
        } else {
            pending.push(line);
        }
    }
    if saw_image_line {
        flush_paragraph_lines(blocks, &mut pending);
    } else {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text,
        });
    }
}

fn flush_paragraph_lines(blocks: &mut Vec<Block>, pending: &mut Vec<&str>) {
    if pending.is_empty() {
        return;
    }
    let joined = pending.join("\n");
    pending.clear();
    let trimmed = joined.trim();
    if !trimmed.is_empty() {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: trimmed.to_owned(),
        });
    }
}

/// 解析 Markdown 正文（不含 frontmatter）。
pub(crate) fn parse_body(body: &str, options: &ParseOptions) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut top: Option<TopCapture> = None;
    let mut open_items: Vec<ItemAcc> = Vec::new();
    let mut list_stack: Vec<ListState> = Vec::new();
    let mut in_code: Option<CodeAcc> = None;
    let mut table_skip = false;
    let mut quote_depth = 0usize;
    let mut in_footnote: Option<(String, crate::block::state::TextAcc)> = None;

    for (event, range) in Parser::new_ext(body, options.block_cmark_options()).into_offset_iter() {
        // 脚注定义：独立于普通块捕获正文（支持段落/软硬换行），结束生成 FootnoteDef。
        if let Some((_, acc)) = in_footnote.as_mut() {
            match event {
                Event::End(TagEnd::FootnoteDefinition) => {
                    let (label, acc) = in_footnote.take().expect("脚注捕获状态存在");
                    blocks.push(Block {
                        id: BlockId(0),
                        kind: BlockKind::FootnoteDef { label },
                        text: finish_text(&acc.text),
                    });
                }
                Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {}
                other => feed_inline(acc, &other, &range, body),
            }
            continue;
        }
        // 引用块：在 Start(BlockQuote) 时用源切片一次性生成 Quote 文本，之后跳过内部事件
        if quote_depth > 0 {
            match event {
                Event::Start(Tag::BlockQuote(_)) => quote_depth += 1,
                Event::End(TagEnd::BlockQuote(_)) => quote_depth -= 1,
                _ => {}
            }
            continue;
        }

        // 代码块内部：只收 Text 事件，End 时收尾
        if in_code.is_some() {
            match event {
                Event::End(TagEnd::CodeBlock) => {
                    if let Some(code) = in_code.take() {
                        let code = rules::code_block::finish_code(code);
                        if let Some(item) = open_items.last_mut() {
                            // 列表项内的代码块：M0 简化，文本并入列表项。
                            // ListItem 不变量要求 text 不含换行，故按展示语义折叠为空格。
                            if item.acc.inline_skip == 0 {
                                let code_text = collapse_lines(&code.text);
                                if !item.acc.text.is_empty() && !code_text.is_empty() {
                                    item.acc.text.push(' ');
                                }
                                item.acc.text.push_str(&code_text);
                            }
                        } else {
                            blocks.push(Block {
                                id: BlockId(0),
                                kind: BlockKind::CodeBlock { lang: code.lang },
                                text: code.text,
                            });
                        }
                    }
                }
                Event::Text(text) => {
                    if let Some(code) = in_code.as_mut() {
                        code.text.push_str(&text);
                    }
                }
                _ => {}
            }
            continue;
        }

        // 表格：Start(Table) 的 offset range 覆盖整张表；捕获原始源码后跳过内部事件。
        if table_skip {
            if matches!(event, Event::End(TagEnd::Table)) {
                table_skip = false;
            }
            continue;
        }

        match event {
            Event::Start(Tag::Table(_)) => {
                let raw = rules::table::raw_table_source(body, range.clone());
                if let Some(item) = open_items.last_mut() {
                    // 列表项内的表格仍受 ListItem 不含换行约束：折叠为单行。
                    if item.acc.inline_skip == 0 {
                        let text = collapse_lines(&raw);
                        if !item.acc.text.is_empty() && !text.is_empty() {
                            item.acc.text.push(' ');
                        }
                        item.acc.text.push_str(&text);
                    }
                } else {
                    blocks.push(Block {
                        id: BlockId(0),
                        kind: BlockKind::Table,
                        text: raw,
                    });
                }
                table_skip = true;
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                if open_items.is_empty() {
                    in_footnote = Some((label.into_string(), rules::footnote::new_footnote_acc()));
                }
            }
            Event::Start(Tag::Paragraph) => {
                if open_items.is_empty() {
                    top = Some(rules::paragraph::new_paragraph_capture());
                }
                // 列表项内的段落标签透明：行内内容直接进当前列表项
            }
            Event::End(TagEnd::Paragraph) => {
                if let Some(text) = rules::paragraph::finish_paragraph(top.take()) {
                    push_paragraph_blocks(&mut blocks, text, options);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                if open_items.is_empty() {
                    top = Some(rules::heading::new_heading_capture(level as u8));
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text)) = rules::heading::finish_heading(top.take()) {
                    blocks.push(Block {
                        id: BlockId(0),
                        kind: BlockKind::Heading(level),
                        text,
                    });
                }
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                let callout = rules::quote::callout_kind(kind);
                let text = if callout.is_some() {
                    rules::quote::callout_from_source(body, range.clone())
                } else {
                    rules::quote::quote_from_source(body, range.clone())
                };
                if let Some(item) = open_items.last_mut() {
                    if item.acc.inline_skip == 0 {
                        // 列表项内的引用/Callout 折叠为单行文本（保留原标记文本）。
                        let raw = rules::quote::quote_from_source(body, range.clone());
                        let text = collapse_lines(&raw);
                        if !item.acc.text.is_empty() && !text.is_empty() {
                            item.acc.text.push(' ');
                        }
                        item.acc.text.push_str(&text);
                    }
                } else {
                    blocks.push(Block {
                        id: BlockId(0),
                        kind: BlockKind::Quote { callout },
                        text,
                    });
                }
                quote_depth = 1;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code = Some(rules::code_block::new_code_acc(kind));
            }
            Event::Rule => {
                if open_items.is_empty() {
                    blocks.push(rules::divider::divider_block());
                }
            }
            Event::Start(Tag::List(first)) => {
                let ordered = first.is_some();
                list_stack.push(ListState {
                    ordered,
                    next_number: first.unwrap_or(1),
                });
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
            }
            Event::Start(Tag::Item) => {
                let (ordered, number, indent) = rules::list::next_item(&mut list_stack);
                let block_index = blocks.len();
                blocks.push(Block {
                    id: BlockId(0),
                    kind: BlockKind::ListItem {
                        ordered,
                        indent,
                        number,
                        checked: None,
                    },
                    text: String::new(),
                });
                open_items.push(rules::list::new_item_acc(block_index));
            }
            Event::End(TagEnd::Item) => {
                if let Some(item) = open_items.pop() {
                    if let Some(block) = blocks.get_mut(item.block_index) {
                        block.text = finish_text(&item.acc.text);
                    }
                }
            }
            Event::Start(Tag::HtmlBlock) => {
                let raw = body.get(range.clone()).unwrap_or_default();
                match rules::html::classify(raw) {
                    // 空段落占位行（序列化时写入的 `<!-- karst:empty -->`）→ 空 Paragraph
                    HtmlBlock::EmptyParagraph => {
                        if open_items.is_empty() {
                            blocks.push(Block {
                                id: BlockId(0),
                                kind: BlockKind::Paragraph,
                                text: String::new(),
                            });
                        }
                        // 列表项内的占位行：不向该项文本追加内容
                    }
                    // 不支持的 HTML 块：降级为 Paragraph
                    HtmlBlock::Text(text) => {
                        if let Some(item) = open_items.last_mut() {
                            if item.acc.inline_skip == 0 {
                                if !item.acc.text.is_empty() && !text.is_empty() {
                                    item.acc.text.push(' ');
                                }
                                item.acc.text.push_str(&text);
                            }
                        } else {
                            blocks.push(Block {
                                id: BlockId(0),
                                kind: BlockKind::Paragraph,
                                text,
                            });
                        }
                    }
                }
            }
            Event::TaskListMarker(checked) => {
                if let Some(item) = open_items.last_mut()
                    && let Some(block) = blocks.get_mut(item.block_index)
                    && let BlockKind::ListItem {
                        ordered,
                        number,
                        checked: slot,
                        ..
                    } = &mut block.kind
                    && slot.is_none()
                {
                    // GFM 任务项为无序列表；有序项遇到任务标记时归一化为无序任务项。
                    if *ordered {
                        *ordered = false;
                        *number = 0;
                    }
                    *slot = Some(checked);
                }
            }
            // 其余事件（行内事件、强调/链接容器边界、HTML 等）按行内内容送入当前捕获目标
            other => {
                if let Some(item) = open_items.last_mut() {
                    feed_inline(&mut item.acc, &other, &range, body);
                } else if let Some(capture) = top.as_mut() {
                    feed_inline(capture.acc_mut(), &other, &range, body);
                }
            }
        }
    }

    // 保留被 pulldown-cmark 消费的引用式链接定义行（避免保存时丢失）。
    for raw in rules::link_ref::collect_reference_definitions(body) {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: raw,
        });
    }

    // 文档不变量 1：blocks 非空（空正文 → 一个空 Paragraph）
    if blocks.is_empty() {
        blocks.push(Block {
            id: BlockId(0),
            kind: BlockKind::Paragraph,
            text: String::new(),
        });
    }
    blocks
}
