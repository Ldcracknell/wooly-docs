//! Persistent user preferences stored under the platform config directory.

use crate::document::{PageSize, PaperTheme, ViewMode};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// Max paths kept in File → Recent Files and in `settings.json`.
pub const MAX_RECENT_FILES: usize = 10;

const CONFIG_DIR: &str = "wooly-docs";
const SETTINGS_FILE: &str = "settings.json";
const MIN_SIDEBAR_WIDTH: f32 = 160.0;
const MAX_SIDEBAR_WIDTH: f32 = 420.0;
const DEFAULT_LEFT_SIDEBAR_WIDTH: f32 = 236.0;
const DEFAULT_RIGHT_SIDEBAR_WIDTH: f32 = 252.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const DEFAULT_ZOOM: f32 = 1.0;

static SETTINGS_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Appearance preference stored as `"default"`, `"light"`, or `"dark"`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ColorTheme {
    #[default]
    System,
    Light,
    Dark,
}

impl ColorTheme {
    #[allow(dead_code)]
    pub fn from_storage(s: &str) -> Self {
        match s.trim() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn to_storage(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "default",
        }
    }
}

impl Serialize for ColorTheme {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.to_storage())
    }
}

impl<'de> Deserialize<'de> for ColorTheme {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        })
    }
}

/// Persistent user preferences for Wooly Docs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub color_theme: ColorTheme,
    pub recent_files: Vec<PathBuf>,
    pub left_sidebar_width: f32,
    pub right_sidebar_width: f32,
    pub left_sidebar_open: bool,
    pub right_sidebar_open: bool,
    pub show_ruler: bool,
    pub show_formatting_marks: bool,
    pub markdown_shortcuts: bool,
    pub tab_zen_mode: bool,
    pub default_paper_theme: PaperTheme,
    pub default_page_size: PageSize,
    pub default_view_mode: ViewMode,
    pub default_zoom: f32,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            color_theme: ColorTheme::System,
            recent_files: Vec::new(),
            left_sidebar_width: DEFAULT_LEFT_SIDEBAR_WIDTH,
            right_sidebar_width: DEFAULT_RIGHT_SIDEBAR_WIDTH,
            left_sidebar_open: true,
            right_sidebar_open: true,
            show_ruler: true,
            show_formatting_marks: false,
            markdown_shortcuts: true,
            tab_zen_mode: true,
            default_paper_theme: PaperTheme::White,
            default_page_size: PageSize::Letter,
            default_view_mode: ViewMode::Paginated,
            default_zoom: DEFAULT_ZOOM,
        }
    }
}

impl UserSettings {
    /// Clamp numeric fields and deduplicate/cap `recent_files`.
    pub fn sanitize(&mut self) {
        self.left_sidebar_width = if self.left_sidebar_width.is_finite() {
            self.left_sidebar_width
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
        } else {
            DEFAULT_LEFT_SIDEBAR_WIDTH
        };
        self.right_sidebar_width = if self.right_sidebar_width.is_finite() {
            self.right_sidebar_width
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
        } else {
            DEFAULT_RIGHT_SIDEBAR_WIDTH
        };
        self.default_zoom = if self.default_zoom.is_finite() {
            self.default_zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            DEFAULT_ZOOM
        };

        let mut deduped: Vec<PathBuf> =
            Vec::with_capacity(self.recent_files.len().min(MAX_RECENT_FILES));
        for path in self.recent_files.drain(..) {
            if !path.as_os_str().is_empty() && !deduped.contains(&path) {
                deduped.push(path);
                if deduped.len() >= MAX_RECENT_FILES {
                    break;
                }
            }
        }
        self.recent_files = deduped;
    }
}

/// Platform config directory for Wooly Docs (`~/.config/wooly-docs` or `%APPDATA%\wooly-docs`).
pub fn config_dir() -> PathBuf {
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
            return base.join(CONFIG_DIR);
        }
        #[cfg(not(windows))]
        {
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    let mut h = std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("."));
                    h.push(".config");
                    h
                });
            base.join(CONFIG_DIR)
        }
    })
    .clone()
}

/// Platform path for `settings.json`.
pub fn settings_path() -> PathBuf {
    config_dir().join(SETTINGS_FILE)
}

/// Load settings from the platform config path, falling back to defaults if missing or unreadable.
pub fn load_settings() -> UserSettings {
    load_settings_from(&settings_path())
}

/// Load settings from an explicit path, falling back to defaults if missing or invalid JSON.
pub fn load_settings_from(path: &Path) -> UserSettings {
    let Ok(bytes) = std::fs::read(path) else {
        return UserSettings::default();
    };
    let mut settings: UserSettings = match serde_json::from_slice(&bytes) {
        Ok(s) => s,
        Err(_) => return UserSettings::default(),
    };
    settings.sanitize();
    settings
}

/// Persist settings atomically to the platform config path (best-effort).
#[allow(dead_code)]
pub fn save_settings(settings: &UserSettings) {
    if let Err(_err) = save_settings_to(&settings_path(), settings) {
        #[cfg(debug_assertions)]
        eprintln!("wooly-docs: failed to save settings: {_err}");
    }
}

