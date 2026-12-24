//! Darkline modal dialogs: Templates, Page Setup, Export, Insert Table/Link, Add Note, Stats, Shortcuts, Unsaved Changes, Crash Recovery, About, Alert.

use super::theme::ThemeColors;
use super::widgets;
use crate::assets_embed::BUILTIN_DOC_FONTS;
use crate::document::io::ExportFormat;
use crate::document::templates::DocTemplate;
use crate::document::{PageOrientation, PageSetup, PageSize, PaperTheme, ViewMode};
use crate::recovery::RecoveryEntry;
use crate::state::AppState;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Order, RichText, Sense,
    Stroke, Ui, Vec2,
};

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
    Shortcuts,
    UnsavedChanges {
        tab_queue: Vec<u64>,
        quit_after: bool,
    },
    CrashRecovery {
        entries: Vec<RecoveryEntry>,
    },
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
}

/// Render the active modal dialog with Darkline backdrop dimming and centered rounded window.
pub fn show_modal_dialog(
    ctx: &egui::Context,
    modal: &mut ModalDialog,
    state: &mut AppState,
    theme: &ThemeColors,
) -> DialogOutcome {
    // Semi-transparent Darkline backdrop dimmer blocking interaction with the editor beneath.
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("wooly_modal_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(120));
        });

    let escape_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
    let enter_pressed =
        ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift && !i.modifiers.command);
    let cmd_enter_pressed = ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);

    let (win_id, width) = match modal {
        ModalDialog::NewFromTemplate { .. } => ("modal_new_template", 460.0),
        ModalDialog::PageSetup { .. } => ("modal_page_setup", 440.0),
        ModalDialog::Export { .. } => ("modal_export", 460.0),
        ModalDialog::InsertTable { .. } => ("modal_insert_table", 340.0),
        ModalDialog::InsertLink { .. } => ("modal_insert_link", 400.0),
        ModalDialog::AddComment { .. } => ("modal_add_comment", 400.0),
        ModalDialog::DocStats => ("modal_doc_stats", 380.0),
        ModalDialog::Shortcuts => ("modal_shortcuts", 520.0),
        ModalDialog::UnsavedChanges { .. } => ("modal_unsaved_changes", 420.0),
        ModalDialog::CrashRecovery { .. } => ("modal_crash_recovery", 440.0),
        ModalDialog::About => ("modal_about", 360.0),
        ModalDialog::Alert { .. } => ("modal_alert", 380.0),
    };

    let mut outcome = DialogOutcome::None;
    let frame = Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_strong))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16));

    egui::Window::new("")
        .id(Id::unique(win_id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(Order::Foreground)
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 8.0;

            outcome = match modal {
                ModalDialog::NewFromTemplate { selected } => {
                    show_new_from_template(ui, selected, theme, escape_pressed, enter_pressed)
                }
                ModalDialog::PageSetup { draft } => {
                    let confirm_enter =
                        cmd_enter_pressed || (enter_pressed && !ctx.egui_wants_keyboard_input());
                    show_page_setup(ui, draft, theme, escape_pressed, confirm_enter)
                }
                ModalDialog::Export { format } => {
                    show_export(ui, format, theme, escape_pressed, enter_pressed)
                }
                ModalDialog::InsertTable {
                    rows,
                    cols,
                    header_row,
                } => {
                    let confirm_enter =
                        cmd_enter_pressed || (enter_pressed && !ctx.egui_wants_keyboard_input());
                    show_insert_table(
                        ui,
                        rows,
                        cols,
                        header_row,
                        theme,
                        escape_pressed,
                        confirm_enter,
                    )
                }
                ModalDialog::InsertLink {
                    text,
                    url,
                    focus_requested,
                } => show_insert_link(
                    ui,
                    text,
                    url,
                    focus_requested,
                    theme,
                    escape_pressed,
                    enter_pressed,
                ),
                ModalDialog::AddComment {
                    quote,
                    text,
                    focus_requested,
                } => show_add_comment(
                    ui,
                    quote,
                    text,
                    focus_requested,
                    theme,
                    escape_pressed,
                    cmd_enter_pressed,
                ),
                ModalDialog::DocStats => {
                    show_doc_stats(ui, state, theme, escape_pressed, enter_pressed)
                }
                ModalDialog::Shortcuts => show_shortcuts(ui, theme, escape_pressed, enter_pressed),
                ModalDialog::UnsavedChanges {
                    tab_queue,
                    quit_after,
                } => show_unsaved_changes(ui, state, tab_queue, *quit_after, theme, escape_pressed),
                ModalDialog::CrashRecovery { entries } => {
                    show_crash_recovery(ui, entries, theme, escape_pressed)
                }
                ModalDialog::About => show_about(ui, theme, escape_pressed, enter_pressed),
                ModalDialog::Alert { title, message } => {
                    show_alert(ui, title, message, theme, escape_pressed, enter_pressed)
                }
            };
        });

    outcome
}

