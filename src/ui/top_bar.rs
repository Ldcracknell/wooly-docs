//! Top tab strip, cascading app menu, 2-row inset workspace toolbar,
//! Find & Replace bar, and bottom status HUD.

use super::theme::ThemeColors;
use super::widgets;
use crate::assets_embed::{IconAtlas, UiIcon, BUILTIN_DOC_FONTS};
use crate::document::editor::{self, FormatOp};
use crate::document::templates::DocTemplate;
use crate::document::{
    Block, BlockStyle, ListKind, PaperTheme, ParagraphBlock, Rgba, TextAlign, ViewMode,
};
use crate::state::{AppState, TabDoc};
use std::path::PathBuf;
use wooly_ui::chrome::{
    cached_galley, cached_keyed_galley, check_menu_item as suite_check_menu_item,
    horizontal_toolbar_scroll, menu_item as suite_menu_item, recent_files_menu,
    show_tab_strip as suite_show_tab_strip, RecentFilesAction, TabStripAction, TabStripEntry,
    TabStripIcons,
};

const MIN_FONT_SIZE: f32 = 8.0;
const MAX_FONT_SIZE: f32 = 72.0;
const LINE_SPACING_OPTIONS: &[f32] = &[1.0, 1.15, 1.35, 1.5, 2.0];

/// 10 curated crisp document ink colors.
const TEXT_COLOR_SWATCHES: &[([u8; 4], &str)] = &[
    ([0x18, 0x18, 0x1b, 0xff], "Charcoal"),
    ([0x52, 0x52, 0x5b, 0xff], "Slate Gray"),
    ([0xb9, 0x1c, 0x1c, 0xff], "Crimson"),
    ([0xc2, 0x41, 0x0c, 0xff], "Burnt Orange"),
    ([0xb4, 0x53, 0x09, 0xff], "Amber"),
    ([0x15, 0x80, 0x3d, 0xff], "Forest Green"),
    ([0x0f, 0x76, 0x6e, 0xff], "Teal"),
    ([0x1d, 0x4e, 0xd8, 0xff], "Royal Blue"),
    ([0x6d, 0x28, 0xd9, 0xff], "Violet"),
    ([0xbe, 0x18, 0x5d, 0xff], "Rose"),
];

/// 10 clean translucent-friendly highlight tints.
const HIGHLIGHT_COLOR_SWATCHES: &[([u8; 4], &str)] = &[
    ([0xfe, 0xf0, 0x8a, 0xff], "Yellow"),
    ([0xfd, 0xe6, 0x8a, 0xff], "Warm Amber"),
    ([0xfe, 0xd7, 0xaa, 0xff], "Peach"),
    ([0xfe, 0xca, 0xca, 0xff], "Soft Red"),
    ([0xfb, 0xcf, 0xe8, 0xff], "Pink"),
    ([0xe9, 0xd5, 0xff, 0xff], "Lavender"),
    ([0xbf, 0xdb, 0xfe, 0xff], "Sky Blue"),
    ([0x99, 0xf6, 0xe4, 0xff], "Mint Teal"),
    ([0xbb, 0xf7, 0xd0, 0xff], "Soft Green"),
    ([0xe4, 0xe4, 0xe7, 0xff], "Neutral Gray"),
];

#[derive(Debug, Clone, PartialEq)]
pub enum TopBarAction {
    // File
    NewBlankTab,
    NewFromTemplateDialog,
    NewTemplate(DocTemplate),
    Open,
    OpenRecent(PathBuf),
    ClearRecent,
    Save,
    SaveAs,
    ExportDialog,
    QuickExportPdf,
    CloseTab(u64),
    CloseOthers(u64),
    CloseTabsToRight(u64),
    DuplicateTab(u64),
    ReopenClosedTab,
    PageSetupDialog,
    Quit,

    // Tabs
    SelectTab(u64),
    ReorderTab { from: u64, to: u64 },

    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlainText,
    SelectAll,
    OpenFind,
    OpenFindReplace,
    FindQueryChanged,
    FindNext,
    FindPrev,
    ReplaceCurrent,
    ReplaceAll,
    CloseFind,

    // Format
    SetBlockStyle(BlockStyle),
    ApplyFormat(FormatOp),
    SetAlignment(TextAlign),
    ToggleList(ListKind),
    IndentIncrease,
    IndentDecrease,
    SetLineSpacing(f32),

    // Insert
    InsertTableDialog,
    InsertImageFile,
    InsertLinkDialog,
    InsertHorizontalRule,
    InsertPageBreak,
    InsertCodeBlock,
    InsertCallout,
    AddCommentDialog,

    // View
    ZoomIn,
    ZoomOut,
    Zoom100,
    ZoomFit,
    ToggleLeftSidebar,
    ToggleRightSidebar,
    ToggleZenMode,
    ToggleFocusMode,
    SetViewMode(ViewMode),
    SetPaperTheme(PaperTheme),
    ToggleRuler,
    ToggleFormattingMarks,

    // App / Dialogs
    ShowStatsDialog,
    ShowSettingsDialog,
    ShowShortcutsDialog,
    ShowAboutDialog,
}

pub fn show_tab_strip(
    ui: &mut egui::Ui,
    state: &AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    actions: &mut Vec<TopBarAction>,
) {
    let active_tab_id = state.active_tab().id;
    let titles: Vec<String> = state
        .tabs
        .iter()
        .map(|tab| state.tab_display_name(tab.id))
        .collect();
    let entries: Vec<TabStripEntry<'_, u64>> = state
        .tabs
        .iter()
        .zip(titles.iter())
        .map(|(tab, title)| TabStripEntry {
            id: tab.id,
            title: title.as_str(),
            active: tab.id == active_tab_id,
            modified: tab.modified,
        })
        .collect();
    let icons = TabStripIcons {
        menu: UiIcon::Menu,
        file: UiIcon::File,
        close: UiIcon::Close,
        plus: UiIcon::Plus,
    };
    let mut tab_actions = Vec::new();
    suite_show_tab_strip(
        ui,
        atlas,
        icons,
        theme,
        &entries,
        |id| state.tab_tooltip(id),
        |ui| show_app_menu(ui, state, actions),
        &mut tab_actions,
    );
    for action in tab_actions {
        match action {
            TabStripAction::Select(id) => actions.push(TopBarAction::SelectTab(id)),
            TabStripAction::Close(id) => actions.push(TopBarAction::CloseTab(id)),
            TabStripAction::CloseOthers(id) => actions.push(TopBarAction::CloseOthers(id)),
            TabStripAction::CloseTabsToRight(id) => {
                actions.push(TopBarAction::CloseTabsToRight(id));
            }
            TabStripAction::Duplicate(id) => actions.push(TopBarAction::DuplicateTab(id)),
            TabStripAction::Reorder { from, to } => {
                actions.push(TopBarAction::ReorderTab { from, to });
            }
            TabStripAction::NewTab => actions.push(TopBarAction::NewBlankTab),
            TabStripAction::Quit => actions.push(TopBarAction::Quit),
            _ => {}
        }
    }
}

