//! Centerpiece WYSIWYG rich-text paginated/pageless document editor canvas and horizontal ruler.

use crate::assets_embed::doc_font_family;
use crate::document::editor::{self, FindMatch};
use crate::document::history::EditCoalesceKind;
use crate::document::{
    Block, BlockStyle, DocPosition, DocSelection, Document, ImageBlock, ListKind, PageSetup,
    PaperTheme, ParagraphBlock, TableBlock, TableFocus, TextAlign, ViewMode,
};
use crate::state::{AppState, TabDoc};
use crate::ui::theme::{font_atlas_epoch, PaperPalette, ThemeColors};
use egui::emath::GuiRounding as _;
use egui::text::{CCursor, CharIndex, LayoutJob, TextFormat as EguiTextFormat};
use egui::{
    Align, Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, Event, FontId, Frame,
    Id, ImeEvent, Key, Margin, Modifiers, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SCALE_MULT: f32 = 1.25;
const CARET_BLINK_MS: u128 = 530;
const PAGE_GAP_BASE: f32 = 20.0;
const PAGELESS_PAD_X_BASE: f32 = 48.0;
const PAGELESS_PAD_Y_BASE: f32 = 48.0;
const CANVAS_TOP_PAD: f32 = 20.0;
const CANVAS_BOTTOM_PAD: f32 = 40.0;

/// Context menu actions triggered from the document canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorContextAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Bold,
    Italic,
    Underline,
    ClearFormatting,
    InsertLink,
    AddComment,
}

/// Per-frame outcome returned by [`show_editor_canvas`].
#[derive(Clone, Debug, Default)]
pub struct EditorOutcome {
    pub doc_changed: bool,
    pub selection_changed: bool,
    pub open_link: Option<String>,
    pub request_context_menu_action: Option<EditorContextAction>,
    pub cursor_line_col: (usize, usize),
    pub current_page: usize,
    pub total_pages: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GalleyCacheKey {
    tab_id: u64,
    revision: u64,
    atlas_epoch: u64,
    content_w_bits: u32,
    scale_bits: u32,
    paper_theme: PaperTheme,
}

#[derive(Default)]
struct GalleyCache {
    key: Option<GalleyCacheKey>,
    galleys: Vec<Option<Arc<egui::Galley>>>,
}

/// Active corner-handle drag state for smoothly resizing a selected image.
#[derive(Clone, Copy, Debug)]
struct ImageResizeDrag {
    block_idx: usize,
    /// `true` for right-side handles (NE/SE), `false` for left-side handles (NW/SW).
    right_edge: bool,
    cursor_icon: CursorIcon,
    start_pointer_x: f32,
    start_width_fraction: f32,
    undo_recorded: bool,
}

/// Persistent UI state for the rich-text document canvas.
pub struct EditorViewState {
    pub scroll_to_block: Option<usize>,
    pub last_viewport_rect: Rect,
    pub last_scroll_x: f32,
    pub dragging_selection: bool,
    pub caret_blink_anchor: Instant,
    pub image_textures: HashMap<String, TextureHandle>,
    pub focused: bool,
    pub preferred_x: Option<f32>,
    pub ensure_caret_visible: bool,
    pending_table_focus: Option<TableFocus>,
    dragging_image_resize: Option<ImageResizeDrag>,
    last_click_time: Option<Instant>,
    last_click_pos: Pos2,
    click_streak: u8,
    galley_cache: GalleyCache,
}

impl Default for EditorViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorViewState {
    pub fn new() -> Self {
        Self {
            scroll_to_block: None,
            last_viewport_rect: Rect::NOTHING,
            last_scroll_x: 0.0,
            dragging_selection: false,
            caret_blink_anchor: Instant::now(),
            image_textures: HashMap::new(),
            focused: true,
            preferred_x: None,
            ensure_caret_visible: false,
            pending_table_focus: None,
            dragging_image_resize: None,
            last_click_time: None,
            last_click_pos: Pos2::ZERO,
            click_streak: 0,
            galley_cache: GalleyCache::default(),
        }
    }

    /// Reset the caret blink phase so the caret appears solid immediately after an interaction.
    pub fn reset_caret_blink(&mut self) {
        self.caret_blink_anchor = Instant::now();
    }

    /// Clear transient interaction state when switching active tabs.
    pub fn clear_transient_on_tab_switch(&mut self) {
        self.dragging_selection = false;
        self.scroll_to_block = None;
        self.pending_table_focus = None;
        self.preferred_x = None;
        self.dragging_image_resize = None;
        self.ensure_caret_visible = false;
        self.last_scroll_x = 0.0;
        self.last_click_time = None;
        self.click_streak = 0;
    }

