//! Crash-recovery autosave persistence for open document tabs.

use crate::document::Document;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const CONFIG_DIR: &str = "wooly-docs";
const RECOVERY_SUBDIR: &str = "recovery";
const MANIFEST_FILE: &str = "manifest.json";
const RECOVERY_EXT: &str = ".wdoc.json";

static MANIFEST_LOCK: Mutex<()> = Mutex::new(());
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Metadata for a single crash-recovery snapshot in `manifest.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryEntry {
    pub tab_id: u64,
    pub file_name: String,
    pub original_path: Option<PathBuf>,
    pub title: String,
}

/// Top-level recovery manifest persisted at `<recovery_dir>/manifest.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryManifest {
    pub entries: Vec<RecoveryEntry>,
}

/// Platform crash-recovery directory (`~/.config/wooly-docs/recovery/` or `%APPDATA%\wooly-docs\recovery\`).
pub fn recovery_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        #[cfg(windows)]
        {
            let base = std::env::var_os("APPDATA")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    let mut h = std::env::var_os("USERPROFILE")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("."));
                    h.push("AppData");
                    h.push("Roaming");
                    h
                });
            return base.join(CONFIG_DIR).join(RECOVERY_SUBDIR);
        }
        #[cfg(not(windows))]
        {
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(".config")
                });
            base.join(CONFIG_DIR).join(RECOVERY_SUBDIR)
        }
    })
    .clone()
}

fn valid_entry_file_name(name: &str) -> bool {
    let p = Path::new(name);
    p.components().count() == 1
        && p.file_name().and_then(|n| n.to_str()) == Some(name)
        && !name.contains("..")
}

fn tab_file_name(tab_id: u64) -> String {
    format!("tab_{tab_id}{RECOVERY_EXT}")
}

fn parse_tab_file_name(name: &str) -> Option<u64> {
    name.strip_prefix("tab_")?
        .strip_suffix(RECOVERY_EXT)?
        .parse()
        .ok()
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("recovery");
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{file_name}.wooly-tmp-{}-{n}", std::process::id()));
    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if std::fs::metadata(path).is_ok_and(|meta| !meta.is_file()) {
            bail!("recovery path {} is not a regular file", path.display());
        }
        std::fs::rename(&tmp, path)?;
        #[cfg(not(windows))]
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_manifest_locked(dir: &Path, manifest: &RecoveryManifest) -> Result<()> {
    let bytes = serde_json::to_vec(manifest).context("failed to serialize recovery manifest")?;
    atomic_write_bytes(&dir.join(MANIFEST_FILE), &bytes)
}

fn rebuild_manifest_after_corruption(dir: &Path, manifest_path: &Path) -> RecoveryManifest {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let backup = dir.join(format!(
        "{MANIFEST_FILE}.corrupt-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::rename(manifest_path, &backup);

    let mut entries = Vec::new();
    if let Ok(items) = std::fs::read_dir(dir) {
        for item in items.flatten() {
            let path = item.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(tab_id) = parse_tab_file_name(name) else {
                continue;
            };
            entries.push(RecoveryEntry {
                tab_id,
                file_name: name.to_string(),
                original_path: None,
                title: format!("Recovered document {tab_id}"),
            });
        }
    }
    entries.sort_by_key(|e| e.tab_id);
    let manifest = RecoveryManifest { entries };
    if !manifest.entries.is_empty() {
        let _ = write_manifest_locked(dir, &manifest);
    }
    manifest
}

fn read_manifest_locked(dir: &Path) -> RecoveryManifest {
    let path = dir.join(MANIFEST_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(m) => m,
            Err(_) => rebuild_manifest_after_corruption(dir, &path),
        },
        Err(_) => RecoveryManifest::default(),
    }
}

/// Load recovery manifest entries from `dir` without decoding document payloads.
pub fn load_manifest(dir: &Path) -> Vec<RecoveryEntry> {
    let mut manifest = {
        let _guard = MANIFEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_manifest_locked(dir)
    };
    manifest
        .entries
        .retain(|e| valid_entry_file_name(&e.file_name));
    manifest.entries
}

/// Serialize `doc` via `serde_json` atomically to `tab_<tab_id>.wdoc.json` and update `manifest.json`.
pub fn save_recovery_tab(dir: &Path, tab_id: u64, doc: &Document) -> Result<()> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("failed to create recovery dir {}", dir.display()))?;

    let file_name = tab_file_name(tab_id);
    let file_path = dir.join(&file_name);
    let payload = serde_json::to_vec(doc).context("failed to serialize recovery document")?;
    atomic_write_bytes(&file_path, &payload)
        .with_context(|| format!("failed to write recovery file {}", file_path.display()))?;

    let _guard = MANIFEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut manifest = read_manifest_locked(dir);
    let entry = RecoveryEntry {
        tab_id,
        file_name,
        original_path: doc.path.clone(),
        title: doc.title.clone(),
    };
    let unchanged = match manifest.entries.iter_mut().find(|e| e.tab_id == tab_id) {
        Some(existing) => {
            let same = *existing == entry;
            if !same {
                *existing = entry;
            }
            same
        }
        None => {
            manifest.entries.push(entry);
            false
        }
    };
    if !unchanged {
        write_manifest_locked(dir, &manifest)?;
    }
    Ok(())
}

