//! HTML 片段 → Markdown 的保守转换（M4 HTML 粘贴）。
//!
//! 目标不是完整 HTML 渲染，而是把常见富文本剪贴板内容转换为可编辑的 Markdown：
//! 支持标题、段落、粗体/斜体/删除线、行内代码、代码块、链接、图片、列表、引用、
//! 分隔线、换行；未知标签只剥离标签保留文本，`script`/`style` 内容丢弃，不执行
//! 任何 HTML。无法识别的结构仍以文本保留，避免粘贴丢内容。

/// 把 HTML 片段转换为 Markdown 文本。
pub fn html_to_markdown(html: &str) -> String {
    let mut converter = Converter::default();
    converter.run(html);
    converter.finish()
}

#[derive(Default)]
struct Converter {
    out: String,
    skip_depth: usize,
    pre_depth: usize,
    list_stack: Vec<Option<u64>>,
    link_stack: Vec<String>,
}

impl Converter {
    fn run(&mut self, html: &str) {
        let bytes = html.as_bytes();
        let mut i = 0usize;
        let mut text_start = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'<' {
                if i > text_start {
                    self.push_text(&html[text_start..i]);
                }
                if let Some((end, inner)) = parse_tag(html, i) {
                    self.handle_tag(inner);
                    i = end + 1;
                } else {
                    // 不是合法标签：按字面文本保留 `<`
                    self.push_text("<");
                    i += 1;
                }
                text_start = i;
            } else {
                i += 1;
            }
        }
        if text_start < html.len() {
            self.push_text(&html[text_start..]);
        }
    }

    fn finish(mut self) -> String {
        while self.out.ends_with([' ', '\t', '\n']) {
            self.out.pop();
        }
        // 压缩超过两个连续换行，并保持段落间空行。
        let mut collapsed = String::with_capacity(self.out.len());
        let mut newlines = 0usize;
        for ch in self.out.chars() {
            if ch == '\n' {
                newlines += 1;
                if newlines <= 2 {
                    collapsed.push(ch);
                }
            } else {
                newlines = 0;
                collapsed.push(ch);
            }
        }
        collapsed.trim().to_owned()
    }

    fn push_text(&mut self, text: &str) {
        if self.skip_depth > 0 || text.is_empty() {
            return;
        }
        let decoded = decode_entities(text);
        let mut pending_space = false;
        for ch in decoded.chars() {
            if ch.is_whitespace() {
                pending_space = true;
                continue;
            }
            if pending_space {
                let at_line_start = self.out.is_empty() || self.out.ends_with('\n');
                if !at_line_start && !self.out.ends_with(' ') {
                    self.out.push(' ');
                }
                pending_space = false;
            }
            self.out.push(ch);
        }
        if pending_space && !self.out.is_empty() && !self.out.ends_with('\n') {
            // 保留标签之间的分隔空格（例如 `<b>a</b> <i>b</i>`）。
            if let Some(next) = text.chars().next_back()
                && next.is_whitespace()
            {
                self.out.push(' ');
            }
        }
    }

    fn block_break(&mut self) {
        if self.skip_depth > 0 {
            return;
        }
        while self.out.ends_with([' ', '\t']) {
            self.out.pop();
        }
        if self.out.is_empty() {
            return;
        }
        if !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        if !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn handle_tag(&mut self, inner: &str) {
        let inner = inner.trim();
        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            return;
        }
        let closing = inner.starts_with('/');
        let body = inner.trim_start_matches('/').trim();
        let mut parts = body.splitn(2, char::is_whitespace);
        let raw_name = parts.next().unwrap_or("");
        let tag = raw_name.trim_end_matches('/').to_ascii_lowercase();
        let attrs = parts.next().unwrap_or("");
        let self_closing = inner.ends_with('/')
            || matches!(
                tag.as_str(),
                "br" | "img" | "hr" | "meta" | "link" | "input"
            );

        if matches!(tag.as_str(), "script" | "style") {
            if closing {
                self.skip_depth = self.skip_depth.saturating_sub(1);
            } else if !self_closing {
                self.skip_depth += 1;
            }
            return;
        }
        if self.skip_depth > 0 {
            return;
        }

        match tag.as_str() {
            "br" => self.out.push('\n'),
            "hr" => {
                self.block_break();
                self.out.push_str("---");
                self.block_break();
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "table" => {
                self.block_break();
            }
            "tr" => {
                if !self.out.ends_with('\n') && !self.out.is_empty() {
                    self.out.push('\n');
                }
            }
            "td" | "th" => {
                if !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                    self.out.push(' ');
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if closing {
                    self.block_break();
                } else {
                    self.block_break();
                    let level = tag[1..].parse::<usize>().unwrap_or(1).clamp(1, 6);
                    for _ in 0..level {
                        self.out.push('#');
                    }
                    self.out.push(' ');
                }
            }
            "strong" | "b" => self.out.push_str("**"),
            "em" | "i" => self.out.push('*'),
            "del" | "s" | "strike" => self.out.push_str("~~"),
            "code" if self.pre_depth == 0 => self.out.push('`'),
            "pre" => {
                if closing {
                    self.pre_depth = self.pre_depth.saturating_sub(1);
                    if !self.out.ends_with('\n') {
                        self.out.push('\n');
                    }
                    self.out.push_str("```");
                    self.block_break();
                } else {
                    self.pre_depth += 1;
                    self.block_break();
                    self.out.push_str("```\n");
                }
            }
            "blockquote" => {
                if closing {
                    self.block_break();
                } else {
                    self.block_break();
                    self.out.push_str("> ");
                }
            }
            "ul" => {
                if closing {
                    self.list_stack.pop();
                    self.block_break();
                } else {
                    self.block_break();
                    self.list_stack.push(None);
                }
            }
            "ol" => {
                if closing {
                    self.list_stack.pop();
                    self.block_break();
                } else {
                    self.block_break();
                    let start = attr_value(attrs, "start")
                        .and_then(|value| value.parse::<u64>().ok())
                        .unwrap_or(1);
                    self.list_stack.push(Some(start));
                }
            }
            "li" => {
                if closing {
                    if !self.out.ends_with('\n') {
                        self.out.push('\n');
                    }
                } else {
                    if !self.out.is_empty() && !self.out.ends_with('\n') {
                        self.out.push('\n');
                    }
                    match self.list_stack.last_mut() {
                        Some(Some(counter)) => {
                            let n = *counter;
                            *counter += 1;
                            self.out.push_str(&format!("{n}. "));
                        }
                        _ => self.out.push_str("- "),
                    }
                }
            }
            "a" => {
                if closing {
                    let href = self.link_stack.pop().unwrap_or_default();
                    if href.is_empty() {
                        self.out.push(']');
                    } else {
                        self.out.push(']');
                        self.out.push('(');
                        self.out.push_str(&escape_destination(&href));
                        self.out.push(')');
                    }
                } else {
                    self.out.push('[');
                    self.link_stack
                        .push(attr_value(attrs, "href").unwrap_or_default());
                }
            }
            "img" if !closing => {
                let src = attr_value(attrs, "src").unwrap_or_default();
                let alt = attr_value(attrs, "alt").unwrap_or_default();
                if !src.is_empty() {
                    self.out.push_str("![");
                    self.out.push_str(&escape_label(&alt));
                    self.out.push_str("](");
                    self.out.push_str(&escape_destination(&src));
                    self.out.push(')');
                }
            }
            _ => {
                // 未知标签：剥离标签本身，保留内部文本。
            }
        }
    }
}

