//! OOXML `.docx` reader and writer built with `zip` and `quick-xml`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::reader::Reader;
use quick_xml::{Writer, XmlVersion};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::atomic_write;
use crate::document::{
    Block, BlockStyle, Document, ImageBlock, ListKind, PageOrientation, PageSize, ParagraphBlock,
    Rgba, Run, TableBlock, TableCell, TextAlign, TextFormat,
};

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";

const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

/// Atomically save a [`Document`] as an OOXML `.docx` archive.
#[allow(dead_code)]
pub fn save_docx(doc: &Document, path: &Path) -> Result<()> {
    let bytes = to_docx_bytes(doc)?;
    atomic_write(path, &bytes)
}

/// Load a [`Document`] from an OOXML `.docx` file on disk.
pub fn load_docx(path: &Path) -> Result<Document> {
    let bytes = fs::read(path)
        .with_context(|| format!("failed to read docx file {}", path.display()))?;
    from_docx_bytes(&bytes)
        .with_context(|| format!("failed to parse docx file {}", path.display()))
}

struct RelEntry {
    id: String,
    rel_type: &'static str,
    target: String,
    external: bool,
}

struct MediaEntry {
    archive_path: String,
    ext: &'static str,
    mime: &'static str,
    bytes: Vec<u8>,
}

/// Serialize a [`Document`] into OOXML `.docx` ZIP bytes.
pub fn to_docx_bytes(doc: &Document) -> Result<Vec<u8>> {
    let mut rels: Vec<RelEntry> = vec![RelEntry {
        id: "rId1".to_string(),
        rel_type: REL_STYLES,
        target: "styles.xml".to_string(),
        external: false,
    }];
    let mut next_rid = 2usize;

    let mut hyperlink_rids: HashMap<String, String> = HashMap::new();
    let mut image_rids: HashMap<String, String> = HashMap::new();
    let mut media_entries: Vec<MediaEntry> = Vec::new();
    let mut media_exts: HashSet<(&'static str, &'static str)> = HashSet::new();

    // Collect hyperlinks and referenced embedded images first so rels and content types are exact.
    for block in &doc.blocks {
        match block {
            Block::Paragraph(p) => {
                for run in &p.runs {
                    if let Some(url) = &run.format.link {
                        if !url.is_empty() && !hyperlink_rids.contains_key(url) {
                            let rid = format!("rId{next_rid}");
                            next_rid += 1;
                            hyperlink_rids.insert(url.clone(), rid.clone());
                            rels.push(RelEntry {
                                id: rid,
                                rel_type: REL_HYPERLINK,
                                target: url.clone(),
                                external: true,
                            });
                        }
                    }
                }
            }
            Block::Image(img) => {
                if !image_rids.contains_key(&img.image_id) {
                    if let Some(asset) = doc.images.get(&img.image_id) {
                        let (ext, mime) = media_type_for_mime(&asset.mime);
                        let media_idx = media_entries.len() + 1;
                        let target = format!("media/image{media_idx}.{ext}");
                        let archive_path = format!("word/{target}");
                        let rid = format!("rId{next_rid}");
                        next_rid += 1;
                        image_rids.insert(img.image_id.clone(), rid.clone());
                        rels.push(RelEntry {
                            id: rid,
                            rel_type: REL_IMAGE,
                            target,
                            external: false,
                        });
                        media_exts.insert((ext, mime));
                        media_entries.push(MediaEntry {
                            archive_path,
                            ext,
                            mime,
                            bytes: asset.bytes.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    let content_types_xml = build_content_types_xml(&media_exts);
    let root_rels_xml = build_root_rels_xml();
    let doc_rels_xml = build_document_rels_xml(&rels);
    let styles_xml = build_styles_xml(doc);
    let document_xml = build_document_xml(doc, &hyperlink_rids, &image_rids)?;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let deflated =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        for (name, data) in [
            ("[Content_Types].xml", content_types_xml.as_bytes()),
            ("_rels/.rels", root_rels_xml.as_bytes()),
            ("word/_rels/document.xml.rels", doc_rels_xml.as_bytes()),
            ("word/styles.xml", styles_xml.as_bytes()),
            ("word/document.xml", document_xml.as_slice()),
        ] {
            zip.start_file(name, deflated)
                .with_context(|| format!("failed to add {name} to docx"))?;
            zip.write_all(data)
                .with_context(|| format!("failed to write {name} to docx"))?;
        }

        for media in &media_entries {
            let _ = (media.ext, media.mime);
            zip.start_file(&media.archive_path, stored)
                .with_context(|| format!("failed to add {} to docx", media.archive_path))?;
            zip.write_all(&media.bytes)
                .with_context(|| format!("failed to write {} to docx", media.archive_path))?;
        }

        zip.finish().context("failed to finalize docx ZIP")?;
    }

    Ok(cursor.into_inner())
}

fn build_content_types_xml(media_exts: &HashSet<(&'static str, &'static str)>) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
"#,
    );
    let mut sorted: Vec<_> = media_exts.iter().copied().collect();
    sorted.sort_by_key(|(ext, _)| *ext);
    for (ext, mime) in sorted {
        xml.push_str(&format!(
            "  <Default Extension=\"{ext}\" ContentType=\"{mime}\"/>\n"
        ));
    }
    xml.push_str(
        r#"  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>
"#,
    );
    xml
}

fn build_root_rels_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>
"#
    .to_string()
}

fn build_document_rels_xml(rels: &[RelEntry]) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
"#,
    );
    for r in rels {
        let target_escaped = xml_escape_attr(&r.target);
        if r.external {
            xml.push_str(&format!(
                "  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\" TargetMode=\"External\"/>\n",
                r.id, r.rel_type, target_escaped
            ));
        } else {
            xml.push_str(&format!(
                "  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>\n",
                r.id, r.rel_type, target_escaped
            ));
        }
    }
    xml.push_str("</Relationships>\n");
    xml
}

fn build_styles_xml(doc: &Document) -> String {
    let default_font = xml_escape_attr(if doc.page_setup.default_font.is_empty() {
        "Calibri"
    } else {
        &doc.page_setup.default_font
    });
    let default_sz = ((doc.page_setup.default_font_size * 2.0).round() as u32).max(16);

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W_NS}">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="{default_font}" w:hAnsi="{default_font}" w:cs="{default_font}"/>
        <w:sz w:val="{default_sz}"/>
        <w:szCs w:val="{default_sz}"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:pPr><w:spacing w:after="120" w:line="324" w:lineRule="auto"/></w:pPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Title">
    <w:name w:val="Title"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="52"/><w:szCs w:val="52"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Subtitle">
    <w:name w:val="Subtitle"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="0" w:after="240"/></w:pPr>
    <w:rPr><w:color w:val="555555"/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="320" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="260" w:after="100"/><w:outlineLvl w:val="1"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="32"/><w:szCs w:val="32"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading3">
    <w:name w:val="heading 3"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="27"/><w:szCs w:val="27"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading4">
    <w:name w:val="heading 4"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:before="160" w:after="60"/><w:outlineLvl w:val="3"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Quote">
    <w:name w:val="Quote"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr>
      <w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="6366F1"/></w:pBdr>
      <w:ind w:left="360"/>
    </w:pPr>
    <w:rPr><w:i/><w:color w:val="4B5563"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="CodeBlock">
    <w:name w:val="Code Block"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr>
      <w:shd w:val="clear" w:color="auto" w:fill="F3F4F6"/>
      <w:ind w:left="180" w:right="180"/>
    </w:pPr>
    <w:rPr>
      <w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/>
      <w:sz w:val="21"/>
      <w:szCs w:val="21"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Callout">
    <w:name w:val="Callout"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr>
      <w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="3B82F6"/></w:pBdr>
      <w:shd w:val="clear" w:color="auto" w:fill="EFF6FF"/>
      <w:ind w:left="240" w:right="240"/>
    </w:pPr>
  </w:style>
</w:styles>
"#
    )
}