fn show_app_menu(ui: &mut egui::Ui, state: &AppState, actions: &mut Vec<TopBarAction>) {
    let tab = state.active_tab();
    let active_tab_id = tab.id;
    let has_closed_tabs = !state.closed_tabs.is_empty();
    let can_undo = tab.history.can_undo();
    let can_redo = tab.history.can_redo();
    let eff = editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format);
    let active_para = active_paragraph(tab);
    let current_style = active_para.map(|p| p.style).unwrap_or(BlockStyle::Normal);
    let current_align = active_alignment(tab);
    let current_list = active_para.map(|p| p.list).unwrap_or(ListKind::None);
    let current_line_spacing = active_para.map(|p| p.line_spacing).unwrap_or(1.35);

    ui.menu_button("File", |ui| {
        menu_item(ui, "New", "Ctrl+N", TopBarAction::NewBlankTab, actions);
        ui.menu_button("New from Template", |ui| {
            for tmpl in DocTemplate::ALL {
                menu_item(
                    ui,
                    tmpl.label(),
                    "",
                    TopBarAction::NewTemplate(tmpl),
                    actions,
                );
            }
            ui.separator();
            menu_item(
                ui,
                "Browse Templates…",
                "Ctrl+Shift+N",
                TopBarAction::NewFromTemplateDialog,
                actions,
            );
        });
        menu_item(ui, "Open…", "Ctrl+O", TopBarAction::Open, actions);
        if let Some(recent_action) = recent_files_menu(ui, &state.settings.recent_files) {
            match recent_action {
                RecentFilesAction::Open(path) => actions.push(TopBarAction::OpenRecent(path)),
                RecentFilesAction::ClearRecent => actions.push(TopBarAction::ClearRecent),
            }
        }
        ui.separator();
        menu_item(ui, "Save", "Ctrl+S", TopBarAction::Save, actions);
        menu_item(
            ui,
            "Save As…",
            "Ctrl+Shift+S",
            TopBarAction::SaveAs,
            actions,
        );
        menu_item(ui, "Export…", "Ctrl+E", TopBarAction::ExportDialog, actions);
        menu_item(
            ui,
            "Export PDF…",
            "Ctrl+P",
            TopBarAction::QuickExportPdf,
            actions,
        );
        ui.separator();
        menu_item(
            ui,
            "Page Setup…",
            "",
            TopBarAction::PageSetupDialog,
            actions,
        );
        menu_item(
            ui,
            "Close Tab",
            "Ctrl+W",
            TopBarAction::CloseTab(active_tab_id),
            actions,
        );
        ui.add_enabled_ui(has_closed_tabs, |ui| {
            menu_item(
                ui,
                "Reopen Closed Tab",
                "Ctrl+Shift+T",
                TopBarAction::ReopenClosedTab,
                actions,
            );
        });
        ui.separator();
        menu_item(ui, "Quit", "Ctrl+Q", TopBarAction::Quit, actions);
    });

    ui.menu_button("Edit", |ui| {
        ui.add_enabled_ui(can_undo, |ui| {
            menu_item(ui, "Undo", "Ctrl+Z", TopBarAction::Undo, actions);
        });
        ui.add_enabled_ui(can_redo, |ui| {
            menu_item(ui, "Redo", "Ctrl+Shift+Z", TopBarAction::Redo, actions);
        });
        ui.separator();
        menu_item(ui, "Cut", "Ctrl+X", TopBarAction::Cut, actions);
        menu_item(ui, "Copy", "Ctrl+C", TopBarAction::Copy, actions);
        menu_item(ui, "Paste", "Ctrl+V", TopBarAction::Paste, actions);
        menu_item(
            ui,
            "Paste Plain Text",
            "Ctrl+Shift+V",
            TopBarAction::PastePlainText,
            actions,
        );
        ui.separator();
        menu_item(ui, "Select All", "Ctrl+A", TopBarAction::SelectAll, actions);
        ui.separator();
        menu_item(ui, "Find…", "Ctrl+F", TopBarAction::OpenFind, actions);
        menu_item(
            ui,
            "Find & Replace…",
            "Ctrl+H",
            TopBarAction::OpenFindReplace,
            actions,
        );
    });

    ui.menu_button("Insert", |ui| {
        menu_item(ui, "Table…", "", TopBarAction::InsertTableDialog, actions);
        menu_item(ui, "Image…", "", TopBarAction::InsertImageFile, actions);
        menu_item(
            ui,
            "Link…",
            "Ctrl+K",
            TopBarAction::InsertLinkDialog,
            actions,
        );
        ui.separator();
        menu_item(
            ui,
            "Horizontal Rule",
            "",
            TopBarAction::InsertHorizontalRule,
            actions,
        );
        menu_item(
            ui,
            "Page Break",
            "Ctrl+Enter",
            TopBarAction::InsertPageBreak,
            actions,
        );
        ui.separator();
        menu_item(ui, "Code Block", "", TopBarAction::InsertCodeBlock, actions);
        menu_item(ui, "Callout", "", TopBarAction::InsertCallout, actions);
        ui.separator();
        menu_item(ui, "Note…", "", TopBarAction::AddCommentDialog, actions);
    });

    ui.menu_button("Format", |ui| {
        ui.menu_button("Text", |ui| {
            check_menu_item(
                ui,
                eff.bold,
                "Bold",
                "Ctrl+B",
                TopBarAction::ApplyFormat(FormatOp::ToggleBold),
                actions,
            );
            check_menu_item(
                ui,
                eff.italic,
                "Italic",
                "Ctrl+I",
                TopBarAction::ApplyFormat(FormatOp::ToggleItalic),
                actions,
            );
            check_menu_item(
                ui,
                eff.underline,
                "Underline",
                "Ctrl+U",
                TopBarAction::ApplyFormat(FormatOp::ToggleUnderline),
                actions,
            );
            check_menu_item(
                ui,
                eff.strikethrough,
                "Strikethrough",
                "Ctrl+Shift+X",
                TopBarAction::ApplyFormat(FormatOp::ToggleStrikethrough),
                actions,
            );
            check_menu_item(
                ui,
                eff.code,
                "Inline Code",
                "Ctrl+`",
                TopBarAction::ApplyFormat(FormatOp::ToggleCode),
                actions,
            );
            ui.separator();
            check_menu_item(
                ui,
                eff.superscript,
                "Superscript",
                "",
                TopBarAction::ApplyFormat(FormatOp::ToggleSuperscript),
                actions,
            );
            check_menu_item(
                ui,
                eff.subscript,
                "Subscript",
                "",
                TopBarAction::ApplyFormat(FormatOp::ToggleSubscript),
                actions,
            );
        });
        ui.menu_button("Paragraph Style", |ui| {
            for style in BlockStyle::ALL {
                check_menu_item(
                    ui,
                    current_style == style,
                    style.label(),
                    "",
                    TopBarAction::SetBlockStyle(style),
                    actions,
                );
            }
        });
        ui.menu_button("Align", |ui| {
            for align in [
                TextAlign::Left,
                TextAlign::Center,
                TextAlign::Right,
                TextAlign::Justify,
            ] {
                check_menu_item(
                    ui,
                    current_align == align,
                    align.label(),
                    "",
                    TopBarAction::SetAlignment(align),
                    actions,
                );
            }
        });
        ui.menu_button("Lists", |ui| {
            check_menu_item(
                ui,
                matches!(current_list, ListKind::Bullet),
                "Bulleted List",
                "",
                TopBarAction::ToggleList(ListKind::Bullet),
                actions,
            );
            check_menu_item(
                ui,
                matches!(current_list, ListKind::Numbered),
                "Numbered List",
                "",
                TopBarAction::ToggleList(ListKind::Numbered),
                actions,
            );
            check_menu_item(
                ui,
                matches!(current_list, ListKind::Checklist { .. }),
                "Checklist",
                "",
                TopBarAction::ToggleList(ListKind::Checklist { checked: false }),
                actions,
            );
        });
        ui.menu_button("Line Spacing", |ui| {
            for &spacing in LINE_SPACING_OPTIONS {
                let label = format_line_spacing(spacing);
                check_menu_item(
                    ui,
                    (current_line_spacing - spacing).abs() < 0.02,
                    &label,
                    "",
                    TopBarAction::SetLineSpacing(spacing),
                    actions,
                );
            }
        });
        ui.separator();
        menu_item(ui, "Indent", "Ctrl+]", TopBarAction::IndentIncrease, actions);
        menu_item(ui, "Outdent", "Ctrl+[", TopBarAction::IndentDecrease, actions);
        ui.separator();
        menu_item(
            ui,
            "Clear Formatting",
            "Ctrl+\\",
            TopBarAction::ApplyFormat(FormatOp::ClearFormatting),
            actions,
        );
    });

    ui.menu_button("View", |ui| {
        menu_item(ui, "Zoom In", "Ctrl+=", TopBarAction::ZoomIn, actions);
        menu_item(ui, "Zoom Out", "Ctrl+-", TopBarAction::ZoomOut, actions);
        menu_item(ui, "Zoom 100%", "Ctrl+1", TopBarAction::Zoom100, actions);
        menu_item(ui, "Fit to Width", "Ctrl+0", TopBarAction::ZoomFit, actions);
        ui.separator();
        ui.menu_button("Page Layout", |ui| {
            let view_mode = tab.doc.page_setup.view_mode;
            check_menu_item(
                ui,
                view_mode == ViewMode::Paginated,
                "Paginated",
                "",
                TopBarAction::SetViewMode(ViewMode::Paginated),
                actions,
            );
            check_menu_item(
                ui,
                view_mode == ViewMode::Pageless,
                "Pageless",
                "",
                TopBarAction::SetViewMode(ViewMode::Pageless),
                actions,
            );
            ui.separator();
            let current_paper = tab.doc.page_setup.paper_theme;
            for paper in PaperTheme::ALL {
                let label = format!("Paper: {}", paper.label());
                check_menu_item(
                    ui,
                    current_paper == paper,
                    &label,
                    "",
                    TopBarAction::SetPaperTheme(paper),
                    actions,
                );
            }
        });
        check_menu_item(
            ui,
            state.settings.show_ruler,
            "Ruler",
            "",
            TopBarAction::ToggleRuler,
            actions,
        );
        check_menu_item(
            ui,
            state.settings.show_formatting_marks,
            "Formatting Marks",
            "",
            TopBarAction::ToggleFormattingMarks,
            actions,
        );
        ui.separator();
        check_menu_item(
            ui,
            state.settings.left_sidebar_open,
            "Outline Sidebar",
            "Ctrl+Shift+O",
            TopBarAction::ToggleLeftSidebar,
            actions,
        );
        check_menu_item(
            ui,
            state.settings.right_sidebar_open,
            "Inspector Panel",
            "Ctrl+Shift+I",
            TopBarAction::ToggleRightSidebar,
            actions,
        );
        let zen_active = !state.settings.left_sidebar_open && !state.settings.right_sidebar_open;
        check_menu_item(
            ui,
            zen_active,
            "Zen Mode",
            "Tab",
            TopBarAction::ToggleZenMode,
            actions,
        );
        check_menu_item(
            ui,
            state.focus_mode,
            "Focus Mode",
            "F11",
            TopBarAction::ToggleFocusMode,
            actions,
        );
        ui.separator();
        menu_item(
            ui,
            "Word Count…",
            "Ctrl+Shift+C",
            TopBarAction::ShowStatsDialog,
            actions,
        );
    });

    ui.separator();
    menu_item(
        ui,
        "Settings…",
        "Ctrl+,",
        TopBarAction::ShowSettingsDialog,
        actions,
    );
    menu_item(
        ui,
        "Keyboard Shortcuts…",
        "",
        TopBarAction::ShowShortcutsDialog,
        actions,
    );
    menu_item(
        ui,
        "About Wooly Docs…",
        "",
        TopBarAction::ShowAboutDialog,
        actions,
    );
}

