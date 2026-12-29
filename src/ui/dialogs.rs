//! Modal dialogs backed by `wooly_ui::modal`: standard Wooly suite flows
//! (Unsaved changes, Crash recovery, Overwrite confirm, Updates, Settings, Shortcuts, About, Alert)
//! plus Wooly Docs document dialogs (Templates, Page setup, Export, Insert table/link, Add note, Stats).

use super::theme::ThemeColors;
use super::widgets::{self, action_button, toolbar_action_button, ButtonKind};
use crate::assets_embed::BUILTIN_DOC_FONTS;
use crate::document::io::ExportFormat;
use crate::document::templates::DocTemplate;
use crate::document::{PageOrientation, PageSetup, PageSize, PaperTheme, ViewMode};
use crate::recovery::RecoveryEntry;
use crate::settings::ColorTheme;
use crate::state::AppState;
use crate::updater::UpdateInfo;
use egui::{Align, CornerRadius, FontId, Frame, Key, Layout, RichText, Sense, Stroke, Ui, Vec2};
use std::path::PathBuf;
use wooly_ui::modal::{
    self, AboutInfo, ConfirmAction, CrashRecoveryAction, CrashRecoveryItem, ModalConfig,
    ModalWindowResult, ShortcutGroup, UnsavedChangesAction, UnsavedChangesPrompt,
    UpdateDialogAction, UpdateDialogSummary, UpdateDialogView,
};

/// State of the in-app self-updater modal.
#[derive(Clone, Debug)]
pub enum UpdateDialogState {
    Checking,
    UpToDate { current_version: String },
    Available(UpdateInfo),
    ManualAvailable {
        version: String,
        tag_name: String,
        release_page_url: String,
    },
    Downloading { version: String },
    Error(String),
}

/// Deferred write operation awaiting user confirmation to replace an existing file.
#[derive(Clone, Debug)]
pub enum PendingOverwrite {
    Save {
        tab_id: u64,
        close_after: bool,
        remaining: Vec<u64>,
        quit_after: bool,
    },
    Export {
        format: ExportFormat,
    },
}

/// Active modal dialog state owned by the application.
#[derive(Clone, Debug)]
pub enum ModalDialog {
    NewFromTemplate { selected: usize },
    PageSetup { draft: PageSetup },
    Export { format: ExportFormat },
    InsertTable {
        rows: i32,
        cols: i32,
        header_row: bool,
    },
    InsertLink {
        text: String,
        url: String,
        focus_requested: bool,
    },
    AddComment {
        quote: String,
        text: String,
        focus_requested: bool,
    },
    DocStats,
    Settings,
    Shortcuts,
    UnsavedChanges {
        tab_queue: Vec<u64>,
        quit_after: bool,
    },
    CrashRecovery {
        entries: Vec<RecoveryEntry>,
    },
    OverwriteConfirm {
        path: PathBuf,
        pending: PendingOverwrite,
    },
    Update(UpdateDialogState),
    About,
    Alert {
        title: String,
        message: String,
    },
}

/// Outcome returned from [`show_modal_dialog`] for the main application loop to dispatch.
#[derive(Clone, Debug)]
pub enum DialogOutcome {
    None,
    Close,
    CreateFromTemplate(DocTemplate),
    ApplyPageSetup(PageSetup),
    ConfirmExport(ExportFormat),
    ConfirmInsertTable {
        rows: usize,
        cols: usize,
        header_row: bool,
    },
    ConfirmInsertLink {
        text: String,
        url: String,
    },
    ConfirmAddComment {
        quote: String,
        text: String,
    },
    UnsavedSave {
        tab_id: u64,
        remaining: Vec<u64>,
        quit_after: bool,
    },
    UnsavedDiscard {
        tab_id: u64,
        remaining: Vec<u64>,
        quit_after: bool,
    },
    UnsavedCancel,
    RecoverTabs(Vec<RecoveryEntry>),
    DiscardRecovery,
    ConfirmOverwrite {
        path: PathBuf,
        pending: PendingOverwrite,
    },
    CancelOverwrite {
        pending: PendingOverwrite,
    },
    DownloadUpdate(UpdateInfo),
    OpenUrl(String),
    SettingsUpdated {
        theme: Option<ColorTheme>,
        markdown_shortcuts: Option<bool>,
        tab_zen_mode: Option<bool>,
        check_updates_on_launch: Option<bool>,
        check_for_updates: bool,
        closed: bool,
    },
}

