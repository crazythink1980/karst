//! 侧栏派生数据缓存（SidebarModel）与虚拟化所需的扁平行模型。
//!
//! `note_list` / `notebook_list` / `tags_filter` / `collapsed_notebooks` 任一变化时重建；
//! 渲染帧只读取模型，不再每帧 clone 过滤列表、重建分组与标签计数。

use std::collections::{BTreeMap, BTreeSet};

use karst_core::NoteSummary;

use super::UiState;
use super::format::filter_notes_by_tags;
use super::notebooks::UNFILED_NOTEBOOK;

pub(crate) const SIDEBAR_NOTEBOOK_ROW_HEIGHT: f32 = 34.0;
pub(crate) const SIDEBAR_NOTE_ROW_HEIGHT: f32 = 32.0;
pub(crate) const SIDEBAR_TAG_ROW_HEIGHT: f32 = 30.0;

#[derive(Clone)]
pub(crate) enum SidebarRowKind {
    Notebook {
        key: Option<String>,
        display: String,
        icon: String,
        collapsed: bool,
    },
    Note {
        note: NoteSummary,
    },
}

#[derive(Clone)]
pub(crate) struct SidebarRow {
    /// 该行在滚动内容坐标系中的起始 y（已包含行间距）。
    pub top: f32,
    pub height: f32,
    pub kind: SidebarRowKind,
}

pub(crate) struct SidebarModel {
    /// 按 `tags_filter` 过滤后的笔记分组（保持 note_list 顺序；侧栏渲染主要消费扁平行）。
    #[allow(dead_code)]
    pub groups: BTreeMap<Option<String>, Vec<NoteSummary>>,
    /// 基于全部 note_list 的标签计数（按标签名排序）。
    pub tag_counts: Vec<(String, usize)>,
    pub unique_tags: Vec<String>,
    pub unique_notebooks: Vec<String>,
    pub total_notes: usize,
    /// 按当前折叠状态扁平的可见行（含 precomputed top/height）。
    pub rows: Vec<SidebarRow>,
    pub total_height: f32,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SidebarModelKey {
    note_list_revision: u64,
    notebook_list_revision: u64,
    tags_filter: Vec<String>,
    collapsed: BTreeSet<String>,
    row_spacing_bits: u32,
}

impl SidebarModel {
    fn build(state: &UiState, row_spacing: f32) -> Self {
        let filtered = filter_notes_by_tags(&state.note_list, &state.tags_filter);
        let mut groups: BTreeMap<Option<String>, Vec<NoteSummary>> = BTreeMap::new();
        for note in filtered {
            groups.entry(note.notebook.clone()).or_default().push(note);
        }

        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for note in &state.note_list {
            for tag in &note.tags {
                *counts.entry(tag.clone()).or_default() += 1;
            }
        }
        let tag_counts: Vec<(String, usize)> = counts.into_iter().collect();
        let unique_tags: Vec<String> = tag_counts.iter().map(|(tag, _)| tag.clone()).collect();

        let mut notebook_set: BTreeSet<String> = BTreeSet::new();
        notebook_set.insert(UNFILED_NOTEBOOK.to_owned());
        for info in &state.notebook_list {
            notebook_set.insert(info.name.clone());
        }
        for note in &state.note_list {
            if let Some(notebook) = &note.notebook {
                notebook_set.insert(notebook.clone());
            }
        }
        let unique_notebooks: Vec<String> = notebook_set.into_iter().collect();

        let mut defs: Vec<(Option<String>, String, String)> = Vec::new();
        if groups.get(&None).is_some_and(|notes| !notes.is_empty()) {
            defs.push((None, UNFILED_NOTEBOOK.to_owned(), "folder".to_owned()));
        }
        for info in &state.notebook_list {
            defs.push((
                Some(info.name.clone()),
                info.name.clone(),
                info.icon.clone(),
            ));
        }
        for key in groups.keys().flatten() {
            if !state.notebook_list.iter().any(|info| &info.name == key) {
                defs.push((Some(key.clone()), key.clone(), "folder".to_owned()));
            }
        }

        let spacing = row_spacing.max(0.0);
        let mut rows: Vec<SidebarRow> = Vec::new();
        let mut y = 0.0_f32;
        for (key, display, icon) in defs {
            let collapsed = state
                .collapsed_notebooks
                .contains(key.as_deref().unwrap_or(""));
            rows.push(SidebarRow {
                top: y,
                height: SIDEBAR_NOTEBOOK_ROW_HEIGHT,
                kind: SidebarRowKind::Notebook {
                    key: key.clone(),
                    display,
                    icon,
                    collapsed,
                },
            });
            y += SIDEBAR_NOTEBOOK_ROW_HEIGHT + spacing;
            if collapsed {
                continue;
            }
            let Some(notes) = groups.get(&key) else {
                continue;
            };
            for note in notes {
                rows.push(SidebarRow {
                    top: y,
                    height: SIDEBAR_NOTE_ROW_HEIGHT,
                    kind: SidebarRowKind::Note { note: note.clone() },
                });
                y += SIDEBAR_NOTE_ROW_HEIGHT + spacing;
            }
        }
        let total_height = rows.last().map(|row| row.top + row.height).unwrap_or(0.0);

        Self {
            groups,
            tag_counts,
            unique_tags,
            unique_notebooks,
            total_notes: state.note_list.len(),
            rows,
            total_height,
        }
    }
}

impl UiState {
    /// 输入（note_list/notebook_list/tags_filter/collapsed）变化时重建侧栏模型。
    pub(crate) fn ensure_sidebar_model(&mut self) {
        let key = SidebarModelKey {
            note_list_revision: self.note_list_revision,
            notebook_list_revision: self.notebook_list_revision,
            tags_filter: self.tags_filter.clone(),
            collapsed: self.collapsed_notebooks.clone(),
            row_spacing_bits: self.tokens.spacing.sm.to_bits(),
        };
        if self.sidebar_model.is_some() && self.sidebar_model_key.as_ref() == Some(&key) {
            return;
        }
        self.sidebar_model = Some(SidebarModel::build(self, self.tokens.spacing.sm));
        self.sidebar_model_key = Some(key);
        #[cfg(test)]
        {
            self.sidebar_model_build_count += 1;
        }
    }

    /// 供测试/诊断：当前缓存的侧栏模型是否已建立。
    #[cfg(test)]
    pub(crate) fn sidebar_model_snapshot(&self) -> Option<&SidebarModel> {
        self.sidebar_model.as_ref()
    }
}
