//! Multi-tab application state, per-tab caches, and find/replace state for Wooly Docs.

use crate::document::editor::FindMatch;
use crate::document::history::UndoHistory;
use crate::document::templates::DocTemplate;
use crate::document::{
    Block, BlockStyle, DocPosition, DocSelection, DocStats, Document, ListKind, OutlineItem,
    TableFocus, TextFormat,
};
use crate::settings::{UserSettings, MAX_RECENT_FILES};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const DEFAULT_ZOOM: f32 = 1.0;
const MAX_CLOSED_TABS: usize = 20;

/// Discrete zoom stops matching `wooly-paint`-style zoom stepping.
#[allow(dead_code)]
pub const ZOOM_STOPS: &[f32] = &[0.50, 0.75, 0.90, 1.00, 1.10, 1.25, 1.50, 1.75, 2.00, 2.50];

/// Snap `current` up to the next stop in [`ZOOM_STOPS`].
#[allow(dead_code)]
pub fn next_zoom_in(current: f32) -> f32 {
    let cur = if current.is_finite() {
        current
    } else {
        DEFAULT_ZOOM
    };
    for &stop in ZOOM_STOPS {
        if stop > cur + 0.01 {
            return stop;
        }
    }
    *ZOOM_STOPS.last().unwrap_or(&MAX_ZOOM)
}

/// Snap `current` down to the previous stop in [`ZOOM_STOPS`].
#[allow(dead_code)]
pub fn next_zoom_out(current: f32) -> f32 {
    let cur = if current.is_finite() {
        current
    } else {
        DEFAULT_ZOOM
    };
    for &stop in ZOOM_STOPS.iter().rev() {
        if stop < cur - 0.01 {
            return stop;
        }
    }
    *ZOOM_STOPS.first().unwrap_or(&MIN_ZOOM)
}

/// Per-tab document, editor selection, undo history, viewport, and cached metadata.
pub struct TabDoc {
    pub id: u64,
    pub doc: Document,
    pub selection: DocSelection,
    pub typing_format: TextFormat,
    pub table_focus: Option<TableFocus>,
    pub selected_image_block: Option<usize>,
    pub history: UndoHistory,
    pub modified: bool,
    pub revision: u64,
    pub saved_revision: u64,
    pub autosaved_revision: u64,
    pub zoom: f32,
    pub scroll_y: f32,
    pub cached_stats: DocStats,
    pub cached_stats_rev: u64,
    pub cached_outline: Vec<OutlineItem>,
    pub cached_outline_rev: u64,
    pub cached_page_count: usize,
}

impl TabDoc {
    pub fn new(id: u64, mut doc: Document, zoom: f32) -> Self {
        doc.ensure_non_empty();
        let typing_format = doc
            .blocks
            .first()
            .and_then(|b| b.as_paragraph())
            .map(|p| p.format_at_char(0))
            .unwrap_or_default();
        let cached_stats = doc.stats();
        let cached_outline = doc.outline();
        let clamped_zoom = if zoom.is_finite() {
            zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            DEFAULT_ZOOM
        };
        Self {
            id,
            doc,
            selection: DocSelection::collapsed(DocPosition {
                block: 0,
                offset: 0,
            }),
            typing_format,
            table_focus: None,
            selected_image_block: None,
            history: UndoHistory::new(),
            modified: false,
            revision: 0,
            saved_revision: 0,
            autosaved_revision: 0,
            zoom: clamped_zoom,
            scroll_y: 0.0,
            cached_stats,
            cached_stats_rev: 0,
            cached_outline,
            cached_outline_rev: 0,
            cached_page_count: 1,
        }
    }