const SHORTCUT_GROUPS: &[ShortcutGroup<'_>] = &[
    ShortcutGroup {
        title: "File & tabs",
        items: &[
            ("New blank / from template", "Ctrl+N / Ctrl+Shift+N"),
            ("Open document", "Ctrl+O"),
            ("Save / Save As", "Ctrl+S / Ctrl+Shift+S"),
            ("Export… / Export PDF", "Ctrl+E / Ctrl+P"),
            ("Close / Reopen tab", "Ctrl+W / Ctrl+Shift+T"),
            ("Next / Previous tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
            ("Settings", "Ctrl+,"),
            ("Quit", "Ctrl+Q"),
        ],
    },
    ShortcutGroup {
        title: "Editing & search",
        items: &[
            ("Undo / Redo", "Ctrl+Z / Ctrl+Shift+Z, Ctrl+Y"),
            ("Cut / Copy / Paste", "Ctrl+X / Ctrl+C / Ctrl+V"),
            ("Paste plain text", "Ctrl+Shift+V"),
            ("Select all", "Ctrl+A"),
            ("Find / Find & Replace", "Ctrl+F / Ctrl+H"),
            ("Next / Previous match", "F3 / Shift+F3"),
        ],
    },
    ShortcutGroup {
        title: "Formatting",
        items: &[
            ("Bold / Italic / Underline", "Ctrl+B / Ctrl+I / Ctrl+U"),
            ("Strikethrough / Inline code", "Ctrl+Shift+X / Ctrl+`"),
            ("Insert link / Clear formatting", "Ctrl+K / Ctrl+\\"),
            ("Normal / Headings 1–4", "Ctrl+Alt+0..4"),
            ("Indent / Outdent", "Ctrl+] / Ctrl+["),
            ("Insert page break", "Ctrl+Enter"),
        ],
    },
    ShortcutGroup {
        title: "View & navigation",
        items: &[
            ("Zen mode (hide/restore sidebars)", "Tab"),
            ("Focus mode (hide all chrome)", "F11 / Esc"),
            ("Zoom in / out", "Ctrl+= / Ctrl+- / Ctrl+Scroll"),
            ("Zoom 100% / Fit to width", "Ctrl+1 / Ctrl+0"),
            ("Outline sidebar", "Ctrl+Shift+O"),
            ("Inspector panel", "Ctrl+Shift+I"),
            ("Word count & statistics", "Ctrl+Shift+C"),
        ],
    },
    ShortcutGroup {
        title: "Markdown live triggers",
        items: &[
            ("Headings 1–4", "# .. #### + Space"),
            ("Bullet / Numbered list", "- or 1. + Space"),
            ("Checklist item", "[] or [x] + Space"),
            ("Quote / Code block", "> + Space / ``` + Enter"),
            ("Horizontal rule", "--- + Space or Enter"),
        ],
    },
];

const ABOUT_INFO: AboutInfo<'_> = AboutInfo {
    app_name: "Wooly Docs",
    version: env!("CARGO_PKG_VERSION"),
    tagline: "Native rich-text document editor in the Wooly Suite.",
    description: "Fast, distraction-free writing with paginated and pageless layouts, embedded tables and images, live outline and statistics, and native export to .wdoc, Markdown, Word (.docx), HTML, and PDF.",
    details: &[
        ("Engine", "Rust · egui · wgpu"),
        ("Formats", ".wdoc · .md · .docx · .html · .pdf · .txt"),
    ],
};

fn modal_config(modal: &ModalDialog) -> ModalConfig<'static> {
    match modal {
        ModalDialog::NewFromTemplate { .. } => ModalConfig::blocking("New from template", 460.0),
        ModalDialog::PageSetup { .. } => ModalConfig::blocking("Page setup", 440.0),
        ModalDialog::Export { .. } => ModalConfig::blocking("Export document", 460.0),
        ModalDialog::InsertTable { .. } => ModalConfig::blocking("Insert table", 340.0),
        ModalDialog::InsertLink { .. } => ModalConfig::blocking("Insert link", 400.0),
        ModalDialog::AddComment { .. } => ModalConfig::blocking("Add note", 400.0),
        ModalDialog::DocStats => ModalConfig::blocking("Document statistics", 380.0),
        ModalDialog::Settings => ModalConfig::blocking("Settings", modal::WIDTH_SETTINGS),
        ModalDialog::Shortcuts => ModalConfig::blocking("Keyboard shortcuts", modal::WIDTH_SHORTCUTS),
        ModalDialog::UnsavedChanges { .. } => {
            ModalConfig::blocking("Unsaved changes", modal::WIDTH_UNSAVED_CHANGES)
                .track_just_opened(false)
        }
        ModalDialog::CrashRecovery { .. } => {
            ModalConfig::blocking("Crash recovery", modal::WIDTH_CRASH_RECOVERY)
                .blocks_escape(true)
                .track_just_opened(false)
        }
        ModalDialog::OverwriteConfirm { .. } => {
            ModalConfig::blocking("Replace file", modal::WIDTH_OVERWRITE_CONFIRM)
                .track_just_opened(false)
        }
        ModalDialog::Update(update_state) => {
            let blocks_escape = matches!(
                update_state,
                UpdateDialogState::Checking | UpdateDialogState::Downloading { .. }
            );
            ModalConfig::blocking("Updates", modal::WIDTH_UPDATE).blocks_escape(blocks_escape)
        }
        ModalDialog::About => ModalConfig::blocking("About", modal::WIDTH_ABOUT),
        ModalDialog::Alert { .. } => ModalConfig::blocking("Alert", modal::WIDTH_ALERT),
    }
}

/// Render the active modal dialog via [`wooly_ui::modal::show_modal_window`].
pub fn show_modal_dialog(
    ctx: &egui::Context,
    modal: &mut ModalDialog,
    state: &mut AppState,
    theme: &ThemeColors,
) -> DialogOutcome {
    let config = modal_config(modal);
    match modal::show_modal_window(ctx, theme, config, |ui, just_opened| {
        match modal {
            ModalDialog::NewFromTemplate { selected } => {
                show_new_from_template(ui, ctx, selected, theme, just_opened)
            }
            ModalDialog::PageSetup { draft } => {
                show_page_setup(ui, ctx, draft, theme, just_opened)
            }
            ModalDialog::Export { format } => show_export(ui, ctx, format, theme, just_opened),
            ModalDialog::InsertTable {
                rows,
                cols,
                header_row,
            } => show_insert_table(ui, ctx, rows, cols, header_row, theme, just_opened),
            ModalDialog::InsertLink {
                text,
                url,
                focus_requested,
            } => show_insert_link(ui, ctx, text, url, focus_requested, theme, just_opened),
            ModalDialog::AddComment {
                quote,
                text,
                focus_requested,
            } => show_add_comment(ui, ctx, quote, text, focus_requested, theme, just_opened),
            ModalDialog::DocStats => show_doc_stats(ui, ctx, state, theme, just_opened),
            ModalDialog::Settings => show_settings(ui, state, theme, just_opened),
            ModalDialog::Shortcuts => {
                if modal::show_shortcuts_dialog_body(
                    ui,
                    theme,
                    "Keyboard shortcuts",
                    SHORTCUT_GROUPS,
                    just_opened,
                ) {
                    DialogOutcome::Close
                } else {
                    DialogOutcome::None
                }
            }
            ModalDialog::UnsavedChanges {
                tab_queue,
                quit_after,
            } => show_unsaved_changes(ui, state, tab_queue, *quit_after, theme),
            ModalDialog::CrashRecovery { entries } => show_crash_recovery(ui, entries, theme),
            ModalDialog::OverwriteConfirm { path, pending } => {
                match modal::show_overwrite_confirm_body(ui, theme, path) {
                    Some(ConfirmAction::Confirm) => DialogOutcome::ConfirmOverwrite {
                        path: path.clone(),
                        pending: pending.clone(),
                    },
                    Some(ConfirmAction::Cancel) => DialogOutcome::CancelOverwrite {
                        pending: pending.clone(),
                    },
                    None => DialogOutcome::None,
                }
            }
            ModalDialog::Update(update_state) => {
                show_update_dialog(ui, update_state, theme, just_opened)
            }
            ModalDialog::About => {
                if modal::show_about_body(ui, theme, &ABOUT_INFO, just_opened) {
                    DialogOutcome::Close
                } else {
                    DialogOutcome::None
                }
            }
            ModalDialog::Alert { title, message } => {
                if modal::show_alert_body(ui, theme, title, message, just_opened) {
                    DialogOutcome::Close
                } else {
                    DialogOutcome::None
                }
            }
        }
    }) {
        ModalWindowResult::Escaped => match modal {
            ModalDialog::UnsavedChanges { .. } => DialogOutcome::UnsavedCancel,
            ModalDialog::OverwriteConfirm { pending, .. } => DialogOutcome::CancelOverwrite {
                pending: pending.clone(),
            },
            _ => DialogOutcome::Close,
        },
        ModalWindowResult::Body(outcome) => {
            let closes_modal = !matches!(
                outcome,
                DialogOutcome::None
                    | DialogOutcome::OpenUrl(_)
                    | DialogOutcome::SettingsUpdated {
                        closed: false,
                        check_for_updates: false,
                        ..
                    }
            );
            if closes_modal {
                modal::reset_modal_open_state(ctx, config.id);
            }
            outcome
        }
    }
}

