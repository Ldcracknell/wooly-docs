//! UTF-8-safe, panic-free rich-text editing, navigation, formatting, and find/replace primitives.

use crate::document::{
    Block, BlockStyle, DocPosition, DocSelection, Document, ListKind, ParagraphBlock, Rgba, Run,
    TableCell, TextAlign, TextFormat,
};

/// A match located inside a paragraph block by [`find_all`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindMatch {
    pub block: usize,
    pub start_char: usize,
    pub end_char: usize,
}

/// Search options for [`find_all`] and [`replace_all`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// Inline character formatting operation applied by [`apply_inline_format`].
#[derive(Clone, Debug, PartialEq)]
pub enum FormatOp {
    ToggleBold,
    ToggleItalic,
    ToggleUnderline,
    ToggleStrikethrough,
    ToggleCode,
    ToggleSuperscript,
    ToggleSubscript,
    SetFontFamily(Option<String>),
    SetFontSize(Option<f32>),
    SetColor(Option<Rgba>),
    SetHighlight(Option<Rgba>),
    SetLink(Option<String>),
    ClearFormatting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WordClass {
    Whitespace,
    Word,
    Punct,
}

fn char_word_class(ch: char) -> WordClass {
    if ch.is_whitespace() {
        WordClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        WordClass::Word
    } else {
        WordClass::Punct
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn clamp_selection(doc: &Document, sel: &mut DocSelection) {
    sel.anchor = doc.clamp_pos(sel.anchor);
    sel.focus = doc.clamp_pos(sel.focus);
}

fn char_index_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn split_runs_at(runs: &[Run], char_idx: usize) -> (Vec<Run>, Vec<Run>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut remaining = char_idx;
    let mut split_done = false;

    for run in runs {
        if split_done {
            if !run.text.is_empty() {
                right.push(run.clone());
            }
            continue;
        }
        let len = run.text.chars().count();
        if remaining == 0 {
            split_done = true;
            if !run.text.is_empty() {
                right.push(run.clone());
            }
        } else if remaining >= len {
            remaining -= len;
            if !run.text.is_empty() {
                left.push(run.clone());
            }
        } else {
            let byte_split = char_index_to_byte(&run.text, remaining);
            let l_str = &run.text[..byte_split];
            let r_str = &run.text[byte_split..];
            if !l_str.is_empty() {
                left.push(Run::styled(l_str, run.format.clone()));
            }
            if !r_str.is_empty() {
                right.push(Run::styled(r_str, run.format.clone()));
            }
            split_done = true;
        }
    }

    (left, right)
}

fn extract_runs_range(runs: &[Run], start_char: usize, end_char: usize) -> Vec<Run> {
    if start_char >= end_char {
        return Vec::new();
    }
    let (_, after_start) = split_runs_at(runs, start_char);
    let (middle, _) = split_runs_at(&after_start, end_char - start_char);
    middle
}

fn delete_runs_range(p: &mut ParagraphBlock, start_char: usize, end_char: usize) {
    if start_char >= end_char {
        return;
    }
    let (left, after_start) = split_runs_at(&p.runs, start_char);
    let (_, right) = split_runs_at(&after_start, end_char - start_char);
    p.runs = left;
    p.runs.extend(right);
    p.normalize_runs();
}

fn insert_runs_at(p: &mut ParagraphBlock, char_idx: usize, inserted: Vec<Run>) {
    let (mut left, right) = split_runs_at(&p.runs, char_idx);
    left.extend(inserted);
    left.extend(right);
    p.runs = left;
    p.normalize_runs();
}

fn format_of_char_at(p: &ParagraphBlock, char_idx: usize) -> Option<TextFormat> {
    let mut cursor = 0usize;
    for run in &p.runs {
        let len = run.text.chars().count();
        if char_idx < cursor + len {
            return Some(run.format.clone());
        }
        cursor += len;
    }
    None
}

fn sync_typing_format_from_caret(
    doc: &Document,
    sel: &DocSelection,
    typing_format: &mut TextFormat,
) {
    let pos = doc.clamp_pos(sel.focus);
    if let Some(Block::Paragraph(p)) = doc.blocks.get(pos.block) {
        if p.char_len() > 0 {
            *typing_format = p.format_at_char(pos.offset);
        }
    }
}

fn ensure_caret_in_paragraph(doc: &mut Document, sel: &mut DocSelection) {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !doc.blocks[sel.focus.block].is_paragraph() {
        let insert_idx = sel.focus.block + 1;
        doc.blocks.insert(insert_idx, Block::paragraph(""));
        *sel = DocSelection::collapsed(DocPosition {
            block: insert_idx,
            offset: 0,
        });
    }
}

fn prev_word_boundary(text: &str, char_offset: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = char_offset.min(chars.len());
    if i == 0 {
        return 0;
    }
    while i > 0 && char_word_class(chars[i - 1]) == WordClass::Whitespace {
        i -= 1;
    }
    if i == 0 {
        return 0;
    }
    let cls = char_word_class(chars[i - 1]);
    while i > 0 && char_word_class(chars[i - 1]) == cls {
        i -= 1;
    }
    i
}

fn next_word_boundary(text: &str, char_offset: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = char_offset.min(len);
    if i >= len {
        return len;
    }
    while i < len && char_word_class(chars[i]) == WordClass::Whitespace {
        i += 1;
    }
    if i >= len {
        return len;
    }
    let cls = char_word_class(chars[i]);
    while i < len && char_word_class(chars[i]) == cls {
        i += 1;
    }
    i
}

/// Delete the active non-collapsed selection across one or more blocks.
/// Returns `true` if any content was deleted.
pub fn delete_selection(doc: &mut Document, sel: &mut DocSelection) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if sel.is_collapsed() {
        return false;
    }

    let (start, end) = sel.ordered();
    if start.block == end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(start.block) {
            delete_runs_range(p, start.offset, end.offset);
        }
        *sel = DocSelection::collapsed(start);
        doc.ensure_non_empty();
        clamp_selection(doc, sel);
        return true;
    }

    let start_is_para = doc.blocks[start.block].is_paragraph();
    let end_is_para = doc.blocks[end.block].is_paragraph();

    match (start_is_para, end_is_para) {
        (true, true) => {
            let suffix = match &doc.blocks[end.block] {
                Block::Paragraph(p) => {
                    let (_, right) = split_runs_at(&p.runs, end.offset);
                    right
                }
                _ => Vec::new(),
            };
            if let Block::Paragraph(start_p) = &mut doc.blocks[start.block] {
                let (mut left, _) = split_runs_at(&start_p.runs, start.offset);
                left.extend(suffix);
                start_p.runs = left;
                start_p.normalize_runs();
            }
            doc.blocks.drain((start.block + 1)..=end.block);
            *sel = DocSelection::collapsed(start);
        }
        (true, false) => {
            if let Block::Paragraph(start_p) = &mut doc.blocks[start.block] {
                let (left, _) = split_runs_at(&start_p.runs, start.offset);
                start_p.runs = left;
                start_p.normalize_runs();
            }
            doc.blocks.drain((start.block + 1)..=end.block);
            *sel = DocSelection::collapsed(start);
        }
        (false, true) => {
            if let Block::Paragraph(end_p) = &mut doc.blocks[end.block] {
                delete_runs_range(end_p, 0, end.offset);
            }
            doc.blocks.drain(start.block..end.block);
            *sel = DocSelection::collapsed(DocPosition {
                block: start.block,
                offset: 0,
            });
        }
        (false, false) => {
            doc.blocks.drain(start.block..=end.block);
            doc.ensure_non_empty();
            *sel = DocSelection::collapsed(doc.clamp_pos(DocPosition {
                block: start.block,
                offset: 0,
            }));
        }
    }

    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    true
}

/// Try applying a live Markdown auto-shortcut triggered by typing a single space `' '`.
/// Returns `true` if a shortcut fired and consumed the space.
fn try_markdown_space_shortcut(doc: &mut Document, sel: &mut DocSelection) -> bool {
    if !sel.is_collapsed() {
        return false;
    }
    let idx = sel.focus.block;
    let offset = sel.focus.offset;
    let Some(Block::Paragraph(p)) = doc.blocks.get(idx) else {
        return false;
    };
    if p.style != BlockStyle::Normal || p.list != ListKind::None || offset == 0 {
        return false;
    }

    let plain = p.plain_text();
    let byte_off = char_index_to_byte(&plain, offset);
    let prefix = &plain[..byte_off];
    let suffix_empty = plain[byte_off..].is_empty();

    enum ShortcutAction {
        Style(BlockStyle),
        List(ListKind),
        HorizontalRule,
    }

    let action = match prefix {
        "#" => Some(ShortcutAction::Style(BlockStyle::Heading1)),
        "##" => Some(ShortcutAction::Style(BlockStyle::Heading2)),
        "###" => Some(ShortcutAction::Style(BlockStyle::Heading3)),
        "####" => Some(ShortcutAction::Style(BlockStyle::Heading4)),
        "-" | "*" => Some(ShortcutAction::List(ListKind::Bullet)),
        "1." => Some(ShortcutAction::List(ListKind::Numbered)),
        "[]" | "[ ]" => Some(ShortcutAction::List(ListKind::Checklist { checked: false })),
        "[x]" | "[X]" => Some(ShortcutAction::List(ListKind::Checklist { checked: true })),
        ">" => Some(ShortcutAction::Style(BlockStyle::Quote)),
        "```" => Some(ShortcutAction::Style(BlockStyle::CodeBlock)),
        "---" if suffix_empty => Some(ShortcutAction::HorizontalRule),
        _ => None,
    };

    let Some(action) = action else {
        return false;
    };

    match action {
        ShortcutAction::Style(style) => {
            if let Block::Paragraph(p) = &mut doc.blocks[idx] {
                delete_runs_range(p, 0, offset);
                p.style = style;
                let (before, after) = style.default_spacing();
                p.space_before = before;
                p.space_after = after;
            }
            *sel = DocSelection::collapsed(DocPosition {
                block: idx,
                offset: 0,
            });
            true
        }
        ShortcutAction::List(list) => {
            if let Block::Paragraph(p) = &mut doc.blocks[idx] {
                delete_runs_range(p, 0, offset);
                p.list = list;
            }
            *sel = DocSelection::collapsed(DocPosition {
                block: idx,
                offset: 0,
            });
            true
        }
        ShortcutAction::HorizontalRule => {
            doc.blocks[idx] = Block::HorizontalRule;
            doc.blocks.insert(idx + 1, Block::paragraph(""));
            *sel = DocSelection::collapsed(DocPosition {
                block: idx + 1,
                offset: 0,
            });
            true
        }
    }
}

/// Insert text at the current selection with live Markdown shortcuts enabled (for interactive typing).
#[allow(dead_code)]
pub fn insert_text(doc: &mut Document, sel: &mut DocSelection, format: &TextFormat, text: &str) {
    insert_text_with_shortcuts(doc, sel, format, text, true);
}

/// Insert plain text at the current selection without triggering Markdown shortcuts (for paste).
pub fn insert_plain_text(
    doc: &mut Document,
    sel: &mut DocSelection,
    format: &TextFormat,
    text: &str,
) {
    insert_text_with_shortcuts(doc, sel, format, text, false);
}

/// Insert text at the current selection, optionally enabling live Markdown shortcuts.
pub fn insert_text_with_shortcuts(
    doc: &mut Document,
    sel: &mut DocSelection,
    format: &TextFormat,
    text: &str,
    markdown_shortcuts: bool,
) {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if text.is_empty() {
        return;
    }

    let had_selection = !sel.is_collapsed();
    if had_selection {
        delete_selection(doc, sel);
    }
    ensure_caret_in_paragraph(doc, sel);

    if markdown_shortcuts && !had_selection && text == " " && try_markdown_space_shortcut(doc, sel)
    {
        return;
    }

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");

    // Inside a code block, keep embedded newlines inside the single code block.
    let in_code_block = matches!(
        doc.blocks.get(sel.focus.block),
        Some(Block::Paragraph(p)) if p.style == BlockStyle::CodeBlock
    );

    if in_code_block || !normalized.contains('\n') {
        let added_chars = normalized.chars().count();
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(sel.focus.block) {
            insert_runs_at(
                p,
                sel.focus.offset,
                vec![Run::styled(normalized, format.clone())],
            );
        }
        let next = DocPosition {
            block: sel.focus.block,
            offset: sel.focus.offset + added_chars,
        };
        *sel = DocSelection::collapsed(next);
        clamp_selection(doc, sel);
        return;
    }

    let mut lines = normalized.split('\n').peekable();
    let mut local_fmt = format.clone();
    while let Some(line) = lines.next() {
        if !line.is_empty() {
            let added_chars = line.chars().count();
            if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(sel.focus.block) {
                insert_runs_at(p, sel.focus.offset, vec![Run::styled(line, format.clone())]);
            }
            let next = DocPosition {
                block: sel.focus.block,
                offset: sel.focus.offset + added_chars,
            };
            *sel = DocSelection::collapsed(next);
        }
        if lines.peek().is_some() {
            if markdown_shortcuts {
                insert_newline(doc, sel, &mut local_fmt);
            } else {
                split_paragraph_plain(doc, sel);
            }
        }
    }

    doc.ensure_non_empty();
    clamp_selection(doc, sel);
}

fn split_paragraph_plain(doc: &mut Document, sel: &mut DocSelection) {
    ensure_caret_in_paragraph(doc, sel);
    let idx = sel.focus.block;
    let offset = sel.focus.offset;
    let new_para = if let Block::Paragraph(p) = &mut doc.blocks[idx] {
        let (left, right) = split_runs_at(&p.runs, offset);
        p.runs = left;
        p.normalize_runs();
        let mut next = p.clone();
        if matches!(
            p.style,
            BlockStyle::Title
                | BlockStyle::Subtitle
                | BlockStyle::Heading1
                | BlockStyle::Heading2
                | BlockStyle::Heading3
                | BlockStyle::Heading4
        ) && right.is_empty()
        {
            next.style = BlockStyle::Normal;
            let (before, after) = BlockStyle::Normal.default_spacing();
            next.space_before = before;
            next.space_after = after;
            next.list = ListKind::None;
            next.indent = 0;
        } else if let ListKind::Checklist { .. } = p.list {
            next.list = ListKind::Checklist { checked: false };
        }
        next.runs = right;
        next.normalize_runs();
        next
    } else {
        ParagraphBlock::default()
    };

    doc.blocks.insert(idx + 1, Block::Paragraph(new_para));
    *sel = DocSelection::collapsed(DocPosition {
        block: idx + 1,
        offset: 0,
    });
}

/// Insert a newline / split the current block with smart word-processor behavior.
pub fn insert_newline(doc: &mut Document, sel: &mut DocSelection, typing_format: &mut TextFormat) {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !sel.is_collapsed() {
        delete_selection(doc, sel);
    }

    let idx = sel.focus.block;
    if !doc.blocks[idx].is_paragraph() {
        doc.blocks.insert(idx + 1, Block::paragraph(""));
        *sel = DocSelection::collapsed(DocPosition {
            block: idx + 1,
            offset: 0,
        });
        return;
    }

    let offset = sel.focus.offset;

    // Check Markdown Enter triggers on Normal non-list paragraphs.
    {
        let Block::Paragraph(p) = &doc.blocks[idx] else {
            unreachable!();
        };
        if p.style == BlockStyle::Normal && p.list == ListKind::None {
            let plain = p.plain_text();
            let char_len = plain.chars().count();
            if offset == char_len {
                if plain.trim() == "---" {
                    doc.blocks[idx] = Block::HorizontalRule;
                    doc.blocks.insert(idx + 1, Block::paragraph(""));
                    *sel = DocSelection::collapsed(DocPosition {
                        block: idx + 1,
                        offset: 0,
                    });
                    typing_format.clear_formatting();
                    return;
                }
                if let Some(rest) = plain.strip_prefix("```") {
                    let lang = rest.trim();
                    if !lang.contains(char::is_whitespace) {
                        let lang = lang.to_string();
                        if let Block::Paragraph(pm) = &mut doc.blocks[idx] {
                            pm.style = BlockStyle::CodeBlock;
                            let (before, after) = BlockStyle::CodeBlock.default_spacing();
                            pm.space_before = before;
                            pm.space_after = after;
                            pm.code_language = lang;
                            pm.runs = vec![Run::plain("")];
                        }
                        *sel = DocSelection::collapsed(DocPosition {
                            block: idx,
                            offset: 0,
                        });
                        typing_format.clear_formatting();
                        return;
                    }
                }
            }
        }
    }

    // Special behavior for CodeBlock: insert '\n' inside unless double-Enter on empty trailing line.
    let is_code_block = matches!(
        doc.blocks.get(idx),
        Some(Block::Paragraph(p)) if p.style == BlockStyle::CodeBlock
    );
    if is_code_block {
        let should_exit = match &doc.blocks[idx] {
            Block::Paragraph(p) => {
                let plain = p.plain_text();
                offset == plain.chars().count() && plain.ends_with('\n')
            }
            _ => false,
        };
        if should_exit {
            if let Block::Paragraph(p) = &mut doc.blocks[idx] {
                let char_len = p.char_len();
                if char_len > 0 {
                    delete_runs_range(p, char_len - 1, char_len);
                }
            }
            doc.blocks.insert(idx + 1, Block::paragraph(""));
            *sel = DocSelection::collapsed(DocPosition {
                block: idx + 1,
                offset: 0,
            });
            typing_format.clear_formatting();
            return;
        }
        if let Block::Paragraph(p) = &mut doc.blocks[idx] {
            insert_runs_at(p, offset, vec![Run::plain("\n")]);
        }
        *sel = DocSelection::collapsed(DocPosition {
            block: idx,
            offset: offset + 1,
        });
        return;
    }

    if let Block::Paragraph(p) = &mut doc.blocks[idx] {
        // Empty list item: reduce indent or exit list.
        if p.list != ListKind::None && p.char_len() == 0 {
            if p.indent > 0 {
                p.indent -= 1;
            } else {
                p.list = ListKind::None;
            }
            *sel = DocSelection::collapsed(DocPosition {
                block: idx,
                offset: 0,
            });
            return;
        }

        // Empty Quote or Callout: exit back to Normal paragraph.
        if matches!(p.style, BlockStyle::Quote | BlockStyle::Callout) && p.char_len() == 0 {
            p.style = BlockStyle::Normal;
            let (before, after) = BlockStyle::Normal.default_spacing();
            p.space_before = before;
            p.space_after = after;
            *sel = DocSelection::collapsed(DocPosition {
                block: idx,
                offset: 0,
            });
            return;
        }
    }

    // Standard paragraph split.
    let mut reset_format = false;
    let new_para = if let Block::Paragraph(p) = &mut doc.blocks[idx] {
        let (left, right) = split_runs_at(&p.runs, offset);
        let at_end = right.is_empty();
        p.runs = left;
        p.normalize_runs();

        let is_heading_like = matches!(
            p.style,
            BlockStyle::Title
                | BlockStyle::Subtitle
                | BlockStyle::Heading1
                | BlockStyle::Heading2
                | BlockStyle::Heading3
                | BlockStyle::Heading4
        );

        let mut next = ParagraphBlock {
            style: p.style,
            align: p.align,
            list: match p.list {
                ListKind::Checklist { .. } => ListKind::Checklist { checked: false },
                other => other,
            },
            indent: p.indent,
            line_spacing: p.line_spacing,
            space_before: p.space_before,
            space_after: p.space_after,
            code_language: String::new(),
            runs: right,
        };

        if is_heading_like && at_end {
            next.style = BlockStyle::Normal;
            let (before, after) = BlockStyle::Normal.default_spacing();
            next.space_before = before;
            next.space_after = after;
            next.list = ListKind::None;
            next.indent = 0;
            reset_format = true;
        }

        next.normalize_runs();
        next
    } else {
        ParagraphBlock::default()
    };

    doc.blocks.insert(idx + 1, Block::Paragraph(new_para));
    *sel = DocSelection::collapsed(DocPosition {
        block: idx + 1,
        offset: 0,
    });

    if reset_format {
        typing_format.clear_formatting();
    } else {
        sync_typing_format_from_caret(doc, sel, typing_format);
    }
}

/// Delete backward (Backspace key) with smart list/indent/style unwrapping and block merging.
pub fn backspace(
    doc: &mut Document,
    sel: &mut DocSelection,
    typing_format: &mut TextFormat,
) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);

    if !sel.is_collapsed() {
        let changed = delete_selection(doc, sel);
        sync_typing_format_from_caret(doc, sel, typing_format);
        return changed;
    }

    let pos = sel.focus;
    if !doc.blocks[pos.block].is_paragraph() {
        doc.blocks.remove(pos.block);
        doc.ensure_non_empty();
        if pos.block > 0 {
            let prev_idx = pos.block - 1;
            let prev_off = doc.blocks[prev_idx]
                .as_paragraph()
                .map(|p| p.char_len())
                .unwrap_or(0);
            *sel = DocSelection::collapsed(DocPosition {
                block: prev_idx,
                offset: prev_off,
            });
        } else {
            *sel = DocSelection::collapsed(DocPosition {
                block: 0,
                offset: 0,
            });
        }
        sync_typing_format_from_caret(doc, sel, typing_format);
        return true;
    }

    if pos.offset > 0 {
        if let Block::Paragraph(p) = &mut doc.blocks[pos.block] {
            delete_runs_range(p, pos.offset - 1, pos.offset);
        }
        *sel = DocSelection::collapsed(DocPosition {
            block: pos.block,
            offset: pos.offset - 1,
        });
        sync_typing_format_from_caret(doc, sel, typing_format);
        return true;
    }

    // Offset is 0: unwrap indent -> list -> non-Normal block style before merging upward.
    if let Block::Paragraph(p) = &mut doc.blocks[pos.block] {
        if p.indent > 0 {
            p.indent -= 1;
            return true;
        }
        if p.list != ListKind::None {
            p.list = ListKind::None;
            return true;
        }
        if p.style != BlockStyle::Normal {
            p.style = BlockStyle::Normal;
            let (before, after) = BlockStyle::Normal.default_spacing();
            p.space_before = before;
            p.space_after = after;
            p.code_language.clear();
            return true;
        }
    }

    if pos.block == 0 {
        return false;
    }

    match &doc.blocks[pos.block - 1] {
        Block::Paragraph(_) => {
            let Block::Paragraph(cur_p) = doc.blocks.remove(pos.block) else {
                unreachable!();
            };
            let prev_idx = pos.block - 1;
            let prev_len = if let Block::Paragraph(prev_p) = &mut doc.blocks[prev_idx] {
                let len = prev_p.char_len();
                prev_p.runs.extend(cur_p.runs);
                prev_p.normalize_runs();
                len
            } else {
                0
            };
            *sel = DocSelection::collapsed(DocPosition {
                block: prev_idx,
                offset: prev_len,
            });
            sync_typing_format_from_caret(doc, sel, typing_format);
            true
        }
        Block::HorizontalRule | Block::PageBreak | Block::Image(_) => {
            doc.blocks.remove(pos.block - 1);
            *sel = DocSelection::collapsed(DocPosition {
                block: pos.block - 1,
                offset: 0,
            });
            sync_typing_format_from_caret(doc, sel, typing_format);
            true
        }
        Block::Table(_) => false,
    }
}

