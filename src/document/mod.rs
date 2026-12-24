//! Core rich-text document model for Wooly Docs.

pub mod editor;
pub mod history;
pub mod io;
pub mod templates;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// RGBA color serialized cleanly as `[r, g, b, a]`.
pub type Rgba = [u8; 4];

/// Paragraph horizontal alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlign {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
            Self::Justify => "Justify",
        }
    }
}

/// Semantic block style for text paragraphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlockStyle {
    #[default]
    Normal,
    Title,
    Subtitle,
    Heading1,
    Heading2,
    Heading3,
    Heading4,
    Quote,
    CodeBlock,
    Callout,
}

impl BlockStyle {
    pub const ALL: [Self; 10] = [
        Self::Normal,
        Self::Title,
        Self::Subtitle,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Heading4,
        Self::Quote,
        Self::CodeBlock,
        Self::Callout,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Title => "Title",
            Self::Subtitle => "Subtitle",
            Self::Heading1 => "Heading 1",
            Self::Heading2 => "Heading 2",
            Self::Heading3 => "Heading 3",
            Self::Heading4 => "Heading 4",
            Self::Quote => "Quote",
            Self::CodeBlock => "Code Block",
            Self::Callout => "Callout",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Title => "Title",
            Self::Subtitle => "Subtitle",
            Self::Heading1 => "H1",
            Self::Heading2 => "H2",
            Self::Heading3 => "H3",
            Self::Heading4 => "H4",
            Self::Quote => "Quote",
            Self::CodeBlock => "Code",
            Self::Callout => "Callout",
        }
    }

    /// Heading level 1..=4 for outline generation (Title is treated as level 0).
    pub fn heading_level(self) -> Option<u8> {
        match self {
            Self::Title => Some(0),
            Self::Heading1 => Some(1),
            Self::Heading2 => Some(2),
            Self::Heading3 => Some(3),
            Self::Heading4 => Some(4),
            _ => None,
        }
    }

    /// Default font size in typographic points for this block style.
    pub fn default_font_size(self) -> f32 {
        match self {
            Self::Normal => 11.5,
            Self::Title => 26.0,
            Self::Subtitle => 15.0,
            Self::Heading1 => 20.0,
            Self::Heading2 => 16.0,
            Self::Heading3 => 13.5,
            Self::Heading4 => 12.0,
            Self::Quote => 11.5,
            Self::CodeBlock => 10.5,
            Self::Callout => 11.5,
        }
    }

    /// Default bold flag for this block style.
    pub fn default_bold(self) -> bool {
        matches!(
            self,
            Self::Title | Self::Heading1 | Self::Heading2 | Self::Heading3 | Self::Heading4
        )
    }

    /// Default italic flag for this block style.
    pub fn default_italic(self) -> bool {
        matches!(self, Self::Quote)
    }

    /// Default spacing (before_pt, after_pt) for this block style.
    pub fn default_spacing(self) -> (f32, f32) {
        match self {
            Self::Normal => (0.0, 6.0),
            Self::Title => (0.0, 6.0),
            Self::Subtitle => (0.0, 12.0),
            Self::Heading1 => (16.0, 6.0),
            Self::Heading2 => (13.0, 5.0),
            Self::Heading3 => (10.0, 4.0),
            Self::Heading4 => (8.0, 3.0),
            Self::Quote => (6.0, 8.0),
            Self::CodeBlock => (6.0, 8.0),
            Self::Callout => (6.0, 8.0),
        }
    }
}

/// List marker style on a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ListKind {
    #[default]
    None,
    Bullet,
    Numbered,
    Checklist { checked: bool },
}

/// Inline character formatting applied to a [`Run`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextFormat {
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub color: Option<Rgba>,
    pub highlight: Option<Rgba>,
    pub link: Option<String>,
}

impl Default for TextFormat {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: None,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            code: false,
            superscript: false,
            subscript: false,
            color: None,
            highlight: None,
            link: None,
        }
    }
}