fn show_settings(
    ui: &mut Ui,
    state: &AppState,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    let mut md_shortcuts = state.settings.markdown_shortcuts;
    let mut tab_zen = state.settings.tab_zen_mode;
    let mut md_changed = None;
    let mut tab_zen_changed = None;

    let res = modal::show_settings_body(
        ui,
        theme,
        state.settings.color_theme,
        state.settings.check_updates_on_launch,
        just_opened,
        |ui, theme| {
            modal::settings_section_heading(ui, theme, "EDITOR");
            if modal::settings_toggle_row(
                ui,
                theme,
                &mut md_shortcuts,
                "Live Markdown shortcuts",
                Some("Convert #, *, and lists while typing"),
            ) {
                md_changed = Some(md_shortcuts);
            }
            if modal::settings_toggle_row(
                ui,
                theme,
                &mut tab_zen,
                "Tab toggles Zen mode",
                Some("Press Tab outside text edits to hide sidebars"),
            ) {
                tab_zen_changed = Some(tab_zen);
            }
        },
    );

    if res.theme.is_some()
        || md_changed.is_some()
        || tab_zen_changed.is_some()
        || res.check_updates_on_launch.is_some()
        || res.check_for_updates
        || res.closed
    {
        DialogOutcome::SettingsUpdated {
            theme: res.theme,
            markdown_shortcuts: md_changed,
            tab_zen_mode: tab_zen_changed,
            check_updates_on_launch: res.check_updates_on_launch,
            check_for_updates: res.check_for_updates,
            closed: res.closed,
        }
    } else {
        DialogOutcome::None
    }
}

fn show_unsaved_changes(
    ui: &mut Ui,
    state: &AppState,
    tab_queue: &[u64],
    quit_after: bool,
    theme: &ThemeColors,
) -> DialogOutcome {
    let Some(&tab_id) = tab_queue.first() else {
        return DialogOutcome::Close;
    };
    let name = state.tab_display_name(tab_id);
    let remaining = tab_queue[1..].to_vec();
    let prompt = UnsavedChangesPrompt {
        doc_name: &name,
        remaining_count: tab_queue.len(),
        quit_after,
    };
    match modal::show_unsaved_changes_body(ui, theme, &prompt) {
        Some(UnsavedChangesAction::Save) => DialogOutcome::UnsavedSave {
            tab_id,
            remaining,
            quit_after,
        },
        Some(UnsavedChangesAction::DontSave) => DialogOutcome::UnsavedDiscard {
            tab_id,
            remaining,
            quit_after,
        },
        Some(UnsavedChangesAction::Cancel) => DialogOutcome::UnsavedCancel,
        None => DialogOutcome::None,
    }
}

fn show_crash_recovery(
    ui: &mut Ui,
    entries: &[RecoveryEntry],
    theme: &ThemeColors,
) -> DialogOutcome {
    let items: Vec<CrashRecoveryItem<'_>> = entries
        .iter()
        .map(|entry| CrashRecoveryItem {
            title: entry.title.as_str(),
            path: entry.original_path.as_deref(),
        })
        .collect();
    match modal::show_crash_recovery_body(ui, theme, "Wooly Docs", &items) {
        Some(CrashRecoveryAction::RecoverTabs) => DialogOutcome::RecoverTabs(entries.to_vec()),
        Some(CrashRecoveryAction::DiscardAll) => DialogOutcome::DiscardRecovery,
        None => DialogOutcome::None,
    }
}

