//! 独立图片块识别规则。

use crate::inline::{InlineRunKind, parse_inline};

/// 若段落源码恰好是一张独立图片，返回 `(url, alt)`。
///
/// 仅当整段解析结果只有一个图片 run 时成立；与文字混排的图片仍留在 Paragraph
/// 的行内 run 中。
pub(crate) fn standalone_image(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    // 快速拒绝：普通段落不以 `![` 开头，避免对每个段落重复做行内解析（10k 块基准回退）。
    if !trimmed.starts_with("![") || !trimmed.ends_with(')') || trimmed.contains('\n') {
        return None;
    }
    let source_len = trimmed.chars().count();
    let runs = parse_inline(trimmed);
    let mut meaningful = runs
        .iter()
        .filter(|run| !run.text.is_empty() || run.kind == InlineRunKind::Image);
    let run = meaningful.next()?;
    if meaningful.next().is_some() {
        return None;
    }
    if run.kind != InlineRunKind::Image {
        return None;
    }
    let image = run.image.as_ref()?;
    if run.source_start != 0 || run.source_end != source_len {
        return None;
    }
    Some((image.url.clone(), image.alt.clone()))
}
