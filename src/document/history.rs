//! Undo/redo history with time-windowed edit coalescing.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::document::{Block, DocSelection, Document, PageSetup};

/// Maximum elapsed time between consecutive same-kind edits to coalesce into a single undo entry.
const COALESCE_WINDOW: Duration = Duration::from_millis(700);

/// Default maximum number of undo/redo snapshots retained in memory.
pub const DEFAULT_MAX_HISTORY: usize = 150;

/// Coalescing category for consecutive editing operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditCoalesceKind {
    /// Never coalesce — always start a fresh undo checkpoint (formatting, Enter, whitespace, etc.).
    #[default]
    None,
    /// Continuous character insertion burst.
    InsertText,
    /// Continuous character deletion burst.
    DeleteText,
}

/// Snapshot of editable document content, page setup, and selection.
#[derive(Clone, Debug, PartialEq)]
pub struct DocSnapshot {
    pub blocks: Vec<Block>,
    pub page_setup: PageSetup,
    pub selection: DocSelection,
}

impl DocSnapshot {
    pub fn capture(doc: &Document, selection: DocSelection) -> Self {
        Self {
            blocks: doc.blocks.clone(),
            page_setup: doc.page_setup.clone(),
            selection,
        }
    }
}

/// Linear undo/redo stack with coalescing for typing and deletion bursts.
#[derive(Clone, Debug)]
pub struct UndoHistory {
    undo_stack: VecDeque<DocSnapshot>,
    redo_stack: VecDeque<DocSnapshot>,
    pub max_entries: usize,
    last_coalesce: EditCoalesceKind,
    last_edit_time: Option<Instant>,
}

