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
    /// 正在跳过的元素（script/style/noscript/隐藏元素）：记录标签名与同类嵌套深度。
    skip: Option<SkipState>,
    pre_depth: usize,
    list_stack: Vec<Option<u64>>,
    link_stack: Vec<String>,
}

#[derive(Clone, Debug)]
struct SkipState {
    tag: String,
    depth: usize,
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
                    if self.skip.is_none()
                        && self.pre_depth == 0
                        && self.list_stack.is_empty()
                        && let Some((tag, closing, attrs)) = split_tag(inner)
                        && tag == "table"
                        && !closing
                        && !attrs.trim_end().ends_with('/')
                        && let Some(table_end) = find_matching_table_end(html, end + 1)
                        && let Some(markdown) = convert_table_html(&html[i..=table_end])
                    {
                        self.block_break();
                        self.out.push_str(&markdown);
                        self.block_break();
                        i = table_end + 1;
                        text_start = i;
                        continue;
                    }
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
        if self.skip.is_some() || text.is_empty() {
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
        if self.skip.is_some() {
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

        if let Some(skip) = self.skip.as_mut() {
            if skip.tag == tag {
                if closing {
                    skip.depth = skip.depth.saturating_sub(1);
                    if skip.depth == 0 {
                        self.skip = None;
                    }
                } else if !self_closing {
                    skip.depth += 1;
                }
            }
            return;
        }

        // 丢弃 script/style/noscript 内容，以及 display:none / aria-hidden 的隐藏元素。
        if !closing
            && !self_closing
            && (matches!(tag.as_str(), "script" | "style" | "noscript") || is_hidden_element(attrs))
        {
            self.skip = Some(SkipState { tag, depth: 1 });
            return;
        }
        if closing && matches!(tag.as_str(), "script" | "style" | "noscript") {
            return;
        }

        match tag.as_str() {
            "br" => self.out.push('\n'),
            "hr" => {
                self.block_break();
                self.out.push_str("---");
                self.block_break();
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "table"
            | "figure" | "figcaption" => {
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
                    let href = attr_value(attrs, "href")
                        .map(|url| sanitize_url(&url, UrlKind::Link))
                        .unwrap_or_default();
                    self.link_stack.push(href);
                }
            }
            "img" if !closing => {
                let src = attr_value(attrs, "src")
                    .map(|url| sanitize_url(&url, UrlKind::Image))
                    .unwrap_or_default();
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

fn split_tag(inner: &str) -> Option<(String, bool, &str)> {
    let inner = inner.trim();
    if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
        return None;
    }
    let closing = inner.starts_with('/');
    let body = inner.trim_start_matches('/').trim_start();
    let mut parts = body.splitn(2, char::is_whitespace);
    let raw_name = parts.next()?;
    let tag = raw_name.trim_end_matches('/').to_ascii_lowercase();
    if tag.is_empty() {
        return None;
    }
    let attrs = parts.next().unwrap_or("");
    Some((tag, closing, attrs))
}

fn find_matching_table_end(html: &str, from: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = from;
    while let Some(rel) = html[i..].find('<') {
        let start = i + rel;
        let Some((end, inner)) = parse_tag(html, start) else {
            i = start + 1;
            continue;
        };
        if let Some((tag, closing, _)) = split_tag(inner)
            && tag == "table"
        {
            if closing {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(end);
                }
            } else {
                depth += 1;
            }
        }
        i = end + 1;
    }
    None
}

fn convert_table_html(table_html: &str) -> Option<String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Option<Vec<String>> = None;
    let mut cell_start: Option<usize> = None;
    let mut cell_colspan = 1usize;
    let mut cell_nested_tables = 0usize;
    let mut caption: Option<String> = None;
    let mut caption_start: Option<usize> = None;
    let mut pos = 0usize;

    let finish_cell = |current_row: &mut Option<Vec<String>>,
                       html: &str,
                       start: usize,
                       end: usize,
                       colspan: usize| {
        let content = convert_cell_html(&html[start..end]);
        let row = current_row.get_or_insert_with(Vec::new);
        row.push(content);
        for _ in 1..colspan {
            row.push(String::new());
        }
    };

    while let Some(rel) = table_html[pos..].find('<') {
        let tag_start = pos + rel;
        let Some((tag_end, inner)) = parse_tag(table_html, tag_start) else {
            break;
        };
        let Some((name, closing, attrs)) = split_tag(inner) else {
            pos = tag_end + 1;
            continue;
        };
        if let Some(start) = caption_start {
            if closing && name == "caption" {
                let text = convert_cell_html(&table_html[start..tag_start]);
                if !text.is_empty() {
                    caption = Some(text);
                }
                caption_start = None;
            }
            pos = tag_end + 1;
            continue;
        }
        if let Some(start) = cell_start {
            if name == "table" {
                if closing {
                    cell_nested_tables = cell_nested_tables.saturating_sub(1);
                } else {
                    cell_nested_tables += 1;
                }
                pos = tag_end + 1;
                continue;
            }
            if cell_nested_tables == 0 && closing && (name == "td" || name == "th") {
                finish_cell(&mut current_row, table_html, start, tag_start, cell_colspan);
                cell_start = None;
                cell_colspan = 1;
            } else if cell_nested_tables == 0 && closing && name == "tr" {
                finish_cell(&mut current_row, table_html, start, tag_start, cell_colspan);
                cell_start = None;
                cell_colspan = 1;
                if let Some(row) = current_row.take()
                    && !row.is_empty()
                {
                    rows.push(row);
                }
            }
            pos = tag_end + 1;
            continue;
        }
        match (name.as_str(), closing) {
            ("caption", false) => caption_start = Some(tag_end + 1),
            ("tr", false) => {
                if let Some(row) = current_row.take()
                    && !row.is_empty()
                {
                    rows.push(row);
                }
                current_row = Some(Vec::new());
            }
            ("tr", true) => {
                if let Some(row) = current_row.take()
                    && !row.is_empty()
                {
                    rows.push(row);
                }
            }
            ("td" | "th", false) => {
                if current_row.is_none() {
                    current_row = Some(Vec::new());
                }
                cell_start = Some(tag_end + 1);
                cell_colspan = parse_colspan(attrs);
                cell_nested_tables = 0;
            }
            _ => {}
        }
        pos = tag_end + 1;
    }

    if let Some(start) = cell_start {
        finish_cell(
            &mut current_row,
            table_html,
            start,
            table_html.len(),
            cell_colspan,
        );
    }
    if let Some(row) = current_row.take()
        && !row.is_empty()
    {
        rows.push(row);
    }
    if rows.is_empty() {
        return None;
    }
    let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if max_cols == 0 {
        return None;
    }
    let mut out = String::new();
    if let Some(caption) = caption {
        out.push_str(&caption.replace("\\|", "|"));
        out.push_str("\n\n");
    }
    write_table_row(&mut out, &rows[0], max_cols);
    out.push('|');
    for _ in 0..max_cols {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows.iter().skip(1) {
        write_table_row(&mut out, row, max_cols);
    }
    while out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}

fn write_table_row(out: &mut String, row: &[String], max_cols: usize) {
    out.push('|');
    for col in 0..max_cols {
        out.push(' ');
        if let Some(cell) = row.get(col) {
            out.push_str(cell);
        }
        out.push_str(" |");
    }
    out.push('\n');
}

fn parse_colspan(attrs: &str) -> usize {
    attr_value(attrs, "colspan")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 20)
}

fn convert_cell_html(inner: &str) -> String {
    let markdown = html_to_markdown(inner);
    let mut flattened = String::new();
    for line in markdown.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !flattened.is_empty() {
            flattened.push(' ');
        }
        flattened.push_str(line);
    }
    flattened.replace('|', "\\|")
}

fn is_hidden_element(attrs: &str) -> bool {
    if let Some(style) = attr_value(attrs, "style") {
        for declaration in style.split(';') {
            if let Some((property, value)) = declaration.split_once(':')
                && property.trim().eq_ignore_ascii_case("display")
                && value.trim().eq_ignore_ascii_case("none")
            {
                return true;
            }
        }
    }
    attr_value(attrs, "aria-hidden").is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UrlKind {
    Link,
    Image,
}

/// 过滤危险 URL：`javascript:`/`vbscript:` 一律拒绝；`data:` 仅允许图片场景下的
/// `data:image/...`。危险 URL 返回空串（链接保留文本、图片降级为无输出）。
fn sanitize_url(url: &str, kind: UrlKind) -> String {
    let normalized: String = url
        .chars()
        .filter(|ch| !ch.is_ascii_control() && !ch.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let dangerous = normalized.starts_with("javascript:")
        || normalized.starts_with("vbscript:")
        || (normalized.starts_with("data:")
            && !(kind == UrlKind::Image && normalized.starts_with("data:image/")));
    if dangerous {
        String::new()
    } else {
        url.to_owned()
    }
}

/// 保守判断一段文本是否应按 HTML 转换（而不是 Markdown 解析）。
///
/// 规则：
/// - 去除前导空白后以块级 HTML 标签开头；或
/// - 正文中出现至少 2 个不同的块级 HTML 标签。
///
/// 行内标签（如 `<span>`）、Markdown 引用 `>`、`a < b` 与 `<https://...>`
/// 自动链接均不算 HTML，继续走 Markdown 路径。
pub fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    if let Some((name, closing, _)) = tag_at(trimmed, 0)
        && !closing
        && is_block_tag(&name)
    {
        return true;
    }
    let mut seen: Vec<String> = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if body[i..].starts_with("<!--") {
            let Some(end) = body[i + 4..].find("-->") else {
                break;
            };
            i = i + 4 + end + 3;
            continue;
        }
        if body[i..].starts_with("<!") || body[i..].starts_with("<?") {
            let Some(end) = body[i..].find('>') else {
                break;
            };
            i += end + 1;
            continue;
        }
        if let Some((name, closing, end)) = tag_at(body, i) {
            if !closing && is_block_tag(&name) && !seen.iter().any(|known| known == &name) {
                seen.push(name);
                if seen.len() >= 2 {
                    return true;
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    false
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "p"
            | "article"
            | "section"
            | "main"
            | "header"
            | "html"
            | "body"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "table"
            | "ul"
            | "ol"
            | "blockquote"
            | "pre"
            | "figure"
            | "figcaption"
    )
}

/// 解析 `<tag ...>` 起始标签名，返回 `(小写标签名, 是否闭合标签, 标签起点后的扫描位置)`。
fn tag_at(html: &str, start: usize) -> Option<(String, bool, usize)> {
    let bytes = html.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }
    let mut i = start + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let next = bytes.get(i).copied().unwrap_or(b'>');
    if !(next.is_ascii_whitespace() || next == b'>' || next == b'/') {
        return None;
    }
    let name = html[name_start..i].to_ascii_lowercase();
    Some((name, closing, i))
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
    fn drops_noscript_and_hidden_elements() {
        let html = r#"<p>visible</p><noscript>noscript-secret</noscript><div style="display: none"><span>hidden-secret</span><p>nested</p>tail</div><div aria-hidden="true">aria-secret</div><p>after</p>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("visible"), "md={md}");
        assert!(md.contains("after"), "md={md}");
        assert!(!md.contains("noscript-secret"), "md={md}");
        assert!(!md.contains("hidden-secret"), "md={md}");
        assert!(!md.contains("nested"), "md={md}");
        assert!(!md.contains("tail"), "md={md}");
        assert!(!md.contains("aria-secret"), "md={md}");
    }

    #[test]
    fn dangerous_urls_are_filtered_but_safe_links_and_images_survive() {
        let html = r#"<a href="javascript:alert(1)" onclick="evil()">click</a><a href="java
script:alert(2)">obfuscated</a><a href="data:text/html,<script>x</script>">data-link</a><a href="https://example.com/a?b=1">safe</a><img src="javascript:alert(3)" alt="bad"><img src="data:image/png;base64,AAAA" alt="good"><img src="attachments/a.png" alt="local">"#;
        let md = html_to_markdown(html);
        assert!(!md.contains("javascript:"), "md={md}");
        assert!(!md.contains("alert(1)"), "md={md}");
        assert!(!md.contains("alert(2)"), "md={md}");
        assert!(!md.contains("data:text/html"), "md={md}");
        assert!(!md.contains("onclick"), "md={md}");
        assert!(!md.contains("evil()"), "md={md}");
        assert!(md.contains("click"), "链接文本应保留: md={md}");
        assert!(md.contains("[safe](https://example.com/a?b=1)"), "md={md}");
        assert!(
            md.contains("![good](data:image/png;base64,AAAA)"),
            "md={md}"
        );
        assert!(md.contains("![local](attachments/a.png)"), "md={md}");
        assert!(!md.contains("![bad]"), "危险图片 src 应降级: md={md}");
    }

    #[test]
    fn looks_like_html_is_conservative() {
        assert!(looks_like_html("<div>content</div>"));
        assert!(looks_like_html("  <h1>Title</h1>"));
        assert!(looks_like_html("# Title\n\n<section>x</section><p>y</p>"));
        assert!(!looks_like_html("> a markdown quote"));
        assert!(!looks_like_html("a < b > c"));
        assert!(!looks_like_html("<https://example.com>"));
        assert!(!looks_like_html("inline <span>html</span>"));
        assert!(!looks_like_html("# plain markdown\n\n- item"));
        assert!(!looks_like_html(""));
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

    #[test]
    fn converts_html_table_to_markdown_table() {
        let html = r#"<table><thead><tr><th>名称</th><th>值</th></tr></thead><tbody><tr><td>A</td><td>1</td></tr><tr><td>B</td><td>2</td></tr></tbody></table>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("| 名称 | 值 |"), "md={md}");
        assert!(md.contains("| --- | --- |"), "md={md}");
        assert!(md.contains("| A | 1 |"), "md={md}");
        assert!(md.contains("| B | 2 |"), "md={md}");
        let blocks = crate::parse_fragment(&md);
        assert_eq!(blocks.len(), 1, "blocks={blocks:?}");
        assert_eq!(blocks[0].kind, karst_core::BlockKind::Table);
    }

    #[test]
    fn table_cells_support_inline_markdown_and_escape_pipes() {
        let html = r#"<table><tr><th>H</th></tr><tr><td><strong>bold</strong> <a href="https://example.com">link</a></td></tr><tr><td>a | b</td></tr></table>"#;
        let md = html_to_markdown(html);
        assert!(
            md.contains("| **bold** [link](https://example.com) |"),
            "md={md}"
        );
        assert!(md.contains("| a \\| b |"), "md={md}");
    }

    #[test]
    fn table_with_caption_colspan_and_br() {
        let html = r#"<table><caption>说明</caption><tr><th>列一</th><th>列二</th></tr><tr><td colspan="2">跨列<br>换行</td></tr></table>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("说明\n\n| 列一 | 列二 |"), "md={md}");
        assert!(md.contains("| --- | --- |"), "md={md}");
        assert!(md.contains("| 跨列 换行 |  |"), "md={md}");
    }

    #[test]
    fn table_with_paragraphs_and_nested_formatting_flattens_cells() {
        let html =
            r#"<table><tr><td><p>第一段</p><p>第二段</p></td><td><code>x</code></td></tr></table>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("| 第一段 第二段 | `x` |"), "md={md}");
    }
}