/// Delete forward (Delete key): deletes selection, next char, or merges/deletes following block.
pub fn delete_forward(doc: &mut Document, sel: &mut DocSelection) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);

    if !sel.is_collapsed() {
        return delete_selection(doc, sel);
    }

    let pos = sel.focus;
    if !doc.blocks[pos.block].is_paragraph() {
        doc.blocks.remove(pos.block);
        doc.ensure_non_empty();
        clamp_selection(doc, sel);
        return true;
    }

    let cur_len = doc.blocks[pos.block]
        .as_paragraph()
        .map(|p| p.char_len())
        .unwrap_or(0);

    if pos.offset < cur_len {
        if let Block::Paragraph(p) = &mut doc.blocks[pos.block] {
            delete_runs_range(p, pos.offset, pos.offset + 1);
        }
        return true;
    }

    if pos.block + 1 >= doc.blocks.len() {
        return false;
    }

    match &doc.blocks[pos.block + 1] {
        Block::Paragraph(_) => {
            let Block::Paragraph(next_p) = doc.blocks.remove(pos.block + 1) else {
                unreachable!();
            };
            if let Block::Paragraph(cur_p) = &mut doc.blocks[pos.block] {
                cur_p.runs.extend(next_p.runs);
                cur_p.normalize_runs();
            }
            true
        }
        Block::HorizontalRule | Block::PageBreak | Block::Image(_) => {
            doc.blocks.remove(pos.block + 1);
            true
        }
        Block::Table(_) => false,
    }
}

