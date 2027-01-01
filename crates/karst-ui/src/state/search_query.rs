//! 搜索框语法（M7d）：`@笔记本`、`#标签` 与剩余全文关键词。
//!
//! - 多个 `#标签` 为 AND；`@笔记本` 与 `#标签` 之间也是 AND；
//! - 名称含空格可用引号：`@"工作 项目"` / `#"标签 名"`；
//! - `@未分类` 匹配未归入任何笔记本的笔记；
//! - 剩余文字作为全文搜索关键词；仅有过滤器（无关键词）时直接按笔记元数据过滤。

use std::collections::BTreeSet;
use std::ops::Range;
use std::time::Instant;

use karst_core::{NoteId, NoteSummary, SearchHit};

use super::UiState;
use super::notebooks::UNFILED_NOTEBOOK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterKind {
    Notebook,
    Tag,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchQuery {
    /// 去掉 `@`/`#` 过滤 token 后的全文关键词（多个 token 以单空格连接）。
    pub keywords: String,
    pub notebooks: Vec<String>,
    pub tags: Vec<String>,
}

impl SearchQuery {
    pub(crate) fn parse(input: &str) -> Self {
        let chars: Vec<char> = input.chars().collect();
        let mut keywords: Vec<String> = Vec::new();
        let mut notebooks = Vec::new();
        let mut tags = Vec::new();
        for (start, end) in token_spans(&chars) {
            let raw: String = chars[start..end].iter().collect();
            let mut iter = raw.chars();
            let first = iter.next();
            let rest: String = iter.collect();
            match first {
                Some('@') => {
                    let value = unquote(&rest);
                    if !value.is_empty() {
                        notebooks.push(value);
                    }
                }
                Some('#') => {
                    let value = unquote(&rest);
                    if !value.is_empty() {
                        tags.push(value);
                    }
                }
                _ => keywords.push(raw),
            }
        }
        Self {
            keywords: keywords.join(" "),
            notebooks,
            tags,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.keywords.is_empty() && self.notebooks.is_empty() && self.tags.is_empty()
    }

    pub(crate) fn has_filters(&self) -> bool {
        !self.notebooks.is_empty() || !self.tags.is_empty()
    }

    /// 从查询字符串中移除一个 `@笔记本` / `#标签` 过滤器（保留其余关键词与过滤条件）。
    pub(crate) fn remove_filter(raw: &str, kind: FilterKind, value: &str) -> String {
        let mut parsed = Self::parse(raw);
        match kind {
            FilterKind::Notebook => parsed.notebooks.retain(|item| item != value),
            FilterKind::Tag => parsed.tags.retain(|item| item != value),
        }
        parsed.to_query_string()
    }

    fn to_query_string(&self) -> String {
        let quote = |value: &str| -> String {
            if value.chars().any(char::is_whitespace) {
                format!("\"{value}\"")
            } else {
                value.to_owned()
            }
        };
        let mut parts: Vec<String> = Vec::new();
        for notebook in &self.notebooks {
            parts.push(format!("@{}", quote(notebook)));
        }
        for tag in &self.tags {
            parts.push(format!("#{}", quote(tag)));
        }
        if !self.keywords.is_empty() {
            parts.push(self.keywords.clone());
        }
        parts.join(" ")
    }

    /// 笔记元数据是否满足 `@笔记本`（AND）、`#标签`（AND）条件。
    pub(crate) fn matches_note(&self, note: &NoteSummary) -> bool {
        let notebook_ok = self
            .notebooks
            .iter()
            .all(|wanted| match note.notebook.as_deref() {
                Some(name) => name == wanted,
                None => wanted == UNFILED_NOTEBOOK,
            });
        notebook_ok
            && self
                .tags
                .iter()
                .all(|wanted| note.tags.iter().any(|tag| tag == wanted))
    }
}

/// 末尾尚未输入完成的 `@`/`#` token（用于自动补全弹窗）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompletionToken {
    pub kind: FilterKind,
    /// `@`/`#` 后已输入的前缀（已去掉引号）。
    pub prefix: String,
    /// 该 token 在原查询中的 char 范围（含 `@`/`#` 与引号）。
    pub replace_chars: Range<usize>,
}

/// 返回输入末尾正在输入的过滤 token；末尾是空白、普通关键词、或已闭合引号时返回 `None`。
pub(crate) fn trailing_completion_token(input: &str) -> Option<CompletionToken> {
    let chars: Vec<char> = input.chars().collect();
    if chars.is_empty() || chars.last().is_some_and(|c| c.is_whitespace()) {
        return None;
    }
    let spans = token_spans(&chars);
    let (start, end) = *spans.last()?;
    if end != chars.len() {
        return None;
    }
    let raw: String = chars[start..end].iter().collect();
    let mut iter = raw.chars();
    let first = iter.next()?;
    let kind = match first {
        '@' => FilterKind::Notebook,
        '#' => FilterKind::Tag,
        _ => return None,
    };
    let rest: String = iter.collect();
    let prefix = if let Some(after_quote) = rest.strip_prefix('"') {
        if after_quote.ends_with('"') {
            // 引号已闭合：认为该过滤器输入完成，不再弹补全。
            return None;
        }
        after_quote.to_owned()
    } else {
        rest
    };
    Some(CompletionToken {
        kind,
        prefix,
        replace_chars: start..end,
    })
}

/// 把输入切成 token 的 char 范围；双引号内的空白不切分。
fn token_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        let mut in_quotes = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                in_quotes = !in_quotes;
                i += 1;
                continue;
            }
            if c.is_whitespace() && !in_quotes {
                break;
            }
            i += 1;
        }
        spans.push((start, i));
    }
    spans
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches('"').trim().to_owned()
}

