//! 选区、剪贴板与列表缩进等编辑辅助。

use karst_core::{Block, BlockId, BlockKind, Command, Cursor, EditorSelectionSnapshot, Selection};
use karst_markdown::parse_fragment;

use super::EditorView;

impl EditorView {
    /// 当前选区文本（同块或跨块）；空选区返回 `None`。
    ///
    /// 完整选中的块会按 Markdown 序列化（标题 `#`、列表 marker、代码围栏、引用 `>`、
    /// 任务项、Callout、脚注定义、表格/图片源码等），部分选中的边缘块保留源码切片。
    pub(crate) fn selected_text(&self) -> Option<String> {
        let selection = self.session.cursor().selection.as_ref()?;
        let (start, end) = ordered_selection(self.session.document(), selection)?;
        if start == end {
            return None;
        }
        let blocks = &self.session.document().blocks;
        let si = blocks.iter().position(|b| b.id == start.block)?;
        let ei = blocks.iter().position(|b| b.id == end.block)?;
        let mut parts: Vec<(BlockKind, String)> = Vec::new();
        for (idx, block) in blocks.iter().enumerate().take(ei + 1).skip(si) {
            let chars: Vec<char> = block.text.chars().collect();
            let len = chars.len();
            let lo = if idx == si { start.offset.min(len) } else { 0 };
            let hi = if idx == ei { end.offset.min(len) } else { len };
            if lo > hi {
                continue;
            }
            let full = lo == 0 && hi == len;
            let part = if full {
                markdown_for_block(block)
            } else {
                chars[lo..hi].iter().collect()
            };
            if part.is_empty() {
                continue;
            }
            parts.push((block.kind.clone(), part));
        }
        let mut out = String::new();
        let mut prev_kind: Option<BlockKind> = None;
        for (kind, part) in parts {
            if !out.is_empty() {
                let both_list =
                    prev_kind.as_ref().is_some_and(BlockKind::is_list_item) && kind.is_list_item();
                out.push_str(if both_list { "\n" } else { "\n\n" });
            }
            out.push_str(&part);
            prev_kind = Some(kind);
        }
        if out.is_empty() { None } else { Some(out) }
    }

    /// 选中块（表格/图片）的 Markdown 源码。
    pub(crate) fn selected_block_markdown(&self) -> Option<String> {
        let id = self.selected_block?;
        let block = self.block_by_id(id)?;
        Some(markdown_for_block(block))
    }

    /// 复制选中的表格/图片块。
    pub(crate) fn copy_selected_block(&self, ctx: &egui::Context) -> bool {
        if let Some(text) = self.selected_block_markdown() {
            ctx.copy_text(text);
            true
        } else {
            false
        }
    }