    /// Mark the tab dirty and advance its monotonic revision counter.
    pub fn mark_modified(&mut self) {
        self.modified = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Advance the revision counter without forcing `modified = true`.
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Clamp and update the tab zoom factor (`0.5..=2.5`).
    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    /// Return cached document statistics, recomputing only when `revision` has advanced.
    pub fn stats(&mut self) -> DocStats {
        if self.cached_stats_rev != self.revision {
            self.cached_stats = self.doc.stats();
            self.cached_stats_rev = self.revision;
        }
        self.cached_stats
    }

    /// Return cached document outline items, recomputing only when `revision` has advanced.
    pub fn outline(&mut self) -> &[OutlineItem] {
        if self.cached_outline_rev != self.revision {
            self.cached_outline = self.doc.outline();
            self.cached_outline_rev = self.revision;
        }
        &self.cached_outline
    }

    /// Whether the tab has unsaved modifications newer than its last recovery autosave.
    pub fn needs_autosave(&self) -> bool {
        self.modified && self.autosaved_revision != self.revision
    }

    /// Record that the tab was saved to disk (optionally updating `doc.path`).
    pub fn mark_saved(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path {
            self.doc.path = Some(p);
        }
        self.modified = false;
        self.saved_revision = self.revision;
        self.autosaved_revision = self.revision;
    }

    /// Sync `typing_format` to the character format at the current caret position.
    #[allow(dead_code)]
    pub fn sync_typing_format(&mut self) {
        let pos = self.doc.clamp_pos(self.selection.focus);
        if let Some(Block::Paragraph(p)) = self.doc.blocks.get(pos.block) {
            self.typing_format = p.format_at_char(pos.offset);
        } else {
            self.typing_format = TextFormat::default();
        }
    }

    /// Reconcile `modified` state with undo history / `saved_revision` and sync `typing_format`.
    #[allow(dead_code)]
    pub fn sync_modified_from_history(&mut self) {
        self.modified = self.history.can_undo() || self.saved_revision != 0;
        self.sync_typing_format();
    }
}

/// Snapshot of a recently closed tab kept for "Reopen Closed Tab" (`Ctrl+Shift+T`).
#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub doc: Document,
    pub modified: bool,
    pub zoom: f32,
}

/// Interactive Find & Replace bar state shared across the active tab.
#[derive(Clone, Debug, Default)]
pub struct FindState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub matches: Vec<FindMatch>,
    pub current_match: usize,
    pub dirty: bool,
    pub focus_requested: bool,
}

/// Multi-tab application state for Wooly Docs.
pub struct AppState {
    pub tabs: Vec<TabDoc>,
    pub active_tab_idx: usize,
    pub next_tab_id: u64,
    pub closed_tabs: VecDeque<ClosedTab>,
    pub settings: UserSettings,
    pub find: FindState,
    pub rich_clipboard: Option<Vec<Block>>,
    pub focus_mode: bool,
    pub zen_restore: Option<(bool, bool)>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    /// Create application state initialized with the built-in Welcome template.
    pub fn new() -> Self {
        Self::new_with_doc(DocTemplate::Welcome.create())
    }

    /// Create application state with a single tab containing `doc` and default settings.
    pub fn new_with_doc(doc: Document) -> Self {
        Self::new_with_settings(doc, UserSettings::default())
    }

    /// Create application state with a single tab containing `doc` and the given `settings`.
    pub fn new_with_settings(doc: Document, settings: UserSettings) -> Self {
        let zoom = settings.default_zoom;
        let tab = TabDoc::new(1, doc, zoom);
        Self {
            tabs: vec![tab],
            active_tab_idx: 0,
            next_tab_id: 2,
            closed_tabs: VecDeque::new(),
            settings,
            find: FindState::default(),
            rich_clipboard: None,
            focus_mode: false,
            zen_restore: None,
        }
    }

    /// Build a fresh blank document pre-populated with user default page setup preferences.
    pub fn new_blank_document(&self) -> Document {
        let mut doc = Document::new_blank();
        doc.page_setup.paper_theme = self.settings.default_paper_theme;
        doc.page_setup.size = self.settings.default_page_size;
        doc.page_setup.view_mode = self.settings.default_view_mode;
        doc
    }

    pub fn active_tab(&self) -> &TabDoc {
        &self.tabs[self.active_tab_idx]
    }

