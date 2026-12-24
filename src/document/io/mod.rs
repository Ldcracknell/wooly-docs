//! Document file I/O: native `.wdoc`, Markdown, OOXML `.docx`, HTML, PDF, and plain text.

pub mod docx;
pub mod html;
pub mod markdown;
pub mod pdf;
pub mod wdoc;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

use super::{Block, Document};

/// Supported document export formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Wdoc,
    Markdown,
    Docx,
    Html,
    Pdf,
    PlainText,
}

impl ExportFormat {
    pub const ALL: [Self; 6] = [
        Self::Wdoc,
        Self::Markdown,
        Self::Docx,
        Self::Html,
        Self::Pdf,
        Self::PlainText,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wdoc => "Wooly Document (.wdoc)",
            Self::Markdown => "Markdown (.md)",
            Self::Docx => "Word Document (.docx)",
            Self::Html => "HTML Web Page (.html)",
            Self::Pdf => "PDF Document (.pdf)",
            Self::PlainText => "Plain Text (.txt)",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Wdoc => "wdoc",
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::PlainText => "txt",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Wdoc => "Native Wooly Docs archive preserving all styles, images, comments, and page setup.",
            Self::Markdown => "Portable GitHub-Flavored Markdown with headings, lists, code fences, and tables.",
            Self::Docx => "Microsoft Word OOXML document compatible with Word, LibreOffice, and Google Docs.",
            Self::Html => "Self-contained HTML5 document with print-ready typography and embedded images.",
            Self::Pdf => "Paginated PDF 1.4 document with standard vector fonts, tables, and page layout.",
            Self::PlainText => "Unformatted UTF-8 plain text.",
        }
    }
}

/// Load a [`Document`] from `path`, dispatching by file extension.
pub fn load_document(path: &Path) -> Result<Document> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let mut doc = match ext.as_str() {
        "wdoc" | "json" => wdoc::load_wdoc(path)?,
        "md" | "markdown" => {
            let text = fs::read_to_string(path)
                .with_context(|| format!("failed to read markdown file {}", path.display()))?;
            markdown::from_markdown(&text)
        }
        "docx" => docx::load_docx(path)?,
        "html" | "htm" => {
            let text = fs::read_to_string(path)
                .with_context(|| format!("failed to read HTML file {}", path.display()))?;
            html::from_html(&text)
        }
        "txt" | _ => {
            let text = fs::read_to_string(path)
                .with_context(|| format!("failed to read text file {}", path.display()))?;
            from_plain_text(&text)
        }
    };

    doc.path = Some(path.to_path_buf());
    if doc.title.trim().is_empty() || doc.title == "Untitled" {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if !stem.trim().is_empty() {
                doc.title = stem.to_string();
            }
        }
    }
    doc.ensure_non_empty();
    Ok(doc)
}

/// Atomically save a [`Document`] to `path`, dispatching format by file extension.
pub fn save_document(doc: &Document, path: &Path) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "wdoc" => export_document(doc, path, ExportFormat::Wdoc),
        "json" => {
            let bytes = serde_json::to_vec_pretty(doc)
                .context("failed to serialize document as JSON")?;
            atomic_write(path, &bytes)
        }
        "md" | "markdown" => export_document(doc, path, ExportFormat::Markdown),
        "docx" => export_document(doc, path, ExportFormat::Docx),
        "html" | "htm" => export_document(doc, path, ExportFormat::Html),
        "pdf" => export_document(doc, path, ExportFormat::Pdf),
        "txt" => export_document(doc, path, ExportFormat::PlainText),
        _ => export_document(doc, path, ExportFormat::Wdoc),
    }
}

/// Atomically export a [`Document`] to `path` using an explicit [`ExportFormat`].
pub fn export_document(doc: &Document, path: &Path, format: ExportFormat) -> Result<()> {
    let bytes = match format {
        ExportFormat::Wdoc => wdoc::save_wdoc_bytes(doc)?,
        ExportFormat::Markdown => markdown::to_markdown(doc).into_bytes(),
        ExportFormat::Docx => docx::to_docx_bytes(doc)?,
        ExportFormat::Html => html::to_html(doc).into_bytes(),
        ExportFormat::Pdf => pdf::to_pdf_bytes(doc)?,
        ExportFormat::PlainText => to_plain_text(doc).into_bytes(),
    };
    atomic_write(path, &bytes)
}

/// Convert a [`Document`] to clean plain text.
pub fn to_plain_text(doc: &Document) -> String {
    let mut parts = Vec::with_capacity(doc.blocks.len());
    for block in &doc.blocks {
        match block {
            Block::Paragraph(p) => parts.push(p.plain_text()),
            Block::Table(t) => {
                let table_str = t
                    .rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|c| c.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                parts.push(table_str);
            }
            Block::Image(img) => {
                if !img.caption.is_empty() {
                    parts.push(img.caption.clone());
                }
            }
            Block::HorizontalRule => parts.push("---".to_string()),
            Block::PageBreak => parts.push("\x0C".to_string()),
        }
    }
    parts.join("\n")
}