impl TextFormat {
    pub fn clear_formatting(&mut self) {
        *self = Self::default();
    }

    #[allow(dead_code)]
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// Contiguous span of text with uniform [`TextFormat`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub text: String,
    #[serde(default)]
    pub format: TextFormat,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            format: TextFormat::default(),
        }
    }

    pub fn styled(text: impl Into<String>, format: TextFormat) -> Self {
        Self {
            text: text.into(),
            format,
        }
    }
}

/// Paragraph block data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParagraphBlock {
    pub style: BlockStyle,
    pub align: TextAlign,
    pub list: ListKind,
    pub indent: u8,
    pub line_spacing: f32,
    pub space_before: f32,
    pub space_after: f32,
    pub code_language: String,
    pub runs: Vec<Run>,
}

impl Default for ParagraphBlock {
    fn default() -> Self {
        let (before, after) = BlockStyle::Normal.default_spacing();
        Self {
            style: BlockStyle::Normal,
            align: TextAlign::Left,
            list: ListKind::None,
            indent: 0,
            line_spacing: 1.35,
            space_before: before,
            space_after: after,
            code_language: String::new(),
            runs: vec![Run::plain("")],
        }
    }
}

impl ParagraphBlock {
    pub fn new(style: BlockStyle, text: impl Into<String>) -> Self {
        let (before, after) = style.default_spacing();
        Self {
            style,
            space_before: before,
            space_after: after,
            runs: vec![Run::plain(text)],
            ..Self::default()
        }
    }

    pub fn with_runs(style: BlockStyle, runs: Vec<Run>) -> Self {
        let (before, after) = style.default_spacing();
        let mut p = Self {
            style,
            space_before: before,
            space_after: after,
            runs,
            ..Self::default()
        };
        p.normalize_runs();
        p
    }

    /// Plain concatenated text of all runs.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for run in &self.runs {
            out.push_str(&run.text);
        }
        out
    }

    /// Total UTF-8 byte length across all runs.
    #[allow(dead_code)]
    pub fn byte_len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum()
    }

    /// Total Unicode scalar (`char`) count across all runs.
    pub fn char_len(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    /// Convert a char offset into a clamped UTF-8 byte offset within `plain_text()`.
    #[allow(dead_code)]
    pub fn char_to_byte(&self, char_idx: usize) -> usize {
        let mut remaining = char_idx;
        let mut byte_pos = 0usize;
        for run in &self.runs {
            for (b, _) in run.text.char_indices() {
                if remaining == 0 {
                    return byte_pos + b;
                }
                remaining -= 1;
            }
            byte_pos += run.text.len();
        }
        byte_pos
    }

    /// Convert a byte offset into a char offset within `plain_text()`.
    #[allow(dead_code)]
    pub fn byte_to_char(&self, byte_idx: usize) -> usize {
        let mut chars = 0usize;
        let mut seen = 0usize;
        for run in &self.runs {
            if byte_idx <= seen + run.text.len() {
                let local = byte_idx.saturating_sub(seen).min(run.text.len());
                // Snap to valid char boundary if needed.
                let mut snapped = local;
                while snapped > 0 && !run.text.is_char_boundary(snapped) {
                    snapped -= 1;
                }
                return chars + run.text[..snapped].chars().count();
            }
            chars += run.text.chars().count();
            seen += run.text.len();
        }
        chars
    }

    /// Return the [`TextFormat`] active at a given char offset (preferring the preceding char when > 0).
    pub fn format_at_char(&self, char_idx: usize) -> TextFormat {
        if self.runs.is_empty() {
            return TextFormat::default();
        }
        if char_idx == 0 {
            return self.runs[0].format.clone();
        }
        let target = char_idx.saturating_sub(1);
        let mut cursor = 0usize;
        for run in &self.runs {
            let len = run.text.chars().count();
            if target < cursor + len {
                return run.format.clone();
            }
            cursor += len;
        }
        self.runs.last().map(|r| r.format.clone()).unwrap_or_default()
    }

    /// Merge adjacent runs with identical formatting and ensure at least one run exists.
    pub fn normalize_runs(&mut self) {
        let mut merged: Vec<Run> = Vec::with_capacity(self.runs.len().max(1));
        for run in self.runs.drain(..) {
            if run.text.is_empty() {
                continue;
            }
            if let Some(last) = merged.last_mut() {
                if last.format == run.format {
                    last.text.push_str(&run.text);
                    continue;
                }
            }
            merged.push(run);
        }
        if merged.is_empty() {
            merged.push(Run::plain(""));
        }
        self.runs = merged;
    }
}