    pub fn active_tab_mut(&mut self) -> &mut TabDoc {
        &mut self.tabs[self.active_tab_idx]
    }

    pub fn tab_by_id(&self, id: u64) -> Option<&TabDoc> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_by_id_mut(&mut self, id: u64) -> Option<&mut TabDoc> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Open `doc` in a new tab, activate it, and return its assigned tab ID.
    pub fn add_tab(&mut self, doc: Document) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let tab = TabDoc::new(id, doc, self.settings.default_zoom);
        self.tabs.push(tab);
        self.active_tab_idx = self.tabs.len() - 1;
        self.find.dirty = true;
        id
    }

    /// Activate the tab with `id`, returning `true` if it exists.
    pub fn select_tab(&mut self, id: u64) -> bool {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        if self.active_tab_idx != idx {
            self.active_tab_idx = idx;
            self.find.dirty = true;
        }
        true
    }

    /// Close the tab with `id`, pushing it onto `closed_tabs` (unless it is the only open tab
    /// and an unmodified, untitled, empty blank document).
    /// If it was the last open tab, spawns a fresh blank tab so there is always at least one tab.
    pub fn close_tab(&mut self, id: u64) -> Option<ClosedTab> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let was_only_tab = self.tabs.len() == 1;
        let active_id = self.active_tab().id;
        let removed = self.tabs.remove(idx);
        let skip_closed_history = was_only_tab
            && !removed.modified
            && removed.doc.path.is_none()
            && is_blank_empty(&removed.doc);
        let closed = ClosedTab {
            doc: removed.doc,
            modified: removed.modified,
            zoom: removed.zoom,
        };
        if !skip_closed_history {
            self.closed_tabs.push_back(closed.clone());
            while self.closed_tabs.len() > MAX_CLOSED_TABS {
                self.closed_tabs.pop_front();
            }
        }

        if self.tabs.is_empty() {
            let new_id = self.next_tab_id;
            self.next_tab_id += 1;
            let blank = self.new_blank_document();
            self.tabs
                .push(TabDoc::new(new_id, blank, self.settings.default_zoom));
            self.active_tab_idx = 0;
        } else if active_id == id {
            self.active_tab_idx = idx.min(self.tabs.len() - 1);
        } else if idx < self.active_tab_idx {
            self.active_tab_idx -= 1;
        }

        self.find.dirty = true;
        Some(closed)
    }

    /// Reopen the most recently closed tab and activate it.
    pub fn reopen_closed_tab(&mut self) -> bool {
        let Some(closed) = self.closed_tabs.pop_back() else {
            return false;
        };
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabDoc::new(id, closed.doc, closed.zoom);
        tab.modified = closed.modified;
        if closed.modified {
            tab.saved_revision = u64::MAX;
        }
        self.tabs.push(tab);
        self.active_tab_idx = self.tabs.len() - 1;
        self.find.dirty = true;
        true
    }

    /// Duplicate the tab with `id` as an unsaved copy right next to it and activate the copy.
    pub fn duplicate_tab(&mut self, id: u64) -> Option<u64> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let zoom = self.tabs[idx].zoom;
        let mut doc = self.tabs[idx].doc.clone();
        doc.path = None;
        let base_title = doc.title.trim();
        doc.title = if base_title.is_empty() {
            "Untitled (Copy)".to_string()
        } else if base_title.ends_with(" (Copy)") {
            base_title.to_string()
        } else {
            format!("{base_title} (Copy)")
        };

        let new_id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabDoc::new(new_id, doc, zoom);
        tab.modified = true;
        tab.saved_revision = u64::MAX;
        let insert_idx = idx + 1;
        self.tabs.insert(insert_idx, tab);
        self.active_tab_idx = insert_idx;
        self.find.dirty = true;
        Some(new_id)
    }

    /// Move tab `from_id` to the position currently occupied by `to_id`, keeping the active tab selected.
    pub fn reorder_tab(&mut self, from_id: u64, to_id: u64) {
        if from_id == to_id {
            return;
        }
        let Some(from_idx) = self.tabs.iter().position(|t| t.id == from_id) else {
            return;
        };
        let Some(to_idx) = self.tabs.iter().position(|t| t.id == to_id) else {
            return;
        };
        if from_idx == to_idx {
            return;
        }
        let active_id = self.active_tab().id;
        let tab = self.tabs.remove(from_idx);
        self.tabs.insert(to_idx, tab);
        if let Some(new_active) = self.tabs.iter().position(|t| t.id == active_id) {
            self.active_tab_idx = new_active;
        }
    }

    /// Human-readable tab label (filename with extension or `doc.title`), disambiguated when duplicates exist.
    pub fn tab_display_name(&self, id: u64) -> String {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            return "Untitled".to_string();
        };
        let tab = &self.tabs[idx];
        let base = raw_tab_base_name(&tab.doc);

        let colliding: Vec<(usize, &TabDoc)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, other)| raw_tab_base_name(&other.doc) == base)
            .collect();

        if colliding.len() <= 1 {
            return base;
        }

        if let Some(path) = tab.doc.path.as_deref() {
            let parent = path
                .parent()
                .and_then(|dir| dir.file_name())
                .and_then(|n| n.to_str());
            let mut parent_collides = false;
            let mut exact_path_dupes = 0usize;
            let mut exact_path_rank = 1usize;

            for &(other_idx, other) in &colliding {
                if other.id == tab.id {
                    continue;
                }
                let Some(other_path) = other.doc.path.as_deref() else {
                    continue;
                };
                if other_path == path {
                    exact_path_dupes += 1;
                    if other_idx < idx {
                        exact_path_rank += 1;
                    }
                    continue;
                }
                if let Some(p) = parent {
                    if other_path
                        .parent()
                        .and_then(|dir| dir.file_name())
                        .and_then(|n| n.to_str())
                        .is_some_and(|op| op == p)
                    {
                        parent_collides = true;
                    }
                }
            }

            let disambiguated = if let Some(p) = parent {
                if parent_collides {
                    path.to_string_lossy().into_owned()
                } else {
                    format!("{p}/{base}")
                }
            } else {
                path.to_string_lossy().into_owned()
            };

            if exact_path_dupes > 0 && exact_path_rank > 1 {
                format!("{disambiguated} ({exact_path_rank})")
            } else {
                disambiguated
            }
        } else {
            let rank = colliding
                .iter()
                .filter(|&&(other_idx, other)| other.doc.path.is_none() && other_idx <= idx)
                .count();
            if rank <= 1 {
                base
            } else {
                format!("{base} {rank}")
            }
        }
    }

    /// Detailed tooltip for a tab showing its full path (or display name) and word count.
    pub fn tab_tooltip(&self, id: u64) -> String {
        let Some(tab) = self.tab_by_id(id) else {
            return String::new();
        };
        let label = tab
            .doc
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tab_display_name(id));
        let words = if tab.cached_stats_rev == tab.revision {
            tab.cached_stats.words
        } else {
            tab.doc.stats().words
        };
        let word_text = if words == 1 {
            "1 word".to_string()
        } else {
            format!("{words} words")
        };
        format!("{label}  —  {word_text}")
    }

    /// Move `path` to the front of `settings.recent_files` (deduped) and cap at [`MAX_RECENT_FILES`].
    pub fn record_recent_file(&mut self, path: PathBuf) {
        if path.as_os_str().is_empty() {
            return;
        }
        wooly_settings::record_recent_path(&mut self.settings.recent_files, path, MAX_RECENT_FILES);
    }

    /// Locate an already-open tab matching `path` (exact or canonicalized).
    pub fn find_tab_by_path(&self, path: &Path) -> Option<u64> {
        if let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.doc.path.as_deref() == Some(path))
        {
            return Some(tab.id);
        }
        let canon = std::fs::canonicalize(path).ok()?;
        self.tabs.iter().find_map(|t| {
            let p = t.doc.path.as_deref()?;
            (std::fs::canonicalize(p).ok().as_ref() == Some(&canon)).then_some(t.id)
        })
    }

    /// Return whether any open tab has unsaved modifications.
    #[allow(dead_code)]
    pub fn any_tab_modified(&self) -> bool {
        self.tabs.iter().any(|t| t.modified)
    }

    /// Toggle distraction-free focus mode without mutating persisted sidebar preferences.
    pub fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
    }

    /// Toggle both sidebars together ("Zen" panels), remembering which ones were open.
    #[allow(dead_code)]
    pub fn toggle_zen_panels(&mut self) {
        if self.settings.left_sidebar_open || self.settings.right_sidebar_open {
            self.zen_restore = Some((
                self.settings.left_sidebar_open,
                self.settings.right_sidebar_open,
            ));
            self.settings.left_sidebar_open = false;
            self.settings.right_sidebar_open = false;
        } else {
            let (left, right) = match self.zen_restore.take() {
                Some((false, false)) | None => (true, true),
                Some(pair) => pair,
            };
            self.settings.left_sidebar_open = left;
            self.settings.right_sidebar_open = right;
        }
    }
}