fn build_document_xml(
    doc: &Document,
    hyperlink_rids: &HashMap<String, String>,
    image_rids: &HashMap<String, String>,
) -> Result<Vec<u8>> {
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer.write_event(Event::Decl(BytesDecl::new(
        "1.0",
        Some("UTF-8"),
        Some("yes"),
    )))?;

    let mut root = BytesStart::new("w:document");
    root.push_attribute(("xmlns:w", W_NS));
    root.push_attribute(("xmlns:r", R_NS));
    root.push_attribute(("xmlns:wp", WP_NS));
    root.push_attribute(("xmlns:a", A_NS));
    root.push_attribute(("xmlns:pic", PIC_NS));
    writer.write_event(Event::Start(root))?;

    writer.write_event(Event::Start(BytesStart::new("w:body")))?;

    let mut drawing_id = 1u32;
    for (idx, block) in doc.blocks.iter().enumerate() {
        match block {
            Block::Paragraph(p) => write_paragraph_xml(&mut writer, doc, idx, p, hyperlink_rids)?,
            Block::Table(t) => write_table_xml(&mut writer, doc, t)?,
            Block::HorizontalRule => write_hr_xml(&mut writer)?,
            Block::PageBreak => write_page_break_xml(&mut writer)?,
            Block::Image(img) => {
                if let (Some(rid), Some(asset)) =
                    (image_rids.get(&img.image_id), doc.images.get(&img.image_id))
                {
                    write_image_xml(
                        &mut writer,
                        doc,
                        img,
                        rid,
                        asset.width,
                        asset.height,
                        drawing_id,
                    )?;
                    drawing_id += 1;
                }
                if !img.caption.is_empty() {
                    let mut cap = ParagraphBlock::new(BlockStyle::Normal, &img.caption);
                    cap.align = img.align;
                    for run in &mut cap.runs {
                        run.format.italic = true;
                    }
                    write_paragraph_xml(&mut writer, doc, idx, &cap, hyperlink_rids)?;
                }
            }
        }
    }

    write_sect_pr(&mut writer, doc)?;

    writer.write_event(Event::End(BytesEnd::new("w:body")))?;
    writer.write_event(Event::End(BytesEnd::new("w:document")))?;

    Ok(writer.into_inner().into_inner())
}

fn write_paragraph_xml<W: Write>(
    w: &mut Writer<W>,
    doc: &Document,
    block_idx: usize,
    p: &ParagraphBlock,
    hyperlink_rids: &HashMap<String, String>,
) -> Result<()> {
    w.write_event(Event::Start(BytesStart::new("w:p")))?;

    // <w:pPr>
    w.write_event(Event::Start(BytesStart::new("w:pPr")))?;

    let style_id = match p.style {
        BlockStyle::Normal => "Normal",
        BlockStyle::Title => "Title",
        BlockStyle::Subtitle => "Subtitle",
        BlockStyle::Heading1 => "Heading1",
        BlockStyle::Heading2 => "Heading2",
        BlockStyle::Heading3 => "Heading3",
        BlockStyle::Heading4 => "Heading4",
        BlockStyle::Quote => "Quote",
        BlockStyle::CodeBlock => "CodeBlock",
        BlockStyle::Callout => "Callout",
    };
    let mut ps = BytesStart::new("w:pStyle");
    ps.push_attribute(("w:val", style_id));
    w.write_event(Event::Empty(ps))?;

    if p.align != TextAlign::Left {
        let mut jc = BytesStart::new("w:jc");
        let val = match p.align {
            TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
            TextAlign::Justify => "both",
        };
        jc.push_attribute(("w:val", val));
        w.write_event(Event::Empty(jc))?;
    }

    let before_twips = pt_to_twips(p.space_before);
    let after_twips = pt_to_twips(p.space_after);
    let line_240 = (p.line_spacing.clamp(0.8, 4.0) * 240.0).round() as u32;
    let before_s = before_twips.to_string();
    let after_s = after_twips.to_string();
    let line_s = line_240.to_string();
    let mut spacing = BytesStart::new("w:spacing");
    spacing.push_attribute(("w:before", before_s.as_str()));
    spacing.push_attribute(("w:after", after_s.as_str()));
    spacing.push_attribute(("w:line", line_s.as_str()));
    spacing.push_attribute(("w:lineRule", "auto"));
    w.write_event(Event::Empty(spacing))?;

    let extra_indent = if p.list != ListKind::None { 1u32 } else { 0u32 };
    let total_indent_twips = (p.indent as u32 + extra_indent) * 360;
    if total_indent_twips > 0 {
        let ind_s = total_indent_twips.to_string();
        let mut ind = BytesStart::new("w:ind");
        ind.push_attribute(("w:left", ind_s.as_str()));
        w.write_event(Event::Empty(ind))?;
    }

    w.write_event(Event::End(BytesEnd::new("w:pPr")))?;

    // Optional list prefix run
    let prefix = match p.list {
        ListKind::None => None,
        ListKind::Bullet => Some("• ".to_string()),
        ListKind::Numbered => Some(format!("{}. ", doc.numbered_list_index(block_idx))),
        ListKind::Checklist { checked: true } => Some("☑ ".to_string()),
        ListKind::Checklist { checked: false } => Some("☐ ".to_string()),
    };
    if let Some(pfx) = prefix {
        write_run_xml(w, &Run::plain(pfx), p.style)?;
    }

    for run in &p.runs {
        if run.text.is_empty() {
            continue;
        }
        if let Some(url) = &run.format.link {
            if let Some(rid) = hyperlink_rids.get(url) {
                let mut hl = BytesStart::new("w:hyperlink");
                hl.push_attribute(("r:id", rid.as_str()));
                w.write_event(Event::Start(hl))?;
                write_run_xml(w, run, p.style)?;
                w.write_event(Event::End(BytesEnd::new("w:hyperlink")))?;
                continue;
            }
        }
        write_run_xml(w, run, p.style)?;
    }

    w.write_event(Event::End(BytesEnd::new("w:p")))?;
    Ok(())
}