fn check_menu_item(
    ui: &mut egui::Ui,
    checked: bool,
    label: &str,
    shortcut: &str,
    action: TopBarAction,
    actions: &mut Vec<TopBarAction>,
) {
    if suite_check_menu_item(ui, checked, label, shortcut) {
        actions.push(action);
    }
}

fn menu_item(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    action: TopBarAction,
    actions: &mut Vec<TopBarAction>,
) {
    if suite_menu_item(ui, label, shortcut) {
        actions.push(action);
    }
}

pub fn show_primary_toolbar(
    ui: &mut egui::Ui,
    state: &AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    actions: &mut Vec<TopBarAction>,
) {
    let full = ui.available_rect_before_wrap();
    ui.set_min_size(full.size());
    let right_w = 188.0;
    let right_rect = egui::Rect::from_min_max(
        egui::pos2((full.right() - right_w).max(full.left()), full.top()),
        full.max,
    );
    let left_rect = egui::Rect::from_min_max(
        full.min,
        egui::pos2((right_rect.left() - 6.0).max(full.left()), full.bottom()),
    );

    let tab = state.active_tab();
    let can_undo = tab.history.can_undo();
    let can_redo = tab.history.can_redo();
    let eff = editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format);
    let active_para = active_paragraph(tab);
    let current_style = active_para.map(|p| p.style).unwrap_or(BlockStyle::Normal);
    let current_font = eff
        .font_family
        .as_deref()
        .unwrap_or(tab.doc.page_setup.default_font.as_str());
    let current_size = resolved_font_size(tab, current_style, eff.font_size);

    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        ui.set_clip_rect(left_rect);
        horizontal_toolbar_scroll(ui, theme, "workspace_primary_toolbar_left", |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;

                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::PanelLeft,
                    state.settings.left_sidebar_open,
                    "Outline sidebar (Ctrl+Shift+O)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::ToggleLeftSidebar);
                }

                widgets::subtle_divider(ui, theme);

                history_icon_button(
                    ui,
                    atlas,
                    theme,
                    can_undo,
                    UiIcon::Undo,
                    "Undo (Ctrl+Z)",
                    TopBarAction::Undo,
                    actions,
                );
                history_icon_button(
                    ui,
                    atlas,
                    theme,
                    can_redo,
                    UiIcon::Redo,
                    "Redo (Ctrl+Shift+Z)",
                    TopBarAction::Redo,
                    actions,
                );

                widgets::subtle_divider(ui, theme);
                ui.add_space(2.0);

                // Block style dropdown (72px)
                let style_combo = egui::ComboBox::from_id_salt("doc_block_style_combo")
                    .width(72.0)
                    .selected_text(current_style.short_label())
                    .show_ui(ui, |ui| {
                        for style in BlockStyle::ALL {
                            if ui
                                .selectable_label(current_style == style, style.label())
                                .clicked()
                            {
                                actions.push(TopBarAction::SetBlockStyle(style));
                            }
                        }
                    });
                widgets::hover_tooltip(style_combo.response, "Block style");

                ui.add_space(2.0);

                // Font family dropdown (98px)
                let font_combo = egui::ComboBox::from_id_salt("doc_font_family_combo")
                    .width(98.0)
                    .selected_text(current_font)
                    .show_ui(ui, |ui| {
                        for &font_name in BUILTIN_DOC_FONTS {
                            if ui
                                .selectable_label(current_font == font_name, font_name)
                                .clicked()
                            {
                                actions.push(TopBarAction::ApplyFormat(FormatOp::SetFontFamily(
                                    Some(font_name.to_owned()),
                                )));
                            }
                        }
                    });
                widgets::hover_tooltip(font_combo.response, "Font family");

                ui.add_space(2.0);

                // Font size control (-, DragValue 8..=72 pt, +)
                ui.add_enabled_ui(current_size > MIN_FONT_SIZE + 0.01, |ui| {
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::Minus,
                        false,
                        "Decrease font size",
                    )
                    .clicked()
                    {
                        let next = (current_size - 1.0).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                        actions.push(TopBarAction::ApplyFormat(FormatOp::SetFontSize(Some(next))));
                    }
                });
                let mut shown_size = current_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                let size_resp = ui.add_sized(
                    egui::vec2(34.0, 22.0),
                    egui::DragValue::new(&mut shown_size)
                        .range(MIN_FONT_SIZE..=MAX_FONT_SIZE)
                        .speed(0.5)
                        .max_decimals(1),
                );
                let mut size_changed = size_resp.changed();
                let wheel_steps = consume_vertical_wheel_steps(
                    ui,
                    size_resp.id,
                    size_resp.hovered() && !size_resp.dragged(),
                );
                if wheel_steps != 0 {
                    let next =
                        (shown_size + wheel_steps as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                    if (next - shown_size).abs() > f32::EPSILON {
                        shown_size = next;
                        size_changed = true;
                        ui.ctx().request_repaint();
                    }
                }
                widgets::hover_tooltip(size_resp, "Font size (pt)");
                if size_changed {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::SetFontSize(Some(
                        shown_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE),
                    ))));
                }
                ui.add_enabled_ui(current_size < MAX_FONT_SIZE - 0.01, |ui| {
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::Plus,
                        false,
                        "Increase font size",
                    )
                    .clicked()
                    {
                        let next = (current_size + 1.0).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                        actions.push(TopBarAction::ApplyFormat(FormatOp::SetFontSize(Some(next))));
                    }
                });

                widgets::subtle_divider(ui, theme);

                // Inline formatting toggles reflecting effective_format
                let format_buttons: &[(UiIcon, bool, &str, FormatOp)] = &[
                    (
                        UiIcon::Bold,
                        eff.bold,
                        "Bold (Ctrl+B)",
                        FormatOp::ToggleBold,
                    ),
                    (
                        UiIcon::Italic,
                        eff.italic,
                        "Italic (Ctrl+I)",
                        FormatOp::ToggleItalic,
                    ),
                    (
                        UiIcon::Underline,
                        eff.underline,
                        "Underline (Ctrl+U)",
                        FormatOp::ToggleUnderline,
                    ),
                    (
                        UiIcon::Strikethrough,
                        eff.strikethrough,
                        "Strikethrough (Ctrl+Shift+X)",
                        FormatOp::ToggleStrikethrough,
                    ),
                    (
                        UiIcon::Code,
                        eff.code,
                        "Inline code (Ctrl+`)",
                        FormatOp::ToggleCode,
                    ),
                    (
                        UiIcon::Superscript,
                        eff.superscript,
                        "Superscript",
                        FormatOp::ToggleSuperscript,
                    ),
                    (
                        UiIcon::Subscript,
                        eff.subscript,
                        "Subscript",
                        FormatOp::ToggleSubscript,
                    ),
                ];
                for (icon, active, tooltip, op) in format_buttons {
                    if widgets::icon_button_compact(ui, atlas, theme, *icon, *active, tooltip)
                        .clicked()
                    {
                        actions.push(TopBarAction::ApplyFormat(op.clone()));
                    }
                }

                // Text Color swatch + popup
                let text_color_btn =
                    widgets::color_swatch_button(ui, theme, eff.color, "A", "Text color");
                show_color_picker_popup(
                    &text_color_btn,
                    theme,
                    eff.color,
                    TEXT_COLOR_SWATCHES,
                    "Default ink",
                    |choice| actions.push(TopBarAction::ApplyFormat(FormatOp::SetColor(choice))),
                );

                // Highlight Color swatch + popup
                let highlight_btn =
                    widgets::color_swatch_button(ui, theme, eff.highlight, "H", "Highlight color");
                show_color_picker_popup(
                    &highlight_btn,
                    theme,
                    eff.highlight,
                    HIGHLIGHT_COLOR_SWATCHES,
                    "No highlight",
                    |choice| {
                        actions.push(TopBarAction::ApplyFormat(FormatOp::SetHighlight(choice)))
                    },
                );

                // Clear formatting
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::ClearFormat,
                    false,
                    "Clear formatting (Ctrl+\\)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::ApplyFormat(FormatOp::ClearFormatting));
                }
            });
        });
    });

    // Right-anchored fixed group:
    // [Pageless] | [-] [100%] [+] [Fit] | [PanelRight]
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;

            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::PanelRight,
                state.settings.right_sidebar_open,
                "Inspector panel (Ctrl+Shift+I)",
            )
            .clicked()
            {
                actions.push(TopBarAction::ToggleRightSidebar);
            }

            widgets::subtle_divider(ui, theme);

            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Fit,
                false,
                "Fit to width (Ctrl+0)",
            )
            .clicked()
            {
                actions.push(TopBarAction::ZoomFit);
            }
            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Plus,
                false,
                "Zoom in (Ctrl+=)",
            )
            .clicked()
            {
                actions.push(TopBarAction::ZoomIn);
            }

            let zoom_id = egui::Id::unique(("docs_zoom_label", theme.dark));
            let zoom_text = cached_keyed_galley(ui, zoom_id, tab.zoom.to_bits(), || {
                (
                    format!("{:.0}%", tab.zoom * 100.0),
                    egui::FontId::monospace(11.5),
                    theme.text_secondary,
                )
            });
            let zoom_btn = ui.add_sized(
                egui::vec2(38.0, 20.0),
                egui::Button::new(zoom_text).frame(false),
            );
            if zoom_btn.clicked() {
                actions.push(TopBarAction::Zoom100);
            }
            widgets::hover_tooltip(zoom_btn, "Reset zoom to 100% (Ctrl+1)");

            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Minus,
                false,
                "Zoom out (Ctrl+-)",
            )
            .clicked()
            {
                actions.push(TopBarAction::ZoomOut);
            }

            widgets::subtle_divider(ui, theme);

            let is_pageless = tab.doc.page_setup.view_mode == ViewMode::Pageless;
            let pageless_tooltip = if is_pageless {
                "Switch to Paginated view"
            } else {
                "Switch to Pageless view"
            };
            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Pageless,
                is_pageless,
                pageless_tooltip,
            )
            .clicked()
            {
                let next_mode = if is_pageless {
                    ViewMode::Paginated
                } else {
                    ViewMode::Pageless
                };
                actions.push(TopBarAction::SetViewMode(next_mode));
            }
        },
    );
}