    /// Evict cached image GPU textures belonging to closed tabs so memory stays bounded.
    pub fn retain_image_textures_for_tabs(&mut self, valid_tab_ids: &[u64]) {
        self.image_textures.retain(|key, _| {
            key.split_once(':')
                .and_then(|(id_str, _)| id_str.parse::<u64>().ok())
                .is_some_and(|id| valid_tab_ids.contains(&id))
        });
    }
}

/// Paragraph horizontal geometry relative to a page's printable content column.
#[derive(Clone, Copy, Debug)]
struct ParaMetrics {
    indent_px: f32,
    list_gutter: f32,
    pad_top: f32,
    pad_bottom: f32,
    avail_w: f32,
    galley_origin_x_rel: f32,
}

fn paragraph_metrics(p: &ParagraphBlock, content_w: f32, scale: f32) -> ParaMetrics {
    let indent_px = p.indent as f32 * 24.0 * scale;
    let list_gutter = if p.list != ListKind::None {
        22.0 * scale
    } else {
        0.0
    };
    let (pad_left, pad_right, pad_top, pad_bottom) = match p.style {
        BlockStyle::Quote => (14.0 * scale, 6.0 * scale, 2.0 * scale, 2.0 * scale),
        BlockStyle::CodeBlock => {
            let top = if p.code_language.trim().is_empty() {
                10.0 * scale
            } else {
                20.0 * scale
            };
            (12.0 * scale, 12.0 * scale, top, 10.0 * scale)
        }
        BlockStyle::Callout => (16.0 * scale, 12.0 * scale, 10.0 * scale, 10.0 * scale),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let text_left_rel = indent_px + list_gutter + pad_left;
    let avail_w = (content_w - text_left_rel - pad_right).max(60.0);
    let galley_origin_x_rel = match p.align {
        TextAlign::Left | TextAlign::Justify => text_left_rel,
        TextAlign::Center => text_left_rel + avail_w * 0.5,
        TextAlign::Right => text_left_rel + avail_w,
    };
    ParaMetrics {
        indent_px,
        list_gutter,
        pad_top,
        pad_bottom,
        avail_w,
        galley_origin_x_rel,
    }
}

fn build_paragraph_layout_job(
    doc: &Document,
    p: &ParagraphBlock,
    paper: &PaperPalette,
    avail_w: f32,
    scale: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = avail_w;
    job.break_on_newline = true;
    job.keep_trailing_whitespace = true;
    job.halign = match p.align {
        TextAlign::Left | TextAlign::Justify => Align::LEFT,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::RIGHT,
    };
    job.justify = false;

    let checked_item = matches!(p.list, ListKind::Checklist { checked: true });
    let default_font = doc.page_setup.default_font.as_str();
    let style_font_pt = p.style.default_font_size();
    let style_bold = p.style.default_bold();
    let style_italic = p.style.default_italic();

    let make_fmt = |run_fmt: &crate::document::TextFormat| -> EguiTextFormat {
        let font_name = if run_fmt.code || p.style == BlockStyle::CodeBlock {
            "Adwaita Mono"
        } else {
            run_fmt.font_family.as_deref().unwrap_or(default_font)
        };
        let bold = run_fmt.bold || style_bold;
        let italic = run_fmt.italic || style_italic;
        let family = doc_font_family(font_name, bold, italic);

        let base_pt = run_fmt.font_size.unwrap_or(style_font_pt);
        let base_px = (base_pt * scale).max(6.0);
        let render_px = if run_fmt.superscript || run_fmt.subscript {
            (base_px * 0.72).max(5.0)
        } else {
            base_px
        };

        let color = if let Some([r, g, b, a]) = run_fmt.color {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        } else if let Some([hr, hg, hb, ha]) = run_fmt.highlight {
            // Keep high contrast over bright highlights even on Dark paper.
            let luma = 0.299 * hr as f32 + 0.587 * hg as f32 + 0.114 * hb as f32;
            if ha > 100 && luma > 145.0 {
                Color32::from_rgb(0x18, 0x18, 0x1b)
            } else {
                paper.ink_primary
            }
        } else if run_fmt.link.is_some() {
            paper.link_color
        } else if checked_item {
            paper.ink_muted
        } else if matches!(p.style, BlockStyle::Subtitle | BlockStyle::Quote) {
            paper.ink_secondary
        } else {
            paper.ink_primary
        };

        let is_inline_code = run_fmt.code && p.style != BlockStyle::CodeBlock;
        let background = if let Some([r, g, b, a]) = run_fmt.highlight {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        } else if is_inline_code {
            paper.code_bg
        } else {
            Color32::TRANSPARENT
        };

        let line_w = (1.0 * scale).max(1.0);
        let underline = if run_fmt.underline || run_fmt.link.is_some() {
            Stroke::new(line_w, color)
        } else {
            Stroke::NONE
        };
        let strikethrough = if run_fmt.strikethrough || checked_item {
            Stroke::new(line_w, color)
        } else {
            Stroke::NONE
        };
        let valign = if run_fmt.superscript {
            Align::TOP
        } else if run_fmt.subscript {
            Align::BOTTOM
        } else {
            Align::Center
        };
        let line_height = Some((base_px * p.line_spacing.clamp(0.8, 4.0)).max(render_px * 1.1));

        EguiTextFormat {
            font_id: FontId::new(render_px, family),
            color,
            background,
            underline,
            strikethrough,
            valign,
            line_height,
            background_corner_radius: if is_inline_code {
                CornerRadius::same(3)
            } else {
                CornerRadius::ZERO
            },
            background_margin: if is_inline_code {
                Margin::symmetric(2, 0)
            } else {
                Margin::ZERO
            },
            ..Default::default()
        }
    };

    if p.runs.is_empty() {
        job.append("", 0.0, make_fmt(&crate::document::TextFormat::default()));
    } else {
        for run in &p.runs {
            job.append(&run.text, 0.0, make_fmt(&run.format));
        }
    }

    job
}

fn ensure_galley_cache(
    ui: &mut Ui,
    tab: &TabDoc,
    paper: &PaperPalette,
    content_w: f32,
    scale: f32,
    cache: &mut GalleyCache,
) {
    let key = GalleyCacheKey {
        tab_id: tab.id,
        revision: tab.revision,
        atlas_epoch: font_atlas_epoch(ui.ctx()),
        content_w_bits: content_w.to_bits(),
        scale_bits: scale.to_bits(),
        paper_theme: tab.doc.page_setup.paper_theme,
    };
    if cache.key == Some(key) && cache.galleys.len() == tab.doc.blocks.len() {
        return;
    }

    let mut galleys = Vec::with_capacity(tab.doc.blocks.len());
    for block in &tab.doc.blocks {
        match block {
            Block::Paragraph(p) => {
                let m = paragraph_metrics(p, content_w, scale);
                let job = build_paragraph_layout_job(&tab.doc, p, paper, m.avail_w, scale);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                galleys.push(Some(galley));
            }
            _ => galleys.push(None),
        }
    }
    cache.key = Some(key);
    cache.galleys = galleys;
}

/// Compute column widths and per-row heights for a [`TableBlock`].
struct TableLayout {
    col_widths: Vec<f32>,
    row_heights: Vec<f32>,
    total_height: f32,
}

fn measure_table(
    ui: &mut Ui,
    doc: &Document,
    table: &TableBlock,
    content_w: f32,
    scale: f32,
    paper: &PaperPalette,
) -> TableLayout {
    let cols = table.num_cols().max(1);
    let mut weights: Vec<f32> = (0..cols)
        .map(|c| table.col_weights.get(c).copied().unwrap_or(1.0).max(0.1))
        .collect();
    let total_w: f32 = weights.iter().sum::<f32>().max(0.1);
    for w in &mut weights {
        *w = content_w * (*w / total_w);
    }

    let pad_x = 7.0 * scale;
    let pad_y = 5.0 * scale;
    let font_px = (10.5 * scale).max(7.0);
    let line_h = font_px * 1.45;
    let min_row_h = (line_h + pad_y * 2.0).max(24.0 * scale);

    let mut row_heights = Vec::with_capacity(table.rows.len());
    let mut total_height = 0.0;
    for (ri, row) in table.rows.iter().enumerate() {
        let mut h = min_row_h;
        for (ci, cell) in row.iter().enumerate() {
            let cw = weights.get(ci).copied().unwrap_or(80.0);
            let inner_w = (cw - pad_x * 2.0).max(24.0);
            let is_bold = cell.bold || (table.header_row && ri == 0);
            let family = doc_font_family(&doc.page_setup.default_font, is_bold, false);
            let explicit_lines = cell.text.split('\n').count().max(1);
            let measure_text: std::borrow::Cow<'_, str> = if cell.text.is_empty() {
                std::borrow::Cow::Borrowed(" ")
            } else if cell.text.ends_with('\n') {
                std::borrow::Cow::Owned(format!("{} ", cell.text))
            } else {
                std::borrow::Cow::Borrowed(&cell.text)
            };
            let mut job = LayoutJob::default();
            job.wrap.max_width = inner_w;
            job.break_on_newline = true;
            job.append(
                &measure_text,
                0.0,
                EguiTextFormat {
                    font_id: FontId::new(font_px, family),
                    color: paper.ink_primary,
                    ..Default::default()
                },
            );
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let min_lines_h = explicit_lines as f32 * line_h + pad_y * 2.0 + 2.0;
            h = h.max(g.size().y + pad_y * 2.0 + 2.0).max(min_lines_h);
        }
        row_heights.push(h);
        total_height += h;
    }

    TableLayout {
        col_widths: weights,
        row_heights,
        total_height,
    }
}

/// Compute rendered image and caption geometry relative to content width.
struct ImageLayout {
    img_x_rel: f32,
    img_w: f32,
    img_h: f32,
    caption_galley: Option<Arc<egui::Galley>>,
    total_height: f32,
}

fn measure_image(
    ui: &mut Ui,
    doc: &Document,
    img: &ImageBlock,
    content_w: f32,
    max_h: f32,
    scale: f32,
    paper: &PaperPalette,
) -> ImageLayout {
    let frac = img.width_fraction.clamp(0.1, 1.0);
    let mut disp_w = (content_w * frac).max(40.0);
    let aspect = doc
        .images
        .get(&img.image_id)
        .map(|a| a.height.max(1) as f32 / a.width.max(1) as f32)
        .unwrap_or(9.0 / 16.0);
    let mut disp_h = (disp_w * aspect).max(32.0);
    if disp_h > max_h && max_h > 48.0 {
        let shrink = max_h / disp_h;
        disp_h = max_h;
        disp_w = (disp_w * shrink).max(40.0);
    }

    let img_x_rel = match img.align {
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::Center => ((content_w - disp_w) * 0.5).max(0.0),
        TextAlign::Right => (content_w - disp_w).max(0.0),
    };

    let (caption_galley, caption_h) = if !img.caption.trim().is_empty() {
        let family = doc_font_family(&doc.page_setup.default_font, false, true);
        let mut job = LayoutJob::default();
        job.wrap.max_width = content_w;
        job.halign = match img.align {
            TextAlign::Left | TextAlign::Justify => Align::LEFT,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::RIGHT,
        };
        job.append(
            &img.caption,
            0.0,
            EguiTextFormat {
                font_id: FontId::new((9.5 * scale).max(7.0), family),
                color: paper.ink_secondary,
                ..Default::default()
            },
        );
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let h = g.size().y + 6.0 * scale;
        (Some(g), h)
    } else {
        (None, 0.0)
    };

    ImageLayout {
        img_x_rel,
        img_w: disp_w,
        img_h: disp_h,
        caption_galley,
        total_height: disp_h + caption_h,
    }
}

enum MeasuredBlockKind {
    Paragraph {
        metrics: ParaMetrics,
        galley: Arc<egui::Galley>,
    },
    Table(TableLayout),
    Image(ImageLayout),
    HorizontalRule,
    PageBreak,
}

struct MeasuredBlock {
    block_idx: usize,
    space_before: f32,
    space_after: f32,
    inner_height: f32,
    kind: MeasuredBlockKind,
}

struct PlacedBlock {
    block_idx: usize,
    /// Block outer box inside the printable content area (excluding space_before/space_after).
    rect: Rect,
    /// Paragraph galley origin in screen coordinates (only meaningful for paragraphs).
    galley_origin: Pos2,
    /// Measured block index into `measured`.
    measured_idx: usize,
}

struct PageLayout {
    page_idx: usize,
    sheet_rect: Rect,
    content_rect: Rect,
    blocks: Vec<PlacedBlock>,
}

/// Convert a `(row, col)` layout cursor back into a char offset inside `galley`.
fn galley_char_offset_from_row_col(galley: &egui::Galley, target_row: usize, col: CharIndex) -> usize {
    let mut offset = 0usize;
    for (r_idx, row) in galley.rows.iter().enumerate() {
        if r_idx == target_row {
            let clamped = col.0.min(row.row.glyphs.len());
            return offset + clamped;
        }
        offset += row.char_count_including_newline().0;
    }
    offset
}

/// Move the caret vertically by one visual line (up if `dir < 0`, down if `dir > 0`),
/// crossing smoothly between paragraphs while preserving content-relative `preferred_x`.
#[allow(clippy::too_many_arguments)]
fn move_vertical_one_line(
    doc: &Document,
    sel: &mut DocSelection,
    galleys: &[Option<Arc<egui::Galley>>],
    content_w: f32,
    scale: f32,
    dir: isize,
    extend: bool,
    preferred_x: &mut Option<f32>,
) -> bool {
    if doc.blocks.is_empty() {
        return false;
    }
    sel.anchor = doc.clamp_pos(sel.anchor);
    sel.focus = doc.clamp_pos(sel.focus);

    if !extend && !sel.is_collapsed() {
        let (start, end) = sel.ordered();
        let boundary = if dir < 0 { start } else { end };
        *sel = DocSelection::collapsed(boundary);
    }

    let cur_block = sel.focus.block;
    let target_x = if let Some(x) = *preferred_x {
        x
    } else {
        let x = match (&doc.blocks[cur_block], galleys.get(cur_block).and_then(|g| g.as_ref())) {
            (Block::Paragraph(p), Some(galley)) => {
                let m = paragraph_metrics(p, content_w, scale);
                let lc = galley.layout_from_cursor(CCursor::new(sel.focus.offset));
                m.galley_origin_x_rel + galley.pos_from_layout_cursor(&lc).center().x
            }
            _ => 0.0,
        };
        *preferred_x = Some(x);
        x
    };

    let next_pos = if dir < 0 {
        // Move up
        if let (Block::Paragraph(p), Some(galley)) = (
            &doc.blocks[cur_block],
            galleys.get(cur_block).and_then(|g| g.as_ref()),
        ) {
            let lc = galley.layout_from_cursor(CCursor::new(sel.focus.offset));
            if lc.row > 0 {
                let m = paragraph_metrics(p, content_w, scale);
                let new_row = lc.row - 1;
                let row = &galley.rows[new_row];
                let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                let off = galley_char_offset_from_row_col(galley, new_row, col);
                DocPosition {
                    block: cur_block,
                    offset: off,
                }
            } else if cur_block > 0 {
                let prev_b = cur_block - 1;
                match (&doc.blocks[prev_b], galleys.get(prev_b).and_then(|g| g.as_ref())) {
                    (Block::Paragraph(pp), Some(pg)) if !pg.rows.is_empty() => {
                        let m = paragraph_metrics(pp, content_w, scale);
                        let last_row = pg.rows.len() - 1;
                        let row = &pg.rows[last_row];
                        let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                        let off = galley_char_offset_from_row_col(pg, last_row, col);
                        DocPosition {
                            block: prev_b,
                            offset: off,
                        }
                    }
                    _ => DocPosition {
                        block: prev_b,
                        offset: 0,
                    },
                }
            } else {
                DocPosition {
                    block: 0,
                    offset: 0,
                }
            }
        } else if cur_block > 0 {
            let prev_b = cur_block - 1;
            match (&doc.blocks[prev_b], galleys.get(prev_b).and_then(|g| g.as_ref())) {
                (Block::Paragraph(pp), Some(pg)) if !pg.rows.is_empty() => {
                    let m = paragraph_metrics(pp, content_w, scale);
                    let last_row = pg.rows.len() - 1;
                    let row = &pg.rows[last_row];
                    let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                    let off = galley_char_offset_from_row_col(pg, last_row, col);
                    DocPosition {
                        block: prev_b,
                        offset: off,
                    }
                }
                _ => DocPosition {
                    block: prev_b,
                    offset: 0,
                },
            }
        } else {
            DocPosition {
                block: 0,
                offset: 0,
            }
        }
    } else {
        // Move down
        let last_block = doc.blocks.len() - 1;
        if let (Block::Paragraph(p), Some(galley)) = (
            &doc.blocks[cur_block],
            galleys.get(cur_block).and_then(|g| g.as_ref()),
        ) {
            let lc = galley.layout_from_cursor(CCursor::new(sel.focus.offset));
            if lc.row + 1 < galley.rows.len() {
                let m = paragraph_metrics(p, content_w, scale);
                let new_row = lc.row + 1;
                let row = &galley.rows[new_row];
                let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                let off = galley_char_offset_from_row_col(galley, new_row, col);
                DocPosition {
                    block: cur_block,
                    offset: off,
                }
            } else if cur_block < last_block {
                let next_b = cur_block + 1;
                match (&doc.blocks[next_b], galleys.get(next_b).and_then(|g| g.as_ref())) {
                    (Block::Paragraph(np), Some(ng)) if !ng.rows.is_empty() => {
                        let m = paragraph_metrics(np, content_w, scale);
                        let row = &ng.rows[0];
                        let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                        let off = galley_char_offset_from_row_col(ng, 0, col);
                        DocPosition {
                            block: next_b,
                            offset: off,
                        }
                    }
                    _ => DocPosition {
                        block: next_b,
                        offset: 0,
                    },
                }
            } else {
                DocPosition {
                    block: cur_block,
                    offset: p.char_len(),
                }
            }
        } else if cur_block < last_block {
            let next_b = cur_block + 1;
            match (&doc.blocks[next_b], galleys.get(next_b).and_then(|g| g.as_ref())) {
                (Block::Paragraph(np), Some(ng)) if !ng.rows.is_empty() => {
                    let m = paragraph_metrics(np, content_w, scale);
                    let row = &ng.rows[0];
                    let col = row.char_at((target_x - m.galley_origin_x_rel) - row.pos.x);
                    let off = galley_char_offset_from_row_col(ng, 0, col);
                    DocPosition {
                        block: next_b,
                        offset: off,
                    }
                }
                _ => DocPosition {
                    block: next_b,
                    offset: 0,
                },
            }
        } else {
            sel.focus
        }
    };

    let changed = next_pos != sel.focus || (!extend && !sel.is_collapsed());
    sel.focus = next_pos;
    if !extend {
        sel.anchor = next_pos;
    }
    changed
}

fn sync_typing_format(tab: &mut TabDoc) {
    let pos = tab.doc.clamp_pos(tab.selection.focus);
    if let Some(Block::Paragraph(p)) = tab.doc.blocks.get(pos.block) {
        if p.char_len() > 0 {
            tab.typing_format = p.format_at_char(pos.offset);
        }
    }
}

/// Process keyboard text entry & navigation events when the document canvas has focus.
fn handle_canvas_keyboard(
    ui: &mut Ui,
    state: &mut AppState,
    view: &mut EditorViewState,
    content_w: f32,
    scale: f32,
    outcome: &mut EditorOutcome,
) {
    let markdown_shortcuts = state.settings.markdown_shortcuts;
    let tab_zen_mode = state.settings.tab_zen_mode;
    let events: Vec<Event> = ui.input(|i| i.events.clone());
    let global_mods = ui.input(|i| i.modifiers);

    let mut consume_tab_mods: Option<Modifiers> = None;

    for ev in events {
        match ev {
            Event::Text(text) => {
                if global_mods.ctrl || global_mods.command || global_mods.alt {
                    continue;
                }
                let filtered: String = text
                    .chars()
                    .filter(|&c| !matches!(c, '\r' | '\n' | '\t' | '\x08' | '\x7f'))
                    .collect();
                if filtered.is_empty() {
                    continue;
                }
                let coalesce = if filtered.chars().all(|c| c.is_whitespace()) {
                    EditCoalesceKind::None
                } else {
                    EditCoalesceKind::InsertText
                };
                let tab = state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, coalesce);
                editor::insert_text_with_shortcuts(
                    &mut tab.doc,
                    &mut tab.selection,
                    &tab.typing_format,
                    &filtered,
                    markdown_shortcuts,
                );
                tab.selected_image_block = None;
                tab.mark_modified();
                state.find.dirty = true;
                view.preferred_x = None;
                view.ensure_caret_visible = true;
                view.reset_caret_blink();
                outcome.doc_changed = true;
                outcome.selection_changed = true;
            }
            Event::Ime(ImeEvent::Commit(text)) => {
                if text.is_empty() {
                    continue;
                }
                let tab = state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                editor::insert_text_with_shortcuts(
                    &mut tab.doc,
                    &mut tab.selection,
                    &tab.typing_format,
                    &text,
                    markdown_shortcuts,
                );
                tab.selected_image_block = None;
                tab.mark_modified();
                state.find.dirty = true;
                view.preferred_x = None;
                view.ensure_caret_visible = true;
                view.reset_caret_blink();
                outcome.doc_changed = true;
                outcome.selection_changed = true;
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let cmd = modifiers.command || modifiers.ctrl;
                let shift = modifiers.shift;

                match key {
                    Key::Enter if !cmd => {
                        let tab = state.active_tab_mut();
                        tab.history
                            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                        editor::insert_newline(
                            &mut tab.doc,
                            &mut tab.selection,
                            &mut tab.typing_format,
                        );
                        tab.selected_image_block = None;
                        tab.mark_modified();
                        state.find.dirty = true;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.doc_changed = true;
                        outcome.selection_changed = true;
                    }
                    Key::Backspace => {
                        let tab = state.active_tab_mut();
                        let snapshot_doc = tab.doc.clone();
                        let snapshot_sel = tab.selection;
                        let changed = if cmd {
                            editor::delete_word_backward(
                                &mut tab.doc,
                                &mut tab.selection,
                                &mut tab.typing_format,
                            )
                        } else {
                            editor::backspace(
                                &mut tab.doc,
                                &mut tab.selection,
                                &mut tab.typing_format,
                            )
                        };
                        if changed {
                            let coalesce = if cmd {
                                EditCoalesceKind::None
                            } else {
                                EditCoalesceKind::DeleteText
                            };
                            tab.history
                                .record_before(&snapshot_doc, snapshot_sel, coalesce);
                            tab.selected_image_block = None;
                            tab.mark_modified();
                            state.find.dirty = true;
                            view.preferred_x = None;
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.doc_changed = true;
                            outcome.selection_changed = true;
                        }
                    }
                    Key::Delete => {
                        let tab = state.active_tab_mut();
                        let snapshot_doc = tab.doc.clone();
                        let snapshot_sel = tab.selection;
                        let changed = if cmd {
                            editor::delete_word_forward(&mut tab.doc, &mut tab.selection)
                        } else {
                            editor::delete_forward(&mut tab.doc, &mut tab.selection)
                        };
                        if changed {
                            let coalesce = if cmd {
                                EditCoalesceKind::None
                            } else {
                                EditCoalesceKind::DeleteText
                            };
                            tab.history
                                .record_before(&snapshot_doc, snapshot_sel, coalesce);
                            sync_typing_format(tab);
                            tab.selected_image_block = None;
                            tab.mark_modified();
                            state.find.dirty = true;
                            view.preferred_x = None;
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.doc_changed = true;
                            outcome.selection_changed = true;
                        }
                    }
                    Key::Tab if !cmd && !modifiers.alt && (!tab_zen_mode || shift) => {
                        consume_tab_mods = Some(modifiers);
                        let tab = state.active_tab_mut();
                        let in_list_or_indent = tab
                            .doc
                            .blocks
                            .get(tab.selection.focus.block)
                            .and_then(|b| b.as_paragraph())
                            .is_some_and(|p| p.list != ListKind::None || p.indent > 0);
                        tab.history
                            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                        if in_list_or_indent || shift {
                            editor::adjust_indent(
                                &mut tab.doc,
                                &tab.selection,
                                if shift { -1 } else { 1 },
                            );
                        } else {
                            editor::insert_text_with_shortcuts(
                                &mut tab.doc,
                                &mut tab.selection,
                                &tab.typing_format,
                                "    ",
                                false,
                            );
                        }
                        tab.mark_modified();
                        state.find.dirty = true;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.doc_changed = true;
                        outcome.selection_changed = true;
                    }
                    Key::Escape if !cmd && !modifiers.alt => {
                        let tab = state.active_tab_mut();
                        let mut changed = false;
                        if !tab.selection.is_collapsed() {
                            tab.selection = DocSelection::collapsed(tab.selection.focus);
                            sync_typing_format(tab);
                            changed = true;
                        }
                        if tab.selected_image_block.is_some() {
                            tab.selected_image_block = None;
                            changed = true;
                        }
                        if changed {
                            view.preferred_x = None;
                            view.reset_caret_blink();
                            outcome.selection_changed = true;
                        }
                    }
                    Key::ArrowLeft if !modifiers.alt => {
                        let tab = state.active_tab_mut();
                        editor::move_left(&tab.doc, &mut tab.selection, shift, cmd);
                        sync_typing_format(tab);
                        tab.selected_image_block = None;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::ArrowRight if !modifiers.alt => {
                        let tab = state.active_tab_mut();
                        editor::move_right(&tab.doc, &mut tab.selection, shift, cmd);
                        sync_typing_format(tab);
                        tab.selected_image_block = None;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::ArrowUp if !modifiers.alt && cmd => {
                        let tab = state.active_tab_mut();
                        editor::move_paragraph_up(&tab.doc, &mut tab.selection, shift);
                        sync_typing_format(tab);
                        tab.selected_image_block = None;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::ArrowDown if !modifiers.alt && cmd => {
                        let tab = state.active_tab_mut();
                        editor::move_paragraph_down(&tab.doc, &mut tab.selection, shift);
                        sync_typing_format(tab);
                        tab.selected_image_block = None;
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::ArrowUp if !modifiers.alt && !cmd => {
                        let tab = state.active_tab_mut();
                        if move_vertical_one_line(
                            &tab.doc,
                            &mut tab.selection,
                            &view.galley_cache.galleys,
                            content_w,
                            scale,
                            -1,
                            shift,
                            &mut view.preferred_x,
                        ) {
                            sync_typing_format(tab);
                            tab.selected_image_block = None;
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.selection_changed = true;
                        }
                    }
                    Key::ArrowDown if !modifiers.alt && !cmd => {
                        let tab = state.active_tab_mut();
                        if move_vertical_one_line(
                            &tab.doc,
                            &mut tab.selection,
                            &view.galley_cache.galleys,
                            content_w,
                            scale,
                            1,
                            shift,
                            &mut view.preferred_x,
                        ) {
                            sync_typing_format(tab);
                            tab.selected_image_block = None;
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.selection_changed = true;
                        }
                    }
                    Key::Home => {
                        let tab = state.active_tab_mut();
                        if cmd {
                            editor::move_home(&tab.doc, &mut tab.selection, shift, true);
                        } else if let Some(Some(galley)) =
                            view.galley_cache.galleys.get(tab.selection.focus.block)
                        {
                            let row_start =
                                galley.cursor_begin_of_row(&CCursor::new(tab.selection.focus.offset));
                            let next = DocPosition {
                                block: tab.selection.focus.block,
                                offset: row_start.index.0,
                            };
                            tab.selection.focus = next;
                            if !shift {
                                tab.selection.anchor = next;
                            }
                        } else {
                            editor::move_home(&tab.doc, &mut tab.selection, shift, false);
                        }
                        sync_typing_format(tab);
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::End => {
                        let tab = state.active_tab_mut();
                        if cmd {
                            editor::move_end(&tab.doc, &mut tab.selection, shift, true);
                        } else if let Some(Some(galley)) =
                            view.galley_cache.galleys.get(tab.selection.focus.block)
                        {
                            let row_end =
                                galley.cursor_end_of_row(&CCursor::new(tab.selection.focus.offset));
                            let next = DocPosition {
                                block: tab.selection.focus.block,
                                offset: row_end.index.0,
                            };
                            tab.selection.focus = next;
                            if !shift {
                                tab.selection.anchor = next;
                            }
                        } else {
                            editor::move_end(&tab.doc, &mut tab.selection, shift, false);
                        }
                        sync_typing_format(tab);
                        view.preferred_x = None;
                        view.ensure_caret_visible = true;
                        view.reset_caret_blink();
                        outcome.selection_changed = true;
                    }
                    Key::PageUp => {
                        let tab = state.active_tab_mut();
                        let mut moved = false;
                        for _ in 0..18 {
                            if move_vertical_one_line(
                                &tab.doc,
                                &mut tab.selection,
                                &view.galley_cache.galleys,
                                content_w,
                                scale,
                                -1,
                                shift,
                                &mut view.preferred_x,
                            ) {
                                moved = true;
                            } else {
                                break;
                            }
                        }
                        if moved {
                            sync_typing_format(tab);
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.selection_changed = true;
                        }
                    }
                    Key::PageDown => {
                        let tab = state.active_tab_mut();
                        let mut moved = false;
                        for _ in 0..18 {
                            if move_vertical_one_line(
                                &tab.doc,
                                &mut tab.selection,
                                &view.galley_cache.galleys,
                                content_w,
                                scale,
                                1,
                                shift,
                                &mut view.preferred_x,
                            ) {
                                moved = true;
                            } else {
                                break;
                            }
                        }
                        if moved {
                            sync_typing_format(tab);
                            view.ensure_caret_visible = true;
                            view.reset_caret_blink();
                            outcome.selection_changed = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if let Some(mods) = consume_tab_mods {
        ui.input_mut(|i| i.consume_key(mods, Key::Tab));
    }
}

/// Paint highlighted character range `[start_char, end_char)` inside a paragraph galley.
fn paint_galley_char_range(
    painter: &Painter,
    galley: &egui::Galley,
    galley_origin: Pos2,
    start_char: usize,
    end_char: usize,
    fill: Color32,
    extend_newline_tail: bool,
) {
    if start_char >= end_char && !extend_newline_tail {
        return;
    }

    if start_char >= end_char && extend_newline_tail {
        // Empty paragraph participating in a multi-block selection: paint a slim indicator bar.
        if let Some(row) = galley.rows.first() {
            let x0 = row.pos.x;
            let rect = Rect::from_min_max(
                pos2(x0, row.min_y()),
                pos2(x0 + 8.0, row.max_y()),
            )
            .translate(galley_origin.to_vec2());
            painter.rect_filled(rect, CornerRadius::same(2), fill);
        }
        return;
    }

    let mut row_start = 0usize;
    for row in &galley.rows {
        let len_excl = row.row.glyphs.len();
        let len_incl = row.char_count_including_newline().0;
        let row_end_incl = row_start + len_incl;

        let overlaps = if len_incl == 0 {
            false
        } else {
            end_char > row_start && start_char < row_end_incl
        };

        if overlaps {
            let local_start = start_char.saturating_sub(row_start).min(len_excl);
            let local_end = end_char.saturating_sub(row_start).min(len_excl);
            let x0 = row.pos.x + row.row.x_offset(CharIndex(local_start));
            let mut x1 = row.pos.x + row.row.x_offset(CharIndex(local_end));
            if extend_newline_tail && end_char > row_start + len_excl {
                x1 += 6.0;
            }
            if x1 > x0 {
                let rect = Rect::from_min_max(pos2(x0, row.min_y()), pos2(x1, row.max_y()))
                    .translate(galley_origin.to_vec2());
                painter.rect_filled(rect, CornerRadius::same(2), fill);
            }
        }

        row_start = row_end_incl;
    }
}

/// Find the hyperlink URL (if any) at `char_idx` inside a paragraph.
fn link_at_char(p: &ParagraphBlock, char_idx: usize) -> Option<String> {
    let mut cursor = 0usize;
    for run in &p.runs {
        let len = run.text.chars().count();
        if char_idx < cursor + len {
            return run.format.link.clone();
        }
        cursor += len;
    }
    None
}

/// Map a screen-space pointer position to the closest [`DocPosition`] across all placed blocks.
fn hit_test_document(
    pointer: Pos2,
    pages: &[PageLayout],
    measured: &[MeasuredBlock],
) -> Option<DocPosition> {
    let mut best: Option<(f32, DocPosition)> = None;

    for page in pages {
        for pb in &page.blocks {
            let y_dist = if pointer.y < pb.rect.top() {
                pb.rect.top() - pointer.y
            } else if pointer.y > pb.rect.bottom() {
                pointer.y - pb.rect.bottom()
            } else {
                0.0
            };

            let pos = match &measured[pb.measured_idx].kind {
                MeasuredBlockKind::Paragraph { galley, .. } => {
                    let local = pointer - pb.galley_origin;
                    let cc = galley.cursor_from_pos(local);
                    DocPosition {
                        block: pb.block_idx,
                        offset: cc.index.0,
                    }
                }
                _ => DocPosition {
                    block: pb.block_idx,
                    offset: 0,
                },
            };

            if best.is_none_or(|(d, _)| y_dist < d) {
                best = Some((y_dist, pos));
                if y_dist == 0.0 {
                    return Some(pos);
                }
            }
        }
    }

    best.map(|(_, pos)| pos)
}

/// Lazily decode an embedded image asset into a GPU texture handle.
fn get_or_load_image_texture<'a>(
    ctx: &Context,
    tab_id: u64,
    doc: &Document,
    image_id: &str,
    cache: &'a mut HashMap<String, TextureHandle>,
) -> Option<&'a TextureHandle> {
    let key = format!("{tab_id}:{image_id}");
    if !cache.contains_key(&key) {
        let asset = doc.images.get(image_id)?;
        let decoded = image::load_from_memory(&asset.bytes).ok()?.into_rgba8();
        let (w, h) = decoded.dimensions();
        let color_img =
            ColorImage::from_rgba_unmultiplied([w as usize, h as usize], decoded.as_raw());
        let handle = ctx.load_texture(key.clone(), color_img, TextureOptions::LINEAR);
        cache.insert(key.clone(), handle);
    }
    cache.get(&key)
}

/// Compute 1-based `(line, col)` for the current caret position.
fn compute_cursor_line_col(
    doc: &Document,
    focus: DocPosition,
    galleys: &[Option<Arc<egui::Galley>>],
) -> (usize, usize) {
    let pos = doc.clamp_pos(focus);
    let mut line = 1usize;
    for b in 0..pos.block {
        let rows = galleys
            .get(b)
            .and_then(|g| g.as_ref())
            .map(|g| g.rows.len().max(1))
            .unwrap_or(1);
        line += rows;
    }
    if let Some(Some(galley)) = galleys.get(pos.block) {
        let lc = galley.layout_from_cursor(CCursor::new(pos.offset));
        (line + lc.row, lc.column.0 + 1)
    } else {
        (line, 1)
    }
}

/// Draw the 22px horizontal ruler aligned to the active document's page width and zoom.
#[allow(dead_code)]
pub fn show_ruler(ui: &mut Ui, state: &mut AppState, theme: &ThemeColors) {
    show_ruler_with_offset(ui, state, theme, 0.0);
}

/// Draw the 22px horizontal ruler aligned to the active document's page width, zoom,
/// and horizontal canvas scroll offset (`scroll_x`).
pub fn show_ruler_with_offset(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &ThemeColors,
    scroll_x: f32,
) {
    let ruler_h = 22.0;
    let avail_w = ui.available_width().max(1.0);
    let (rect, _resp) = ui.allocate_exact_size(vec2(avail_w, ruler_h), Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::ZERO, theme.bg_surface);
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme.border_subtle),
    );

    let tab = state.active_tab();
    let setup = &tab.doc.page_setup;
    let scale = tab.zoom * SCALE_MULT;
    let content_w = setup.content_width_pt() * scale;

    let (page_w, left_margin, right_margin) = match setup.view_mode {
        ViewMode::Paginated => {
            let (pw_pt, _) = setup.page_dimensions_pt();
            (
                pw_pt * scale,
                setup.margin_left * scale,
                setup.margin_right * scale,
            )
        }
        ViewMode::Pageless => {
            let pad = PAGELESS_PAD_X_BASE * tab.zoom;
            (content_w + pad * 2.0, pad, pad)
        }
    };

    let total_w = avail_w.max(page_w + 32.0);
    let page_x_in_canvas = ((total_w - page_w) * 0.5).max(16.0);
    let page_left = (rect.left() + page_x_in_canvas - scroll_x).round_to_pixels(ui.pixels_per_point());
    let page_right = page_left + page_w;
    let content_left = page_left + left_margin;
    let content_right = (page_right - right_margin).max(content_left + 1.0);

    // Shaded margin regions inside the page span.
    let left_margin_rect = Rect::from_min_max(
        pos2(page_left, rect.top() + 2.0),
        pos2(content_left, rect.bottom() - 2.0),
    );
    let right_margin_rect = Rect::from_min_max(
        pos2(content_right, rect.top() + 2.0),
        pos2(page_right, rect.bottom() - 2.0),
    );
    let active_band = Rect::from_min_max(
        pos2(content_left, rect.top() + 2.0),
        pos2(content_right, rect.bottom() - 2.0),
    );
    painter.rect_filled(left_margin_rect, CornerRadius::ZERO, theme.bg_elevated);
    painter.rect_filled(right_margin_rect, CornerRadius::ZERO, theme.bg_elevated);
    painter.rect_filled(
        active_band,
        CornerRadius::ZERO,
        if theme.dark {
            Color32::from_rgb(0x15, 0x15, 0x15)
        } else {
            Color32::from_rgb(0xfa, 0xfa, 0xfb)
        },
    );

    // Subtle page span bounds.
    let bound_stroke = Stroke::new(1.0, theme.border_subtle);
    painter.vline(page_left, (rect.top() + 2.0)..=(rect.bottom() - 2.0), bound_stroke);
    painter.vline(page_right, (rect.top() + 2.0)..=(rect.bottom() - 2.0), bound_stroke);

    // Inch ticks (72pt = 1 inch).
    let inch_px = 72.0 * scale;
    let step_sub = if inch_px >= 56.0 { 8 } else { 4 };
    let tick_stroke = Stroke::new(1.0, theme.text_muted);
    let major_stroke = Stroke::new(1.0, theme.text_secondary);
    let label_font = FontId::proportional(9.5);

    let max_right_steps = (((page_right - content_left) / inch_px).ceil().max(1.0) as i32) * step_sub;
    let max_left_steps = (((content_left - page_left) / inch_px).ceil().max(0.0) as i32) * step_sub;

    for step in -max_left_steps..=max_right_steps {
        let x = content_left + (step as f32 / step_sub as f32) * inch_px;
        if x < page_left - 0.5 || x > page_right + 0.5 {
            continue;
        }
        let abs_step = step.unsigned_abs() as i32;
        if abs_step % step_sub == 0 {
            let inch_num = abs_step / step_sub;
            painter.vline(x, (rect.bottom() - 7.0)..=(rect.bottom() - 2.0), major_stroke);
            if inch_num > 0 {
                painter.text(
                    pos2(x, rect.top() + 8.0),
                    Align2::CENTER_CENTER,
                    inch_num.to_string(),
                    label_font.clone(),
                    theme.text_muted,
                );
            }
        } else if abs_step % (step_sub / 2) == 0 {
            painter.vline(x, (rect.bottom() - 5.5)..=(rect.bottom() - 2.0), tick_stroke);
        } else if step_sub == 8 && abs_step % 2 == 0 {
            painter.vline(x, (rect.bottom() - 4.0)..=(rect.bottom() - 2.0), tick_stroke);
        } else {
            painter.vline(x, (rect.bottom() - 3.0)..=(rect.bottom() - 2.0), tick_stroke);
        }
    }

    // Active paragraph indent & margin indicator triangles.
    let active_indent_px = tab
        .doc
        .blocks
        .get(tab.selection.focus.block)
        .and_then(|b| b.as_paragraph())
        .map(|p| p.indent as f32 * 24.0 * scale)
        .unwrap_or(0.0);

    let draw_marker = |x: f32, color: Color32| {
        let tri = vec![
            pos2(x - 3.5, rect.bottom() - 7.0),
            pos2(x + 3.5, rect.bottom() - 7.0),
            pos2(x, rect.bottom() - 2.0),
        ];
        painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
    };
    draw_marker(content_left + active_indent_px, theme.text_secondary);
    draw_marker(content_right, theme.text_muted);
}

/// Render and interact with the rich-text document canvas inside the workspace well.
pub fn show_editor_canvas(
    ui: &mut Ui,
    state: &mut AppState,
    view: &mut EditorViewState,
    theme: &ThemeColors,
    modal_open: bool,
) -> EditorOutcome {
    let mut outcome = EditorOutcome {
        cursor_line_col: (1, 1),
        current_page: 1,
        total_pages: 1,
        ..Default::default()
    };

    // Ensure the active document has at least one block and valid selection bounds.
    {
        let tab = state.active_tab_mut();
        tab.doc.ensure_non_empty();
        tab.selection.anchor = tab.doc.clamp_pos(tab.selection.anchor);
        tab.selection.focus = tab.doc.clamp_pos(tab.selection.focus);
    }

    let well_rect = ui.available_rect_before_wrap();
    view.last_viewport_rect = well_rect;

    // 0. Canvas Ctrl+Wheel and trackpad pinch-to-zoom (applied before layout so zoom is zero-lag).
    if !modal_open {
        let ptr_in_well = ui.input(|i| {
            i.pointer
                .hover_pos()
                .or_else(|| i.pointer.interact_pos())
                .is_some_and(|p| well_rect.contains(p))
        });
        if ptr_in_well {
            let zoom_delta = ui.input(|i| i.zoom_delta());
            if (zoom_delta - 1.0).abs() > 1e-4 {
                let new_zoom = (state.active_tab().zoom * zoom_delta).clamp(0.5, 2.5);
                state.active_tab_mut().set_zoom(new_zoom);
                ui.input_mut(|i| {
                    i.smooth_scroll_delta = Vec2::ZERO;
                });
                ui.ctx().request_repaint();
            } else {
                let ctrl_wheel_pts = ui.input(|i| {
                    let mut pts = 0.0f32;
                    for ev in &i.events {
                        if let Event::MouseWheel {
                            unit,
                            delta,
                            modifiers,
                            ..
                        } = ev
                        {
                            if modifiers.ctrl || modifiers.command {
                                let mult = match unit {
                                    egui::MouseWheelUnit::Point => 1.0,
                                    egui::MouseWheelUnit::Line => 40.0,
                                    egui::MouseWheelUnit::Page => 200.0,
                                };
                                pts += delta.y * mult;
                            }
                        }
                    }
                    if pts == 0.0 && (i.modifiers.ctrl || i.modifiers.command) {
                        pts = i.smooth_scroll_delta.y;
                    }
                    pts
                });
                if ctrl_wheel_pts.abs() > 1e-4 {
                    let factor = (ctrl_wheel_pts * 0.004).exp();
                    let new_zoom = (state.active_tab().zoom * factor).clamp(0.5, 2.5);
                    state.active_tab_mut().set_zoom(new_zoom);
                    ui.input_mut(|i| {
                        i.smooth_scroll_delta = Vec2::ZERO;
                    });
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    let (tab_id, zoom, page_setup) = {
        let tab = state.active_tab();
        (tab.id, tab.zoom, tab.doc.page_setup.clone())
    };
    let paper = PaperPalette::for_theme(page_setup.paper_theme);
    let scale = zoom * SCALE_MULT;
    let content_w = page_setup.content_width_pt() * scale;
    let content_h = page_setup.content_height_pt() * scale;

    // 1. Ensure paragraph galleys are current BEFORE keyboard handling (needed for Up/Down/Home/End).
    ensure_galley_cache(
        ui,
        state.active_tab(),
        &paper,
        content_w,
        scale,
        &mut view.galley_cache,
    );

    // 2. Handle keyboard input on the document canvas when focused and no other text widget wants input.
    let can_handle_keys = view.focused
        && state.active_tab().table_focus.is_none()
        && !modal_open
        && !ui.ctx().egui_wants_keyboard_input();
    if can_handle_keys {
        handle_canvas_keyboard(ui, state, view, content_w, scale, &mut outcome);
    }

    // Handle Escape and Tab / Shift+Tab navigation inside a focused table cell before painting cells.
    if !modal_open {
        if let Some(tf) = state.active_tab().table_focus {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                if let Some(focused_id) = ui.memory(|m| m.focused()) {
                    ui.memory_mut(|m| m.surrender_focus(focused_id));
                }
                let tab = state.active_tab_mut();
                tab.table_focus = None;
                let pos = tab.doc.clamp_pos(DocPosition {
                    block: tf.block_idx,
                    offset: 0,
                });
                tab.selection = DocSelection::collapsed(pos);
                tab.history.break_coalescing();
                view.pending_table_focus = None;
                view.focused = true;
                view.preferred_x = None;
                view.reset_caret_blink();
                outcome.selection_changed = true;
            } else {
                let shift_tab = ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab));
                let plain_tab = if shift_tab {
                    false
                } else {
                    ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab))
                };
                if plain_tab || shift_tab {
                    // Prevent egui's built-in Tab focus traversal from fighting `pending_table_focus`.
                    ui.ctx()
                        .memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                    let mut table_row_added = false;
                    {
                        let tab = state.active_tab_mut();
                        if let Some(Block::Table(t)) = tab.doc.blocks.get(tf.block_idx) {
                            let rows = t.num_rows();
                            let cols = t.num_cols();
                            if rows > 0 && cols > 0 {
                                if plain_tab {
                                    if tf.col + 1 < cols {
                                        let next = TableFocus {
                                            block_idx: tf.block_idx,
                                            row: tf.row,
                                            col: tf.col + 1,
                                        };
                                        tab.history.break_coalescing();
                                        tab.table_focus = Some(next);
                                        view.pending_table_focus = Some(next);
                                    } else if tf.row + 1 < rows {
                                        let next = TableFocus {
                                            block_idx: tf.block_idx,
                                            row: tf.row + 1,
                                            col: 0,
                                        };
                                        tab.history.break_coalescing();
                                        tab.table_focus = Some(next);
                                        view.pending_table_focus = Some(next);
                                    } else {
                                        // Tab from last cell appends a new row automatically.
                                        tab.history.break_coalescing();
                                        tab.history.record_before(
                                            &tab.doc,
                                            tab.selection,
                                            EditCoalesceKind::None,
                                        );
                                        if editor::table_add_row(&mut tab.doc, tf.block_idx, tf.row)
                                        {
                                            let next = TableFocus {
                                                block_idx: tf.block_idx,
                                                row: tf.row + 1,
                                                col: 0,
                                            };
                                            tab.table_focus = Some(next);
                                            view.pending_table_focus = Some(next);
                                            tab.mark_modified();
                                            table_row_added = true;
                                            outcome.doc_changed = true;
                                        }
                                    }
                                } else if tf.col > 0 {
                                    let prev = TableFocus {
                                        block_idx: tf.block_idx,
                                        row: tf.row,
                                        col: tf.col - 1,
                                    };
                                    tab.history.break_coalescing();
                                    tab.table_focus = Some(prev);
                                    view.pending_table_focus = Some(prev);
                                } else if tf.row > 0 {
                                    let prev = TableFocus {
                                        block_idx: tf.block_idx,
                                        row: tf.row - 1,
                                        col: cols - 1,
                                    };
                                    tab.history.break_coalescing();
                                    tab.table_focus = Some(prev);
                                    view.pending_table_focus = Some(prev);
                                }
                                let pos = tab.doc.clamp_pos(DocPosition {
                                    block: tf.block_idx,
                                    offset: 0,
                                });
                                tab.selection = DocSelection::collapsed(pos);
                            }
                        }
                    }
                    if table_row_added {
                        state.find.dirty = true;
                    }
                }
            }
        }
    }

    // 3. If keyboard editing modified the document, refresh galleys immediately for zero-latency paint.
    if outcome.doc_changed {
        ensure_galley_cache(
            ui,
            state.active_tab(),
            &paper,
            content_w,
            scale,
            &mut view.galley_cache,
        );
    }

    // 4. Measure every block using the current galleys.
    let show_marks = state.settings.show_formatting_marks;
    let view_mode = page_setup.view_mode;
    let focus_block_for_measure = state.active_tab().selection.focus.block;
    let measured = {
        let tab = state.active_tab();
        let mut list = Vec::with_capacity(tab.doc.blocks.len());
        let max_img_h = match view_mode {
            ViewMode::Paginated => (content_h * 0.85).max(120.0),
            ViewMode::Pageless => 900.0 * zoom,
        };
        for (idx, block) in tab.doc.blocks.iter().enumerate() {
            match block {
                Block::Paragraph(p) => {
                    let metrics = paragraph_metrics(p, content_w, scale);
                    let galley = view
                        .galley_cache
                        .galleys
                        .get(idx)
                        .and_then(|g| g.clone())
                        .unwrap_or_else(|| {
                            let job =
                                build_paragraph_layout_job(&tab.doc, p, &paper, metrics.avail_w, scale);
                            ui.fonts_mut(|f| f.layout_job(job))
                        });
                    let text_h = galley
                        .size()
                        .y
                        .max(p.style.default_font_size() * scale * p.line_spacing);
                    list.push(MeasuredBlock {
                        block_idx: idx,
                        space_before: p.space_before * scale,
                        space_after: p.space_after * scale,
                        inner_height: text_h + metrics.pad_top + metrics.pad_bottom,
                        kind: MeasuredBlockKind::Paragraph { metrics, galley },
                    });
                }
                Block::Table(t) => {
                    let tl = measure_table(ui, &tab.doc, t, content_w, scale, &paper);
                    let h = tl.total_height;
                    list.push(MeasuredBlock {
                        block_idx: idx,
                        space_before: 8.0 * scale,
                        space_after: 10.0 * scale,
                        inner_height: h,
                        kind: MeasuredBlockKind::Table(tl),
                    });
                }
                Block::Image(img) => {
                    let il = measure_image(ui, &tab.doc, img, content_w, max_img_h, scale, &paper);
                    let h = il.total_height;
                    list.push(MeasuredBlock {
                        block_idx: idx,
                        space_before: 10.0 * scale,
                        space_after: 10.0 * scale,
                        inner_height: h,
                        kind: MeasuredBlockKind::Image(il),
                    });
                }
                Block::HorizontalRule => {
                    list.push(MeasuredBlock {
                        block_idx: idx,
                        space_before: 10.0 * scale,
                        space_after: 10.0 * scale,
                        inner_height: 12.0 * scale,
                        kind: MeasuredBlockKind::HorizontalRule,
                    });
                }
                Block::PageBreak => {
                    let h = match view_mode {
                        ViewMode::Pageless => 28.0 * scale,
                        ViewMode::Paginated => {
                            if show_marks {
                                18.0 * scale
                            } else if idx == focus_block_for_measure {
                                12.0 * scale
                            } else {
                                0.0
                            }
                        }
                    };
                    list.push(MeasuredBlock {
                        block_idx: idx,
                        space_before: 4.0 * scale,
                        space_after: 4.0 * scale,
                        inner_height: h,
                        kind: MeasuredBlockKind::PageBreak,
                    });
                }
            }
        }
        list
    };

    // 5. Render inside the canvas well ScrollArea.
    Frame::new()
        .fill(theme.canvas_well)
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            let viewport_w = ui.available_width().max(200.0);
            let viewport_h = ui.available_height().max(200.0);

            let scroll_out = egui::ScrollArea::both()
                .id_salt(("doc_editor_scroll", tab_id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (pages, total_canvas_w, total_canvas_h) = build_page_layouts(
                        &measured,
                        &page_setup,
                        zoom,
                        scale,
                        content_w,
                        content_h,
                        viewport_w,
                        viewport_h,
                        ui.cursor().min,
                    );

                    state.active_tab_mut().cached_page_count = pages.len().max(1);
                    outcome.total_pages = pages.len().max(1);

                    // Allocate the full scrollable canvas space and create the base interaction response.
                    let (canvas_rect, canvas_resp) = ui.allocate_exact_size(
                        vec2(total_canvas_w, total_canvas_h),
                        Sense::click_and_drag(),
                    );
                    let _ = canvas_rect;

                    // Determine current page containing caret focus block.
                    let focus_block = state.active_tab().selection.focus.block;
                    for page in &pages {
                        if page.blocks.iter().any(|b| b.block_idx == focus_block) {
                            outcome.current_page = page.page_idx + 1;
                            break;
                        }
                    }

                    // Collect find matches for highlighting (cloned for clean borrow during paint).
                    let find_open = state.find.open && !state.find.query.is_empty();
                    let find_matches: Vec<FindMatch> = if find_open {
                        state.find.matches.clone()
                    } else {
                        Vec::new()
                    };
                    let find_current = state.find.current_match;

                    // Paint page sheets, headers, footers, and all blocks.
                    let mut checklist_toggle: Option<usize> = None;
                    let mut clicked_image: Option<usize> = None;
                    let mut image_resize_update: Option<(usize, f32)> = None;
                    let mut widget_interacted = false;
                    let mut hovered_resize_cursor: Option<CursorIcon> = None;
                    let mut table_cell_edit: Option<(usize, usize, usize, String)> = None;
                    let mut table_cell_focused: Option<TableFocus> = None;
                    let mut table_cell_interacted = false;
                    let mut hovered_link_with_cmd = false;
                    let mut hovered_text = false;
                    let mut caret_screen_rect: Option<Rect> = None;
                    let mut scroll_target_rect: Option<Rect> = None;

                    let selection = state.active_tab().selection;
                    let selected_image_block = state.active_tab().selected_image_block;
                    let active_table_focus = state.active_tab().table_focus;
                    let ptr_hover = ui.input(|i| i.pointer.hover_pos());
                    let cmd_held = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);

                    // Clear stale image resize drag if pointer released or selection changed.
                    if let Some(drag) = view.dragging_image_resize {
                        if !ui.input(|i| i.pointer.primary_down())
                            || selected_image_block != Some(drag.block_idx)
                        {
                            view.dragging_image_resize = None;
                        }
                    }

                    let clip_rect = ui.clip_rect();

                    for page in &pages {
                        let page_visible = page.sheet_rect.intersects(clip_rect.expand(120.0));
                        if page_visible {
                            paint_page_sheet(
                                ui.painter(),
                                page,
                                pages.len(),
                                &page_setup,
                                &paper,
                                scale,
                            );
                        }

                        for pb in &page.blocks {
                            if view.scroll_to_block == Some(pb.block_idx) {
                                scroll_target_rect = Some(pb.rect.expand(24.0));
                            }

                            // Track hover cursor icon for paragraphs.
                            if let Some(hp) = ptr_hover {
                                if pb.rect.contains(hp) {
                                    if let MeasuredBlockKind::Paragraph { galley, .. } =
                                        &measured[pb.measured_idx].kind
                                    {
                                        hovered_text = true;
                                        if cmd_held {
                                            let cc = galley.cursor_from_pos(hp - pb.galley_origin);
                                            if let Some(Block::Paragraph(p)) =
                                                state.active_tab().doc.blocks.get(pb.block_idx)
                                            {
                                                if link_at_char(p, cc.index.0).is_some() {
                                                    hovered_link_with_cmd = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            let block_visible = pb.rect.intersects(clip_rect.expand(80.0));
                            if !block_visible && pb.block_idx != selection.focus.block {
                                continue;
                            }

                            match &measured[pb.measured_idx].kind {
                                MeasuredBlockKind::Paragraph { metrics, galley } => {
                                    let Some(Block::Paragraph(p)) =
                                        state.active_tab().doc.blocks.get(pb.block_idx)
                                    else {
                                        continue;
                                    };

                                    // 1. Block chrome (Quote bar, CodeBlock card, Callout card).
                                    if block_visible {
                                        paint_paragraph_chrome(
                                            ui.painter(),
                                            p,
                                            pb.rect,
                                            metrics,
                                            &paper,
                                            scale,
                                        );

                                        // 2. List marker / interactive checklist checkbox.
                                        if paint_list_marker(
                                            ui,
                                            &state.active_tab().doc,
                                            pb.block_idx,
                                            p,
                                            pb.rect,
                                            metrics,
                                            galley,
                                            &paper,
                                            scale,
                                            &mut widget_interacted,
                                        ) {
                                            checklist_toggle = Some(pb.block_idx);
                                        }

                                        // 3. Find match highlights.
                                        if !find_matches.is_empty() {
                                            for (mi, fm) in find_matches.iter().enumerate() {
                                                if fm.block == pb.block_idx {
                                                    let fill = if mi == find_current {
                                                        paper.find_current_bg
                                                    } else {
                                                        paper.find_match_bg
                                                    };
                                                    paint_galley_char_range(
                                                        ui.painter(),
                                                        galley,
                                                        pb.galley_origin,
                                                        fm.start_char,
                                                        fm.end_char,
                                                        fill,
                                                        false,
                                                    );
                                                }
                                            }
                                        }

                                        // 4. Selection highlight.
                                        if !selection.is_collapsed() {
                                            let (sel_start, sel_end) = selection.ordered();
                                            if pb.block_idx >= sel_start.block
                                                && pb.block_idx <= sel_end.block
                                            {
                                                let len = p.char_len();
                                                let s = if pb.block_idx == sel_start.block {
                                                    sel_start.offset
                                                } else {
                                                    0
                                                };
                                                let e = if pb.block_idx == sel_end.block {
                                                    sel_end.offset
                                                } else {
                                                    len
                                                };
                                                let multi_tail = pb.block_idx < sel_end.block;
                                                paint_galley_char_range(
                                                    ui.painter(),
                                                    galley,
                                                    pb.galley_origin,
                                                    s,
                                                    e,
                                                    paper.selection_bg,
                                                    multi_tail,
                                                );
                                            }
                                        }

                                        // 5. Galley text.
                                        ui.painter().galley(
                                            pb.galley_origin,
                                            Arc::clone(galley),
                                            paper.ink_primary,
                                        );

                                        // 6. Optional formatting mark (¶).
                                        if show_marks {
                                            let end_rect = galley
                                                .pos_from_cursor(CCursor::new(p.char_len()))
                                                .translate(pb.galley_origin.to_vec2());
                                            ui.painter().text(
                                                pos2(end_rect.max.x + 2.0, end_rect.center().y),
                                                Align2::LEFT_CENTER,
                                                "¶",
                                                FontId::proportional((10.0 * scale).max(8.0)),
                                                paper.ink_muted,
                                            );
                                        }
                                    }

                                    // 7. Caret rect & blinking caret paint.
                                    if selection.focus.block == pb.block_idx {
                                        let c_rect = galley
                                            .pos_from_cursor(CCursor::new(selection.focus.offset))
                                            .translate(pb.galley_origin.to_vec2());
                                        let caret_h = c_rect
                                            .height()
                                            .max(p.style.default_font_size() * scale);
                                        let final_caret = Rect::from_min_size(
                                            pos2(c_rect.min.x, c_rect.min.y),
                                            vec2(1.8, caret_h),
                                        );
                                        caret_screen_rect = Some(final_caret);

                                        if view.focused
                                            && active_table_focus.is_none()
                                            && !modal_open
                                            && !ui.ctx().egui_wants_keyboard_input()
                                        {
                                            let elapsed =
                                                view.caret_blink_anchor.elapsed().as_millis();
                                            let visible =
                                                (elapsed / CARET_BLINK_MS).is_multiple_of(2);
                                            if visible {
                                                let snapped_x = final_caret
                                                    .min
                                                    .x
                                                    .round_to_pixels(ui.pixels_per_point());
                                                let draw_rect = Rect::from_min_max(
                                                    pos2(snapped_x, final_caret.min.y + 1.0),
                                                    pos2(snapped_x + 1.8, final_caret.max.y - 1.0),
                                                );
                                                ui.painter().rect_filled(
                                                    draw_rect,
                                                    CornerRadius::ZERO,
                                                    paper.caret_color,
                                                );
                                            }
                                            let rem_ms =
                                                CARET_BLINK_MS - (elapsed % CARET_BLINK_MS);
                                            ui.ctx().request_repaint_after(Duration::from_millis(
                                                rem_ms as u64 + 16,
                                            ));
                                        }
                                    }
                                }
                                MeasuredBlockKind::Table(tl) => {
                                    if selection.focus.block == pb.block_idx {
                                        caret_screen_rect = Some(pb.rect);
                                    }
                                    if !block_visible {
                                        continue;
                                    }
                                    let Some(Block::Table(table)) =
                                        state.active_tab().doc.blocks.get(pb.block_idx)
                                    else {
                                        continue;
                                    };
                                    let default_font = page_setup.default_font.clone();
                                    paint_and_interact_table(
                                        ui,
                                        tab_id,
                                        pb.block_idx,
                                        table,
                                        tl,
                                        pb.rect,
                                        &default_font,
                                        &paper,
                                        scale,
                                        active_table_focus,
                                        &mut view.pending_table_focus,
                                        &mut table_cell_edit,
                                        &mut table_cell_focused,
                                        &mut table_cell_interacted,
                                    );
                                }
                                MeasuredBlockKind::Image(il) => {
                                    if selection.focus.block == pb.block_idx {
                                        caret_screen_rect = Some(pb.rect);
                                    }
                                    if !block_visible {
                                        continue;
                                    }
                                    let Some(Block::Image(img)) =
                                        state.active_tab().doc.blocks.get(pb.block_idx)
                                    else {
                                        continue;
                                    };
                                    let is_selected = selected_image_block == Some(pb.block_idx);
                                    if paint_and_interact_image(
                                        ui,
                                        tab_id,
                                        &state.active_tab().doc,
                                        pb.block_idx,
                                        img,
                                        il,
                                        pb.rect,
                                        content_w,
                                        &paper,
                                        scale,
                                        is_selected,
                                        &mut view.image_textures,
                                        &mut view.dragging_image_resize,
                                        &mut image_resize_update,
                                        &mut widget_interacted,
                                        &mut hovered_resize_cursor,
                                    ) {
                                        clicked_image = Some(pb.block_idx);
                                    }
                                }
                                MeasuredBlockKind::HorizontalRule => {
                                    let is_focused_block = selection.focus.block == pb.block_idx;
                                    if is_focused_block {
                                        caret_screen_rect = Some(pb.rect);
                                    }
                                    if block_visible {
                                        let cy = pb.rect.center().y;
                                        let in_multi_sel = !selection.is_collapsed() && {
                                            let (s, e) = selection.ordered();
                                            pb.block_idx >= s.block && pb.block_idx <= e.block
                                        };
                                        if in_multi_sel {
                                            ui.painter().rect_filled(
                                                pb.rect,
                                                CornerRadius::same(2),
                                                paper.selection_bg,
                                            );
                                        }
                                        if is_focused_block
                                            && view.focused
                                            && active_table_focus.is_none()
                                            && !modal_open
                                        {
                                            let half_h = (5.0 * scale).clamp(4.0, 9.0);
                                            let band = Rect::from_min_max(
                                                pos2(pb.rect.left() - 2.0, cy - half_h),
                                                pos2(pb.rect.right() + 2.0, cy + half_h),
                                            );
                                            ui.painter().rect_filled(
                                                band,
                                                CornerRadius::same(3),
                                                paper.callout_accent.linear_multiply(0.14),
                                            );
                                            ui.painter().hline(
                                                pb.rect.x_range(),
                                                cy,
                                                Stroke::new(
                                                    (1.5 * scale).max(1.5),
                                                    paper.callout_accent,
                                                ),
                                            );
                                            let caret_bar = Rect::from_min_max(
                                                pos2(pb.rect.left(), band.top()),
                                                pos2(pb.rect.left() + 2.5, band.bottom()),
                                            );
                                            ui.painter().rect_filled(
                                                caret_bar,
                                                CornerRadius::same(1),
                                                paper.callout_accent,
                                            );
                                        } else {
                                            ui.painter().hline(
                                                pb.rect.x_range(),
                                                cy,
                                                Stroke::new(
                                                    (1.0 * scale).max(1.0),
                                                    paper.rule_color,
                                                ),
                                            );
                                        }
                                    }
                                }
                                MeasuredBlockKind::PageBreak => {
                                    let is_focused_block = selection.focus.block == pb.block_idx;
                                    if is_focused_block {
                                        let focus_h = pb.rect.height().max(12.0 * scale);
                                        let focus_rect = Rect::from_center_size(
                                            pb.rect.center(),
                                            vec2(pb.rect.width(), focus_h),
                                        );
                                        caret_screen_rect = Some(focus_rect);
                                    }
                                    if block_visible {
                                        let show_full =
                                            view_mode == ViewMode::Pageless || show_marks;
                                        let show_focus_chrome = is_focused_block
                                            && view.focused
                                            && active_table_focus.is_none()
                                            && !modal_open;
                                        if show_full {
                                            if show_focus_chrome {
                                                ui.painter().rect_filled(
                                                    pb.rect,
                                                    CornerRadius::same(3),
                                                    paper.callout_accent.linear_multiply(0.14),
                                                );
                                            }
                                            paint_page_break_indicator(
                                                ui.painter(),
                                                pb.rect,
                                                &paper,
                                                scale,
                                            );
                                            if show_focus_chrome {
                                                let caret_bar = Rect::from_min_max(
                                                    pos2(pb.rect.left(), pb.rect.top() + 1.0),
                                                    pos2(
                                                        pb.rect.left() + 2.5,
                                                        pb.rect.bottom() - 1.0,
                                                    ),
                                                );
                                                ui.painter().rect_filled(
                                                    caret_bar,
                                                    CornerRadius::same(1),
                                                    paper.callout_accent,
                                                );
                                            }
                                        } else if is_focused_block {
                                            // Paginated mode with formatting marks off: render a minimal subtle indicator.
                                            let cy = pb.rect.center().y;
                                            let half_h = (5.0 * scale).clamp(4.0, 8.0);
                                            let band = Rect::from_min_max(
                                                pos2(pb.rect.left() - 2.0, cy - half_h),
                                                pos2(pb.rect.right() + 2.0, cy + half_h),
                                            );
                                            let accent = if show_focus_chrome {
                                                paper.callout_accent
                                            } else {
                                                paper.rule_color
                                            };
                                            if show_focus_chrome {
                                                ui.painter().rect_filled(
                                                    band,
                                                    CornerRadius::same(3),
                                                    paper.callout_accent.linear_multiply(0.14),
                                                );
                                            }
                                            ui.painter().extend(Shape::dashed_line(
                                                &[pos2(pb.rect.left(), cy), pos2(pb.rect.right(), cy)],
                                                Stroke::new(1.0, accent),
                                                5.0,
                                                4.0,
                                            ));
                                            if show_focus_chrome {
                                                let caret_bar = Rect::from_min_max(
                                                    pos2(pb.rect.left(), band.top()),
                                                    pos2(pb.rect.left() + 2.5, band.bottom()),
                                                );
                                                ui.painter().rect_filled(
                                                    caret_bar,
                                                    CornerRadius::same(1),
                                                    paper.callout_accent,
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Apply deferred interactive mutations from checkboxes / images / table cells.
                    if let Some(b_idx) = checklist_toggle {
                        if state.active_tab().table_focus.is_some() {
                            if let Some(focused_id) = ui.memory(|m| m.focused()) {
                                ui.memory_mut(|m| m.surrender_focus(focused_id));
                            }
                        }
                        let tab = state.active_tab_mut();
                        tab.table_focus = None;
                        tab.history
                            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                        if let Some(Block::Paragraph(p)) = tab.doc.blocks.get_mut(b_idx) {
                            if let ListKind::Checklist { checked } = &mut p.list {
                                *checked = !*checked;
                            }
                        }
                        tab.mark_modified();
                        state.find.dirty = true;
                        outcome.doc_changed = true;
                        view.dragging_selection = false;
                        ui.ctx().request_repaint();
                    }

                    if let Some(b_idx) = clicked_image {
                        if state.active_tab().table_focus.is_some() {
                            if let Some(focused_id) = ui.memory(|m| m.focused()) {
                                ui.memory_mut(|m| m.surrender_focus(focused_id));
                            }
                        }
                        let tab = state.active_tab_mut();
                        tab.selected_image_block = Some(b_idx);
                        tab.table_focus = None;
                        tab.selection = DocSelection::collapsed(DocPosition {
                            block: b_idx,
                            offset: 0,
                        });
                        view.focused = true;
                        view.dragging_selection = false;
                        outcome.selection_changed = true;
                    }

                    if let Some((b_idx, new_frac)) = image_resize_update {
                        let tab = state.active_tab_mut();
                        let need_undo = view
                            .dragging_image_resize
                            .is_some_and(|d| d.block_idx == b_idx && !d.undo_recorded);
                        if need_undo {
                            tab.history.record_before(
                                &tab.doc,
                                tab.selection,
                                EditCoalesceKind::None,
                            );
                            if let Some(drag) = &mut view.dragging_image_resize {
                                drag.undo_recorded = true;
                            }
                        }
                        if let Some(Block::Image(img)) = tab.doc.blocks.get_mut(b_idx) {
                            img.width_fraction = new_frac.clamp(0.15, 1.0);
                        }
                        tab.mark_modified();
                        outcome.doc_changed = true;
                        view.dragging_selection = false;
                        ui.ctx().request_repaint();
                    }

                    if let Some(tf) = table_cell_focused {
                        let tab = state.active_tab_mut();
                        if tab.table_focus != Some(tf) {
                            tab.history.break_coalescing();
                        }
                        tab.table_focus = Some(tf);
                        tab.selected_image_block = None;
                        let pos = tab.doc.clamp_pos(DocPosition {
                            block: tf.block_idx,
                            offset: 0,
                        });
                        if tab.selection != DocSelection::collapsed(pos) {
                            tab.selection = DocSelection::collapsed(pos);
                            outcome.selection_changed = true;
                        }
                        view.focused = false;
                        view.dragging_selection = false;
                    }

                    if let Some((b_idx, row, col, new_text)) = table_cell_edit {
                        let tab = state.active_tab_mut();
                        tab.history.record_before(
                            &tab.doc,
                            tab.selection,
                            EditCoalesceKind::InsertText,
                        );
                        if let Some(Block::Table(t)) = tab.doc.blocks.get_mut(b_idx) {
                            if let Some(cell) = t.rows.get_mut(row).and_then(|r| r.get_mut(col)) {
                                cell.text = new_text;
                            }
                        }
                        tab.mark_modified();
                        state.find.dirty = true;
                        outcome.doc_changed = true;
                        ui.ctx().request_repaint();
                    }

                    // Clicking anywhere inside the canvas viewport outside any table cell clears table focus.
                    if !modal_open
                        && state.active_tab().table_focus.is_some()
                        && !table_cell_interacted
                        && table_cell_focused.is_none()
                    {
                        let clicked_in_well = ui.input(|i| {
                            i.pointer.primary_pressed()
                                && i.pointer
                                    .interact_pos()
                                    .is_some_and(|p| well_rect.contains(p))
                        });
                        if clicked_in_well {
                            if let Some(focused_id) = ui.memory(|m| m.focused()) {
                                ui.memory_mut(|m| m.surrender_focus(focused_id));
                            }
                            let tab = state.active_tab_mut();
                            tab.table_focus = None;
                            tab.history.break_coalescing();
                            view.pending_table_focus = None;
                            view.focused = true;
                        }
                    }

                    // Mouse cursor icon on hover / active resize.
                    if let Some(resize_icon) = hovered_resize_cursor {
                        ui.ctx().set_cursor_icon(resize_icon);
                    } else if hovered_link_with_cmd {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    } else if hovered_text && !modal_open {
                        ui.ctx().set_cursor_icon(CursorIcon::Text);
                    }

                    // Pointer interaction on the canvas (click, double/triple click, Shift+click, drag, Ctrl+click link).
                    let suppress_canvas_click = checklist_toggle.is_some()
                        || clicked_image.is_some()
                        || widget_interacted
                        || view.dragging_image_resize.is_some()
                        || table_cell_focused.is_some()
                        || table_cell_interacted
                        || modal_open
                        || canvas_resp.context_menu_opened();

                    if !suppress_canvas_click {
                        let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
                        let primary_down = ui.input(|i| i.pointer.primary_down());
                        let shift = ui.input(|i| i.modifiers.shift);
                        let is_triple = canvas_resp.triple_clicked();
                        let is_double = canvas_resp.double_clicked();

                        if is_triple {
                            if let Some(ptr) = canvas_resp.interact_pointer_pos() {
                                if let Some(hit) = hit_test_document(ptr, &pages, &measured) {
                                    let tab = state.active_tab_mut();
                                    tab.selection = editor::select_block(&tab.doc, hit.block);
                                    tab.table_focus = None;
                                    tab.selected_image_block = None;
                                    sync_typing_format(tab);
                                    view.focused = true;
                                    view.dragging_selection = false;
                                    view.preferred_x = None;
                                    view.reset_caret_blink();
                                    outcome.selection_changed = true;
                                }
                            }
                        } else if is_double {
                            if let Some(ptr) = canvas_resp.interact_pointer_pos() {
                                if let Some(hit) = hit_test_document(ptr, &pages, &measured) {
                                    let tab = state.active_tab_mut();
                                    tab.selection = editor::select_word_at(&tab.doc, hit);
                                    tab.table_focus = None;
                                    tab.selected_image_block = None;
                                    sync_typing_format(tab);
                                    view.focused = true;
                                    view.dragging_selection = false;
                                    view.preferred_x = None;
                                    view.reset_caret_blink();
                                    outcome.selection_changed = true;
                                }
                            }
                        } else if primary_pressed && canvas_resp.is_pointer_button_down_on() {
                            if let Some(ptr) = canvas_resp.interact_pointer_pos() {
                                let now = Instant::now();
                                let same_spot = view.last_click_time.is_some_and(|t| {
                                    now.saturating_duration_since(t) <= Duration::from_millis(450)
                                        && ptr.distance(view.last_click_pos) <= 6.0
                                });
                                let streak = if !shift && !cmd_held && same_spot {
                                    if view.click_streak >= 3 {
                                        1
                                    } else {
                                        view.click_streak + 1
                                    }
                                } else {
                                    1
                                };
                                view.last_click_time = Some(now);
                                view.last_click_pos = ptr;
                                view.click_streak = streak;

                                if let Some(hit) = hit_test_document(ptr, &pages, &measured) {
                                    // Surrender focus from any other egui TextEdit (e.g. table cell or Find bar).
                                    if let Some(focused_id) = ui.memory(|m| m.focused()) {
                                        ui.memory_mut(|m| m.surrender_focus(focused_id));
                                    }

                                    if streak == 3 {
                                        let tab = state.active_tab_mut();
                                        tab.selection = editor::select_block(&tab.doc, hit.block);
                                        tab.table_focus = None;
                                        tab.selected_image_block = None;
                                        sync_typing_format(tab);
                                        view.focused = true;
                                        view.dragging_selection = false;
                                        view.preferred_x = None;
                                        view.reset_caret_blink();
                                        outcome.selection_changed = true;
                                    } else if streak == 2 {
                                        let tab = state.active_tab_mut();
                                        tab.selection = editor::select_word_at(&tab.doc, hit);
                                        tab.table_focus = None;
                                        tab.selected_image_block = None;
                                        sync_typing_format(tab);
                                        view.focused = true;
                                        view.dragging_selection = false;
                                        view.preferred_x = None;
                                        view.reset_caret_blink();
                                        outcome.selection_changed = true;
                                    } else {
                                        // Ctrl+Click opens hyperlink if present at click location.
                                        if cmd_held {
                                            if let Some(Block::Paragraph(p)) =
                                                state.active_tab().doc.blocks.get(hit.block)
                                            {
                                                if let Some(url) = link_at_char(p, hit.offset) {
                                                    outcome.open_link = Some(url);
                                                }
                                            }
                                        }

                                        let tab = state.active_tab_mut();
                                        if shift {
                                            tab.selection.focus = hit;
                                        } else {
                                            tab.selection = DocSelection::collapsed(hit);
                                        }
                                        tab.table_focus = None;
                                        tab.selected_image_block = None;
                                        sync_typing_format(tab);
                                        view.focused = true;
                                        view.dragging_selection = true;
                                        view.preferred_x = None;
                                        view.reset_caret_blink();
                                        outcome.selection_changed = true;
                                    }
                                }
                            }
                        }

                        if view.dragging_selection && !is_double && !is_triple {
                            if primary_down {
                                if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                                    if let Some(hit) = hit_test_document(ptr, &pages, &measured) {
                                        let tab = state.active_tab_mut();
                                        if tab.selection.focus != hit {
                                            tab.selection.focus = hit;
                                            sync_typing_format(tab);
                                            view.reset_caret_blink();
                                            outcome.selection_changed = true;
                                        }
                                    }
                                    // Gentle edge auto-scroll during drag selection.
                                    if ptr.y < well_rect.top() + 24.0 {
                                        ui.scroll_with_delta(vec2(0.0, 12.0));
                                    } else if ptr.y > well_rect.bottom() - 24.0 {
                                        ui.scroll_with_delta(vec2(0.0, -12.0));
                                    }
                                }
                            } else {
                                view.dragging_selection = false;
                            }
                        }

                        // Right-click places caret if clicking outside current selection before opening context menu.
                        if canvas_resp.secondary_clicked() {
                            if let Some(ptr) = canvas_resp.interact_pointer_pos() {
                                if let Some(hit) = hit_test_document(ptr, &pages, &measured) {
                                    let tab = state.active_tab_mut();
                                    let (s, e) = tab.selection.ordered();
                                    if tab.selection.is_collapsed() || hit < s || hit > e {
                                        tab.selection = DocSelection::collapsed(hit);
                                        sync_typing_format(tab);
                                        outcome.selection_changed = true;
                                    }
                                    view.focused = true;
                                }
                            }
                        }
                    }

                    // Right-click context menu.
                    let has_selection = !state.active_tab().selection.is_collapsed();
                    canvas_resp.context_menu(|ui| {
                        ui.set_min_width(176.0);
                        if let Some(act) = show_editor_context_menu(ui, has_selection) {
                            outcome.request_context_menu_action = Some(act);
                            ui.close();
                        }
                    });

                    // Programmatic scroll targets (outline/find jump or caret keep-in-view).
                    if let Some(target_rect) = scroll_target_rect {
                        ui.scroll_to_rect(target_rect, Some(Align::Center));
                        view.scroll_to_block = None;
                        view.ensure_caret_visible = false;
                    } else if view.ensure_caret_visible {
                        if let Some(cr) = caret_screen_rect {
                            let padded = cr.expand2(vec2(12.0, 28.0));
                            ui.scroll_to_rect(padded, None);
                        }
                        view.ensure_caret_visible = false;
                    }
                });

            let clamped_offset = scroll_out.state.clamped_offset();
            state.active_tab_mut().scroll_y = clamped_offset.y;
            view.last_scroll_x = clamped_offset.x;
        });

    // Compute 1-based (line, col) for the status HUD.
    let tab = state.active_tab();
    outcome.cursor_line_col =
        compute_cursor_line_col(&tab.doc, tab.selection.focus, &view.galley_cache.galleys);

    outcome
}

#[allow(clippy::too_many_arguments)]
fn build_page_layouts(
    measured: &[MeasuredBlock],
    setup: &PageSetup,
    zoom: f32,
    scale: f32,
    content_w: f32,
    content_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    origin: Pos2,
) -> (Vec<PageLayout>, f32, f32) {
    match setup.view_mode {
        ViewMode::Paginated => {
            let (page_w_pt, page_h_pt) = setup.page_dimensions_pt();
            let page_w = page_w_pt * scale;
            let page_h = page_h_pt * scale;
            let margin_top = setup.margin_top * scale;
            let margin_left = setup.margin_left * scale;
            let page_gap = PAGE_GAP_BASE * zoom;

            // Pack measured blocks onto pages.
            struct RawPlacement {
                measured_idx: usize,
                y_in_content: f32,
            }
            let mut raw_pages: Vec<Vec<RawPlacement>> = Vec::new();
            let mut cur_page: Vec<RawPlacement> = Vec::new();
            let mut cursor_y = 0.0f32;

            for (m_idx, mb) in measured.iter().enumerate() {
                if matches!(mb.kind, MeasuredBlockKind::PageBreak) {
                    let raw_y = if mb.inner_height > 0.0 {
                        cursor_y + if cur_page.is_empty() { 0.0 } else { mb.space_before }
                    } else {
                        cursor_y
                    };
                    let y = raw_y.min((content_h - mb.inner_height).max(0.0));
                    cur_page.push(RawPlacement {
                        measured_idx: m_idx,
                        y_in_content: y,
                    });
                    raw_pages.push(cur_page);
                    cur_page = Vec::new();
                    cursor_y = 0.0;
                    continue;
                }

                let mut sb = if cur_page.is_empty() {
                    0.0
                } else {
                    mb.space_before
                };
                if !cur_page.is_empty() && cursor_y + sb + mb.inner_height > content_h {
                    raw_pages.push(cur_page);
                    cur_page = Vec::new();
                    cursor_y = 0.0;
                    sb = 0.0;
                }

                let y = cursor_y + sb;
                cur_page.push(RawPlacement {
                    measured_idx: m_idx,
                    y_in_content: y,
                });
                cursor_y = y + mb.inner_height + mb.space_after;
            }
            raw_pages.push(cur_page);

            let total_w = viewport_w.max(page_w + 32.0);
            let page_x = origin.x + ((total_w - page_w) * 0.5).max(16.0);
            let mut pages = Vec::with_capacity(raw_pages.len());
            let mut y = origin.y + CANVAS_TOP_PAD;

            for (p_idx, raw_blocks) in raw_pages.into_iter().enumerate() {
                let sheet_rect = Rect::from_min_size(pos2(page_x, y), vec2(page_w, page_h));
                let content_rect = Rect::from_min_size(
                    pos2(sheet_rect.left() + margin_left, sheet_rect.top() + margin_top),
                    vec2(content_w, content_h),
                );
                let mut placed = Vec::with_capacity(raw_blocks.len());
                for rp in raw_blocks {
                    let mb = &measured[rp.measured_idx];
                    let block_rect = Rect::from_min_size(
                        pos2(content_rect.left(), content_rect.top() + rp.y_in_content),
                        vec2(content_w, mb.inner_height),
                    );
                    let galley_origin = match &mb.kind {
                        MeasuredBlockKind::Paragraph { metrics, .. } => pos2(
                            block_rect.left() + metrics.galley_origin_x_rel,
                            block_rect.top() + metrics.pad_top,
                        ),
                        _ => block_rect.min,
                    };
                    placed.push(PlacedBlock {
                        block_idx: mb.block_idx,
                        rect: block_rect,
                        galley_origin,
                        measured_idx: rp.measured_idx,
                    });
                }
                pages.push(PageLayout {
                    page_idx: p_idx,
                    sheet_rect,
                    content_rect,
                    blocks: placed,
                });
                y += page_h + page_gap;
            }

            let total_h = (y - origin.y - page_gap + CANVAS_BOTTOM_PAD).max(viewport_h);
            (pages, total_w, total_h)
        }
        ViewMode::Pageless => {
            let pad_x = PAGELESS_PAD_X_BASE * zoom;
            let pad_y = PAGELESS_PAD_Y_BASE * zoom;
            let sheet_w = content_w + pad_x * 2.0;
            let total_w = viewport_w.max(sheet_w + 32.0);
            let sheet_x = origin.x + ((total_w - sheet_w) * 0.5).max(16.0);
            let sheet_y = origin.y + CANVAS_TOP_PAD;

            let mut cursor_y = 0.0f32;
            let mut placed = Vec::with_capacity(measured.len());
            for (m_idx, mb) in measured.iter().enumerate() {
                let sb = if m_idx == 0 { 0.0 } else { mb.space_before };
                let y_in_content = cursor_y + sb;
                let block_rect = Rect::from_min_size(
                    pos2(sheet_x + pad_x, sheet_y + pad_y + y_in_content),
                    vec2(content_w, mb.inner_height),
                );
                let galley_origin = match &mb.kind {
                    MeasuredBlockKind::Paragraph { metrics, .. } => pos2(
                        block_rect.left() + metrics.galley_origin_x_rel,
                        block_rect.top() + metrics.pad_top,
                    ),
                    _ => block_rect.min,
                };
                placed.push(PlacedBlock {
                    block_idx: mb.block_idx,
                    rect: block_rect,
                    galley_origin,
                    measured_idx: m_idx,
                });
                cursor_y = y_in_content + mb.inner_height + mb.space_after;
            }

            let sheet_h = (cursor_y + pad_y * 2.0).max(viewport_h - CANVAS_TOP_PAD - CANVAS_BOTTOM_PAD);
            let sheet_rect = Rect::from_min_size(pos2(sheet_x, sheet_y), vec2(sheet_w, sheet_h));
            let content_rect = Rect::from_min_size(
                pos2(sheet_x + pad_x, sheet_y + pad_y),
                vec2(content_w, cursor_y.max(1.0)),
            );
            let total_h = (sheet_h + CANVAS_TOP_PAD + CANVAS_BOTTOM_PAD).max(viewport_h);

            (
                vec![PageLayout {
                    page_idx: 0,
                    sheet_rect,
                    content_rect,
                    blocks: placed,
                }],
                total_w,
                total_h,
            )
        }
    }
}

fn paint_page_sheet(
    painter: &Painter,
    page: &PageLayout,
    total_pages: usize,
    setup: &PageSetup,
    paper: &PaperPalette,
    scale: f32,
) {
    let radius = CornerRadius::same(2);
    painter.rect_filled(page.sheet_rect, radius, paper.page_bg);
    painter.rect_stroke(
        page.sheet_rect,
        radius,
        Stroke::new(1.0, paper.page_border),
        StrokeKind::Outside,
    );

    if setup.view_mode != ViewMode::Paginated {
        return;
    }

    let meta_font = FontId::new(
        (9.5 * scale).max(7.0),
        doc_font_family(&setup.default_font, false, false),
    );

    // Optional running header in top margin.
    if setup.show_header && !setup.header_text.trim().is_empty() {
        let header_y = (page.sheet_rect.top() + page.content_rect.top()) * 0.5;
        painter.text(
            pos2(page.content_rect.left(), header_y),
            Align2::LEFT_CENTER,
            setup.header_text.trim(),
            meta_font.clone(),
            paper.ink_muted,
        );
    }

    // Optional footer and/or "Page X of Y" in bottom margin.
    let has_footer_text = setup.show_footer && !setup.footer_text.trim().is_empty();
    let has_page_num = setup.show_page_numbers;
    if has_footer_text || has_page_num {
        let footer_y = (page.content_rect.bottom() + page.sheet_rect.bottom()) * 0.5;
        let page_label = format!("Page {} of {}", page.page_idx + 1, total_pages.max(1));
        match (has_footer_text, has_page_num) {
            (true, true) => {
                painter.text(
                    pos2(page.content_rect.left(), footer_y),
                    Align2::LEFT_CENTER,
                    setup.footer_text.trim(),
                    meta_font.clone(),
                    paper.ink_muted,
                );
                painter.text(
                    pos2(page.content_rect.right(), footer_y),
                    Align2::RIGHT_CENTER,
                    page_label,
                    meta_font,
                    paper.ink_muted,
                );
            }
            (true, false) => {
                painter.text(
                    pos2(page.content_rect.center().x, footer_y),
                    Align2::CENTER_CENTER,
                    setup.footer_text.trim(),
                    meta_font,
                    paper.ink_muted,
                );
            }
            (false, true) => {
                painter.text(
                    pos2(page.content_rect.center().x, footer_y),
                    Align2::CENTER_CENTER,
                    page_label,
                    meta_font,
                    paper.ink_muted,
                );
            }
            (false, false) => {}
        }
    }
}

fn paint_paragraph_chrome(
    painter: &Painter,
    p: &ParagraphBlock,
    block_rect: Rect,
    metrics: &ParaMetrics,
    paper: &PaperPalette,
    scale: f32,
) {
    let box_left = block_rect.left() + metrics.indent_px + metrics.list_gutter;
    let box_rect = Rect::from_min_max(pos2(box_left, block_rect.top()), block_rect.max);

    match p.style {
        BlockStyle::Quote => {
            let bar = Rect::from_min_max(
                pos2(box_left + 2.0 * scale, block_rect.top() + 1.0),
                pos2(box_left + 2.0 * scale + 3.0, block_rect.bottom() - 1.0),
            );
            painter.rect_filled(bar, CornerRadius::same(1), paper.quote_bar);
        }
        BlockStyle::CodeBlock => {
            painter.rect_filled(box_rect, CornerRadius::same(6), paper.code_bg);
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(6),
                Stroke::new(1.0, paper.table_border),
                StrokeKind::Inside,
            );
            let lang = p.code_language.trim();
            if !lang.is_empty() {
                painter.text(
                    pos2(box_rect.right() - 8.0 * scale, box_rect.top() + 6.0 * scale),
                    Align2::RIGHT_TOP,
                    lang,
                    FontId::new(
                        (8.5 * scale).max(7.0),
                        doc_font_family("Adwaita Mono", false, false),
                    ),
                    paper.ink_muted,
                );
            }
        }
        BlockStyle::Callout => {
            painter.rect_filled(box_rect, CornerRadius::same(6), paper.callout_bg);
            let accent = Rect::from_min_max(
                pos2(box_rect.left(), box_rect.top()),
                pos2(box_rect.left() + 3.5, box_rect.bottom()),
            );
            painter.rect_filled(
                accent,
                CornerRadius {
                    nw: 6,
                    sw: 6,
                    ne: 0,
                    se: 0,
                },
                paper.callout_accent,
            );
        }
        _ => {}
    }
}

/// Paint bullet, numbered marker, or clickable checklist checkbox in the left gutter.
/// Returns `true` if a checklist checkbox was clicked.
#[allow(clippy::too_many_arguments)]
fn paint_list_marker(
    ui: &mut Ui,
    doc: &Document,
    block_idx: usize,
    p: &ParagraphBlock,
    block_rect: Rect,
    metrics: &ParaMetrics,
    galley: &egui::Galley,
    paper: &PaperPalette,
    scale: f32,
    widget_interacted: &mut bool,
) -> bool {
    if p.list == ListKind::None {
        return false;
    }

    let first_row_h = galley
        .rows
        .first()
        .map(|r| r.height())
        .unwrap_or_else(|| p.style.default_font_size() * scale * p.line_spacing);
    let center_y = block_rect.top() + metrics.pad_top + first_row_h * 0.5;
    let gutter_left = block_rect.left() + metrics.indent_px;
    let gutter_right = gutter_left + metrics.list_gutter;

    match p.list {
        ListKind::None => false,
        ListKind::Bullet => {
            let glyph = match p.indent % 3 {
                0 => "•",
                1 => "◦",
                _ => "▪",
            };
            let font_px = (p.style.default_font_size() * scale).max(9.0);
            ui.painter().text(
                pos2((gutter_left + gutter_right) * 0.5 - 1.0, center_y),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(font_px),
                paper.ink_secondary,
            );
            false
        }
        ListKind::Numbered => {
            let num = doc.numbered_list_index(block_idx);
            let font_px = (p.style.default_font_size() * scale * 0.92).max(8.5);
            ui.painter().text(
                pos2(gutter_right - 5.0 * scale, center_y),
                Align2::RIGHT_CENTER,
                format!("{num}."),
                FontId::new(
                    font_px,
                    doc_font_family(&doc.page_setup.default_font, false, false),
                ),
                paper.ink_secondary,
            );
            false
        }
        ListKind::Checklist { checked } => {
            let box_sz = (12.5 * scale).clamp(11.0, 22.0);
            let cb_rect = Rect::from_center_size(
                pos2((gutter_left + gutter_right) * 0.5 - 1.0, center_y),
                Vec2::splat(box_sz),
            )
            .round_to_pixels(ui.pixels_per_point());
            let resp = ui.interact(
                cb_rect.expand(3.0),
                Id::unique(("wdoc_chk", block_idx)),
                Sense::click(),
            );
            if resp.is_pointer_button_down_on() || resp.clicked() || resp.dragged() {
                *widget_interacted = true;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if checked {
                ui.painter()
                    .rect_filled(cb_rect, CornerRadius::same(3), paper.callout_accent);
                let p1 = pos2(cb_rect.left() + box_sz * 0.22, cb_rect.center().y + box_sz * 0.02);
                let p2 = pos2(cb_rect.center().x - box_sz * 0.06, cb_rect.bottom() - box_sz * 0.24);
                let p3 = pos2(cb_rect.right() - box_sz * 0.20, cb_rect.top() + box_sz * 0.26);
                let check_stroke = Stroke::new((1.6 * scale).max(1.4), Color32::WHITE);
                ui.painter().line_segment([p1, p2], check_stroke);
                ui.painter().line_segment([p2, p3], check_stroke);
            } else {
                ui.painter()
                    .rect_filled(cb_rect, CornerRadius::same(3), paper.page_bg);
                let stroke_col = if resp.hovered() {
                    paper.callout_accent
                } else {
                    paper.ink_secondary
                };
                ui.painter().rect_stroke(
                    cb_rect,
                    CornerRadius::same(3),
                    Stroke::new(1.2, stroke_col),
                    StrokeKind::Inside,
                );
            }
            resp.clicked()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_and_interact_table(
    ui: &mut Ui,
    tab_id: u64,
    block_idx: usize,
    table: &TableBlock,
    tl: &TableLayout,
    block_rect: Rect,
    default_font: &str,
    paper: &PaperPalette,
    scale: f32,
    active_focus: Option<TableFocus>,
    pending_focus: &mut Option<TableFocus>,
    out_edit: &mut Option<(usize, usize, usize, String)>,
    out_focus: &mut Option<TableFocus>,
    out_interacted: &mut bool,
) {
    let pad_x = 7.0 * scale;
    let pad_y = 5.0 * scale;
    let font_px = (10.5 * scale).max(7.0);
    let border = Stroke::new(1.0, paper.table_border);

    let mut y = block_rect.top();
    for (ri, row) in table.rows.iter().enumerate() {
        let rh = tl.row_heights.get(ri).copied().unwrap_or(26.0 * scale);
        let mut x = block_rect.left();
        for (ci, cell) in row.iter().enumerate() {
            let cw = tl.col_widths.get(ci).copied().unwrap_or(80.0);
            let cell_rect = Rect::from_min_size(pos2(x, y), vec2(cw, rh));

            let bg = if let Some([r, g, b, a]) = cell.bg_color {
                Color32::from_rgba_unmultiplied(r, g, b, a)
            } else if table.header_row && ri == 0 {
                paper.table_header_bg
            } else {
                paper.page_bg
            };
            ui.painter().rect_filled(cell_rect, CornerRadius::ZERO, bg);
            ui.painter()
                .rect_stroke(cell_rect, CornerRadius::ZERO, border, StrokeKind::Inside);

            let is_focused = active_focus
                == Some(TableFocus {
                    block_idx,
                    row: ri,
                    col: ci,
                });
            if is_focused {
                ui.painter().rect_stroke(
                    cell_rect.shrink(0.5),
                    CornerRadius::ZERO,
                    Stroke::new(1.5, paper.callout_accent),
                    StrokeKind::Inside,
                );
            }

            let inner = Rect::from_min_max(
                pos2(cell_rect.left() + pad_x, cell_rect.top() + pad_y),
                pos2(
                    (cell_rect.right() - pad_x).max(cell_rect.left() + pad_x + 8.0),
                    (cell_rect.bottom() - pad_y).max(cell_rect.top() + pad_y + 8.0),
                ),
            );
            let is_bold = cell.bold || (table.header_row && ri == 0);
            let family = doc_font_family(default_font, is_bold, false);
            let mut text_buf = cell.text.clone();
            let cell_id = Id::unique(("wdoc_tbl", tab_id, block_idx, ri, ci));

            let edit_resp = ui
                .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                    ui.visuals_mut().selection.bg_fill = paper.selection_bg;
                    ui.visuals_mut().text_cursor.stroke = Stroke::new(1.5, paper.caret_color);
                    let te = egui::TextEdit::multiline(&mut text_buf)
                        .id(cell_id)
                        .frame(Frame::NONE)
                        .background_color(Color32::TRANSPARENT)
                        .margin(Margin::ZERO)
                        .text_color(paper.ink_primary)
                        .font(FontId::new(font_px, family))
                        .desired_width(inner.width())
                        .desired_rows(1);
                    ui.add_sized(inner.size(), te)
                })
                .inner;

            if *pending_focus
                == Some(TableFocus {
                    block_idx,
                    row: ri,
                    col: ci,
                })
            {
                edit_resp.request_focus();
                *pending_focus = None;
            }

            if edit_resp.gained_focus()
                || edit_resp.clicked()
                || edit_resp.is_pointer_button_down_on()
                || edit_resp.dragged()
            {
                *out_interacted = true;
            }
            if edit_resp.gained_focus() || edit_resp.clicked() {
                *out_focus = Some(TableFocus {
                    block_idx,
                    row: ri,
                    col: ci,
                });
            } else if ui.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| cell_rect.contains(p))
            }) {
                // Clicking inside the cell's padding area also focuses this cell instead of defocusing the table.
                edit_resp.request_focus();
                *out_interacted = true;
                *out_focus = Some(TableFocus {
                    block_idx,
                    row: ri,
                    col: ci,
                });
            }
            if edit_resp.changed() && text_buf != cell.text {
                *out_edit = Some((block_idx, ri, ci, text_buf));
            }

            x += cw;
        }
        y += rh;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_and_interact_image(
    ui: &mut Ui,
    tab_id: u64,
    doc: &Document,
    block_idx: usize,
    img: &ImageBlock,
    il: &ImageLayout,
    block_rect: Rect,
    content_w: f32,
    paper: &PaperPalette,
    scale: f32,
    selected: bool,
    textures: &mut HashMap<String, TextureHandle>,
    dragging_resize: &mut Option<ImageResizeDrag>,
    out_resize_update: &mut Option<(usize, f32)>,
    widget_interacted: &mut bool,
    hovered_resize_cursor: &mut Option<CursorIcon>,
) -> bool {
    let img_rect = Rect::from_min_size(
        pos2(block_rect.left() + il.img_x_rel, block_rect.top()),
        vec2(il.img_w, il.img_h),
    );
    let resp = ui.interact(
        img_rect,
        Id::unique(("wdoc_img", tab_id, block_idx)),
        Sense::click(),
    );
    if resp.is_pointer_button_down_on() || resp.clicked() || resp.dragged() {
        *widget_interacted = true;
    }

    if let Some(handle) =
        get_or_load_image_texture(ui.ctx(), tab_id, doc, &img.image_id, textures)
    {
        ui.painter().image(
            handle.id(),
            img_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter()
            .rect_filled(img_rect, CornerRadius::same(4), paper.code_bg);
        ui.painter().text(
            img_rect.center(),
            Align2::CENTER_CENTER,
            "Missing image",
            FontId::proportional((11.0 * scale).max(9.0)),
            paper.ink_muted,
        );
    }

    let mut handle_interacted = false;
    if selected {
        ui.painter().rect_stroke(
            img_rect,
            CornerRadius::same(2),
            Stroke::new(2.0, paper.callout_accent),
            StrokeKind::Outside,
        );
        // Interactive corner resize handles for selected image.
        let corners: [(usize, Pos2, bool, CursorIcon); 4] = [
            (0, img_rect.left_top(), false, CursorIcon::ResizeNwSe),
            (1, img_rect.right_top(), true, CursorIcon::ResizeNeSw),
            (2, img_rect.left_bottom(), false, CursorIcon::ResizeNeSw),
            (3, img_rect.right_bottom(), true, CursorIcon::ResizeNwSe),
        ];
        for (c_idx, corner, right_edge, cursor_icon) in corners {
            let hit_rect = Rect::from_center_size(corner, Vec2::splat(12.0));
            let h_resp = ui.interact(
                hit_rect,
                Id::unique(("wdoc_img_hdl", tab_id, block_idx, c_idx)),
                Sense::click_and_drag(),
            );
            let h_active = h_resp.is_pointer_button_down_on()
                || h_resp.drag_started()
                || h_resp.dragged()
                || h_resp.clicked();
            if h_active {
                handle_interacted = true;
                *widget_interacted = true;
            }
            if h_resp.hovered() || h_resp.dragged() || h_resp.is_pointer_button_down_on() {
                *hovered_resize_cursor = Some(cursor_icon);
            }
            if (h_resp.drag_started()
                || (h_resp.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_pressed())))
                && dragging_resize.is_none()
            {
                if let Some(ptr) = h_resp
                    .interact_pointer_pos()
                    .or_else(|| ui.input(|i| i.pointer.interact_pos()))
                {
                    *dragging_resize = Some(ImageResizeDrag {
                        block_idx,
                        right_edge,
                        cursor_icon,
                        start_pointer_x: ptr.x,
                        start_width_fraction: img.width_fraction,
                        undo_recorded: false,
                    });
                }
            }

            let h = Rect::from_center_size(corner, Vec2::splat(7.0));
            ui.painter().rect_filled(
                h,
                CornerRadius::same(1),
                if h_resp.hovered() || h_resp.dragged() {
                    paper.callout_accent
                } else {
                    paper.page_bg
                },
            );
            ui.painter().rect_stroke(
                h,
                CornerRadius::same(1),
                Stroke::new(1.5, paper.callout_accent),
                StrokeKind::Inside,
            );
        }

        // Apply active corner resize drag smoothly.
        if let Some(drag) = *dragging_resize {
            if drag.block_idx == block_idx {
                *widget_interacted = true;
                handle_interacted = true;
                if hovered_resize_cursor.is_none() {
                    *hovered_resize_cursor = Some(drag.cursor_icon);
                }
                if ui.input(|i| i.pointer.primary_down()) {
                    if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                        let dx = ptr.x - drag.start_pointer_x;
                        let signed_dx = if drag.right_edge { dx } else { -dx };
                        let align_mult = if img.align == TextAlign::Center {
                            2.0
                        } else {
                            1.0
                        };
                        let new_frac = (drag.start_width_fraction
                            + (signed_dx * align_mult) / content_w.max(1.0))
                        .clamp(0.15, 1.0);
                        if (new_frac - img.width_fraction).abs() > 1e-4 {
                            *out_resize_update = Some((block_idx, new_frac));
                        }
                    }
                } else {
                    *dragging_resize = None;
                }
            }
        }
    } else {
        ui.painter().rect_stroke(
            img_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, paper.table_border),
            StrokeKind::Inside,
        );
    }

    if resp.hovered() && hovered_resize_cursor.is_none() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if let Some(cap_galley) = &il.caption_galley {
        let cap_x = match img.align {
            TextAlign::Left | TextAlign::Justify => block_rect.left(),
            TextAlign::Center => block_rect.center().x,
            TextAlign::Right => block_rect.right(),
        };
        ui.painter().galley(
            pos2(cap_x, img_rect.bottom() + 4.0 * scale),
            Arc::clone(cap_galley),
            paper.ink_secondary,
        );
    }

    !handle_interacted
        && (resp.clicked()
            || (resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())))
}

fn paint_page_break_indicator(
    painter: &Painter,
    block_rect: Rect,
    paper: &PaperPalette,
    scale: f32,
) {
    let cy = block_rect.center().y;
    let label = "PAGE BREAK";
    let font = FontId::proportional((8.5 * scale).max(7.5));
    let label_half_w = 38.0 * scale.max(0.8);
    let cx = block_rect.center().x;

    let stroke = Stroke::new(1.0, paper.rule_color);
    let left_end = (cx - label_half_w).max(block_rect.left());
    let right_start = (cx + label_half_w).min(block_rect.right());
    if left_end > block_rect.left() {
        painter.extend(Shape::dashed_line(
            &[pos2(block_rect.left(), cy), pos2(left_end, cy)],
            stroke,
            5.0,
            4.0,
        ));
    }
    if block_rect.right() > right_start {
        painter.extend(Shape::dashed_line(
            &[pos2(right_start, cy), pos2(block_rect.right(), cy)],
            stroke,
            5.0,
            4.0,
        ));
    }
    painter.text(pos2(cx, cy), Align2::CENTER_CENTER, label, font, paper.ink_muted);
}

fn show_editor_context_menu(ui: &mut Ui, has_selection: bool) -> Option<EditorContextAction> {
    let mut chosen = None;
    let menu_item = |ui: &mut Ui, label: &str, shortcut: &str, enabled: bool| -> bool {
        let mut btn = egui::Button::new(label);
        if !shortcut.is_empty() {
            btn = btn.shortcut_text(shortcut);
        }
        ui.add_enabled(enabled, btn).clicked()
    };

    if menu_item(ui, "Cut", "Ctrl+X", has_selection) {
        chosen = Some(EditorContextAction::Cut);
    }
    if menu_item(ui, "Copy", "Ctrl+C", has_selection) {
        chosen = Some(EditorContextAction::Copy);
    }
    if menu_item(ui, "Paste", "Ctrl+V", true) {
        chosen = Some(EditorContextAction::Paste);
    }
    if menu_item(ui, "Select All", "Ctrl+A", true) {
        chosen = Some(EditorContextAction::SelectAll);
    }
    ui.separator();
    if menu_item(ui, "Bold", "Ctrl+B", true) {
        chosen = Some(EditorContextAction::Bold);
    }
    if menu_item(ui, "Italic", "Ctrl+I", true) {
        chosen = Some(EditorContextAction::Italic);
    }
    if menu_item(ui, "Underline", "Ctrl+U", true) {
        chosen = Some(EditorContextAction::Underline);
    }
    if menu_item(ui, "Clear Formatting", "", true) {
        chosen = Some(EditorContextAction::ClearFormatting);
    }
    ui.separator();
    if menu_item(ui, "Insert Link…", "Ctrl+K", true) {
        chosen = Some(EditorContextAction::InsertLink);
    }
    if menu_item(ui, "Add Comment…", "", true) {
        chosen = Some(EditorContextAction::AddComment);
    }
    chosen
}