fn write_run_xml<W: Write>(w: &mut Writer<W>, run: &Run, block_style: BlockStyle) -> Result<()> {
    let fmt = &run.format;
    w.write_event(Event::Start(BytesStart::new("w:r")))?;

    let has_rpr = fmt.font_family.is_some()
        || fmt.font_size.is_some()
        || fmt.bold
        || fmt.italic
        || fmt.underline
        || fmt.strikethrough
        || fmt.code
        || fmt.superscript
        || fmt.subscript
        || fmt.color.is_some()
        || fmt.highlight.is_some()
        || fmt.link.is_some();

    if has_rpr {
        w.write_event(Event::Start(BytesStart::new("w:rPr")))?;

        let font_opt = if fmt.code {
            Some("Courier New")
        } else {
            fmt.font_family.as_deref()
        };
        if let Some(font) = font_opt {
            let mut rf = BytesStart::new("w:rFonts");
            rf.push_attribute(("w:ascii", font));
            rf.push_attribute(("w:hAnsi", font));
            rf.push_attribute(("w:cs", font));
            w.write_event(Event::Empty(rf))?;
        }

        if fmt.bold {
            w.write_event(Event::Empty(BytesStart::new("w:b")))?;
        }
        if fmt.italic {
            w.write_event(Event::Empty(BytesStart::new("w:i")))?;
        }
        if fmt.underline || fmt.link.is_some() {
            let mut u = BytesStart::new("w:u");
            u.push_attribute(("w:val", "single"));
            w.write_event(Event::Empty(u))?;
        }
        if fmt.strikethrough {
            w.write_event(Event::Empty(BytesStart::new("w:strike")))?;
        }
        if fmt.superscript {
            let mut va = BytesStart::new("w:vertAlign");
            va.push_attribute(("w:val", "superscript"));
            w.write_event(Event::Empty(va))?;
        } else if fmt.subscript {
            let mut va = BytesStart::new("w:vertAlign");
            va.push_attribute(("w:val", "subscript"));
            w.write_event(Event::Empty(va))?;
        }

        if let Some(sz_pt) = fmt.font_size {
            let half_pt = ((sz_pt * 2.0).round() as u32).max(2).to_string();
            let mut sz = BytesStart::new("w:sz");
            sz.push_attribute(("w:val", half_pt.as_str()));
            w.write_event(Event::Empty(sz))?;
            let mut sz_cs = BytesStart::new("w:szCs");
            sz_cs.push_attribute(("w:val", half_pt.as_str()));
            w.write_event(Event::Empty(sz_cs))?;
        }

        if let Some(rgb) = fmt.color {
            let hex = rgba_to_hex(rgb);
            let mut col = BytesStart::new("w:color");
            col.push_attribute(("w:val", hex.as_str()));
            w.write_event(Event::Empty(col))?;
        } else if fmt.link.is_some() {
            let mut col = BytesStart::new("w:color");
            col.push_attribute(("w:val", "2563EB"));
            w.write_event(Event::Empty(col))?;
        }

        if let Some(hl) = fmt.highlight {
            let hex = rgba_to_hex(hl);
            let mut shd = BytesStart::new("w:shd");
            shd.push_attribute(("w:val", "clear"));
            shd.push_attribute(("w:color", "auto"));
            shd.push_attribute(("w:fill", hex.as_str()));
            w.write_event(Event::Empty(shd))?;
        } else if fmt.code && block_style != BlockStyle::CodeBlock {
            let mut shd = BytesStart::new("w:shd");
            shd.push_attribute(("w:val", "clear"));
            shd.push_attribute(("w:color", "auto"));
            shd.push_attribute(("w:fill", "F3F4F6"));
            w.write_event(Event::Empty(shd))?;
        }

        w.write_event(Event::End(BytesEnd::new("w:rPr")))?;
    }

    // Write text with proper handling of newlines and tabs
    let lines: Vec<&str> = run.text.split('\n').collect();
    for (li, line) in lines.iter().enumerate() {
        if li > 0 {
            w.write_event(Event::Empty(BytesStart::new("w:br")))?;
        }
        let segments: Vec<&str> = line.split('\t').collect();
        for (si, seg) in segments.iter().enumerate() {
            if si > 0 {
                w.write_event(Event::Empty(BytesStart::new("w:tab")))?;
            }
            if !seg.is_empty() {
                let mut t = BytesStart::new("w:t");
                t.push_attribute(("xml:space", "preserve"));
                w.write_event(Event::Start(t))?;
                w.write_event(Event::Text(BytesText::new(seg)))?;
                w.write_event(Event::End(BytesEnd::new("w:t")))?;
            }
        }
    }

    w.write_event(Event::End(BytesEnd::new("w:r")))?;
    Ok(())
}

fn write_hr_xml<W: Write>(w: &mut Writer<W>) -> Result<()> {
    w.write_event(Event::Start(BytesStart::new("w:p")))?;
    w.write_event(Event::Start(BytesStart::new("w:pPr")))?;
    w.write_event(Event::Start(BytesStart::new("w:pBdr")))?;
    let mut b = BytesStart::new("w:bottom");
    b.push_attribute(("w:val", "single"));
    b.push_attribute(("w:sz", "6"));
    b.push_attribute(("w:space", "1"));
    b.push_attribute(("w:color", "CCCCCC"));
    w.write_event(Event::Empty(b))?;
    w.write_event(Event::End(BytesEnd::new("w:pBdr")))?;
    w.write_event(Event::End(BytesEnd::new("w:pPr")))?;
    w.write_event(Event::End(BytesEnd::new("w:p")))?;
    Ok(())
}

fn write_page_break_xml<W: Write>(w: &mut Writer<W>) -> Result<()> {
    w.write_event(Event::Start(BytesStart::new("w:p")))?;
    w.write_event(Event::Start(BytesStart::new("w:r")))?;
    let mut br = BytesStart::new("w:br");
    br.push_attribute(("w:type", "page"));
    w.write_event(Event::Empty(br))?;
    w.write_event(Event::End(BytesEnd::new("w:r")))?;
    w.write_event(Event::End(BytesEnd::new("w:p")))?;
    Ok(())
}

fn write_table_xml<W: Write>(w: &mut Writer<W>, doc: &Document, t: &TableBlock) -> Result<()> {
    let cols = t.num_cols();
    if cols == 0 || t.rows.is_empty() {
        return Ok(());
    }

    let total_twips = pt_to_twips(doc.page_setup.content_width_pt()).max(2000);
    let weight_sum: f32 = (0..cols)
        .map(|ci| t.col_weights.get(ci).copied().unwrap_or(1.0).max(0.1))
        .sum();
    let col_twips: Vec<u32> = (0..cols)
        .map(|ci| {
            let wt = t.col_weights.get(ci).copied().unwrap_or(1.0).max(0.1);
            ((wt / weight_sum) * total_twips as f32).round() as u32
        })
        .collect();

    w.write_event(Event::Start(BytesStart::new("w:tbl")))?;

    // <w:tblPr>
    w.write_event(Event::Start(BytesStart::new("w:tblPr")))?;
    let total_s = total_twips.to_string();
    let mut tbl_w = BytesStart::new("w:tblW");
    tbl_w.push_attribute(("w:w", total_s.as_str()));
    tbl_w.push_attribute(("w:type", "dxa"));
    w.write_event(Event::Empty(tbl_w))?;

    w.write_event(Event::Start(BytesStart::new("w:tblBorders")))?;
    for side in [
        "w:top",
        "w:left",
        "w:bottom",
        "w:right",
        "w:insideH",
        "w:insideV",
    ] {
        let mut b = BytesStart::new(side);
        b.push_attribute(("w:val", "single"));
        b.push_attribute(("w:sz", "4"));
        b.push_attribute(("w:space", "0"));
        b.push_attribute(("w:color", "D1D5DB"));
        w.write_event(Event::Empty(b))?;
    }
    w.write_event(Event::End(BytesEnd::new("w:tblBorders")))?;
    w.write_event(Event::End(BytesEnd::new("w:tblPr")))?;

    // <w:tblGrid>
    w.write_event(Event::Start(BytesStart::new("w:tblGrid")))?;
    for &cw in &col_twips {
        let cw_s = cw.to_string();
        let mut gc = BytesStart::new("w:gridCol");
        gc.push_attribute(("w:w", cw_s.as_str()));
        w.write_event(Event::Empty(gc))?;
    }
    w.write_event(Event::End(BytesEnd::new("w:tblGrid")))?;

    // Rows
    for (ri, row) in t.rows.iter().enumerate() {
        w.write_event(Event::Start(BytesStart::new("w:tr")))?;
        if t.header_row && ri == 0 {
            w.write_event(Event::Start(BytesStart::new("w:trPr")))?;
            w.write_event(Event::Empty(BytesStart::new("w:tblHeader")))?;
            w.write_event(Event::End(BytesEnd::new("w:trPr")))?;
        }
        for ci in 0..cols {
            let cell = row.get(ci).cloned().unwrap_or_default();
            w.write_event(Event::Start(BytesStart::new("w:tc")))?;

            w.write_event(Event::Start(BytesStart::new("w:tcPr")))?;
            let cw_s = col_twips[ci].to_string();
            let mut tcw = BytesStart::new("w:tcW");
            tcw.push_attribute(("w:w", cw_s.as_str()));
            tcw.push_attribute(("w:type", "dxa"));
            w.write_event(Event::Empty(tcw))?;

            let bg_hex = cell.bg_color.map(rgba_to_hex).or_else(|| {
                if t.header_row && ri == 0 {
                    Some("F3F4F6".to_string())
                } else {
                    None
                }
            });
            if let Some(fill) = bg_hex {
                let mut shd = BytesStart::new("w:shd");
                shd.push_attribute(("w:val", "clear"));
                shd.push_attribute(("w:color", "auto"));
                shd.push_attribute(("w:fill", fill.as_str()));
                w.write_event(Event::Empty(shd))?;
            }
            w.write_event(Event::End(BytesEnd::new("w:tcPr")))?;

            // Cell paragraph
            w.write_event(Event::Start(BytesStart::new("w:p")))?;
            if cell.align != TextAlign::Left {
                w.write_event(Event::Start(BytesStart::new("w:pPr")))?;
                let mut jc = BytesStart::new("w:jc");
                let val = match cell.align {
                    TextAlign::Left => "left",
                    TextAlign::Center => "center",
                    TextAlign::Right => "right",
                    TextAlign::Justify => "both",
                };
                jc.push_attribute(("w:val", val));
                w.write_event(Event::Empty(jc))?;
                w.write_event(Event::End(BytesEnd::new("w:pPr")))?;
            }
            let fmt = TextFormat {
                bold: cell.bold || (t.header_row && ri == 0),
                ..Default::default()
            };
            write_run_xml(w, &Run::styled(cell.text, fmt), BlockStyle::Normal)?;
            w.write_event(Event::End(BytesEnd::new("w:p")))?;

            w.write_event(Event::End(BytesEnd::new("w:tc")))?;
        }
        w.write_event(Event::End(BytesEnd::new("w:tr")))?;
    }

    w.write_event(Event::End(BytesEnd::new("w:tbl")))?;
    Ok(())
}

