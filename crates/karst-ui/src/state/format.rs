use karst_core::{BlockKind, Document, NoteSummary};
use karst_markdown::{inline_display, parse_inline};

/// frontmatter title 缺失时，从当前文档首个 Heading 或首个非空文本块推导显示标题。
pub(crate) fn derive_document_title(document: &Document) -> String {
    let heading = document
        .blocks
        .iter()
        .find(|block| matches!(block.kind, BlockKind::Heading(_)) && !block.text.trim().is_empty());
    let candidate = heading.or_else(|| {
        document.blocks.iter().find(|block| {
            !block.text.trim().is_empty()
                && !matches!(
                    block.kind,
                    BlockKind::CodeBlock { .. } | BlockKind::Table | BlockKind::Divider
                )
        })
    });
    let Some(block) = candidate else {
        return String::new();
    };
    let runs = parse_inline(&block.text);
    let (display, _) = inline_display(&runs, block.text.chars().count());
    let first_line = display.lines().next().unwrap_or("").trim();
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() > 80 {
        let mut title: String = chars[..80].iter().collect();
        title.push('…');
        title
    } else {
        first_line.to_owned()
    }
}

/// 按像素宽度截断文本，超出时追加省略号（用于顶栏标题与侧栏行）。
pub(crate) fn truncate_to_width(
    ctx: &egui::Context,
    text: &str,
    font_id: egui::FontId,
    max_width: f32,
) -> String {
    if text.is_empty() || max_width <= 0.0 {
        return String::new();
    }
    let width_of = |value: &str| {
        ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(value.to_owned(), font_id.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
    };
    if width_of(text) <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if width_of(&candidate) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut result: String = chars[..low].iter().collect();
    result.push('…');
    result
}

/// 本地可读时间（属性弹窗只读时间字段）：`YYYY-MM-DD HH:MM`。
pub(crate) fn format_local_datetime(dt: &chrono::DateTime<chrono::Utc>) -> String {
    dt.with_timezone(&chrono::Local)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

/// 相对时间标签。
pub(crate) fn relative_time_label(updated: chrono::DateTime<chrono::Utc>) -> String {
    let now = chrono::Utc::now();
    let secs = (now - updated).num_seconds().max(0);
    match secs {
        0..=59 => "刚刚".to_owned(),
        60..=3599 => format!("{} 分钟前", secs / 60),
        3600..=86399 => format!("{} 小时前", secs / 3600),
        86400..=172799 => "昨天".to_owned(),
        172800..=2591999 => format!("{} 天前", secs / 86400),
        _ => updated.format("%Y-%m-%d").to_string(),
    }
}

/// 按 `tags_filter` 过滤笔记列表（空 filter 返回全部）。
pub(crate) fn filter_notes_by_tags(
    notes: &[NoteSummary],
    tags_filter: &[String],
) -> Vec<NoteSummary> {
    if tags_filter.is_empty() {
        return notes.to_vec();
    }
    notes
        .iter()
        .filter(|n| tags_filter.iter().any(|t| n.tags.contains(t)))
        .cloned()
        .collect()
}

/// 搜索/命令面板展示标题：有笔记本时显示 `笔记本 / 标题`。
pub(crate) fn note_display_title(notebook: Option<&str>, title: &str) -> String {
    let title = if title.trim().is_empty() {
        "无标题笔记"
    } else {
        title.trim()
    };
    match notebook.filter(|name| !name.trim().is_empty()) {
        Some(notebook) => format!("{} / {title}", notebook.trim()),
        None => title.to_owned(),
    }
}