fn show_update_dialog(
    ui: &mut Ui,
    update_state: &UpdateDialogState,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    let version_buf: String;
    let view = match update_state {
        UpdateDialogState::Checking => UpdateDialogView::Checking,
        UpdateDialogState::UpToDate { current_version } => {
            UpdateDialogView::UpToDate { current_version }
        }
        UpdateDialogState::Available(info) => {
            version_buf = info.version.to_string();
            UpdateDialogView::Available(UpdateDialogSummary {
                version: &version_buf,
                tag_name: &info.tag_name,
                release_page_url: &info.release_page_url,
            })
        }
        UpdateDialogState::ManualAvailable {
            version,
            tag_name,
            release_page_url,
        } => UpdateDialogView::ManualAvailable(UpdateDialogSummary {
            version,
            tag_name,
            release_page_url,
        }),
        UpdateDialogState::Downloading { version } => UpdateDialogView::Downloading { version },
        UpdateDialogState::Error(msg) => UpdateDialogView::Error(msg),
    };
    match modal::show_update_dialog_body(ui, theme, view, just_opened) {
        Some(UpdateDialogAction::DownloadAndInstall) => {
            if let UpdateDialogState::Available(info) = update_state {
                DialogOutcome::DownloadUpdate(info.clone())
            } else {
                DialogOutcome::None
            }
        }
        Some(UpdateDialogAction::ViewRelease) => match update_state {
            UpdateDialogState::Available(info) => {
                DialogOutcome::OpenUrl(info.release_page_url.clone())
            }
            UpdateDialogState::ManualAvailable {
                release_page_url, ..
            } => DialogOutcome::OpenUrl(release_page_url.clone()),
            _ => DialogOutcome::None,
        },
        Some(UpdateDialogAction::Close) => DialogOutcome::Close,
        None => DialogOutcome::None,
    }
}