fn write_image_xml<W: Write>(
    w: &mut Writer<W>,
    doc: &Document,
    img: &ImageBlock,
    rid: &str,
    nat_w: u32,
    nat_h: u32,
    drawing_id: u32,
) -> Result<()> {
    let target_w_pt = doc.page_setup.content_width_pt() * img.width_fraction.clamp(0.1, 1.0);
    let aspect = (nat_h.max(1) as f32) / (nat_w.max(1) as f32);
    let target_h_pt = (target_w_pt * aspect).min(doc.page_setup.content_height_pt() * 0.85);
    let cx = ((target_w_pt * 12700.0).round() as u64).max(12700).to_string();
    let cy = ((target_h_pt * 12700.0).round() as u64).max(12700).to_string();
    let id_s = drawing_id.to_string();

    w.write_event(Event::Start(BytesStart::new("w:p")))?;
    w.write_event(Event::Start(BytesStart::new("w:pPr")))?;
    let mut jc = BytesStart::new("w:jc");
    jc.push_attribute((
        "w:val",
        match img.align {
            TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
            TextAlign::Justify => "center",
        },
    ));
    w.write_event(Event::Empty(jc))?;
    w.write_event(Event::End(BytesEnd::new("w:pPr")))?;

    w.write_event(Event::Start(BytesStart::new("w:r")))?;
    w.write_event(Event::Start(BytesStart::new("w:drawing")))?;
    w.write_event(Event::Start(BytesStart::new("wp:inline")))?;

    let mut extent = BytesStart::new("wp:extent");
    extent.push_attribute(("cx", cx.as_str()));
    extent.push_attribute(("cy", cy.as_str()));
    w.write_event(Event::Empty(extent))?;

    let mut doc_pr = BytesStart::new("wp:docPr");
    doc_pr.push_attribute(("id", id_s.as_str()));
    doc_pr.push_attribute(("name", if img.caption.is_empty() { "Image" } else { img.caption.as_str() }));
    w.write_event(Event::Empty(doc_pr))?;

    w.write_event(Event::Start(BytesStart::new("a:graphic")))?;
    let mut gd = BytesStart::new("a:graphicData");
    gd.push_attribute(("uri", PIC_NS));
    w.write_event(Event::Start(gd))?;
    w.write_event(Event::Start(BytesStart::new("pic:pic")))?;

    w.write_event(Event::Start(BytesStart::new("pic:nvPicPr")))?;
    let mut cnv = BytesStart::new("pic:cNvPr");
    cnv.push_attribute(("id", id_s.as_str()));
    cnv.push_attribute(("name", img.image_id.as_str()));
    w.write_event(Event::Empty(cnv))?;
    w.write_event(Event::Empty(BytesStart::new("pic:cNvPicPr")))?;
    w.write_event(Event::End(BytesEnd::new("pic:nvPicPr")))?;

    w.write_event(Event::Start(BytesStart::new("pic:blipFill")))?;
    let mut blip = BytesStart::new("a:blip");
    blip.push_attribute(("r:embed", rid));
    w.write_event(Event::Empty(blip))?;
    w.write_event(Event::Start(BytesStart::new("a:stretch")))?;
    w.write_event(Event::Empty(BytesStart::new("a:fillRect")))?;
    w.write_event(Event::End(BytesEnd::new("a:stretch")))?;
    w.write_event(Event::End(BytesEnd::new("pic:blipFill")))?;

    w.write_event(Event::Start(BytesStart::new("pic:spPr")))?;
    w.write_event(Event::Start(BytesStart::new("a:xfrm")))?;
    let mut off = BytesStart::new("a:off");
    off.push_attribute(("x", "0"));
    off.push_attribute(("y", "0"));
    w.write_event(Event::Empty(off))?;
    let mut ext = BytesStart::new("a:ext");
    ext.push_attribute(("cx", cx.as_str()));
    ext.push_attribute(("cy", cy.as_str()));
    w.write_event(Event::Empty(ext))?;
    w.write_event(Event::End(BytesEnd::new("a:xfrm")))?;
    let mut prst = BytesStart::new("a:prstGeom");
    prst.push_attribute(("prst", "rect"));
    w.write_event(Event::Start(prst))?;
    w.write_event(Event::Empty(BytesStart::new("a:avLst")))?;
    w.write_event(Event::End(BytesEnd::new("a:prstGeom")))?;
    w.write_event(Event::End(BytesEnd::new("pic:spPr")))?;

    w.write_event(Event::End(BytesEnd::new("pic:pic")))?;
    w.write_event(Event::End(BytesEnd::new("a:graphicData")))?;
    w.write_event(Event::End(BytesEnd::new("a:graphic")))?;
    w.write_event(Event::End(BytesEnd::new("wp:inline")))?;
    w.write_event(Event::End(BytesEnd::new("w:drawing")))?;
    w.write_event(Event::End(BytesEnd::new("w:r")))?;
    w.write_event(Event::End(BytesEnd::new("w:p")))?;
    Ok(())
}

