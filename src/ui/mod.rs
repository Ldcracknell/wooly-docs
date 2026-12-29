//! egui application shell: Wooly UI layout around [`AppState`].

pub mod dialogs;
pub mod editor_view;
pub mod inspector_panel;
pub mod outline_panel;
pub mod theme;
pub mod top_bar;
pub mod widgets;

pub use theme::{apply_theme, resolve_theme, ThemeColors};

use crate::assets_embed::{install_fonts, IconAtlas};
use crate::document::editor::{self, FindOptions, FormatOp};
use crate::document::history::EditCoalesceKind;
use crate::document::io::{self, ExportFormat};
use crate::document::templates::DocTemplate;
use crate::document::{
    Block, BlockStyle, DocPosition, DocSelection, ImageBlock, TableBlock, TextAlign, ViewMode,
};
use crate::recovery::{self, RecoveryEntry};
use crate::settings::{self, SIDEBAR_MAX_W, SIDEBAR_MIN_W};
use crate::state::AppState;
use crate::updater::{self, UpdateApplyResult, UpdateCheckResult, UpdateInfo};
use dialogs::{DialogOutcome, ModalDialog, PendingOverwrite, UpdateDialogState};
use editor_view::{EditorContextAction, EditorViewState};
use inspector_panel::{InspectorAction, InspectorPanelState};
use outline_panel::{OutlineAction, OutlinePanelState};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
#[cfg(not(test))]
use std::time::{Duration, Instant};
use top_bar::TopBarAction;
use wooly_ui::chrome::{
    disable_ui_zoom_with_keyboard, handle_csd_resize, paint_csd_border, paint_drop_files_overlay,
    show_sidebar_resize_handle, sync_window_title as suite_sync_window_title,
    translate_text_clipboard_shortcuts, ToastState, OPTIONS_BAR_HEIGHT, STATUS_HUD_HEIGHT,
    TOP_BAR_HEIGHT, WORKSPACE_TOOLBAR_HEIGHT,
};

#[cfg(not(test))]
const AUTOSAVE_SECS: u64 = 30;

const DOC_SAVE_EXTENSIONS: &[&str] = &[
    "wdoc", "json", "md", "markdown", "docx", "html", "htm", "pdf", "txt",
];

enum UpdateWorkerEvent {
    CheckDone {
        result: Result<UpdateCheckResult, String>,
        silent: bool,
    },
    ApplyDone(Result<UpdateApplyResult, String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveTabOutcome {
    Saved,
    NeedsOverwriteConfirm,
    CanceledOrFailed,
}

pub struct WoolyApp {
    pub state: AppState,
    atlas: IconAtlas,
    theme: ThemeColors,
    editor_view: EditorViewState,
    outline_panel: OutlinePanelState,
    inspector_panel: InspectorPanelState,
    modal: Option<ModalDialog>,
    pending_clean_close: Vec<u64>,
    pending_open_paths: Vec<PathBuf>,
    pending_recovery: Vec<RecoveryEntry>,
    pending_update: Option<UpdateInfo>,
    update_tx: Sender<UpdateWorkerEvent>,
    update_rx: Receiver<UpdateWorkerEvent>,
    update_in_flight: bool,
    pending_manual_update_check: bool,
    pending_download: Option<(egui::Context, UpdateInfo)>,
    recovery_dir: PathBuf,
    #[cfg(not(test))]
    last_autosave_check: Instant,
    toast: ToastState,
    allow_close: bool,
    theme_applied: bool,
    options_initialized: bool,
    last_window_title: String,
    cursor_line_col: (usize, usize),
    current_page: usize,
    total_pages: usize,
    last_canvas_width: f32,
}

impl WoolyApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_paths: Vec<PathBuf>) -> Self {
        install_fonts(&cc.egui_ctx);
        disable_ui_zoom_with_keyboard(&cc.egui_ctx);
        let loaded_settings = settings::load_settings();
        let state = AppState::new_with_settings(DocTemplate::Welcome.create(), loaded_settings);
        let theme = resolve_theme(&cc.egui_ctx, state.settings.color_theme);
        apply_theme(&cc.egui_ctx, &theme);

        let recovery_dir = recovery::recovery_dir();
        let (update_tx, update_rx) = mpsc::channel();
        let mut app = Self {
            state,
            atlas: IconAtlas::new(),
            theme,
            editor_view: EditorViewState::new(),
            outline_panel: OutlinePanelState::default(),
            inspector_panel: InspectorPanelState::default(),
            modal: None,
            pending_clean_close: Vec::new(),
            pending_open_paths: open_paths,
            pending_recovery: Vec::new(),
            pending_update: None,
            update_tx,
            update_rx,
            update_in_flight: false,
            pending_manual_update_check: false,
            pending_download: None,
            recovery_dir: recovery_dir.clone(),
            #[cfg(not(test))]
            last_autosave_check: Instant::now(),
            toast: ToastState::new(),
            allow_close: false,
            theme_applied: true,
            options_initialized: true,
            last_window_title: String::new(),
            cursor_line_col: (1, 1),
            current_page: 1,
            total_pages: 1,
            last_canvas_width: 900.0,
        };

        let recovered = recovery::load_manifest(&recovery_dir);
        if !recovered.is_empty() {
            app.pending_recovery = recovered;
            app.show_crash_recovery_modal();
        } else if let Some(log) = updater::take_windows_update_failure_log() {
            app.modal = Some(ModalDialog::Alert {
                title: "Update failed".to_string(),
                message: format!("The previous self-update could not complete:\n\n{log}"),
            });
        }

        if app.state.settings.check_updates_on_launch {
            app.start_update_check(&cc.egui_ctx, true);
        }

        app
    }