fn modal_header(ui: &mut Ui, theme: &ThemeColors, title: &str, subtitle: Option<&str>) {
    ui.label(
        RichText::new(title)
            .size(15.0)
            .strong()
            .color(theme.text_primary),
    );
    if let Some(sub) = subtitle {
        ui.label(RichText::new(sub).size(12.0).color(theme.text_secondary));
    }
    ui.add_space(2.0);
    let (line_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        line_rect.x_range(),
        line_rect.center().y,
        Stroke::new(1.0, theme.border_subtle),
    );
    ui.add_space(4.0);
}

fn modal_footer_divider(ui: &mut Ui, theme: &ThemeColors) {
    ui.add_space(4.0);
    let (line_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        line_rect.x_range(),
        line_rect.center().y,
        Stroke::new(1.0, theme.border_subtle),
    );
    ui.add_space(4.0);
}

fn show_new_from_template(
    ui: &mut Ui,
    selected: &mut usize,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "New from Template",
        Some("Choose a starter layout for your new document."),
    );

    if *selected >= DocTemplate::ALL.len() {
        *selected = 0;
    }

    let (up_pressed, down_pressed) = ui.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
        )
    });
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

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Create", true) || confirmed || enter_pressed {
            outcome = DialogOutcome::CreateFromTemplate(DocTemplate::ALL[*selected]);
        }
        if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_page_setup(
    ui: &mut Ui,
    draft: &mut PageSetup,
    theme: &ThemeColors,
    escape_pressed: bool,
    cmd_enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Page Setup",
        Some("Configure paper size, margins, appearance, and typography defaults."),
    );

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
                        if widgets::darkline_slider(ui, theme, &mut w, 440, 1000, sw).changed() {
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
                        if widgets::compact_action_button(ui, theme, "Normal (1\")", false) {
                            draft.margin_top = 72.0;
                            draft.margin_bottom = 72.0;
                            draft.margin_left = 72.0;
                            draft.margin_right = 72.0;
                        }
                        if widgets::compact_action_button(ui, theme, "Narrow (0.5\")", false) {
                            draft.margin_top = 36.0;
                            draft.margin_bottom = 36.0;
                            draft.margin_left = 36.0;
                            draft.margin_right = 36.0;
                        }
                        if widgets::compact_action_button(ui, theme, "Wide (1.5\")", false) {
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

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if widgets::compact_action_button(ui, theme, "Reset", false) {
            *draft = PageSetup::default();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::compact_action_button(ui, theme, "Apply", true) || cmd_enter_pressed {
                outcome = DialogOutcome::ApplyPageSetup(draft.clone());
            }
            if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_export(
    ui: &mut Ui,
    format: &mut ExportFormat,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Export Document",
        Some("Choose an export format for your document."),
    );

    let (up_pressed, down_pressed) = ui.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
        )
    });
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

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Export…", true) || confirmed || enter_pressed
        {
            outcome = DialogOutcome::ConfirmExport(*format);
        }
        if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_insert_table(
    ui: &mut Ui,
    rows: &mut i32,
    cols: &mut i32,
    header_row: &mut bool,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Insert Table",
        Some("Configure table dimensions and header styling."),
    );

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
            widgets::darkline_slider(ui, theme, rows, 1, 20, sw);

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
            widgets::darkline_slider(ui, theme, cols, 1, 12, sw);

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

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Insert", true) || enter_pressed {
            outcome = DialogOutcome::ConfirmInsertTable {
                rows: (*rows).clamp(1, 30) as usize,
                cols: (*cols).clamp(1, 12) as usize,
                header_row: *header_row,
            };
        }
        if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
            outcome = DialogOutcome::Close;
        }
    });

    outcome
}