fn write_sect_pr<W: Write>(w: &mut Writer<W>, doc: &Document) -> Result<()> {
    let (pw, ph) = doc.page_setup.page_dimensions_pt();
    let pw_twips = pt_to_twips(pw).to_string();
    let ph_twips = pt_to_twips(ph).to_string();
    let mt = pt_to_twips(doc.page_setup.margin_top).to_string();
    let mr = pt_to_twips(doc.page_setup.margin_right).to_string();
    let mb = pt_to_twips(doc.page_setup.margin_bottom).to_string();
    let ml = pt_to_twips(doc.page_setup.margin_left).to_string();

    w.write_event(Event::Start(BytesStart::new("w:sectPr")))?;
    let mut pg_sz = BytesStart::new("w:pgSz");
    pg_sz.push_attribute(("w:w", pw_twips.as_str()));
    pg_sz.push_attribute(("w:h", ph_twips.as_str()));
    if doc.page_setup.orientation == PageOrientation::Landscape {
        pg_sz.push_attribute(("w:orient", "landscape"));
    }
    w.write_event(Event::Empty(pg_sz))?;

    let mut pg_mar = BytesStart::new("w:pgMar");
    pg_mar.push_attribute(("w:top", mt.as_str()));
    pg_mar.push_attribute(("w:right", mr.as_str()));
    pg_mar.push_attribute(("w:bottom", mb.as_str()));
    pg_mar.push_attribute(("w:left", ml.as_str()));
    pg_mar.push_attribute(("w:header", "720"));
    pg_mar.push_attribute(("w:footer", "720"));
    pg_mar.push_attribute(("w:gutter", "0"));
    w.write_event(Event::Empty(pg_mar))?;
    w.write_event(Event::End(BytesEnd::new("w:sectPr")))?;
    Ok(())
}

// ============================================================================
// OOXML `.docx` Reader
// ============================================================================

/// Parse an OOXML `.docx` archive from bytes into a [`Document`].
pub fn from_docx_bytes(bytes: &[u8]) -> Result<Document> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("failed to open .docx ZIP archive")?;

    // Read relationships (hyperlinks + images) if available.
    let rels = read_rels_map(&mut archive);

    // Read word/document.xml
    let mut doc_xml = String::new();
    {
        let mut entry = archive
            .by_name("word/document.xml")
            .context("missing word/document.xml inside .docx archive")?;
        entry
            .read_to_string(&mut doc_xml)
            .context("failed to read word/document.xml")?;
    }

    let mut doc = Document::new_blank();
    doc.blocks.clear();

    // Preload media files referenced by image rels.
    let mut media_blobs: HashMap<String, (String, Vec<u8>)> = HashMap::new();
    for (rid, (rel_type, target)) in &rels {
        if rel_type.ends_with("/image") {
            let clean_target = target.trim_start_matches('/');
            let zip_path = if clean_target.starts_with("word/") {
                clean_target.to_string()
            } else {
                format!("word/{clean_target}")
            };
            if let Ok(mut entry) = archive.by_name(&zip_path) {
                let mut data = Vec::new();
                if entry.read_to_end(&mut data).is_ok() {
                    let name = Path::new(clean_target)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image.png")
                        .to_string();
                    media_blobs.insert(rid.clone(), (name, data));
                }
            }
        }
    }

    parse_document_xml(&doc_xml, &rels, &media_blobs, &mut doc)?;
    doc.ensure_non_empty();
    Ok(doc)
}