/// Editable table cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableCell {
    pub text: String,
    pub align: TextAlign,
    pub bold: bool,
    pub bg_color: Option<Rgba>,
}

impl Default for TableCell {
    fn default() -> Self {
        Self {
            text: String::new(),
            align: TextAlign::Left,
            bold: false,
            bg_color: None,
        }
    }
}

/// Table block data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableBlock {
    pub rows: Vec<Vec<TableCell>>,
    pub header_row: bool,
    pub col_weights: Vec<f32>,
}

impl Default for TableBlock {
    fn default() -> Self {
        Self::new(3, 3, true)
    }
}

impl TableBlock {
    pub fn new(row_count: usize, col_count: usize, header_row: bool) -> Self {
        let r = row_count.max(1);
        let c = col_count.max(1);
        let mut rows = Vec::with_capacity(r);
        for ri in 0..r {
            let mut row = Vec::with_capacity(c);
            for ci in 0..c {
                let mut cell = TableCell::default();
                if header_row && ri == 0 {
                    cell.bold = true;
                    cell.text = format!("Column {}", ci + 1);
                }
                row.push(cell);
            }
            rows.push(row);
        }
        Self {
            rows,
            header_row,
            col_weights: vec![1.0; c],
        }
    }

    pub fn num_rows(&self) -> usize {
        self.rows.len()
    }

    pub fn num_cols(&self) -> usize {
        self.rows.first().map(|r| r.len()).unwrap_or(0)
    }
}

/// Embedded image block referencing an image asset in [`Document::images`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageBlock {
    pub image_id: String,
    /// Width as a fraction of the printable content width (`0.1..=1.0`).
    pub width_fraction: f32,
    pub align: TextAlign,
    pub caption: String,
}

impl Default for ImageBlock {
    fn default() -> Self {
        Self {
            image_id: String::new(),
            width_fraction: 0.75,
            align: TextAlign::Center,
            caption: String::new(),
        }
    }
}

/// Raw embedded image asset stored inside the document (PNG/JPEG/WebP bytes + natural dimensions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageAsset {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    /// Encoded image bytes (serialized as base64 in JSON or stored as separate file in `.wdoc` zip).
    #[serde(with = "base64_bytes")]
    pub bytes: Vec<u8>,
}

/// A single top-level block in the document flow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Block {
    Paragraph(ParagraphBlock),
    Table(TableBlock),
    Image(ImageBlock),
    HorizontalRule,
    PageBreak,
}

impl Block {
    pub fn paragraph(text: impl Into<String>) -> Self {
        Self::Paragraph(ParagraphBlock::new(BlockStyle::Normal, text))
    }

    pub fn heading(level: u8, text: impl Into<String>) -> Self {
        let style = match level {
            0 => BlockStyle::Title,
            1 => BlockStyle::Heading1,
            2 => BlockStyle::Heading2,
            3 => BlockStyle::Heading3,
            _ => BlockStyle::Heading4,
        };
        Self::Paragraph(ParagraphBlock::new(style, text))
    }

