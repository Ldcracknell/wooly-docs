//! Native `.wdoc` archive format (ZIP containing `document.json` + binary `images/<id>.<ext>`),
//! with seamless fallback for plain JSON `.wdoc` / `.json` documents.

use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::atomic_write;
use crate::document::{Block, DocComment, Document, ImageAsset, PageSetup};

const WDOC_FORMAT_VERSION: u32 = 1;
const DOCUMENT_JSON_ENTRY: &str = "document.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct WdocImageMeta {
    id: String,
    name: String,
    mime: String,
    width: u32,
    height: u32,
    archive_path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct WdocManifest {
    format_version: u32,
    title: String,
    blocks: Vec<Block>,
    page_setup: PageSetup,
    image_metas: Vec<WdocImageMeta>,
    comments: Vec<DocComment>,
    word_goal: u32,
    next_comment_id: u64,
    next_image_id: u64,
}

impl Default for WdocManifest {
    fn default() -> Self {
        Self {
            format_version: WDOC_FORMAT_VERSION,
            title: "Untitled".to_string(),
            blocks: vec![Block::paragraph("")],
            page_setup: PageSetup::default(),
            image_metas: Vec::new(),
            comments: Vec::new(),
            word_goal: 0,
            next_comment_id: 1,
            next_image_id: 1,
        }
    }
}

/// Serialize a [`Document`] into native `.wdoc` ZIP archive bytes.
pub fn save_wdoc_bytes(doc: &Document) -> Result<Vec<u8>> {
    let mut image_metas = Vec::with_capacity(doc.images.len());
    let mut sorted_ids: Vec<&String> = doc.images.keys().collect();
    sorted_ids.sort();

    for id in &sorted_ids {
        if let Some(asset) = doc.images.get(*id) {
            let ext = mime_to_extension(&asset.mime);
            let safe_id = sanitize_id(&asset.id);
            let archive_path = format!("images/{safe_id}.{ext}");
            image_metas.push(WdocImageMeta {
                id: asset.id.clone(),
                name: asset.name.clone(),
                mime: asset.mime.clone(),
                width: asset.width,
                height: asset.height,
                archive_path,
            });
        }
    }

    let manifest = WdocManifest {
        format_version: WDOC_FORMAT_VERSION,
        title: doc.title.clone(),
        blocks: doc.blocks.clone(),
        page_setup: doc.page_setup.clone(),
        image_metas: image_metas.clone(),
        comments: doc.comments.clone(),
        word_goal: doc.word_goal,
        next_comment_id: doc.next_comment_id,
        next_image_id: doc.next_image_id,
    };

    let json_bytes =
        serde_json::to_vec_pretty(&manifest).context("failed to serialize wdoc manifest")?;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let deflated = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored);

        zip.start_file(DOCUMENT_JSON_ENTRY, deflated)
            .context("failed to start document.json in wdoc archive")?;
        zip.write_all(&json_bytes)
            .context("failed to write document.json in wdoc archive")?;

        for meta in &image_metas {
            if let Some(asset) = doc.images.get(&meta.id) {
                zip.start_file(&meta.archive_path, stored).with_context(|| {
                    format!("failed to start {} in wdoc archive", meta.archive_path)
                })?;
                zip.write_all(&asset.bytes).with_context(|| {
                    format!("failed to write {} in wdoc archive", meta.archive_path)
                })?;
            }
        }

        zip.finish().context("failed to finalize wdoc ZIP archive")?;
    }

    Ok(cursor.into_inner())
}

/// Atomically save a [`Document`] as a native `.wdoc` archive on disk.
#[allow(dead_code)]
pub fn save_wdoc(doc: &Document, path: &Path) -> Result<()> {
    let bytes = save_wdoc_bytes(doc)?;
    atomic_write(path, &bytes)
}

/// Load a [`Document`] from raw `.wdoc` bytes (supports both ZIP archive and plain JSON).
pub fn load_wdoc_bytes(bytes: &[u8]) -> Result<Document> {
    if is_zip_bytes(bytes) {
        load_wdoc_zip(bytes)
    } else {
        let mut doc: Document = serde_json::from_slice(bytes)
            .context("failed to parse plain JSON .wdoc document")?;
        doc.ensure_non_empty();
        Ok(doc)
    }
}

/// Load a [`Document`] from a `.wdoc` (or `.json`) file on disk.
pub fn load_wdoc(path: &Path) -> Result<Document> {
    let bytes = fs::read(path)
        .with_context(|| format!("failed to read wdoc file {}", path.display()))?;
    load_wdoc_bytes(&bytes)
        .with_context(|| format!("failed to decode wdoc file {}", path.display()))
}