fn show_new_from_template(
    ui: &mut Ui,
    ctx: &egui::Context,
    selected: &mut usize,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "New from template");
    modal::body_label(ui, theme, "Choose a starter layout for your new document.");
    ui.add_space(8.0);

    if *selected >= DocTemplate::ALL.len() {
        *selected = 0;
    }

    let (up_pressed, down_pressed) =
        ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
    let nav_moved = up_pressed || down_pressed;
    let count = DocTemplate::ALL.len();
    if count > 0 {
        if down_pressed {
            *selected = (*selected + 1) % count;
        } else if up_pressed {
            *selected = (*selected + count - 1) % count;
        }
    }

    let mut confirmed = false;

    egui::ScrollArea::vertical()
        .id_salt("modal_template_scroll")
        .max_height(320.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (idx, &tpl) in DocTemplate::ALL.iter().enumerate() {
                let is_sel = *selected == idx;
                let resp = selectable_card(ui, theme, is_sel, tpl.label(), None, tpl.description());
                if is_sel && nav_moved {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    *selected = idx;
                }
                if resp.double_clicked() {
                    *selected = idx;
                    confirmed = true;
                }
            }
        });

    ui.add_space(12.0);

    let mut outcome = DialogOutcome::None;
    let enter = confirmed || modal::enter_pressed(ctx, just_opened);
    modal::right_aligned_row(ui, |ui| {
        if action_button(ui, theme, "Create", ButtonKind::Primary) || enter {
            outcome = DialogOutcome::CreateFromTemplate(DocTemplate::ALL[*selected]);
        }
        if matches!(outcome, DialogOutcome::None)
            && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
        {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_page_setup(
    ui: &mut Ui,
    ctx: &egui::Context,
    draft: &mut PageSetup,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "Page setup");
    modal::body_label(
        ui,
        theme,
        "Configure paper size, margins, appearance, and typography defaults.",
    );
    ui.add_space(8.0);

    egui::ScrollArea::vertical()
        .id_salt("modal_page_setup_scroll")
        .max_height(410.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            // Layout card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "LAYOUT");
                    ui.add_space(6.0);

                    let mut vm = match draft.view_mode {
                        ViewMode::Paginated => 0,
                        ViewMode::Pageless => 1,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["Paginated", "Pageless"],
                        &mut vm,
                    )
                    .changed()
                    {
                        draft.view_mode = if vm == 0 {
                            ViewMode::Paginated
                        } else {
                            ViewMode::Pageless
                        };
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Paper Size")
                                .size(12.0)
                                .color(theme.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("modal_page_setup_size")
                                .width(200.0)
                                .selected_text(draft.size.label())
                                .show_ui(ui, |ui| {
                                    for sz in PageSize::ALL {
                                        ui.selectable_value(&mut draft.size, sz, sz.label());
                                    }
                                });
                        });
                    });

                    ui.add_space(4.0);
                    let mut orient = match draft.orientation {
                        PageOrientation::Portrait => 0,
                        PageOrientation::Landscape => 1,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["Portrait", "Landscape"],
                        &mut orient,
                    )
                    .changed()
                    {
                        draft.orientation = if orient == 0 {
                            PageOrientation::Portrait
                        } else {
                            PageOrientation::Landscape
                        };
                    }

                    if draft.view_mode == ViewMode::Pageless {
                        ui.add_space(6.0);
                        let mut w = draft.pageless_width.round().clamp(440.0, 1000.0) as i32;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Reading Width")
                                    .size(12.0)
                                    .color(theme.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{w} pt"))
                                        .size(12.0)
                                        .monospace()
                                        .color(theme.text_primary),
                                );
                            });
                        });
                        let sw = ui.available_width();
                        if widgets::slider(ui, theme, &mut w, 440, 1000, sw).changed() {
                            draft.pageless_width = w as f32;
                        }
                    }

                    ui.add_space(6.0);
                    let mut paper = match draft.paper_theme {
                        PaperTheme::White => 0,
                        PaperTheme::Sepia => 1,
                        PaperTheme::Dark => 2,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["White Paper", "Sepia Paper", "Dark Paper"],
                        &mut paper,
                    )
                    .changed()
                    {
                        draft.paper_theme = match paper {
                            0 => PaperTheme::White,
                            1 => PaperTheme::Sepia,
                            _ => PaperTheme::Dark,
                        };
                    }
                });

            // Margins card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "MARGINS (INCHES)");
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if toolbar_action_button(ui, theme, "Normal (1\")", false) {
                            draft.margin_top = 72.0;
                            draft.margin_bottom = 72.0;
                            draft.margin_left = 72.0;
                            draft.margin_right = 72.0;
                        }
                        if toolbar_action_button(ui, theme, "Narrow (0.5\")", false) {
                            draft.margin_top = 36.0;
                            draft.margin_bottom = 36.0;
                            draft.margin_left = 36.0;
                            draft.margin_right = 36.0;
                        }
                        if toolbar_action_button(ui, theme, "Wide (1.5\")", false) {
                            draft.margin_top = 108.0;
                            draft.margin_bottom = 108.0;
                            draft.margin_left = 108.0;
                            draft.margin_right = 108.0;
                        }
                    });

                    ui.add_space(6.0);
                    let mut top = draft.margin_top / 72.0;
                    let mut bottom = draft.margin_bottom / 72.0;
                    let mut left = draft.margin_left / 72.0;
                    let mut right = draft.margin_right / 72.0;
                    egui::Grid::new("modal_margins_grid")
                        .num_columns(4)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Top").size(12.0).color(theme.text_secondary));
                            ui.add(
                                egui::DragValue::new(&mut top)
                                    .range(0.25..=2.5)
                                    .speed(0.05)
                                    .fixed_decimals(2)
                                    .suffix("\""),
                            );
                            ui.label(
                                RichText::new("Bottom")
                                    .size(12.0)
                                    .color(theme.text_secondary),
                            );
                            ui.add(
                                egui::DragValue::new(&mut bottom)
                                    .range(0.25..=2.5)
                                    .speed(0.05)
                                    .fixed_decimals(2)
                                    .suffix("\""),
                            );
                            ui.end_row();
                            ui.label(RichText::new("Left").size(12.0).color(theme.text_secondary));
                            ui.add(
                                egui::DragValue::new(&mut left)
                                    .range(0.25..=2.5)
                                    .speed(0.05)
                                    .fixed_decimals(2)
                                    .suffix("\""),
                            );
                            ui.label(RichText::new("Right").size(12.0).color(theme.text_secondary));
                            ui.add(
                                egui::DragValue::new(&mut right)
                                    .range(0.25..=2.5)
                                    .speed(0.05)
                                    .fixed_decimals(2)
                                    .suffix("\""),
                            );
                            ui.end_row();
                        });
                    draft.margin_top = (top.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_bottom = (bottom.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_left = (left.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_right = (right.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                });

            // Headers, Footers & Defaults card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "HEADERS, FOOTERS & DEFAULTS");
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.show_header, "Header");
                        if draft.show_header {
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.header_text)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Header text…"),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.show_footer, "Footer");
                        if draft.show_footer {
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.footer_text)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Footer text…"),
                            );
                        }
                    });
                    ui.checkbox(&mut draft.show_page_numbers, "Show page numbers");

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Default Font")
                                .size(12.0)
                                .color(theme.text_secondary),
                        );
                        egui::ComboBox::from_id_salt("modal_page_setup_font")
                            .width(160.0)
                            .selected_text(&draft.default_font)
                            .show_ui(ui, |ui| {
                                for &font in BUILTIN_DOC_FONTS {
                                    if ui
                                        .selectable_label(draft.default_font == font, font)
                                        .clicked()
                                    {
                                        draft.default_font = font.to_string();
                                    }
                                }
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(
                                egui::DragValue::new(&mut draft.default_font_size)
                                    .range(8.0..=36.0)
                                    .speed(0.5)
                                    .suffix(" pt"),
                            );
                        });
                    });
                });
        });

    ui.add_space(12.0);

    let cmd_enter =
        !just_opened && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);
    let confirm_enter = cmd_enter || modal::enter_pressed(ctx, just_opened);

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if action_button(ui, theme, "Reset", ButtonKind::Secondary) {
            *draft = PageSetup::default();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action_button(ui, theme, "Apply", ButtonKind::Primary) || confirm_enter {
                outcome = DialogOutcome::ApplyPageSetup(draft.clone());
            }
            if matches!(outcome, DialogOutcome::None)
                && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
            {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_export(
    ui: &mut Ui,
    ctx: &egui::Context,
    format: &mut ExportFormat,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "Export document");
    modal::body_label(ui, theme, "Choose an export format for your document.");
    ui.add_space(8.0);

    let (up_pressed, down_pressed) =
        ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
    let nav_moved = up_pressed || down_pressed;
    let all = ExportFormat::ALL;
    if !all.is_empty() && nav_moved {
        let cur = all.iter().position(|f| f == format).unwrap_or(0);
        let next = if down_pressed {
            (cur + 1) % all.len()
        } else {
            (cur + all.len() - 1) % all.len()
        };
        *format = all[next];
    }

    let mut confirmed = false;

    egui::ScrollArea::vertical()
        .id_salt("modal_export_scroll")
        .max_height(330.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for &fmt in &ExportFormat::ALL {
                let badge = format!(".{}", fmt.extension());
                let is_sel = *format == fmt;
                let resp = selectable_card(
                    ui,
                    theme,
                    is_sel,
                    fmt.label(),
                    Some(&badge),
                    fmt.description(),
                );
                if is_sel && nav_moved {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    *format = fmt;
                }
                if resp.double_clicked() {
                    *format = fmt;
                    confirmed = true;
                }
            }
        });

    ui.add_space(12.0);

    let mut outcome = DialogOutcome::None;
    let enter = confirmed || modal::enter_pressed(ctx, just_opened);
    modal::right_aligned_row(ui, |ui| {
        if action_button(ui, theme, "Export…", ButtonKind::Primary) || enter {
            outcome = DialogOutcome::ConfirmExport(*format);
        }
        if matches!(outcome, DialogOutcome::None)
            && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
        {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_insert_table(
    ui: &mut Ui,
    ctx: &egui::Context,
    rows: &mut i32,
    cols: &mut i32,
    header_row: &mut bool,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "Insert table");
    modal::body_label(ui, theme, "Configure table dimensions and header styling.");
    ui.add_space(8.0);

    *rows = (*rows).clamp(1, 30);
    *cols = (*cols).clamp(1, 12);

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                ui.label(RichText::new("Rows").size(12.0).color(theme.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::DragValue::new(rows).range(1..=30).speed(0.2));
                });
            });
            let sw = ui.available_width();
            widgets::slider(ui, theme, rows, 1, 20, sw);

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Columns")
                        .size(12.0)
                        .color(theme.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::DragValue::new(cols).range(1..=12).speed(0.2));
                });
            });
            widgets::slider(ui, theme, cols, 1, 12, sw);

            ui.add_space(6.0);
            ui.checkbox(header_row, "Include styled header row");

            // Subtle live grid preview
            ui.add_space(6.0);
            let preview_rows = (*rows).clamp(1, 6) as usize;
            let preview_cols = (*cols).clamp(1, 8) as usize;
            let cell_h = 13.0;
            let preview_h = preview_rows as f32 * cell_h;
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), preview_h), Sense::hover());
            let cell_w = rect.width() / preview_cols as f32;
            for r in 0..preview_rows {
                for c in 0..preview_cols {
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(rect.left() + c as f32 * cell_w, rect.top() + r as f32 * cell_h),
                        Vec2::new(cell_w, cell_h),
                    );
                    let fill = if *header_row && r == 0 {
                        theme.bg_active
                    } else {
                        theme.bg_elevated
                    };
                    ui.painter().rect_filled(cell, CornerRadius::ZERO, fill);
                    ui.painter().rect_stroke(
                        cell,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, theme.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        });

    ui.add_space(12.0);

    let cmd_enter =
        !just_opened && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);
    let confirm_enter = cmd_enter || modal::enter_pressed(ctx, just_opened);

    let mut outcome = DialogOutcome::None;
    modal::right_aligned_row(ui, |ui| {
        if action_button(ui, theme, "Insert", ButtonKind::Primary) || confirm_enter {
            outcome = DialogOutcome::ConfirmInsertTable {
                rows: (*rows).clamp(1, 30) as usize,
                cols: (*cols).clamp(1, 12) as usize,
                header_row: *header_row,
            };
        }
        if matches!(outcome, DialogOutcome::None)
            && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
        {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_insert_link(
    ui: &mut Ui,
    ctx: &egui::Context,
    text: &mut String,
    url: &mut String,
    focus_requested: &mut bool,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "Insert link");
    modal::body_label(ui, theme, "Add a clickable hyperlink to your document.");
    ui.add_space(8.0);

    ui.label(
        RichText::new("Link Text")
            .size(12.0)
            .color(theme.text_secondary),
    );
    let text_resp = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .hint_text("Display text (optional)"),
    );

    ui.add_space(4.0);
    ui.label(RichText::new("URL").size(12.0).color(theme.text_secondary));
    let url_resp = ui.add(
        egui::TextEdit::singleline(url)
            .desired_width(f32::INFINITY)
            .hint_text("https://example.com"),
    );

    if *focus_requested {
        if text.is_empty() {
            text_resp.request_focus();
        } else {
            url_resp.request_focus();
        }
        *focus_requested = false;
    }

    ui.add_space(12.0);

    let can_confirm = !url.trim().is_empty();
    let submitted_from_input = !just_opened
        && (text_resp.lost_focus() || url_resp.lost_focus())
        && ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift && !i.modifiers.command);
    let enter_confirm =
        can_confirm && (submitted_from_input || modal::enter_pressed(ctx, just_opened));

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if !url.is_empty() && action_button(ui, theme, "Remove Link", ButtonKind::Secondary) {
            outcome = DialogOutcome::ConfirmInsertLink {
                text: text.clone(),
                url: String::new(),
            };
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_confirm, |ui| {
                if action_button(ui, theme, "Insert Link", ButtonKind::Primary) || enter_confirm {
                    let trimmed_url = url.trim().to_string();
                    let display = if text.trim().is_empty() {
                        trimmed_url.clone()
                    } else {
                        text.clone()
                    };
                    outcome = DialogOutcome::ConfirmInsertLink {
                        text: display,
                        url: trimmed_url,
                    };
                }
            });
            if matches!(outcome, DialogOutcome::None)
                && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
            {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_add_comment(
    ui: &mut Ui,
    ctx: &egui::Context,
    quote: &str,
    text: &mut String,
    focus_requested: &mut bool,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    modal::heading(ui, theme, "Add note");
    modal::body_label(
        ui,
        theme,
        "Attach a note anchored to the current selection or paragraph.",
    );
    ui.add_space(8.0);

    let trimmed_quote = quote.trim();
    if !trimmed_quote.is_empty() {
        let snippet = if trimmed_quote.chars().count() > 140 {
            let s: String = trimmed_quote.chars().take(139).collect();
            format!("“{s}…”")
        } else {
            format!("“{trimmed_quote}”")
        };
        Frame::new()
            .fill(theme.bg_elevated)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(snippet)
                        .size(11.5)
                        .italics()
                        .color(theme.text_secondary),
                );
            });
        ui.add_space(4.0);
    }

    ui.label(RichText::new("Note").size(12.0).color(theme.text_secondary));
    let edit_resp = ui.add(
        egui::TextEdit::multiline(text)
            .desired_width(f32::INFINITY)
            .desired_rows(4)
            .hint_text("Write your note…"),
    );
    if *focus_requested {
        edit_resp.request_focus();
        *focus_requested = false;
    }

    ui.add_space(12.0);

    let can_confirm = !text.trim().is_empty();
    let cmd_enter =
        !just_opened && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        modal::muted_label(ui, theme, "Ctrl+Enter to save");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_confirm, |ui| {
                if action_button(ui, theme, "Add Note", ButtonKind::Primary)
                    || (cmd_enter && can_confirm)
                {
                    outcome = DialogOutcome::ConfirmAddComment {
                        quote: quote.trim().to_string(),
                        text: text.trim().to_string(),
                    };
                }
            });
            if matches!(outcome, DialogOutcome::None)
                && action_button(ui, theme, "Cancel", ButtonKind::Secondary)
            {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_doc_stats(
    ui: &mut Ui,
    ctx: &egui::Context,
    state: &mut AppState,
    theme: &ThemeColors,
    just_opened: bool,
) -> DialogOutcome {
    let tab_id = state.active_tab().id;
    let display_name = state.tab_display_name(tab_id);
    let tab = state.active_tab_mut();
    let stats = tab.stats();
    let pages = tab.cached_page_count;
    let word_goal = tab.doc.word_goal;

    modal::heading(ui, theme, "Document statistics");
    modal::muted_label(ui, theme, display_name);
    ui.add_space(8.0);

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_label(ui, theme, "COUNTS");
            ui.add_space(4.0);
            modal_stat_row(ui, theme, "Words", &format_count(stats.words));
            modal_stat_row(
                ui,
                theme,
                "Characters (with spaces)",
                &format_count(stats.chars_with_spaces),
            );
            modal_stat_row(
                ui,
                theme,
                "Characters (no spaces)",
                &format_count(stats.chars_without_spaces),
            );
            modal_stat_row(ui, theme, "Paragraphs", &format_count(stats.paragraphs));
            modal_stat_row(ui, theme, "Sentences", &format_count(stats.sentences));
            modal_stat_row(ui, theme, "Headings", &format_count(stats.headings));
            modal_stat_row(ui, theme, "Tables", &format_count(stats.tables));
            modal_stat_row(ui, theme, "Images", &format_count(stats.images));
        });

    ui.add_space(6.0);

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_label(ui, theme, "ESTIMATES");
            ui.add_space(4.0);
            modal_stat_row(ui, theme, "Pages", &format_count(pages.max(1)));
            modal_stat_row(
                ui,
                theme,
                "Reading time (~225 wpm)",
                &format!("{} min", stats.reading_minutes),
            );
            modal_stat_row(
                ui,
                theme,
                "Speaking time (~135 wpm)",
                &format!("{} min", stats.speaking_minutes),
            );
            if word_goal > 0 {
                let pct = ((stats.words as f32 / word_goal as f32) * 100.0).round() as u32;
                modal_stat_row(
                    ui,
                    theme,
                    "Writing goal",
                    &format!(
                        "{} / {} ({pct}%)",
                        format_count(stats.words),
                        format_count(word_goal as usize)
                    ),
                );
            }
        });

    ui.add_space(12.0);

    let mut outcome = DialogOutcome::None;
    modal::right_aligned_row(ui, |ui| {
        if action_button(ui, theme, "Close", ButtonKind::Primary)
            || modal::enter_pressed(ctx, just_opened)
        {
            outcome = DialogOutcome::Close;
        }
    });
    outcome
}

