//! Thin self-updater wrapper around [`wooly_updater`] configured for Wooly Docs.

use anyhow::Result;
use std::ffi::OsString;
use std::path::Path;
pub use wooly_updater::{
    open_https_url, parse_packaged_version, UpdateApplyResult, UpdateCheckResult, UpdateConfig,
    UpdateInfo, Version,
};

fn repo_slug() -> &'static str {
    option_env!("WOOLYDOCS_GITHUB_REPO").unwrap_or("Ldcracknell/wooly-docs")
}

/// Semver version of this Wooly Docs build (`CARGO_PKG_VERSION`).
pub fn packaged_version() -> Version {
    parse_packaged_version(env!("CARGO_PKG_VERSION"))
}

/// Shared updater configuration for Wooly Docs.
pub fn config() -> UpdateConfig {
    UpdateConfig::new("wooly-docs", "wooly-docs", repo_slug(), packaged_version())
}

/// Query GitHub Releases for a newer verified Wooly Docs package.
#[cfg_attr(test, allow(dead_code))]
pub fn check_for_update() -> Result<Option<UpdateCheckResult>> {
    wooly_updater::check_for_update(&config())
}

/// Download, SHA-256 verify, and stage the selected Wooly Docs release package.
pub fn download_and_apply(info: &UpdateInfo) -> Result<UpdateApplyResult> {
    wooly_updater::download_and_apply(&config(), info)
}

/// Spawn the detached relaunch helper after settings have been persisted.
pub fn spawn_relaunch_helper(exe: &Path, args: &[OsString]) -> Result<()> {
    wooly_updater::spawn_relaunch_helper(&config(), exe, args)
}

/// Consume any Windows self-updater failure log left from a previous launch.
pub fn take_windows_update_failure_log() -> Option<String> {
    wooly_updater::take_windows_update_failure_log(&config())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wooly_docs_updater_config_matches_identity() {
        let cfg = config();
        assert_eq!(cfg.app_slug, "wooly-docs");
        assert_eq!(cfg.bin_name, "wooly-docs");
        assert_eq!(cfg.repo_slug, repo_slug());
        assert_eq!(cfg.current_version, packaged_version());
        assert_eq!(cfg.windows_bin_name(), "wooly-docs.exe");
        assert_eq!(cfg.windows_update_log_name(), "wooly-docs-update.log");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn windows_update_failure_log_is_none_off_windows() {
        assert!(take_windows_update_failure_log().is_none());
    }
}
