//! 视口坐标换算与命中测试。

use egui::Pos2;
use karst_core::{BlockId, BlockKind, Cursor, visible_char_len};

use crate::hit_test::hit_test_galley;
use crate::render;
use crate::rendered;

use super::EditorView;

impl EditorView {
    /// 把 ScrollArea 的“相对内容坐标视口”转换为命中测试需要的屏幕坐标文本视口。
    ///
    /// `viewport.min.y` 是滚动偏移，而 `content_rect.top()` 已经随内容一起上移；
    /// 命中测试再按 `pointer.y - rect.top() + scroll_y` 换算内容坐标，因此这里必须
    /// 还原出屏幕上的可见视口，不能直接拿 `content_rect`。
    pub(crate) fn visible_text_rect(
        content_rect: egui::Rect,
        viewport: egui::Rect,
        layout_width: f32,
    ) -> egui::Rect {
        let text_left =
            render::column_left(content_rect.left(), content_rect.width(), layout_width);
        let text_right = text_left + layout_width;
        let top = content_rect.top() + viewport.min.y;
        let bottom = content_rect.top() + viewport.max.y;
        egui::Rect::from_min_max(egui::pos2(text_left, top), egui::pos2(text_right, bottom))
    }

    /// 指针命中：返回 `(光标, 点击的块是否就是当前行编辑块)`。
    ///
    /// - 当前活跃块使用源码布局，走 `hit_test_galley`（精确到源码字符间隙）；
    /// - 非活跃的行内/表格块使用渲染布局，经 `rendered_hit_test` 映射回源码偏移；
    /// - `Divider` / `CodeBlock` 始终使用源码布局命中（代码块内容本就按源码显示）。
    pub(crate) fn hit_test_pointer(
        &self,
        pointer: Pos2,
        text_rect: egui::Rect,
        content_rect: egui::Rect,
        scroll_y: f32,
        active: Option<BlockId>,
        ctx: &egui::Context,
    ) -> Option<(Cursor, bool)> {
        if !text_rect.contains(pointer) {
            return None;
        }
        let content_y = (pointer.y - text_rect.top()) + scroll_y;
        let (block_id, block_top) = self.layout_cache.block_at_y(content_y)?;
        let block = self.block_by_id(block_id)?;
        let is_active = Some(block_id) == active;
        if !is_active
            && !(block.kind.is_divider() || matches!(block.kind, BlockKind::CodeBlock { .. }))
            && let Some(paint) = self.rendered_paints.get(&block_id)
        {
            let block_pos = egui::pos2(text_rect.left(), content_rect.top() + block_top);
            if let Some(offset) = rendered::rendered_hit_test(block, paint, pointer, block_pos) {
                return Some((
                    Cursor {
                        block: block_id,
                        offset: offset.min(visible_char_len(&block.text)),
                    },
                    false,
                ));
            }
        }
        let mut cursor = hit_test_galley(
            pointer,
            text_rect,
            scroll_y,
            self.session.document(),
            &self.layout_cache,
            ctx,
            &self.style,
        )?;
        if let Some(block) = self.block_by_id(cursor.block) {
            cursor.offset = cursor.offset.min(visible_char_len(&block.text));
        }
        Some((cursor, is_active))
    }
}

