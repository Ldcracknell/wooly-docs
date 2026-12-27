//! Pure-Rust PDF 1.4 generator with Standard 14 Type1 fonts, word wrapping,
//! multi-page pagination, tables, callouts, code blocks, checklists, embedded images,
//! and headers/footers.

use std::collections::HashMap;
use std::fmt::Write as FmtWrite;
use std::io::Write as IoWrite;
use std::path::Path;

use anyhow::Result;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::atomic_write;
use crate::document::{
    Block, BlockStyle, Document, ImageBlock, ListKind, ParagraphBlock, Rgba, TableBlock, TextAlign,
};

/// Atomically save a [`Document`] as a PDF 1.4 file.
#[allow(dead_code)]
pub fn save_pdf(doc: &Document, path: &Path) -> Result<()> {
    let bytes = to_pdf_bytes(doc)?;
    atomic_write(path, &bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FontFamily {
    Helvetica,
    Times,
    Courier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PdfFont {
    family: FontFamily,
    bold: bool,
    italic: bool,
}

impl PdfFont {
    /// Resource name (`/F1` .. `/F12`).
    fn resource_name(self) -> &'static str {
        match (self.family, self.bold, self.italic) {
            (FontFamily::Helvetica, false, false) => "F1",
            (FontFamily::Helvetica, true, false) => "F2",
            (FontFamily::Helvetica, false, true) => "F3",
            (FontFamily::Helvetica, true, true) => "F4",
            (FontFamily::Times, false, false) => "F5",
            (FontFamily::Times, true, false) => "F6",
            (FontFamily::Times, false, true) => "F7",
            (FontFamily::Times, true, true) => "F8",
            (FontFamily::Courier, false, false) => "F9",
            (FontFamily::Courier, true, false) => "F10",
            (FontFamily::Courier, false, true) => "F11",
            (FontFamily::Courier, true, true) => "F12",
        }
    }
}

const STANDARD_FONTS: [(&str, &str); 12] = [
    ("F1", "Helvetica"),
    ("F2", "Helvetica-Bold"),
    ("F3", "Helvetica-Oblique"),
    ("F4", "Helvetica-BoldOblique"),
    ("F5", "Times-Roman"),
    ("F6", "Times-Bold"),
    ("F7", "Times-Italic"),
    ("F8", "Times-BoldItalic"),
    ("F9", "Courier"),
    ("F10", "Courier-Bold"),
    ("F11", "Courier-Oblique"),
    ("F12", "Courier-BoldOblique"),
];

struct PdfImageXObj {
    res_name: String,
    width: u32,
    height: u32,
    compressed_rgb: Vec<u8>,
}

#[derive(Clone)]
struct StyledAtom {
    text: String,
    font: PdfFont,
    size: f32,
    color: [f32; 3],
    highlight: Option<[f32; 3]>,
    underline: bool,
    strikethrough: bool,
    y_shift: f32,
    is_space: bool,
}

struct WrappedLine {
    atoms: Vec<StyledAtom>,
    width: f32,
    max_font_size: f32,
    hard_break: bool,
}

struct PdfBuilder<'a> {
    doc: &'a Document,
    page_w: f32,
    page_h: f32,
    margin_top: f32,
    margin_bottom: f32,
    margin_left: f32,
    content_w: f32,
    pages: Vec<String>,
    cursor_y: f32,
    images: Vec<PdfImageXObj>,
    image_map: HashMap<String, usize>,
}

impl<'a> PdfBuilder<'a> {
    fn new(doc: &'a Document) -> Self {
        let (page_w, page_h) = doc.page_setup.page_dimensions_pt();
        let margin_top = doc.page_setup.margin_top.clamp(24.0, page_h * 0.35);
        let margin_bottom = doc.page_setup.margin_bottom.clamp(24.0, page_h * 0.35);
        let margin_left = doc.page_setup.margin_left.clamp(24.0, page_w * 0.35);
        let margin_right = doc.page_setup.margin_right.clamp(24.0, page_w * 0.35);
        let content_w = (page_w - margin_left - margin_right).max(120.0);

        Self {
            doc,
            page_w,
            page_h,
            margin_top,
            margin_bottom,
            margin_left,
            content_w,
            pages: vec![String::new()],
            cursor_y: page_h - margin_top,
            images: Vec::new(),
            image_map: HashMap::new(),
        }
    }

    fn current_stream(&mut self) -> &mut String {
        self.pages.last_mut().expect("at least one page")
    }

    fn new_page(&mut self) {
        self.pages.push(String::new());
        self.cursor_y = self.page_h - self.margin_top;
    }

    fn at_top_of_page(&self) -> bool {
        (self.cursor_y - (self.page_h - self.margin_top)).abs() < 0.5
    }

    fn ensure_space(&mut self, needed: f32) {
        if self.cursor_y - needed < self.margin_bottom && !self.at_top_of_page() {
            self.new_page();
        }
    }

    fn get_or_register_image(&mut self, image_id: &str) -> Option<usize> {
        if let Some(&idx) = self.image_map.get(image_id) {
            return Some(idx);
        }
        let asset = self.doc.images.get(image_id)?;
        let decoded = image::load_from_memory(&asset.bytes).ok()?;
        let rgb = decoded.to_rgb8();
        let (w, h) = rgb.dimensions();
        if w == 0 || h == 0 {
            return None;
        }
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(rgb.as_raw()).ok()?;
        let compressed = encoder.finish().ok()?;
        let idx = self.images.len();
        let res_name = format!("Im{}", idx + 1);
        self.images.push(PdfImageXObj {
            res_name,
            width: w,
            height: h,
            compressed_rgb: compressed,
        });
        self.image_map.insert(image_id.to_string(), idx);
        Some(idx)
    }

    fn render_document(&mut self) {
        for idx in 0..self.doc.blocks.len() {
            match &self.doc.blocks[idx] {
                Block::Paragraph(p) => self.render_paragraph(idx, p),
                Block::Table(t) => self.render_table(t),
                Block::Image(img) => self.render_image(img),
                Block::HorizontalRule => self.render_hr(),
                Block::PageBreak => self.new_page(),
            }
        }
        self.render_headers_and_footers();
    }

    fn render_paragraph(&mut self, block_idx: usize, p: &ParagraphBlock) {
        if !self.at_top_of_page() && p.space_before > 0.0 {
            self.cursor_y -= p.space_before;
            if self.cursor_y < self.margin_bottom {
                self.new_page();
            }
        }

        if p.style == BlockStyle::CodeBlock {
            self.render_code_block(p);
            self.cursor_y -= p.space_after;
            return;
        }

        let indent_pt = (p.indent as f32) * 18.0;
        let list_gutter = if p.list != ListKind::None { 18.0 } else { 0.0 };
        let (box_pad_x, box_pad_y, is_quote, is_callout) = match p.style {
            BlockStyle::Quote => (12.0, 2.0, true, false),
            BlockStyle::Callout => (12.0, 8.0, false, true),
            _ => (0.0, 0.0, false, false),
        };

        let text_x = self.margin_left + indent_pt + list_gutter + box_pad_x;
        let max_w = (self.content_w - indent_pt - list_gutter - box_pad_x * 2.0).max(60.0);

        let atoms = self.build_paragraph_atoms(p);
        let lines = wrap_atoms(&atoms, max_w);
        let line_spacing = p.line_spacing.clamp(1.0, 3.0);

        // Compute total height if box decoration (Quote/Callout) fits on one page
        let line_heights: Vec<f32> = lines
            .iter()
            .map(|l| l.max_font_size * line_spacing)
            .collect();
        let total_h: f32 = line_heights.iter().sum::<f32>() + box_pad_y * 2.0;

        if (is_quote || is_callout) && total_h <= (self.page_h - self.margin_top - self.margin_bottom) {
            self.ensure_space(total_h);
        } else if let Some(&first_h) = line_heights.first() {
            self.ensure_space(first_h + box_pad_y);
        }

        let mut chunk_start_y = self.cursor_y;
        let mut chunk_top_page = self.pages.len() - 1;
        if is_callout {
            // If entire callout fits on current page, draw shaded box up front so text sits on top.
            if self.cursor_y - total_h >= self.margin_bottom {
                let box_x = self.margin_left + indent_pt;
                let box_w = (self.content_w - indent_pt).max(60.0);
                let box_y = self.cursor_y - total_h;
                let s = self.current_stream();
                let _ = writeln!(
                    s,
                    "q 0.94 0.96 1.00 rg {box_x:.2} {box_y:.2} {box_w:.2} {total_h:.2} re f \
                     0.23 0.51 0.96 rg {box_x:.2} {box_y:.2} 3.00 {total_h:.2} re f Q"
                );
            }
            self.cursor_y -= box_pad_y;
        } else if is_quote {
            self.cursor_y -= box_pad_y;
        }

        let line_count = lines.len();
        for (li, line) in lines.iter().enumerate() {
            let lh = line_heights[li];
            if self.cursor_y - lh < self.margin_bottom && !self.at_top_of_page() {
                // Close quote bar on previous page before breaking
                if is_quote && chunk_top_page == self.pages.len() - 1 {
                    let bar_x = self.margin_left + indent_pt;
                    let bar_h = (chunk_start_y - self.cursor_y).max(lh);
                    let bar_y = self.cursor_y;
                    let s = self.current_stream();
                    let _ = writeln!(
                        s,
                        "q 0.39 0.40 0.95 rg {bar_x:.2} {bar_y:.2} 2.80 {bar_h:.2} re f Q"
                    );
                }
                self.new_page();
                chunk_start_y = self.cursor_y;
                chunk_top_page = self.pages.len() - 1;
            }

            let baseline_y = self.cursor_y - line.max_font_size * 0.85;

            // Draw list marker on the first wrapped line
            if li == 0 && p.list != ListKind::None {
                let marker_x = self.margin_left + indent_pt + 2.0;
                self.draw_list_marker(block_idx, p.list, marker_x, baseline_y, line.max_font_size);
            }

            let is_last = li + 1 == line_count || line.hard_break;
            self.draw_wrapped_line(line, text_x, max_w, baseline_y, p.align, is_last);
            self.cursor_y -= lh;
        }

        if is_quote {
            self.cursor_y -= box_pad_y;
            let bar_x = self.margin_left + indent_pt;
            let bar_h = (chunk_start_y - self.cursor_y).max(12.0);
            let bar_y = self.cursor_y;
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "q 0.39 0.40 0.95 rg {bar_x:.2} {bar_y:.2} 2.80 {bar_h:.2} re f Q"
            );
        } else if is_callout {
            self.cursor_y -= box_pad_y;
        }

        self.cursor_y -= p.space_after;
    }

    fn render_code_block(&mut self, p: &ParagraphBlock) {
        let font = PdfFont {
            family: FontFamily::Courier,
            bold: false,
            italic: false,
        };
        let font_size = 9.5f32;
        let line_h = font_size * 1.42;
        let pad_x = 10.0f32;
        let pad_y = 8.0f32;
        let indent_pt = (p.indent as f32) * 18.0;
        let box_x = self.margin_left + indent_pt;
        let box_w = (self.content_w - indent_pt).max(80.0);
        let usable_w = (box_w - pad_x * 2.0).max(40.0);
        let char_w = font_size * 0.6;
        let max_chars = ((usable_w / char_w).floor() as usize).max(10);

        let raw = p.plain_text();
        let mut wrapped_lines: Vec<String> = Vec::new();
        for raw_line in raw.split('\n') {
            let expanded = raw_line.replace('\t', "    ");
            if expanded.is_empty() {
                wrapped_lines.push(String::new());
                continue;
            }
            let chars: Vec<char> = expanded.chars().collect();
            for chunk in chars.chunks(max_chars) {
                wrapped_lines.push(chunk.iter().collect());
            }
        }
        if wrapped_lines.is_empty() {
            wrapped_lines.push(String::new());
        }

        let lang_h = if p.code_language.trim().is_empty() {
            0.0
        } else {
            13.0
        };
        let total_h = wrapped_lines.len() as f32 * line_h + pad_y * 2.0 + lang_h;
        let max_page_h = self.page_h - self.margin_top - self.margin_bottom;

        if total_h <= max_page_h {
            self.ensure_space(total_h);
            let box_y = self.cursor_y - total_h;
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "q 0.95 0.96 0.97 rg 0.85 0.87 0.90 RG 0.6 w {box_x:.2} {box_y:.2} {box_w:.2} {total_h:.2} re B Q"
            );
        }

        self.cursor_y -= pad_y;
        if !p.code_language.trim().is_empty() {
            let lang_font = PdfFont {
                family: FontFamily::Helvetica,
                bold: true,
                italic: false,
            };
            let label = p.code_language.trim().to_ascii_uppercase();
            let y = self.cursor_y - 8.0;
            let x = box_x + pad_x;
            let encoded = encode_pdf_string(&label);
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "BT /{} 7.5 Tf 0.45 0.48 0.54 rg {x:.2} {y:.2} Td {encoded} Tj ET",
                lang_font.resource_name()
            );
            self.cursor_y -= lang_h;
        }

        for line in &wrapped_lines {
            if self.cursor_y - line_h < self.margin_bottom && !self.at_top_of_page() {
                self.new_page();
            }
            let baseline_y = self.cursor_y - font_size * 0.85;
            if !line.is_empty() {
                let encoded = encode_pdf_string(line);
                let x = box_x + pad_x;
                let s = self.current_stream();
                let _ = writeln!(
                    s,
                    "BT /{} {font_size:.2} Tf 0.14 0.16 0.20 rg {x:.2} {baseline_y:.2} Td {encoded} Tj ET",
                    font.resource_name()
                );
            }
            self.cursor_y -= line_h;
        }
        self.cursor_y -= pad_y;
    }

    fn draw_list_marker(
        &mut self,
        block_idx: usize,
        list: ListKind,
        x: f32,
        baseline_y: f32,
        font_size: f32,
    ) {
        let font = PdfFont {
            family: self.default_family(),
            bold: false,
            italic: false,
        };
        match list {
            ListKind::None => {}
            ListKind::Bullet => {
                let cy = baseline_y + font_size * 0.32;
                let r = (font_size * 0.16).clamp(1.6, 2.8);
                let cx = x + 5.0;
                // Filled small square/dot marker
                let s = self.current_stream();
                let _ = writeln!(
                    s,
                    "q 0.15 0.15 0.18 rg {:.2} {:.2} {:.2} {:.2} re f Q",
                    cx - r,
                    cy - r,
                    r * 2.0,
                    r * 2.0
                );
            }
            ListKind::Numbered => {
                let num = self.doc.numbered_list_index(block_idx);
                let label = format!("{num}.");
                let encoded = encode_pdf_string(&label);
                let s = self.current_stream();
                let _ = writeln!(
                    s,
                    "BT /{} {font_size:.2} Tf 0.15 0.15 0.18 rg {x:.2} {baseline_y:.2} Td {encoded} Tj ET",
                    font.resource_name()
                );
            }
            ListKind::Checklist { checked } => {
                let box_sz = (font_size * 0.72).clamp(7.0, 11.0);
                let bx = x + 1.0;
                let by = baseline_y + (font_size * 0.05);
                let s = self.current_stream();
                if checked {
                    let _ = writeln!(
                        s,
                        "q 0.23 0.51 0.96 rg {bx:.2} {by:.2} {box_sz:.2} {box_sz:.2} re f \
                         1 1 1 RG 1.3 w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S Q",
                        bx + box_sz * 0.22,
                        by + box_sz * 0.48,
                        bx + box_sz * 0.44,
                        by + box_sz * 0.24,
                        bx + box_sz * 0.80,
                        by + box_sz * 0.76
                    );
                } else {
                    let _ = writeln!(
                        s,
                        "q 0.40 0.44 0.50 RG 0.9 w {bx:.2} {by:.2} {box_sz:.2} {box_sz:.2} re S Q"
                    );
                }
            }
        }
    }

    fn draw_wrapped_line(
        &mut self,
        line: &WrappedLine,
        x_start: f32,
        max_w: f32,
        baseline_y: f32,
        align: TextAlign,
        is_last_line: bool,
    ) {
        if line.atoms.is_empty() {
            return;
        }
        let extra = (max_w - line.width).max(0.0);
        let space_count = line.atoms.iter().filter(|a| a.is_space).count();
        let (mut cur_x, justify_add) = match align {
            TextAlign::Left => (x_start, 0.0),
            TextAlign::Center => (x_start + extra * 0.5, 0.0),
            TextAlign::Right => (x_start + extra, 0.0),
            TextAlign::Justify => {
                if !is_last_line && space_count > 0 && extra < max_w * 0.35 {
                    (x_start, extra / space_count as f32)
                } else {
                    (x_start, 0.0)
                }
            }
        };

        let s = self.current_stream();
        for atom in &line.atoms {
            let w = measure_text(&atom.text, atom.font, atom.size);
            let advance = if atom.is_space { w + justify_add } else { w };
            let y = baseline_y + atom.y_shift;

            if let Some(bg) = atom.highlight {
                let rect_y = y - atom.size * 0.22;
                let rect_h = atom.size * 1.15;
                let _ = writeln!(
                    s,
                    "q {:.3} {:.3} {:.3} rg {cur_x:.2} {rect_y:.2} {advance:.2} {rect_h:.2} re f Q",
                    bg[0], bg[1], bg[2]
                );
            }

            if !atom.text.is_empty() {
                let encoded = encode_pdf_string(&atom.text);
                let _ = writeln!(
                    s,
                    "BT /{} {:.2} Tf {:.3} {:.3} {:.3} rg {cur_x:.2} {y:.2} Td {encoded} Tj ET",
                    atom.font.resource_name(),
                    atom.size,
                    atom.color[0],
                    atom.color[1],
                    atom.color[2],
                );
            }

            if atom.underline {
                let uy = y - atom.size * 0.14;
                let lw = (atom.size * 0.06).clamp(0.5, 1.5);
                let _ = writeln!(
                    s,
                    "q {:.3} {:.3} {:.3} RG {lw:.2} w {cur_x:.2} {uy:.2} m {:.2} {uy:.2} l S Q",
                    atom.color[0],
                    atom.color[1],
                    atom.color[2],
                    cur_x + advance
                );
            }

            if atom.strikethrough {
                let sy = y + atom.size * 0.30;
                let lw = (atom.size * 0.06).clamp(0.5, 1.5);
                let _ = writeln!(
                    s,
                    "q {:.3} {:.3} {:.3} RG {lw:.2} w {cur_x:.2} {sy:.2} m {:.2} {sy:.2} l S Q",
                    atom.color[0],
                    atom.color[1],
                    atom.color[2],
                    cur_x + advance
                );
            }

            cur_x += advance;
        }
    }

    fn render_hr(&mut self) {
        self.ensure_space(16.0);
        self.cursor_y -= 8.0;
        let x1 = self.margin_left;
        let x2 = self.margin_left + self.content_w;
        let y = self.cursor_y;
        let s = self.current_stream();
        let _ = writeln!(s, "q 0.78 0.80 0.84 RG 0.8 w {x1:.2} {y:.2} m {x2:.2} {y:.2} l S Q");
        self.cursor_y -= 10.0;
    }

    fn render_table(&mut self, t: &TableBlock) {
        let cols = t.num_cols();
        if cols == 0 || t.rows.is_empty() {
            return;
        }

        let weight_sum: f32 = (0..cols)
            .map(|ci| t.col_weights.get(ci).copied().unwrap_or(1.0).max(0.1))
            .sum();
        let col_widths: Vec<f32> = (0..cols)
            .map(|ci| {
                let wt = t.col_weights.get(ci).copied().unwrap_or(1.0).max(0.1);
                (wt / weight_sum) * self.content_w
            })
            .collect();

        let pad_x = 6.0f32;
        let pad_y = 5.0f32;
        let cell_font_size = 10.0f32;
        let cell_line_h = cell_font_size * 1.32;

        if !self.at_top_of_page() {
            self.cursor_y -= 4.0;
        }

        let draw_row = |builder: &mut Self, ri: usize, is_header: bool| {
            let row = &t.rows[ri];
            let mut wrapped_cells: Vec<Vec<String>> = Vec::with_capacity(cols);
            let mut max_lines = 1usize;

            for (ci, &col_w) in col_widths.iter().enumerate().take(cols) {
                let cell = row.get(ci);
                let text = cell.map(|c| c.text.as_str()).unwrap_or("");
                let bold = is_header || cell.is_some_and(|c| c.bold);
                let font = PdfFont {
                    family: builder.default_family(),
                    bold,
                    italic: false,
                };
                let usable = (col_w - pad_x * 2.0).max(20.0);
                let lines = wrap_plain_text(text, font, cell_font_size, usable);
                max_lines = max_lines.max(lines.len().max(1));
                wrapped_cells.push(lines);
            }

            let row_h = max_lines as f32 * cell_line_h + pad_y * 2.0;
            let row_bottom = builder.cursor_y - row_h;
            let mut x = builder.margin_left;

            for (ci, &cw) in col_widths.iter().enumerate().take(cols) {
                let cell = row.get(ci);
                let bg = cell.and_then(|c| c.bg_color).map(rgba_to_rgb_f32).or({
                    if is_header {
                        Some([0.94, 0.95, 0.97])
                    } else {
                        None
                    }
                });

                let s = builder.current_stream();
                if let Some(fill) = bg {
                    let _ = writeln!(
                        s,
                        "q {:.3} {:.3} {:.3} rg {x:.2} {row_bottom:.2} {cw:.2} {row_h:.2} re f Q",
                        fill[0], fill[1], fill[2]
                    );
                }
                let _ = writeln!(
                    s,
                    "q 0.78 0.80 0.84 RG 0.5 w {x:.2} {row_bottom:.2} {cw:.2} {row_h:.2} re S Q"
                );

                let bold = is_header || cell.is_some_and(|c| c.bold);
                let align = cell.map(|c| c.align).unwrap_or(TextAlign::Left);
                let font = PdfFont {
                    family: builder.default_family(),
                    bold,
                    italic: false,
                };
                let usable = (cw - pad_x * 2.0).max(20.0);

                for (li, line_txt) in wrapped_cells[ci].iter().enumerate() {
                    if line_txt.is_empty() {
                        continue;
                    }
                    let lw = measure_text(line_txt, font, cell_font_size);
                    let tx = match align {
                        TextAlign::Left | TextAlign::Justify => x + pad_x,
                        TextAlign::Center => x + pad_x + (usable - lw).max(0.0) * 0.5,
                        TextAlign::Right => x + pad_x + (usable - lw).max(0.0),
                    };
                    let ty = builder.cursor_y - pad_y - cell_font_size * 0.85 - li as f32 * cell_line_h;
                    let encoded = encode_pdf_string(line_txt);
                    let s = builder.current_stream();
                    let _ = writeln!(
                        s,
                        "BT /{} {cell_font_size:.2} Tf 0.12 0.12 0.14 rg {tx:.2} {ty:.2} Td {encoded} Tj ET",
                        font.resource_name()
                    );
                }

                x += cw;
            }

            builder.cursor_y -= row_h;
        };

        for ri in 0..t.rows.len() {
            let is_header = t.header_row && ri == 0;
            // Estimate row height for page break check
            let est_h = cell_line_h * 2.0 + pad_y * 2.0;
            if self.cursor_y - est_h < self.margin_bottom && !self.at_top_of_page() {
                self.new_page();
                if t.header_row && ri > 0 {
                    draw_row(self, 0, true);
                }
            }
            draw_row(self, ri, is_header);
        }

        self.cursor_y -= 8.0;
    }

    fn render_image(&mut self, img: &ImageBlock) {
        let target_w = self.content_w * img.width_fraction.clamp(0.1, 1.0);
        let max_h = (self.page_h - self.margin_top - self.margin_bottom) * 0.8;

        let caption_h = if img.caption.is_empty() { 0.0 } else { 16.0 };

        if let Some(img_idx) = self.get_or_register_image(&img.image_id) {
            let nat_w = self.images[img_idx].width as f32;
            let nat_h = self.images[img_idx].height as f32;
            let res_name = self.images[img_idx].res_name.clone();
            let mut draw_w = target_w;
            let mut draw_h = target_w * (nat_h / nat_w.max(1.0));
            if draw_h > max_h {
                let scale = max_h / draw_h;
                draw_w *= scale;
                draw_h *= scale;
            }

            self.ensure_space(draw_h + caption_h + 10.0);
            let x = match img.align {
                TextAlign::Left => self.margin_left,
                TextAlign::Center | TextAlign::Justify => {
                    self.margin_left + (self.content_w - draw_w) * 0.5
                }
                TextAlign::Right => self.margin_left + self.content_w - draw_w,
            };
            let y = self.cursor_y - draw_h;
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "q {draw_w:.2} 0 0 {draw_h:.2} {x:.2} {y:.2} cm /{res_name} Do Q"
            );
            self.cursor_y -= draw_h + 4.0;
        } else {
            // Clean placeholder box when image binary is missing or external
            let draw_h = 64.0f32;
            self.ensure_space(draw_h + caption_h + 10.0);
            let x = self.margin_left + (self.content_w - target_w) * 0.5;
            let y = self.cursor_y - draw_h;
            let label = format!("[Image: {}]", img.image_id);
            let encoded = encode_pdf_string(&label);
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "q 0.96 0.96 0.97 rg 0.80 0.82 0.85 RG 0.6 w {x:.2} {y:.2} {target_w:.2} {draw_h:.2} re B Q"
            );
            let _ = writeln!(
                s,
                "BT /F3 9.5 Tf 0.45 0.48 0.52 rg {:.2} {:.2} Td {encoded} Tj ET",
                x + 10.0,
                y + draw_h * 0.45
            );
            self.cursor_y -= draw_h + 4.0;
        }

        if !img.caption.is_empty() {
            let font = PdfFont {
                family: self.default_family(),
                bold: false,
                italic: true,
            };
            let sz = 9.5f32;
            let w = measure_text(&img.caption, font, sz);
            let tx = match img.align {
                TextAlign::Left => self.margin_left,
                TextAlign::Center | TextAlign::Justify => {
                    self.margin_left + (self.content_w - w).max(0.0) * 0.5
                }
                TextAlign::Right => self.margin_left + (self.content_w - w).max(0.0),
            };
            let ty = self.cursor_y - sz;
            let encoded = encode_pdf_string(&img.caption);
            let s = self.current_stream();
            let _ = writeln!(
                s,
                "BT /{} {sz:.2} Tf 0.42 0.44 0.49 rg {tx:.2} {ty:.2} Td {encoded} Tj ET",
                font.resource_name()
            );
            self.cursor_y -= caption_h;
        }
        self.cursor_y -= 6.0;
    }

    fn render_headers_and_footers(&mut self) {
        let total = self.pages.len();
        let ps = &self.doc.page_setup;
        let font = PdfFont {
            family: self.default_family(),
            bold: false,
            italic: false,
        };
        let sz = 8.5f32;

        for (pi, stream) in self.pages.iter_mut().enumerate() {
            let page_num = pi + 1;

            if ps.show_header && !ps.header_text.trim().is_empty() {
                let y = self.page_h - (self.margin_top * 0.55).max(18.0);
                let encoded = encode_pdf_string(ps.header_text.trim());
                let _ = writeln!(
                    stream,
                    "BT /{} {sz:.2} Tf 0.46 0.48 0.52 rg {:.2} {y:.2} Td {encoded} Tj ET",
                    font.resource_name(),
                    self.margin_left
                );
            }

            if ps.show_footer || ps.show_page_numbers {
                let y = (self.margin_bottom * 0.45).max(18.0);
                let has_footer_text = ps.show_footer && !ps.footer_text.trim().is_empty();

                if has_footer_text {
                    let encoded = encode_pdf_string(ps.footer_text.trim());
                    let _ = writeln!(
                        stream,
                        "BT /{} {sz:.2} Tf 0.46 0.48 0.52 rg {:.2} {y:.2} Td {encoded} Tj ET",
                        font.resource_name(),
                        self.margin_left
                    );
                }

                if ps.show_page_numbers {
                    let num_label = format!("Page {page_num} of {total}");
                    let w = measure_text(&num_label, font, sz);
                    let x = if has_footer_text {
                        self.margin_left + self.content_w - w
                    } else {
                        self.margin_left + (self.content_w - w) * 0.5
                    };
                    let encoded = encode_pdf_string(&num_label);
                    let _ = writeln!(
                        stream,
                        "BT /{} {sz:.2} Tf 0.46 0.48 0.52 rg {x:.2} {y:.2} Td {encoded} Tj ET",
                        font.resource_name()
                    );
                }
            }
        }
    }

    fn default_family(&self) -> FontFamily {
        classify_font_family(&self.doc.page_setup.default_font)
    }

    fn build_paragraph_atoms(&self, p: &ParagraphBlock) -> Vec<StyledAtom> {
        let base_size = if p.style == BlockStyle::Normal {
            self.doc.page_setup.default_font_size
        } else {
            p.style.default_font_size()
        };
        let default_color = match p.style {
            BlockStyle::Subtitle | BlockStyle::Quote => [0.34, 0.36, 0.40],
            _ => [0.10, 0.10, 0.12],
        };

        let mut atoms = Vec::new();
        for run in &p.runs {
            let fmt = &run.format;
            let family = if fmt.code {
                FontFamily::Courier
            } else if let Some(ff) = &fmt.font_family {
                classify_font_family(ff)
            } else {
                self.default_family()
            };
            let bold = fmt.bold || p.style.default_bold();
            let italic = fmt.italic || p.style.default_italic();
            let mut size = fmt.font_size.unwrap_or(base_size).clamp(5.0, 96.0);
            let mut y_shift = 0.0f32;
            if fmt.superscript {
                y_shift = size * 0.35;
                size *= 0.68;
            } else if fmt.subscript {
                y_shift = -size * 0.22;
                size *= 0.68;
            }

            let color = if let Some(c) = fmt.color {
                rgba_to_rgb_f32(c)
            } else if fmt.link.is_some() {
                [0.14, 0.39, 0.92]
            } else {
                default_color
            };
            let highlight = fmt.highlight.map(rgba_to_rgb_f32).or({
                if fmt.code {
                    Some([0.94, 0.95, 0.96])
                } else {
                    None
                }
            });
            let font = PdfFont {
                family,
                bold,
                italic,
            };

            // Tokenize into words, spaces, and explicit newlines so word wrapping is exact.
            let mut cur = String::new();
            let mut cur_space = false;
            for ch in run.text.chars() {
                if ch == '\n' {
                    if !cur.is_empty() {
                        atoms.push(StyledAtom {
                            text: std::mem::take(&mut cur),
                            font,
                            size,
                            color,
                            highlight,
                            underline: fmt.underline || fmt.link.is_some(),
                            strikethrough: fmt.strikethrough,
                            y_shift,
                            is_space: cur_space,
                        });
                    }
                    atoms.push(StyledAtom {
                        text: "\n".to_string(),
                        font,
                        size,
                        color,
                        highlight: None,
                        underline: false,
                        strikethrough: false,
                        y_shift: 0.0,
                        is_space: false,
                    });
                    continue;
                }
                let is_ws = ch == ' ' || ch == '\t';
                let piece = if ch == '\t' { "    " } else { "" };
                if !cur.is_empty() && cur_space != is_ws {
                    atoms.push(StyledAtom {
                        text: std::mem::take(&mut cur),
                        font,
                        size,
                        color,
                        highlight,
                        underline: fmt.underline || fmt.link.is_some(),
                        strikethrough: fmt.strikethrough,
                        y_shift,
                        is_space: cur_space,
                    });
                }
                cur_space = is_ws;
                if ch == '\t' {
                    cur.push_str(piece);
                } else {
                    cur.push(ch);
                }
            }
            if !cur.is_empty() {
                atoms.push(StyledAtom {
                    text: cur,
                    font,
                    size,
                    color,
                    highlight,
                    underline: fmt.underline || fmt.link.is_some(),
                    strikethrough: fmt.strikethrough,
                    y_shift,
                    is_space: cur_space,
                });
            }
        }

        if atoms.is_empty() {
            atoms.push(StyledAtom {
                text: String::new(),
                font: PdfFont {
                    family: self.default_family(),
                    bold: p.style.default_bold(),
                    italic: p.style.default_italic(),
                },
                size: base_size,
                color: default_color,
                highlight: None,
                underline: false,
                strikethrough: false,
                y_shift: 0.0,
                is_space: false,
            });
        }
        atoms
    }

    fn finish_pdf(self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::with_capacity(8192);
        // PDF 1.4 header with binary comment line per PDF spec
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        // Object numbering:
        // 1: Catalog
        // 2: Pages
        // 3..=14: 12 Standard Type1 fonts
        // 15..15+img_count: Image XObjects
        // Next: pairs of (Content stream obj, Page obj) per page
        let font_start_obj = 3usize;
        let img_start_obj = font_start_obj + STANDARD_FONTS.len();
        let page_objs_start = img_start_obj + self.images.len();

        let page_obj_ids: Vec<usize> = (0..self.pages.len())
            .map(|i| page_objs_start + i * 2 + 1)
            .collect();
        let total_objs = page_objs_start + self.pages.len() * 2 - 1;

        let mut offsets: Vec<usize> = vec![0; total_objs + 1];

        let write_obj = |out: &mut Vec<u8>, offsets: &mut [usize], id: usize, body: &[u8]| {
            offsets[id] = out.len();
            let _ = writeln!(out, "{id} 0 obj");
            out.extend_from_slice(body);
            if !body.ends_with(b"\n") {
                out.push(b'\n');
            }
            out.extend_from_slice(b"endobj\n");
        };

        // 1: Catalog
        write_obj(
            &mut out,
            &mut offsets,
            1,
            b"<< /Type /Catalog /Pages 2 0 R >>",
        );

        // 2: Pages
        let kids: String = page_obj_ids
            .iter()
            .map(|id| format!("{id} 0 R"))
            .collect::<Vec<_>>()
            .join(" ");
        let pages_dict = format!(
            "<< /Type /Pages /Kids [ {kids} ] /Count {} >>",
            self.pages.len()
        );
        write_obj(&mut out, &mut offsets, 2, pages_dict.as_bytes());

        // 3..=14: Standard 14 Type1 Fonts with WinAnsiEncoding
        for (i, &(_, base_font)) in STANDARD_FONTS.iter().enumerate() {
            let id = font_start_obj + i;
            let dict = format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>"
            );
            write_obj(&mut out, &mut offsets, id, dict.as_bytes());
        }

        // Image XObjects
        for (i, img) in self.images.iter().enumerate() {
            let id = img_start_obj + i;
            let mut body = Vec::with_capacity(img.compressed_rgb.len() + 160);
            let _ = write!(
                body,
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                img.width,
                img.height,
                img.compressed_rgb.len()
            );
            body.extend_from_slice(&img.compressed_rgb);
            body.extend_from_slice(b"\nendstream");
            write_obj(&mut out, &mut offsets, id, &body);
        }

        // Shared Resources dictionary string
        let mut font_res = String::from("<< ");
        for (i, &(res_name, _)) in STANDARD_FONTS.iter().enumerate() {
            let _ = write!(font_res, "/{res_name} {} 0 R ", font_start_obj + i);
        }
        font_res.push_str(">>");

        let xobj_res = if self.images.is_empty() {
            String::new()
        } else {
            let mut s = String::from(" /XObject << ");
            for (i, img) in self.images.iter().enumerate() {
                let _ = write!(s, "/{} {} 0 R ", img.res_name, img_start_obj + i);
            }
            s.push_str(">>");
            s
        };

        // Page content streams + Page objects
        for (i, content) in self.pages.iter().enumerate() {
            let content_id = page_objs_start + i * 2;
            let page_id = content_id + 1;
            let content_bytes = content.as_bytes();

            let mut stream_body = Vec::with_capacity(content_bytes.len() + 64);
            let _ = write!(
                stream_body,
                "<< /Length {} >>\nstream\n",
                content_bytes.len()
            );
            stream_body.extend_from_slice(content_bytes);
            if !content_bytes.ends_with(b"\n") {
                stream_body.push(b'\n');
            }
            stream_body.extend_from_slice(b"endstream");
            write_obj(&mut out, &mut offsets, content_id, &stream_body);

            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font {font_res}{xobj_res} >> /Contents {content_id} 0 R >>",
                self.page_w, self.page_h
            );
            write_obj(&mut out, &mut offsets, page_id, page_dict.as_bytes());
        }

        // Cross-reference table (exact 20-byte entries per PDF 1.4 spec)
        let xref_offset = out.len();
        let _ = write!(out, "xref\n0 {}\n", total_objs + 1);
        out.extend_from_slice(b"0000000000 65535 f \n");
        for &off in offsets.iter().skip(1) {
            let _ = writeln!(out, "{off:010} 00000 n ");
        }

        // Trailer
        let _ = write!(
            out,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            total_objs + 1
        );

        out
    }
}