fn parse_tag(html: &str, start: usize) -> Option<(usize, &str)> {
    let bytes = html.as_bytes();
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some((i, &html[start + 1..i]));
        }
        i += 1;
    }
    None
}

fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let key = &attrs[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let value = &attrs[start..i.min(attrs.len())];
            i = (i + 1).min(attrs.len());
            value
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[start..i]
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(decode_entities(value));
        }
    }
    None
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(semi) = after.find(';').filter(|semi| *semi <= 10) {
            let entity = &after[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

fn escape_label(label: &str) -> String {
    label.replace('\\', "\\\\").replace(']', "\\]")
}

fn escape_destination(url: &str) -> String {
    let url = url.trim();
    if url.contains(char::is_whitespace) || url.contains('(') || url.contains(')') {
        format!("<{url}>")
    } else {
        url.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_common_rich_text_to_markdown() {
        let html = r#"<h1>Title</h1><p>Hello <strong>bold</strong> and <a href="https://example.com">link</a>.</p><ul><li>one</li><li>two</li></ul>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("# Title"), "md={md}");
        assert!(md.contains("**bold**"), "md={md}");
        assert!(md.contains("[link](https://example.com)"), "md={md}");
        assert!(md.contains("- one"), "md={md}");
        assert!(md.contains("- two"), "md={md}");
    }

    #[test]
    fn decodes_entities_and_drops_script_content() {
        let html = "<p>a &amp; b &lt; c &#39;d&#39;</p><script>alert('x')</script><p>tail</p>";
        let md = html_to_markdown(html);
        assert!(md.contains("a & b < c 'd'"), "md={md}");
        assert!(md.contains("tail"), "md={md}");
        assert!(!md.contains("alert"), "md={md}");
    }

    #[test]
    fn unknown_tags_keep_inner_text_and_images_are_preserved() {
        let html = r#"<custom>keep me</custom><img src="attachments/a.png" alt="图"><ol start="3"><li>third</li></ol>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("keep me"), "md={md}");
        assert!(md.contains("![图](attachments/a.png)"), "md={md}");
        assert!(md.contains("3. third"), "md={md}");
    }

    #[test]
    fn code_blocks_and_inline_code_convert() {
        let html = "<p>run <code>cargo test</code></p><pre><code>fn main() {}</code></pre>";
        let md = html_to_markdown(html);
        assert!(md.contains("`cargo test`"), "md={md}");
        assert!(md.contains("```"), "md={md}");
        assert!(md.contains("fn main() {}"), "md={md}");
        assert!(
            !md.contains("`fn main() {}`"),
            "pre 内 code 不应再包裹反引号: md={md}"
        );
    }
}