pub fn show_secondary_toolbar(
    ui: &mut egui::Ui,
    state: &AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    actions: &mut Vec<TopBarAction>,
) {
    let full = ui.available_rect_before_wrap();
    ui.set_min_size(full.size());
    let right_w = 108.0;
    let right_rect = egui::Rect::from_min_max(
        egui::pos2((full.right() - right_w).max(full.left()), full.top()),
        full.max,
    );
    let left_rect = egui::Rect::from_min_max(
        full.min,
        egui::pos2((right_rect.left() - 6.0).max(full.left()), full.bottom()),
    );

    let tab = state.active_tab();
    let active_para = active_paragraph(tab);
    let current_style = active_para.map(|p| p.style).unwrap_or(BlockStyle::Normal);
    let current_align = active_alignment(tab);
    let current_list = active_para.map(|p| p.list).unwrap_or(ListKind::None);
    let current_line_spacing = active_para.map(|p| p.line_spacing).unwrap_or(1.35);

    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        ui.set_clip_rect(left_rect);
        horizontal_toolbar_scroll(ui, theme, "workspace_secondary_toolbar_left", |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;

                // Alignment buttons
                for (icon, align, tooltip) in [
                    (UiIcon::AlignLeft, TextAlign::Left, "Align left"),
                    (UiIcon::AlignCenter, TextAlign::Center, "Align center"),
                    (UiIcon::AlignRight, TextAlign::Right, "Align right"),
                    (UiIcon::AlignJustify, TextAlign::Justify, "Justify"),
                ] {
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        icon,
                        current_align == align,
                        tooltip,
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::SetAlignment(align));
                    }
                }

                widgets::subtle_divider(ui, theme);

                // Lists + Indent
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::ListBullet,
                    matches!(current_list, ListKind::Bullet),
                    "Bulleted list",
                )
                .clicked()
                {
                    actions.push(TopBarAction::ToggleList(ListKind::Bullet));
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::ListOrdered,
                    matches!(current_list, ListKind::Numbered),
                    "Numbered list",
                )
                .clicked()
                {
                    actions.push(TopBarAction::ToggleList(ListKind::Numbered));
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::ListTodo,
                    matches!(current_list, ListKind::Checklist { .. }),
                    "Checklist",
                )
                .clicked()
                {
                    actions.push(TopBarAction::ToggleList(ListKind::Checklist {
                        checked: false,
                    }));
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::IndentDecrease,
                    false,
                    "Decrease indent (Ctrl+[)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::IndentDecrease);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::IndentIncrease,
                    false,
                    "Increase indent (Ctrl+])",
                )
                .clicked()
                {
                    actions.push(TopBarAction::IndentIncrease);
                }

                widgets::subtle_divider(ui, theme);
                ui.add_space(2.0);

                // Line spacing dropdown
                let spacing_combo = egui::ComboBox::from_id_salt("doc_line_spacing_combo")
                    .width(56.0)
                    .selected_text(format_line_spacing(current_line_spacing))
                    .show_ui(ui, |ui| {
                        for &spacing in LINE_SPACING_OPTIONS {
                            let selected = (current_line_spacing - spacing).abs() < 0.02;
                            if ui
                                .selectable_label(selected, format_line_spacing(spacing))
                                .clicked()
                            {
                                actions.push(TopBarAction::SetLineSpacing(spacing));
                            }
                        }
                    });
                widgets::hover_tooltip(spacing_combo.response, "Line spacing");

                ui.add_space(2.0);
                widgets::subtle_divider(ui, theme);

                // Insert controls
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Table,
                    false,
                    "Insert table…",
                )
                .clicked()
                {
                    actions.push(TopBarAction::InsertTableDialog);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Image,
                    false,
                    "Insert image…",
                )
                .clicked()
                {
                    actions.push(TopBarAction::InsertImageFile);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Link,
                    false,
                    "Insert link… (Ctrl+K)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::InsertLinkDialog);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Quote,
                    current_style == BlockStyle::Quote,
                    "Block quote",
                )
                .clicked()
                {
                    let next = if current_style == BlockStyle::Quote {
                        BlockStyle::Normal
                    } else {
                        BlockStyle::Quote
                    };
                    actions.push(TopBarAction::SetBlockStyle(next));
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::CodeBlock,
                    current_style == BlockStyle::CodeBlock,
                    "Code block",
                )
                .clicked()
                {
                    if current_style == BlockStyle::CodeBlock {
                        actions.push(TopBarAction::SetBlockStyle(BlockStyle::Normal));
                    } else {
                        actions.push(TopBarAction::InsertCodeBlock);
                    }
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Callout,
                    current_style == BlockStyle::Callout,
                    "Callout block",
                )
                .clicked()
                {
                    if current_style == BlockStyle::Callout {
                        actions.push(TopBarAction::SetBlockStyle(BlockStyle::Normal));
                    } else {
                        actions.push(TopBarAction::InsertCallout);
                    }
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Hr,
                    false,
                    "Horizontal rule",
                )
                .clicked()
                {
                    actions.push(TopBarAction::InsertHorizontalRule);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::PageBreak,
                    false,
                    "Page break (Ctrl+Enter)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::InsertPageBreak);
                }
                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Comment,
                    false,
                    "Add note…",
                )
                .clicked()
                {
                    actions.push(TopBarAction::AddCommentDialog);
                }
            });
        });
    });

    // Right-anchored compact group: Pilcrow, Ruler, Find, Focus Mode
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;

            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Focus,
                state.focus_mode,
                "Focus mode (F11)",
            )
            .clicked()
            {
                actions.push(TopBarAction::ToggleFocusMode);
            }
            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Search,
                state.find.open,
                "Find (Ctrl+F)",
            )
            .clicked()
            {
                if state.find.open {
                    actions.push(TopBarAction::CloseFind);
                } else {
                    actions.push(TopBarAction::OpenFind);
                }
            }
            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Ruler,
                state.settings.show_ruler,
                "Toggle ruler",
            )
            .clicked()
            {
                actions.push(TopBarAction::ToggleRuler);
            }
            if widgets::icon_button_compact(
                ui,
                atlas,
                theme,
                UiIcon::Pilcrow,
                state.settings.show_formatting_marks,
                "Formatting marks",
            )
            .clicked()
            {
                actions.push(TopBarAction::ToggleFormattingMarks);
            }
        },
    );
}

