//! 轻量代码块语法高亮（M5；离线无 syntect 依赖时的自包含实现）。
//!
//! 仅做常见语言的词法级着色：注释、字符串、数字、关键字/字面量；不做语法树分析。
//! 颜色复用当前主题 token（关键字 accent / 字符串 warning / 注释 text.secondary /
//! 数字 accent），保证亮暗主题可读。未知语言按 C-like 通用规则着色。

use std::ops::Range;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Galley};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    Rust,
    Python,
    Js,
    Json,
    Shell,
    CLike,
    Generic,
}

fn profile_for(lang: Option<&str>) -> Profile {
    let Some(lang) = lang else {
        return Profile::Generic;
    };
    match lang.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => Profile::Rust,
        "python" | "py" => Profile::Python,
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" => Profile::Js,
        "json" => Profile::Json,
        "sh" | "bash" | "shell" | "zsh" => Profile::Shell,
        "c" | "cpp" | "c++" | "cc" | "h" | "hpp" | "java" | "go" | "golang" | "cs" | "csharp"
        | "kt" | "kotlin" | "swift" => Profile::CLike,
        _ => Profile::Generic,
    }
}

fn keywords(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Rust => &[
            "fn", "let", "mut", "pub", "impl", "trait", "struct", "enum", "use", "mod", "match",
            "if", "else", "while", "for", "in", "loop", "return", "break", "continue", "where",
            "as", "crate", "self", "Self", "super", "unsafe", "async", "await", "move", "const",
            "static", "ref", "type", "dyn", "extern", "true", "false",
        ],
        Profile::Python => &[
            "def", "class", "import", "from", "as", "if", "elif", "else", "for", "while", "in",
            "return", "yield", "break", "continue", "pass", "with", "try", "except", "finally",
            "raise", "lambda", "True", "False", "None", "and", "or", "not", "is", "async", "await",
            "global", "nonlocal",
        ],
        Profile::Js => &[
            "function",
            "const",
            "let",
            "var",
            "if",
            "else",
            "for",
            "while",
            "do",
            "switch",
            "case",
            "break",
            "continue",
            "return",
            "class",
            "extends",
            "new",
            "this",
            "import",
            "export",
            "from",
            "default",
            "async",
            "await",
            "try",
            "catch",
            "finally",
            "throw",
            "typeof",
            "instanceof",
            "in",
            "of",
            "null",
            "undefined",
            "true",
            "false",
            "interface",
            "type",
            "enum",
            "public",
            "private",
            "protected",
            "readonly",
            "implements",
        ],
        Profile::Json => &["true", "false", "null"],
        Profile::Shell => &[
            "if", "then", "else", "fi", "for", "in", "do", "done", "while", "case", "esac",
            "function", "echo", "export", "local", "return", "exit",
        ],
        Profile::CLike => &[
            "int",
            "char",
            "void",
            "if",
            "else",
            "for",
            "while",
            "do",
            "switch",
            "case",
            "break",
            "continue",
            "return",
            "struct",
            "typedef",
            "static",
            "const",
            "unsigned",
            "signed",
            "long",
            "short",
            "float",
            "double",
            "class",
            "public",
            "private",
            "protected",
            "namespace",
            "using",
            "template",
            "typename",
            "new",
            "delete",
            "true",
            "false",
            "nullptr",
            "auto",
            "fn",
            "let",
            "var",
            "func",
            "package",
            "import",
            "interface",
            "range",
            "go",
            "defer",
            "select",
            "chan",
            "map",
            "nil",
        ],
        Profile::Generic => &[
            "if", "else", "for", "while", "return", "fn", "function", "let", "const", "var",
            "true", "false", "null", "None", "class", "def", "import", "from",
        ],
    }
}

fn has_hash_comment(profile: Profile) -> bool {
    matches!(profile, Profile::Python | Profile::Shell)
}
fn has_slash_comment(profile: Profile) -> bool {
    matches!(
        profile,
        Profile::Rust | Profile::Js | Profile::CLike | Profile::Generic
    )
}
fn string_quotes(profile: Profile) -> &'static [char] {
    match profile {
        Profile::Python => &['"', '\''],
        Profile::Shell => &['"', '\''],
        Profile::Json => &['"'],
        Profile::Js => &['"', '\'', '`'],
        _ => &['"', '\''],
    }
}