/// Generate a valid PDF 1.4 byte vector for a [`Document`].
pub fn to_pdf_bytes(doc: &Document) -> Result<Vec<u8>> {
    let mut builder = PdfBuilder::new(doc);
    builder.render_document();
    Ok(builder.finish_pdf())
}

fn wrap_atoms(atoms: &[StyledAtom], max_w: f32) -> Vec<WrappedLine> {
    let mut lines: Vec<WrappedLine> = Vec::new();
    let mut cur_atoms: Vec<StyledAtom> = Vec::new();
    let mut cur_w = 0.0f32;
    let mut max_fs = atoms.first().map(|a| a.size).unwrap_or(11.5);

    let push_line = |lines: &mut Vec<WrappedLine>,
                     cur_atoms: &mut Vec<StyledAtom>,
                     cur_w: &mut f32,
                     max_fs: f32,
                     hard_break: bool| {
        // Trim trailing spaces on wrapped lines
        while cur_atoms.last().is_some_and(|a| a.is_space) {
            if let Some(removed) = cur_atoms.pop() {
                *cur_w -= measure_text(&removed.text, removed.font, removed.size);
            }
        }
        let line_fs = cur_atoms
            .iter()
            .map(|a| a.size)
            .fold(max_fs, f32::max);
        lines.push(WrappedLine {
            atoms: std::mem::take(cur_atoms),
            width: (*cur_w).max(0.0),
            max_font_size: line_fs,
            hard_break,
        });
        *cur_w = 0.0;
    };

    for atom in atoms {
        if atom.text == "\n" {
            push_line(&mut lines, &mut cur_atoms, &mut cur_w, max_fs, true);
            max_fs = atom.size;
            continue;
        }
        if atom.text.is_empty() {
            continue;
        }

        let w = measure_text(&atom.text, atom.font, atom.size);

        // Skip leading space on a newly wrapped line
        if cur_atoms.is_empty() && atom.is_space {
            continue;
        }

        if !cur_atoms.is_empty() && cur_w + w > max_w {
            push_line(&mut lines, &mut cur_atoms, &mut cur_w, max_fs, false);
            max_fs = atom.size;
            if atom.is_space {
                continue;
            }
        }

        // Break an overly long single word if wider than max_w
        if w > max_w && !atom.is_space {
            let mut piece = String::new();
            let mut piece_w = 0.0f32;
            for ch in atom.text.chars() {
                let cw = char_width_pt(ch, atom.font, atom.size);
                if !piece.is_empty() && cur_w + piece_w + cw > max_w {
                    let mut sub = atom.clone();
                    sub.text = std::mem::take(&mut piece);
                    cur_atoms.push(sub);
                    cur_w += piece_w;
                    push_line(&mut lines, &mut cur_atoms, &mut cur_w, atom.size, false);
                    piece_w = 0.0;
                }
                piece.push(ch);
                piece_w += cw;
            }
            if !piece.is_empty() {
                let mut sub = atom.clone();
                sub.text = piece;
                cur_atoms.push(sub);
                cur_w += piece_w;
                max_fs = max_fs.max(atom.size);
            }
        } else {
            cur_atoms.push(atom.clone());
            cur_w += w;
            max_fs = max_fs.max(atom.size);
        }
    }

    if !cur_atoms.is_empty() || lines.is_empty() {
        push_line(&mut lines, &mut cur_atoms, &mut cur_w, max_fs, true);
    }
    lines
}

