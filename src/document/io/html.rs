//! Self-contained HTML5 exporter and resilient HTML importer for Wooly Docs.

use super::{base64_decode, base64_encode};
use crate::document::{
    Block, BlockStyle, Document, ImageBlock, ListKind, PageOrientation, PaperTheme,
    ParagraphBlock, Rgba, Run, TableBlock, TableCell, TextAlign, TextFormat,
};

/// Export a [`Document`] to a self-contained HTML5 document with print-ready CSS.
pub fn to_html(doc: &Document) -> String {
    let ps = &doc.page_setup;
    let (pw, ph) = ps.page_dimensions_pt();
    let page_orient = if ps.orientation == PageOrientation::Landscape {
        " landscape"
    } else {
        ""
    };
    let (paper_bg, ink_color, muted_color, surface_bg, border_color) = match ps.paper_theme {
        PaperTheme::White => ("#ffffff", "#18181b", "#52525b", "#f4f4f5", "#e4e4e7"),
        PaperTheme::Sepia => ("#f8f1e3", "#2b2118", "#6b5b4b", "#efe5d1", "#dfd2bc"),
        PaperTheme::Dark => ("#141414", "#ececef", "#a1a1aa", "#1e1e22", "#2e2e34"),
    };

    let mut out = String::with_capacity(4096);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    out.push_str("  <meta charset=\"utf-8\">\n");
    out.push_str("  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str(&format!("  <title>{}</title>\n", escape_html(&doc.title)));
    out.push_str(&format!(
        r#"  <style>
    @page {{
      size: {pw:.2}pt {ph:.2}pt{page_orient};
      margin: {mt:.1}pt {mr:.1}pt {mb:.1}pt {ml:.1}pt;
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      padding: 32px 16px;
      background: #e5e7eb;
      color: {ink_color};
      font-family: "{font}", system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
      font-size: {fs:.1}pt;
      line-height: 1.5;
    }}
    .document-page {{
      max-width: {cw:.1}pt;
      margin: 0 auto;
      padding: {mt:.1}pt {mr:.1}pt {mb:.1}pt {ml:.1}pt;
      background: {paper_bg};
      box-shadow: 0 6px 28px rgba(0, 0, 0, 0.12);
      border-radius: 4px;
    }}
    .doc-header, .doc-footer {{
      font-size: 9pt;
      color: {muted_color};
      border-bottom: 1px solid {border_color};
      padding-bottom: 6pt;
      margin-bottom: 14pt;
    }}
    .doc-footer {{
      border-bottom: none;
      border-top: 1px solid {border_color};
      padding-top: 6pt;
      margin-top: 20pt;
      margin-bottom: 0;
    }}
    h1.doc-title {{ font-size: 26pt; font-weight: 700; margin: 0 0 6pt 0; line-height: 1.2; }}
    p.doc-subtitle {{ font-size: 15pt; color: {muted_color}; margin: 0 0 12pt 0; }}
    h1 {{ font-size: 20pt; font-weight: 700; margin: 16pt 0 6pt 0; line-height: 1.25; }}
    h2 {{ font-size: 16pt; font-weight: 700; margin: 13pt 0 5pt 0; line-height: 1.3; }}
    h3 {{ font-size: 13.5pt; font-weight: 700; margin: 10pt 0 4pt 0; line-height: 1.35; }}
    h4 {{ font-size: 12pt; font-weight: 700; margin: 8pt 0 3pt 0; line-height: 1.4; }}
    p {{ margin: 0 0 6pt 0; }}
    a {{ color: #2563eb; text-decoration: underline; }}
    blockquote {{
      margin: 6pt 0 8pt 0;
      padding: 6pt 12pt;
      border-left: 3pt solid #6366f1;
      color: {muted_color};
      font-style: italic;
    }}
    .callout {{
      margin: 6pt 0 8pt 0;
      padding: 10pt 12pt;
      border-left: 3pt solid #3b82f6;
      background: {surface_bg};
      border-radius: 3pt;
    }}
    pre {{
      margin: 6pt 0 8pt 0;
      padding: 10pt 12pt;
      background: {surface_bg};
      border: 1px solid {border_color};
      border-radius: 4pt;
      overflow-x: auto;
      font-family: ui-monospace, "JetBrains Mono", "Fira Code", Menlo, Consolas, monospace;
      font-size: 10pt;
      line-height: 1.45;
    }}
    code {{
      font-family: ui-monospace, "JetBrains Mono", "Fira Code", Menlo, Consolas, monospace;
      font-size: 0.92em;
      background: {surface_bg};
      padding: 1pt 3pt;
      border-radius: 3pt;
    }}
    pre code {{ background: transparent; padding: 0; font-size: inherit; }}
    ul, ol {{ margin: 4pt 0 8pt 0; padding-left: 22pt; }}
    li {{ margin: 2pt 0; }}
    ul.checklist {{ list-style: none; padding-left: 8pt; }}
    ul.checklist li input[type="checkbox"] {{ margin-right: 6pt; vertical-align: middle; }}
    hr {{ border: none; border-top: 1px solid {border_color}; margin: 14pt 0; }}
    .page-break {{ page-break-after: always; break-after: page; height: 1px; margin: 12pt 0; }}
    table {{
      width: 100%;
      border-collapse: collapse;
      margin: 8pt 0 12pt 0;
      font-size: 10.5pt;
    }}
    th, td {{
      border: 1px solid {border_color};
      padding: 5pt 8pt;
      text-align: left;
      vertical-align: top;
    }}
    th {{ background: {surface_bg}; font-weight: 700; }}
    figure {{ margin: 10pt 0; }}
    figure img {{ max-width: 100%; height: auto; border-radius: 3pt; }}
    figcaption {{ font-size: 9.5pt; color: {muted_color}; margin-top: 4pt; font-style: italic; }}
    @media print {{
      body {{ background: #ffffff; padding: 0; color: #18181b; }}
      .document-page {{
        max-width: none;
        padding: 0;
        box-shadow: none;
        background: #ffffff;
      }}
    }}
  </style>
</head>
<body>
<article class="document-page">
"#,
        mt = ps.margin_top,
        mr = ps.margin_right,
        mb = ps.margin_bottom,
        ml = ps.margin_left,
        cw = pw,
        font = escape_html_attr(&ps.default_font),
        fs = ps.default_font_size,
    ));

    if ps.show_header && !ps.header_text.trim().is_empty() {
        out.push_str(&format!(
            "  <header class=\"doc-header\">{}</header>\n",
            escape_html(&ps.header_text)
        ));
    }

    let mut i = 0usize;
    while i < doc.blocks.len() {
        // Group consecutive list blocks of the same list family
        if let Block::Paragraph(p) = &doc.blocks[i] {
            if p.list != ListKind::None {
                let kind_group = list_group(p.list);
                let (open_tag, close_tag) = match kind_group {
                    1 => ("<ul>", "</ul>"),
                    2 => ("<ol>", "</ol>"),
                    _ => ("<ul class=\"checklist\">", "</ul>"),
                };
                out.push_str("  ");
                out.push_str(open_tag);
                out.push('\n');
                while i < doc.blocks.len() {
                    if let Block::Paragraph(lp) = &doc.blocks[i] {
                        if lp.list != ListKind::None && list_group(lp.list) == kind_group {
                            let indent_style = if lp.indent > 0 {
                                format!(" style=\"margin-left: {}pt;\"", lp.indent as usize * 18)
                            } else {
                                String::new()
                            };
                            out.push_str(&format!("    <li{indent_style}>"));
                            if let ListKind::Checklist { checked } = lp.list {
                                if checked {
                                    out.push_str("<input type=\"checkbox\" checked disabled> ");
                                } else {
                                    out.push_str("<input type=\"checkbox\" disabled> ");
                                }
                            }
                            out.push_str(&runs_to_html(&lp.runs));
                            out.push_str("</li>\n");
                            i += 1;
                            continue;
                        }
                    }
                    break;
                }
                out.push_str("  ");
                out.push_str(close_tag);
                out.push('\n');
                continue;
            }
        }

        match &doc.blocks[i] {
            Block::Paragraph(p) => write_paragraph_html(p, &mut out),
            Block::Table(t) => write_table_html(t, &mut out),
            Block::Image(img) => write_image_html(doc, img, &mut out),
            Block::HorizontalRule => out.push_str("  <hr>\n"),
            Block::PageBreak => out.push_str("  <div class=\"page-break\"></div>\n"),
        }
        i += 1;
    }

    if ps.show_footer && !ps.footer_text.trim().is_empty() {
        out.push_str(&format!(
            "  <footer class=\"doc-footer\">{}</footer>\n",
            escape_html(&ps.footer_text)
        ));
    }

    out.push_str("</article>\n</body>\n</html>\n");
    out
}

fn list_group(kind: ListKind) -> u8 {
    match kind {
        ListKind::None => 0,
        ListKind::Bullet => 1,
        ListKind::Numbered => 2,
        ListKind::Checklist { .. } => 3,
    }
}

fn write_paragraph_html(p: &ParagraphBlock, out: &mut String) {
    if p.style == BlockStyle::CodeBlock {
        let lang_attr = if p.code_language.trim().is_empty() {
            String::new()
        } else {
            format!(
                " class=\"language-{}\"",
                escape_html_attr(p.code_language.trim())
            )
        };
        out.push_str(&format!(
            "  <pre><code{lang_attr}>{}</code></pre>\n",
            escape_html(&p.plain_text())
        ));
        return;
    }

    let mut styles = Vec::new();
    if p.align != TextAlign::Left {
        styles.push(format!(
            "text-align: {};",
            match p.align {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                TextAlign::Justify => "justify",
            }
        ));
    }
    if p.indent > 0 {
        styles.push(format!("margin-left: {}pt;", p.indent as usize * 18));
    }
    let style_attr = if styles.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", styles.join(" "))
    };

    let inner = runs_to_html(&p.runs);
    let inner = if inner.is_empty() {
        "&nbsp;".to_string()
    } else {
        inner
    };

    match p.style {
        BlockStyle::Title => {
            out.push_str(&format!("  <h1 class=\"doc-title\"{style_attr}>{inner}</h1>\n"))
        }
        BlockStyle::Subtitle => {
            out.push_str(&format!("  <p class=\"doc-subtitle\"{style_attr}>{inner}</p>\n"))
        }
        BlockStyle::Heading1 => out.push_str(&format!("  <h1{style_attr}>{inner}</h1>\n")),
        BlockStyle::Heading2 => out.push_str(&format!("  <h2{style_attr}>{inner}</h2>\n")),
        BlockStyle::Heading3 => out.push_str(&format!("  <h3{style_attr}>{inner}</h3>\n")),
        BlockStyle::Heading4 => out.push_str(&format!("  <h4{style_attr}>{inner}</h4>\n")),
        BlockStyle::Quote => {
            out.push_str(&format!("  <blockquote{style_attr}>{inner}</blockquote>\n"))
        }
        BlockStyle::Callout => {
            out.push_str(&format!("  <div class=\"callout\"{style_attr}>{inner}</div>\n"))
        }
        BlockStyle::Normal => out.push_str(&format!("  <p{style_attr}>{inner}</p>\n")),
        BlockStyle::CodeBlock => unreachable!(),
    }
}

fn runs_to_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let fmt = &run.format;
        let mut s = escape_html(&run.text).replace('\n', "<br>");

        if fmt.code {
            s = format!("<code>{s}</code>");
        }
        if fmt.bold {
            s = format!("<strong>{s}</strong>");
        }
        if fmt.italic {
            s = format!("<em>{s}</em>");
        }
        if fmt.underline {
            s = format!("<u>{s}</u>");
        }
        if fmt.strikethrough {
            s = format!("<del>{s}</del>");
        }
        if fmt.superscript {
            s = format!("<sup>{s}</sup>");
        }
        if fmt.subscript {
            s = format!("<sub>{s}</sub>");
        }

        let mut inline_css = Vec::new();
        if let Some(family) = &fmt.font_family {
            inline_css.push(format!("font-family: '{}';", escape_html_attr(family)));
        }
        if let Some(sz) = fmt.font_size {
            inline_css.push(format!("font-size: {sz:.1}pt;"));
        }
        if let Some(c) = fmt.color {
            inline_css.push(format!("color: #{:02x}{:02x}{:02x};", c[0], c[1], c[2]));
        }
        if let Some(h) = fmt.highlight {
            inline_css.push(format!(
                "background-color: #{:02x}{:02x}{:02x};",
                h[0], h[1], h[2]
            ));
        }
        if !inline_css.is_empty() {
            s = format!("<span style=\"{}\">{s}</span>", inline_css.join(" "));
        }
        if let Some(url) = &fmt.link {
            s = format!("<a href=\"{}\">{s}</a>", escape_html_attr(url));
        }
        out.push_str(&s);
    }
    out
}

fn write_table_html(t: &TableBlock, out: &mut String) {
    let cols = t.num_cols();
    if cols == 0 || t.rows.is_empty() {
        return;
    }
    out.push_str("  <table>\n");
    for (ri, row) in t.rows.iter().enumerate() {
        let is_header = t.header_row && ri == 0;
        if is_header {
            out.push_str("    <thead>\n");
        } else if (t.header_row && ri == 1) || (!t.header_row && ri == 0) {
            out.push_str("    <tbody>\n");
        }
        out.push_str("      <tr>");
        for ci in 0..cols {
            let cell = row.get(ci).cloned().unwrap_or_default();
            let tag = if is_header { "th" } else { "td" };
            let mut styles = Vec::new();
            if cell.align != TextAlign::Left {
                styles.push(format!(
                    "text-align: {};",
                    match cell.align {
                        TextAlign::Left => "left",
                        TextAlign::Center => "center",
                        TextAlign::Right => "right",
                        TextAlign::Justify => "justify",
                    }
                ));
            }
            if cell.bold && !is_header {
                styles.push("font-weight: 700;".to_string());
            }
            if let Some(bg) = cell.bg_color {
                styles.push(format!(
                    "background-color: #{:02x}{:02x}{:02x};",
                    bg[0], bg[1], bg[2]
                ));
            }
            let style_attr = if styles.is_empty() {
                String::new()
            } else {
                format!(" style=\"{}\"", styles.join(" "))
            };
            let text = escape_html(&cell.text).replace('\n', "<br>");
            out.push_str(&format!("<{tag}{style_attr}>{text}</{tag}>"));
        }
        out.push_str("</tr>\n");
        if is_header {
            out.push_str("    </thead>\n");
        }
    }
    if !t.header_row || t.rows.len() > 1 {
        out.push_str("    </tbody>\n");
    }
    out.push_str("  </table>\n");
}

fn write_image_html(doc: &Document, img: &ImageBlock, out: &mut String) {
    let align_css = match img.align {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
        TextAlign::Justify => "center",
    };
    let width_pct = (img.width_fraction.clamp(0.1, 1.0) * 100.0).round() as u32;
    let src = if let Some(asset) = doc.images.get(&img.image_id) {
        let b64 = base64_encode(&asset.bytes);
        format!("data:{};base64,{b64}", asset.mime)
    } else {
        escape_html_attr(&img.image_id)
    };
    out.push_str(&format!("  <figure style=\"text-align: {align_css};\">\n"));
    out.push_str(&format!(
        "    <img src=\"{src}\" alt=\"{}\" style=\"width: {width_pct}%;\">\n",
        escape_html_attr(&img.caption)
    ));
    if !img.caption.is_empty() {
        out.push_str(&format!(
            "    <figcaption>{}</figcaption>\n",
            escape_html(&img.caption)
        ));
    }
    out.push_str("  </figure>\n");
}

// ============================================================================
// HTML Importer
// ============================================================================

#[derive(Debug)]
enum HtmlToken {
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag(String),
    Text(String),
}

/// Import an HTML string into a [`Document`].
pub fn from_html(html: &str) -> Document {
    let tokens = tokenize_html(html);
    let mut doc = Document::new_blank();
    doc.blocks.clear();

    let mut in_title = false;
    let mut title_buf = String::new();
    let mut skip_tag: Option<String> = None;
    let mut in_pre = false;
    let mut pre_lang = String::new();
    let mut pre_buf = String::new();

    let mut fmt_stack: Vec<TextFormat> = vec![TextFormat::default()];
    let mut list_stack: Vec<ListKind> = Vec::new();
    let mut cur_para: Option<ParagraphBlock> = None;

    // Table state
    let mut in_table = false;
    let mut table_rows: Vec<Vec<TableCell>> = Vec::new();
    let mut cur_row: Vec<TableCell> = Vec::new();
    let mut in_cell = false;
    let mut cur_cell = TableCell::default();
    let mut table_has_th = false;

    let flush_para = |cur_para: &mut Option<ParagraphBlock>, doc: &mut Document| {
        if let Some(mut p) = cur_para.take() {
            // Trim empty leading/trailing whitespace-only normal blocks
            let plain = p.plain_text();
            if !plain.trim().is_empty() || p.style != BlockStyle::Normal {
                p.normalize_runs();
                doc.blocks.push(Block::Paragraph(p));
            }
        }
    };

    for tok in tokens {
        if let Some(ref skipping) = skip_tag {
            if let HtmlToken::EndTag(name) = &tok {
                if name == skipping {
                    skip_tag = None;
                }
            }
            continue;
        }

        match tok {
            HtmlToken::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "style" | "script" | "noscript" | "template" | "svg" => {
                    if !self_closing {
                        skip_tag = Some(name);
                    }
                }
                "title" => {
                    in_title = true;
                    title_buf.clear();
                }
                "header" | "footer" => {
                    if !self_closing {
                        skip_tag = Some(name);
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_para(&mut cur_para, &mut doc);
                    let cls = attr_val(&attrs, "class").unwrap_or("");
                    let style = if name == "h1" && cls.split_whitespace().any(|c| c == "doc-title") {
                        BlockStyle::Title
                    } else {
                        match name.as_str() {
                            "h1" => BlockStyle::Heading1,
                            "h2" => BlockStyle::Heading2,
                            "h3" => BlockStyle::Heading3,
                            _ => BlockStyle::Heading4,
                        }
                    };
                    let mut p = ParagraphBlock::with_runs(style, Vec::new());
                    apply_block_attrs(&mut p, &attrs);
                    cur_para = Some(p);
                }
                "p" => {
                    if !in_cell {
                        flush_para(&mut cur_para, &mut doc);
                        let cls = attr_val(&attrs, "class").unwrap_or("");
                        let style = if cls.split_whitespace().any(|c| c == "doc-subtitle") {
                            BlockStyle::Subtitle
                        } else {
                            BlockStyle::Normal
                        };
                        let mut p = ParagraphBlock::with_runs(style, Vec::new());
                        apply_block_attrs(&mut p, &attrs);
                        cur_para = Some(p);
                    }
                }
                "blockquote" => {
                    flush_para(&mut cur_para, &mut doc);
                    let mut p = ParagraphBlock::with_runs(BlockStyle::Quote, Vec::new());
                    apply_block_attrs(&mut p, &attrs);
                    cur_para = Some(p);
                }
                "div" => {
                    let cls = attr_val(&attrs, "class").unwrap_or("");
                    if cls.split_whitespace().any(|c| c == "page-break") {
                        flush_para(&mut cur_para, &mut doc);
                        doc.blocks.push(Block::PageBreak);
                    } else if cls.split_whitespace().any(|c| c == "callout") {
                        flush_para(&mut cur_para, &mut doc);
                        let mut p = ParagraphBlock::with_runs(BlockStyle::Callout, Vec::new());
                        apply_block_attrs(&mut p, &attrs);
                        cur_para = Some(p);
                    }
                }
                "pre" => {
                    flush_para(&mut cur_para, &mut doc);
                    in_pre = true;
                    pre_lang.clear();
                    pre_buf.clear();
                }
                "ul" => {
                    flush_para(&mut cur_para, &mut doc);
                    let cls = attr_val(&attrs, "class").unwrap_or("");
                    if cls.split_whitespace().any(|c| c == "checklist") {
                        list_stack.push(ListKind::Checklist { checked: false });
                    } else {
                        list_stack.push(ListKind::Bullet);
                    }
                }
                "ol" => {
                    flush_para(&mut cur_para, &mut doc);
                    list_stack.push(ListKind::Numbered);
                }
                "li" => {
                    flush_para(&mut cur_para, &mut doc);
                    let mut p = ParagraphBlock::with_runs(BlockStyle::Normal, Vec::new());
                    p.list = list_stack.last().copied().unwrap_or(ListKind::Bullet);
                    p.indent = list_stack.len().saturating_sub(1).min(6) as u8;
                    apply_block_attrs(&mut p, &attrs);
                    cur_para = Some(p);
                }
                "input" => {
                    if let Some(p) = cur_para.as_mut() {
                        if attr_val(&attrs, "type")
                            .is_some_and(|t| t.eq_ignore_ascii_case("checkbox"))
                        {
                            let checked = attrs.iter().any(|(k, _)| k == "checked");
                            p.list = ListKind::Checklist { checked };
                        }
                    }
                }
                "hr" => {
                    flush_para(&mut cur_para, &mut doc);
                    doc.blocks.push(Block::HorizontalRule);
                }
                "br" => {
                    if in_cell {
                        cur_cell.text.push('\n');
                    } else if let Some(p) = cur_para.as_mut() {
                        let fmt = fmt_stack.last().cloned().unwrap_or_default();
                        p.runs.push(Run::styled("\n", fmt));
                    }
                }
                "table" => {
                    flush_para(&mut cur_para, &mut doc);
                    in_table = true;
                    table_rows.clear();
                    table_has_th = false;
                }
                "tr" if in_table => {
                    cur_row.clear();
                }
                "th" | "td" if in_table => {
                    in_cell = true;
                    cur_cell = TableCell::default();
                    if name == "th" {
                        cur_cell.bold = true;
                        if table_rows.is_empty() {
                            table_has_th = true;
                        }
                    }
                    if let Some(style_str) = attr_val(&attrs, "style") {
                        apply_cell_inline_css(&mut cur_cell, style_str);
                    }
                }
                "img" => {
                    flush_para(&mut cur_para, &mut doc);
                    if let Some(src) = attr_val(&attrs, "src") {
                        let alt = attr_val(&attrs, "alt").unwrap_or("").to_string();
                        let image_id = if let Some(data_bytes) = decode_data_uri(src) {
                            doc.add_image_bytes(
                                if alt.is_empty() {
                                    "image.png".to_string()
                                } else {
                                    alt.clone()
                                },
                                data_bytes,
                            )
                            .unwrap_or_else(|_| src.to_string())
                        } else {
                            src.to_string()
                        };
                        doc.blocks.push(Block::Image(ImageBlock {
                            image_id,
                            width_fraction: 0.75,
                            align: TextAlign::Center,
                            caption: alt,
                        }));
                    }
                }
                "figcaption" => {
                    // Attach caption to previous image if present
                    if matches!(doc.blocks.last(), Some(Block::Image(_))) {
                        cur_para = Some(ParagraphBlock::with_runs(BlockStyle::Normal, Vec::new()));
                    }
                }
                // Inline formatting tags
                "b" | "strong" => push_fmt(&mut fmt_stack, self_closing, |f| f.bold = true),
                "i" | "em" => push_fmt(&mut fmt_stack, self_closing, |f| f.italic = true),
                "u" => push_fmt(&mut fmt_stack, self_closing, |f| f.underline = true),
                "s" | "del" | "strike" => {
                    push_fmt(&mut fmt_stack, self_closing, |f| f.strikethrough = true)
                }
                "sup" => push_fmt(&mut fmt_stack, self_closing, |f| f.superscript = true),
                "sub" => push_fmt(&mut fmt_stack, self_closing, |f| f.subscript = true),
                "code" => {
                    if in_pre {
                        if let Some(cls) = attr_val(&attrs, "class") {
                            for token in cls.split_whitespace() {
                                if let Some(lang) = token.strip_prefix("language-") {
                                    pre_lang = lang.to_string();
                                }
                            }
                        }
                    } else {
                        push_fmt(&mut fmt_stack, self_closing, |f| f.code = true);
                    }
                }
                "a" => {
                    let href = attr_val(&attrs, "href").map(|s| s.to_string());
                    push_fmt(&mut fmt_stack, self_closing, |f| f.link = href);
                }
                "span" => {
                    let css = attr_val(&attrs, "style").unwrap_or("").to_string();
                    push_fmt(&mut fmt_stack, self_closing, |f| {
                        apply_run_inline_css(f, &css);
                    });
                }
                _ => {}
            },
            HtmlToken::EndTag(name) => match name.as_str() {
                "title" => {
                    in_title = false;
                    let trimmed = title_buf.trim();
                    if !trimmed.is_empty() {
                        doc.title = trimmed.to_string();
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "blockquote" | "li" => {
                    if !in_cell {
                        flush_para(&mut cur_para, &mut doc);
                    }
                }
                "div" => {
                    if matches!(
                        cur_para.as_ref().map(|p| p.style),
                        Some(BlockStyle::Callout)
                    ) {
                        flush_para(&mut cur_para, &mut doc);
                    }
                }
                "figcaption" => {
                    if let Some(p) = cur_para.take() {
                        let cap = p.plain_text().trim().to_string();
                        if let Some(Block::Image(img)) = doc.blocks.last_mut() {
                            if !cap.is_empty() {
                                img.caption = cap;
                            }
                        }
                    }
                }
                "pre" => {
                    in_pre = false;
                    let text = pre_buf.trim_end_matches('\n').to_string();
                    let mut p = ParagraphBlock::new(BlockStyle::CodeBlock, text);
                    p.code_language = std::mem::take(&mut pre_lang);
                    doc.blocks.push(Block::Paragraph(p));
                    pre_buf.clear();
                }
                "ul" | "ol" => {
                    flush_para(&mut cur_para, &mut doc);
                    list_stack.pop();
                }
                "th" | "td" if in_table => {
                    cur_cell.text = cur_cell.text.trim().to_string();
                    cur_row.push(std::mem::take(&mut cur_cell));
                    in_cell = false;
                }
                "tr" if in_table => {
                    if !cur_row.is_empty() {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                }
                "table" if in_table => {
                    in_table = false;
                    if !table_rows.is_empty() {
                        let cols = table_rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                        for r in &mut table_rows {
                            while r.len() < cols {
                                r.push(TableCell::default());
                            }
                        }
                        doc.blocks.push(Block::Table(TableBlock {
                            rows: std::mem::take(&mut table_rows),
                            header_row: table_has_th,
                            col_weights: vec![1.0; cols],
                        }));
                    }
                }
                "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" | "sup" | "sub"
                | "a" | "span" => {
                    if fmt_stack.len() > 1 {
                        fmt_stack.pop();
                    }
                }
                "code" if !in_pre => {
                    if fmt_stack.len() > 1 {
                        fmt_stack.pop();
                    }
                }
                _ => {}
            },
            HtmlToken::Text(raw) => {
                if in_title {
                    title_buf.push_str(&decode_html_entities(&raw));
                    continue;
                }
                if in_pre {
                    pre_buf.push_str(&decode_html_entities(&raw));
                    continue;
                }
                let decoded = decode_html_entities(&raw);
                let collapsed = collapse_html_whitespace(&decoded);
                if collapsed.is_empty() {
                    continue;
                }
                if in_cell {
                    if cur_cell.text.is_empty() {
                        cur_cell.text.push_str(collapsed.trim_start());
                    } else {
                        cur_cell.text.push_str(&collapsed);
                    }
                    continue;
                }
                if cur_para.is_none() {
                    if collapsed.trim().is_empty() {
                        continue;
                    }
                    cur_para = Some(ParagraphBlock::with_runs(BlockStyle::Normal, Vec::new()));
                }
                if let Some(p) = cur_para.as_mut() {
                    let text_to_push = if p.runs.is_empty() {
                        collapsed.trim_start().to_string()
                    } else {
                        collapsed
                    };
                    if !text_to_push.is_empty() {
                        let fmt = fmt_stack.last().cloned().unwrap_or_default();
                        p.runs.push(Run::styled(text_to_push, fmt));
                    }
                }
            }
        }
    }

    flush_para(&mut cur_para, &mut doc);
    doc.ensure_non_empty();
    doc
}

fn push_fmt(stack: &mut Vec<TextFormat>, self_closing: bool, f: impl FnOnce(&mut TextFormat)) {
    if self_closing {
        return;
    }
    let mut next = stack.last().cloned().unwrap_or_default();
    f(&mut next);
    stack.push(next);
}

fn apply_block_attrs(p: &mut ParagraphBlock, attrs: &[(String, String)]) {
    if let Some(style) = attr_val(attrs, "style") {
        for decl in style.split(';') {
            let Some((k, v)) = decl.split_once(':') else {
                continue;
            };
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_ascii_lowercase();
            match k.as_str() {
                "text-align" => {
                    p.align = match v.as_str() {
                        "center" => TextAlign::Center,
                        "right" => TextAlign::Right,
                        "justify" => TextAlign::Justify,
                        _ => TextAlign::Left,
                    };
                }
                "margin-left" => {
                    if let Some(pt) = parse_css_pt(&v) {
                        p.indent = ((pt / 18.0).round() as u8).min(6);
                    }
                }
                _ => {}
            }
        }
    }
}

fn apply_cell_inline_css(cell: &mut TableCell, style: &str) {
    for decl in style.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        match k.as_str() {
            "text-align" => {
                cell.align = match v.to_ascii_lowercase().as_str() {
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    "justify" => TextAlign::Justify,
                    _ => TextAlign::Left,
                };
            }
            "font-weight" => {
                if v.eq_ignore_ascii_case("bold") || v.parse::<u32>().is_ok_and(|w| w >= 600) {
                    cell.bold = true;
                }
            }
            "background-color" => {
                if let Some(c) = parse_css_color(v) {
                    cell.bg_color = Some(c);
                }
            }
            _ => {}
        }
    }
}

fn apply_run_inline_css(fmt: &mut TextFormat, style: &str) {
    for decl in style.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        match k.as_str() {
            "color" => {
                if let Some(c) = parse_css_color(v) {
                    fmt.color = Some(c);
                }
            }
            "background-color" | "background" => {
                if let Some(c) = parse_css_color(v) {
                    fmt.highlight = Some(c);
                }
            }
            "font-size" => {
                if let Some(pt) = parse_css_pt(v) {
                    fmt.font_size = Some(pt);
                }
            }
            "font-family" => {
                let cleaned = v
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(|c| c == '\'' || c == '"');
                if !cleaned.is_empty() {
                    fmt.font_family = Some(cleaned.to_string());
                }
            }
            "font-weight" => {
                if v.eq_ignore_ascii_case("bold") || v.parse::<u32>().is_ok_and(|w| w >= 600) {
                    fmt.bold = true;
                }
            }
            "font-style" => {
                if v.eq_ignore_ascii_case("italic") {
                    fmt.italic = true;
                }
            }
            "text-decoration" => {
                let vl = v.to_ascii_lowercase();
                if vl.contains("underline") {
                    fmt.underline = true;
                }
                if vl.contains("line-through") {
                    fmt.strikethrough = true;
                }
            }
            _ => {}
        }
    }
}

fn parse_css_pt(v: &str) -> Option<f32> {
    let vl = v.trim().to_ascii_lowercase();
    if let Some(n) = vl.strip_suffix("pt") {
        n.trim().parse::<f32>().ok()
    } else if let Some(n) = vl.strip_suffix("px") {
        n.trim().parse::<f32>().ok().map(|px| px * 0.75)
    } else {
        None
    }
}

fn parse_css_color(v: &str) -> Option<Rgba> {
    let s = v.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b, 255]);
        } else if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some([r, g, b, 255]);
        }
    }
    None
}