/// Delete backward by one word (`Ctrl+Backspace`).
pub fn delete_word_backward(
    doc: &mut Document,
    sel: &mut DocSelection,
    typing_format: &mut TextFormat,
) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !sel.is_collapsed() {
        let changed = delete_selection(doc, sel);
        sync_typing_format_from_caret(doc, sel, typing_format);
        return changed;
    }

    let pos = sel.focus;
    let Some(Block::Paragraph(p)) = doc.blocks.get(pos.block) else {
        return backspace(doc, sel, typing_format);
    };
    if pos.offset == 0 {
        return backspace(doc, sel, typing_format);
    }

    let plain = p.plain_text();
    let target = prev_word_boundary(&plain, pos.offset);
    sel.focus = DocPosition {
        block: pos.block,
        offset: target,
    };
    let changed = delete_selection(doc, sel);
    sync_typing_format_from_caret(doc, sel, typing_format);
    changed
}

/// Delete forward by one word (`Ctrl+Delete`).
pub fn delete_word_forward(doc: &mut Document, sel: &mut DocSelection) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !sel.is_collapsed() {
        return delete_selection(doc, sel);
    }

    let pos = sel.focus;
    let Some(Block::Paragraph(p)) = doc.blocks.get(pos.block) else {
        return delete_forward(doc, sel);
    };
    let len = p.char_len();
    if pos.offset >= len {
        return delete_forward(doc, sel);
    }

    let plain = p.plain_text();
    let target = next_word_boundary(&plain, pos.offset);
    sel.focus = DocPosition {
        block: pos.block,
        offset: target,
    };
    delete_selection(doc, sel)
}