/// Remove the recovery file and manifest entry for `tab_id`.
pub fn remove_recovery_tab(dir: &Path, tab_id: u64) {
    let _guard = MANIFEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let default_file = dir.join(tab_file_name(tab_id));
    let _ = std::fs::remove_file(&default_file);

    let manifest_path = dir.join(MANIFEST_FILE);
    if std::fs::symlink_metadata(&manifest_path).is_err() {
        return;
    }

    let mut manifest = read_manifest_locked(dir);
    let before = manifest.entries.len();
    manifest.entries.retain(|e| {
        if e.tab_id == tab_id {
            if valid_entry_file_name(&e.file_name) {
                let _ = std::fs::remove_file(dir.join(&e.file_name));
            }
            false
        } else {
            true
        }
    });

    if manifest.entries.is_empty() {
        let _ = std::fs::remove_file(&manifest_path);
    } else if manifest.entries.len() != before {
        let _ = write_manifest_locked(dir, &manifest);
    }
}

/// Delete all recovery snapshots, manifests, and temporary recovery files in `dir`.
pub fn clear_recovery_dir(dir: &Path) {
    let _guard = MANIFEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(items) = std::fs::read_dir(dir) else {
        return;
    };
    let mut removals = Vec::new();
    for item in items.flatten() {
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let name = item.file_name();
        let name = name.to_str().unwrap_or("");
        let is_recovery_file = name.ends_with(RECOVERY_EXT)
            || path.extension().is_some_and(|e| e == "tmp")
            || name.starts_with(MANIFEST_FILE)
            || name.contains(".wooly-tmp-");
        if is_recovery_file {
            removals.push(path);
        }
    }
    for path in removals {
        let _ = std::fs::remove_file(path);
    }
}

/// Deserialize a single [`RecoveryEntry`] back into a [`Document`], restoring `original_path`.
pub fn load_recovery_entry(dir: &Path, entry: &RecoveryEntry) -> Result<Document> {
    if !valid_entry_file_name(&entry.file_name) {
        bail!("invalid recovery file name: {}", entry.file_name);
    }
    let path = dir.join(&entry.file_name);
    let bytes = std::fs::read(&path)
        .with_context(|| format!("failed to read recovery file {}", path.display()))?;
    let mut doc: Document = serde_json::from_slice(&bytes)
        .with_context(|| format!("failed to parse recovery file {}", path.display()))?;
    doc.path = entry.original_path.clone();
    doc.ensure_non_empty();
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Block;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "wooly_docs_recovery_{name}_{}_{}_{n}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn roundtrip_save_load_update_remove_and_clear() {
        let dir = temp_dir("lifecycle");
        let mut doc = Document::new_blank();
        doc.title = "Quarterly Report".into();
        doc.path = Some(PathBuf::from("/docs/q4.wdoc"));
        doc.blocks = vec![
            Block::heading(1, "Q4 Summary"),
            Block::paragraph("Revenue grew steadily."),
        ];

        save_recovery_tab(&dir, 7, &doc).unwrap();
        let entries = load_manifest(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].tab_id, 7);
        assert_eq!(entries[0].file_name, "tab_7.wdoc.json");
        assert_eq!(entries[0].title, "Quarterly Report");
        assert_eq!(entries[0].original_path, doc.path);

        let restored = load_recovery_entry(&dir, &entries[0]).unwrap();
        assert_eq!(restored, doc);

        // Update same tab id in place.
        doc.title = "Quarterly Report v2".into();
        save_recovery_tab(&dir, 7, &doc).unwrap();
        let entries = load_manifest(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Quarterly Report v2");

        // Save a second tab, then remove the first.
        let mut doc2 = Document::new_blank();
        doc2.title = "Scratch".into();
        save_recovery_tab(&dir, 9, &doc2).unwrap();
        assert_eq!(load_manifest(&dir).len(), 2);

        remove_recovery_tab(&dir, 7);
        let remaining = load_manifest(&dir);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].tab_id, 9);
        assert!(!dir.join("tab_7.wdoc.json").exists());

        remove_recovery_tab(&dir, 9);
        assert!(load_manifest(&dir).is_empty());
        assert!(!dir.join(MANIFEST_FILE).exists());

        // Clear directory removes recovery files and tmp/corrupt leftovers.
        save_recovery_tab(&dir, 12, &doc).unwrap();
        std::fs::write(dir.join(".manifest.json.wooly-tmp-1-0"), b"tmp").unwrap();
        std::fs::write(dir.join("manifest.json.corrupt-1-0"), b"bad").unwrap();
        std::fs::write(dir.join("other.tmp"), b"tmp").unwrap();
        clear_recovery_dir(&dir);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_recovery_entry_rejects_path_traversal() {
        let dir = temp_dir("traversal");
        std::fs::create_dir_all(&dir).unwrap();
        let bad = RecoveryEntry {
            tab_id: 1,
            file_name: "../escape.wdoc.json".into(),
            original_path: None,
            title: "Bad".into(),
        };
        assert!(load_recovery_entry(&dir, &bad).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_manifest_rebuilds_from_tab_files() {
        let dir = temp_dir("corrupt");
        let mut doc = Document::new_blank();
        doc.title = "Important Draft".into();
        save_recovery_tab(&dir, 3, &doc).unwrap();
        std::fs::write(dir.join(MANIFEST_FILE), b"{not valid json").unwrap();

        let entries = load_manifest(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].tab_id, 3);
        assert_eq!(entries[0].file_name, "tab_3.wdoc.json");

        let restored = load_recovery_entry(&dir, &entries[0]).unwrap();
        assert_eq!(restored.title, "Important Draft");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