    /// 删除选中的表格/图片块（整块删除，可撤销）。
    pub(crate) fn delete_selected_block(&mut self) -> bool {
        let Some(id) = self.selected_block else {
            return false;
        };
        let idx = self
            .session
            .document()
            .blocks
            .iter()
            .position(|b| b.id == id);
        let Some(idx) = idx else {
            self.selected_block = None;
            return false;
        };
        let blocks = &self.session.document().blocks;
        let neighbor = if idx > 0 {
            Some(blocks[idx - 1].id)
        } else {
            blocks.get(idx + 1).map(|b| b.id)
        };
        self.selected_block = None;
        self.code_lang_edit = None;
        self.table_edit_source = None;
        self.image_source = None;
        let changed = self.apply_and_report(vec![Command::DeleteBlock { block: id }]);
        if changed {
            let blocks = &self.session.document().blocks;
            let cursor_block = neighbor
                .filter(|id| blocks.iter().any(|b| b.id == *id))
                .or_else(|| blocks.first().map(|b| b.id));
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: cursor_block.map(|block| Cursor { block, offset: 0 }),
                selection: None,
            });
        }
        changed
    }

    /// 用 Markdown 替换选中的表格/图片块（选中块粘贴）。
    pub(crate) fn replace_selected_block_with_markdown(&mut self, text: &str) -> bool {
        let Some(id) = self.selected_block else {
            return false;
        };
        if text.is_empty() {
            return self.delete_selected_block();
        }
        let parsed = parse_fragment(text);
        if parsed.is_empty() {
            return false;
        }
        let Some(old_len) = self.block_by_id(id).map(|b| b.text.chars().count()) else {
            self.selected_block = None;
            return false;
        };
        let mut cmds = Vec::new();
        if old_len > 0 {
            cmds.push(Command::DeleteRange {
                start: Cursor {
                    block: id,
                    offset: 0,
                },
                end: Cursor {
                    block: id,
                    offset: old_len,
                },
            });
        }
        cmds.push(Command::SetBlockKind {
            block: id,
            kind: parsed[0].kind.clone(),
        });
        if !parsed[0].text.is_empty() {
            cmds.push(Command::InsertText {
                at: Cursor {
                    block: id,
                    offset: 0,
                },
                text: parsed[0].text.clone(),
            });
        }
        let mut last_id = id;
        for parsed_block in parsed.iter().skip(1) {
            let new_id = self.session.alloc_block_id();
            cmds.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id: new_id,
                    kind: parsed_block.kind.clone(),
                    text: parsed_block.text.clone(),
                },
            });
            last_id = new_id;
        }
        let last_len = parsed
            .last()
            .map(|block| block.text.chars().count())
            .unwrap_or(0);
        self.selected_block = None;
        self.code_lang_edit = None;
        self.table_edit_source = None;
        self.image_source = None;
        let changed = self.apply_and_report(cmds);
        if changed {
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(Cursor {
                    block: last_id,
                    offset: last_len,
                }),
                selection: None,
            });
            self.ensure_trailing_paragraph_after(last_id, false);
        }
        changed
    }

    pub(crate) fn copy_selection(&self, ctx: &egui::Context) -> bool {
        if let Some(text) = self.selected_text() {
            ctx.copy_text(text);
            true
        } else {
            false
        }
    }

    /// 删除当前选区（同块或跨块）；成功返回是否有文档变更。
    pub(crate) fn delete_selection(&mut self) -> bool {
        let Some(selection) = self.session.cursor().selection.clone() else {
            return false;
        };
        let Some((start, end)) = ordered_selection(self.session.document(), &selection) else {
            return false;
        };
        if start == end {
            return false;
        }
        let blocks = &self.session.document().blocks;
        let Some(s_block) = blocks.iter().find(|b| b.id == start.block) else {
            return false;
        };
        let Some(e_block) = blocks.iter().find(|b| b.id == end.block) else {
            return false;
        };
        if s_block.kind.is_divider() || e_block.kind.is_divider() {
            return false;
        }
        let changed = self.apply_and_report(vec![Command::DeleteRange { start, end }]);
        if changed {
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(start),
                selection: None,
            });
        }
        changed
    }

    /// 把当前块光标前的 `[[查询` 替换为 `[[title]]`（Wikilink 补全）；返回是否变更。
    pub fn complete_wikilink(&mut self, title: &str) -> bool {
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let Some(block) = self.block_by_id(cursor.block) else {
            return false;
        };
        let chars: Vec<char> = block.text.chars().collect();
        let offset = cursor.offset.min(chars.len());
        let before: String = chars[..offset].iter().collect();
        let Some(open) = before.rfind("[[") else {
            return false;
        };
        let start = before[..open].chars().count();
        let new_text = format!("[[{title}]]");
        let commands = vec![
            Command::DeleteRange {
                start: Cursor {
                    block: cursor.block,
                    offset: start,
                },
                end: Cursor {
                    block: cursor.block,
                    offset,
                },
            },
            Command::InsertText {
                at: Cursor {
                    block: cursor.block,
                    offset: start,
                },
                text: new_text.clone(),
            },
        ];
        let changed = self.apply_and_report(commands);
        if changed {
            let end = start + new_text.chars().count();
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(Cursor {
                    block: cursor.block,
                    offset: end,
                }),
                selection: None,
            });
        }
        changed
    }

    /// 选中全文（Ctrl/Cmd+A）：anchor 首块偏移 0，focus 末块末尾。
    pub(crate) fn select_all(&mut self) -> bool {
        let blocks = &self.session.document().blocks;
        let Some(first) = blocks.first() else {
            return false;
        };
        let Some(last) = blocks.last() else {
            return false;
        };
        let anchor = Cursor {
            block: first.id,
            offset: 0,
        };
        let focus = Cursor {
            block: last.id,
            offset: last.text.chars().count(),
        };
        let snapshot = EditorSelectionSnapshot {
            cursor: Some(focus),
            selection: (anchor != focus).then_some(Selection { anchor, focus }),
        };
        if self.session.cursor() == &snapshot {
            return false;
        }
        self.session.set_cursor(snapshot);
        true
    }

    /// Shift+左右：以当前选区 anchor（无选区时为光标）为锚点扩展/收缩选区。
    pub(crate) fn extend_selection_horizontal(&mut self, left: bool) -> bool {
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let anchor = self
            .session
            .cursor()
            .selection
            .as_ref()
            .map(|selection| selection.anchor)
            .unwrap_or(cursor);
        let target = if left {
            crate::input::move_cursor_left(self.session.document(), &cursor)
        } else {
            crate::input::move_cursor_right(self.session.document(), &cursor)
        };
        let Some(target) = target else {
            return false;
        };
        self.set_selection_with_anchor(anchor, target)
    }

    /// 以 `focus` 为目标扩展选区（Shift+上下方向键用）。
    pub(crate) fn extend_selection_to(&mut self, focus: Cursor) -> bool {
        let anchor = self
            .session
            .cursor()
            .selection
            .as_ref()
            .map(|selection| selection.anchor)
            .or_else(|| self.current_cursor())
            .unwrap_or(focus);
        self.set_selection_with_anchor(anchor, focus)
    }

    fn set_selection_with_anchor(&mut self, anchor: Cursor, focus: Cursor) -> bool {
        let snapshot = EditorSelectionSnapshot {
            cursor: Some(focus),
            selection: (anchor != focus).then_some(Selection { anchor, focus }),
        };
        if self.session.cursor() == &snapshot {
            return false;
        }
        self.session.set_cursor(snapshot);
        true
    }

    /// Home/End：移动到当前逻辑行首/行尾；`extend` 为真时扩展选区。
    pub(crate) fn move_cursor_home_end(&mut self, to_end: bool, extend: bool) -> bool {
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let Some(block) = self.block_by_id(cursor.block) else {
            return false;
        };
        let chars: Vec<char> = block.text.chars().collect();
        let len = chars.len();
        let offset = cursor.offset.min(len);
        let target_offset = if to_end {
            chars[offset..]
                .iter()
                .position(|c| *c == '\n')
                .map(|i| offset + i)
                .unwrap_or(len)
        } else {
            chars[..offset]
                .iter()
                .rposition(|c| *c == '\n')
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        let target = Cursor {
            block: cursor.block,
            offset: target_offset,
        };
        if extend {
            self.extend_selection_to(target)
        } else {
            let snapshot = EditorSelectionSnapshot {
                cursor: Some(target),
                selection: None,
            };
            if self.session.cursor() == &snapshot {
                return false;
            }
            self.session.set_cursor(snapshot);
            true
        }
    }

    /// 列表项缩进/反缩进（Tab / Shift+Tab）；子树一起移动。
    ///
    /// - 前进一级要求前面有同层或更浅层的前一个列表项，避免首项凭空缩进；
    /// - 后退一级在顶层无操作；
    /// - 有序项进入新层级时编号从 1 开始；其余项保留存储序号，显示编号由
    ///   `list_item_numbers` 重新派生。
    pub(crate) fn indent_list_item(&mut self, delta: i8) -> bool {
        if delta == 0 {
            return false;
        }
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let blocks = &self.session.document().blocks;
        let Some(index) = blocks.iter().position(|b| b.id == cursor.block) else {
            return false;
        };
        let BlockKind::ListItem {
            ordered,
            indent,
            checked,
            ..
        } = &blocks[index].kind
        else {
            return false;
        };
        let ordered = *ordered;
        let checked = *checked;
        let current_indent = *indent;
        if delta > 0 {
            if current_indent == u8::MAX {
                return false;
            }
            let Some(previous) = index.checked_sub(1).and_then(|idx| blocks.get(idx)) else {
                return false;
            };
            let previous_indent = match &previous.kind {
                BlockKind::ListItem { indent, .. } => *indent,
                _ => return false,
            };
            if previous_indent < current_indent {
                return false;
            }
        } else if current_indent == 0 {
            return false;
        }

        let new_indent = if delta > 0 {
            current_indent + 1
        } else {
            current_indent - 1
        };
        let mut commands = vec![Command::SetBlockKind {
            block: cursor.block,
            kind: BlockKind::ListItem {
                ordered,
                indent: new_indent,
                number: if ordered { 1 } else { 0 },
                checked: if ordered { None } else { checked },
            },
        }];
        // 当前项的后代（后续且 indent > 当前层）随它一起迁移一级。
        for block in blocks.iter().skip(index + 1) {
            match &block.kind {
                BlockKind::ListItem {
                    ordered,
                    indent,
                    number,
                    checked,
                    ..
                } if *indent > current_indent => {
                    let target_indent = if delta > 0 {
                        indent.saturating_add(1)
                    } else {
                        indent.saturating_sub(1)
                    };
                    commands.push(Command::SetBlockKind {
                        block: block.id,
                        kind: BlockKind::ListItem {
                            ordered: *ordered,
                            indent: target_indent,
                            number: *number,
                            checked: *checked,
                        },
                    });
                }
                _ => break,
            }
        }
        self.apply_and_report(commands)
    }

    /// 在文件末尾插入表格/代码/图片等块后，自动补一个空 Paragraph 作为可编辑行。
    /// 仅当 `block_id` 是文档最后一块且属于需要“退出块”的块类型时生效。
    pub(crate) fn ensure_trailing_paragraph_after(
        &mut self,
        block_id: BlockId,
        keep_cursor: bool,
    ) -> bool {
        let needs = self.session.document().blocks.last().is_some_and(|block| {
            block.id == block_id && block_needs_trailing_paragraph(&block.kind)
        });
        if !needs {
            return false;
        }
        let saved = self.current_cursor();
        let new_id = self.session.alloc_block_id();
        let changed = self.apply_and_report(vec![Command::InsertBlock {
            after: Some(block_id),
            block: Block {
                id: new_id,
                kind: BlockKind::Paragraph,
                text: String::new(),
            },
        }]);
        if changed
            && keep_cursor
            && let Some(saved) = saved
        {
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(saved),
                selection: None,
            });
        }
        changed
    }

    pub(crate) fn paste_text(&mut self, text: &str) -> bool {
        let mut changed = self.delete_selection();
        if text.is_empty() {
            return changed;
        }
        if !text.contains('\n') {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }
        changed |= self.paste_markdown_blocks(text);
        changed
    }

    /// 把一段 Markdown 作为块插入当前光标位置（即使只有一行也走块解析）。
    pub fn insert_markdown(&mut self, text: &str) -> bool {
        let mut changed = self.delete_selection();
        if text.is_empty() {
            return changed;
        }
        changed |= self.paste_markdown_blocks(text);
        changed
    }

    fn paste_markdown_blocks(&mut self, text: &str) -> bool {
        let mut changed = false;
        let Some(cursor) = self.current_cursor() else {
            return changed;
        };
        let (current_kind, prefix, suffix, old_len) = {
            let document = self.session.document();
            let Some(block) = document.blocks.iter().find(|b| b.id == cursor.block) else {
                return changed;
            };
            let len = block.text.chars().count();
            let offset = cursor.offset.min(len);
            (
                block.kind.clone(),
                block.text.chars().take(offset).collect::<String>(),
                block.text.chars().skip(offset).collect::<String>(),
                len,
            )
        };
        if matches!(
            current_kind,
            BlockKind::CodeBlock { .. } | BlockKind::Quote { .. } | BlockKind::Table
        ) {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }

        // 多行 Markdown 粘贴：解析成块，用一次批次替换当前块前后文并插入这些块。
        // 这样大段粘贴只克隆一次 DocHandler / 写一条 journal，且标题/列表/代码块
        // 等会按 Markdown 结构出现，而不是成为一大段纯文本。
        let normalized = normalize_pasted_markdown(text);
        let parsed = parse_fragment(&normalized);
        if parsed.is_empty() {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }
        let block_id = cursor.block;
        let at_file_end = suffix.is_empty()
            && self
                .session
                .document()
                .blocks
                .last()
                .is_some_and(|block| block.id == block_id);
        let use_current_as_first = prefix.is_empty();
        let prefix_len = prefix.chars().count();
        let suffix_id = if suffix.is_empty() {
            None
        } else {
            Some(self.session.alloc_block_id())
        };
        let mut parsed_ids = Vec::with_capacity(parsed.len());
        if use_current_as_first {
            parsed_ids.push(block_id);
            for _ in 1..parsed.len() {
                parsed_ids.push(self.session.alloc_block_id());
            }
        } else {
            for _ in 0..parsed.len() {
                parsed_ids.push(self.session.alloc_block_id());
            }
        }

        let mut commands = Vec::new();
        if use_current_as_first {
            if old_len > 0 {
                commands.push(Command::DeleteRange {
                    start: Cursor {
                        block: block_id,
                        offset: 0,
                    },
                    end: Cursor {
                        block: block_id,
                        offset: old_len,
                    },
                });
            }
            commands.push(Command::SetBlockKind {
                block: block_id,
                kind: parsed[0].kind.clone(),
            });
            if !parsed[0].text.is_empty() {
                commands.push(Command::InsertText {
                    at: Cursor {
                        block: block_id,
                        offset: 0,
                    },
                    text: parsed[0].text.clone(),
                });
            }
        } else if !suffix.is_empty() {
            commands.push(Command::DeleteRange {
                start: Cursor {
                    block: block_id,
                    offset: prefix_len,
                },
                end: Cursor {
                    block: block_id,
                    offset: old_len,
                },
            });
        }

        let mut last_id = block_id;
        let mut last_kind = if use_current_as_first {
            parsed[0].kind.clone()
        } else {
            current_kind.clone()
        };
        let mut last_text_len = if use_current_as_first {
            parsed[0].text.chars().count()
        } else {
            prefix_len
        };
        let first_insert = usize::from(use_current_as_first);
        for (index, parsed_block) in parsed.iter().enumerate().skip(first_insert) {
            let id = parsed_ids[index];
            commands.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id,
                    kind: parsed_block.kind.clone(),
                    text: parsed_block.text.clone(),
                },
            });
            last_id = id;
            last_kind = parsed_block.kind.clone();
            last_text_len = parsed_block.text.chars().count();
        }
        if let Some(id) = suffix_id {
            commands.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id,
                    kind: current_kind,
                    text: suffix,
                },
            });
        } else if at_file_end && block_needs_trailing_paragraph(&last_kind) {
            // 插入表格/代码/图片等块且位于文件末尾：同一批次补一个空段落作为可编辑出口。
            let id = self.session.alloc_block_id();
            commands.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id,
                    kind: BlockKind::Paragraph,
                    text: String::new(),
                },
            });
        } else if !matches!(last_kind, BlockKind::Divider) {
            // 最后一条命令带 cursor hint；空 InsertText 不改变内容，只把光标放到粘贴末尾。
            commands.push(Command::InsertText {
                at: Cursor {
                    block: last_id,
                    offset: last_text_len,
                },
                text: String::new(),
            });
        }

        changed |= self.apply_and_report(commands);
        changed
    }
}