/// Move caret left by one char or one word, optionally extending the selection.
pub fn move_left(doc: &Document, sel: &mut DocSelection, extend: bool, word: bool) {
    clamp_selection(doc, sel);
    if !extend && !sel.is_collapsed() {
        let (start, _) = sel.ordered();
        *sel = DocSelection::collapsed(start);
        return;
    }

    let pos = sel.focus;
    let next = match doc.blocks.get(pos.block) {
        Some(Block::Paragraph(p)) if pos.offset > 0 => {
            let offset = if word {
                prev_word_boundary(&p.plain_text(), pos.offset)
            } else {
                pos.offset - 1
            };
            DocPosition {
                block: pos.block,
                offset,
            }
        }
        _ if pos.block > 0 => {
            let prev_block = pos.block - 1;
            let prev_offset = doc.blocks[prev_block]
                .as_paragraph()
                .map(|p| p.char_len())
                .unwrap_or(0);
            DocPosition {
                block: prev_block,
                offset: prev_offset,
            }
        }
        _ => pos,
    };

    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Move caret right by one char or one word, optionally extending the selection.
pub fn move_right(doc: &Document, sel: &mut DocSelection, extend: bool, word: bool) {
    clamp_selection(doc, sel);
    if !extend && !sel.is_collapsed() {
        let (_, end) = sel.ordered();
        *sel = DocSelection::collapsed(end);
        return;
    }

    let pos = sel.focus;
    let next = match doc.blocks.get(pos.block) {
        Some(Block::Paragraph(p)) if pos.offset < p.char_len() => {
            let offset = if word {
                next_word_boundary(&p.plain_text(), pos.offset)
            } else {
                pos.offset + 1
            };
            DocPosition {
                block: pos.block,
                offset,
            }
        }
        _ if pos.block + 1 < doc.blocks.len() => DocPosition {
            block: pos.block + 1,
            offset: 0,
        },
        _ => pos,
    };

    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Move caret to the start of the current block or start of the document (`doc_boundary = true`).
pub fn move_home(doc: &Document, sel: &mut DocSelection, extend: bool, doc_boundary: bool) {
    clamp_selection(doc, sel);
    let next = if doc_boundary {
        DocPosition {
            block: 0,
            offset: 0,
        }
    } else {
        DocPosition {
            block: sel.focus.block,
            offset: 0,
        }
    };
    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Move caret to the end of the current block or end of the document (`doc_boundary = true`).
pub fn move_end(doc: &Document, sel: &mut DocSelection, extend: bool, doc_boundary: bool) {
    clamp_selection(doc, sel);
    if doc.blocks.is_empty() {
        *sel = DocSelection::collapsed(DocPosition {
            block: 0,
            offset: 0,
        });
        return;
    }
    let block = if doc_boundary {
        doc.blocks.len() - 1
    } else {
        sel.focus.block
    };
    let offset = doc.blocks[block]
        .as_paragraph()
        .map(|p| p.char_len())
        .unwrap_or(0);
    let next = DocPosition { block, offset };
    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Jump caret up by one paragraph (`Ctrl+ArrowUp`), optionally extending the selection.
#[allow(dead_code)]
pub fn move_paragraph_up(doc: &Document, sel: &mut DocSelection, extend: bool) {
    clamp_selection(doc, sel);
    if doc.blocks.is_empty() {
        return;
    }
    let pos = sel.focus;
    let next = if pos.offset > 0 {
        DocPosition {
            block: pos.block,
            offset: 0,
        }
    } else if pos.block > 0 {
        DocPosition {
            block: pos.block - 1,
            offset: 0,
        }
    } else {
        DocPosition {
            block: 0,
            offset: 0,
        }
    };
    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Jump caret down by one paragraph (`Ctrl+ArrowDown`), optionally extending the selection.
#[allow(dead_code)]
pub fn move_paragraph_down(doc: &Document, sel: &mut DocSelection, extend: bool) {
    clamp_selection(doc, sel);
    if doc.blocks.is_empty() {
        return;
    }
    let pos = sel.focus;
    let next = if pos.block + 1 < doc.blocks.len() {
        DocPosition {
            block: pos.block + 1,
            offset: 0,
        }
    } else {
        let end_offset = doc.blocks[pos.block]
            .as_paragraph()
            .map(|p| p.char_len())
            .unwrap_or(0);
        DocPosition {
            block: pos.block,
            offset: end_offset,
        }
    };
    sel.focus = next;
    if !extend {
        sel.anchor = next;
    }
}

/// Select the entire document from `(0, 0)` to the end of the final block.
pub fn select_all(doc: &Document, sel: &mut DocSelection) {
    if doc.blocks.is_empty() {
        *sel = DocSelection::collapsed(DocPosition {
            block: 0,
            offset: 0,
        });
        return;
    }
    let last_block = doc.blocks.len() - 1;
    let last_offset = doc.blocks[last_block]
        .as_paragraph()
        .map(|p| p.char_len())
        .unwrap_or(0);
    sel.anchor = DocPosition {
        block: 0,
        offset: 0,
    };
    sel.focus = DocPosition {
        block: last_block,
        offset: last_offset,
    };
}

/// Select the word (or contiguous punctuation/whitespace token) at `pos` (double-click behavior).
pub fn select_word_at(doc: &Document, pos: DocPosition) -> DocSelection {
    let pos = doc.clamp_pos(pos);
    let Some(Block::Paragraph(p)) = doc.blocks.get(pos.block) else {
        return DocSelection::collapsed(pos);
    };
    let chars: Vec<char> = p.plain_text().chars().collect();
    if chars.is_empty() {
        return DocSelection::collapsed(pos);
    }

    let mut idx = pos.offset.min(chars.len());
    if idx == chars.len()
        || (char_word_class(chars[idx]) == WordClass::Whitespace
            && idx > 0
            && char_word_class(chars[idx - 1]) == WordClass::Word)
    {
        idx -= 1;
    }

    let cls = char_word_class(chars[idx]);
    let mut start = idx;
    while start > 0 && char_word_class(chars[start - 1]) == cls {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && char_word_class(chars[end]) == cls {
        end += 1;
    }

    DocSelection {
        anchor: DocPosition {
            block: pos.block,
            offset: start,
        },
        focus: DocPosition {
            block: pos.block,
            offset: end,
        },
    }
}

/// Select an entire block (triple-click behavior).
pub fn select_block(doc: &Document, block_idx: usize) -> DocSelection {
    if doc.blocks.is_empty() {
        return DocSelection::collapsed(DocPosition {
            block: 0,
            offset: 0,
        });
    }
    let block = block_idx.min(doc.blocks.len() - 1);
    let end_off = doc.blocks[block]
        .as_paragraph()
        .map(|p| p.char_len())
        .unwrap_or(0);
    DocSelection {
        anchor: DocPosition { block, offset: 0 },
        focus: DocPosition {
            block,
            offset: end_off,
        },
    }
}

/// Extract plain text covered by `sel`.
pub fn selected_plain_text(doc: &Document, sel: &DocSelection) -> String {
    if doc.blocks.is_empty() || sel.is_collapsed() {
        return String::new();
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    if clamped.is_collapsed() {
        return String::new();
    }
    let (start, end) = clamped.ordered();

    if start.block == end.block {
        return match &doc.blocks[start.block] {
            Block::Paragraph(p) => {
                let plain = p.plain_text();
                let s = char_index_to_byte(&plain, start.offset);
                let e = char_index_to_byte(&plain, end.offset);
                plain[s..e].to_string()
            }
            other => other.plain_text(),
        };
    }

    let mut parts = Vec::with_capacity(end.block - start.block + 1);
    for (b, block) in doc
        .blocks
        .iter()
        .enumerate()
        .take(end.block + 1)
        .skip(start.block)
    {
        let part = match block {
            Block::Paragraph(p) => {
                let plain = p.plain_text();
                if b == start.block {
                    let s = char_index_to_byte(&plain, start.offset);
                    plain[s..].to_string()
                } else if b == end.block {
                    let e = char_index_to_byte(&plain, end.offset);
                    plain[..e].to_string()
                } else {
                    plain
                }
            }
            other => other.plain_text(),
        };
        parts.push(part);
    }
    parts.join("\n")
}

/// Clone the rich blocks and styled runs covered by `sel` for internal rich copy/paste.
pub fn selected_runs_clone(doc: &Document, sel: &DocSelection) -> Vec<Block> {
    if doc.blocks.is_empty() || sel.is_collapsed() {
        return Vec::new();
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    if clamped.is_collapsed() {
        return Vec::new();
    }
    let (start, end) = clamped.ordered();

    if start.block == end.block {
        return match &doc.blocks[start.block] {
            Block::Paragraph(p) => {
                let mut cloned = p.clone();
                cloned.runs = extract_runs_range(&p.runs, start.offset, end.offset);
                cloned.normalize_runs();
                vec![Block::Paragraph(cloned)]
            }
            other => vec![other.clone()],
        };
    }

    let mut out = Vec::with_capacity(end.block - start.block + 1);
    for (b, block) in doc
        .blocks
        .iter()
        .enumerate()
        .take(end.block + 1)
        .skip(start.block)
    {
        match block {
            Block::Paragraph(p) => {
                let mut cloned = p.clone();
                if b == start.block {
                    cloned.runs = extract_runs_range(&p.runs, start.offset, p.char_len());
                    cloned.normalize_runs();
                } else if b == end.block {
                    cloned.runs = extract_runs_range(&p.runs, 0, end.offset);
                    cloned.normalize_runs();
                }
                out.push(Block::Paragraph(cloned));
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// Paste cloned rich blocks into `doc` at `sel`.
pub fn paste_rich_blocks(doc: &mut Document, sel: &mut DocSelection, blocks: &[Block]) {
    if blocks.is_empty() {
        return;
    }
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !sel.is_collapsed() {
        delete_selection(doc, sel);
    }

    if blocks.len() == 1 {
        match &blocks[0] {
            Block::Paragraph(in_p) => {
                ensure_caret_in_paragraph(doc, sel);
                let added = in_p.char_len();
                if let Block::Paragraph(cur) = &mut doc.blocks[sel.focus.block] {
                    if cur.char_len() == 0
                        && cur.style == BlockStyle::Normal
                        && cur.list == ListKind::None
                        && cur.indent == 0
                    {
                        *cur = in_p.clone();
                        cur.normalize_runs();
                    } else {
                        insert_runs_at(cur, sel.focus.offset, in_p.runs.clone());
                    }
                }
                *sel = DocSelection::collapsed(DocPosition {
                    block: sel.focus.block,
                    offset: sel.focus.offset + added,
                });
                clamp_selection(doc, sel);
            }
            non_para => {
                insert_block_after_caret(doc, sel, non_para.clone());
            }
        }
        return;
    }

    ensure_caret_in_paragraph(doc, sel);
    let idx = sel.focus.block;
    let offset = sel.focus.offset;

    let (left_runs, right_runs, cur_template) = if let Block::Paragraph(p) = &doc.blocks[idx] {
        let (l, r) = split_runs_at(&p.runs, offset);
        (l, r, p.clone())
    } else {
        (Vec::new(), Vec::new(), ParagraphBlock::default())
    };

    let mut replacement: Vec<Block> = Vec::with_capacity(blocks.len() + 2);
    let final_block_rel;
    let final_offset;

    let first_is_para = blocks[0].is_paragraph();
    let last_idx = blocks.len() - 1;

    if first_is_para {
        let Block::Paragraph(first_p) = &blocks[0] else {
            unreachable!();
        };
        let mut merged_first = if left_runs.is_empty()
            && cur_template.style == BlockStyle::Normal
            && cur_template.list == ListKind::None
            && cur_template.indent == 0
        {
            first_p.clone()
        } else {
            let mut p = cur_template.clone();
            p.runs = left_runs;
            p.runs.extend(first_p.runs.clone());
            p
        };
        merged_first.normalize_runs();
        replacement.push(Block::Paragraph(merged_first));

        for mid in &blocks[1..last_idx] {
            replacement.push(mid.clone());
        }

        match &blocks[last_idx] {
            Block::Paragraph(last_p) => {
                let mut merged_last = last_p.clone();
                let end_off = merged_last.char_len();
                merged_last.runs.extend(right_runs);
                merged_last.normalize_runs();
                final_block_rel = replacement.len();
                final_offset = end_off;
                replacement.push(Block::Paragraph(merged_last));
            }
            other => {
                replacement.push(other.clone());
                let mut trailing = ParagraphBlock {
                    runs: right_runs,
                    ..Default::default()
                };
                trailing.normalize_runs();
                final_block_rel = replacement.len();
                final_offset = 0;
                replacement.push(Block::Paragraph(trailing));
            }
        }
    } else {
        let has_left = !left_runs.is_empty();
        if has_left {
            let mut left_p = cur_template.clone();
            left_p.runs = left_runs;
            left_p.normalize_runs();
            replacement.push(Block::Paragraph(left_p));
        }

        for b in &blocks[..last_idx] {
            replacement.push(b.clone());
        }

        match &blocks[last_idx] {
            Block::Paragraph(last_p) => {
                let mut merged_last = last_p.clone();
                let end_off = merged_last.char_len();
                merged_last.runs.extend(right_runs);
                merged_last.normalize_runs();
                final_block_rel = replacement.len();
                final_offset = end_off;
                replacement.push(Block::Paragraph(merged_last));
            }
            other => {
                replacement.push(other.clone());
                let mut trailing = ParagraphBlock {
                    runs: right_runs,
                    ..Default::default()
                };
                trailing.normalize_runs();
                final_block_rel = replacement.len();
                final_offset = 0;
                replacement.push(Block::Paragraph(trailing));
            }
        }
    }

    doc.blocks.splice(idx..=idx, replacement);
    doc.ensure_non_empty();
    *sel = DocSelection::collapsed(DocPosition {
        block: idx + final_block_rel,
        offset: final_offset,
    });
    clamp_selection(doc, sel);
}

#[derive(Clone, Debug)]
enum ResolvedFormatOp {
    SetBold(bool),
    SetItalic(bool),
    SetUnderline(bool),
    SetStrikethrough(bool),
    SetCode(bool),
    SetSuperscript(bool),
    SetSubscript(bool),
    SetFontFamily(Option<String>),
    SetFontSize(Option<f32>),
    SetColor(Option<Rgba>),
    SetHighlight(Option<Rgba>),
    SetLink(Option<String>),
    ClearFormatting,
}

fn apply_resolved_to_format(fmt: &mut TextFormat, op: &ResolvedFormatOp) {
    match op {
        ResolvedFormatOp::SetBold(v) => fmt.bold = *v,
        ResolvedFormatOp::SetItalic(v) => fmt.italic = *v,
        ResolvedFormatOp::SetUnderline(v) => fmt.underline = *v,
        ResolvedFormatOp::SetStrikethrough(v) => fmt.strikethrough = *v,
        ResolvedFormatOp::SetCode(v) => fmt.code = *v,
        ResolvedFormatOp::SetSuperscript(v) => {
            fmt.superscript = *v;
            if *v {
                fmt.subscript = false;
            }
        }
        ResolvedFormatOp::SetSubscript(v) => {
            fmt.subscript = *v;
            if *v {
                fmt.superscript = false;
            }
        }
        ResolvedFormatOp::SetFontFamily(v) => fmt.font_family = v.clone(),
        ResolvedFormatOp::SetFontSize(v) => fmt.font_size = *v,
        ResolvedFormatOp::SetColor(v) => fmt.color = *v,
        ResolvedFormatOp::SetHighlight(v) => fmt.highlight = *v,
        ResolvedFormatOp::SetLink(v) => fmt.link = v.clone(),
        ResolvedFormatOp::ClearFormatting => fmt.clear_formatting(),
    }
}

fn all_selected_chars_satisfy(
    doc: &Document,
    start: DocPosition,
    end: DocPosition,
    pred: impl Fn(&TextFormat) -> bool,
) -> bool {
    let mut saw_any = false;
    for b in start.block..=end.block {
        let Some(Block::Paragraph(p)) = doc.blocks.get(b) else {
            continue;
        };
        let r_start = if b == start.block { start.offset } else { 0 };
        let r_end = if b == end.block {
            end.offset
        } else {
            p.char_len()
        };
        if r_start >= r_end {
            continue;
        }
        let slice = extract_runs_range(&p.runs, r_start, r_end);
        for run in slice {
            if !run.text.is_empty() {
                saw_any = true;
                if !pred(&run.format) {
                    return false;
                }
            }
        }
    }
    saw_any
}

/// Apply an inline formatting operation to the selection (or update `typing_format` if collapsed).
/// Returns `true` if any document block was actually mutated (`false` when only `typing_format`
/// changed or the operation was a no-op).
pub fn apply_inline_format(
    doc: &mut Document,
    sel: &mut DocSelection,
    typing_format: &mut TextFormat,
    op: FormatOp,
) -> bool {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);

    if sel.is_collapsed() {
        let resolved = match op {
            FormatOp::ToggleBold => ResolvedFormatOp::SetBold(!typing_format.bold),
            FormatOp::ToggleItalic => ResolvedFormatOp::SetItalic(!typing_format.italic),
            FormatOp::ToggleUnderline => ResolvedFormatOp::SetUnderline(!typing_format.underline),
            FormatOp::ToggleStrikethrough => {
                ResolvedFormatOp::SetStrikethrough(!typing_format.strikethrough)
            }
            FormatOp::ToggleCode => ResolvedFormatOp::SetCode(!typing_format.code),
            FormatOp::ToggleSuperscript => {
                ResolvedFormatOp::SetSuperscript(!typing_format.superscript)
            }
            FormatOp::ToggleSubscript => ResolvedFormatOp::SetSubscript(!typing_format.subscript),
            FormatOp::SetFontFamily(v) => ResolvedFormatOp::SetFontFamily(v),
            FormatOp::SetFontSize(v) => ResolvedFormatOp::SetFontSize(v),
            FormatOp::SetColor(v) => ResolvedFormatOp::SetColor(v),
            FormatOp::SetHighlight(v) => ResolvedFormatOp::SetHighlight(v),
            FormatOp::SetLink(v) => ResolvedFormatOp::SetLink(v),
            FormatOp::ClearFormatting => ResolvedFormatOp::ClearFormatting,
        };
        apply_resolved_to_format(typing_format, &resolved);
        return false;
    }

    let (start, end) = sel.ordered();
    let resolved =
        match op {
            FormatOp::ToggleBold => {
                ResolvedFormatOp::SetBold(!all_selected_chars_satisfy(doc, start, end, |f| f.bold))
            }
            FormatOp::ToggleItalic => {
                ResolvedFormatOp::SetItalic(!all_selected_chars_satisfy(doc, start, end, |f| {
                    f.italic
                }))
            }
            FormatOp::ToggleUnderline => {
                ResolvedFormatOp::SetUnderline(!all_selected_chars_satisfy(doc, start, end, |f| {
                    f.underline
                }))
            }
            FormatOp::ToggleStrikethrough => ResolvedFormatOp::SetStrikethrough(
                !all_selected_chars_satisfy(doc, start, end, |f| f.strikethrough),
            ),
            FormatOp::ToggleCode => {
                ResolvedFormatOp::SetCode(!all_selected_chars_satisfy(doc, start, end, |f| f.code))
            }
            FormatOp::ToggleSuperscript => ResolvedFormatOp::SetSuperscript(
                !all_selected_chars_satisfy(doc, start, end, |f| f.superscript),
            ),
            FormatOp::ToggleSubscript => {
                ResolvedFormatOp::SetSubscript(!all_selected_chars_satisfy(doc, start, end, |f| {
                    f.subscript
                }))
            }
            FormatOp::SetFontFamily(v) => ResolvedFormatOp::SetFontFamily(v),
            FormatOp::SetFontSize(v) => ResolvedFormatOp::SetFontSize(v),
            FormatOp::SetColor(v) => ResolvedFormatOp::SetColor(v),
            FormatOp::SetHighlight(v) => ResolvedFormatOp::SetHighlight(v),
            FormatOp::SetLink(v) => ResolvedFormatOp::SetLink(v),
            FormatOp::ClearFormatting => ResolvedFormatOp::ClearFormatting,
        };

    let mut changed = false;
    for b in start.block..=end.block {
        let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) else {
            continue;
        };
        let len = p.char_len();
        let r_start = if b == start.block { start.offset } else { 0 };
        let r_end = if b == end.block { end.offset } else { len };
        if r_start >= r_end {
            continue;
        }
        let (mut before, rest) = split_runs_at(&p.runs, r_start);
        let (mut mid, after) = split_runs_at(&rest, r_end - r_start);
        let mut block_changed = false;
        for run in &mut mid {
            let prev_fmt = run.format.clone();
            apply_resolved_to_format(&mut run.format, &resolved);
            if run.format != prev_fmt {
                block_changed = true;
            }
        }
        if block_changed {
            before.extend(mid);
            before.extend(after);
            p.runs = before;
            p.normalize_runs();
            changed = true;
        }
    }

    apply_resolved_to_format(typing_format, &resolved);
    changed
}

/// Return the effective [`TextFormat`] at the caret (or at the start of a non-collapsed selection).
pub fn effective_format(
    doc: &Document,
    sel: &DocSelection,
    typing_format: &TextFormat,
) -> TextFormat {
    if sel.is_collapsed() {
        return typing_format.clone();
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    for b in start.block..=end.block {
        let Some(Block::Paragraph(p)) = doc.blocks.get(b) else {
            continue;
        };
        let r_start = if b == start.block { start.offset } else { 0 };
        let r_end = if b == end.block {
            end.offset
        } else {
            p.char_len()
        };
        if r_start < r_end {
            if let Some(fmt) = format_of_char_at(p, r_start) {
                return fmt;
            }
        }
    }
    typing_format.clone()
}

/// Set the [`BlockStyle`] and default spacing on all paragraphs touched by `sel`.
/// Returns `true` if any block changed.
pub fn set_block_style(doc: &mut Document, sel: &DocSelection, style: BlockStyle) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    let (before, after) = style.default_spacing();
    let mut changed = false;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) {
            if p.style != style
                || (p.space_before - before).abs() > f32::EPSILON
                || (p.space_after - after).abs() > f32::EPSILON
            {
                p.style = style;
                p.space_before = before;
                p.space_after = after;
                changed = true;
            }
        }
    }
    changed
}

/// Set horizontal alignment on all paragraphs (and image blocks) touched by `sel`.
/// Returns `true` if any block changed.
pub fn set_alignment(doc: &mut Document, sel: &DocSelection, align: TextAlign) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    let mut changed = false;
    for b in start.block..=end.block {
        match doc.blocks.get_mut(b) {
            Some(Block::Paragraph(p)) if p.align != align => {
                p.align = align;
                changed = true;
            }
            Some(Block::Image(img)) if img.align != align => {
                img.align = align;
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

fn same_list_family(a: ListKind, b: ListKind) -> bool {
    matches!(
        (a, b),
        (ListKind::None, ListKind::None)
            | (ListKind::Bullet, ListKind::Bullet)
            | (ListKind::Numbered, ListKind::Numbered)
            | (ListKind::Checklist { .. }, ListKind::Checklist { .. })
    )
}

/// Toggle `list` on all paragraphs touched by `sel` (removes list if all already match `list`).
/// Returns `true` if any block changed.
pub fn toggle_list(doc: &mut Document, sel: &DocSelection, list: ListKind) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();

    let mut saw_para = false;
    let mut all_match = true;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get(b) {
            saw_para = true;
            if !same_list_family(p.list, list) {
                all_match = false;
                break;
            }
        }
    }
    if !saw_para {
        return false;
    }

    let target = if all_match { ListKind::None } else { list };
    let mut changed = false;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) {
            if p.list != target {
                p.list = target;
                changed = true;
            }
        }
    }
    changed
}

/// Adjust paragraph indentation level by `delta` (clamped to `0..=6`).
/// Returns `true` if any block changed.
pub fn adjust_indent(doc: &mut Document, sel: &DocSelection, delta: i8) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    let mut changed = false;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) {
            let next_indent = (p.indent as i16 + delta as i16).clamp(0, 6) as u8;
            if p.indent != next_indent {
                p.indent = next_indent;
                changed = true;
            }
        }
    }
    changed
}

/// Set line spacing multiplier on all paragraphs touched by `sel`.
/// Returns `true` if any block changed.
pub fn set_line_spacing(doc: &mut Document, sel: &DocSelection, spacing: f32) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let clamped_spacing = spacing.clamp(0.8, 4.0);
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    let mut changed = false;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) {
            if (p.line_spacing - clamped_spacing).abs() > f32::EPSILON {
                p.line_spacing = clamped_spacing;
                changed = true;
            }
        }
    }
    changed
}

/// Set spacing before/after (in points) on all paragraphs touched by `sel`.
/// Returns `true` if any block changed.
pub fn set_paragraph_spacing(
    doc: &mut Document,
    sel: &DocSelection,
    before: f32,
    after: f32,
) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    let before = before.max(0.0);
    let after = after.max(0.0);
    let mut clamped = *sel;
    clamp_selection(doc, &mut clamped);
    let (start, end) = clamped.ordered();
    let mut changed = false;
    for b in start.block..=end.block {
        if let Some(Block::Paragraph(p)) = doc.blocks.get_mut(b) {
            if (p.space_before - before).abs() > f32::EPSILON
                || (p.space_after - after).abs() > f32::EPSILON
            {
                p.space_before = before;
                p.space_after = after;
                changed = true;
            }
        }
    }
    changed
}