fn decode_data_uri(src: &str) -> Option<Vec<u8>> {
    let rest = src.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().contains(";base64") {
        return None;
    }
    base64_decode(data)
}

fn tokenize_html(input: &str) -> Vec<HtmlToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Comment <!-- ... -->
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            // Doctype / PI <!...> or <?...>
            if input[i..].starts_with("<!") || input[i..].starts_with("<?") {
                if let Some(end) = input[i..].find('>') {
                    i += end + 1;
                    continue;
                } else {
                    break;
                }
            }
            // Find closing '>' respecting quoted attribute values
            let mut j = i + 1;
            let mut quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = quote {
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            let raw_tag = input[i + 1..j].trim();
            i = j + 1;

            if raw_tag.is_empty() {
                continue;
            }
            if let Some(rest) = raw_tag.strip_prefix('/') {
                let name = rest
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !name.is_empty() {
                    tokens.push(HtmlToken::EndTag(name));
                }
            } else {
                let self_closing = raw_tag.ends_with('/');
                let body = raw_tag.strip_suffix('/').unwrap_or(raw_tag).trim();
                let (name, attrs) = parse_tag_name_and_attrs(body);
                if !name.is_empty() {
                    let is_void = matches!(
                        name.as_str(),
                        "area"
                            | "base"
                            | "br"
                            | "col"
                            | "embed"
                            | "hr"
                            | "img"
                            | "input"
                            | "link"
                            | "meta"
                            | "param"
                            | "source"
                            | "track"
                            | "wbr"
                    );
                    tokens.push(HtmlToken::StartTag {
                        name,
                        attrs,
                        self_closing: self_closing || is_void,
                    });
                }
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            tokens.push(HtmlToken::Text(input[start..i].to_string()));
        }
    }

    tokens
}