impl Default for UndoHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoHistory {
    pub fn new() -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_entries: DEFAULT_MAX_HISTORY,
            last_coalesce: EditCoalesceKind::None,
            last_edit_time: None,
        }
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.break_coalescing();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[allow(dead_code)]
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    #[allow(dead_code)]
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Record the document state *before* applying an edit.
    ///
    /// Consecutive `InsertText` or `DeleteText` edits within 700ms are coalesced into a single
    /// undo step. Pass `EditCoalesceKind::None` to force a fresh checkpoint.
    pub fn record_before(&mut self, doc: &Document, sel: DocSelection, coalesce: EditCoalesceKind) {
        self.record_before_at(doc, sel, coalesce, Instant::now());
    }

    fn record_before_at(
        &mut self,
        doc: &Document,
        sel: DocSelection,
        coalesce: EditCoalesceKind,
        now: Instant,
    ) {
        self.redo_stack.clear();

        let should_coalesce = coalesce != EditCoalesceKind::None
            && coalesce == self.last_coalesce
            && !self.undo_stack.is_empty()
            && self
                .last_edit_time
                .is_some_and(|prev| now.saturating_duration_since(prev) <= COALESCE_WINDOW);

        if should_coalesce {
            self.last_edit_time = Some(now);
            return;
        }

        let limit = self.max_entries.max(1);
        while self.undo_stack.len() >= limit {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(DocSnapshot::capture(doc, sel));
        self.last_coalesce = coalesce;
        self.last_edit_time = Some(now);
    }

    /// Undo the most recent edit, pushing the current state onto the redo stack.
    pub fn undo(&mut self, doc: &mut Document, sel: &mut DocSelection) -> bool {
        let Some(snapshot) = self.undo_stack.pop_back() else {
            return false;
        };
        let limit = self.max_entries.max(1);
        while self.redo_stack.len() >= limit {
            self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(DocSnapshot::capture(doc, *sel));

        restore_snapshot(doc, sel, snapshot);
        self.break_coalescing();
        true
    }

    /// Redo the most recently undone edit, pushing the current state back onto the undo stack.
    pub fn redo(&mut self, doc: &mut Document, sel: &mut DocSelection) -> bool {
        let Some(snapshot) = self.redo_stack.pop_back() else {
            return false;
        };
        let limit = self.max_entries.max(1);
        while self.undo_stack.len() >= limit {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(DocSnapshot::capture(doc, *sel));

        restore_snapshot(doc, sel, snapshot);
        self.break_coalescing();
        true
    }

    /// Force the next edit to create a new undo entry even if it arrives within the coalesce window.
    pub fn break_coalescing(&mut self) {
        self.last_coalesce = EditCoalesceKind::None;
        self.last_edit_time = None;
    }
}

fn restore_snapshot(doc: &mut Document, sel: &mut DocSelection, snapshot: DocSnapshot) {
    doc.blocks = snapshot.blocks;
    doc.page_setup = snapshot.page_setup;
    doc.ensure_non_empty();
    sel.anchor = doc.clamp_pos(snapshot.selection.anchor);
    sel.focus = doc.clamp_pos(snapshot.selection.focus);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{DocPosition, PageSize};

    fn pos(block: usize, offset: usize) -> DocSelection {
        DocSelection::collapsed(DocPosition { block, offset })
    }

    #[test]
    fn undo_and_redo_restore_blocks_page_setup_and_selection() {
        let mut doc = Document::new_blank();
        let mut sel = pos(0, 0);
        let mut history = UndoHistory::new();

        assert!(!history.can_undo());
        assert!(!history.can_redo());

        history.record_before(&doc, sel, EditCoalesceKind::None);
        doc.blocks = vec![Block::paragraph("Hello")];
        doc.page_setup.size = PageSize::A4;
        sel = pos(0, 5);

        assert!(history.can_undo());
        assert!(!history.can_redo());

        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "");
        assert_eq!(doc.page_setup.size, PageSize::Letter);
        assert_eq!(sel, pos(0, 0));
        assert!(!history.can_undo());
        assert!(history.can_redo());

        assert!(history.redo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "Hello");
        assert_eq!(doc.page_setup.size, PageSize::A4);
        assert_eq!(sel, pos(0, 5));
        assert!(history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn coalesces_consecutive_insertions_within_window_and_splits_after() {
        let mut doc = Document::new_blank();
        let mut sel = pos(0, 0);
        let mut history = UndoHistory::new();
        let t0 = Instant::now();

        // Typing "abc" within 700ms produces a single undo snapshot.
        history.record_before_at(&doc, sel, EditCoalesceKind::InsertText, t0);
        doc.blocks = vec![Block::paragraph("a")];
        sel = pos(0, 1);

        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::InsertText,
            t0 + Duration::from_millis(120),
        );
        doc.blocks = vec![Block::paragraph("ab")];
        sel = pos(0, 2);

        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::InsertText,
            t0 + Duration::from_millis(250),
        );
        doc.blocks = vec![Block::paragraph("abc")];
        sel = pos(0, 3);

        assert_eq!(history.undo_len(), 1);

        // Pausing longer than 700ms starts a new undo checkpoint.
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::InsertText,
            t0 + Duration::from_millis(1000),
        );
        doc.blocks = vec![Block::paragraph("abcd")];
        sel = pos(0, 4);

        assert_eq!(history.undo_len(), 2);

        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "abc");
        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "");
    }

    #[test]
    fn coalescing_breaks_on_kind_change_none_and_explicit_break() {
        let mut doc = Document::new_blank();
        let mut sel = pos(0, 0);
        let mut history = UndoHistory::new();
        let t0 = Instant::now();

        history.record_before_at(&doc, sel, EditCoalesceKind::InsertText, t0);
        doc.blocks = vec![Block::paragraph("hi")];
        sel = pos(0, 2);

        // Switching to DeleteText breaks coalescing.
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::DeleteText,
            t0 + Duration::from_millis(50),
        );
        doc.blocks = vec![Block::paragraph("h")];
        sel = pos(0, 1);
        assert_eq!(history.undo_len(), 2);

        // Consecutive DeleteText coalesces.
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::DeleteText,
            t0 + Duration::from_millis(100),
        );
        doc.blocks = vec![Block::paragraph("")];
        sel = pos(0, 0);
        assert_eq!(history.undo_len(), 2);

        // Explicit break forces a fresh entry.
        history.break_coalescing();
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::DeleteText,
            t0 + Duration::from_millis(120),
        );
        assert_eq!(history.undo_len(), 3);

        // EditCoalesceKind::None never coalesces.
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::None,
            t0 + Duration::from_millis(130),
        );
        history.record_before_at(
            &doc,
            sel,
            EditCoalesceKind::None,
            t0 + Duration::from_millis(140),
        );
        assert_eq!(history.undo_len(), 5);
    }

    #[test]
    fn new_edit_clears_redo_stack_and_respects_max_entries() {
        let mut doc = Document::new_blank();
        let mut sel = pos(0, 0);
        let mut history = UndoHistory::new();
        history.max_entries = 3;

        for i in 0..5 {
            history.record_before(&doc, sel, EditCoalesceKind::None);
            doc.blocks = vec![Block::paragraph(format!("v{}", i + 1))];
        }
        assert_eq!(history.undo_len(), 3);

        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "v4");
        assert!(history.can_redo());

        // Recording a new edit clears redo.
        history.record_before(&doc, sel, EditCoalesceKind::None);
        doc.blocks = vec![Block::paragraph("branch")];
        assert!(!history.can_redo());

        // Only 3 oldest entries kept: v2, v3, v4.
        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "v4");
        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "v3");
        assert!(history.undo(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "v2");
        assert!(!history.undo(&mut doc, &mut sel));
    }

    #[test]
    fn clear_resets_stacks() {
        let mut doc = Document::new_blank();
        let mut sel = pos(0, 0);
        let mut history = UndoHistory::new();
        history.record_before(&doc, sel, EditCoalesceKind::None);
        doc.blocks = vec![Block::paragraph("x")];
        history.undo(&mut doc, &mut sel);
        assert!(history.can_redo());

        history.clear();
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }
}
