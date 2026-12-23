//! 视口坐标换算与命中测试。

use egui::Pos2;
use karst_core::{BlockId, BlockKind, Cursor};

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
                        offset,
                    },
                    false,
                ));
            }
        }
        let cursor = hit_test_galley(
            pointer,
            text_rect,
            scroll_y,
            self.session.document(),
            &self.layout_cache,
            ctx,
            &self.style,
        )?;
        Some((cursor, is_active))
    }
}