pub fn show_find_bar(
    ui: &mut egui::Ui,
    state: &mut AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    actions: &mut Vec<TopBarAction>,
) {
    if !state.find.open {
        return;
    }

    let frame = egui::Frame::new()
        .fill(egui::Color32::TRANSPARENT)
        .stroke(egui::Stroke::NONE)
        .inner_margin(egui::Margin::symmetric(0, 2));

    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;

            // Row 1: Find input + match counter + flags + prev/next + close
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                let toggle_glyph = if state.find.show_replace {
                    "▼"
                } else {
                    "▶"
                };
                let toggle_tip = if state.find.show_replace {
                    "Hide replace"
                } else {
                    "Show replace (Ctrl+H)"
                };
                if widgets::text_toggle_button_compact(
                    ui,
                    theme,
                    toggle_glyph,
                    state.find.show_replace,
                    toggle_tip,
                )
                .clicked()
                {
                    state.find.show_replace = !state.find.show_replace;
                }

                let find_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.find.query)
                        .id_salt("docs_find_query_input")
                        .desired_width(196.0)
                        .hint_text("Find in document…"),
                );
                if state.find.focus_requested {
                    find_resp.request_focus();
                    let char_len = state.find.query.chars().count();
                    if char_len > 0 {
                        let mut te_state =
                            egui::TextEdit::load_state(ui.ctx(), find_resp.id).unwrap_or_default();
                        let range = egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(char_len),
                        );
                        te_state.cursor.set_char_range(Some(range));
                        te_state.store(ui.ctx(), find_resp.id);
                    }
                    state.find.focus_requested = false;
                }
                if find_resp.changed() {
                    state.find.dirty = true;
                    actions.push(TopBarAction::FindQueryChanged);
                }
                let find_active = find_resp.has_focus() || find_resp.lost_focus();
                if find_active {
                    let (enter, shift, esc) = ui.input(|i| {
                        (
                            i.key_pressed(egui::Key::Enter),
                            i.modifiers.shift,
                            i.key_pressed(egui::Key::Escape),
                        )
                    });
                    if esc {
                        actions.push(TopBarAction::CloseFind);
                    } else if enter {
                        if shift {
                            actions.push(TopBarAction::FindPrev);
                        } else {
                            actions.push(TopBarAction::FindNext);
                        }
                        find_resp.request_focus();
                    }
                }

                // Match counter
                let (counter_text, counter_color) = if state.find.query.is_empty() {
                    (String::new(), theme.text_muted)
                } else if state.find.matches.is_empty() {
                    ("No matches".to_owned(), theme.danger)
                } else {
                    let total = state.find.matches.len();
                    let idx = (state.find.current_match + 1).min(total);
                    (format!("{idx} / {total}"), theme.text_secondary)
                };
                ui.add_sized(
                    egui::vec2(68.0, 20.0),
                    egui::Label::new(
                        egui::RichText::new(counter_text)
                            .monospace()
                            .size(11.0)
                            .color(counter_color),
                    ),
                );

                // Case sensitive toggle
                if widgets::text_toggle_button_compact(
                    ui,
                    theme,
                    "Aa",
                    state.find.case_sensitive,
                    "Match case",
                )
                .clicked()
                {
                    state.find.case_sensitive = !state.find.case_sensitive;
                    state.find.dirty = true;
                    actions.push(TopBarAction::FindQueryChanged);
                }

                // Whole word toggle
                if widgets::text_toggle_button_compact(
                    ui,
                    theme,
                    "W",
                    state.find.whole_word,
                    "Whole word",
                )
                .clicked()
                {
                    state.find.whole_word = !state.find.whole_word;
                    state.find.dirty = true;
                    actions.push(TopBarAction::FindQueryChanged);
                }

                widgets::subtle_divider(ui, theme);

                let has_matches = !state.find.matches.is_empty();
                ui.add_enabled_ui(has_matches, |ui| {
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::ArrowUp,
                        false,
                        "Previous match (Shift+Enter)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::FindPrev);
                    }
                    if widgets::icon_button_compact(
                        ui,
                        atlas,
                        theme,
                        UiIcon::ArrowDown,
                        false,
                        "Next match (Enter)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::FindNext);
                    }
                });

                if widgets::icon_button_compact(
                    ui,
                    atlas,
                    theme,
                    UiIcon::Close,
                    false,
                    "Close (Esc)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::CloseFind);
                }
            });

            // Row 2: Replace input + Replace + All
            if state.find.show_replace {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // Align under the Find input (matching the 24px chevron toggle)
                    ui.add_space(24.0);

                    let replace_resp = ui.add(
                        egui::TextEdit::singleline(&mut state.find.replace)
                            .id_salt("docs_find_replace_input")
                            .desired_width(196.0)
                            .hint_text("Replace with…"),
                    );
                    let replace_active = replace_resp.has_focus() || replace_resp.lost_focus();
                    if replace_active {
                        let (enter, esc) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::Enter),
                                i.key_pressed(egui::Key::Escape),
                            )
                        });
                        if esc {
                            actions.push(TopBarAction::CloseFind);
                        } else if enter && !state.find.matches.is_empty() {
                            actions.push(TopBarAction::ReplaceCurrent);
                            replace_resp.request_focus();
                        }
                    }

                    let has_matches = !state.find.matches.is_empty();
                    ui.add_enabled_ui(has_matches, |ui| {
                        if widgets::toolbar_action_button(ui, theme, "Replace", false) {
                            actions.push(TopBarAction::ReplaceCurrent);
                        }
                        if widgets::toolbar_action_button(ui, theme, "All", false) {
                            actions.push(TopBarAction::ReplaceAll);
                        }
                    });
                });
            }
        });
    });
}