/// Insert a block (Table, Image, HorizontalRule, PageBreak, etc.) after the caret block,
/// or replace the current block if it is an empty Normal paragraph, and ensure a paragraph follows.
pub fn insert_block_after_caret(doc: &mut Document, sel: &mut DocSelection, block: Block) {
    doc.ensure_non_empty();
    clamp_selection(doc, sel);
    if !sel.is_collapsed() {
        delete_selection(doc, sel);
    }

    let idx = sel.focus.block;
    let replace_current = matches!(
        &doc.blocks[idx],
        Block::Paragraph(p)
            if p.style == BlockStyle::Normal
                && p.list == ListKind::None
                && p.indent == 0
                && p.char_len() == 0
    );

    let inserted_idx = if replace_current {
        doc.blocks[idx] = block;
        idx
    } else {
        let target = idx + 1;
        doc.blocks.insert(target, block);
        target
    };

    let after_idx = inserted_idx + 1;
    if after_idx >= doc.blocks.len() || !doc.blocks[after_idx].is_paragraph() {
        doc.blocks.insert(after_idx, Block::paragraph(""));
    }

    *sel = DocSelection::collapsed(DocPosition {
        block: after_idx,
        offset: 0,
    });
}

/// Insert a new empty row in the table at `block_idx` immediately after `after_row`.
pub fn table_add_row(doc: &mut Document, block_idx: usize, after_row: usize) -> bool {
    let Some(Block::Table(t)) = doc.blocks.get_mut(block_idx) else {
        return false;
    };
    let cols = t.num_cols().max(1);
    let insert_idx = (after_row + 1).min(t.rows.len());
    t.rows.insert(insert_idx, vec![TableCell::default(); cols]);
    true
}