fn wrap_plain_text(text: &str, font: PdfFont, size: f32, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut line_w = 0.0f32;
        let space_w = char_width_pt(' ', font, size);

        for word in para.split_whitespace() {
            let ww = measure_text(word, font, size);
            if line.is_empty() {
                if ww <= max_w {
                    line.push_str(word);
                    line_w = ww;
                } else {
                    // Break long word by character
                    for ch in word.chars() {
                        let cw = char_width_pt(ch, font, size);
                        if !line.is_empty() && line_w + cw > max_w {
                            out.push(std::mem::take(&mut line));
                            line_w = 0.0;
                        }
                        line.push(ch);
                        line_w += cw;
                    }
                }
            } else if line_w + space_w + ww <= max_w {
                line.push(' ');
                line.push_str(word);
                line_w += space_w + ww;
            } else {
                out.push(std::mem::take(&mut line));
                line.push_str(word);
                line_w = ww;
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn classify_font_family(name: &str) -> FontFamily {
    let lower = name.to_ascii_lowercase();
    if lower.contains("mono")
        || lower.contains("courier")
        || lower.contains("consolas")
        || lower.contains("code")
        || lower.contains("menlo")
    {
        FontFamily::Courier
    } else if lower.contains("times")
        || lower.contains("serif") && !lower.contains("sans")
        || lower.contains("georgia")
        || lower.contains("garamond")
        || lower.contains("palatino")
        || lower.contains("cambria")
    {
        FontFamily::Times
    } else {
        FontFamily::Helvetica
    }
}

fn rgba_to_rgb_f32(c: Rgba) -> [f32; 3] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

fn measure_text(text: &str, font: PdfFont, size: f32) -> f32 {
    text.chars().map(|ch| char_width_pt(ch, font, size)).sum()
}

/// Approximate Standard 14 glyph advance width in points for accurate word wrapping.
fn char_width_pt(ch: char, font: PdfFont, size: f32) -> f32 {
    if font.family == FontFamily::Courier {
        return size * 0.60;
    }

    // Helvetica / Times approximate AFM widths (in 1/1000 em)
    let base_em = match ch {
        ' ' => 278.0,
        '!' | '|' | '\'' | 'i' | 'l' | 'I' | '.' | ',' | ':' | ';' => 260.0,
        'j' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '/' | '\\' => 330.0,
        '-' | '"' | '`' => 350.0,
        'a' | 'b' | 'c' | 'd' | 'e' | 'g' | 'h' | 'k' | 'n' | 'o' | 'p' | 'q' | 's' | 'u'
        | 'v' | 'x' | 'y' | 'z' | '0'..='9' | '?' | '$' | '#' | '+' | '=' | '<' | '>' => 556.0,
        'w' | 'm' => 800.0,
        'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'K' | 'L' | 'N' | 'O' | 'P' | 'Q'
        | 'R' | 'S' | 'T' | 'U' | 'V' | 'X' | 'Y' | 'Z' | '&' => 680.0,
        'J' => 500.0,
        'M' | 'W' | '@' | '%' | '—' => 880.0,
        '–' | '•' => 500.0,
        '…' => 950.0,
        _ => 560.0,
    };

    let serif_scale = if font.family == FontFamily::Times {
        0.95
    } else {
        1.0
    };
    let bold_scale = if font.bold { 1.05 } else { 1.0 };
    (base_em / 1000.0) * size * serif_scale * bold_scale
}

/// Encode UTF-8 text into a WinAnsi-encoded PDF literal string `(...)`.
fn encode_pdf_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('(');
    for ch in s.chars() {
        let byte = char_to_winansi(ch);
        match byte {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7E => out.push(byte as char),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out.push(')');
    out
}

fn char_to_winansi(ch: char) -> u8 {
    let cp = ch as u32;
    if (0x20..=0x7E).contains(&cp) {
        return cp as u8;
    }
    if (0xA0..=0xFF).contains(&cp) {
        return cp as u8;
    }
    match ch {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '\u{0009}' | '\u{000A}' | '\u{000D}' => b' ',
        _ => b'?',
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{PageOrientation, PageSize, Run, TextFormat};

    #[test]
    fn pdf_generates_valid_header_xref_trailer_and_multipage() {
        let mut doc = Document::new_blank();
        doc.title = "PDF Verification".to_string();
        doc.page_setup.size = PageSize::Letter;
        doc.page_setup.orientation = PageOrientation::Portrait;
        doc.page_setup.show_header = true;
        doc.page_setup.header_text = "Wooly Docs Header".to_string();
        doc.page_setup.show_footer = true;
        doc.page_setup.footer_text = "Draft Copy".to_string();
        doc.page_setup.show_page_numbers = true;

        let mut bullet = ParagraphBlock::new(BlockStyle::Normal, "Bullet point with (parens) and \\slash\\");
        bullet.list = ListKind::Bullet;

        let mut check_done = ParagraphBlock::new(BlockStyle::Normal, "Completed checklist item");
        check_done.list = ListKind::Checklist { checked: true };

        let mut code = ParagraphBlock::new(BlockStyle::CodeBlock, "fn answer() -> u32 {\n    42\n}");
        code.code_language = "rust".to_string();

        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Title, "Executive Brief")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Heading1, "Overview")),
            Block::Paragraph(ParagraphBlock::with_runs(
                BlockStyle::Normal,
                vec![
                    Run::plain("Styled text: "),
                    Run::styled(
                        "Bold Red",
                        TextFormat {
                            bold: true,
                            underline: true,
                            color: Some([200, 20, 20, 255]),
                            highlight: Some([255, 245, 157, 255]),
                            ..Default::default()
                        },
                    ),
                    Run::plain(" and "),
                    Run::styled(
                        "strikethrough",
                        TextFormat {
                            strikethrough: true,
                            italic: true,
                            ..Default::default()
                        },
                    ),
                ],
            )),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Quote, "Design is how it works.")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Callout, "Note: all standard fonts embedded cleanly.")),
            Block::Paragraph(code),
            Block::Paragraph(bullet),
            Block::Paragraph(check_done),
            Block::HorizontalRule,
            Block::Table(TableBlock::new(3, 3, true)),
            Block::PageBreak,
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Heading1, "Page Two")),
            Block::Paragraph(ParagraphBlock::new(
                BlockStyle::Normal,
                "Second page body text after explicit page break.",
            )),
        ];

        let bytes = to_pdf_bytes(&doc).unwrap();
        let text = String::from_utf8_lossy(&bytes);

        // Header & Trailer
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(text.contains("xref\n0 "));
        assert!(text.contains("trailer\n<< /Size "));
        assert!(text.contains("startxref\n"));
        assert!(text.ends_with("%%EOF\n"));

        // Verify 2 pages exist
        assert!(text.contains("/Count 2 >>"));
        assert!(text.contains("Page 1 of 2"));
        assert!(text.contains("Page 2 of 2"));

        // Verify escaped parentheses and standard fonts
        assert!(text.contains("\\(parens\\)"));
        assert!(text.contains("/BaseFont /Helvetica-Bold"));
        assert!(text.contains("/BaseFont /Courier"));

        // Verify startxref byte offset actually points to "xref\n"
        let startxref_pos = text.rfind("startxref\n").unwrap();
        let after = &text[startxref_pos + "startxref\n".len()..];
        let offset_str = after.lines().next().unwrap().trim();
        let xref_off: usize = offset_str.parse().unwrap();
        assert_eq!(&bytes[xref_off..xref_off + 5], b"xref\n");

        // Verify every object offset in xref points to "<id> 0 obj"
        let xref_section = std::str::from_utf8(&bytes[xref_off..]).unwrap();
        let mut lines = xref_section.lines();
        assert_eq!(lines.next().unwrap(), "xref");
        let count_line = lines.next().unwrap();
        let total: usize = count_line.split_whitespace().nth(1).unwrap().parse().unwrap();
        assert_eq!(lines.next().unwrap(), "0000000000 65535 f ");
        for obj_id in 1..total {
            let entry = lines.next().unwrap();
            let off: usize = entry[..10].parse().unwrap();
            let expected_prefix = format!("{obj_id} 0 obj\n");
            assert!(
                bytes[off..].starts_with(expected_prefix.as_bytes()),
                "xref offset {off} for obj {obj_id} did not match"
            );
        }
    }

    #[test]
    fn pdf_embeds_real_png_image_xobject_and_wraps_long_text() {
        let mut doc = Document::new_blank();
        // Create a valid 2x2 PNG in memory
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([40, 120, 220]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();
        let id = doc.add_image_bytes("sample.png".to_string(), png_bytes).unwrap();

        let long_para = "word ".repeat(350);
        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Normal, long_para)),
            Block::Image(ImageBlock {
                image_id: id,
                width_fraction: 0.5,
                align: TextAlign::Center,
                caption: "Blue square".to_string(),
            }),
        ];

        let bytes = to_pdf_bytes(&doc).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(text.contains("/Subtype /Image"));
        assert!(text.contains("/Im1 Do"));
        assert!(text.contains("Blue square"));
    }
}