fn is_blank_empty(doc: &Document) -> bool {
    if !doc.comments.is_empty() || !doc.images.is_empty() {
        return false;
    }
    let title = doc.title.trim();
    if !title.is_empty() && title != "Untitled" {
        return false;
    }
    match doc.blocks.as_slice() {
        [] => true,
        [Block::Paragraph(p)] => {
            p.style == BlockStyle::Normal
                && p.list == ListKind::None
                && p.indent == 0
                && p.char_len() == 0
        }
        _ => false,
    }
}

fn raw_tab_base_name(doc: &Document) -> String {
    if let Some(path) = doc.path.as_deref() {
        if let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
        {
            return name.to_string();
        }
        return path.to_string_lossy().into_owned();
    }
    let trimmed = doc.title.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Block, BlockStyle};

    fn doc_with(title: &str, path: Option<&str>, text: &str) -> Document {
        let mut doc = Document::new_blank();
        doc.title = title.to_string();
        doc.path = path.map(PathBuf::from);
        doc.blocks = vec![Block::paragraph(text)];
        doc
    }

    #[test]
    fn tab_lifecycle_add_select_close_reopen_duplicate() {
        let mut state = AppState::new_with_doc(doc_with("First", None, "hello world"));
        let id1 = state.active_tab().id;
        assert_eq!(state.tabs.len(), 1);

        let id2 = state.add_tab(doc_with("Second", None, "second doc"));
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.active_tab().id, id2);

        assert!(state.select_tab(id1));
        assert_eq!(state.active_tab().id, id1);
        assert!(!state.select_tab(9999));

        // Duplicate first tab -> inserted right after index 0 and activated.
        let dup_id = state.duplicate_tab(id1).unwrap();
        assert_eq!(state.tabs.len(), 3);
        assert_eq!(state.tabs[1].id, dup_id);
        assert_eq!(state.active_tab().id, dup_id);
        assert_eq!(state.active_tab().doc.title, "First (Copy)");
        assert!(state.active_tab().doc.path.is_none());
        assert!(state.active_tab().modified);

        // Close duplicate, reopen it.
        let closed = state.close_tab(dup_id).unwrap();
        assert_eq!(closed.doc.title, "First (Copy)");
        assert_eq!(state.tabs.len(), 2);
        assert!(state.reopen_closed_tab());
        assert_eq!(state.tabs.len(), 3);
        assert_eq!(state.active_tab().doc.title, "First (Copy)");
    }

    #[test]
    fn closing_last_tab_spawns_fresh_blank_tab() {
        let mut state = AppState::new_with_doc(doc_with("Only", None, "some words"));
        let only_id = state.active_tab().id;
        let closed = state.close_tab(only_id).unwrap();
        assert_eq!(closed.doc.title, "Only");
        assert_eq!(state.tabs.len(), 1);
        assert_ne!(state.active_tab().id, only_id);
        assert_eq!(state.active_tab().doc.title, "Untitled");
        assert!(!state.active_tab().modified);
    }

    #[test]
    fn reorder_tab_preserves_active_tab_identity() {
        let mut state = AppState::new_with_doc(doc_with("A", None, ""));
        let a = state.active_tab().id;
        let b = state.add_tab(doc_with("B", None, ""));
        let c = state.add_tab(doc_with("C", None, ""));
        assert!(state.select_tab(b));

        state.reorder_tab(c, a);
        let ids: Vec<u64> = state.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![c, a, b]);
        assert_eq!(state.active_tab().id, b);
    }

    #[test]
    fn tab_display_name_disambiguation_and_tooltip() {
        let mut state = AppState::new_with_doc(doc_with(
            "Ignored",
            Some("/work/notes.wdoc"),
            "one two three",
        ));
        let id1 = state.active_tab().id;
        assert_eq!(state.tab_display_name(id1), "notes.wdoc");
        assert_eq!(state.tab_tooltip(id1), "/work/notes.wdoc  —  3 words");

        // Sibling file with same stem but different extension does NOT collide.
        let id_md = state.add_tab(doc_with("Ignored", Some("/work/notes.md"), "markdown"));
        assert_eq!(state.tab_display_name(id1), "notes.wdoc");
        assert_eq!(state.tab_display_name(id_md), "notes.md");

        // Second file with identical filename in a different parent folder -> parent/filename.
        let id2 = state.add_tab(doc_with("Ignored", Some("/personal/notes.wdoc"), "solo"));
        assert_eq!(state.tab_display_name(id1), "work/notes.wdoc");
        assert_eq!(state.tab_display_name(id2), "personal/notes.wdoc");
        assert_eq!(state.tab_tooltip(id2), "/personal/notes.wdoc  —  1 word");

        // Colliding parent folder names fall back to full paths.
        let p1 = state.add_tab(doc_with("Ignored", Some("/a/shared/draft.md"), "a"));
        let p2 = state.add_tab(doc_with("Ignored", Some("/b/shared/draft.md"), "b"));
        assert_eq!(state.tab_display_name(p1), "/a/shared/draft.md");
        assert_eq!(state.tab_display_name(p2), "/b/shared/draft.md");

        // Untitled pathless tabs -> "Untitled", "Untitled 2", "Untitled 3" (never "(2)").
        let u1 = state.add_tab(doc_with("Untitled", None, ""));
        let u2 = state.add_tab(doc_with("Untitled", None, ""));
        let u3 = state.add_tab(doc_with("Untitled", None, ""));
        assert_eq!(state.tab_display_name(u1), "Untitled");
        assert_eq!(state.tab_display_name(u2), "Untitled 2");
        assert_eq!(state.tab_display_name(u3), "Untitled 3");
    }

    #[test]
    fn tab_caches_stats_and_outline_by_revision() {
        let mut tab = TabDoc::new(1, doc_with("Draft", None, "hello world"), 1.0);
        assert_eq!(tab.stats().words, 2);
        assert!(tab.outline().is_empty());

        // Mutate doc and mark modified -> revision bumps -> caches refresh.
        tab.doc.blocks.insert(
            0,
            Block::Paragraph(crate::document::ParagraphBlock::new(
                BlockStyle::Heading1,
                "Intro",
            )),
        );
        tab.mark_modified();
        assert!(tab.modified);
        assert_eq!(tab.revision, 1);
        assert!(tab.needs_autosave());
        assert_eq!(tab.stats().words, 3);
        assert_eq!(tab.outline().len(), 1);
        assert_eq!(tab.outline()[0].text, "Intro");

        tab.mark_saved(None);
        assert!(!tab.modified);
        assert!(!tab.needs_autosave());
    }

    #[test]
    fn record_recent_file_dedupes_and_caps_at_max() {
        let mut state = AppState::new_with_doc(Document::new_blank());
        for i in 0..(MAX_RECENT_FILES + 4) {
            state.record_recent_file(PathBuf::from(format!("/tmp/doc_{i}.wdoc")));
        }
        assert_eq!(state.settings.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            state.settings.recent_files[0],
            PathBuf::from(format!("/tmp/doc_{}.wdoc", MAX_RECENT_FILES + 3))
        );

        // Re-recording an existing entry moves it to the front without duplicating.
        let target = state.settings.recent_files[3].clone();
        state.record_recent_file(target.clone());
        assert_eq!(state.settings.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(state.settings.recent_files[0], target);
    }

    #[test]
    fn focus_mode_preserves_sidebar_settings() {
        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.left_sidebar_open = true;
        state.settings.right_sidebar_open = false;

        state.toggle_focus_mode();
        assert!(state.focus_mode);
        assert!(state.settings.left_sidebar_open);
        assert!(!state.settings.right_sidebar_open);

        state.toggle_focus_mode();
        assert!(!state.focus_mode);
        assert!(state.settings.left_sidebar_open);
        assert!(!state.settings.right_sidebar_open);
    }

    #[test]
    fn zen_panels_hides_and_restores_sidebars() {
        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.left_sidebar_open = true;
        state.settings.right_sidebar_open = false;

        state.toggle_zen_panels();
        assert!(!state.settings.left_sidebar_open);
        assert!(!state.settings.right_sidebar_open);
        assert_eq!(state.zen_restore, Some((true, false)));

        state.toggle_zen_panels();
        assert!(state.settings.left_sidebar_open);
        assert!(!state.settings.right_sidebar_open);
        assert_eq!(state.zen_restore, None);

        // When both start closed and zen_restore is None or (false, false), restore both open.
        state.settings.left_sidebar_open = false;
        state.settings.right_sidebar_open = false;
        state.zen_restore = Some((false, false));
        state.toggle_zen_panels();
        assert!(state.settings.left_sidebar_open);
        assert!(state.settings.right_sidebar_open);
    }

    #[test]
    fn closing_only_blank_untitled_tab_does_not_pollute_closed_tabs() {
        let mut state = AppState::new_with_doc(Document::new_blank());
        let only_id = state.active_tab().id;
        assert!(state.close_tab(only_id).is_some());
        assert!(state.closed_tabs.is_empty());
        assert_eq!(state.tabs.len(), 1);
    }

    #[test]
    fn zoom_stops_step_cleanly() {
        assert_eq!(next_zoom_in(0.50), 0.75);
        assert_eq!(next_zoom_in(1.00), 1.10);
        assert_eq!(next_zoom_in(0.995), 1.10);
        assert_eq!(next_zoom_in(1.30), 1.50);
        assert_eq!(next_zoom_in(2.50), 2.50);

        assert_eq!(next_zoom_out(2.50), 2.00);
        assert_eq!(next_zoom_out(1.00), 0.90);
        assert_eq!(next_zoom_out(1.005), 0.90);
        assert_eq!(next_zoom_out(1.30), 1.25);
        assert_eq!(next_zoom_out(0.50), 0.50);
    }

    #[test]
    fn tab_saved_revision_and_sync_typing_format() {
        let mut doc = Document::new_blank();
        let bold = TextFormat {
            bold: true,
            ..Default::default()
        };
        doc.blocks = vec![Block::Paragraph(crate::document::ParagraphBlock::with_runs(
            BlockStyle::Normal,
            vec![crate::document::Run::styled("bold", bold.clone())],
        ))];
        let mut tab = TabDoc::new(1, doc, 1.0);
        assert_eq!(tab.saved_revision, 0);
        tab.mark_modified();
        assert_eq!(tab.revision, 1);
        tab.mark_saved(None);
        assert_eq!(tab.saved_revision, 1);

        tab.typing_format = TextFormat::default();
        tab.selection = DocSelection::collapsed(DocPosition {
            block: 0,
            offset: 2,
        });
        tab.sync_typing_format();
        assert!(tab.typing_format.bold);
    }
}