fn load_wdoc_zip(bytes: &[u8]) -> Result<Document> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("failed to open .wdoc ZIP archive")?;

    let mut json_buf = Vec::new();
    {
        let mut entry = archive
            .by_name(DOCUMENT_JSON_ENTRY)
            .context("missing document.json inside .wdoc archive")?;
        entry
            .read_to_end(&mut json_buf)
            .context("failed to read document.json inside .wdoc archive")?;
    }

    let raw_value: serde_json::Value = serde_json::from_slice(&json_buf)
        .context("invalid JSON in document.json inside .wdoc archive")?;

    if raw_value.get("format_version").is_some() || raw_value.get("image_metas").is_some() {
        let manifest: WdocManifest = serde_json::from_value(raw_value)
            .context("failed to deserialize WdocManifest from document.json")?;

        let mut images = HashMap::with_capacity(manifest.image_metas.len());
        for meta in manifest.image_metas {
            if let Ok(mut img_entry) = archive.by_name(&meta.archive_path) {
                let mut img_bytes = Vec::new();
                img_entry.read_to_end(&mut img_bytes).with_context(|| {
                    format!("failed to read image asset {}", meta.archive_path)
                })?;
                images.insert(
                    meta.id.clone(),
                    ImageAsset {
                        id: meta.id,
                        name: meta.name,
                        mime: meta.mime,
                        width: meta.width,
                        height: meta.height,
                        bytes: img_bytes,
                    },
                );
            }
        }

        let mut doc = Document {
            title: manifest.title,
            path: None,
            blocks: manifest.blocks,
            page_setup: manifest.page_setup,
            images,
            comments: manifest.comments,
            word_goal: manifest.word_goal,
            next_comment_id: manifest.next_comment_id,
            next_image_id: manifest.next_image_id,
        };
        doc.ensure_non_empty();
        Ok(doc)
    } else {
        // Fallback: direct serialized `Document` stored inside `document.json`.
        let mut doc: Document = serde_json::from_value(raw_value)
            .context("failed to deserialize Document from document.json")?;
        doc.ensure_non_empty();
        Ok(doc)
    }
}

fn is_zip_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && bytes[0] == b'P'
        && bytes[1] == b'K'
        && matches!((bytes[2], bytes[3]), (3, 4) | (5, 6) | (7, 8))
}

fn mime_to_extension(mime: &str) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "bin",
    }
}

fn sanitize_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "asset".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{
        BlockStyle, ImageBlock, ListKind, PageOrientation, PageSize, ParagraphBlock, Run,
        TableBlock, TextAlign, TextFormat,
    };

    #[test]
    fn wdoc_zip_roundtrip_preserves_everything_including_binary_images() {
        let mut doc = Document::new_blank();
        doc.title = "Quarterly Report".to_string();
        doc.word_goal = 1500;
        doc.page_setup.size = PageSize::A4;
        doc.page_setup.orientation = PageOrientation::Landscape;
        doc.page_setup.header_text = "Confidential".to_string();
        doc.page_setup.show_header = true;

        doc.images.insert(
            "img_1".to_string(),
            ImageAsset {
                id: "img_1".to_string(),
                name: "chart.png".to_string(),
                mime: "image/png".to_string(),
                width: 64,
                height: 32,
                bytes: vec![137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4],
            },
        );
        doc.next_image_id = 2;

        let mut list_p = ParagraphBlock::new(BlockStyle::Normal, "Action item");
        list_p.list = ListKind::Checklist { checked: true };
        list_p.indent = 1;

        doc.blocks = vec![
            Block::Paragraph(ParagraphBlock::new(BlockStyle::Title, "Q4 Summary")),
            Block::Paragraph(ParagraphBlock::with_runs(
                BlockStyle::Normal,
                vec![
                    Run::plain("Revenue grew "),
                    Run::styled(
                        "24%",
                        TextFormat {
                            bold: true,
                            color: Some([20, 140, 60, 255]),
                            ..Default::default()
                        },
                    ),
                ],
            )),
            Block::Paragraph(list_p),
            Block::Table(TableBlock::new(2, 3, true)),
            Block::Image(ImageBlock {
                image_id: "img_1".to_string(),
                width_fraction: 0.6,
                align: TextAlign::Center,
                caption: "Growth chart".to_string(),
            }),
            Block::HorizontalRule,
            Block::PageBreak,
        ];
        doc.add_comment(1, "Revenue grew 24%".to_string(), "Verify finance sign-off".to_string());

        let bytes = save_wdoc_bytes(&doc).unwrap();
        assert!(is_zip_bytes(&bytes));

        // Verify ZIP contains raw binary image entry rather than base64 JSON bloat.
        let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(archive.by_name("document.json").is_ok());
        assert!(archive.by_name("images/img_1.png").is_ok());

        let loaded = load_wdoc_bytes(&bytes).unwrap();
        assert_eq!(loaded, doc);
    }

    #[test]
    fn wdoc_loads_plain_json_seamlessly() {
        let mut doc = Document::new_blank();
        doc.title = "Plain JSON Doc".to_string();
        doc.blocks = vec![Block::paragraph("Stored as raw JSON")];

        let json_bytes = serde_json::to_vec_pretty(&doc).unwrap();
        let loaded = load_wdoc_bytes(&json_bytes).unwrap();
        assert_eq!(loaded, doc);
    }
}