fn show_insert_link(
    ui: &mut Ui,
    text: &mut String,
    url: &mut String,
    focus_requested: &mut bool,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Insert Link",
        Some("Add a clickable hyperlink to your document."),
    );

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

    modal_footer_divider(ui, theme);

    let can_confirm = !url.trim().is_empty();
    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if !url.is_empty() && widgets::compact_action_button(ui, theme, "Remove Link", false) {
            outcome = DialogOutcome::ConfirmInsertLink {
                text: text.clone(),
                url: String::new(),
            };
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_confirm, |ui| {
                if widgets::compact_action_button(ui, theme, "Insert Link", true)
                    || (enter_pressed && can_confirm)
                {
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
            if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_add_comment(
    ui: &mut Ui,
    quote: &mut String,
    text: &mut String,
    focus_requested: &mut bool,
    theme: &ThemeColors,
    escape_pressed: bool,
    cmd_enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Add Note",
        Some("Attach a note anchored to the current selection or paragraph."),
    );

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

    modal_footer_divider(ui, theme);

    let can_confirm = !text.trim().is_empty();
    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Ctrl+Enter to save")
                .size(11.0)
                .color(theme.text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_confirm, |ui| {
                if widgets::compact_action_button(ui, theme, "Add Note", true)
                    || (cmd_enter_pressed && can_confirm)
                {
                    outcome = DialogOutcome::ConfirmAddComment {
                        quote: quote.trim().to_string(),
                        text: text.trim().to_string(),
                    };
                }
            });
            if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_doc_stats(
    ui: &mut Ui,
    state: &mut AppState,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    let tab_id = state.active_tab().id;
    let display_name = state.tab_display_name(tab_id);
    let tab = state.active_tab_mut();
    let stats = tab.stats();
    let pages = tab.cached_page_count;
    let word_goal = tab.doc.word_goal;

    modal_header(ui, theme, "Document Statistics", Some(&display_name));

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

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Close", true)
            || escape_pressed
            || enter_pressed
        {
            outcome = DialogOutcome::Close;
        }
    });
    outcome
}

fn show_shortcuts(
    ui: &mut Ui,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Keyboard Shortcuts",
        Some("Quick reference for editing, formatting, and Markdown triggers."),
    );

    const GROUPS: &[(&str, &[(&str, &str)])] = &[
        (
            "FILE & TABS",
            &[
                ("New blank / from template", "Ctrl+N / Ctrl+Shift+N"),
                ("Open document", "Ctrl+O"),
                ("Save / Save As", "Ctrl+S / Ctrl+Shift+S"),
                ("Export… / Export PDF", "Ctrl+E / Ctrl+P"),
                ("Close / Reopen tab", "Ctrl+W / Ctrl+Shift+T"),
                ("Next / Previous tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
                ("Quit", "Ctrl+Q"),
            ],
        ),
        (
            "EDITING & SEARCH",
            &[
                ("Undo / Redo", "Ctrl+Z / Ctrl+Shift+Z, Ctrl+Y"),
                ("Cut / Copy / Paste", "Ctrl+X / Ctrl+C / Ctrl+V"),
                ("Paste plain text", "Ctrl+Shift+V"),
                ("Select all", "Ctrl+A"),
                ("Find / Find & Replace", "Ctrl+F / Ctrl+H"),
                ("Next / Previous match", "F3 / Shift+F3"),
            ],
        ),
        (
            "FORMATTING",
            &[
                ("Bold / Italic / Underline", "Ctrl+B / Ctrl+I / Ctrl+U"),
                ("Strikethrough / Inline code", "Ctrl+Shift+X / Ctrl+`"),
                ("Insert link / Clear formatting", "Ctrl+K / Ctrl+\\"),
                ("Normal / Headings 1–4", "Ctrl+Alt+0..4"),
                ("Indent / Outdent", "Ctrl+] / Ctrl+["),
                ("Insert page break", "Ctrl+Enter"),
            ],
        ),
        (
            "VIEW & NAVIGATION",
            &[
                ("Zen mode (hide/restore sidebars)", "Tab"),
                ("Focus mode (hide all chrome)", "F11 / Esc"),
                ("Zoom in / out", "Ctrl+= / Ctrl+- / Ctrl+Scroll"),
                ("Zoom 100% / Fit to width", "Ctrl+1 / Ctrl+0"),
                ("Outline sidebar", "Ctrl+Shift+O"),
                ("Inspector panel", "Ctrl+Shift+I"),
                ("Word count & statistics", "Ctrl+Shift+C"),
            ],
        ),
        (
            "MARKDOWN LIVE TRIGGERS",
            &[
                ("Headings 1 – 4", "# .. #### + Space"),
                ("Bullet / Numbered list", "- or 1. + Space"),
                ("Checklist item", "[] or [x] + Space"),
                ("Quote / Code block", "> + Space / ``` + Enter"),
                ("Horizontal rule", "--- + Space or Enter"),
            ],
        ),
    ];

    egui::ScrollArea::vertical()
        .id_salt("modal_shortcuts_scroll")
        .max_height(360.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for &(group, items) in GROUPS {
                widgets::hairline_frame(theme)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::section_label(ui, theme, group);
                        ui.add_space(4.0);
                        for &(desc, keys) in items {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(desc).size(12.0).color(theme.text_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    keycap_badge(ui, theme, keys);
                                });
                            });
                        }
                    });
            }
        });

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Close", true)
            || escape_pressed
            || enter_pressed
        {
            outcome = DialogOutcome::Close;
        }
    });
    outcome
}