    #[cfg(test)]
    pub fn new_for_test(state: AppState, theme: ThemeColors) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "wooly-docs-test-recovery-{}",
            std::process::id()
        ));
        let (update_tx, update_rx) = mpsc::channel();
        Self {
            state,
            atlas: IconAtlas::new(),
            theme,
            editor_view: EditorViewState::new(),
            outline_panel: OutlinePanelState::default(),
            inspector_panel: InspectorPanelState::default(),
            modal: None,
            pending_clean_close: Vec::new(),
            pending_open_paths: Vec::new(),
            pending_recovery: Vec::new(),
            pending_update: None,
            update_tx,
            update_rx,
            update_in_flight: false,
            pending_manual_update_check: false,
            pending_download: None,
            recovery_dir: dir,
            toast: ToastState::new(),
            allow_close: false,
            theme_applied: false,
            options_initialized: false,
            last_window_title: String::new(),
            cursor_line_col: (1, 1),
            current_page: 1,
            total_pages: 1,
            last_canvas_width: 900.0,
        }
    }

    fn show_crash_recovery_modal(&mut self) {
        self.modal = Some(ModalDialog::CrashRecovery {
            entries: self.pending_recovery.clone(),
        });
    }

    fn start_update_check(&mut self, ctx: &egui::Context, silent: bool) {
        if !silent {
            wooly_ui::modal::reset_modal_open_state(ctx, "Updates");
            self.modal = Some(ModalDialog::Update(UpdateDialogState::Checking));
        }
        self.spawn_check_updates(ctx.clone(), silent);
    }

    fn spawn_check_updates(&mut self, ctx: egui::Context, silent: bool) {
        if self.update_in_flight {
            if !silent {
                self.pending_manual_update_check = true;
            }
            return;
        }
        self.update_in_flight = true;
        self.pending_manual_update_check = false;
        #[cfg(not(test))]
        {
            let tx = self.update_tx.clone();
            std::thread::spawn(move || {
                let result = match updater::check_for_update() {
                    Ok(Some(check)) => Ok(check),
                    Ok(None) => Err(
                        "No compatible update package is available for this platform.".to_string(),
                    ),
                    Err(err) => Err(format!("{err:#}")),
                };
                let _ = tx.send(UpdateWorkerEvent::CheckDone { result, silent });
                ctx.request_repaint();
            });
        }
        #[cfg(test)]
        {
            let _ = ctx;
        }
    }

    fn begin_update_download(&mut self, ctx: &egui::Context, info: UpdateInfo) {
        self.modal = Some(ModalDialog::Update(UpdateDialogState::Downloading {
            version: info.version.to_string(),
        }));
        if self.update_in_flight {
            self.pending_download = Some((ctx.clone(), info));
        } else {
            self.start_download_and_apply(ctx.clone(), info);
        }
    }

    fn start_download_and_apply(&mut self, ctx: egui::Context, info: UpdateInfo) {
        self.update_in_flight = true;
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let result = updater::download_and_apply(&info).map_err(|err| format!("{err:#}"));
            let _ = tx.send(UpdateWorkerEvent::ApplyDone(result));
            ctx.request_repaint();
        });
    }

    fn poll_update_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                UpdateWorkerEvent::CheckDone { result, silent } => {
                    self.update_in_flight = false;
                    let effective_silent = silent && !self.pending_manual_update_check;
                    self.pending_manual_update_check = false;
                    if let Some((dl_ctx, info)) = self.pending_download.take() {
                        self.start_download_and_apply(dl_ctx, info);
                        continue;
                    }
                    if effective_silent {
                        if self.modal.is_none() {
                            match result {
                                Ok(UpdateCheckResult::UpdateAvailable(info)) => {
                                    wooly_ui::modal::reset_modal_open_state(ctx, "Updates");
                                    self.modal = Some(ModalDialog::Update(
                                        UpdateDialogState::Available(info),
                                    ));
                                }
                                Ok(UpdateCheckResult::ManualUpdateAvailable {
                                    version,
                                    tag_name,
                                    release_page_url,
                                }) => {
                                    wooly_ui::modal::reset_modal_open_state(ctx, "Updates");
                                    self.modal = Some(ModalDialog::Update(
                                        UpdateDialogState::ManualAvailable {
                                            version: version.to_string(),
                                            tag_name,
                                            release_page_url,
                                        },
                                    ));
                                }
                                _ => {}
                            }
                        }
                    } else {
                        let next = match result {
                            Ok(UpdateCheckResult::UpToDate { version }) => {
                                UpdateDialogState::UpToDate {
                                    current_version: version.to_string(),
                                }
                            }
                            Ok(UpdateCheckResult::UpdateAvailable(info)) => {
                                UpdateDialogState::Available(info)
                            }
                            Ok(UpdateCheckResult::ManualUpdateAvailable {
                                version,
                                tag_name,
                                release_page_url,
                            }) => UpdateDialogState::ManualAvailable {
                                version: version.to_string(),
                                tag_name,
                                release_page_url,
                            },
                            Ok(_) => UpdateDialogState::Error(
                                "Received an unrecognized update check response.".to_string(),
                            ),
                            Err(err) => UpdateDialogState::Error(err),
                        };
                        wooly_ui::modal::reset_modal_open_state(ctx, "Updates");
                        self.modal = Some(ModalDialog::Update(next));
                    }
                }
                UpdateWorkerEvent::ApplyDone(result) => {
                    self.update_in_flight = false;
                    match result {
                        Ok(UpdateApplyResult::ReadyToRelaunch { exe, args }) => {
                            self.persist_settings_sync();
                            if let Err(err) = updater::spawn_relaunch_helper(&exe, &args) {
                                self.modal = Some(ModalDialog::Update(UpdateDialogState::Error(
                                    format!("{err:#}"),
                                )));
                            } else {
                                self.allow_close = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        Ok(UpdateApplyResult::ExitForWindowsReplace) => {
                            self.persist_settings_sync();
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Ok(_) => {
                            self.modal = Some(ModalDialog::Update(UpdateDialogState::Error(
                                "Received an unrecognized update apply response.".to_string(),
                            )));
                        }
                        Err(err) => {
                            wooly_ui::modal::reset_modal_open_state(ctx, "Updates");
                            self.modal = Some(ModalDialog::Update(UpdateDialogState::Error(err)));
                        }
                    }
                }
            }
        }
    }

    fn focus_editor(&mut self, ctx: &egui::Context) {
        ctx.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            if let Some(focused) = m.focused() {
                m.surrender_focus(focused);
            }
        });
        self.editor_view.focused = true;
        self.editor_view.reset_caret_blink();
    }

    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let tab = self.state.active_tab();
        let name = self.state.tab_display_name(tab.id);
        suite_sync_window_title(
            ctx,
            &mut self.last_window_title,
            &name,
            tab.modified,
            "Wooly Docs",
        );
    }

    fn prune_closed_tab_textures(&mut self) {
        let ids: Vec<u64> = self.state.tabs.iter().map(|t| t.id).collect();
        self.editor_view.retain_image_textures_for_tabs(&ids);
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast.show(msg);
    }

    fn persist_settings(&self) {
        settings::save_settings(&self.state.settings);
    }

    fn persist_settings_sync(&self) {
        settings::save_settings_sync(&self.state.settings);
    }

    fn refresh_find_matches(&mut self) {
        if !self.state.find.open {
            return;
        }
        let query = self.state.find.query.clone();
        let opts = FindOptions {
            case_sensitive: self.state.find.case_sensitive,
            whole_word: self.state.find.whole_word,
        };
        let matches = editor::find_all(&self.state.active_tab().doc, &query, opts);
        self.state.find.matches = matches;
        if self.state.find.matches.is_empty() {
            self.state.find.current_match = 0;
        } else {
            self.state.find.current_match = self
                .state
                .find
                .current_match
                .min(self.state.find.matches.len() - 1);
        }
        self.state.find.dirty = false;
    }

    fn focus_current_find_match(&mut self) {
        let Some(m) = self
            .state
            .find
            .matches
            .get(self.state.find.current_match)
            .copied()
        else {
            return;
        };
        let tab = self.state.active_tab_mut();
        tab.table_focus = None;
        tab.selected_image_block = None;
        tab.selection = DocSelection {
            anchor: DocPosition {
                block: m.block,
                offset: m.start_char,
            },
            focus: DocPosition {
                block: m.block,
                offset: m.end_char,
            },
        };
        self.editor_view.scroll_to_block = Some(m.block);
    }

    fn open_file_path(&mut self, path: PathBuf) {
        if let Some(existing) = self.state.find_tab_by_path(&path) {
            self.state.select_tab(existing);
            self.state.find.dirty = true;
            return;
        }
        match io::load_document(&path) {
            Ok(doc) => {
                // If the single open tab is an unmodified blank Untitled doc, replace it cleanly.
                let replace_blank = self.state.tabs.len() == 1
                    && !self.state.active_tab().modified
                    && self.state.active_tab().doc.path.is_none()
                    && self.state.active_tab().doc.blocks.len() == 1
                    && self
                        .state
                        .active_tab()
                        .doc
                        .blocks
                        .first()
                        .and_then(|b| b.as_paragraph())
                        .is_some_and(|p| p.plain_text().is_empty());
                if replace_blank {
                    let id = self.state.active_tab().id;
                    let zoom = self.state.settings.default_zoom;
                    self.state.tabs[0] = crate::state::TabDoc::new(id, doc, zoom);
                } else {
                    self.state.add_tab(doc);
                }
                self.state.record_recent_file(path.clone());
                self.persist_settings();
                self.state.find.dirty = true;
                self.editor_view.focused = true;
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("document");
                self.show_toast(format!("Opened {name}"));
            }
            Err(err) => {
                self.modal = Some(ModalDialog::Alert {
                    title: "Could not open file".to_string(),
                    message: format!("{}\n\n{err}", path.display()),
                });
            }
        }
    }

    fn open_file_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open Document")
            .add_filter(
                "Supported Documents",
                &["wdoc", "md", "markdown", "docx", "html", "htm", "txt", "json"],
            )
            .add_filter("Wooly Document (*.wdoc)", &["wdoc"])
            .add_filter("Markdown (*.md)", &["md", "markdown"])
            .add_filter("Word Document (*.docx)", &["docx"])
            .add_filter("HTML (*.html)", &["html", "htm"])
            .add_filter("Plain Text (*.txt)", &["txt"]);
        if let Some(dir) = self.initial_dialog_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(paths) = dialog.pick_files() {
            for p in paths {
                self.open_file_path(p);
            }
        }
    }

    fn initial_dialog_dir(&self) -> Option<PathBuf> {
        self.state
            .active_tab()
            .doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| {
                self.state
                    .settings
                    .recent_files
                    .first()
                    .and_then(|p| p.parent())
                    .map(Path::to_path_buf)
            })
    }

    fn save_tab(&mut self, tab_id: u64, force_dialog: bool) -> SaveTabOutcome {
        self.save_tab_with_context(tab_id, force_dialog, false, Vec::new(), false)
    }

    fn save_tab_with_context(
        &mut self,
        tab_id: u64,
        force_dialog: bool,
        close_after: bool,
        remaining: Vec<u64>,
        quit_after: bool,
    ) -> SaveTabOutcome {
        let existing_path = self
            .state
            .tab_by_id(tab_id)
            .and_then(|t| t.doc.path.clone());
        if !force_dialog {
            if let Some(path) = existing_path {
                return if self.write_tab_to_path(tab_id, path) {
                    SaveTabOutcome::Saved
                } else {
                    SaveTabOutcome::CanceledOrFailed
                };
            }
        }

        let suggested = self
            .state
            .tab_by_id(tab_id)
            .map(|t| {
                t.doc
                    .path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{}.wdoc", sanitize_filename(&t.doc.title)))
            })
            .unwrap_or_else(|| "Untitled.wdoc".to_string());

        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Document")
            .set_file_name(suggested)
            .add_filter("Wooly Document (*.wdoc)", &["wdoc"])
            .add_filter("Markdown (*.md)", &["md"])
            .add_filter("Word Document (*.docx)", &["docx"])
            .add_filter("HTML (*.html)", &["html"])
            .add_filter("Plain Text (*.txt)", &["txt"]);
        if let Some(dir) = self.initial_dialog_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return SaveTabOutcome::CanceledOrFailed;
        };

        self.handle_picked_save_path(tab_id, path, close_after, remaining, quit_after)
    }

    fn handle_picked_save_path(
        &mut self,
        tab_id: u64,
        mut path: PathBuf,
        close_after: bool,
        remaining: Vec<u64>,
        quit_after: bool,
    ) -> SaveTabOutcome {
        if append_default_extension_if_missing(&mut path, "wdoc", DOC_SAVE_EXTENSIONS) {
            self.modal = Some(ModalDialog::OverwriteConfirm {
                path,
                pending: PendingOverwrite::Save {
                    tab_id,
                    close_after,
                    remaining,
                    quit_after,
                },
            });
            return SaveTabOutcome::NeedsOverwriteConfirm;
        }
        if self.write_tab_to_path(tab_id, path) {
            SaveTabOutcome::Saved
        } else {
            SaveTabOutcome::CanceledOrFailed
        }
    }

    fn write_tab_to_path(&mut self, tab_id: u64, path: PathBuf) -> bool {
        let Some(doc_clone) = self.state.tab_by_id(tab_id).map(|t| t.doc.clone()) else {
            return false;
        };

        let is_export_only = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));

        match io::save_document(&doc_clone, &path) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("document");
                if is_export_only {
                    self.show_toast(format!("Exported {name}"));
                    return true;
                }
                if let Some(tab) = self.state.tab_by_id_mut(tab_id) {
                    tab.doc.path = Some(path.clone());
                    if tab.doc.title == "Untitled" {
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            if !stem.is_empty() {
                                tab.doc.title = stem.to_string();
                            }
                        }
                    }
                    tab.mark_saved(Some(path.clone()));
                }
                recovery::remove_recovery_tab(&self.recovery_dir, tab_id);
                self.state.record_recent_file(path.clone());
                self.persist_settings();
                self.show_toast(format!("Saved {name}"));
                true
            }
            Err(err) => {
                self.modal = Some(ModalDialog::Alert {
                    title: "Save failed".to_string(),
                    message: format!("{}\n\n{err}", path.display()),
                });
                false
            }
        }
    }

    fn export_active_tab(&mut self, format: ExportFormat) {
        let suggested = {
            let tab = self.state.active_tab();
            let stem = tab
                .doc
                .path
                .as_deref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| sanitize_filename(&tab.doc.title));
            format!("{stem}.{}", format.extension())
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(format!("Export as {}", format.label()))
            .set_file_name(suggested)
            .add_filter(format.label(), &[format.extension()]);
        if let Some(dir) = self.initial_dialog_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        self.handle_picked_export_path(path, format);
    }

    fn handle_picked_export_path(&mut self, mut path: PathBuf, format: ExportFormat) {
        if append_default_extension_if_missing(
            &mut path,
            format.extension(),
            export_known_extensions(format),
        ) {
            self.modal = Some(ModalDialog::OverwriteConfirm {
                path,
                pending: PendingOverwrite::Export { format },
            });
            return;
        }
        self.write_export_to_path(&path, format);
    }

    fn write_export_to_path(&mut self, path: &Path, format: ExportFormat) {
        let doc = self.state.active_tab().doc.clone();
        match io::export_document(&doc, path, format) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("document");
                self.show_toast(format!("Exported {name}"));
            }
            Err(err) => {
                self.modal = Some(ModalDialog::Alert {
                    title: "Export failed".to_string(),
                    message: format!("{}\n\n{err}", path.display()),
                });
            }
        }
    }

    fn insert_image_from_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Insert Image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
        if let Some(dir) = self.initial_dialog_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("image")
                    .to_string();
                let tab = self.state.active_tab_mut();
                let mut probe = tab.doc.clone();
                match probe.add_image_bytes(name.clone(), bytes) {
                    Ok(image_id) => {
                        tab.history
                            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                        tab.doc = probe;
                        let block = Block::Image(ImageBlock {
                            image_id,
                            width_fraction: 0.72,
                            align: TextAlign::Center,
                            caption: String::new(),
                        });
                        editor::insert_block_after_caret(&mut tab.doc, &mut tab.selection, block);
                        tab.mark_modified();
                        self.state.find.dirty = true;
                        self.editor_view.ensure_caret_visible = true;
                        self.show_toast(format!("Inserted {name}"));
                    }
                    Err(err) => {
                        self.modal = Some(ModalDialog::Alert {
                            title: "Could not insert image".to_string(),
                            message: err.to_string(),
                        });
                    }
                }
            }
            Err(err) => {
                self.modal = Some(ModalDialog::Alert {
                    title: "Could not read image".to_string(),
                    message: err.to_string(),
                });
            }
        }
    }

    fn request_close_tabs(&mut self, tab_ids: Vec<u64>, quit_after: bool) {
        if quit_after
            && (!self.pending_recovery.is_empty()
                || matches!(self.modal, Some(ModalDialog::CrashRecovery { .. })))
        {
            self.show_crash_recovery_modal();
            return;
        }
        let mut dirty = Vec::new();
        let mut clean = Vec::new();
        for id in tab_ids {
            if let Some(tab) = self.state.tab_by_id(id) {
                if tab.modified {
                    dirty.push(id);
                } else {
                    clean.push(id);
                }
            }
        }
        if dirty.is_empty() {
            for id in clean {
                recovery::remove_recovery_tab(&self.recovery_dir, id);
                self.state.close_tab(id);
            }
            self.editor_view.clear_transient_on_tab_switch();
            self.prune_closed_tab_textures();
            if quit_after {
                self.allow_close = true;
            }
        } else {
            // Defer closing clean tabs until dirty tabs are confirmed so Cancel keeps everything intact.
            self.pending_clean_close = clean;
            self.modal = Some(ModalDialog::UnsavedChanges {
                tab_queue: dirty,
                quit_after,
            });
        }
        self.state.find.dirty = true;
    }

    fn finish_unsaved_tab_closed(
        &mut self,
        ctx: &egui::Context,
        tab_id: u64,
        remaining: Vec<u64>,
        quit_after: bool,
    ) {
        recovery::remove_recovery_tab(&self.recovery_dir, tab_id);
        self.state.close_tab(tab_id);
        self.editor_view.clear_transient_on_tab_switch();
        self.prune_closed_tab_textures();
        if remaining.is_empty() {
            self.flush_pending_clean_close();
            if quit_after {
                if let Some(info) = self.pending_update.take() {
                    self.begin_update_download(ctx, info);
                } else if !self.pending_recovery.is_empty() {
                    self.show_crash_recovery_modal();
                } else {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        } else {
            self.modal = Some(ModalDialog::UnsavedChanges {
                tab_queue: remaining,
                quit_after,
            });
        }
    }

    fn flush_pending_clean_close(&mut self) {
        let clean = std::mem::take(&mut self.pending_clean_close);
        for id in clean {
            recovery::remove_recovery_tab(&self.recovery_dir, id);
            self.state.close_tab(id);
        }
        self.editor_view.clear_transient_on_tab_switch();
        self.prune_closed_tab_textures();
    }

    fn do_copy(&mut self) {
        let tab = self.state.active_tab();
        if tab.selection.is_collapsed() {
            return;
        }
        let plain = editor::selected_plain_text(&tab.doc, &tab.selection);
        let rich = editor::selected_runs_clone(&tab.doc, &tab.selection);
        self.state.rich_clipboard = Some(rich);
        write_system_clipboard_text(&plain);
    }

    fn do_cut(&mut self) {
        let tab = self.state.active_tab();
        if tab.selection.is_collapsed() {
            return;
        }
        self.do_copy();
        let tab = self.state.active_tab_mut();
        tab.history
            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
        if editor::delete_selection(&mut tab.doc, &mut tab.selection) {
            tab.mark_modified();
            self.state.find.dirty = true;
        }
    }

    fn do_paste(&mut self, plain_only: bool) {
        let sys_text = read_system_clipboard_text();
        let use_rich = if !plain_only {
            if let Some(blocks) = self.state.rich_clipboard.as_ref() {
                // Only use in-app rich clipboard if system clipboard matches its plain text or was unavailable.
                let rich_plain: String = blocks
                    .iter()
                    .map(Block::plain_text)
                    .collect::<Vec<_>>()
                    .join("\n");
                sys_text.as_deref().is_none_or(|s| s == rich_plain)
            } else {
                false
            }
        } else {
            false
        };

        if use_rich {
            if let Some(blocks) = self.state.rich_clipboard.clone() {
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                editor::paste_rich_blocks(&mut tab.doc, &mut tab.selection, &blocks);
                tab.sync_typing_format();
                tab.mark_modified();
                self.state.find.dirty = true;
                self.editor_view.ensure_caret_visible = true;
                self.editor_view.reset_caret_blink();
                return;
            }
        }

        if let Some(text) = sys_text {
            if !text.is_empty() {
                let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                let fmt = tab.typing_format.clone();
                editor::insert_plain_text(&mut tab.doc, &mut tab.selection, &fmt, &normalized);
                tab.mark_modified();
                self.state.find.dirty = true;
                self.editor_view.ensure_caret_visible = true;
                self.editor_view.reset_caret_blink();
            }
        }
    }

    fn do_undo(&mut self) {
        let tab = self.state.active_tab_mut();
        if tab.history.undo(&mut tab.doc, &mut tab.selection) {
            tab.table_focus = None;
            tab.selected_image_block = None;
            tab.sync_typing_format();
            tab.bump_revision();
            tab.sync_modified_from_history();
            self.state.find.dirty = true;
            self.editor_view.ensure_caret_visible = true;
            self.editor_view.reset_caret_blink();
        }
    }

    fn do_redo(&mut self) {
        let tab = self.state.active_tab_mut();
        if tab.history.redo(&mut tab.doc, &mut tab.selection) {
            tab.table_focus = None;
            tab.selected_image_block = None;
            tab.sync_typing_format();
            tab.bump_revision();
            tab.sync_modified_from_history();
            self.state.find.dirty = true;
            self.editor_view.ensure_caret_visible = true;
            self.editor_view.reset_caret_blink();
        }
    }

    fn apply_format_op(&mut self, op: FormatOp) {
        let tab = self.state.active_tab_mut();
        let before_doc = if !tab.selection.is_collapsed() {
            Some((tab.doc.clone(), tab.selection))
        } else {
            None
        };
        let mutated = editor::apply_inline_format(
            &mut tab.doc,
            &mut tab.selection,
            &mut tab.typing_format,
            op,
        );
        if mutated {
            if let Some((prev_doc, prev_sel)) = before_doc {
                tab.history
                    .record_before(&prev_doc, prev_sel, EditCoalesceKind::None);
            }
            tab.mark_modified();
        } else {
            tab.bump_revision();
        }
        self.editor_view.reset_caret_blink();
    }

    fn handle_top_bar_action(&mut self, ctx: &egui::Context, action: TopBarAction) {
        match action {
            TopBarAction::NewBlankTab => {
                let doc = self.state.new_blank_document();
                self.state.add_tab(doc);
                self.editor_view.clear_transient_on_tab_switch();
                self.focus_editor(ctx);
                self.state.find.dirty = true;
            }
            TopBarAction::NewFromTemplateDialog => {
                self.modal = Some(ModalDialog::NewFromTemplate { selected: 0 });
            }
            TopBarAction::NewTemplate(tpl) => {
                let mut doc = tpl.create();
                doc.page_setup.paper_theme = self.state.settings.default_paper_theme;
                doc.page_setup.size = self.state.settings.default_page_size;
                doc.page_setup.view_mode = self.state.settings.default_view_mode;
                self.state.add_tab(doc);
                self.editor_view.clear_transient_on_tab_switch();
                self.focus_editor(ctx);
                self.state.find.dirty = true;
                self.show_toast(format!("Created {}", tpl.label()));
            }
            TopBarAction::Open => self.open_file_dialog(),
            TopBarAction::OpenRecent(path) => self.open_file_path(path),
            TopBarAction::ClearRecent => {
                self.state.settings.recent_files.clear();
                self.persist_settings();
                self.show_toast("Cleared recent files");
            }
            TopBarAction::Save => {
                let id = self.state.active_tab().id;
                self.save_tab(id, false);
            }
            TopBarAction::SaveAs => {
                let id = self.state.active_tab().id;
                self.save_tab(id, true);
            }
            TopBarAction::ExportDialog => {
                self.modal = Some(ModalDialog::Export {
                    format: ExportFormat::Pdf,
                });
            }
            TopBarAction::QuickExportPdf => {
                self.export_active_tab(ExportFormat::Pdf);
            }
            TopBarAction::CloseTab(id) => {
                self.request_close_tabs(vec![id], false);
            }
            TopBarAction::CloseOthers(keep_id) => {
                let others: Vec<u64> = self
                    .state
                    .tabs
                    .iter()
                    .filter(|t| t.id != keep_id)
                    .map(|t| t.id)
                    .collect();
                self.request_close_tabs(others, false);
            }
            TopBarAction::CloseTabsToRight(id) => {
                if let Some(pos) = self.state.tabs.iter().position(|t| t.id == id) {
                    let right: Vec<u64> = self.state.tabs[pos + 1..]
                        .iter()
                        .map(|t| t.id)
                        .collect();
                    self.request_close_tabs(right, false);
                }
            }
            TopBarAction::DuplicateTab(id) => {
                if self.state.duplicate_tab(id).is_some() {
                    self.editor_view.clear_transient_on_tab_switch();
                    self.focus_editor(ctx);
                    self.state.find.dirty = true;
                }
            }
            TopBarAction::ReopenClosedTab => {
                if self.state.reopen_closed_tab() {
                    self.editor_view.clear_transient_on_tab_switch();
                    self.focus_editor(ctx);
                    self.state.find.dirty = true;
                }
            }
            TopBarAction::PageSetupDialog => {
                let draft = self.state.active_tab().doc.page_setup.clone();
                self.modal = Some(ModalDialog::PageSetup { draft });
            }
            TopBarAction::Quit => {
                if matches!(
                    self.modal,
                    Some(ModalDialog::Update(UpdateDialogState::Downloading { .. }))
                ) {
                    return;
                }
                if !self.pending_recovery.is_empty()
                    || matches!(self.modal, Some(ModalDialog::CrashRecovery { .. }))
                {
                    self.show_crash_recovery_modal();
                    return;
                }
                let all_ids: Vec<u64> = self.state.tabs.iter().map(|t| t.id).collect();
                self.request_close_tabs(all_ids, true);
                if self.allow_close {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }

            TopBarAction::SelectTab(id) => {
                if self.state.select_tab(id) {
                    self.editor_view.clear_transient_on_tab_switch();
                    self.focus_editor(ctx);
                    self.state.find.dirty = true;
                }
            }
            TopBarAction::ReorderTab { from, to } => {
                self.state.reorder_tab(from, to);
            }

            TopBarAction::Undo => {
                self.do_undo();
                self.focus_editor(ctx);
            }
            TopBarAction::Redo => {
                self.do_redo();
                self.focus_editor(ctx);
            }
            TopBarAction::Cut => {
                self.do_cut();
                self.focus_editor(ctx);
            }
            TopBarAction::Copy => {
                self.do_copy();
                self.focus_editor(ctx);
            }
            TopBarAction::Paste => {
                self.do_paste(false);
                self.focus_editor(ctx);
            }
            TopBarAction::PastePlainText => {
                self.do_paste(true);
                self.focus_editor(ctx);
            }
            TopBarAction::SelectAll => {
                let tab = self.state.active_tab_mut();
                tab.table_focus = None;
                editor::select_all(&tab.doc, &mut tab.selection);
                self.focus_editor(ctx);
            }
            TopBarAction::OpenFind => {
                self.open_find_bar(false);
            }
            TopBarAction::OpenFindReplace => {
                self.open_find_bar(true);
            }
            TopBarAction::FindQueryChanged => {
                self.state.find.dirty = true;
                self.state.find.current_match = 0;
                self.refresh_find_matches();
                if !self.state.find.matches.is_empty() {
                    self.focus_current_find_match();
                }
            }
            TopBarAction::FindNext => {
                if self.state.find.dirty {
                    self.refresh_find_matches();
                }
                let n = self.state.find.matches.len();
                if n > 0 {
                    self.state.find.current_match = (self.state.find.current_match + 1) % n;
                    self.focus_current_find_match();
                }
            }
            TopBarAction::FindPrev => {
                if self.state.find.dirty {
                    self.refresh_find_matches();
                }
                let n = self.state.find.matches.len();
                if n > 0 {
                    self.state.find.current_match = (self.state.find.current_match + n - 1) % n;
                    self.focus_current_find_match();
                }
            }
            TopBarAction::ReplaceCurrent => {
                if self.state.find.dirty {
                    self.refresh_find_matches();
                }
                if let Some(m) = self
                    .state
                    .find
                    .matches
                    .get(self.state.find.current_match)
                    .copied()
                {
                    let repl = self.state.find.replace.clone();
                    let repl_chars = repl.chars().count();
                    let next_after = (m.block, m.start_char + repl_chars);
                    let tab = self.state.active_tab_mut();
                    tab.history
                        .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                    if editor::replace_match(&mut tab.doc, &m, &repl) {
                        tab.mark_modified();
                        self.state.find.dirty = true;
                        self.refresh_find_matches();
                        if self.state.find.matches.is_empty() {
                            let tab = self.state.active_tab_mut();
                            let pos = tab.doc.clamp_pos(DocPosition {
                                block: m.block,
                                offset: m.start_char + repl_chars,
                            });
                            tab.selection = DocSelection::collapsed(pos);
                        } else {
                            // Advance past the replaced text so self-containing replacements (e.g. "cat" -> "category") never loop.
                            let next_idx = self
                                .state
                                .find
                                .matches
                                .iter()
                                .position(|cand| (cand.block, cand.start_char) >= next_after)
                                .unwrap_or(0);
                            self.state.find.current_match = next_idx;
                            self.focus_current_find_match();
                        }
                    }
                }
            }
            TopBarAction::ReplaceAll => {
                let query = self.state.find.query.clone();
                let repl = self.state.find.replace.clone();
                let opts = FindOptions {
                    case_sensitive: self.state.find.case_sensitive,
                    whole_word: self.state.find.whole_word,
                };
                let tab = self.state.active_tab_mut();
                let prev_doc = tab.doc.clone();
                let prev_sel = tab.selection;
                let count = editor::replace_all(&mut tab.doc, &query, &repl, opts);
                if count > 0 {
                    tab.history
                        .record_before(&prev_doc, prev_sel, EditCoalesceKind::None);
                    tab.selection = DocSelection::collapsed(tab.doc.clamp_pos(tab.selection.focus));
                    tab.mark_modified();
                    self.state.find.dirty = true;
                    self.refresh_find_matches();
                    self.show_toast(format!("Replaced {count} occurrence(s)"));
                } else {
                    self.show_toast("No matches found");
                }
            }
            TopBarAction::CloseFind => {
                self.state.find.open = false;
                self.state.find.matches.clear();
                self.focus_editor(ctx);
            }

            TopBarAction::SetBlockStyle(style) => {
                self.mutate_with_undo(|tab| {
                    editor::set_block_style(&mut tab.doc, &tab.selection, style)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::ApplyFormat(op) => {
                self.apply_format_op(op);
                self.focus_editor(ctx);
            }
            TopBarAction::SetAlignment(align) => {
                self.mutate_with_undo(|tab| {
                    editor::set_alignment(&mut tab.doc, &tab.selection, align)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleList(list) => {
                self.mutate_with_undo(|tab| {
                    editor::toggle_list(&mut tab.doc, &tab.selection, list)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::IndentIncrease => {
                self.mutate_with_undo(|tab| {
                    editor::adjust_indent(&mut tab.doc, &tab.selection, 1)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::IndentDecrease => {
                self.mutate_with_undo(|tab| {
                    editor::adjust_indent(&mut tab.doc, &tab.selection, -1)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::SetLineSpacing(spacing) => {
                self.mutate_with_undo(|tab| {
                    editor::set_line_spacing(&mut tab.doc, &tab.selection, spacing)
                });
                self.focus_editor(ctx);
            }

            TopBarAction::InsertTableDialog => {
                self.modal = Some(ModalDialog::InsertTable {
                    rows: 3,
                    cols: 3,
                    header_row: true,
                });
            }
            TopBarAction::InsertImageFile => {
                self.insert_image_from_dialog();
                self.focus_editor(ctx);
            }
            TopBarAction::InsertLinkDialog => {
                let tab = self.state.active_tab();
                let selected_text = if !tab.selection.is_collapsed() {
                    editor::selected_plain_text(&tab.doc, &tab.selection)
                } else {
                    String::new()
                };
                let existing_url =
                    editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format)
                        .link
                        .unwrap_or_default();
                self.modal = Some(ModalDialog::InsertLink {
                    text: selected_text,
                    url: existing_url,
                    focus_requested: true,
                });
            }
            TopBarAction::InsertHorizontalRule => {
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                editor::insert_block_after_caret(
                    &mut tab.doc,
                    &mut tab.selection,
                    Block::HorizontalRule,
                );
                tab.mark_modified();
                self.editor_view.ensure_caret_visible = true;
                self.focus_editor(ctx);
            }
            TopBarAction::InsertPageBreak => {
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                editor::insert_block_after_caret(
                    &mut tab.doc,
                    &mut tab.selection,
                    Block::PageBreak,
                );
                tab.mark_modified();
                self.editor_view.ensure_caret_visible = true;
                self.focus_editor(ctx);
            }
            TopBarAction::InsertCodeBlock => {
                self.mutate_with_undo(|tab| {
                    editor::set_block_style(&mut tab.doc, &tab.selection, BlockStyle::CodeBlock)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::InsertCallout => {
                self.mutate_with_undo(|tab| {
                    editor::set_block_style(&mut tab.doc, &tab.selection, BlockStyle::Callout)
                });
                self.focus_editor(ctx);
            }
            TopBarAction::AddCommentDialog => {
                let tab = self.state.active_tab();
                let quote = if !tab.selection.is_collapsed() {
                    editor::selected_plain_text(&tab.doc, &tab.selection)
                } else {
                    tab.doc
                        .blocks
                        .get(tab.selection.focus.block)
                        .map(Block::plain_text)
                        .unwrap_or_default()
                };
                let trimmed_quote: String = quote.trim().chars().take(80).collect();
                self.modal = Some(ModalDialog::AddComment {
                    quote: trimmed_quote,
                    text: String::new(),
                    focus_requested: true,
                });
            }

            TopBarAction::ZoomIn => {
                let next = crate::state::next_zoom_in(self.state.active_tab().zoom);
                self.state.active_tab_mut().set_zoom(next);
            }
            TopBarAction::ZoomOut => {
                let next = crate::state::next_zoom_out(self.state.active_tab().zoom);
                self.state.active_tab_mut().set_zoom(next);
            }
            TopBarAction::Zoom100 => {
                self.state.active_tab_mut().set_zoom(1.0);
            }
            TopBarAction::ZoomFit => {
                let setup = &self.state.active_tab().doc.page_setup;
                let (page_w, _) = setup.page_dimensions_pt();
                let fit = match setup.view_mode {
                    ViewMode::Paginated => {
                        ((self.last_canvas_width - 56.0) / (page_w * 1.25)).clamp(0.5, 2.5)
                    }
                    ViewMode::Pageless => {
                        let denom = setup.content_width_pt() * 1.25 + 96.0;
                        ((self.last_canvas_width - 56.0) / denom).clamp(0.5, 2.5)
                    }
                };
                self.state.active_tab_mut().set_zoom(fit);
            }
            TopBarAction::ToggleLeftSidebar => {
                if self.state.focus_mode {
                    self.state.focus_mode = false;
                }
                self.state.settings.left_sidebar_open = !self.state.settings.left_sidebar_open;
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleRightSidebar => {
                if self.state.focus_mode {
                    self.state.focus_mode = false;
                }
                self.state.settings.right_sidebar_open = !self.state.settings.right_sidebar_open;
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleZenMode => {
                if self.state.focus_mode {
                    self.state.focus_mode = false;
                }
                self.state.toggle_zen_panels();
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleFocusMode => {
                self.state.toggle_focus_mode();
                self.focus_editor(ctx);
                if self.state.focus_mode {
                    self.show_toast("Focus mode — press F11 or Esc to exit");
                }
            }
            TopBarAction::SetViewMode(mode) => {
                let changed = self.state.active_tab().doc.page_setup.view_mode != mode;
                if changed {
                    let tab = self.state.active_tab_mut();
                    tab.history
                        .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                    tab.doc.page_setup.view_mode = mode;
                    tab.mark_modified();
                }
                self.state.settings.default_view_mode = mode;
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::SetPaperTheme(pt) => {
                let changed = self.state.active_tab().doc.page_setup.paper_theme != pt;
                if changed {
                    let tab = self.state.active_tab_mut();
                    tab.history
                        .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                    tab.doc.page_setup.paper_theme = pt;
                    tab.mark_modified();
                }
                self.state.settings.default_paper_theme = pt;
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleRuler => {
                self.state.settings.show_ruler = !self.state.settings.show_ruler;
                self.persist_settings();
                self.focus_editor(ctx);
            }
            TopBarAction::ToggleFormattingMarks => {
                self.state.settings.show_formatting_marks =
                    !self.state.settings.show_formatting_marks;
                self.persist_settings();
                self.focus_editor(ctx);
            }

            TopBarAction::ShowStatsDialog => {
                self.modal = Some(ModalDialog::DocStats);
            }
            TopBarAction::ShowSettingsDialog => {
                self.modal = Some(ModalDialog::Settings);
            }
            TopBarAction::ShowShortcutsDialog => {
                self.modal = Some(ModalDialog::Shortcuts);
            }
            TopBarAction::ShowAboutDialog => {
                self.modal = Some(ModalDialog::About);
            }
        }
    }

    fn open_find_bar(&mut self, show_replace: bool) {
        let prefill = {
            let tab = self.state.active_tab();
            if !tab.selection.is_collapsed() {
                let s = editor::selected_plain_text(&tab.doc, &tab.selection);
                if !s.contains('\n') && s.len() <= 80 {
                    Some(s)
                } else {
                    None
                }
            } else {
                None
            }
        };
        self.state.find.open = true;
        self.state.find.show_replace = show_replace;
        self.state.find.focus_requested = true;
        if let Some(q) = prefill {
            self.state.find.query = q;
        }
        self.state.find.dirty = true;
        self.state.find.current_match = 0;
        self.refresh_find_matches();
        if !self.state.find.matches.is_empty() {
            self.focus_current_find_match();
        }
    }

    fn mutate_with_undo(&mut self, f: impl FnOnce(&mut crate::state::TabDoc) -> bool) -> bool {
        let tab = self.state.active_tab_mut();
        let prev_doc = tab.doc.clone();
        let prev_sel = tab.selection;
        let changed = f(tab);
        if changed {
            tab.history
                .record_before(&prev_doc, prev_sel, EditCoalesceKind::None);
            tab.mark_modified();
            self.state.find.dirty = true;
        }
        changed
    }

    fn handle_outline_action(&mut self, ctx: &egui::Context, action: OutlineAction) {
        match action {
            OutlineAction::None => {}
            OutlineAction::JumpToBlock(block_idx) => {
                let tab = self.state.active_tab_mut();
                if !tab.doc.blocks.is_empty() {
                    let target = block_idx.min(tab.doc.blocks.len() - 1);
                    tab.table_focus = None;
                    tab.selected_image_block = None;
                    tab.selection = DocSelection::collapsed(DocPosition {
                        block: target,
                        offset: 0,
                    });
                    tab.sync_typing_format();
                    self.editor_view.scroll_to_block = Some(target);
                    self.focus_editor(ctx);
                }
            }
            OutlineAction::AddComment => {
                let tab = self.state.active_tab();
                let quote = if !tab.selection.is_collapsed() {
                    editor::selected_plain_text(&tab.doc, &tab.selection)
                } else {
                    tab.doc
                        .blocks
                        .get(tab.selection.focus.block)
                        .map(Block::plain_text)
                        .unwrap_or_default()
                };
                let trimmed_quote: String = quote.trim().chars().take(80).collect();
                self.modal = Some(ModalDialog::AddComment {
                    quote: trimmed_quote,
                    text: String::new(),
                    focus_requested: true,
                });
            }
            OutlineAction::ResolveComment(id) => {
                let tab = self.state.active_tab_mut();
                if let Some(c) = tab.doc.comments.iter_mut().find(|c| c.id == id) {
                    c.resolved = !c.resolved;
                    tab.mark_modified();
                }
            }
            OutlineAction::DeleteComment(id) => {
                let tab = self.state.active_tab_mut();
                let before = tab.doc.comments.len();
                tab.doc.comments.retain(|c| c.id != id);
                if tab.doc.comments.len() != before {
                    tab.mark_modified();
                }
            }
            OutlineAction::SetWordGoal(goal) => {
                let tab = self.state.active_tab_mut();
                tab.doc.word_goal = goal;
                tab.mark_modified();
            }
        }
    }

    fn handle_inspector_action(&mut self, ctx: &egui::Context, action: InspectorAction) {
        match action {
            InspectorAction::None => {}
            InspectorAction::SetBlockStyle(style) => {
                self.mutate_with_undo(|tab| {
                    editor::set_block_style(&mut tab.doc, &tab.selection, style)
                });
                self.focus_editor(ctx);
            }
            InspectorAction::ApplyFormat(op) => {
                self.apply_format_op(op);
            }
            InspectorAction::SetAlignment(align) => {
                self.mutate_with_undo(|tab| {
                    editor::set_alignment(&mut tab.doc, &tab.selection, align)
                });
                self.focus_editor(ctx);
            }
            InspectorAction::ToggleList(list) => {
                self.mutate_with_undo(|tab| {
                    editor::toggle_list(&mut tab.doc, &tab.selection, list)
                });
                self.focus_editor(ctx);
            }
            InspectorAction::AdjustIndent(delta) => {
                self.mutate_with_undo(|tab| {
                    editor::adjust_indent(&mut tab.doc, &tab.selection, delta)
                });
                self.focus_editor(ctx);
            }
            InspectorAction::SetLineSpacing(spacing) => {
                self.mutate_with_undo(|tab| {
                    editor::set_line_spacing(&mut tab.doc, &tab.selection, spacing)
                });
            }
            InspectorAction::SetParagraphSpacing { before, after } => {
                self.mutate_with_undo(|tab| {
                    editor::set_paragraph_spacing(&mut tab.doc, &tab.selection, before, after)
                });
            }
            InspectorAction::PageSetupChanged => {
                let tab = self.state.active_tab_mut();
                tab.mark_modified();
            }
            InspectorAction::TableAddRow => {
                self.mutate_with_undo(|tab| {
                    active_table_block_and_row(tab)
                        .is_some_and(|(bidx, row)| editor::table_add_row(&mut tab.doc, bidx, row))
                });
            }
            InspectorAction::TableRemoveRow => {
                let changed = self.mutate_with_undo(|tab| {
                    active_table_block_and_row(tab).is_some_and(|(bidx, row)| {
                        editor::table_remove_row(&mut tab.doc, bidx, row)
                    })
                });
                if changed {
                    let tab = self.state.active_tab_mut();
                    if let Some(tf) = &mut tab.table_focus {
                        if let Some(Block::Table(t)) = tab.doc.blocks.get(tf.block_idx) {
                            tf.row = tf.row.min(t.num_rows().saturating_sub(1));
                        }
                    }
                }
            }
            InspectorAction::TableAddCol => {
                self.mutate_with_undo(|tab| {
                    active_table_block_and_col(tab)
                        .is_some_and(|(bidx, col)| editor::table_add_col(&mut tab.doc, bidx, col))
                });
            }
            InspectorAction::TableRemoveCol => {
                let changed = self.mutate_with_undo(|tab| {
                    active_table_block_and_col(tab).is_some_and(|(bidx, col)| {
                        editor::table_remove_col(&mut tab.doc, bidx, col)
                    })
                });
                if changed {
                    let tab = self.state.active_tab_mut();
                    if let Some(tf) = &mut tab.table_focus {
                        if let Some(Block::Table(t)) = tab.doc.blocks.get(tf.block_idx) {
                            tf.col = tf.col.min(t.num_cols().saturating_sub(1));
                        }
                    }
                }
            }
            InspectorAction::TableToggleHeader => {
                self.mutate_with_undo(|tab| {
                    if let Some((bidx, _)) = active_table_block_and_row(tab) {
                        if let Some(Block::Table(t)) = tab.doc.blocks.get_mut(bidx) {
                            t.header_row = !t.header_row;
                            return true;
                        }
                    }
                    false
                });
            }
            InspectorAction::DeleteBlock(bidx) => {
                let tab = self.state.active_tab_mut();
                if bidx < tab.doc.blocks.len() {
                    tab.history
                        .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                    tab.doc.blocks.remove(bidx);
                    tab.doc.ensure_non_empty();
                    let new_idx = bidx.min(tab.doc.blocks.len() - 1);
                    tab.selection = DocSelection::collapsed(DocPosition {
                        block: new_idx,
                        offset: 0,
                    });
                    tab.table_focus = None;
                    tab.selected_image_block = None;
                    tab.mark_modified();
                    self.state.find.dirty = true;
                    self.focus_editor(ctx);
                }
            }
            InspectorAction::ImageWidthChanged { block_idx, width } => {
                let tab = self.state.active_tab_mut();
                let clamped = width.clamp(0.15, 1.0);
                if let Some(Block::Image(img)) = tab.doc.blocks.get(block_idx) {
                    if (img.width_fraction - clamped).abs() > 1e-4 {
                        tab.history.record_before(
                            &tab.doc,
                            tab.selection,
                            EditCoalesceKind::InsertText,
                        );
                        if let Some(Block::Image(img)) = tab.doc.blocks.get_mut(block_idx) {
                            img.width_fraction = clamped;
                        }
                        tab.mark_modified();
                    }
                }
            }
            InspectorAction::ImageAlignChanged { block_idx, align } => {
                let tab = self.state.active_tab_mut();
                if let Some(Block::Image(img)) = tab.doc.blocks.get(block_idx) {
                    if img.align != align {
                        tab.history
                            .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                        if let Some(Block::Image(img)) = tab.doc.blocks.get_mut(block_idx) {
                            img.align = align;
                        }
                        tab.mark_modified();
                    }
                }
            }
            InspectorAction::ImageCaptionChanged { block_idx, caption } => {
                let tab = self.state.active_tab_mut();
                if let Some(Block::Image(img)) = tab.doc.blocks.get(block_idx) {
                    if img.caption != caption {
                        tab.history.record_before(
                            &tab.doc,
                            tab.selection,
                            EditCoalesceKind::InsertText,
                        );
                        if let Some(Block::Image(img)) = tab.doc.blocks.get_mut(block_idx) {
                            img.caption = caption;
                        }
                        tab.mark_modified();
                    }
                }
            }
        }
    }

    fn handle_dialog_outcome(&mut self, ctx: &egui::Context, outcome: DialogOutcome) {
        match outcome {
            DialogOutcome::None => {}
            DialogOutcome::Close => {
                self.modal = None;
                if !self.pending_recovery.is_empty() {
                    self.show_crash_recovery_modal();
                } else {
                    self.focus_editor(ctx);
                }
            }
            DialogOutcome::CreateFromTemplate(tpl) => {
                self.modal = None;
                self.handle_top_bar_action(ctx, TopBarAction::NewTemplate(tpl));
            }
            DialogOutcome::ApplyPageSetup(setup) => {
                self.modal = None;
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                tab.doc.page_setup = setup;
                tab.mark_modified();
                self.focus_editor(ctx);
                self.show_toast("Updated page setup");
            }
            DialogOutcome::ConfirmExport(fmt) => {
                self.modal = None;
                self.export_active_tab(fmt);
                self.focus_editor(ctx);
            }
            DialogOutcome::ConfirmInsertTable {
                rows,
                cols,
                header_row,
            } => {
                self.modal = None;
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                let block = Block::Table(TableBlock::new(rows, cols, header_row));
                editor::insert_block_after_caret(&mut tab.doc, &mut tab.selection, block);
                tab.mark_modified();
                self.state.find.dirty = true;
                self.editor_view.ensure_caret_visible = true;
                self.focus_editor(ctx);
                self.show_toast(format!("Inserted {rows}×{cols} table"));
            }
            DialogOutcome::ConfirmInsertLink { text, url } => {
                self.modal = None;
                let url = url.trim().to_string();
                let link_opt = if url.is_empty() { None } else { Some(url.clone()) };
                let tab = self.state.active_tab_mut();
                tab.history
                    .record_before(&tab.doc, tab.selection, EditCoalesceKind::None);
                if tab.selection.is_collapsed() {
                    let display = if text.trim().is_empty() {
                        url
                    } else {
                        text
                    };
                    if !display.is_empty() {
                        let mut fmt = tab.typing_format.clone();
                        fmt.link = link_opt;
                        editor::insert_plain_text(
                            &mut tab.doc,
                            &mut tab.selection,
                            &fmt,
                            &display,
                        );
                        tab.typing_format.link = None;
                    } else if link_opt.is_none() {
                        tab.typing_format.link = None;
                    }
                } else {
                    let current_sel_text = editor::selected_plain_text(&tab.doc, &tab.selection);
                    if !text.is_empty() && text != current_sel_text {
                        let mut fmt =
                            editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format);
                        fmt.link = link_opt;
                        editor::insert_plain_text(&mut tab.doc, &mut tab.selection, &fmt, &text);
                        tab.typing_format.link = None;
                    } else {
                        editor::apply_inline_format(
                            &mut tab.doc,
                            &mut tab.selection,
                            &mut tab.typing_format,
                            FormatOp::SetLink(link_opt),
                        );
                    }
                }
                tab.mark_modified();
                self.focus_editor(ctx);
            }
            DialogOutcome::ConfirmAddComment { quote, text } => {
                self.modal = None;
                if !text.trim().is_empty() {
                    let tab = self.state.active_tab_mut();
                    let block_idx = tab.selection.focus.block;
                    tab.doc.add_comment(block_idx, quote, text.trim().to_string());
                    tab.mark_modified();
                    self.outline_panel.active_tab = 2;
                    self.state.focus_mode = false;
                    self.state.settings.left_sidebar_open = true;
                    self.show_toast("Added note");
                }
                self.focus_editor(ctx);
            }
            DialogOutcome::UnsavedSave {
                tab_id,
                remaining,
                quit_after,
            } => {
                self.modal = None;
                match self.save_tab_with_context(
                    tab_id,
                    false,
                    true,
                    remaining.clone(),
                    quit_after,
                ) {
                    SaveTabOutcome::Saved => {
                        self.finish_unsaved_tab_closed(ctx, tab_id, remaining, quit_after);
                    }
                    SaveTabOutcome::NeedsOverwriteConfirm => {}
                    SaveTabOutcome::CanceledOrFailed => {
                        self.pending_clean_close.clear();
                        self.pending_update = None;
                    }
                }
            }
            DialogOutcome::UnsavedDiscard {
                tab_id,
                remaining,
                quit_after,
            } => {
                self.modal = None;
                self.finish_unsaved_tab_closed(ctx, tab_id, remaining, quit_after);
            }
            DialogOutcome::UnsavedCancel => {
                self.modal = None;
                self.pending_clean_close.clear();
                self.pending_update = None;
                self.focus_editor(ctx);
            }
            DialogOutcome::RecoverTabs(entries) => {
                self.modal = None;
                let mut recovered = 0usize;
                let mut failed = Vec::new();
                for entry in entries {
                    match recovery::load_recovery_entry(&self.recovery_dir, &entry) {
                        Ok(doc) => {
                            self.state.add_tab(doc);
                            self.state.active_tab_mut().mark_modified();
                            recovered += 1;
                        }
                        Err(_) => {
                            failed.push(entry);
                        }
                    }
                }
                self.pending_recovery = failed;
                if self.pending_recovery.is_empty() {
                    recovery::clear_recovery_dir(&self.recovery_dir);
                    if recovered > 0 {
                        self.show_toast(format!("Recovered {recovered} document(s)"));
                    }
                    if let Some(info) = self.pending_update.take() {
                        self.handle_dialog_outcome(ctx, DialogOutcome::DownloadUpdate(info));
                        return;
                    }
                } else {
                    self.modal = Some(ModalDialog::Alert {
                        title: "Could not recover tabs".to_string(),
                        message: "Some recovered documents could not be decoded. The recovery files were kept.".to_string(),
                    });
                }
                self.focus_editor(ctx);
            }
            DialogOutcome::DiscardRecovery => {
                self.modal = None;
                self.pending_recovery.clear();
                recovery::clear_recovery_dir(&self.recovery_dir);
                if let Some(info) = self.pending_update.take() {
                    self.handle_dialog_outcome(ctx, DialogOutcome::DownloadUpdate(info));
                    return;
                }
                self.focus_editor(ctx);
            }
            DialogOutcome::ConfirmOverwrite { path, pending } => {
                self.modal = None;
                match pending {
                    PendingOverwrite::Save {
                        tab_id,
                        close_after,
                        remaining,
                        quit_after,
                    } => {
                        if self.write_tab_to_path(tab_id, path) {
                            if close_after {
                                self.finish_unsaved_tab_closed(ctx, tab_id, remaining, quit_after);
                            }
                        } else if close_after {
                            self.pending_clean_close.clear();
                            self.pending_update = None;
                        }
                    }
                    PendingOverwrite::Export { format } => {
                        self.write_export_to_path(&path, format);
                    }
                }
            }
            DialogOutcome::CancelOverwrite { pending } => {
                self.modal = None;
                if matches!(pending, PendingOverwrite::Save { close_after: true, .. }) {
                    self.pending_clean_close.clear();
                    self.pending_update = None;
                }
                self.focus_editor(ctx);
            }
            DialogOutcome::DownloadUpdate(info) => {
                if !self.pending_recovery.is_empty() {
                    self.pending_update = Some(info);
                    self.show_crash_recovery_modal();
                    return;
                }
                let dirty: Vec<u64> = self
                    .state
                    .tabs
                    .iter()
                    .filter(|t| t.modified)
                    .map(|t| t.id)
                    .collect();
                if !dirty.is_empty() {
                    self.pending_update = Some(info);
                    self.pending_clean_close.clear();
                    self.modal = Some(ModalDialog::UnsavedChanges {
                        tab_queue: dirty,
                        quit_after: true,
                    });
                } else {
                    self.begin_update_download(ctx, info);
                }
            }
            DialogOutcome::OpenUrl(url) => {
                updater::open_https_url(&url);
            }
            DialogOutcome::SettingsUpdated {
                theme,
                markdown_shortcuts,
                tab_zen_mode,
                check_updates_on_launch,
                check_for_updates,
                closed,
            } => {
                let mut dirty = false;
                if let Some(ct) = theme {
                    self.state.settings.color_theme = ct;
                    self.theme = resolve_theme(ctx, ct);
                    apply_theme(ctx, &self.theme);
                    self.theme_applied = true;
                    dirty = true;
                }
                if let Some(enabled) = markdown_shortcuts {
                    self.state.settings.markdown_shortcuts = enabled;
                    dirty = true;
                }
                if let Some(enabled) = tab_zen_mode {
                    self.state.settings.tab_zen_mode = enabled;
                    dirty = true;
                }
                if let Some(enabled) = check_updates_on_launch {
                    self.state.settings.check_updates_on_launch = enabled;
                    dirty = true;
                }
                if dirty {
                    self.persist_settings();
                }
                if check_for_updates {
                    self.start_update_check(ctx, false);
                } else if closed {
                    self.modal = None;
                    if !self.pending_recovery.is_empty() {
                        self.show_crash_recovery_modal();
                    } else {
                        self.focus_editor(ctx);
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<TopBarAction>) {
        if self.modal.is_some() {
            return;
        }
        let text_widget_focused = ctx.egui_wants_keyboard_input();

        let consume = |mods: egui::Modifiers, key: egui::Key| {
            ctx.input_mut(|i| i.consume_key(mods, key))
        };
        let cmd = egui::Modifiers::COMMAND;
        let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        let cmd_alt = egui::Modifiers::COMMAND | egui::Modifiers::ALT;

        if consume(egui::Modifiers::NONE, egui::Key::F11) {
            actions.push(TopBarAction::ToggleFocusMode);
            return;
        }
        if self.state.find.open {
            if consume(egui::Modifiers::SHIFT, egui::Key::F3) {
                actions.push(TopBarAction::FindPrev);
                return;
            }
            if consume(egui::Modifiers::NONE, egui::Key::F3) {
                actions.push(TopBarAction::FindNext);
                return;
            }
        }
        if !text_widget_focused {
            if self.state.find.open && consume(egui::Modifiers::NONE, egui::Key::Escape) {
                actions.push(TopBarAction::CloseFind);
                return;
            }
            if self.state.focus_mode && consume(egui::Modifiers::NONE, egui::Key::Escape) {
                actions.push(TopBarAction::ToggleFocusMode);
                return;
            }
        }

        // Global file / tab / view / tool shortcuts (COMMAND+SHIFT checked before COMMAND!)
        if consume(cmd_shift, egui::Key::N) {
            actions.push(TopBarAction::NewFromTemplateDialog);
        } else if consume(cmd, egui::Key::N) {
            actions.push(TopBarAction::NewBlankTab);
        } else if consume(cmd_shift, egui::Key::O) {
            actions.push(TopBarAction::ToggleLeftSidebar);
        } else if consume(cmd, egui::Key::O) {
            actions.push(TopBarAction::Open);
        } else if consume(cmd_shift, egui::Key::I) {
            actions.push(TopBarAction::ToggleRightSidebar);
        } else if consume(cmd_shift, egui::Key::C) {
            actions.push(TopBarAction::ShowStatsDialog);
        } else if consume(cmd_shift, egui::Key::S) {
            actions.push(TopBarAction::SaveAs);
        } else if consume(cmd, egui::Key::S) {
            actions.push(TopBarAction::Save);
        } else if consume(cmd, egui::Key::E) {
            actions.push(TopBarAction::ExportDialog);
        } else if consume(cmd, egui::Key::P) {
            actions.push(TopBarAction::QuickExportPdf);
        } else if consume(cmd, egui::Key::W) {
            actions.push(TopBarAction::CloseTab(self.state.active_tab().id));
        } else if consume(cmd_shift, egui::Key::T) {
            actions.push(TopBarAction::ReopenClosedTab);
        } else if consume(cmd, egui::Key::Comma) {
            actions.push(TopBarAction::ShowSettingsDialog);
        } else if consume(cmd, egui::Key::Q) {
            actions.push(TopBarAction::Quit);
        } else if consume(cmd, egui::Key::F) {
            actions.push(TopBarAction::OpenFind);
        } else if consume(cmd, egui::Key::H) {
            actions.push(TopBarAction::OpenFindReplace);
        } else if consume(cmd, egui::Key::Equals) || consume(cmd, egui::Key::Plus) {
            actions.push(TopBarAction::ZoomIn);
        } else if consume(cmd, egui::Key::Minus) {
            actions.push(TopBarAction::ZoomOut);
        } else if consume(cmd_alt, egui::Key::Num0) {
            if !text_widget_focused && self.editor_view.focused {
                actions.push(TopBarAction::SetBlockStyle(BlockStyle::Normal));
            }
        } else if consume(cmd_alt, egui::Key::Num1) {
            if !text_widget_focused && self.editor_view.focused {
                actions.push(TopBarAction::SetBlockStyle(BlockStyle::Heading1));
            }
        } else if consume(cmd_alt, egui::Key::Num2) {
            if !text_widget_focused && self.editor_view.focused {
                actions.push(TopBarAction::SetBlockStyle(BlockStyle::Heading2));
            }
        } else if consume(cmd_alt, egui::Key::Num3) {
            if !text_widget_focused && self.editor_view.focused {
                actions.push(TopBarAction::SetBlockStyle(BlockStyle::Heading3));
            }
        } else if consume(cmd_alt, egui::Key::Num4) {
            if !text_widget_focused && self.editor_view.focused {
                actions.push(TopBarAction::SetBlockStyle(BlockStyle::Heading4));
            }
        } else if consume(cmd, egui::Key::Num0) {
            actions.push(TopBarAction::ZoomFit);
        } else if consume(cmd, egui::Key::Num1) {
            actions.push(TopBarAction::Zoom100);
        } else if !text_widget_focused && self.editor_view.focused {
            // Document editor shortcuts
            if consume(cmd_shift, egui::Key::Z) || consume(cmd, egui::Key::Y) {
                actions.push(TopBarAction::Redo);
            } else if consume(cmd, egui::Key::Z) {
                actions.push(TopBarAction::Undo);
            } else if consume(cmd_shift, egui::Key::X) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleStrikethrough));
            } else if consume(cmd, egui::Key::X) {
                actions.push(TopBarAction::Cut);
            } else if consume(cmd, egui::Key::C) {
                actions.push(TopBarAction::Copy);
            } else if consume(cmd_shift, egui::Key::V) {
                actions.push(TopBarAction::PastePlainText);
            } else if consume(cmd, egui::Key::V) {
                actions.push(TopBarAction::Paste);
            } else if consume(cmd, egui::Key::A) {
                actions.push(TopBarAction::SelectAll);
            } else if consume(cmd, egui::Key::B) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleBold));
            } else if consume(cmd, egui::Key::I) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleItalic));
            } else if consume(cmd, egui::Key::U) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleUnderline));
            } else if consume(cmd, egui::Key::Backtick) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleCode));
            } else if consume(cmd, egui::Key::K) {
                actions.push(TopBarAction::InsertLinkDialog);
            } else if consume(cmd, egui::Key::Backslash) {
                actions.push(TopBarAction::ApplyFormat(FormatOp::ClearFormatting));
            } else if consume(cmd, egui::Key::Enter) {
                actions.push(TopBarAction::InsertPageBreak);
            } else if consume(cmd, egui::Key::CloseBracket) {
                actions.push(TopBarAction::IndentIncrease);
            } else if consume(cmd, egui::Key::OpenBracket) {
                actions.push(TopBarAction::IndentDecrease);
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if self.modal.is_some() {
            return;
        }
        for file in dropped {
            let path = egui::DroppedFile::path(file.as_ref()).to_path_buf();
            if !path.as_os_str().is_empty() {
                self.open_file_path(path);
            }
        }
    }

    fn handle_window_close(&mut self, ctx: &egui::Context) {
        if self.allow_close {
            return;
        }
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if matches!(
            self.modal,
            Some(ModalDialog::Update(UpdateDialogState::Downloading { .. }))
        ) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        if !self.pending_recovery.is_empty()
            || matches!(self.modal, Some(ModalDialog::CrashRecovery { .. }))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !matches!(self.modal, Some(ModalDialog::CrashRecovery { .. })) {
                self.show_crash_recovery_modal();
            }
            return;
        }
        let dirty: Vec<u64> = self
            .state
            .tabs
            .iter()
            .filter(|t| t.modified)
            .map(|t| t.id)
            .collect();
        if !dirty.is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_clean_close.clear();
            self.modal = Some(ModalDialog::UnsavedChanges {
                tab_queue: dirty,
                quit_after: true,
            });
            return;
        }
        self.allow_close = true;
    }

    #[cfg(not(test))]
    fn tick_autosave(&mut self, ctx: &egui::Context) {
        if !self.pending_recovery.is_empty() {
            return;
        }
        let interval = Duration::from_secs(AUTOSAVE_SECS);
        let elapsed = self.last_autosave_check.elapsed();
        if elapsed < interval {
            if self.state.tabs.iter().any(|t| t.needs_autosave()) {
                ctx.request_repaint_after(interval.saturating_sub(elapsed));
            }
            return;
        }
        self.last_autosave_check = Instant::now();
        let dir = self.recovery_dir.clone();
        for tab in &mut self.state.tabs {
            if tab.needs_autosave() && recovery::save_recovery_tab(&dir, tab.id, &tab.doc).is_ok() {
                tab.autosaved_revision = tab.revision;
            }
        }
        if self.state.tabs.iter().any(|t| t.needs_autosave()) {
            ctx.request_repaint_after(interval);
        }
    }

    pub fn render_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.options_initialized {
            disable_ui_zoom_with_keyboard(&ctx);
            self.options_initialized = true;
        }
        self.poll_update_events(&ctx);
        if !self.pending_open_paths.is_empty() && self.modal.is_none() {
            let paths = std::mem::take(&mut self.pending_open_paths);
            for p in paths {
                self.open_file_path(p);
            }
        }

        let desired_theme = resolve_theme(&ctx, self.state.settings.color_theme);
        if !self.theme_applied || desired_theme.dark != self.theme.dark {
            self.theme = desired_theme;
            apply_theme(&ctx, &self.theme);
            self.theme_applied = true;
        }

        self.sync_window_title(&ctx);

        #[cfg(not(test))]
        self.tick_autosave(&ctx);

        self.handle_dropped_files(&ctx);
        self.handle_window_close(&ctx);

        // Handle Ctrl+Tab / Ctrl+Shift+Tab AND plain Tab (Zen mode or editor indent) BEFORE
        // any panels render so egui's built-in FocusDirection::Next traversal never steals Tab
        // onto a toolbar button (matching wooly-paint).
        if self.modal.is_none() {
            let ctrl_tab_pressed = ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Tab,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command || modifiers.ctrl || modifiers.mac_cmd
                    )
                })
            });
            if ctrl_tab_pressed {
                let prev_tab = ctx.input_mut(|i| {
                    i.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::Tab,
                    )
                });
                let next_tab = !prev_tab
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Tab));
                if (prev_tab || next_tab) && self.state.tabs.len() > 1 {
                    let len = self.state.tabs.len();
                    let next_idx = if prev_tab {
                        (self.state.active_tab_idx + len - 1) % len
                    } else {
                        (self.state.active_tab_idx + 1) % len
                    };
                    let target_id = self.state.tabs[next_idx].id;
                    if self.state.select_tab(target_id) {
                        self.editor_view.clear_transient_on_tab_switch();
                        self.state.find.dirty = true;
                    }
                    self.focus_editor(&ctx);
                }
            }

            let in_table = self.state.active_tab().table_focus.is_some();
            let zen_tab_allowed = self.state.settings.tab_zen_mode
                && !in_table
                && !ctx.text_edit_focused()
                && !ctx.any_popup_open();
            if zen_tab_allowed {
                let mut any_plain_tab = false;
                let mut fresh_plain_tab = false;
                ctx.input_mut(|i| {
                    i.events.retain(|e| match e {
                        egui::Event::Key {
                            key: egui::Key::Tab,
                            pressed: true,
                            repeat,
                            modifiers,
                            ..
                        } if !modifiers.any() => {
                            any_plain_tab = true;
                            if !*repeat {
                                fresh_plain_tab = true;
                            }
                            false
                        }
                        _ => true,
                    });
                });
                if any_plain_tab {
                    self.focus_editor(&ctx);
                    if fresh_plain_tab {
                        if self.state.focus_mode {
                            self.state.focus_mode = false;
                        }
                        self.state.toggle_zen_panels();
                        self.persist_settings();
                    }
                }
            } else if !ctx.text_edit_focused() && !ctx.any_popup_open() && self.editor_view.focused {
                // Prevent egui's Tab focus traversal from stealing focus onto toolbar buttons
                // when Tab is configured for document indentation or table navigation.
                let any_tab = ctx.input(|i| {
                    i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key {
                                key: egui::Key::Tab,
                                pressed: true,
                                ..
                            }
                        )
                    })
                });
                if any_tab {
                    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                }
            }
        }

        // Because NativeOptions::clipboard_shortcuts is false, forward Ctrl+C/X/V to focused
        // egui::TextEdit widgets (Find/Replace bar, modals, header/footer inputs, table cells).
        if ctx.egui_wants_keyboard_input() {
            translate_text_clipboard_shortcuts(&ctx, read_system_clipboard_text);
        }

        let (maximized, hover_pos, primary_pressed, content_rect) = ctx.input(|i| {
            (
                i.viewport().maximized.unwrap_or(false),
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
                i.content_rect(),
            )
        });
        handle_csd_resize(
            &ctx,
            self.modal.is_some() || self.editor_view.dragging_selection,
            maximized,
            content_rect,
            hover_pos,
            primary_pressed,
        );

        if self.state.find.open && self.state.find.dirty {
            self.refresh_find_matches();
        }

        let theme = self.theme;
        let mut actions: Vec<TopBarAction> = Vec::new();
        self.handle_shortcuts(&ctx, &mut actions);

        // Top CSD tab strip (exact 38px height matching wooly-paint: 5px top + 28px bar + 5px bottom)
        egui::Panel::top("tab_strip")
            .exact_size(TOP_BAR_HEIGHT)
            .frame(widgets::panel_frame(&theme, egui::Margin::symmetric(8, 5)))
            .show(ui, |ui| {
                top_bar::show_tab_strip(ui, &self.state, &mut self.atlas, &theme, &mut actions);
            });

        // Left Outline / Stats / Notes sidebar
        if self.state.settings.left_sidebar_open && !self.state.focus_mode {
            let left_w = self
                .state
                .settings
                .left_sidebar_width
                .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
            let mut outline_action = OutlineAction::None;
            let resp = egui::Panel::left("outline_panel")
                .resizable(false)
                .exact_size(left_w)
                .frame(widgets::panel_frame(&theme, egui::Margin::same(8)))
                .show(ui, |ui| {
                    outline_action = outline_panel::show_outline_panel(
                        ui,
                        &mut self.outline_panel,
                        &mut self.state,
                        &mut self.atlas,
                        &theme,
                    );
                });
            if self.modal.is_none() {
                if let Some((delta_x, stopped)) = show_sidebar_resize_handle(
                    &ctx,
                    "left_sidebar_resize_handle",
                    resp.response.rect.right(),
                    resp.response.rect.y_range(),
                    &theme,
                ) {
                    if delta_x != 0.0 {
                        self.state.settings.left_sidebar_width =
                            (self.state.settings.left_sidebar_width + delta_x)
                                .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
                    }
                    if stopped {
                        self.persist_settings();
                    }
                }
            }
            self.handle_outline_action(&ctx, outline_action);
        }

        // Right Style / Page Inspector sidebar
        if self.state.settings.right_sidebar_open && !self.state.focus_mode {
            let right_w = self
                .state
                .settings
                .right_sidebar_width
                .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
            let mut inspector_action = InspectorAction::None;
            let resp = egui::Panel::right("inspector_panel")
                .resizable(false)
                .exact_size(right_w)
                .frame(widgets::panel_frame(&theme, egui::Margin::same(8)))
                .show(ui, |ui| {
                    inspector_action = inspector_panel::show_inspector_panel(
                        ui,
                        &mut self.inspector_panel,
                        &mut self.state,
                        &mut self.atlas,
                        &theme,
                    );
                });
            if self.modal.is_none() {
                if let Some((delta_x, stopped)) = show_sidebar_resize_handle(
                    &ctx,
                    "right_sidebar_resize_handle",
                    resp.response.rect.left(),
                    resp.response.rect.y_range(),
                    &theme,
                ) {
                    if delta_x != 0.0 {
                        self.state.settings.right_sidebar_width =
                            (self.state.settings.right_sidebar_width - delta_x)
                                .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
                    }
                    if stopped {
                        self.persist_settings();
                    }
                }
            }
            self.handle_inspector_action(&ctx, inspector_action);
        }

        // Central inset workspace card
        let mut ctx_action: Option<EditorContextAction> = None;
        let mut open_link: Option<String> = None;

        egui::CentralPanel::default()
            .frame(widgets::panel_frame(&theme, egui::Margin::same(8)))
            .show(ui, |ui| {
                widgets::workspace_card_frame(&theme).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let card = ui.max_rect();

                    let show_toolbars = !self.state.focus_mode;
                    let show_ruler = self.state.settings.show_ruler && !self.state.focus_mode;
                    let show_find = self.state.find.open;
                    let find_h = if !show_find {
                        0.0
                    } else if self.state.find.show_replace {
                        64.0
                    } else {
                        36.0
                    };
                    let primary_h = if show_toolbars {
                        WORKSPACE_TOOLBAR_HEIGHT
                    } else {
                        0.0
                    };
                    let secondary_h = if show_toolbars {
                        OPTIONS_BAR_HEIGHT
                    } else {
                        0.0
                    };
                    let ruler_h = if show_ruler { 22.0 } else { 0.0 };
                    let hud_h = STATUS_HUD_HEIGHT;

                    let mut y = card.top();

                    if show_toolbars {
                        let primary_rect = egui::Rect::from_min_max(
                            egui::pos2(card.left(), y),
                            egui::pos2(card.right(), y + primary_h),
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(primary_rect.shrink2(egui::vec2(8.0, 4.0))),
                            |ui| {
                                ui.horizontal_centered(|ui| {
                                    top_bar::show_primary_toolbar(
                                        ui,
                                        &self.state,
                                        &mut self.atlas,
                                        &theme,
                                        &mut actions,
                                    );
                                });
                            },
                        );
                        y += primary_h;
                        ui.painter().hline(
                            card.x_range(),
                            y,
                            egui::Stroke::new(1.0, theme.border_subtle),
                        );
                        y += 1.0;

                        let secondary_rect = egui::Rect::from_min_max(
                            egui::pos2(card.left(), y),
                            egui::pos2(card.right(), y + secondary_h),
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(secondary_rect.shrink2(egui::vec2(8.0, 2.0))),
                            |ui| {
                                ui.horizontal_centered(|ui| {
                                    top_bar::show_secondary_toolbar(
                                        ui,
                                        &self.state,
                                        &mut self.atlas,
                                        &theme,
                                        &mut actions,
                                    );
                                });
                            },
                        );
                        y += secondary_h;
                        ui.painter().hline(
                            card.x_range(),
                            y,
                            egui::Stroke::new(1.0, theme.border_subtle),
                        );
                        y += 1.0;
                    }

                    if show_ruler {
                        let ruler_rect = egui::Rect::from_min_max(
                            egui::pos2(card.left(), y),
                            egui::pos2(card.right(), y + ruler_h),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(ruler_rect), |ui| {
                            editor_view::show_ruler_with_offset(
                                ui,
                                &mut self.state,
                                &theme,
                                self.editor_view.last_scroll_x,
                            );
                        });
                        y += ruler_h;
                        ui.painter().hline(
                            card.x_range(),
                            y,
                            egui::Stroke::new(1.0, theme.border_subtle),
                        );
                        y += 1.0;
                    }

                    if show_find {
                        let find_rect = egui::Rect::from_min_max(
                            egui::pos2(card.left(), y),
                            egui::pos2(card.right(), y + find_h),
                        );
                        ui.painter()
                            .rect_filled(find_rect, 0.0, theme.bg_surface);
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(find_rect.shrink2(egui::vec2(8.0, 3.0))),
                            |ui| {
                                top_bar::show_find_bar(
                                    ui,
                                    &mut self.state,
                                    &mut self.atlas,
                                    &theme,
                                    &mut actions,
                                );
                            },
                        );
                        y += find_h;
                        ui.painter().hline(
                            card.x_range(),
                            y,
                            egui::Stroke::new(1.0, theme.border_subtle),
                        );
                        y += 1.0;
                    }

                    let hud_rect = egui::Rect::from_min_max(
                        egui::pos2(card.left(), (card.bottom() - hud_h).max(y + 1.0)),
                        card.max,
                    );
                    let canvas_rect = egui::Rect::from_min_max(
                        egui::pos2(card.left(), y),
                        egui::pos2(card.right(), (hud_rect.top() - 1.0).max(y + 1.0)),
                    );
                    self.last_canvas_width = canvas_rect.width();

                    ui.scope_builder(egui::UiBuilder::new().max_rect(canvas_rect), |ui| {
                        ui.painter()
                            .rect_filled(canvas_rect, 0.0, theme.canvas_well);
                        let outcome = editor_view::show_editor_canvas(
                            ui,
                            &mut self.state,
                            &mut self.editor_view,
                            &theme,
                            self.modal.is_some(),
                        );
                        self.cursor_line_col = outcome.cursor_line_col;
                        self.current_page = outcome.current_page;
                        self.total_pages = outcome.total_pages;
                        if outcome.doc_changed {
                            self.state.find.dirty = true;
                        }
                        if outcome.open_link.is_some() {
                            open_link = outcome.open_link;
                        }
                        if outcome.request_context_menu_action.is_some() {
                            ctx_action = outcome.request_context_menu_action;
                        }
                    });

                    ui.painter().hline(
                        card.x_range(),
                        hud_rect.top(),
                        egui::Stroke::new(1.0, theme.border_subtle),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(hud_rect.shrink2(egui::vec2(8.0, 2.0))),
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                top_bar::show_status_hud(
                                    ui,
                                    &self.state,
                                    &theme,
                                    self.cursor_line_col,
                                    self.current_page,
                                    self.total_pages,
                                );
                            });
                        },
                    );

                    if self.state.focus_mode {
                        let pill_rect = egui::Rect::from_min_size(
                            egui::pos2(canvas_rect.right() - 122.0, canvas_rect.top() + 10.0),
                            egui::vec2(110.0, 24.0),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pill_rect), |ui| {
                            if widgets::toolbar_action_button(
                                ui,
                                &theme,
                                "Exit Focus (Esc)",
                                false,
                            ) {
                                actions.push(TopBarAction::ToggleFocusMode);
                            }
                        });
                    }

                    self.toast.show_ui(&ctx, &theme, canvas_rect);
                });
            });

        if let Some(url) = open_link {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }

        if let Some(ca) = ctx_action {
            match ca {
                EditorContextAction::Cut => actions.push(TopBarAction::Cut),
                EditorContextAction::Copy => actions.push(TopBarAction::Copy),
                EditorContextAction::Paste => actions.push(TopBarAction::Paste),
                EditorContextAction::SelectAll => actions.push(TopBarAction::SelectAll),
                EditorContextAction::Bold => {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleBold))
                }
                EditorContextAction::Italic => {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleItalic))
                }
                EditorContextAction::Underline => {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::ToggleUnderline))
                }
                EditorContextAction::ClearFormatting => {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::ClearFormatting))
                }
                EditorContextAction::InsertLink => actions.push(TopBarAction::InsertLinkDialog),
                EditorContextAction::AddComment => actions.push(TopBarAction::AddCommentDialog),
            }
        }

        for action in actions {
            self.handle_top_bar_action(&ctx, action);
        }

        if let Some(modal) = self.modal.as_mut() {
            let outcome = dialogs::show_modal_dialog(&ctx, modal, &mut self.state, &theme);
            self.handle_dialog_outcome(&ctx, outcome);
        }

        if self.modal.is_none() && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            paint_drop_files_overlay(
                &ctx,
                &theme,
                self.editor_view.last_viewport_rect,
                "Drop document to open (.wdoc, .md, .docx, .html, .txt)",
            );
        }

        paint_csd_border(&ctx, &theme, content_rect, maximized);
    }
}