fn read_rels_map(archive: &mut ZipArchive<Cursor<&[u8]>>) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    let mut xml = String::new();
    if let Ok(mut entry) = archive.by_name("word/_rels/document.xml.rels") {
        if entry.read_to_string(&mut xml).is_err() {
            return map;
        }
    } else {
        return map;
    }

    let mut reader = Reader::from_str(&xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if local_name_str(e.local_name().as_ref()) == "Relationship" {
                    let mut id = None;
                    let mut ty = None;
                    let mut target = None;
                    for attr in e.attributes().flatten() {
                        let kname = attr.key.local_name();
                        let k = local_name_str(kname.as_ref());
                        let v = attr
                            .normalized_value(XmlVersion::Implicit1_0)
                            .unwrap_or_default()
                            .into_owned();
                        match k {
                            "Id" => id = Some(v),
                            "Type" => ty = Some(v),
                            "Target" => target = Some(v),
                            _ => {}
                        }
                    }
                    if let (Some(id), Some(ty), Some(target)) = (id, ty, target) {
                        map.insert(id, (ty, target));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    map
}

#[derive(Default)]
struct ParaBuilder {
    para: ParagraphBlock,
    has_bottom_border: bool,
    has_num_pr: bool,
    page_breaks_before_end: usize,
    embedded_image_rids: Vec<String>,
}

#[derive(Default)]
struct TableBuilder {
    rows: Vec<Vec<TableCell>>,
    current_row: Vec<TableCell>,
    in_row: bool,
    in_cell: bool,
    current_cell: TableCell,
    current_cell_parts: Vec<String>,
    header_row: bool,
}

fn parse_document_xml(
    xml: &str,
    rels: &HashMap<String, (String, String)>,
    media_blobs: &HashMap<String, (String, Vec<u8>)>,
    doc: &mut Document,
) -> Result<()> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();

    let mut in_body = false;
    let mut in_p = false;
    let mut in_ppr = false;
    let mut in_pbdr = false;
    let mut in_num_pr = false;
    let mut in_r = false;
    let mut in_rpr = false;
    let mut in_t = false;
    let mut in_tcpr = false;
    let mut in_trpr = false;
    let mut in_sect_pr = false;

    let mut active_hyperlink: Option<String> = None;
    let mut cur_para = ParaBuilder::default();
    let mut cur_run_fmt = TextFormat::default();
    let mut cur_run_text = String::new();
    let mut cur_table: Option<TableBuilder> = None;
    let mut table_depth = 0usize;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let lname = e.local_name();
                let name = local_name_str(lname.as_ref());
                match name {
                    "body" => in_body = true,
                    "sectPr" if in_body => in_sect_pr = true,
                    "tbl" if in_body => {
                        table_depth += 1;
                        if table_depth == 1 {
                            cur_table = Some(TableBuilder::default());
                        }
                    }
                    "tr" if table_depth == 1 => {
                        if let Some(tb) = cur_table.as_mut() {
                            tb.in_row = true;
                            tb.current_row.clear();
                        }
                    }
                    "trPr" if table_depth == 1 => in_trpr = true,
                    "tc" if table_depth == 1 => {
                        if let Some(tb) = cur_table.as_mut() {
                            tb.in_cell = true;
                            tb.current_cell = TableCell::default();
                            tb.current_cell_parts.clear();
                        }
                    }
                    "tcPr" if table_depth == 1 => in_tcpr = true,
                    "p" if in_body => {
                        in_p = true;
                        cur_para = ParaBuilder::default();
                        cur_para.para.runs.clear();
                    }
                    "pPr" if in_p => in_ppr = true,
                    "pBdr" if in_ppr => in_pbdr = true,
                    "numPr" if in_ppr => {
                        in_num_pr = true;
                        cur_para.has_num_pr = true;
                    }
                    "hyperlink" if in_p => {
                        if let Some(rid) = get_attr(&e, "id") {
                            if let Some((_, target)) = rels.get(&rid) {
                                active_hyperlink = Some(target.clone());
                            }
                        }
                    }
                    "r" if in_p => {
                        in_r = true;
                        cur_run_fmt = TextFormat::default();
                        cur_run_fmt.link = active_hyperlink.clone();
                        cur_run_text.clear();
                    }
                    "rPr" if in_r => in_rpr = true,
                    "t" if in_r => in_t = true,
                    _ => {
                        handle_empty_or_start_props(
                            name,
                            &e,
                            in_ppr,
                            in_pbdr,
                            in_num_pr,
                            in_rpr,
                            in_r,
                            in_tcpr,
                            in_trpr,
                            in_sect_pr,
                            &mut cur_para,
                            &mut cur_run_fmt,
                            &mut cur_run_text,
                            &mut cur_table,
                            doc,
                        );
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let lname = e.local_name();
                let name = local_name_str(lname.as_ref());
                handle_empty_or_start_props(
                    name,
                    &e,
                    in_ppr,
                    in_pbdr,
                    in_num_pr,
                    in_rpr,
                    in_r,
                    in_tcpr,
                    in_trpr,
                    in_sect_pr,
                    &mut cur_para,
                    &mut cur_run_fmt,
                    &mut cur_run_text,
                    &mut cur_table,
                    doc,
                );
            }
            Ok(Event::Text(e)) => {
                if in_t {
                    if let Ok(txt) = e.xml10_content() {
                        cur_run_text.push_str(&txt);
                    }
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_t {
                    if let Ok(Some(ch)) = e.resolve_char_ref() {
                        cur_run_text.push(ch);
                    } else if let Ok(name) = e.decode() {
                        cur_run_text.push_str(resolve_xml_entity(&name));
                    }
                }
            }
            Ok(Event::End(e)) => {
                let lname = e.local_name();
                let name = local_name_str(lname.as_ref());
                match name {
                    "body" => in_body = false,
                    "sectPr" => in_sect_pr = false,
                    "t" => in_t = false,
                    "rPr" => in_rpr = false,
                    "r" if in_r => {
                        if !cur_run_text.is_empty() {
                            cur_para.para.runs.push(Run::styled(
                                std::mem::take(&mut cur_run_text),
                                cur_run_fmt.clone(),
                            ));
                        }
                        in_r = false;
                    }
                    "hyperlink" => active_hyperlink = None,
                    "numPr" => in_num_pr = false,
                    "pBdr" => in_pbdr = false,
                    "pPr" => in_ppr = false,
                    "p" if in_p => {
                        in_p = false;
                        if table_depth == 1 {
                            if let Some(tb) = cur_table.as_mut() {
                                if tb.in_cell {
                                    let text = cur_para.para.plain_text();
                                    if !text.is_empty() || tb.current_cell_parts.is_empty() {
                                        tb.current_cell_parts.push(text);
                                    }
                                    if cur_para.para.align != TextAlign::Left {
                                        tb.current_cell.align = cur_para.para.align;
                                    }
                                    if cur_para.para.runs.iter().any(|r| r.format.bold) {
                                        tb.current_cell.bold = true;
                                    }
                                }
                            }
                        } else {
                            finalize_body_paragraph(
                                std::mem::take(&mut cur_para),
                                media_blobs,
                                doc,
                            );
                        }
                    }
                    "tcPr" => in_tcpr = false,
                    "trPr" => in_trpr = false,
                    "tc" if table_depth == 1 => {
                        if let Some(tb) = cur_table.as_mut() {
                            tb.current_cell.text = tb.current_cell_parts.join("\n");
                            tb.current_row.push(std::mem::take(&mut tb.current_cell));
                            tb.current_cell_parts.clear();
                            tb.in_cell = false;
                        }
                    }
                    "tr" if table_depth == 1 => {
                        if let Some(tb) = cur_table.as_mut() {
                            if !tb.current_row.is_empty() {
                                tb.rows.push(std::mem::take(&mut tb.current_row));
                            }
                            tb.in_row = false;
                        }
                    }
                    "tbl" if table_depth > 0 => {
                        if table_depth == 1 {
                            if let Some(tb) = cur_table.take() {
                                if !tb.rows.is_empty() {
                                    let max_cols =
                                        tb.rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                                    let mut rows = tb.rows;
                                    for row in &mut rows {
                                        while row.len() < max_cols {
                                            row.push(TableCell::default());
                                        }
                                    }
                                    let header_row = tb.header_row
                                        || rows
                                            .first()
                                            .is_some_and(|r| r.iter().all(|c| c.bold) && rows.len() > 1);
                                    doc.blocks.push(Block::Table(TableBlock {
                                        rows,
                                        header_row,
                                        col_weights: vec![1.0; max_cols],
                                    }));
                                }
                            }
                        }
                        table_depth -= 1;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(anyhow::anyhow!("invalid word/document.xml: {err}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn handle_empty_or_start_props(
    name: &str,
    e: &BytesStart<'_>,
    in_ppr: bool,
    in_pbdr: bool,
    in_num_pr: bool,
    in_rpr: bool,
    in_r: bool,
    in_tcpr: bool,
    in_trpr: bool,
    in_sect_pr: bool,
    cur_para: &mut ParaBuilder,
    cur_run_fmt: &mut TextFormat,
    cur_run_text: &mut String,
    cur_table: &mut Option<TableBuilder>,
    doc: &mut Document,
) {
    if in_sect_pr {
        match name {
            "pgSz" => {
                let w_twips = get_attr(e, "w").and_then(|s| s.parse::<f32>().ok());
                let h_twips = get_attr(e, "h").and_then(|s| s.parse::<f32>().ok());
                let orient = get_attr(e, "orient");
                if let (Some(wt), Some(ht)) = (w_twips, h_twips) {
                    let w_pt = wt / 20.0;
                    let h_pt = ht / 20.0;
                    let is_landscape = orient.as_deref() == Some("landscape") || w_pt > h_pt;
                    doc.page_setup.orientation = if is_landscape {
                        PageOrientation::Landscape
                    } else {
                        PageOrientation::Portrait
                    };
                    let (pw, ph) = if is_landscape { (h_pt, w_pt) } else { (w_pt, h_pt) };
                    doc.page_setup.size = closest_page_size(pw, ph);
                }
            }
            "pgMar" => {
                if let Some(v) = get_attr(e, "top").and_then(|s| s.parse::<f32>().ok()) {
                    doc.page_setup.margin_top = (v / 20.0).clamp(18.0, 216.0);
                }
                if let Some(v) = get_attr(e, "bottom").and_then(|s| s.parse::<f32>().ok()) {
                    doc.page_setup.margin_bottom = (v / 20.0).clamp(18.0, 216.0);
                }
                if let Some(v) = get_attr(e, "left").and_then(|s| s.parse::<f32>().ok()) {
                    doc.page_setup.margin_left = (v / 20.0).clamp(18.0, 216.0);
                }
                if let Some(v) = get_attr(e, "right").and_then(|s| s.parse::<f32>().ok()) {
                    doc.page_setup.margin_right = (v / 20.0).clamp(18.0, 216.0);
                }
            }
            _ => {}
        }
        return;
    }

    if in_trpr && name == "tblHeader" {
        if let Some(tb) = cur_table.as_mut() {
            tb.header_row = true;
        }
        return;
    }

    if in_tcpr && name == "shd" {
        if let Some(tb) = cur_table.as_mut() {
            if let Some(fill) = get_attr(e, "fill") {
                if let Some(rgba) = parse_hex_color(&fill) {
                    tb.current_cell.bg_color = Some(rgba);
                }
            }
        }
        return;
    }

    if in_ppr {
        if in_pbdr && name == "bottom" {
            let val = get_attr(e, "val").unwrap_or_default();
            if !val.eq_ignore_ascii_case("none") && !val.eq_ignore_ascii_case("nil") {
                cur_para.has_bottom_border = true;
            }
            return;
        }
        if in_num_pr {
            if name == "ilvl" {
                if let Some(lvl) = get_attr(e, "val").and_then(|s| s.parse::<u8>().ok()) {
                    cur_para.para.indent = lvl.min(6);
                }
            } else if name == "numId" && cur_para.para.list == ListKind::None {
                cur_para.para.list = ListKind::Bullet;
            }
            return;
        }
        match name {
            "pStyle" => {
                if let Some(val) = get_attr(e, "val") {
                    let style = map_docx_style(&val);
                    let (before, after) = style.default_spacing();
                    cur_para.para.style = style;
                    cur_para.para.space_before = before;
                    cur_para.para.space_after = after;
                }
            }
            "jc" => {
                if let Some(val) = get_attr(e, "val") {
                    cur_para.para.align = match val.to_ascii_lowercase().as_str() {
                        "center" => TextAlign::Center,
                        "right" | "end" => TextAlign::Right,
                        "both" | "distribute" => TextAlign::Justify,
                        _ => TextAlign::Left,
                    };
                }
            }
            "ind" => {
                if let Some(left) = get_attr(e, "left").and_then(|s| s.parse::<u32>().ok()) {
                    cur_para.para.indent = ((left / 360) as u8).min(6);
                }
            }
            "spacing" => {
                if let Some(b) = get_attr(e, "before").and_then(|s| s.parse::<f32>().ok()) {
                    cur_para.para.space_before = (b / 20.0).clamp(0.0, 120.0);
                }
                if let Some(a) = get_attr(e, "after").and_then(|s| s.parse::<f32>().ok()) {
                    cur_para.para.space_after = (a / 20.0).clamp(0.0, 120.0);
                }
                if let Some(l) = get_attr(e, "line").and_then(|s| s.parse::<f32>().ok()) {
                    if get_attr(e, "lineRule").as_deref() != Some("exact") {
                        cur_para.para.line_spacing = (l / 240.0).clamp(0.8, 3.0);
                    }
                }
            }
            _ => {}
        }
        return;
    }

    if in_rpr {
        match name {
            "b" => cur_run_fmt.bold = attr_bool_enabled(e),
            "i" => cur_run_fmt.italic = attr_bool_enabled(e),
            "u" => {
                let val = get_attr(e, "val").unwrap_or_else(|| "single".to_string());
                cur_run_fmt.underline = !val.eq_ignore_ascii_case("none");
            }
            "strike" | "dstrike" => cur_run_fmt.strikethrough = attr_bool_enabled(e),
            "sz" => {
                if let Some(half_pt) = get_attr(e, "val").and_then(|s| s.parse::<f32>().ok()) {
                    if half_pt > 0.0 {
                        cur_run_fmt.font_size = Some(half_pt / 2.0);
                    }
                }
            }
            "color" => {
                if let Some(val) = get_attr(e, "val") {
                    if let Some(rgba) = parse_hex_color(&val) {
                        cur_run_fmt.color = Some(rgba);
                    }
                }
            }
            "shd" => {
                if let Some(fill) = get_attr(e, "fill") {
                    if let Some(rgba) = parse_hex_color(&fill) {
                        cur_run_fmt.highlight = Some(rgba);
                    }
                }
            }
            "highlight" => {
                if let Some(val) = get_attr(e, "val") {
                    if let Some(rgba) = parse_docx_highlight_color(&val) {
                        cur_run_fmt.highlight = Some(rgba);
                    }
                }
            }
            "rFonts" => {
                if let Some(font) = get_attr(e, "ascii")
                    .or_else(|| get_attr(e, "hAnsi"))
                    .or_else(|| get_attr(e, "cs"))
                {
                    if !font.is_empty() {
                        cur_run_fmt.font_family = Some(font);
                    }
                }
            }
            "vertAlign" => {
                if let Some(val) = get_attr(e, "val") {
                    match val.as_str() {
                        "superscript" => cur_run_fmt.superscript = true,
                        "subscript" => cur_run_fmt.subscript = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        return;
    }

    if in_r {
        match name {
            "tab" => cur_run_text.push('\t'),
            "br" => {
                if get_attr(e, "type").as_deref() == Some("page") {
                    cur_para.page_breaks_before_end += 1;
                } else {
                    cur_run_text.push('\n');
                }
            }
            "blip" => {
                if let Some(rid) = get_attr(e, "embed") {
                    cur_para.embedded_image_rids.push(rid);
                }
            }
            _ => {}
        }
    }
}

fn finalize_body_paragraph(
    mut pb: ParaBuilder,
    media_blobs: &HashMap<String, (String, Vec<u8>)>,
    doc: &mut Document,
) {
    // Emit embedded images first
    for rid in &pb.embedded_image_rids {
        if let Some((name, data)) = media_blobs.get(rid) {
            if let Ok(image_id) = doc.add_image_bytes(name.clone(), data.clone()) {
                doc.blocks.push(Block::Image(ImageBlock {
                    image_id,
                    width_fraction: 0.75,
                    align: pb.para.align,
                    caption: String::new(),
                }));
            }
        }
    }

    let plain = pb.para.plain_text();
    let is_empty_text = plain.trim().is_empty();

    if is_empty_text && pb.has_bottom_border {
        doc.blocks.push(Block::HorizontalRule);
    } else if is_empty_text && pb.page_breaks_before_end > 0 {
        for _ in 0..pb.page_breaks_before_end {
            doc.blocks.push(Block::PageBreak);
        }
        return;
    } else if !is_empty_text || pb.embedded_image_rids.is_empty() {
        // Detect list markers written as prefix runs when <w:numPr> is absent.
        if !pb.has_num_pr && pb.para.list == ListKind::None {
            detect_and_strip_list_prefix(&mut pb.para);
        }
        pb.para.normalize_runs();
        doc.blocks.push(Block::Paragraph(pb.para));
    }

    for _ in 0..pb.page_breaks_before_end {
        doc.blocks.push(Block::PageBreak);
    }
}

fn detect_and_strip_list_prefix(p: &mut ParagraphBlock) {
    let Some(first) = p.runs.first_mut() else {
        return;
    };
    if let Some(rest) = first.text.strip_prefix("• ") {
        first.text = rest.to_string();
        p.list = ListKind::Bullet;
        p.indent = p.indent.saturating_sub(1);
    } else if let Some(rest) = first.text.strip_prefix("☑ ") {
        first.text = rest.to_string();
        p.list = ListKind::Checklist { checked: true };
        p.indent = p.indent.saturating_sub(1);
    } else if let Some(rest) = first.text.strip_prefix("☐ ") {
        first.text = rest.to_string();
        p.list = ListKind::Checklist { checked: false };
        p.indent = p.indent.saturating_sub(1);
    } else {
        let digits = first.text.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && digits <= 5 {
            if let Some(rest) = first.text[digits..].strip_prefix(". ") {
                first.text = rest.to_string();
                p.list = ListKind::Numbered;
                p.indent = p.indent.saturating_sub(1);
            }
        }
    }
}

fn map_docx_style(val: &str) -> BlockStyle {
    let clean: String = val
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match clean.as_str() {
        "title" => BlockStyle::Title,
        "subtitle" => BlockStyle::Subtitle,
        "heading1" | "h1" => BlockStyle::Heading1,
        "heading2" | "h2" => BlockStyle::Heading2,
        "heading3" | "h3" => BlockStyle::Heading3,
        "heading4" | "heading5" | "heading6" | "h4" => BlockStyle::Heading4,
        "quote" | "intensequote" | "blockquote" => BlockStyle::Quote,
        "codeblock" | "code" | "verbatim" | "preformattedtext" => BlockStyle::CodeBlock,
        "callout" => BlockStyle::Callout,
        _ => BlockStyle::Normal,
    }
}

fn attr_bool_enabled(e: &BytesStart<'_>) -> bool {
    match get_attr(e, "val") {
        None => true,
        Some(v) => !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "off"),
    }
}

fn get_attr(e: &BytesStart<'_>, local: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        let kname = attr.key.local_name();
        if local_name_str(kname.as_ref()) == local {
            return attr
                .normalized_value(XmlVersion::Implicit1_0)
                .ok()
                .map(|c| c.into_owned());
        }
    }
    None
}

fn local_name_str(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap_or("")
}

fn resolve_xml_entity(name: &str) -> &str {
    match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00A0}",
        _ => "",
    }
}

fn pt_to_twips(pt: f32) -> u32 {
    (pt.max(0.0) * 20.0).round() as u32
}

fn rgba_to_hex(c: Rgba) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn parse_hex_color(s: &str) -> Option<Rgba> {
    let trimmed = s.trim().trim_start_matches('#');
    if trimmed.len() != 6 || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some([r, g, b, 255])
}

fn parse_docx_highlight_color(name: &str) -> Option<Rgba> {
    match name.to_ascii_lowercase().as_str() {
        "yellow" => Some([254, 240, 138, 255]),
        "green" => Some([187, 247, 208, 255]),
        "cyan" => Some([165, 243, 252, 255]),
        "magenta" => Some([245, 208, 254, 255]),
        "blue" => Some([191, 219, 254, 255]),
        "red" => Some([254, 202, 202, 255]),
        "lightgray" | "light_gray" => Some([229, 231, 235, 255]),
        "darkgray" | "dark_gray" => Some([156, 163, 175, 255]),
        other => parse_hex_color(other),
    }
}

fn closest_page_size(pw: f32, ph: f32) -> PageSize {
    let mut best = PageSize::Letter;
    let mut best_dist = f32::MAX;
    for sz in PageSize::ALL {
        let (sw, sh) = sz.portrait_pt();
        let d = (sw - pw).abs() + (sh - ph).abs();
        if d < best_dist {
            best_dist = d;
            best = sz;
        }
    }
    best
}

fn media_type_for_mime(mime: &str) -> (&'static str, &'static str) {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => ("jpeg", "image/jpeg"),
        "image/webp" => ("webp", "image/webp"),
        "image/gif" => ("gif", "image/gif"),
        "image/bmp" => ("bmp", "image/bmp"),
        _ => ("png", "image/png"),
    }
}

fn xml_escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_roundtrip_styles_formatting_tables_and_page_setup() {
        let mut doc = Document::new_blank();
        doc.page_setup.size = PageSize::A4;
        doc.page_setup.orientation = PageOrientation::Landscape;
        doc.page_setup.margin_top = 54.0;
        doc.page_setup.margin_left = 60.0;

        let mut centered = ParagraphBlock::with_runs(
            BlockStyle::Normal,
            vec![
                Run::plain("Plain "),
                Run::styled(
                    "Bold & Red",
                    TextFormat {
                        bold: true,
                        italic: true,
                        underline: true,
                        strikethrough: true,
                        font_size: Some(14.0),
                        font_family: Some("Georgia".to_string()),
                        color: Some([200, 30, 40, 255]),
                        highlight: Some([255, 245, 157, 255]),
                        ..Default::default()
                    },
                ),
                Run::plain(" "),
                Run::styled(
                    "Link",
                    TextFormat {
                        link: Some("https://example.org".to_string()),
                        ..Default::default()
                    },
                ),
            ],
        );
        centered.align = TextAlign::Center;

        let mut bullet = ParagraphBlock::new(BlockStyle::Normal, "Bullet item");
        bullet.list = ListKind::Bullet;

        let mut check = ParagraphBlock::new(BlockStyle::Normal, "Shipped");
        check.list = ListKind::Checklist { checked: true };

        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Title, "Annual Review")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Heading1, "Summary")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Quote, "Stay curious.")),
            Block::Paragraph(ParagraphBlock::new(BlockStyle::CodeBlock, "let x = 42;")),
            Block::Paragraph(centered),
            Block::Paragraph(bullet),
            Block::Paragraph(check),
            Block::HorizontalRule,
            Block::PageBreak,
            Block::Table(TableBlock::new(2, 2, true)),
        ];

        let bytes = to_docx_bytes(&doc).unwrap();
        let loaded = from_docx_bytes(&bytes).unwrap();

        assert_eq!(loaded.page_setup.size, PageSize::A4);
        assert_eq!(loaded.page_setup.orientation, PageOrientation::Landscape);
        assert!((loaded.page_setup.margin_top - 54.0).abs() < 1.0);
        assert!((loaded.page_setup.margin_left - 60.0).abs() < 1.0);

        assert_eq!(loaded.blocks[0].as_paragraph().unwrap().style, BlockStyle::Title);
        assert_eq!(loaded.blocks[0].plain_text(), "Annual Review");
        assert_eq!(loaded.blocks[1].as_paragraph().unwrap().style, BlockStyle::Heading1);
        assert_eq!(loaded.blocks[2].as_paragraph().unwrap().style, BlockStyle::Quote);
        assert_eq!(loaded.blocks[3].as_paragraph().unwrap().style, BlockStyle::CodeBlock);

        let p4 = loaded.blocks[4].as_paragraph().unwrap();
        assert_eq!(p4.align, TextAlign::Center);
        let styled = p4.runs.iter().find(|r| r.text == "Bold & Red").unwrap();
        assert!(styled.format.bold);
        assert!(styled.format.italic);
        assert!(styled.format.underline);
        assert!(styled.format.strikethrough);
        assert_eq!(styled.format.font_size, Some(14.0));
        assert_eq!(styled.format.font_family.as_deref(), Some("Georgia"));
        assert_eq!(styled.format.color, Some([200, 30, 40, 255]));
        assert_eq!(styled.format.highlight, Some([255, 245, 157, 255]));
        let link = p4.runs.iter().find(|r| r.text == "Link").unwrap();
        assert_eq!(link.format.link.as_deref(), Some("https://example.org"));

        assert_eq!(loaded.blocks[5].as_paragraph().unwrap().list, ListKind::Bullet);
        assert_eq!(
            loaded.blocks[6].as_paragraph().unwrap().list,
            ListKind::Checklist { checked: true }
        );
        assert!(matches!(loaded.blocks[7], Block::HorizontalRule));
        assert!(matches!(loaded.blocks[8], Block::PageBreak));
        match &loaded.blocks[9] {
            Block::Table(t) => {
                assert_eq!(t.num_rows(), 2);
                assert_eq!(t.num_cols(), 2);
                assert_eq!(t.rows[0][0].text, "Column 1");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn docx_embedded_image_roundtrip() {
        let mut doc = Document::new_blank();
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([220, 60, 40]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let id = doc.add_image_bytes("red.png".to_string(), png).unwrap();
        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Normal, "Before image")),
            Block::Image(ImageBlock {
                image_id: id,
                width_fraction: 0.5,
                align: TextAlign::Center,
                caption: String::new(),
            }),
        ];

        let bytes = to_docx_bytes(&doc).unwrap();
        let loaded = from_docx_bytes(&bytes).unwrap();
        assert_eq!(loaded.images.len(), 1);
        assert!(loaded.blocks.iter().any(|b| matches!(b, Block::Image(_))));
    }
}