fn selectable_card(
    ui: &mut Ui,
    theme: &ThemeColors,
    selected: bool,
    title: &str,
    right_badge: Option<&str>,
    description: &str,
) -> egui::Response {
    let w = ui.available_width();
    let frame = Frame::new()
        .fill(if selected {
            theme.bg_active
        } else {
            theme.bg_elevated
        })
        .stroke(Stroke::new(
            1.0,
            if selected {
                theme.border_strong
            } else {
                theme.border_subtle
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(10));

    let inner = frame.show(ui, |ui| {
        ui.set_width((w - 20.0).max(80.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(12.5)
                    .strong()
                    .color(theme.text_primary),
            );
            if let Some(badge) = right_badge {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    keycap_badge(ui, theme, badge);
                });
            }
        });
        ui.label(
            RichText::new(description)
                .size(11.5)
                .color(theme.text_secondary),
        );
    });

    let rect = inner.response.rect;
    let resp = ui.interact(
        rect,
        ui.make_persistent_id(title).with("selectable_card"),
        Sense::click(),
    );

    if selected {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 1.0, rect.top() + 5.0),
            egui::pos2(rect.left() + 3.0, rect.bottom() - 5.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(1), theme.accent);
    } else if resp.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, theme.border_strong),
            egui::StrokeKind::Inside,
        );
    }

    resp
}