/// Import plain text into a [`Document`], one paragraph per line.
pub fn from_plain_text(text: &str) -> Document {
    let mut doc = Document::new_blank();
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    doc.blocks = lines
        .into_iter()
        .map(|line| {
            if line == "\x0C" {
                Block::PageBreak
            } else {
                Block::paragraph(line)
            }
        })
        .collect();
    doc.ensure_non_empty();
    doc
}

/// Write bytes atomically by writing to a sibling temporary file and renaming into place.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create parent directory {}", parent.display())
            })?;
        }
    }

    let tmp_path = sibling_temp_path(path, TMP_COUNTER.fetch_add(1, Ordering::Relaxed));
    let write_res = (|| -> Result<()> {
        let mut file = fs::File::create(&tmp_path)
            .with_context(|| format!("failed to create temp file {}", tmp_path.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("failed to write temp file {}", tmp_path.display()))?;
        let _ = file.sync_all();
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| {
            format!(
                "failed to rename temp file {} to {}",
                tmp_path.display(),
                path.display()
            )
        });
    }

    Ok(())
}

fn sibling_temp_path(path: &Path, seq: u64) -> PathBuf {
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document");
    let tmp_name = format!(".{file_name}.{pid}.{seq}.tmp");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

/// Dependency-free standard base64 encoder.
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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
    out
}

/// Dependency-free standard base64 decoder.
pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{
        BlockStyle, ListKind, ParagraphBlock, Run, TableBlock, TextAlign, TextFormat,
    };

    fn sample_document() -> Document {
        let mut doc = Document::new_blank();
        doc.title = "Roundtrip Sample".to_string();
        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Heading1, "Project Overview")),
            Block::Paragraph(ParagraphBlock::with_runs(
                BlockStyle::Normal,
                vec![
                    Run::plain("Hello "),
                    Run::styled(
                        "bold",
                        TextFormat {
                            bold: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(" and "),
                    Run::styled(
                        "italic",
                        TextFormat {
                            italic: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(" world."),
                ],
            )),
            {
                let mut p = ParagraphBlock::new(BlockStyle::Normal, "First bullet item");
                p.list = ListKind::Bullet;
                Block::Paragraph(p)
            },
            {
                let mut p = ParagraphBlock::new(BlockStyle::Normal, "Checked task");
                p.list = ListKind::Checklist { checked: true };
                Block::Paragraph(p)
            },
            Block::HorizontalRule,
            Block::Table(TableBlock::new(2, 2, true)),
        ];
        doc
    }

    #[test]
    fn export_format_metadata_is_complete() {
        assert_eq!(ExportFormat::ALL.len(), 6);
        for fmt in ExportFormat::ALL {
            assert!(!fmt.label().is_empty());
            assert!(!fmt.extension().is_empty());
            assert!(!fmt.description().is_empty());
        }
    }

    #[test]
    fn save_and_load_dispatch_works_for_all_extensions() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "wooly_docs_io_dispatch_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let doc = sample_document();

        for ext in ["wdoc", "json", "md", "docx", "html", "txt"] {
            let p = tmp_dir.join(format!("test_doc.{ext}"));
            save_document(&doc, &p).unwrap();
            let loaded = load_document(&p).unwrap();
            assert_eq!(loaded.path.as_deref(), Some(p.as_path()));
            assert!(!loaded.blocks.is_empty());
        }

        // PDF save check
        let pdf_path = tmp_dir.join("test_doc.pdf");
        save_document(&doc, &pdf_path).unwrap();
        let pdf_bytes = fs::read(&pdf_path).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));

        // Stem title fallback when loaded document has "Untitled"
        let txt_path = tmp_dir.join("My Great Notes.txt");
        fs::write(&txt_path, "Line one\nLine two").unwrap();
        let loaded_txt = load_document(&txt_path).unwrap();
        assert_eq!(loaded_txt.title, "My Great Notes");
        assert_eq!(loaded_txt.blocks.len(), 2);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn plain_text_roundtrip() {
        let mut doc = Document::new_blank();
        doc.blocks = vec![
            Block::paragraph("Alpha"),
            Block::paragraph("Beta"),
        ];
        let mut t = ParagraphBlock::new(BlockStyle::Normal, "Gamma");
        t.align = TextAlign::Center;
        doc.blocks.push(Block::Paragraph(t));
        let txt = to_plain_text(&doc);
        assert_eq!(txt, "Alpha\nBeta\nGamma");
        let parsed = from_plain_text(&txt);
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.blocks[2].plain_text(), "Gamma");
    }
}
