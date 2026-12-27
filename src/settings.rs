//! Persistent user preferences stored under the platform config directory via `wooly-settings`.

use crate::document::{PageSize, PaperTheme, ViewMode};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use wooly_settings::{
    ColorTheme, DEFAULT_LEFT_SIDEBAR_WIDTH, DEFAULT_RIGHT_SIDEBAR_WIDTH, MAX_RECENT_FILES,
    SIDEBAR_MAX_W, SIDEBAR_MIN_W,
};

const APP_SLUG: &str = "wooly-docs";
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const DEFAULT_ZOOM: f32 = 1.0;

#[cfg(not(test))]
static SETTINGS_WRITER: wooly_settings::GlobalSettingsWriter =
    wooly_settings::GlobalSettingsWriter::new(APP_SLUG);

/// Persistent user preferences for Wooly Docs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    #[serde(rename = "color_scheme", alias = "color_theme")]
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
    pub check_updates_on_launch: bool,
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
            check_updates_on_launch: true,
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
        self.sanitize_with_existing_check(false);
    }

    /// Clamp numeric fields and sanitize `recent_files`, optionally keeping only existing files.
    pub fn sanitize_with_existing_check(&mut self, require_existing_file: bool) {
        self.left_sidebar_width =
            wooly_settings::clamp_sidebar_width(self.left_sidebar_width, DEFAULT_LEFT_SIDEBAR_WIDTH);
        self.right_sidebar_width = wooly_settings::clamp_sidebar_width(
            self.right_sidebar_width,
            DEFAULT_RIGHT_SIDEBAR_WIDTH,
        );
        self.default_zoom = if self.default_zoom.is_finite() {
            self.default_zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            DEFAULT_ZOOM
        };
        let prev = std::mem::take(&mut self.recent_files);
        self.recent_files =
            wooly_settings::sanitize_recent_paths(prev, MAX_RECENT_FILES, require_existing_file);
    }
}

/// Platform config directory for Wooly Docs (`~/.config/wooly-docs` or `%APPDATA%\wooly-docs`).
pub fn config_dir() -> PathBuf {
    wooly_settings::config_dir(APP_SLUG)
}

/// Platform path for `settings.json`.
pub fn settings_path() -> PathBuf {
    wooly_settings::settings_path(APP_SLUG)
}

/// Load settings from the platform config path, filtering recent files to those that still exist.
pub fn load_settings() -> UserSettings {
    load_settings_from_checked(&settings_path(), true)
}

/// Load settings from an explicit path, falling back to defaults if missing or invalid JSON.
#[allow(dead_code)]
pub fn load_settings_from(path: &Path) -> UserSettings {
    load_settings_from_checked(path, false)
}

/// Load settings from an explicit path, optionally filtering `recent_files` to existing files.
pub fn load_settings_from_checked(path: &Path, require_existing_file: bool) -> UserSettings {
    let Ok(bytes) = std::fs::read(path) else {
        return UserSettings::default();
    };
    let mut settings: UserSettings = match serde_json::from_slice(&bytes) {
        Ok(s) => s,
        Err(_) => return UserSettings::default(),
    };
    settings.sanitize_with_existing_check(require_existing_file);
    settings
}

#[cfg(not(test))]
fn serialize_settings(settings: &UserSettings) -> Result<String, String> {
    let mut clean = settings.clone();
    clean.sanitize();
    serde_json::to_string_pretty(&clean)
        .map_err(|err| format!("{APP_SLUG}: failed to serialize settings: {err}"))
}

/// Queue settings for coalesced asynchronous atomic persistence to the platform config path.
/// No-op under `#[cfg(test)]` so tests never touch the user's real config directory.
pub fn save_settings(settings: &UserSettings) {
    #[cfg(test)]
    {
        let _ = settings;
    }
    #[cfg(not(test))]
    {
        match serialize_settings(settings) {
            Ok(json) => SETTINGS_WRITER.submit(json),
            Err(msg) => SETTINGS_WRITER.log_error(&msg),
        }
    }
}

/// Persist settings synchronously and wait until the write completes (for exit/update paths).
#[allow(dead_code)]
pub fn save_settings_sync(settings: &UserSettings) {
    #[cfg(test)]
    {
        let _ = settings;
    }
    #[cfg(not(test))]
    {
        match serialize_settings(settings) {
            Ok(json) => SETTINGS_WRITER.submit_sync(json),
            Err(msg) => SETTINGS_WRITER.log_error(&msg),
        }
    }
}

/// Block until every background settings write queued so far has completed.
pub fn flush_settings() {
    #[cfg(not(test))]
    SETTINGS_WRITER.flush();
}

/// Persist settings atomically to an explicit path via temp file + rename.
#[allow(dead_code)]
pub fn save_settings_to(path: &Path, settings: &UserSettings) -> Result<()> {
    let mut clean = settings.clone();
    clean.sanitize();
    let json = serde_json::to_string_pretty(&clean).context("failed to serialize settings")?;
    wooly_settings::write_settings_bytes(APP_SLUG, path, &json)
        .map_err(anyhow::Error::msg)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_settings_path(name: &str) -> (PathBuf, PathBuf) {
        let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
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
        assert_eq!(ColorTheme::from_storage("LIGHT"), ColorTheme::Light);
        assert_eq!(ColorTheme::from_storage("DARK"), ColorTheme::Dark);
        assert_eq!(ColorTheme::from_storage("unknown"), ColorTheme::System);
        assert_eq!(ColorTheme::Light.to_storage(), "light");
        assert_eq!(ColorTheme::Dark.to_storage(), "dark");
        assert_eq!(ColorTheme::System.to_storage(), "default");
    }

    #[test]
    fn settings_roundtrip_serializes_color_scheme_and_atomic_save() {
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
            check_updates_on_launch: false,
            default_paper_theme: PaperTheme::Sepia,
            default_page_size: PageSize::A4,
            default_view_mode: ViewMode::Pageless,
            default_zoom: 1.25,
        };

        save_settings_to(&path, &original).unwrap();
        assert!(path.is_file());
        let raw = fs::read_to_string(&path).unwrap();
        assert!(
            raw.contains("\"color_scheme\": \"dark\""),
            "expected canonical color_scheme key, got:\n{raw}"
        );
        assert!(!raw.contains("\"color_theme\""));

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
    fn settings_partial_legacy_json_uses_alias_defaults_and_sanitizes() {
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
                    "/f.wdoc", "/g.wdoc"
                ]
            }"#,
        )
        .unwrap();

        let loaded = load_settings_from(&path);
        assert_eq!(loaded.color_theme, ColorTheme::Light);
        assert_eq!(loaded.left_sidebar_width, SIDEBAR_MAX_W);
        assert_eq!(loaded.right_sidebar_width, SIDEBAR_MIN_W);
        assert_eq!(loaded.default_zoom, MAX_ZOOM);
        assert!(loaded.show_ruler);
        assert!(loaded.markdown_shortcuts);
        assert!(loaded.tab_zen_mode);
        assert!(loaded.check_updates_on_launch);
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
    fn load_settings_from_checked_filters_nonexistent_recent_files() {
        let (dir, path) = temp_settings_path("checked_recent");
        fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("real.wdoc");
        fs::write(&existing, b"ok").unwrap();
        let missing = dir.join("missing.wdoc");

        let settings = UserSettings {
            recent_files: vec![missing.clone(), existing.clone()],
            ..UserSettings::default()
        };
        save_settings_to(&path, &settings).unwrap();

        let loaded = load_settings_from_checked(&path, true);
        assert_eq!(loaded.recent_files, vec![existing]);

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