fn show_unsaved_changes(
    ui: &mut Ui,
    state: &AppState,
    tab_queue: &[u64],
    quit_after: bool,
    theme: &ThemeColors,
    escape_pressed: bool,
) -> DialogOutcome {
    let Some(&tab_id) = tab_queue.first() else {
        return DialogOutcome::Close;
    };
    let name = state.tab_display_name(tab_id);
    let remaining_vec = tab_queue[1..].to_vec();
    let more = remaining_vec.len();

    modal_header(ui, theme, "Unsaved Changes", None);

    let prompt = if quit_after {
        format!("Save changes to “{name}” before quitting?")
    } else {
        format!("Save changes to “{name}” before closing?")
    };
    ui.label(RichText::new(prompt).size(13.0).color(theme.text_primary));
    ui.label(
        RichText::new("Your changes will be lost if you close without saving.")
            .size(12.0)
            .color(theme.text_secondary),
    );
    if more > 0 {
        let plural = if more == 1 { "document" } else { "documents" };
        ui.label(
            RichText::new(format!("{more} more unsaved {plural} waiting."))
                .size(11.5)
                .color(theme.text_muted),
        );
    }

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if widgets::compact_action_button(ui, theme, "Discard", false) {
            outcome = DialogOutcome::UnsavedDiscard {
                tab_id,
                remaining: remaining_vec.clone(),
                quit_after,
            };
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::compact_action_button(ui, theme, "Save", true) {
                outcome = DialogOutcome::UnsavedSave {
                    tab_id,
                    remaining: remaining_vec.clone(),
                    quit_after,
                };
            }
            if widgets::compact_action_button(ui, theme, "Cancel", false) || escape_pressed {
                outcome = DialogOutcome::UnsavedCancel;
            }
        });
    });

    outcome
}

fn show_crash_recovery(
    ui: &mut Ui,
    entries: &[RecoveryEntry],
    theme: &ThemeColors,
    escape_pressed: bool,
) -> DialogOutcome {
    modal_header(
        ui,
        theme,
        "Recover Unsaved Documents",
        Some("Wooly Docs found autosaved snapshots from a previous session."),
    );

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("modal_recovery_scroll")
                .max_height(220.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for entry in entries {
                        let title = if entry.title.trim().is_empty() {
                            "Untitled"
                        } else {
                            entry.title.as_str()
                        };
                        let path_text = entry
                            .original_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Unsaved document".to_string());
                        Frame::new()
                            .fill(theme.bg_elevated)
                            .stroke(Stroke::new(1.0, theme.border_subtle))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(title)
                                        .size(12.5)
                                        .strong()
                                        .color(theme.text_primary),
                                );
                                ui.label(
                                    RichText::new(path_text)
                                        .size(11.0)
                                        .color(theme.text_muted),
                                );
                            });
                    }
                });
        });

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.horizontal(|ui| {
        if widgets::compact_action_button(ui, theme, "Discard", false) {
            outcome = DialogOutcome::DiscardRecovery;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::compact_action_button(ui, theme, "Recover Tabs", true) {
                outcome = DialogOutcome::RecoverTabs(entries.to_vec());
            }
            if escape_pressed {
                outcome = DialogOutcome::Close;
            }
        });
    });

    outcome
}

fn show_about(
    ui: &mut Ui,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Wooly Docs")
                .size(16.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            keycap_badge(ui, theme, concat!("v", env!("CARGO_PKG_VERSION")));
        });
    });
    ui.label(
        RichText::new("Darkline native rich-text document editor.")
            .size(12.0)
            .color(theme.text_secondary),
    );
    ui.add_space(4.0);

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(
                    "Fast, distraction-free writing with paginated and pageless layouts, embedded tables and images, live outline and statistics, and native export to .wdoc, Markdown, Word (.docx), HTML, and PDF.",
                )
                .size(12.0)
                .color(theme.text_secondary),
            );
            ui.add_space(6.0);
            modal_stat_row(ui, theme, "Engine", "Rust · egui · wgpu");
            modal_stat_row(ui, theme, "Formats", ".wdoc · .md · .docx · .html · .pdf · .txt");
        });

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "Close", true)
            || escape_pressed
            || enter_pressed
        {
            outcome = DialogOutcome::Close;
        }
    });
    outcome
}

fn show_alert(
    ui: &mut Ui,
    title: &str,
    message: &str,
    theme: &ThemeColors,
    escape_pressed: bool,
    enter_pressed: bool,
) -> DialogOutcome {
    modal_header(ui, theme, title, None);

    ui.label(
        RichText::new(message)
            .size(12.5)
            .color(theme.text_secondary),
    );

    modal_footer_divider(ui, theme);

    let mut outcome = DialogOutcome::None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if widgets::compact_action_button(ui, theme, "OK", true) || escape_pressed || enter_pressed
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
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}