    pub fn as_paragraph(&self) -> Option<&ParagraphBlock> {
        match self {
            Self::Paragraph(p) => Some(p),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn as_paragraph_mut(&mut self) -> Option<&mut ParagraphBlock> {
        match self {
            Self::Paragraph(p) => Some(p),
            _ => None,
        }
    }

    pub fn is_paragraph(&self) -> bool {
        matches!(self, Self::Paragraph(_))
    }

    pub fn plain_text(&self) -> String {
        match self {
            Self::Paragraph(p) => p.plain_text(),
            Self::Table(t) => t
                .rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| c.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Image(img) => img.caption.clone(),
            Self::HorizontalRule => "---".to_string(),
            Self::PageBreak => String::new(),
        }
    }
}

/// Paper dimensions preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PageSize {
    #[default]
    Letter,
    A4,
    Legal,
    A5,
}

impl PageSize {
    pub const ALL: [Self; 4] = [Self::Letter, Self::A4, Self::Legal, Self::A5];

    pub fn label(self) -> &'static str {
        match self {
            Self::Letter => "Letter (8.5 × 11 in)",
            Self::A4 => "A4 (210 × 297 mm)",
            Self::Legal => "Legal (8.5 × 14 in)",
            Self::A5 => "A5 (148 × 210 mm)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Letter => "Letter",
            Self::A4 => "A4",
            Self::Legal => "Legal",
            Self::A5 => "A5",
        }
    }

    /// Portrait `(width_pt, height_pt)` at 72 pt/in.
    pub fn portrait_pt(self) -> (f32, f32) {
        match self {
            Self::Letter => (612.0, 792.0),
            Self::A4 => (595.28, 841.89),
            Self::Legal => (612.0, 1008.0),
            Self::A5 => (419.53, 595.28),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PageOrientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    #[default]
    Paginated,
    Pageless,
}

/// Paper surface appearance in the canvas well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PaperTheme {
    /// Crisp white paper (#ffffff) with dark ink — matches wooly-paint's iconic white canvas.
    #[default]
    White,
    /// Warm sepia paper for comfortable long-form reading.
    Sepia,
    /// OLED dark paper (#141414) with crisp light ink.
    Dark,
}

impl PaperTheme {
    pub const ALL: [Self; 3] = [Self::White, Self::Sepia, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Sepia => "Sepia",
            Self::Dark => "Dark",
        }
    }
}

/// Page setup & typography defaults for a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSetup {
    pub size: PageSize,
    pub orientation: PageOrientation,
    pub view_mode: ViewMode,
    pub paper_theme: PaperTheme,
    /// Margins in points (72 pt = 1 inch).
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
    /// Pageless reading column width in points.
    pub pageless_width: f32,
    pub default_font: String,
    pub default_font_size: f32,
    pub show_header: bool,
    pub header_text: String,
    pub show_footer: bool,
    pub footer_text: String,
    pub show_page_numbers: bool,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: PageSize::Letter,
            orientation: PageOrientation::Portrait,
            view_mode: ViewMode::Paginated,
            paper_theme: PaperTheme::White,
            margin_top: 72.0,
            margin_bottom: 72.0,
            margin_left: 72.0,
            margin_right: 72.0,
            pageless_width: 680.0,
            default_font: "Adwaita Sans".to_string(),
            default_font_size: 11.5,
            show_header: false,
            header_text: String::new(),
            show_footer: true,
            footer_text: String::new(),
            show_page_numbers: true,
        }
    }
}

impl PageSetup {
    /// Active `(width_pt, height_pt)` accounting for orientation.
    pub fn page_dimensions_pt(&self) -> (f32, f32) {
        let (w, h) = self.size.portrait_pt();
        match self.orientation {
            PageOrientation::Portrait => (w, h),
            PageOrientation::Landscape => (h, w),
        }
    }

    pub fn content_width_pt(&self) -> f32 {
        match self.view_mode {
            ViewMode::Paginated => {
                let (w, _) = self.page_dimensions_pt();
                (w - self.margin_left - self.margin_right).max(160.0)
            }
            ViewMode::Pageless => self.pageless_width.clamp(360.0, 1200.0),
        }
    }

    pub fn content_height_pt(&self) -> f32 {
        let (_, h) = self.page_dimensions_pt();
        (h - self.margin_top - self.margin_bottom).max(160.0)
    }
}