/// Remove `row` from the table at `block_idx` (always keeping at least 1 row).
pub fn table_remove_row(doc: &mut Document, block_idx: usize, row: usize) -> bool {
    let Some(Block::Table(t)) = doc.blocks.get_mut(block_idx) else {
        return false;
    };
    if t.rows.len() <= 1 || row >= t.rows.len() {
        return false;
    }
    t.rows.remove(row);
    true
}

/// Insert a new column in the table at `block_idx` immediately after `after_col`.
pub fn table_add_col(doc: &mut Document, block_idx: usize, after_col: usize) -> bool {
    let Some(Block::Table(t)) = doc.blocks.get_mut(block_idx) else {
        return false;
    };
    let cur_cols = t.num_cols();
    let insert_idx = (after_col + 1).min(cur_cols);
    let header_row = t.header_row;
    for (ri, row) in t.rows.iter_mut().enumerate() {
        let mut cell = TableCell::default();
        if header_row && ri == 0 {
            cell.bold = true;
        }
        row.insert(insert_idx.min(row.len()), cell);
    }
    t.col_weights
        .insert(insert_idx.min(t.col_weights.len()), 1.0);
    true
}

/// Remove `col` from the table at `block_idx` (always keeping at least 1 column).
pub fn table_remove_col(doc: &mut Document, block_idx: usize, col: usize) -> bool {
    let Some(Block::Table(t)) = doc.blocks.get_mut(block_idx) else {
        return false;
    };
    if t.num_cols() <= 1 || col >= t.num_cols() {
        return false;
    }
    for row in &mut t.rows {
        if col < row.len() {
            row.remove(col);
        }
    }
    if col < t.col_weights.len() {
        t.col_weights.remove(col);
    }
    true
}

/// Find all non-overlapping matches of `query` across all paragraph blocks.
pub fn find_all(doc: &Document, query: &str, opts: FindOptions) -> Vec<FindMatch> {
    if query.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();

    if opts.case_sensitive {
        let q_chars: Vec<char> = query.chars().collect();
        let q_len = q_chars.len();
        if q_len == 0 {
            return matches;
        }
        for (block_idx, block) in doc.blocks.iter().enumerate() {
            let Block::Paragraph(p) = block else {
                continue;
            };
            let hay: Vec<char> = p.plain_text().chars().collect();
            if hay.len() < q_len {
                continue;
            }
            let mut i = 0;
            while i + q_len <= hay.len() {
                if hay[i..i + q_len] == q_chars[..] {
                    let end = i + q_len;
                    let word_ok = !opts.whole_word
                        || ((i == 0 || !is_word_char(hay[i - 1]))
                            && (end >= hay.len() || !is_word_char(hay[end])));
                    if word_ok {
                        matches.push(FindMatch {
                            block: block_idx,
                            start_char: i,
                            end_char: end,
                        });
                        i = end;
                        continue;
                    }
                }
                i += 1;
            }
        }
    } else {
        let q_lower: Vec<char> = query.chars().flat_map(|c| c.to_lowercase()).collect();
        let q_len = q_lower.len();
        if q_len == 0 {
            return matches;
        }
        for (block_idx, block) in doc.blocks.iter().enumerate() {
            let Block::Paragraph(p) = block else {
                continue;
            };
            let hay: Vec<char> = p.plain_text().chars().collect();
            let mut hay_lower = Vec::with_capacity(hay.len());
            let mut orig_start = Vec::with_capacity(hay.len());
            let mut orig_end = Vec::with_capacity(hay.len());
            for (orig_i, ch) in hay.iter().enumerate() {
                for lc in ch.to_lowercase() {
                    hay_lower.push(lc);
                    orig_start.push(orig_i);
                    orig_end.push(orig_i + 1);
                }
            }
            if hay_lower.len() < q_len {
                continue;
            }
            let mut i = 0;
            while i + q_len <= hay_lower.len() {
                let end_l = i + q_len;
                let aligned_start = i == 0 || orig_start[i] != orig_start[i - 1];
                let aligned_end =
                    end_l == hay_lower.len() || orig_start[end_l] != orig_start[end_l - 1];
                if aligned_start && aligned_end && hay_lower[i..end_l] == q_lower[..] {
                    let s_char = orig_start[i];
                    let e_char = orig_end[end_l - 1];
                    let word_ok = !opts.whole_word
                        || ((s_char == 0 || !is_word_char(hay[s_char - 1]))
                            && (e_char >= hay.len() || !is_word_char(hay[e_char])));
                    if word_ok {
                        matches.push(FindMatch {
                            block: block_idx,
                            start_char: s_char,
                            end_char: e_char,
                        });
                        i = end_l;
                        continue;
                    }
                }
                i += 1;
            }
        }
    }

    matches
}