impl eframe::App for WoolyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_ui(ui);
    }

    fn on_exit(&mut self) {
        if self.allow_close && self.pending_recovery.is_empty() {
            recovery::clear_recovery_dir(&self.recovery_dir);
        }
        settings::save_settings(&self.state.settings);
        settings::flush_settings();
    }
}

fn export_known_extensions(format: ExportFormat) -> &'static [&'static str] {
    match format {
        ExportFormat::Wdoc => &["wdoc"],
        ExportFormat::Markdown => &["md", "markdown"],
        ExportFormat::Docx => &["docx"],
        ExportFormat::Html => &["html", "htm"],
        ExportFormat::Pdf => &["pdf"],
        ExportFormat::PlainText => &["txt"],
    }
}

fn has_known_extension(path: &Path, known: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| known.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Append `default_ext` when `path` lacks a known extension.
/// Returns `true` when the resulting path already exists on disk (requiring in-app confirmation).
fn append_default_extension_if_missing(
    path: &mut PathBuf,
    default_ext: &str,
    known: &[&str],
) -> bool {
    if has_known_extension(path, known) {
        return false;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .unwrap_or_default();
    if name.is_empty() {
        path.set_extension(default_ext);
    } else {
        path.set_file_name(format!("{name}.{default_ext}"));
    }
    path.exists()
}

fn active_table_block_and_row(tab: &crate::state::TabDoc) -> Option<(usize, usize)> {
    if let Some(tf) = tab.table_focus {
        return Some((tf.block_idx, tf.row));
    }
    let idx = tab.selection.focus.block;
    if let Some(Block::Table(t)) = tab.doc.blocks.get(idx) {
        return Some((idx, t.num_rows().saturating_sub(1)));
    }
    None
}

fn active_table_block_and_col(tab: &crate::state::TabDoc) -> Option<(usize, usize)> {
    if let Some(tf) = tab.table_focus {
        return Some((tf.block_idx, tf.col));
    }
    let idx = tab.selection.focus.block;
    if let Some(Block::Table(t)) = tab.doc.blocks.get(idx) {
        return Some((idx, t.num_cols().saturating_sub(1)));
    }
    None
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if cleaned.is_empty() {
        "Untitled".to_string()
    } else {
        cleaned
    }
}

fn read_system_clipboard_text() -> Option<String> {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(text) = cb.get_text() {
            return Some(text);
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Read;
        if let Ok((mut pipe, _)) = wl_clipboard_rs::paste::get_contents(
            wl_clipboard_rs::paste::ClipboardType::Regular,
            wl_clipboard_rs::paste::Seat::Unspecified,
            wl_clipboard_rs::paste::MimeType::Text,
        ) {
            let mut s = String::new();
            if pipe.read_to_string(&mut s).is_ok() {
                return Some(s);
            }
        }
    }
    None
}

fn write_system_clipboard_text(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if cb.set_text(text.to_owned()).is_ok() {
            return;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let opts = wl_clipboard_rs::copy::Options::new();
        let _ = opts.copy(
            wl_clipboard_rs::copy::Source::Bytes(text.as_bytes().to_vec().into()),
            wl_clipboard_rs::copy::MimeType::Text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Document, PaperTheme};
    use crate::settings::ColorTheme;
    use egui_kittest::Harness;

    static VISUAL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn screenshot_dir() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-screenshots");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn harness_for(app: WoolyApp) -> Harness<'static, WoolyApp> {
        Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .with_max_steps(8)
            .with_context_setup(|ctx| {
                install_fonts(ctx);
            })
            .build_ui_state(|ui, app| app.render_ui(ui), app)
    }

    fn assert_non_blank(image: &image::RgbaImage) {
        assert_eq!(image.width(), 1280);
        assert_eq!(image.height(), 800);
        let mut unique = std::collections::HashSet::new();
        for px in image.pixels().step_by(97) {
            unique.insert(px.0);
        }
        assert!(unique.len() > 8, "rendered screenshot looks blank");
    }

    #[test]
    fn renders_dark_welcome_and_light_and_dark_paper_screenshots() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = screenshot_dir();

        // 1. Default OLED Dark mode + White paper (classic wooly-paint sibling look)
        let mut state = AppState::new();
        state.settings.color_theme = ColorTheme::Dark;
        state.add_tab(DocTemplate::MeetingNotes.create());
        state.select_tab(state.tabs[0].id);
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();
        harness.step();
        let img = harness.render().unwrap();
        assert_non_blank(&img);
        img.save(dir.join("01-dark-white-paper.png")).unwrap();

        // 2. Dark mode + Dark paper + Find & Replace bar open + Notes sidebar
        {
            let app = harness.state_mut();
            app.state.active_tab_mut().doc.page_setup.paper_theme = PaperTheme::Dark;
            app.state.active_tab_mut().doc.add_comment(
                0,
                "Wooly Docs".to_string(),
                "Review typography hierarchy before release.".to_string(),
            );
            app.state.find.open = true;
            app.state.find.show_replace = true;
            app.state.find.query = "Wooly".to_string();
            app.state.find.dirty = true;
            app.outline_panel.active_tab = 2;
        }
        harness.step();
        harness.step();
        let img2 = harness.render().unwrap();
        assert_non_blank(&img2);
        img2.save(dir.join("02-dark-paper-find.png")).unwrap();

        // 3. Light mode + White paper + Page Inspector + Stats tab
        {
            let app = harness.state_mut();
            app.state.find.open = false;
            app.state.settings.color_theme = ColorTheme::Light;
            app.state.active_tab_mut().doc.page_setup.paper_theme = PaperTheme::White;
            app.state.active_tab_mut().doc.word_goal = 500;
            app.outline_panel.active_tab = 1;
            app.inspector_panel.active_tab = 1;
        }
        harness.step();
        harness.step();
        let img3 = harness.render().unwrap();
        assert_non_blank(&img3);
        img3.save(dir.join("03-light-mode-page.png")).unwrap();
    }

    #[test]
    fn interactive_typing_formatting_undo_and_modals_work_end_to_end() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.color_theme = ColorTheme::Dark;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();

        // Type "# Hello" + space -> triggers live Heading 1 shortcut
        harness.event(egui::Event::Text("#".into()));
        harness.step();
        harness.event(egui::Event::Text(" ".into()));
        harness.step();
        harness.event(egui::Event::Text("Hello Wooly".into()));
        harness.step();

        {
            let tab = harness.state().state.active_tab();
            let p = tab.doc.blocks[0].as_paragraph().unwrap();
            assert_eq!(p.style, BlockStyle::Heading1);
            assert_eq!(p.plain_text(), "Hello Wooly");
            assert!(tab.modified);
        }

        // Select all & toggle Bold via TopBarAction
        {
            let ctx = harness.ctx.clone();
            harness
                .state_mut()
                .handle_top_bar_action(&ctx, TopBarAction::SelectAll);
            harness.state_mut().handle_top_bar_action(
                &ctx,
                TopBarAction::ApplyFormat(FormatOp::ToggleItalic),
            );
        }
        harness.step();
        {
            let p = harness.state().state.active_tab().doc.blocks[0]
                .as_paragraph()
                .unwrap();
            assert!(p.runs.iter().all(|r| r.format.italic));
        }

        // Open Template dialog, Export dialog, and Shortcuts dialog without panicking
        for dialog in [
            ModalDialog::NewFromTemplate { selected: 1 },
            ModalDialog::Export {
                format: ExportFormat::Pdf,
            },
            ModalDialog::Shortcuts,
        ] {
            harness.state_mut().modal = Some(dialog);
            harness.step();
        }
        harness.state_mut().modal = None;
        harness.step();
    }

    fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn new_tab_button_ctrl_n_and_ctrl_tab_work() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use egui_kittest::kittest::Queryable;

        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.color_theme = ColorTheme::Dark;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();
        assert_eq!(harness.state().state.tabs.len(), 1);

        // 1. Click the "+" New tab button in the top tab strip
        let plus_rect = harness.get_by_label("New tab").rect();
        let pos = plus_rect.center();
        harness.hover_at(pos);
        harness.step();
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        assert_eq!(harness.state().state.tabs.len(), 2, "+ button must open a new tab");
        assert_eq!(harness.state().state.active_tab_idx, 1);

        // 2. Press Ctrl+N -> opens a 3rd tab
        harness.event(key_press(egui::Key::N, egui::Modifiers::COMMAND));
        harness.step();
        assert_eq!(harness.state().state.tabs.len(), 3, "Ctrl+N must open a new tab");
        assert_eq!(harness.state().state.active_tab_idx, 2);

        // 3. Press Ctrl+Tab -> cycles back to tab 0, Ctrl+Shift+Tab -> cycles back to tab 2
        harness.event(key_press(egui::Key::Tab, egui::Modifiers::COMMAND));
        harness.step();
        assert_eq!(harness.state().state.active_tab_idx, 0);
        harness.event(key_press(
            egui::Key::Tab,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        ));
        harness.step();
        assert_eq!(harness.state().state.active_tab_idx, 2);
    }

    #[test]
    fn tab_toggles_zen_mode_reliably_and_preserves_typing() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.left_sidebar_open = true;
        state.settings.right_sidebar_open = true;
        state.settings.tab_zen_mode = true;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();

        // Press Tab -> hides both sidebars (Zen mode), does NOT insert spaces
        harness.event(key_press(egui::Key::Tab, egui::Modifiers::NONE));
        harness.step();
        assert!(!harness.state().state.settings.left_sidebar_open);
        assert!(!harness.state().state.settings.right_sidebar_open);
        assert_eq!(
            harness.state().state.active_tab().doc.blocks[0].plain_text(),
            ""
        );

        // Held Tab repeat must NOT flicker Zen mode
        harness.event(key_press(egui::Key::Tab, egui::Modifiers::NONE));
        harness.step();
        assert!(!harness.state().state.settings.left_sidebar_open);
        assert!(!harness.state().state.settings.right_sidebar_open);

        // Release Tab
        harness.event(egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();

        // Typing still works immediately after Tab (egui did not steal focus to a toolbar button!)
        harness.event(egui::Event::Text("zen".into()));
        harness.step();
        assert_eq!(
            harness.state().state.active_tab().doc.blocks[0].plain_text(),
            "zen"
        );

        // Press Tab again -> restores both sidebars
        harness.event(key_press(egui::Key::Tab, egui::Modifiers::NONE));
        harness.step();
        assert!(harness.state().state.settings.left_sidebar_open);
        assert!(harness.state().state.settings.right_sidebar_open);
    }

    #[test]
    fn focus_mode_shortcuts_find_replace_and_unsaved_cancel_work() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.left_sidebar_open = true;
        state.settings.right_sidebar_open = true;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();

        // F11 enters focus mode WITHOUT corrupting sidebar settings; Escape exits cleanly
        harness.event(key_press(egui::Key::F11, egui::Modifiers::NONE));
        harness.step();
        assert!(harness.state().state.focus_mode);
        assert!(harness.state().state.settings.left_sidebar_open);
        assert!(harness.state().state.settings.right_sidebar_open);

        harness.event(key_press(egui::Key::Escape, egui::Modifiers::NONE));
        harness.step();
        assert!(!harness.state().state.focus_mode);

        // Ctrl+Shift+O / Ctrl+Shift+I toggle sidebars (not Open / Italic!)
        harness.event(key_press(
            egui::Key::O,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        ));
        harness.step();
        assert!(!harness.state().state.settings.left_sidebar_open);
        harness.event(key_press(
            egui::Key::I,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        ));
        harness.step();
        assert!(!harness.state().state.settings.right_sidebar_open);

        // Ctrl+Enter inserts PageBreak; Ctrl+] / Ctrl+[ adjust indent; Ctrl+Alt+2 sets H2
        harness.event(egui::Event::Text("cat and cat".into()));
        harness.step();
        harness.event(key_press(
            egui::Key::Num2,
            egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        ));
        harness.step();
        assert_eq!(
            harness.state().state.active_tab().doc.blocks[0]
                .as_paragraph()
                .unwrap()
                .style,
            BlockStyle::Heading2
        );
        harness.event(key_press(egui::Key::CloseBracket, egui::Modifiers::COMMAND));
        harness.step();
        assert_eq!(
            harness.state().state.active_tab().doc.blocks[0]
                .as_paragraph()
                .unwrap()
                .indent,
            1
        );
        harness.event(key_press(egui::Key::Enter, egui::Modifiers::COMMAND));
        harness.step();
        assert!(matches!(
            harness.state().state.active_tab().doc.blocks[1],
            Block::PageBreak
        ));

        // Self-containing replacement ("cat" -> "category") advances past replaced span
        {
            let ctx = harness.ctx.clone();
            let app = harness.state_mut();
            app.state.find.open = true;
            app.state.find.show_replace = true;
            app.state.find.query = "cat".into();
            app.state.find.replace = "category".into();
            app.handle_top_bar_action(&ctx, TopBarAction::FindQueryChanged);
            assert_eq!(app.state.find.matches.len(), 2);
            app.handle_top_bar_action(&ctx, TopBarAction::ReplaceCurrent);
            assert_eq!(
                app.state.active_tab().doc.blocks[0].plain_text(),
                "category and cat"
            );
            // Current match must point to the SECOND "cat", not inside "category"!
            let m = app.state.find.matches[app.state.find.current_match];
            assert!(m.start_char >= "category".len());
        }

        // Closing dirty + clean tabs and cancelling keeps clean tab open!
        {
            let ctx = harness.ctx.clone();
            let app = harness.state_mut();
            let doc2 = app.state.new_blank_document();
            app.state.add_tab(doc2);
            assert_eq!(app.state.tabs.len(), 2);
            let all_ids: Vec<u64> = app.state.tabs.iter().map(|t| t.id).collect();
            app.request_close_tabs(all_ids, true);
            assert!(matches!(app.modal, Some(ModalDialog::UnsavedChanges { .. })));
            assert_eq!(app.state.tabs.len(), 2, "clean tab must NOT close before confirmation");
            app.handle_dialog_outcome(&ctx, DialogOutcome::UnsavedCancel);
            assert_eq!(app.state.tabs.len(), 2, "cancelling must leave all tabs intact");
        }
    }

    #[test]
    fn pending_recovery_blocks_quit_and_preserves_recovery_files_on_exit() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let ctx = egui::Context::default();
        let state = AppState::new_with_doc(Document::new_blank());
        let mut app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let dir = std::env::temp_dir().join(format!(
            "wooly_docs_close_recovery_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        app.recovery_dir = dir.clone();

        let mut doc = Document::new_blank();
        doc.title = "Recovered".to_string();
        recovery::save_recovery_tab(&dir, 42, &doc).unwrap();
        let entries = recovery::load_manifest(&dir);
        assert_eq!(entries.len(), 1);
        app.pending_recovery = entries;

        // Quit must show CrashRecovery and must NOT allow close or clear recovery files.
        app.handle_top_bar_action(&ctx, TopBarAction::Quit);
        assert!(!app.allow_close);
        assert!(matches!(app.modal, Some(ModalDialog::CrashRecovery { .. })));
        assert_eq!(recovery::load_manifest(&dir).len(), 1);

        // Even if on_exit runs while pending_recovery is non-empty, recovery files stay intact.
        eframe::App::on_exit(&mut app);
        assert_eq!(recovery::load_manifest(&dir).len(), 1);

        // After discarding recovery and quitting cleanly, on_exit clears recovery dir.
        app.handle_dialog_outcome(&ctx, DialogOutcome::DiscardRecovery);
        assert!(app.pending_recovery.is_empty());
        recovery::save_recovery_tab(&dir, 99, &doc).unwrap();
        app.handle_top_bar_action(&ctx, TopBarAction::Quit);
        assert!(app.allow_close);
        eframe::App::on_exit(&mut app);
        assert!(recovery::load_manifest(&dir).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_confirm_triggers_on_auto_appended_extension_and_cancel_clears_pending_state() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let ctx = egui::Context::default();
        let state = AppState::new_with_doc(Document::new_blank());
        let mut app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let dir = std::env::temp_dir().join(format!(
            "wooly_docs_overwrite_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let existing_wdoc = dir.join("report.wdoc");
        std::fs::write(&existing_wdoc, b"old").unwrap();
        let tab_id = app.state.active_tab().id;
        app.pending_clean_close = vec![999];

        // Picking "report" (without extension) when "report.wdoc" already exists -> OverwriteConfirm.
        let outcome = app.handle_picked_save_path(
            tab_id,
            dir.join("report"),
            true,
            Vec::new(),
            true,
        );
        assert_eq!(outcome, SaveTabOutcome::NeedsOverwriteConfirm);
        match &app.modal {
            Some(ModalDialog::OverwriteConfirm { path, pending }) => {
                assert_eq!(path, &existing_wdoc);
                assert!(matches!(
                    pending,
                    PendingOverwrite::Save {
                        tab_id: id,
                        close_after: true,
                        ..
                    } if *id == tab_id
                ));
            }
            other => panic!("expected OverwriteConfirm, got {other:?}"),
        }

        // Canceling overwrite clears pending_clean_close & pending_update.
        let pending = match app.modal.take() {
            Some(ModalDialog::OverwriteConfirm { pending, .. }) => pending,
            _ => unreachable!(),
        };
        app.handle_dialog_outcome(&ctx, DialogOutcome::CancelOverwrite { pending });
        assert!(app.pending_clean_close.is_empty());
        assert!(app.pending_update.is_none());

        // Export auto-append also triggers OverwriteConfirm when existing file exists.
        let existing_pdf = dir.join("handout.pdf");
        std::fs::write(&existing_pdf, b"%PDF-1.4").unwrap();
        app.handle_picked_export_path(dir.join("handout"), ExportFormat::Pdf);
        match &app.modal {
            Some(ModalDialog::OverwriteConfirm { path, pending }) => {
                assert_eq!(path, &existing_pdf);
                assert!(matches!(
                    pending,
                    PendingOverwrite::Export {
                        format: ExportFormat::Pdf
                    }
                ));
            }
            other => panic!("expected Export OverwriteConfirm, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dirty_update_install_queues_unsaved_changes_and_cancel_clears_pending_update() {
        let ctx = egui::Context::default();
        let state = AppState::new_with_doc(Document::new_blank());
        let mut app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        app.state.active_tab_mut().mark_modified();

        let info = UpdateInfo {
            version: updater::Version::new(9, 9, 9),
            tag_name: "v9.9.9".to_string(),
            release_page_url: "https://github.com/Ldcracknell/wooly-docs/releases/tag/v9.9.9"
                .to_string(),
            download_url: "https://example.invalid/wooly-docs-9.9.9-linux-arch-x86_64.tar.gz"
                .to_string(),
            asset_name: "wooly-docs-9.9.9-linux-arch-x86_64.tar.gz".to_string(),
            checksum_url: Some(
                "https://example.invalid/wooly-docs-9.9.9-linux-arch-x86_64.tar.gz.sha256"
                    .to_string(),
            ),
        };

        app.handle_dialog_outcome(&ctx, DialogOutcome::DownloadUpdate(info.clone()));
        assert!(app.pending_update.is_some());
        assert!(matches!(
            app.modal,
            Some(ModalDialog::UnsavedChanges {
                quit_after: true,
                ..
            })
        ));

        app.handle_dialog_outcome(&ctx, DialogOutcome::UnsavedCancel);
        assert!(app.pending_update.is_none());
        assert!(app.modal.is_none());

        // Silent update check opens modal only when no other modal is open.
        app.modal = Some(ModalDialog::DocStats);
        app.update_tx
            .send(UpdateWorkerEvent::CheckDone {
                result: Ok(UpdateCheckResult::UpdateAvailable(info.clone())),
                silent: true,
            })
            .unwrap();
        app.poll_update_events(&ctx);
        assert!(matches!(app.modal, Some(ModalDialog::DocStats)));

        app.modal = None;
        app.update_tx
            .send(UpdateWorkerEvent::CheckDone {
                result: Ok(UpdateCheckResult::UpdateAvailable(info)),
                silent: true,
            })
            .unwrap();
        app.poll_update_events(&ctx);
        assert!(matches!(
            app.modal,
            Some(ModalDialog::Update(UpdateDialogState::Available(_)))
        ));

        // ManualUpdateAvailable opens ManualAvailable on both silent and manual checks.
        app.modal = None;
        app.update_tx
            .send(UpdateWorkerEvent::CheckDone {
                result: Ok(UpdateCheckResult::ManualUpdateAvailable {
                    version: updater::Version::new(9, 9, 9),
                    tag_name: "v9.9.9".to_string(),
                    release_page_url:
                        "https://github.com/Ldcracknell/wooly-docs/releases/tag/v9.9.9".to_string(),
                }),
                silent: true,
            })
            .unwrap();
        app.poll_update_events(&ctx);
        assert!(matches!(
            app.modal,
            Some(ModalDialog::Update(UpdateDialogState::ManualAvailable {
                ref version,
                ref tag_name,
                ..
            })) if version == "9.9.9" && tag_name == "v9.9.9"
        ));

        app.modal = None;
        app.update_tx
            .send(UpdateWorkerEvent::CheckDone {
                result: Ok(UpdateCheckResult::ManualUpdateAvailable {
                    version: updater::Version::new(9, 9, 9),
                    tag_name: "v9.9.9".to_string(),
                    release_page_url:
                        "https://github.com/Ldcracknell/wooly-docs/releases/tag/v9.9.9".to_string(),
                }),
                silent: false,
            })
            .unwrap();
        app.poll_update_events(&ctx);
        assert!(matches!(
            app.modal,
            Some(ModalDialog::Update(UpdateDialogState::ManualAvailable { .. }))
        ));
    }

    #[test]
    fn window_controls_render_left_to_right_minimize_maximize_close() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use egui_kittest::kittest::Queryable;

        let state = AppState::new_with_doc(Document::new_blank());
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();
        harness.step();

        let min_rect = harness.get_by_label("Minimize").rect();
        let max_rect = harness.get_by_label("Maximize").rect();
        let close_rect = harness.get_by_label("Close").rect();
        assert!(
            min_rect.center().x < max_rect.center().x && max_rect.center().x < close_rect.center().x,
            "window controls must be ordered Minimize < Maximize < Close; got min={min_rect:?}, max={max_rect:?}, close={close_rect:?}"
        );
        assert!(
            close_rect.right() >= 1250.0,
            "Close button should sit near right edge of 1280px window, got right={}",
            close_rect.right()
        );
    }

    #[test]
    fn window_title_sync_and_zoom_with_keyboard_disabled() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let mut doc = Document::new_blank();
        doc.path = Some(PathBuf::from("/tmp/notes.wdoc"));
        let state = AppState::new_with_doc(doc);
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();

        assert!(
            !harness.ctx.options(|o| o.zoom_with_keyboard),
            "UI keyboard zoom must be disabled so Ctrl+=/-/0 controls document zoom"
        );
        assert_eq!(harness.state().last_window_title, "notes.wdoc — Wooly Docs");

        harness.state_mut().state.active_tab_mut().mark_modified();
        harness.step();
        assert_eq!(
            harness.state().last_window_title,
            "• notes.wdoc — Wooly Docs"
        );

        let u1 = harness.state_mut().state.add_tab(Document::new_blank());
        let u2 = harness.state_mut().state.add_tab(Document::new_blank());
        harness.state_mut().state.select_tab(u1);
        harness.step();
        assert_eq!(harness.state().last_window_title, "Untitled — Wooly Docs");
        harness.state_mut().state.select_tab(u2);
        harness.step();
        assert_eq!(harness.state().last_window_title, "Untitled 2 — Wooly Docs");
    }

    #[derive(Debug)]
    struct TestDroppedFile(PathBuf);

    impl egui::DroppedFile for TestDroppedFile {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    fn shapes_contain_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        fn visit(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text.contains(needle),
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| visit(s, needle)),
                _ => false,
            }
        }
        shapes.iter().any(|c| visit(&c.shape, needle))
    }

    #[test]
    fn dropped_files_and_drop_overlay_are_suppressed_while_modal_open() {
        use std::sync::Arc;
        use std::time::{SystemTime, UNIX_EPOCH};

        let dir = std::env::temp_dir().join(format!(
            "wooly_docs_drop_modal_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("dropped.txt");
        std::fs::write(&file, "hello dropped world").unwrap();

        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let state = AppState::new_with_doc(Document::new_blank());
        let mut app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        app.modal = Some(ModalDialog::DocStats);

        // Hovering and dropping while modal is open must neither paint drop overlay nor open file.
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        input.hovered_files.push(egui::HoveredFile {
            path: Some(file.clone()),
            mime: "text/plain".to_string(),
        });
        input
            .dropped_files
            .push(Arc::new(TestDroppedFile(file.clone())));
        let mut out = ctx.run_ui(input, |ui| app.render_ui(ui));
        out.textures_delta.clear();
        assert!(
            !shapes_contain_text(&out.shapes, "Drop document to open"),
            "drop overlay must be suppressed while a blocking modal is open"
        );
        assert!(
            app.state.active_tab().doc.path.is_none(),
            "dropped file must be ignored while modal is open"
        );
        assert!(
            ctx.input(|i| i.raw.dropped_files.is_empty()),
            "dropped files queue should be drained so stale drops don't replay after modal closes"
        );

        // Once modal closes, hovering paints the drop overlay and dropping opens the file cleanly.
        app.modal = None;
        let mut input_hover = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        input_hover.hovered_files.push(egui::HoveredFile {
            path: Some(file.clone()),
            mime: "text/plain".to_string(),
        });
        let mut out_hover = ctx.run_ui(input_hover, |ui| app.render_ui(ui));
        out_hover.textures_delta.clear();
        assert!(
            shapes_contain_text(&out_hover.shapes, "Drop document to open"),
            "drop overlay must paint when no modal is open"
        );

        let mut input2 = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        input2
            .dropped_files
            .push(Arc::new(TestDroppedFile(file.clone())));
        let mut out2 = ctx.run_ui(input2, |ui| app.render_ui(ui));
        out2.textures_delta.clear();
        assert_eq!(app.state.active_tab().doc.path.as_deref(), Some(file.as_path()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_comma_opens_settings_modal_updates_preferences_and_triggers_update_check() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use egui_kittest::kittest::Queryable;

        let mut state = AppState::new_with_doc(Document::new_blank());
        state.settings.color_theme = ColorTheme::Dark;
        state.settings.markdown_shortcuts = true;
        state.settings.tab_zen_mode = true;
        state.settings.check_updates_on_launch = true;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.step();

        // Ctrl+, must not open Settings while another blocking modal is active.
        harness.state_mut().modal = Some(ModalDialog::DocStats);
        harness.step();
        harness.event(key_press(egui::Key::Comma, egui::Modifiers::COMMAND));
        harness.step();
        assert!(matches!(harness.state().modal, Some(ModalDialog::DocStats)));

        // Close DocStats and open Settings via Ctrl+,.
        harness.state_mut().modal = None;
        harness.step();
        harness.event(key_press(egui::Key::Comma, egui::Modifiers::COMMAND));
        harness.run_steps(2);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));

        // Switching Appearance updates settings and applies the resolved theme live.
        harness.get_by_label("Light").click();
        harness.run_steps(2);
        assert_eq!(harness.state().state.settings.color_theme, ColorTheme::Light);
        assert!(!harness.state().theme.dark);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));

        // Toggling Live Markdown shortcuts, Tab toggles Zen mode, and Check for updates on launch.
        harness.get_by_label("Live Markdown shortcuts").click();
        harness.run_steps(2);
        assert!(!harness.state().state.settings.markdown_shortcuts);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));

        harness.get_by_label("Tab toggles Zen mode").click();
        harness.run_steps(2);
        assert!(!harness.state().state.settings.tab_zen_mode);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));

        harness.get_by_label("Check for updates on launch").click();
        harness.run_steps(2);
        assert!(!harness.state().state.settings.check_updates_on_launch);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));

        // Clicking Done closes Settings cleanly.
        harness.get_by_label("Done").click();
        harness.run_steps(2);
        assert!(harness.state().modal.is_none());

        // Re-open with Ctrl+, and click "Check for Updates…" -> closes Settings and starts update check.
        harness.event(key_press(egui::Key::Comma, egui::Modifiers::COMMAND));
        harness.run_steps(2);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));
        harness.get_by_label("Check for Updates…").click();
        harness.run_steps(2);
        assert!(matches!(
            harness.state().modal,
            Some(ModalDialog::Update(UpdateDialogState::Checking))
        ));
        assert!(harness.state().update_in_flight);
    }

    #[test]
    fn renders_view_menu_and_settings_modal_screenshots() {
        let _guard = VISUAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use egui_kittest::kittest::Queryable;

        let dir = screenshot_dir();
        let mut state = AppState::new();
        state.settings.color_theme = ColorTheme::Dark;
        let app = WoolyApp::new_for_test(state, ThemeColors::DARK);
        let mut harness = harness_for(app);
        harness.run_steps(2);

        // 1. Hamburger menu -> View submenu open
        harness.get_by_label("Menu").click();
        harness.run_steps(3);
        harness.get_by_label("View").hover();
        harness.run_steps(3);
        let view_img = harness.render().unwrap();
        assert_non_blank(&view_img);
        view_img.save(dir.join("docs_view_menu.png")).unwrap();

        // 2. Settings modal open via Settings… menu item
        harness.get_by_label_contains("Settings…").click();
        harness.run_steps(3);
        assert!(matches!(harness.state().modal, Some(ModalDialog::Settings)));
        let settings_img = harness.render().unwrap();
        assert_non_blank(&settings_img);
        settings_img
            .save(dir.join("docs_settings_modal.png"))
            .unwrap();
    }
}