/// Anchored document comment / note shown in the left sidebar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocComment {
    pub id: u64,
    pub block_idx: usize,
    pub quote: String,
    pub text: String,
    pub resolved: bool,
}

/// Position inside the document flow (`block_idx`, Unicode `char_idx` inside paragraph).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct DocPosition {
    pub block: usize,
    pub offset: usize,
}

/// Anchor + focus selection in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DocSelection {
    pub anchor: DocPosition,
    pub focus: DocPosition,
}

impl DocSelection {
    pub fn collapsed(pos: DocPosition) -> Self {
        Self {
            anchor: pos,
            focus: pos,
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }

    pub fn ordered(&self) -> (DocPosition, DocPosition) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }
}

/// Active focus inside a table cell (if editing a table rather than a paragraph).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableFocus {
    pub block_idx: usize,
    pub row: usize,
    pub col: usize,
}

/// Outline heading item extracted from a [`Document`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineItem {
    pub block_idx: usize,
    pub level: u8,
    pub text: String,
}

/// Live computed statistics for the status bar and stats panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocStats {
    pub words: usize,
    pub chars_with_spaces: usize,
    pub chars_without_spaces: usize,
    pub paragraphs: usize,
    pub sentences: usize,
    pub headings: usize,
    pub tables: usize,
    pub images: usize,
    pub reading_minutes: usize,
    pub speaking_minutes: usize,
}

/// Complete rich-text document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub title: String,
    #[serde(skip)]
    pub path: Option<PathBuf>,
    pub blocks: Vec<Block>,
    pub page_setup: PageSetup,
    pub images: HashMap<String, ImageAsset>,
    pub comments: Vec<DocComment>,
    pub word_goal: u32,
    pub next_comment_id: u64,
    pub next_image_id: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new_blank()
    }
}

impl Document {
    pub fn new_blank() -> Self {
        Self {
            title: "Untitled".to_string(),
            path: None,
            blocks: vec![Block::paragraph("")],
            page_setup: PageSetup::default(),
            images: HashMap::new(),
            comments: Vec::new(),
            word_goal: 0,
            next_comment_id: 1,
            next_image_id: 1,
        }
    }

    /// Ensure the document always contains at least one block.
    pub fn ensure_non_empty(&mut self) {
        if self.blocks.is_empty() {
            self.blocks.push(Block::paragraph(""));
        }
    }

    /// Compute outline items from Title and Heading1..Heading4 paragraphs.
    pub fn outline(&self) -> Vec<OutlineItem> {
        let mut items = Vec::new();
        for (idx, block) in self.blocks.iter().enumerate() {
            if let Block::Paragraph(p) = block {
                if let Some(level) = p.style.heading_level() {
                    let text = p.plain_text();
                    let trimmed = text.trim();
                    items.push(OutlineItem {
                        block_idx: idx,
                        level,
                        text: if trimmed.is_empty() {
                            format!("Untitled {}", p.style.short_label())
                        } else {
                            trimmed.to_string()
                        },
                    });
                }
            }
        }
        items
    }

    /// Compute word count, char count, reading time, etc.
    pub fn stats(&self) -> DocStats {
        let mut s = DocStats::default();
        for block in &self.blocks {
            match block {
                Block::Paragraph(p) => {
                    let text = p.plain_text();
                    if !text.trim().is_empty() {
                        s.paragraphs += 1;
                    }
                    if p.style.heading_level().is_some() {
                        s.headings += 1;
                    }
                    count_text_stats(&text, &mut s);
                }
                Block::Table(t) => {
                    s.tables += 1;
                    for row in &t.rows {
                        for cell in row {
                            count_text_stats(&cell.text, &mut s);
                        }
                    }
                }
                Block::Image(img) => {
                    s.images += 1;
                    count_text_stats(&img.caption, &mut s);
                }
                Block::HorizontalRule | Block::PageBreak => {}
            }
        }
        s.reading_minutes = if s.words == 0 {
            0
        } else {
            s.words.div_ceil(225)
        };
        s.speaking_minutes = if s.words == 0 {
            0
        } else {
            s.words.div_ceil(135)
        };
        s
    }