/// 把代码文本切分为覆盖全文的 byte 范围 token（相邻同类型片段可合并）。
pub(crate) fn tokenize_code(text: &str, lang: Option<&str>) -> Vec<(Range<usize>, TokenKind)> {
    let profile = profile_for(lang);
    let keywords = keywords(profile);
    let quotes = string_quotes(profile);
    let bytes = text.as_bytes();
    let mut out: Vec<(Range<usize>, TokenKind)> = Vec::new();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    let flush_plain = |out: &mut Vec<(Range<usize>, TokenKind)>, start: usize, end: usize| {
        if start < end {
            out.push((start..end, TokenKind::Plain));
        }
    };

    while i < bytes.len() {
        let rest = &text[i..];

        // 注释
        let comment_len = if (has_hash_comment(profile) && rest.starts_with('#'))
            || (has_slash_comment(profile) && rest.starts_with("//"))
        {
            Some(rest.find('\n').unwrap_or(rest.len()))
        } else if has_slash_comment(profile) && rest.starts_with("/*") {
            Some(rest.find("*/").map(|p| p + 2).unwrap_or(rest.len()))
        } else {
            None
        };
        if let Some(len) = comment_len {
            flush_plain(&mut out, plain_start, i);
            out.push((i..i + len, TokenKind::Comment));
            i += len;
            plain_start = i;
            continue;
        }

        // 字符串
        let ch = rest.chars().next().unwrap_or('\0');
        if quotes.contains(&ch) {
            // Python 三引号
            let triple = profile == Profile::Python
                && (rest.starts_with("\"\"\"") || rest.starts_with("'''"));
            let quote_len = if triple { 3 } else { ch.len_utf8() };
            let mut j = i + quote_len;
            let mut closed = false;
            while j < bytes.len() {
                if triple {
                    if text[j..].starts_with(&rest[..quote_len]) {
                        j += quote_len;
                        closed = true;
                        break;
                    }
                } else if text[j..].starts_with(ch) {
                    j += ch.len_utf8();
                    closed = true;
                    break;
                } else if text[j..].starts_with('\\') {
                    j += 1;
                    if j < bytes.len() {
                        let next = text[j..].chars().next().map(char::len_utf8).unwrap_or(1);
                        j += next;
                    }
                    continue;
                }
                if !triple && text[j..].starts_with('\n') {
                    break;
                }
                let next = text[j..].chars().next().map(char::len_utf8).unwrap_or(1);
                j += next;
            }
            // 未闭合的普通字符串：只着到行尾/文件尾；三引号可到文件尾。
            let _ = closed;
            flush_plain(&mut out, plain_start, i);
            out.push((i..j, TokenKind::String));
            i = j;
            plain_start = i;
            continue;
        }

        // 数字
        if ch.is_ascii_digit()
            && (i == 0
                || !text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_'))
        {
            let mut j = i + 1;
            while j < bytes.len() {
                let c = text[j..].chars().next().unwrap_or('\0');
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            flush_plain(&mut out, plain_start, i);
            out.push((i..j, TokenKind::Number));
            i = j;
            plain_start = i;
            continue;
        }

        // 标识符/关键字
        if ch.is_alphabetic() || ch == '_' {
            let mut j = i + ch.len_utf8();
            while j < bytes.len() {
                let c = text[j..].chars().next().unwrap_or('\0');
                if c.is_alphanumeric() || c == '_' {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            let word = &text[i..j];
            if keywords.contains(&word) {
                flush_plain(&mut out, plain_start, i);
                out.push((i..j, TokenKind::Keyword));
                plain_start = j;
            }
            i = j;
            continue;
        }

        i += ch.len_utf8();
    }
    flush_plain(&mut out, plain_start, bytes.len());
    out
}

/// 生成带语法着色的代码 LayoutJob（与普通 `layout_galley` 使用相同字体/行高/折行宽度）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn highlighted_code_galley(
    ctx: &egui::Context,
    text: &str,
    lang: Option<&str>,
    font_id: FontId,
    line_height: f32,
    max_width: f32,
    default_color: Color32,
    keyword_color: Color32,
    string_color: Color32,
    comment_color: Color32,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(1.0);
    let mut push = |text: &str, color: Color32| {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color,
                line_height: Some(line_height),
                ..Default::default()
            },
        );
    };
    for (range, kind) in tokenize_code(text, lang) {
        let color = match kind {
            TokenKind::Plain => default_color,
            TokenKind::Keyword => keyword_color,
            TokenKind::String => string_color,
            TokenKind::Comment => comment_color,
            TokenKind::Number => keyword_color,
        };
        if range.start < range.end && range.end <= text.len() {
            push(&text[range], color);
        }
    }
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored<'a>(text: &'a str, lang: Option<&str>, kind: TokenKind) -> Vec<&'a str> {
        tokenize_code(text, lang)
            .into_iter()
            .filter(|(_, k)| *k == kind)
            .map(|(range, _)| &text[range])
            .collect()
    }

    #[test]
    fn rust_tokens_cover_comments_strings_numbers_keywords() {
        let code = "fn main() {\n    let x = \"hi\"; // comment\n    let n = 42;\n}";
        let tokens = tokenize_code(code, Some("rust"));
        assert_eq!(
            tokens
                .iter()
                .map(|(r, _)| &code[r.clone()])
                .collect::<String>(),
            code
        );
        let keywords = colored(code, Some("rust"), TokenKind::Keyword);
        assert!(keywords.contains(&"fn"));
        assert!(keywords.contains(&"let"));
        assert_eq!(
            colored(code, Some("rust"), TokenKind::String),
            vec!["\"hi\""]
        );
        assert_eq!(colored(code, Some("rust"), TokenKind::Number), vec!["42"]);
        assert_eq!(
            colored(code, Some("rust"), TokenKind::Comment),
            vec!["// comment"]
        );
    }

    #[test]
    fn python_and_unknown_language_tokens() {
        let code = "def f(): # note\n    return \"x\"\n";
        assert_eq!(
            colored(code, Some("py"), TokenKind::Comment),
            vec!["# note"]
        );
        assert!(colored(code, Some("py"), TokenKind::Keyword).contains(&"def"));
        assert_eq!(colored(code, Some("py"), TokenKind::String), vec!["\"x\""]);

        let unknown = "if x { return \"y\"; } // c";
        let tokens = tokenize_code(unknown, None);
        assert_eq!(
            tokens
                .iter()
                .map(|(r, _)| &unknown[r.clone()])
                .collect::<String>(),
            unknown
        );
        assert!(colored(unknown, None, TokenKind::Keyword).contains(&"if"));
        assert_eq!(colored(unknown, None, TokenKind::Comment), vec!["// c"]);
    }

    #[test]
    fn empty_code_produces_no_tokens() {
        assert!(tokenize_code("", Some("rust")).is_empty());
    }
}