pub fn show_status_hud(
    ui: &mut egui::Ui,
    state: &AppState,
    theme: &ThemeColors,
    cursor_line_col: (usize, usize),
    current_page: usize,
    total_pages: usize,
) {
    let tab = state.active_tab();
    let stats = if tab.cached_stats_rev == tab.revision {
        tab.cached_stats
    } else {
        tab.doc.stats()
    };
    let page_setup = &tab.doc.page_setup;
    let active_para = active_paragraph(tab);
    let current_style = active_para.map(|p| p.style).unwrap_or(BlockStyle::Normal);
    let eff = editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format);
    let font_name = eff
        .font_family
        .as_deref()
        .unwrap_or(page_setup.default_font.as_str());
    let font_size = resolved_font_size(tab, current_style, eff.font_size);

    let full = ui.available_rect_before_wrap();
    ui.set_min_size(full.size());

    let zoom_pct = (tab.zoom * 100.0).round() as i32;
    let paper_short = page_setup.size.short_label();
    let right_key = (cursor_line_col.0, cursor_line_col.1, paper_short, zoom_pct);
    let right_id = egui::Id::unique(("docs_hud_right", theme.dark));
    let right_galley = cached_keyed_galley(ui, right_id, right_key, || {
        (
            format!(
                "Ln {}, Col {}  ·  {}  ·  {}%",
                cursor_line_col.0, cursor_line_col.1, paper_short, zoom_pct
            ),
            egui::FontId::monospace(11.0),
            theme.text_muted,
        )
    });
    let right_w = right_galley.size().x + 8.0;
    let right_rect = egui::Rect::from_min_max(
        egui::pos2((full.right() - right_w).max(full.left()), full.top()),
        full.max,
    );
    let left_rect = egui::Rect::from_min_max(
        full.min,
        egui::pos2((right_rect.left() - 10.0).max(full.left()), full.bottom()),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        ui.set_clip_rect(left_rect);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            let page_str = match page_setup.view_mode {
                ViewMode::Paginated => {
                    let total = total_pages.max(1);
                    let cur = current_page.clamp(1, total);
                    format!("Page {cur} / {total}")
                }
                ViewMode::Pageless => "Pageless".to_owned(),
            };
            let words_str = if tab.doc.word_goal > 0 {
                format!("{}/{} words", stats.words, tab.doc.word_goal)
            } else {
                format!("{} words", stats.words)
            };
            let chars_str = format!("{} chars", stats.chars_with_spaces);
            let read_str = format!("~{} min read", stats.reading_minutes);
            let style_summary = format!(
                "{} · {} {}",
                current_style.label(),
                font_name,
                format_pt_size(font_size)
            );

            let left_key = (
                page_setup.view_mode == ViewMode::Pageless,
                current_page,
                total_pages,
                stats.words,
                tab.doc.word_goal,
                stats.chars_with_spaces,
                stats.reading_minutes,
            );
            let left_metrics_id = egui::Id::unique(("docs_hud_left_metrics", theme.dark));
            let left_metrics = cached_keyed_galley(ui, left_metrics_id, left_key, || {
                (
                    format!("{page_str}  ·  {words_str}  ·  {chars_str}  ·  {read_str}"),
                    egui::FontId::monospace(11.0),
                    theme.text_secondary,
                )
            });
            ui.label(left_metrics);

            let sep_id = egui::Id::unique(("docs_hud_sep", theme.dark));
            let sep = cached_galley(ui, sep_id, || {
                (
                    "·".to_owned(),
                    egui::FontId::proportional(11.0),
                    theme.text_muted,
                )
            });
            ui.label(sep);

            let style_id = egui::Id::unique(("docs_hud_style", theme.dark));
            let style_galley = cached_keyed_galley(ui, style_id, style_summary.clone(), || {
                (
                    style_summary,
                    egui::FontId::proportional(11.0),
                    theme.text_muted,
                )
            });
            ui.label(style_galley);
        });
    });

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.label(right_galley);
        },
    );
}