    /// Return the numbered list item number (1-based) for `block_idx` by walking backwards through
    /// contiguous `ListKind::Numbered` siblings at the same indent level.
    pub fn numbered_list_index(&self, block_idx: usize) -> usize {
        let Some(Block::Paragraph(cur)) = self.blocks.get(block_idx) else {
            return 1;
        };
        if cur.list != ListKind::Numbered {
            return 1;
        }
        let target_indent = cur.indent;
        let mut count = 1usize;
        let mut i = block_idx;
        while i > 0 {
            i -= 1;
            match &self.blocks[i] {
                Block::Paragraph(prev) => {
                    if prev.list == ListKind::Numbered && prev.indent == target_indent {
                        count += 1;
                    } else if prev.list != ListKind::None && prev.indent > target_indent {
                        // Nested sub-list item; keep counting parent level
                        continue;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        count
    }

    /// Clamp a [`DocPosition`] to valid block and char indices.
    pub fn clamp_pos(&self, pos: DocPosition) -> DocPosition {
        if self.blocks.is_empty() {
            return DocPosition { block: 0, offset: 0 };
        }
        let block = pos.block.min(self.blocks.len() - 1);
        let offset = match &self.blocks[block] {
            Block::Paragraph(p) => pos.offset.min(p.char_len()),
            _ => 0,
        };
        DocPosition { block, offset }
    }

    /// Add an embedded image asset from raw encoded image bytes, returning its asset ID.
    pub fn add_image_bytes(&mut self, name: String, bytes: Vec<u8>) -> anyhow::Result<String> {
        let format = image::guess_format(&bytes)
            .map_err(|e| anyhow::anyhow!("unsupported image format: {e}"))?;
        let decoded = image::load_from_memory_with_format(&bytes, format)?;
        let width = decoded.width().max(1);
        let height = decoded.height().max(1);
        let mime = match format {
            image::ImageFormat::Png => "image/png",
            image::ImageFormat::Jpeg => "image/jpeg",
            image::ImageFormat::WebP => "image/webp",
            image::ImageFormat::Gif => "image/gif",
            image::ImageFormat::Bmp => "image/bmp",
            _ => "application/octet-stream",
        }
        .to_string();
        let id = format!("img_{}", self.next_image_id);
        self.next_image_id += 1;
        self.images.insert(
            id.clone(),
            ImageAsset {
                id: id.clone(),
                name,
                mime,
                width,
                height,
                bytes,
            },
        );
        Ok(id)
    }

    /// Add a comment anchored to a block.
    pub fn add_comment(&mut self, block_idx: usize, quote: String, text: String) -> u64 {
        let id = self.next_comment_id;
        self.next_comment_id += 1;
        self.comments.push(DocComment {
            id,
            block_idx,
            quote,
            text,
            resolved: false,
        });
        id
    }
}

fn count_text_stats(text: &str, s: &mut DocStats) {
    s.words += text.split_whitespace().count();
    for ch in text.chars() {
        s.chars_with_spaces += 1;
        if !ch.is_whitespace() {
            s.chars_without_spaces += 1;
        }
        if matches!(ch, '.' | '!' | '?') {
            s.sentences += 1;
        }
    }
}

/// Minimal dependency-free base64 serde helper for embedded image bytes in JSON.
mod base64_bytes {
    use serde::{Deserializer, Serializer};

    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        serializer.serialize_str(&out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let s: String = serde::Deserialize::deserialize(deserializer)?;
        let mut out = Vec::with_capacity(s.len() * 3 / 4);
        let mut buf = 0u32;
        let mut bits = 0u32;
        for b in s.bytes() {
            if b == b'=' || b.is_ascii_whitespace() {
                continue;
            }
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(serde::de::Error::custom("invalid base64 byte")),
            } as u32;
            buf = (buf << 6) | val;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xff) as u8);
            }
        }
        Ok(out)
    }
}
