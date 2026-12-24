//! 引用式链接定义行保留（`[ref]: url`）。
//!
//! pulldown-cmark 会消费引用定义而不产生事件；为了不丢数据并支持往返，这里扫描
//! 顶层定义行，把它们作为普通 Paragraph 保留（源文本原样保留）。

/// 扫描正文中的顶层引用式链接定义行（忽略围栏代码块/缩进代码）。
pub(crate) fn collect_reference_definitions(body: &str) -> Vec<String> {
    let mut defs = Vec::new();
    let mut fence: Option<&'static str> = None;
    for line in body.lines() {
        let trimmed_start = line.trim_start();
        if let Some(marker) = fence {
            if trimmed_start.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed_start.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if trimmed_start.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        if line.starts_with("    ") || line.starts_with('\t') {
            continue;
        }
        let trimmed = line.trim_start();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(close) = trimmed.find("]:") else {
            continue;
        };
        let label = &trimmed[1..close];
        let rest = trimmed[close + 2..].trim();
        if label.is_empty()
            || label.starts_with('^')
            || label.contains(['[', ']', '\n'])
            || rest.is_empty()
        {
            continue;
        }
        defs.push(line.trim_end().to_owned());
    }
    defs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_top_level_reference_definitions_only() {
        let body = "[ref]: https://example.com\n\n```\n[code]: x\n```\n\n[^1]: foot\n";
        let defs = collect_reference_definitions(body);
        assert_eq!(defs, vec!["[ref]: https://example.com".to_owned()]);
    }
}
