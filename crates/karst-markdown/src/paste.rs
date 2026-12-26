//! 剪贴板 Markdown 文本的保守判定与归一化辅助。

/// 单层围栏代码块（首行以 ``` 开头、最后一个非空行是 ```）。
pub fn is_single_fenced_block(markdown: &str) -> bool {
    let trimmed = markdown.trim();
    let mut lines = trimmed.lines();
    let Some(first) = lines.next() else {
        return false;
    };
    if !first.trim_start().starts_with("```") {
        return false;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let Some(last) = lines.iter().rposition(|line| !line.trim().is_empty()) else {
        return false;
    };
    last > 0 && lines[last].trim() == "```"
}

/// 文本是否具有 Markdown 文档的明显结构（H1 + 空行 + 标题/列表/强调/行内代码）。
pub fn looks_like_markdown_document(text: &str) -> bool {
    let mut has_h1 = false;
    let mut has_structure = false;
    let mut has_blank_line = false;
    for line in text.lines() {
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

/// 剪贴板内容若被单层空语言/`language` 占位代码围栏包裹、且内部是 Markdown 文档，
/// 返回拆掉外层围栏后的正文；否则返回 `None`。
pub fn unwrap_outer_markdown_fence(text: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_fence_detection_handles_multiline_body() {
        assert!(is_single_fenced_block("```\n# A\n\n- a\n```"));
        assert!(is_single_fenced_block("```text\nx\n```"));
        assert!(!is_single_fenced_block("# A\n\n- a"));
        assert!(!is_single_fenced_block("```\n# A\n\n- a"));
        assert!(!is_single_fenced_block("```\n# A\n```\ntrailing"));
    }

    #[test]
    fn markdown_document_detection_rejects_plain_code() {
        assert!(looks_like_markdown_document("# 标题\n\n## 小节\n\n- 项\n"));
        assert!(!looks_like_markdown_document("fn main() {}"));
        assert!(!looks_like_markdown_document("# only heading\n"));
    }

    #[test]
    fn outer_placeholder_fence_unwraps_only_markdown_documents() {
        let wrapped = "```language\n# 标题\n\n## 小节\n\n- 项\n```";
        assert!(unwrap_outer_markdown_fence(wrapped).is_some());
        assert!(unwrap_outer_markdown_fence("```rust\n# comment\n\nfn x() {}\n```").is_none());
        assert!(unwrap_outer_markdown_fence("```\n# 标题\n\n## 小节\n\n- 项\n").is_none());
    }
}