fn active_paragraph(tab: &TabDoc) -> Option<&ParagraphBlock> {
    let idx = tab
        .selection
        .focus
        .block
        .min(tab.doc.blocks.len().saturating_sub(1));
    tab.doc.blocks.get(idx).and_then(|b| b.as_paragraph())
}

fn active_alignment(tab: &TabDoc) -> TextAlign {
    let idx = tab
        .selection
        .focus
        .block
        .min(tab.doc.blocks.len().saturating_sub(1));
    match tab.doc.blocks.get(idx) {
        Some(Block::Paragraph(p)) => p.align,
        Some(Block::Image(img)) => img.align,
        _ => TextAlign::Left,
    }
}

fn resolved_font_size(tab: &TabDoc, style: BlockStyle, explicit: Option<f32>) -> f32 {
    explicit.unwrap_or_else(|| {
        if style == BlockStyle::Normal {
            tab.doc.page_setup.default_font_size
        } else {
            style.default_font_size()
        }
    })
}

fn format_line_spacing(spacing: f32) -> String {
    if (spacing - spacing.round()).abs() < 0.01
        || ((spacing * 10.0) - (spacing * 10.0).round()).abs() < 0.05
    {
        format!("{spacing:.1}")
    } else {
        format!("{spacing:.2}")
    }
}

fn format_pt_size(size: f32) -> String {
    if (size - size.round()).abs() < 0.05 {
        format!("{:.0}pt", size.round())
    } else {
        format!("{size:.1}pt")
    }
}

#[allow(clippy::too_many_arguments)]
fn history_icon_button(
    ui: &mut egui::Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    enabled: bool,
    icon: UiIcon,
    tooltip: &str,
    action: TopBarAction,
    actions: &mut Vec<TopBarAction>,
) {
    if enabled {
        if widgets::icon_button_compact(ui, atlas, theme, icon, false, tooltip).clicked() {
            actions.push(action);
        }
    } else {
        ui.add_enabled_ui(false, |ui| {
            let _ = widgets::icon_button_compact(ui, atlas, theme, icon, false, tooltip);
        });
    }
}

fn show_color_picker_popup(
    anchor: &egui::Response,
    theme: &ThemeColors,
    current: Option<Rgba>,
    swatches: &[([u8; 4], &str)],
    none_label: &str,
    on_pick: impl FnOnce(Option<Rgba>),
) {
    egui::Popup::menu(anchor).show(|ui| {
        if let Some(choice) =
            widgets::color_palette_popup_grid(ui, theme, current, swatches, true, none_label)
        {
            on_pick(choice);
            ui.close();
        }
    });
}

const WHEEL_POINTS_PER_STEP: f64 = 15.0;
const WHEEL_LINES_PER_PAGE: f64 = 5.0;