/// 若 `offset` 落在标准 Markdown 链接/自动链接的可点击文本内，返回目标 URL。
///
/// 支持 `[text](url)`（含嵌套括号）与 `<https://...>` 自动链接；不处理引用式链接。
pub(crate) fn link_target_at(block: &karst_core::Block, offset: usize) -> Option<String> {
    use karst_markdown::{InlineRunKind, InlineStyle, parse_inline};
    let runs = parse_inline(&block.text);
    let run = runs.iter().find(|run| {
        offset >= run.source_start
            && offset <= run.source_end
            && run.has_style(InlineStyle::LINK)
            && !matches!(run.kind, InlineRunKind::WikiLink | InlineRunKind::Image)
    })?;
    let chars: Vec<char> = block.text.chars().collect();
    let len = chars.len();
    // 自动链接：<https://...>（run 文本就是 URL，前后字符为 < >）
    if chars.get(run.source_start.saturating_sub(1)) == Some(&'<')
        && chars.get(run.source_end) == Some(&'>')
    {
        let target: String = chars[run.source_start.min(len)..run.source_end.min(len)]
            .iter()
            .collect();
        let target = target.trim();
        return (!target.is_empty()).then(|| target.to_owned());
    }
    // 行内链接：从 run 尾部找到 `](`（支持目标 URL 内成对括号与反斜杠转义）。
    let mut i = run.source_end.min(len);
    while i + 1 < len {
        if chars[i] == ']' && chars[i + 1] == '(' {
            let start = i + 2;
            let mut depth = 1i32;
            let mut j = start;
            while j < len {
                match chars[j] {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            let target: String = chars[start..j].iter().collect();
                            let target = target.trim();
                            return (!target.is_empty()).then(|| target.to_owned());
                        }
                    }
                    '\\' => j += 1,
                    _ => {}
                }
                j += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

/// 若 `offset` 落在行内 `#标签` run 内，返回不带 `#` 的标签名。
pub(crate) fn tag_at(block: &karst_core::Block, offset: usize) -> Option<String> {
    use karst_markdown::{InlineRunKind, parse_inline};
    let runs = parse_inline(&block.text);
    let run = runs.iter().find(|run| {
        run.kind == InlineRunKind::Tag && offset >= run.source_start && offset <= run.source_end
    })?;
    let tag = run.text.trim().trim_start_matches('#').trim();
    (!tag.is_empty()).then(|| tag.to_owned())
}

/// 光标/点击位置所在的“词”范围（字母/数字/下划线/连字符/CJK 连续段）。
pub(crate) fn word_range_at(text: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let offset = offset.min(len);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut start = offset;
    let mut end = offset;
    if offset < len && is_word(chars[offset]) {
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        while end < len && is_word(chars[end]) {
            end += 1;
        }
    } else if offset > 0 && is_word(chars[offset - 1]) {
        start = offset - 1;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        end = offset;
        while end < len && is_word(chars[end]) {
            end += 1;
        }
    }
    (start, end)
}

/// 若 `offset` 落在某个 Wikilink run 内，返回其目标笔记名（`[[目标|显示]]` 取「目标」）。
pub(crate) fn wikilink_target_at(block: &karst_core::Block, offset: usize) -> Option<String> {
    use karst_markdown::{InlineRunKind, parse_inline};
    let runs = parse_inline(&block.text);
    let run = runs.iter().find(|run| {
        run.kind == InlineRunKind::WikiLink
            && offset >= run.source_start
            && offset <= run.source_end
    })?;
    let chars: Vec<char> = block.text.chars().collect();
    let open = (0..run.source_start.saturating_sub(1))
        .rev()
        .find(|i| chars[*i] == '[' && chars[*i + 1] == '[')?;
    let label_start = open + 2;
    let label_end = (label_start..run.source_start)
        .find(|i| chars[*i] == '|')
        .unwrap_or(run.source_end)
        .min(chars.len());
    let target: String = chars[label_start..label_end].iter().collect();
    let target = target.trim();
    (!target.is_empty()).then(|| target.to_owned())
}

/// 若 `offset` 落在某个脚注引用 run 内，返回其 label。
pub(crate) fn footnote_label_at(block: &karst_core::Block, offset: usize) -> Option<String> {
    use karst_markdown::{InlineRunKind, parse_inline};
    let runs = parse_inline(&block.text);
    runs.iter()
        .find(|run| {
            run.kind == InlineRunKind::FootnoteRef
                && offset >= run.source_start
                && offset <= run.source_end
        })
        .map(|run| run.text.trim().to_owned())
        .filter(|label| !label.is_empty())
}