fn parse_tag_name_and_attrs(s: &str) -> (String, Vec<(String, String)>) {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name = s[..i].to_ascii_lowercase();
    let mut attrs = Vec::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = s[key_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = decode_html_entities(&s[vs..i]);
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                decode_html_entities(&s[vs..i])
            }
        } else {
            String::new()
        };
        if !key.is_empty() {
            attrs.push((key, val));
        }
    }

    (name, attrs)
}

fn attr_val<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn collapse_html_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() && ch != '\u{00A0}' {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_html_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[..semi];
            if entity.len() <= 16 {
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(&decoded);
                    rest = &rest[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
    }
    out.push_str(rest);
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    let mapped = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "ldquo" => "“",
        "rdquo" => "”",
        "lsquo" => "‘",
        "rsquo" => "’",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        _ => return None,
    };
    Some(mapped.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_export_and_import_roundtrip() {
        let mut doc = Document::new_blank();
        doc.title = "HTML Guide".to_string();

        let mut bullet = ParagraphBlock::new(BlockStyle::Normal, "Alpha item");
        bullet.list = ListKind::Bullet;

        let mut task = ParagraphBlock::new(BlockStyle::Normal, "Completed task");
        task.list = ListKind::Checklist { checked: true };

        let mut code = ParagraphBlock::new(BlockStyle::CodeBlock, "fn hello() {\n    println!(\"ok\");\n}");
        code.code_language = "rust".to_string();

        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Heading1, "Welcome")),
            Block::Paragraph(ParagraphBlock::with_runs(
                BlockStyle::Normal,
                vec![
                    Run::plain("Use "),
                    Run::styled(
                        "bold",
                        TextFormat {
                            bold: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(", "),
                    Run::styled(
                        "italic",
                        TextFormat {
                            italic: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(", "),
                    Run::styled(
                        "under",
                        TextFormat {
                            underline: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(", "),
                    Run::styled(
                        "del",
                        TextFormat {
                            strikethrough: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(", "),
                    Run::styled(
                        "code",
                        TextFormat {
                            code: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(", and "),
                    Run::styled(
                        "docs",
                        TextFormat {
                            link: Some("https://wooly.dev".to_string()),
                            ..Default::default()
                        },
                    ),
                ],
            )),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Quote, "Simple is reliable.")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Callout, "Heads up!")),
            Block::Paragraph(code),
            Block::Paragraph(bullet),
            Block::Paragraph(task),
            Block::HorizontalRule,
            Block::Table(TableBlock::new(2, 2, true)),
        ];

        let html = to_html(&doc);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("@page"));
        assert!(html.contains("<title>HTML Guide</title>"));

        let parsed = from_html(&html);
        assert_eq!(parsed.title, "HTML Guide");
        assert_eq!(parsed.blocks[0].as_paragraph().unwrap().style, BlockStyle::Heading1);
        assert_eq!(parsed.blocks[0].plain_text(), "Welcome");

        let p1 = parsed.blocks[1].as_paragraph().unwrap();
        assert!(p1.runs.iter().any(|r| r.text == "bold" && r.format.bold));
        assert!(p1.runs.iter().any(|r| r.text == "italic" && r.format.italic));
        assert!(p1.runs.iter().any(|r| r.text == "under" && r.format.underline));
        assert!(p1.runs.iter().any(|r| r.text == "del" && r.format.strikethrough));
        assert!(p1.runs.iter().any(|r| r.text == "code" && r.format.code));
        assert!(p1
            .runs
            .iter()
            .any(|r| r.text == "docs" && r.format.link.as_deref() == Some("https://wooly.dev")));

        assert_eq!(parsed.blocks[2].as_paragraph().unwrap().style, BlockStyle::Quote);
        assert_eq!(parsed.blocks[3].as_paragraph().unwrap().style, BlockStyle::Callout);
        let code_out = parsed.blocks[4].as_paragraph().unwrap();
        assert_eq!(code_out.style, BlockStyle::CodeBlock);
        assert_eq!(code_out.code_language, "rust");
        assert!(code_out.plain_text().contains("println!(\"ok\")"));
        assert_eq!(parsed.blocks[5].as_paragraph().unwrap().list, ListKind::Bullet);
        assert_eq!(
            parsed.blocks[6].as_paragraph().unwrap().list,
            ListKind::Checklist { checked: true }
        );
        assert!(matches!(parsed.blocks[7], Block::HorizontalRule));
        match &parsed.blocks[8] {
            Block::Table(t) => {
                assert_eq!(t.num_rows(), 2);
                assert_eq!(t.num_cols(), 2);
                assert!(t.header_row);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn html_data_uri_image_roundtrip() {
        let mut doc = Document::new_blank();
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([10, 200, 90]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let id = doc.add_image_bytes("green.png".to_string(), png).unwrap();
        doc.blocks = vec![Block::Image(ImageBlock {
            image_id: id,
            width_fraction: 0.5,
            align: TextAlign::Center,
            caption: "Green tile".to_string(),
        })];

        let html = to_html(&doc);
        assert!(html.contains("data:image/png;base64,"));
        let parsed = from_html(&html);
        assert_eq!(parsed.images.len(), 1);
        match &parsed.blocks[0] {
            Block::Image(i) => {
                assert_eq!(i.caption, "Green tile");
                assert!(parsed.images.contains_key(&i.image_id));
            }
            _ => panic!("expected image block"),
        }
    }
}