/// Persist settings atomically to an explicit path via temp file + rename.
pub fn save_settings_to(path: &Path, settings: &UserSettings) -> Result<()> {
    let mut clean = settings.clone();
    clean.sanitize();
    let json = serde_json::to_string_pretty(&clean).context("failed to serialize settings")?;
    if std::fs::read(path).ok().as_deref() == Some(json.as_bytes()) {
        return Ok(());
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if !parent.is_dir() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create settings directory {}", parent.display())
            })?;
        }
    }
    atomic_write(path, json.as_bytes())
        .with_context(|| format!("failed to write settings to {}", path.display()))?;
    Ok(())
}

fn atomic_write(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(SETTINGS_FILE);
    let n = SETTINGS_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{file_name}.wooly-tmp-{}-{n}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        if path.exists() && !path.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "destination is not a regular file",
            ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_settings_path(name: &str) -> (PathBuf, PathBuf) {
        let n = SETTINGS_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "wooly_docs_settings_{name}_{}_{}_{n}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        (dir, path)
    }

    #[test]
    fn color_theme_storage_mapping() {
        assert_eq!(ColorTheme::from_storage("light"), ColorTheme::Light);
        assert_eq!(ColorTheme::from_storage("dark"), ColorTheme::Dark);
        assert_eq!(ColorTheme::from_storage("default"), ColorTheme::System);
        assert_eq!(ColorTheme::from_storage("  dark  "), ColorTheme::Dark);
        assert_eq!(ColorTheme::from_storage(""), ColorTheme::System);
        assert_eq!(ColorTheme::from_storage("LIGHT"), ColorTheme::System);
        assert_eq!(ColorTheme::from_storage("unknown"), ColorTheme::System);
        assert_eq!(ColorTheme::Light.to_storage(), "light");
        assert_eq!(ColorTheme::Dark.to_storage(), "dark");
        assert_eq!(ColorTheme::System.to_storage(), "default");
    }

    #[test]
    fn settings_roundtrip_and_atomic_save() {
        let (dir, path) = temp_settings_path("roundtrip");
        let original = UserSettings {
            color_theme: ColorTheme::Dark,
            recent_files: vec![PathBuf::from("/tmp/a.wdoc"), PathBuf::from("/tmp/b.wdoc")],
            left_sidebar_width: 260.0,
            right_sidebar_width: 280.0,
            left_sidebar_open: false,
            right_sidebar_open: true,
            show_ruler: false,
            show_formatting_marks: true,
            markdown_shortcuts: false,
            tab_zen_mode: false,
            default_paper_theme: PaperTheme::Sepia,
            default_page_size: PageSize::A4,
            default_view_mode: ViewMode::Pageless,
            default_zoom: 1.25,
        };

        save_settings_to(&path, &original).unwrap();
        assert!(path.is_file());
        // No leftover temp files in directory.
        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(entries.len(), 1);

        let loaded = load_settings_from(&path);
        assert_eq!(loaded, original);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_missing_and_corrupt_return_defaults() {
        let (dir, path) = temp_settings_path("missing");
        assert_eq!(load_settings_from(&path), UserSettings::default());

        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, b"{ not valid json").unwrap();
        assert_eq!(load_settings_from(&path), UserSettings::default());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_partial_json_uses_serde_defaults_and_sanitizes() {
        let (dir, path) = temp_settings_path("partial");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "color_theme": "light",
                "left_sidebar_width": 9999.0,
                "right_sidebar_width": -10.0,
                "default_zoom": 10.0,
                "recent_files": [
                    "/a.wdoc", "/b.wdoc", "/a.wdoc",
                    "/c.wdoc", "/d.wdoc", "/e.wdoc",
                    "/f.wdoc", "/g.wdoc", "/h.wdoc",
                    "/i.wdoc", "/j.wdoc", "/k.wdoc"
                ]
            }"#,
        )
        .unwrap();

        let loaded = load_settings_from(&path);
        assert_eq!(loaded.color_theme, ColorTheme::Light);
        assert_eq!(loaded.left_sidebar_width, MAX_SIDEBAR_WIDTH);
        assert_eq!(loaded.right_sidebar_width, MIN_SIDEBAR_WIDTH);
        assert_eq!(loaded.default_zoom, MAX_ZOOM);
        assert!(loaded.show_ruler);
        assert!(loaded.markdown_shortcuts);
        assert!(loaded.tab_zen_mode);
        assert_eq!(loaded.default_paper_theme, PaperTheme::White);
        assert_eq!(loaded.default_page_size, PageSize::Letter);
        assert_eq!(loaded.default_view_mode, ViewMode::Paginated);
        assert_eq!(loaded.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(loaded.recent_files[0], PathBuf::from("/a.wdoc"));
        assert_eq!(loaded.recent_files[1], PathBuf::from("/b.wdoc"));
        assert_eq!(loaded.recent_files[2], PathBuf::from("/c.wdoc"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_settings_rejects_directory_destination() {
        let (dir, path) = temp_settings_path("dir_dest");
        fs::create_dir_all(&path).unwrap();
        assert!(save_settings_to(&path, &UserSettings::default()).is_err());
        assert!(path.is_dir());
        let _ = fs::remove_dir_all(&dir);
    }
}