fn consume_vertical_wheel_steps(ui: &egui::Ui, id: egui::Id, active: bool) -> i32 {
    let accum_id = id.with("wheel_accum");
    if !active {
        if ui.data(|d| d.get_temp::<f64>(accum_id)).is_some() {
            ui.data_mut(|d| d.remove_temp::<f64>(accum_id));
        }
        return 0;
    }

    let delta_notches: f64 = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    phase,
                    modifiers,
                    ..
                } if *phase != egui::TouchPhase::End
                    && *phase != egui::TouchPhase::Cancel
                    && !modifiers.ctrl
                    && !modifiers.command
                    && !modifiers.mac_cmd
                    && !modifiers.alt
                    && !modifiers.shift
                    && delta.y != 0.0 =>
                {
                    let dy = delta.y as f64;
                    Some(match unit {
                        egui::MouseWheelUnit::Line => dy,
                        egui::MouseWheelUnit::Point => dy / WHEEL_POINTS_PER_STEP,
                        egui::MouseWheelUnit::Page => dy * WHEEL_LINES_PER_PAGE,
                    })
                }
                _ => None,
            })
            .sum()
    });

    ui.input_mut(|i| {
        i.smooth_scroll_delta.y = 0.0;
    });

    if delta_notches == 0.0 {
        return 0;
    }

    let prev = ui.data(|d| d.get_temp::<f64>(accum_id)).unwrap_or(0.0);
    let base = if prev != 0.0 && prev.is_sign_positive() != delta_notches.is_sign_positive() {
        0.0
    } else {
        prev
    };
    let total = base + delta_notches;
    let steps = if total > 0.0 {
        (total + 1e-9).floor() as i32
    } else {
        (total - 1e-9).ceil() as i32
    };
    let rem = if steps != 0 && (total - steps as f64).abs() < 1e-9 {
        0.0
    } else {
        total - steps as f64
    };
    ui.data_mut(|d| d.insert_temp(accum_id, rem));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::editor::FindMatch;
    use crate::document::Document;
    use egui::{Pos2, RawInput, Rect};
    use wooly_ui::chrome::{
        OPTIONS_BAR_HEIGHT, STATUS_HUD_HEIGHT, TOP_BAR_HEIGHT, WORKSPACE_TOOLBAR_HEIGHT,
    };

    fn run_frame(ctx: &egui::Context, width: f32, height: f32, f: impl FnMut(&mut egui::Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, f);
        out.textures_delta.clear();
    }

    #[test]
    fn all_top_bar_surfaces_render_cleanly_in_dark_and_light() {
        let ctx = egui::Context::default();
        let mut state = AppState::new();
        state.add_tab(Document::new_blank());
        state.find.open = true;
        state.find.show_replace = true;
        state.find.query = "Wooly".to_owned();
        state.find.matches = vec![
            FindMatch {
                block: 0,
                start_char: 0,
                end_char: 5,
            },
            FindMatch {
                block: 1,
                start_char: 2,
                end_char: 7,
            },
        ];
        state.find.current_match = 1;

        let mut atlas = IconAtlas::new();
        for theme in [ThemeColors::dark(), ThemeColors::light()] {
            let mut actions = Vec::new();
            run_frame(&ctx, 1280.0, 260.0, |ui| {
                ui.vertical(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(1260.0, TOP_BAR_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| show_tab_strip(ui, &state, &mut atlas, &theme, &mut actions),
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(1260.0, WORKSPACE_TOOLBAR_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| show_primary_toolbar(ui, &state, &mut atlas, &theme, &mut actions),
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(1260.0, OPTIONS_BAR_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| show_secondary_toolbar(ui, &state, &mut atlas, &theme, &mut actions),
                    );
                    show_find_bar(ui, &mut state, &mut atlas, &theme, &mut actions);
                    ui.allocate_ui_with_layout(
                        egui::vec2(1260.0, STATUS_HUD_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| show_status_hud(ui, &state, &theme, (3, 14), 1, 2),
                    );
                });
            });
            assert!(actions.is_empty());
        }
    }

    #[test]
    fn status_hud_supports_pageless_and_word_goal() {
        let ctx = egui::Context::default();
        let mut state = AppState::new();
        state.active_tab_mut().doc.page_setup.view_mode = ViewMode::Pageless;
        state.active_tab_mut().doc.word_goal = 500;
        let theme = ThemeColors::dark();
        run_frame(&ctx, 900.0, 30.0, |ui| {
            show_status_hud(ui, &state, &theme, (1, 1), 1, 1);
        });
    }

    #[test]
    fn format_helpers_produce_crisp_labels() {
        assert_eq!(format_line_spacing(1.0), "1.0");
        assert_eq!(format_line_spacing(1.15), "1.15");
        assert_eq!(format_line_spacing(1.35), "1.35");
        assert_eq!(format_line_spacing(1.5), "1.5");
        assert_eq!(format_line_spacing(2.0), "2.0");
        assert_eq!(format_pt_size(20.0), "20pt");
        assert_eq!(format_pt_size(11.5), "11.5pt");
    }

    #[test]
    fn app_menu_structure_consolidates_items_and_keeps_submenus_compact() {
        use crate::assets_embed::install_fonts;
        use crate::ui::apply_theme;
        use egui_kittest::kittest::{NodeT, Queryable};
        use egui_kittest::Harness;

        struct MenuTestState {
            state: AppState,
            atlas: IconAtlas,
            actions: Vec<TopBarAction>,
        }

        let mut app_state = AppState::new_with_doc(Document::new_blank());
        app_state.settings.color_theme = crate::settings::ColorTheme::Dark;

        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 600.0))
            .with_accessibility_check(false)
            .with_max_steps(8)
            .with_context_setup(|ctx| {
                install_fonts(ctx);
                apply_theme(ctx, &ThemeColors::DARK);
            })
            .build_ui_state(
                |ui, st| {
                    egui::Panel::top("test_menu_tab_strip")
                        .exact_size(TOP_BAR_HEIGHT)
                        .frame(widgets::panel_frame(
                            &ThemeColors::DARK,
                            egui::Margin::symmetric(8, 5),
                        ))
                        .show(ui, |ui| {
                            show_tab_strip(
                                ui,
                                &st.state,
                                &mut st.atlas,
                                &ThemeColors::DARK,
                                &mut st.actions,
                            );
                        });
                },
                MenuTestState {
                    state: app_state,
                    atlas: IconAtlas::new(),
                    actions: Vec::new(),
                },
            );
        harness.step();

        // Open hamburger menu
        harness.get_by_label("Menu").click();
        harness.run_steps(3);

        // Top-level structure: File, Edit, Insert, Format, View + bottom section; NO Tools / Settings submenu
        assert!(harness.query_by_label("File").is_some());
        assert!(harness.query_by_label("Edit").is_some());
        assert!(harness.query_by_label("Insert").is_some());
        assert!(harness.query_by_label("Format").is_some());
        assert!(harness.query_by_label("View").is_some());
        assert!(
            harness.query_by_label("Tools").is_none(),
            "single-item Tools top-level submenu must be removed"
        );
        assert!(
            harness.query_by_label("Settings").is_none(),
            "nested Settings submenu must be replaced by direct Settings… row"
        );
        assert!(harness.query_by_label_contains("Settings…").is_some());
        assert!(harness.query_by_label("Keyboard Shortcuts…").is_some());
        assert!(harness.query_by_label("About Wooly Docs…").is_some());

        // File -> New from Template consolidates templates + Browse Templates…
        harness.get_by_label("File").hover();
        harness.run_steps(3);
        assert!(harness.query_by_label("New from Template").is_some());
        assert!(harness.query_by_label("Templates").is_none());
        assert!(harness.query_by_label_contains("New from Template…").is_none());

        harness.get_by_label("New from Template").hover();
        harness.run_steps(3);
        for tmpl in DocTemplate::ALL {
            assert!(
                harness.query_by_label(tmpl.label()).is_some(),
                "missing template {} in New from Template submenu",
                tmpl.label()
            );
        }
        assert!(harness.query_by_label_contains("Browse Templates…").is_some());

        // Format -> compact 8 rows, Format -> Text submenu stays < 260px wide
        harness.get_by_label("Format").hover();
        harness.run_steps(3);
        assert!(harness.query_by_label("Text").is_some());
        assert!(harness.query_by_label("Paragraph Style").is_some());
        assert!(harness.query_by_label("Align").is_some());
        assert!(harness.query_by_label("Lists").is_some());
        assert!(harness.query_by_label("Line Spacing").is_some());
        assert!(harness.query_by_label_contains("Indent").is_some());
        assert!(harness.query_by_label_contains("Outdent").is_some());
        assert!(harness.query_by_label_contains("Clear Formatting").is_some());
        assert!(harness.query_by_label("Style").is_none());

        harness.get_by_label("Text").hover();
        harness.run_steps(3);
        for label in [
            "Bold",
            "Italic",
            "Underline",
            "Strikethrough",
            "Inline Code",
            "Superscript",
            "Subscript",
        ] {
            let node = harness.get_by_label_contains(label);
            let w = node.rect().width();
            assert!(
                w < 260.0,
                "Format -> Text item {label:?} must stay compact (<260px on 900x600), got {w}px"
            );
        }

        // View -> compact (<260px), absorbs Word Count…, shortens Zen Mode, groups Page Layout
        harness.get_by_label("View").hover();
        harness.run_steps(3);
        assert!(harness.query_by_label("Paper Appearance").is_none());
        assert!(harness.query_by_label_contains("Zen Mode (Hide Sidebars)").is_none());
        for label in [
            "Zoom In",
            "Zoom Out",
            "Zoom 100%",
            "Fit to Width",
            "Page Layout",
            "Ruler",
            "Formatting Marks",
            "Outline Sidebar",
            "Inspector Panel",
            "Zen Mode",
            "Focus Mode",
            "Word Count…",
        ] {
            let node = harness.get_by_label_contains(label);
            let w = node.rect().width();
            assert!(
                w < 260.0,
                "View item {label:?} must stay compact (<260px on 900x600), got {w}px"
            );
        }

        // View -> Page Layout contains Paginated, Pageless, and Paper: White / Sepia / Dark
        harness.get_by_label("Page Layout").hover();
        harness.run_steps(3);
        for label in [
            "Paginated",
            "Pageless",
            "Paper: White",
            "Paper: Sepia",
            "Paper: Dark",
        ] {
            let node = harness.get_by_label(label);
            assert_eq!(node.accesskit_node().role(), egui::accesskit::Role::MenuItemCheckBox);
            assert!(
                node.rect().width() < 260.0,
                "Page Layout item {label:?} must stay compact"
            );
        }

        // Clicking Settings… emits TopBarAction::ShowSettingsDialog
        harness.get_by_label_contains("Settings…").click();
        harness.run_steps(2);
        assert!(harness
            .state()
            .actions
            .contains(&TopBarAction::ShowSettingsDialog));
    }
}