/// Replace a single [`FindMatch`] in `doc`, preserving the inline formatting at `m.start_char`.
pub fn replace_match(doc: &mut Document, m: &FindMatch, replacement: &str) -> bool {
    let Some(Block::Paragraph(p)) = doc.blocks.get_mut(m.block) else {
        return false;
    };
    let len = p.char_len();
    if m.start_char > m.end_char || m.end_char > len {
        return false;
    }
    let fmt = format_of_char_at(p, m.start_char).unwrap_or_else(|| p.format_at_char(m.start_char));
    delete_runs_range(p, m.start_char, m.end_char);
    if !replacement.is_empty() {
        insert_runs_at(p, m.start_char, vec![Run::styled(replacement, fmt)]);
    }
    true
}

/// Replace all matches of `query` with `replacement`, returning the number of replacements made.
pub fn replace_all(doc: &mut Document, query: &str, replacement: &str, opts: FindOptions) -> usize {
    let matches = find_all(doc, query, opts);
    let mut count = 0usize;
    for m in matches.iter().rev() {
        if replace_match(doc, m, replacement) {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::TableBlock;

    fn caret(block: usize, offset: usize) -> DocSelection {
        DocSelection::collapsed(DocPosition { block, offset })
    }

    fn range(b1: usize, o1: usize, b2: usize, o2: usize) -> DocSelection {
        DocSelection {
            anchor: DocPosition {
                block: b1,
                offset: o1,
            },
            focus: DocPosition {
                block: b2,
                offset: o2,
            },
        }
    }

    #[test]
    fn insert_and_delete_utf8_emoji_and_accented() {
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        let mut fmt = TextFormat::default();

        insert_text(&mut doc, &mut sel, &fmt, "Café 🦀🚀!");
        assert_eq!(doc.blocks[0].plain_text(), "Café 🦀🚀!");
        assert_eq!(sel, caret(0, 8));

        // Move left twice (over '!' and '🚀') and insert text.
        move_left(&doc, &mut sel, false, false);
        move_left(&doc, &mut sel, false, false);
        assert_eq!(sel, caret(0, 6));
        insert_text(&mut doc, &mut sel, &fmt, "✨");
        assert_eq!(doc.blocks[0].plain_text(), "Café 🦀✨🚀!");

        // Backspace removes ✨ cleanly.
        assert!(backspace(&mut doc, &mut sel, &mut fmt));
        assert_eq!(doc.blocks[0].plain_text(), "Café 🦀🚀!");

        // Delete forward removes 🚀 cleanly.
        assert!(delete_forward(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "Café 🦀!");
    }

    #[test]
    fn delete_selection_across_multiple_blocks_and_non_paragraphs() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![
            Block::paragraph("First paragraph"),
            Block::HorizontalRule,
            Block::paragraph("Middle paragraph"),
            Block::paragraph("Last paragraph"),
        ];
        let mut sel = range(0, 6, 3, 5);
        assert!(delete_selection(&mut doc, &mut sel));
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].plain_text(), "First paragraph");
        assert_eq!(sel, caret(0, 6));
    }

    #[test]
    fn markdown_live_shortcuts_on_space_and_enter_and_suppressed_on_paste() {
        let fmt = TextFormat::default();

        // Heading 2 via "## "
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        insert_text(&mut doc, &mut sel, &fmt, "##");
        insert_text(&mut doc, &mut sel, &fmt, " ");
        insert_text(&mut doc, &mut sel, &fmt, "Section");
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert_eq!(p.style, BlockStyle::Heading2);
        assert_eq!(p.plain_text(), "Section");

        // Checklist via "[x] "
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        insert_text(&mut doc, &mut sel, &fmt, "[x]");
        insert_text(&mut doc, &mut sel, &fmt, " ");
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert_eq!(p.list, ListKind::Checklist { checked: true });
        assert_eq!(p.plain_text(), "");

        // Horizontal rule via "---" + Enter
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        let mut tf = TextFormat::default();
        insert_text(&mut doc, &mut sel, &tf, "---");
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.blocks[0], Block::HorizontalRule);
        assert_eq!(sel, caret(1, 0));

        // CodeBlock via "```rust" + Enter
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        insert_text(&mut doc, &mut sel, &tf, "```rust");
        insert_newline(&mut doc, &mut sel, &mut tf);
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert_eq!(p.style, BlockStyle::CodeBlock);
        assert_eq!(p.code_language, "rust");
        assert_eq!(p.plain_text(), "");

        // Paste with markdown_shortcuts = false does NOT trigger shortcuts.
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        insert_plain_text(&mut doc, &mut sel, &fmt, "#");
        insert_plain_text(&mut doc, &mut sel, &fmt, " ");
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert_eq!(p.style, BlockStyle::Normal);
        assert_eq!(p.plain_text(), "# ");
    }

    #[test]
    fn insert_newline_headings_lists_and_codeblock_double_enter() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![Block::heading(1, "Heading")];
        let mut sel = caret(0, 7);
        let mut tf = TextFormat::default();

        // Enter at end of Heading creates Normal paragraph below.
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(
            doc.blocks[1].as_paragraph().unwrap().style,
            BlockStyle::Normal
        );
        assert_eq!(sel, caret(1, 0));

        // Checklist continuation resets checked to false; empty item exits list.
        let mut p = ParagraphBlock::new(BlockStyle::Normal, "Task 1");
        p.list = ListKind::Checklist { checked: true };
        doc.blocks = vec![Block::Paragraph(p)];
        sel = caret(0, 6);
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(
            doc.blocks[1].as_paragraph().unwrap().list,
            ListKind::Checklist { checked: false }
        );
        // Pressing Enter on the empty second checklist item exits the list.
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.blocks[1].as_paragraph().unwrap().list, ListKind::None);

        // CodeBlock inserts \n and exits on double-Enter on empty trailing line.
        doc.blocks = vec![Block::Paragraph(ParagraphBlock::new(
            BlockStyle::CodeBlock,
            "let x = 1;",
        ))];
        sel = caret(0, 10);
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].plain_text(), "let x = 1;\n");
        insert_newline(&mut doc, &mut sel, &mut tf);
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.blocks[0].plain_text(), "let x = 1;");
        assert_eq!(
            doc.blocks[1].as_paragraph().unwrap().style,
            BlockStyle::Normal
        );
        assert_eq!(sel, caret(1, 0));
    }

    #[test]
    fn backspace_unwraps_indent_list_style_then_merges() {
        let mut doc = Document::new_blank();
        let mut p = ParagraphBlock::new(BlockStyle::Quote, "hello");
        p.list = ListKind::Bullet;
        p.indent = 1;
        doc.blocks = vec![Block::paragraph("prev"), Block::Paragraph(p)];
        let mut sel = caret(1, 0);
        let mut tf = TextFormat::default();

        assert!(backspace(&mut doc, &mut sel, &mut tf));
        assert_eq!(doc.blocks[1].as_paragraph().unwrap().indent, 0);

        assert!(backspace(&mut doc, &mut sel, &mut tf));
        assert_eq!(doc.blocks[1].as_paragraph().unwrap().list, ListKind::None);

        assert!(backspace(&mut doc, &mut sel, &mut tf));
        assert_eq!(
            doc.blocks[1].as_paragraph().unwrap().style,
            BlockStyle::Normal
        );

        assert!(backspace(&mut doc, &mut sel, &mut tf));
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].plain_text(), "prevhello");
        assert_eq!(sel, caret(0, 4));
    }

    #[test]
    fn word_navigation_and_deletion() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![Block::paragraph("hello world_2 foo")];
        let mut sel = caret(0, 0);
        let mut tf = TextFormat::default();

        move_right(&doc, &mut sel, false, true);
        assert_eq!(sel, caret(0, 5));
        move_right(&doc, &mut sel, false, true);
        assert_eq!(sel, caret(0, 13));
        move_left(&doc, &mut sel, false, true);
        assert_eq!(sel, caret(0, 6));

        assert!(delete_word_forward(&mut doc, &mut sel));
        assert_eq!(doc.blocks[0].plain_text(), "hello  foo");

        move_end(&doc, &mut sel, false, false);
        assert!(delete_word_backward(&mut doc, &mut sel, &mut tf));
        assert_eq!(doc.blocks[0].plain_text(), "hello  ");

        let word_sel = select_word_at(
            &doc,
            DocPosition {
                block: 0,
                offset: 2,
            },
        );
        assert_eq!(selected_plain_text(&doc, &word_sel), "hello");
    }

    #[test]
    fn inline_formatting_toggle_semantics_and_rich_copy_paste() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![Block::paragraph("Hello bold world")];
        let mut sel = range(0, 6, 0, 10);
        let mut tf = TextFormat::default();

        // Bold "bold"
        apply_inline_format(&mut doc, &mut sel, &mut tf, FormatOp::ToggleBold);
        assert!(effective_format(&doc, &sel, &tf).bold);

        // Expand selection to "Hello bold": partial bold -> turns ALL bold.
        sel = range(0, 0, 0, 10);
        apply_inline_format(&mut doc, &mut sel, &mut tf, FormatOp::ToggleBold);
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert!(p.runs[0].format.bold);
        assert_eq!(p.runs[0].text, "Hello bold");

        // Toggle bold again on "Hello bold": all bold -> turns ALL unbold.
        apply_inline_format(&mut doc, &mut sel, &mut tf, FormatOp::ToggleBold);
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert!(!p.runs[0].format.bold);
        assert_eq!(p.runs.len(), 1);

        // Superscript & Subscript are mutually exclusive.
        sel = range(0, 0, 0, 5);
        apply_inline_format(&mut doc, &mut sel, &mut tf, FormatOp::ToggleSuperscript);
        assert!(effective_format(&doc, &sel, &tf).superscript);
        apply_inline_format(&mut doc, &mut sel, &mut tf, FormatOp::ToggleSubscript);
        let eff = effective_format(&doc, &sel, &tf);
        assert!(eff.subscript && !eff.superscript);

        // Rich copy & paste preserves runs.
        let copied = selected_runs_clone(&doc, &sel);
        sel = caret(0, 16);
        paste_rich_blocks(&mut doc, &mut sel, &copied);
        assert_eq!(doc.blocks[0].plain_text(), "Hello bold worldHello");
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert!(p.runs.last().unwrap().format.subscript);
    }

    #[test]
    fn table_row_col_helpers_and_insert_block_after_caret() {
        let mut doc = Document::new_blank();
        let mut sel = caret(0, 0);
        insert_block_after_caret(
            &mut doc,
            &mut sel,
            Block::Table(TableBlock::new(2, 2, true)),
        );
        // Replaced empty Normal paragraph at 0, ensured paragraph at 1.
        assert!(matches!(doc.blocks[0], Block::Table(_)));
        assert!(doc.blocks[1].is_paragraph());
        assert_eq!(sel, caret(1, 0));

        assert!(table_add_row(&mut doc, 0, 1));
        assert!(table_add_col(&mut doc, 0, 1));
        if let Block::Table(t) = &doc.blocks[0] {
            assert_eq!(t.num_rows(), 3);
            assert_eq!(t.num_cols(), 3);
        }

        assert!(table_remove_row(&mut doc, 0, 2));
        assert!(table_remove_col(&mut doc, 0, 2));
        assert!(table_remove_row(&mut doc, 0, 1));
        // Cannot remove last remaining row.
        assert!(!table_remove_row(&mut doc, 0, 0));
    }

    #[test]
    fn find_and_replace_case_whole_word_and_preserves_format() {
        let mut doc = Document::new_blank();
        let bold = TextFormat {
            bold: true,
            ..Default::default()
        };
        doc.blocks = vec![Block::Paragraph(ParagraphBlock::with_runs(
            BlockStyle::Normal,
            vec![
                Run::plain("Cat "),
                Run::styled("cat", bold.clone()),
                Run::plain(" catalog CAT"),
            ],
        ))];

        let all_ci = find_all(
            &doc,
            "cat",
            FindOptions {
                case_sensitive: false,
                whole_word: false,
            },
        );
        assert_eq!(all_ci.len(), 4);

        let whole_ci = find_all(
            &doc,
            "cat",
            FindOptions {
                case_sensitive: false,
                whole_word: true,
            },
        );
        assert_eq!(whole_ci.len(), 3);

        let exact = find_all(
            &doc,
            "cat",
            FindOptions {
                case_sensitive: true,
                whole_word: true,
            },
        );
        assert_eq!(exact.len(), 1);
        assert!(replace_match(&mut doc, &exact[0], "dog"));
        assert_eq!(doc.blocks[0].plain_text(), "Cat dog catalog CAT");
        let p = doc.blocks[0].as_paragraph().unwrap();
        assert!(format_of_char_at(p, 4).unwrap().bold);

        let replaced = replace_all(
            &mut doc,
            "cat",
            "fox",
            FindOptions {
                case_sensitive: false,
                whole_word: true,
            },
        );
        assert_eq!(replaced, 2);
        assert_eq!(doc.blocks[0].plain_text(), "fox dog catalog fox");
    }

    #[test]
    fn block_formatting_lists_indent_and_multi_block_rich_paste() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![Block::paragraph("One"), Block::paragraph("Two")];
        let mut sel = range(0, 0, 1, 3);

        assert!(set_block_style(&mut doc, &sel, BlockStyle::Heading2));
        assert!(!set_block_style(&mut doc, &sel, BlockStyle::Heading2));
        assert_eq!(
            doc.blocks[0].as_paragraph().unwrap().style,
            BlockStyle::Heading2
        );
        assert_eq!(
            doc.blocks[1].as_paragraph().unwrap().style,
            BlockStyle::Heading2
        );

        assert!(set_alignment(&mut doc, &sel, TextAlign::Center));
        assert!(!set_alignment(&mut doc, &sel, TextAlign::Center));
        assert_eq!(
            doc.blocks[0].as_paragraph().unwrap().align,
            TextAlign::Center
        );

        assert!(toggle_list(&mut doc, &sel, ListKind::Bullet));
        assert_eq!(doc.blocks[0].as_paragraph().unwrap().list, ListKind::Bullet);
        // Toggling again removes list from all.
        assert!(toggle_list(&mut doc, &sel, ListKind::Bullet));
        assert_eq!(doc.blocks[0].as_paragraph().unwrap().list, ListKind::None);

        assert!(adjust_indent(&mut doc, &sel, 10));
        assert!(!adjust_indent(&mut doc, &sel, 1));
        assert_eq!(doc.blocks[0].as_paragraph().unwrap().indent, 6);
        assert!(adjust_indent(&mut doc, &sel, -20));
        assert!(!adjust_indent(&mut doc, &sel, -1));
        assert_eq!(doc.blocks[0].as_paragraph().unwrap().indent, 0);

        assert!(set_line_spacing(&mut doc, &sel, 1.5));
        assert!(!set_line_spacing(&mut doc, &sel, 1.5));
        assert!(set_paragraph_spacing(&mut doc, &sel, 4.0, 8.0));
        assert!(!set_paragraph_spacing(&mut doc, &sel, 4.0, 8.0));
        let p0 = doc.blocks[0].as_paragraph().unwrap();
        assert_eq!(p0.line_spacing, 1.5);
        assert_eq!((p0.space_before, p0.space_after), (4.0, 8.0));

        // Collapsed inline format only updates typing_format -> returns false.
        let mut collapsed_sel = caret(0, 0);
        let mut tf = TextFormat::default();
        assert!(!apply_inline_format(
            &mut doc,
            &mut collapsed_sel,
            &mut tf,
            FormatOp::ToggleBold
        ));
        assert!(tf.bold);
        // Non-collapsed inline format mutates runs -> returns true; clearing already-plain -> false.
        let mut word_sel = range(0, 0, 0, 3);
        assert!(!apply_inline_format(
            &mut doc,
            &mut word_sel,
            &mut tf,
            FormatOp::ClearFormatting
        ));
        assert!(apply_inline_format(
            &mut doc,
            &mut word_sel,
            &mut tf,
            FormatOp::ToggleBold
        ));

        // Multi-block rich copy & paste into a fresh doc preserves styles.
        select_all(&doc, &mut sel);
        let copied = selected_runs_clone(&doc, &sel);
        let mut target = Document::new_blank();
        let mut target_sel = caret(0, 0);
        paste_rich_blocks(&mut target, &mut target_sel, &copied);
        assert_eq!(target.blocks.len(), 2);
        assert_eq!(target.blocks[0].plain_text(), "One");
        assert_eq!(target.blocks[1].plain_text(), "Two");
        assert_eq!(
            target.blocks[0].as_paragraph().unwrap().style,
            BlockStyle::Heading2
        );
        assert_eq!(target_sel, caret(1, 3));
    }

    #[test]
    fn paragraph_up_and_down_navigation() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![
            Block::paragraph("First"),
            Block::paragraph("Second"),
            Block::paragraph("Third"),
        ];
        let mut sel = caret(1, 3);

        // Ctrl+Up from middle of paragraph -> start of same paragraph.
        move_paragraph_up(&doc, &mut sel, false);
        assert_eq!(sel, caret(1, 0));

        // Ctrl+Up from start of paragraph -> start of previous paragraph.
        move_paragraph_up(&doc, &mut sel, false);
        assert_eq!(sel, caret(0, 0));

        // Ctrl+Up at (0, 0) stays at (0, 0).
        move_paragraph_up(&doc, &mut sel, false);
        assert_eq!(sel, caret(0, 0));

        // Ctrl+Down moves to start of next paragraph, and on last paragraph jumps to its end.
        move_paragraph_down(&doc, &mut sel, false);
        assert_eq!(sel, caret(1, 0));
        move_paragraph_down(&doc, &mut sel, true);
        assert_eq!(sel, range(1, 0, 2, 0));
        move_paragraph_down(&doc, &mut sel, true);
        assert_eq!(sel, range(1, 0, 2, 5));
    }
}