fn modal_stat_row(ui: &mut Ui, theme: &ThemeColors, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(theme.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(12.0)
                    .monospace()
                    .color(theme.text_primary),
            );
        });
    });
}

fn keycap_badge(ui: &mut Ui, theme: &ThemeColors, text: &str) {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::monospace(11.0),
        theme.text_primary,
    );
    let w = galley.size().x + 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 19.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme.bg_elevated);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.border_strong),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        theme.text_primary,
    );
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct DialogHarnessState {
        modal: ModalDialog,
        app_state: AppState,
        last_outcome: DialogOutcome,
    }

    fn build_dialog_harness(modal: ModalDialog) -> Harness<'static, DialogHarnessState> {
        let app_state = AppState::new_with_doc(Document::new_blank());
        Harness::builder()
            .with_size(egui::vec2(800.0, 600.0))
            .with_accessibility_check(false)
            .with_max_steps(8)
            .build_ui_state(
                |ui, st| {
                    let ctx = ui.ctx().clone();
                    let theme = ThemeColors::DARK;
                    st.last_outcome =
                        show_modal_dialog(&ctx, &mut st.modal, &mut st.app_state, &theme);
                },
                DialogHarnessState {
                    modal,
                    app_state,
                    last_outcome: DialogOutcome::None,
                },
            )
    }

    fn escape_event() -> egui::Event {
        egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn sample_update_info() -> UpdateInfo {
        UpdateInfo {
            version: crate::updater::Version::new(9, 9, 9),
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
        }
    }

    #[test]
    fn unsaved_changes_button_order_and_escape_behavior() {
        let mut harness = build_dialog_harness(ModalDialog::UnsavedChanges {
            tab_queue: vec![1],
            quit_after: false,
        });
        harness.step();
        harness.step();

        let cancel_rect = harness.get_by_label("Cancel").rect();
        let dont_save_rect = harness.get_by_label("Don't Save").rect();
        let save_rect = harness.get_by_label("Save").rect();
        assert!(
            cancel_rect.center().x < dont_save_rect.center().x
                && dont_save_rect.center().x < save_rect.center().x,
            "expected Cancel < Don't Save < Save left-to-right; got cancel={cancel_rect:?}, dont_save={dont_save_rect:?}, save={save_rect:?}"
        );

        harness.event(escape_event());
        harness.step();
        assert!(matches!(
            harness.state().last_outcome,
            DialogOutcome::UnsavedCancel
        ));
    }

    #[test]
    fn crash_recovery_blocks_escape_and_has_canonical_button_order() {
        let entries = vec![RecoveryEntry {
            tab_id: 1,
            file_name: "tab_1.wdoc.json".to_string(),
            original_path: Some(PathBuf::from("/tmp/draft.wdoc")),
            title: "Draft".to_string(),
        }];
        let mut harness = build_dialog_harness(ModalDialog::CrashRecovery { entries });
        harness.step();
        harness.step();

        let discard_rect = harness.get_by_label("Discard All").rect();
        let recover_rect = harness.get_by_label("Recover Tabs").rect();
        assert!(
            discard_rect.center().x < recover_rect.center().x,
            "expected Discard All left of Recover Tabs"
        );

        harness.event(escape_event());
        harness.step();
        assert!(
            matches!(harness.state().last_outcome, DialogOutcome::None),
            "CrashRecovery must block Escape"
        );
    }

    #[test]
    fn overwrite_confirm_renders_cancel_left_of_replace_and_cancels_on_escape() {
        let mut harness = build_dialog_harness(ModalDialog::OverwriteConfirm {
            path: PathBuf::from("/tmp/existing.wdoc"),
            pending: PendingOverwrite::Export {
                format: ExportFormat::Pdf,
            },
        });
        harness.step();
        harness.step();

        let cancel_rect = harness.get_by_label("Cancel").rect();
        let replace_rect = harness.get_by_label("Replace").rect();
        assert!(
            cancel_rect.center().x < replace_rect.center().x,
            "expected Cancel left of Replace"
        );

        // Destructive Replace must NOT auto-confirm on Enter.
        harness.event(egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        assert!(
            matches!(harness.state().last_outcome, DialogOutcome::None),
            "OverwriteConfirm must not confirm on Enter"
        );

        harness.event(escape_event());
        harness.step();
        assert!(matches!(
            harness.state().last_outcome,
            DialogOutcome::CancelOverwrite { .. }
        ));
    }

    #[test]
    fn update_dialog_states_block_escape_while_active_and_allow_escape_otherwise() {
        // Checking blocks Escape
        let mut checking = build_dialog_harness(ModalDialog::Update(UpdateDialogState::Checking));
        checking.step();
        checking.event(escape_event());
        checking.step();
        assert!(matches!(checking.state().last_outcome, DialogOutcome::None));

        // Downloading blocks Escape
        let mut downloading = build_dialog_harness(ModalDialog::Update(
            UpdateDialogState::Downloading {
                version: "9.9.9".to_string(),
            },
        ));
        downloading.step();
        downloading.event(escape_event());
        downloading.step();
        assert!(matches!(
            downloading.state().last_outcome,
            DialogOutcome::None
        ));

        // Available shows Later < View Release < Download & Install and Escape closes
        let mut avail = build_dialog_harness(ModalDialog::Update(UpdateDialogState::Available(
            sample_update_info(),
        )));
        avail.step();
        avail.step();
        let later = avail.get_by_label("Later").rect();
        let view = avail.get_by_label("View Release").rect();
        let install = avail.get_by_label("Download & Install").rect();
        assert!(
            later.center().x < view.center().x && view.center().x < install.center().x,
            "expected Later < View Release < Download & Install"
        );
        avail.event(escape_event());
        avail.step();
        assert!(matches!(avail.state().last_outcome, DialogOutcome::Close));

        // ManualAvailable shows Later < View Release (no Download & Install), opens URL, and Escape closes
        let release_url =
            "https://github.com/Ldcracknell/wooly-docs/releases/tag/v9.9.9".to_string();
        let mut manual = build_dialog_harness(ModalDialog::Update(
            UpdateDialogState::ManualAvailable {
                version: "9.9.9".to_string(),
                tag_name: "v9.9.9".to_string(),
                release_page_url: release_url.clone(),
            },
        ));
        manual.step();
        manual.step();
        let m_later = manual.get_by_label("Later").rect();
        let m_view = manual.get_by_label("View Release").rect();
        assert!(
            m_later.center().x < m_view.center().x,
            "expected Later left of View Release"
        );
        assert!(manual.query_by_label("Download & Install").is_none());
        let pos = m_view.center();
        manual.hover_at(pos);
        manual.step();
        manual.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        manual.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        manual.step();
        assert!(matches!(
            &manual.state().last_outcome,
            DialogOutcome::OpenUrl(url) if url == &release_url
        ));
        manual.event(escape_event());
        manual.step();
        assert!(matches!(manual.state().last_outcome, DialogOutcome::Close));

        // UpToDate & Error allow Escape
        for state in [
            UpdateDialogState::UpToDate {
                current_version: "0.1.0".to_string(),
            },
            UpdateDialogState::Error("network error".to_string()),
        ] {
            let mut h = build_dialog_harness(ModalDialog::Update(state));
            h.step();
            let _ = h.get_by_label("Close");
            h.event(escape_event());
            h.step();
            assert!(matches!(h.state().last_outcome, DialogOutcome::Close));
        }
    }

    #[test]
    fn shortcuts_reference_includes_settings_shortcut_and_settings_dialog_escapes() {
        assert!(
            SHORTCUT_GROUPS
                .iter()
                .flat_map(|g| g.items.iter())
                .any(|&(action, keys)| action == "Settings" && keys == "Ctrl+,"),
            "Keyboard shortcuts reference must list Settings (Ctrl+,)"
        );

        let mut harness = build_dialog_harness(ModalDialog::Settings);
        harness.step();
        harness.step();

        assert!(harness.query_by_label("Live Markdown shortcuts").is_some());
        assert!(harness.query_by_label("Tab toggles Zen mode").is_some());
        assert!(harness.query_by_label("Check for updates on launch").is_some());
        assert!(harness.query_by_label("Check for Updates…").is_some());
        assert!(harness.query_by_label("Done").is_some());

        harness.event(escape_event());
        harness.step();
        assert!(matches!(
            harness.state().last_outcome,
            DialogOutcome::Close
        ));
    }
}