impl UiState {
    /// 仅过滤器（无关键词）时，直接按 `note_list` 元数据生成结果列表。
    pub(crate) fn filtered_search_hits(&self, query: &SearchQuery) -> Vec<SearchHit> {
        self.note_list
            .iter()
            .filter(|note| query.matches_note(note))
            .map(|note| SearchHit {
                note_id: note.id.clone(),
                path: note.path.clone(),
                title: note.title.clone(),
                snippet: String::new(),
                score: 0.0,
            })
            .collect()
    }

    /// 带过滤条件的全文搜索白名单；没有 `@`/`#` 过滤时返回 `None`（不过滤）。
    pub(crate) fn allowed_note_ids(&self, query: &SearchQuery) -> Option<Vec<NoteId>> {
        if !query.has_filters() {
            return None;
        }
        Some(
            self.note_list
                .iter()
                .filter(|note| query.matches_note(note))
                .map(|note| note.id.clone())
                .collect(),
        )
    }

    /// `@`/`#` 自动补全候选：按前缀（不区分大小写）匹配，最多 8 个。
    ///
    /// 优先复用 `SidebarModel` 缓存中的唯一标签/笔记本列表，避免每次按键全量扫描 note_list。
    pub(crate) fn search_completion_candidates(
        &self,
        kind: FilterKind,
        prefix: &str,
    ) -> Vec<String> {
        let lower = prefix.to_lowercase();
        let matches = |name: &str| lower.is_empty() || name.to_lowercase().starts_with(&lower);
        let mut out: Vec<String> = Vec::new();
        match kind {
            FilterKind::Notebook => {
                if let Some(model) = &self.sidebar_model {
                    for name in &model.unique_notebooks {
                        if matches(name) {
                            out.push(name.clone());
                            if out.len() == 8 {
                                break;
                            }
                        }
                    }
                } else {
                    let mut names: BTreeSet<String> = BTreeSet::new();
                    names.insert(UNFILED_NOTEBOOK.to_owned());
                    for info in &self.notebook_list {
                        names.insert(info.name.clone());
                    }
                    for note in &self.note_list {
                        if let Some(notebook) = &note.notebook {
                            names.insert(notebook.clone());
                        }
                    }
                    out.extend(names.into_iter().filter(|name| matches(name)).take(8));
                }
            }
            FilterKind::Tag => {
                if let Some(model) = &self.sidebar_model {
                    for name in &model.unique_tags {
                        if matches(name) {
                            out.push(name.clone());
                            if out.len() == 8 {
                                break;
                            }
                        }
                    }
                } else {
                    let mut names: BTreeSet<String> = BTreeSet::new();
                    for note in &self.note_list {
                        for tag in &note.tags {
                            names.insert(tag.clone());
                        }
                    }
                    out.extend(names.into_iter().filter(|name| matches(name)).take(8));
                }
            }
        }
        out
    }