/// 从文件查看器复制 Markdown 文档时，剪贴板可能被额外包了一层无语言/`language`
/// 占位信息的代码围栏；如果围栏内部明显是一篇 Markdown 文档，粘贴时拆掉外层围栏，
/// 让标题/列表/表格等按 Markdown 结构解析，而不是整篇变成一个代码块。
fn unwrap_pasted_outer_markdown_fence(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let mut lines = trimmed.lines();
    let first = lines.next()?;
    let info = first.strip_prefix("```")?.trim();
    if !matches!(info, "" | "language") {
        return None;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let last_nonempty = lines.iter().rposition(|line| !line.trim().is_empty())?;
    if last_nonempty == 0 || lines[last_nonempty].trim() != "```" {
        return None;
    }
    let body = lines[1..last_nonempty].join("\n");
    if !looks_like_markdown_document(&body) {
        return None;
    }
    Some(body)
}

fn looks_like_markdown_document(body: &str) -> bool {
    let mut has_h1 = false;
    let mut has_structure = false;
    let mut has_blank_line = false;
    for line in body.lines() {
        let line = line.trim_start();
        if line.is_empty() {
            has_blank_line = true;
            continue;
        }
        if line.starts_with("# ") {
            has_h1 = true;
        }
        if line.starts_with("## ")
            || line.starts_with("- ")
            || line.starts_with("* ")
            || line.starts_with("> ")
            || line.starts_with('|')
            || line.starts_with("1. ")
            || line.contains("**")
            || line.contains('`')
        {
            has_structure = true;
        }
    }
    has_h1 && has_blank_line && has_structure
}

fn normalize_pasted_markdown(text: &str) -> String {
    unwrap_pasted_outer_markdown_fence(text).unwrap_or_else(|| text.to_owned())
}

fn block_needs_trailing_paragraph(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Table
            | BlockKind::CodeBlock { .. }
            | BlockKind::Image { .. }
            | BlockKind::Divider
            | BlockKind::MathBlock
    )
}

/// 按文档顺序归一化选区端点（anchor/focus 可逆序）。
fn ordered_selection(
    document: &karst_core::Document,
    selection: &Selection,
) -> Option<(Cursor, Cursor)> {
    let ai = document
        .blocks
        .iter()
        .position(|b| b.id == selection.anchor.block)?;
    let fi = document
        .blocks
        .iter()
        .position(|b| b.id == selection.focus.block)?;
    let ordered = ai < fi || (ai == fi && selection.anchor.offset <= selection.focus.offset);
    if ordered {
        Some((selection.anchor, selection.focus))
    } else {
        Some((selection.focus, selection.anchor))
    }
}

/// 单个块的 Markdown 源码（不含 frontmatter；去掉 `serialize_body` 追加的末尾换行）。
fn markdown_for_block(block: &Block) -> String {
    let mut out = karst_markdown::serialize_body(std::slice::from_ref(block));
    if out.ends_with('\n') {
        out.pop();
    }
    if out == karst_markdown::EMPTY_PARAGRAPH_MARKER {
        out.clear();
    }
    out
}