    /// 把末尾的 `@`/`#` token 替换为选中的补全名称并追加空格（名称含空格时加引号）。
    pub(crate) fn apply_search_completion(&mut self, token: &CompletionToken, name: &str) {
        let chars: Vec<char> = self.search_query.chars().collect();
        if token.replace_chars.end > chars.len() {
            return;
        }
        let mut new_query: String = chars[..token.replace_chars.start].iter().collect();
        new_query.push(match token.kind {
            FilterKind::Notebook => '@',
            FilterKind::Tag => '#',
        });
        if name.chars().any(char::is_whitespace) {
            new_query.push('"');
            new_query.push_str(name);
            new_query.push('"');
        } else {
            new_query.push_str(name);
        }
        new_query.push(' ');
        new_query.extend(chars[token.replace_chars.end..].iter());
        self.search_query = new_query;
        self.search_deadline = Some(Instant::now());
        self.pending_search_request_id = None;
        self.search_suggestion_selected = 0;
        self.search_completion_dismissed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use karst_core::{NoteId, NoteSummary};
    use std::path::PathBuf;

    fn note(title: &str, notebook: Option<&str>, tags: &[&str]) -> NoteSummary {
        NoteSummary {
            id: NoteId::parse("11111111111111111111111111111111").unwrap(),
            title: title.to_owned(),
            path: PathBuf::from("/vault/notes/a.md"),
            updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            notebook: notebook.map(str::to_owned),
        }
    }

    #[test]
    fn parse_supports_keywords_notebook_tags_and_quotes() {
        let parsed = SearchQuery::parse("hello @工作 #项目");
        assert_eq!(parsed.keywords, "hello");
        assert_eq!(parsed.notebooks, vec!["工作"]);
        assert_eq!(parsed.tags, vec!["项目"]);
        assert!(parsed.has_filters());

        let parsed = SearchQuery::parse(r#"@"工作 项目" word #"标签 名" #b"#);
        assert_eq!(parsed.keywords, "word");
        assert_eq!(parsed.notebooks, vec!["工作 项目"]);
        assert_eq!(parsed.tags, vec!["标签 名", "b"]);

        assert!(SearchQuery::parse("  @  #  ").is_empty());
        assert!(SearchQuery::parse("   ").is_empty());
        let only_filters = SearchQuery::parse("#a #b");
        assert!(only_filters.keywords.is_empty());
        assert_eq!(only_filters.tags, vec!["a", "b"]);
    }

    #[test]
    fn matches_note_uses_and_semantics_and_unfiled_notebook() {
        let q = SearchQuery::parse("@工作 #a #b");
        assert!(q.matches_note(&note("n", Some("工作"), &["a", "b", "c"])));
        assert!(!q.matches_note(&note("n", Some("工作"), &["a"])));
        assert!(!q.matches_note(&note("n", Some("生活"), &["a", "b"])));
        assert!(!q.matches_note(&note("n", None, &["a", "b"])));

        let unfiled = SearchQuery::parse("@未分类 #a");
        assert!(unfiled.matches_note(&note("n", None, &["a"])));
        assert!(!unfiled.matches_note(&note("n", Some("工作"), &["a"])));

        let tags_only = SearchQuery::parse("#a #b");
        assert!(tags_only.matches_note(&note("n", None, &["b", "a"])));
        assert!(!tags_only.matches_note(&note("n", None, &["a"])));
    }

    #[test]
    fn trailing_completion_token_detects_active_filter_only() {
        let token = trailing_completion_token("#设").unwrap();
        assert_eq!(token.kind, FilterKind::Tag);
        assert_eq!(token.prefix, "设");
        assert_eq!(token.replace_chars, 0..2);

        let token = trailing_completion_token("foo @工").unwrap();
        assert_eq!(token.kind, FilterKind::Notebook);
        assert_eq!(token.prefix, "工");
        assert_eq!(token.replace_chars, 4..6);

        let token = trailing_completion_token(r#"@工作 #"#).unwrap();
        assert_eq!(token.kind, FilterKind::Tag);
        assert_eq!(token.prefix, "");
        assert_eq!(token.replace_chars, 4..5);

        let token = trailing_completion_token(r#"@"工作 项"#).unwrap();
        assert_eq!(token.kind, FilterKind::Notebook);
        assert_eq!(token.prefix, "工作 项");

        assert!(trailing_completion_token("#项目 ").is_none());
        assert!(trailing_completion_token("hello").is_none());
        assert!(trailing_completion_token(r#"@"工作 项目""#).is_none());
        assert!(trailing_completion_token("").is_none());
    }
}

#[cfg(test)]
mod remove_filter_tests {
    use super::*;

    #[test]
    fn remove_filter_rebuilds_query_and_keeps_other_filters() {
        assert_eq!(
            SearchQuery::remove_filter("@工作 #rust hello", FilterKind::Tag, "rust"),
            "@工作 hello"
        );
        assert_eq!(
            SearchQuery::remove_filter("@工作 #rust hello", FilterKind::Notebook, "工作"),
            "#rust hello"
        );
        assert_eq!(
            SearchQuery::remove_filter(r#"@"工作 项目" #x y"#, FilterKind::Notebook, "工作 项目"),
            "#x y"
        );
    }
}
