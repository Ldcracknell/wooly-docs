//! Right inspector panel: contextual Style (Text Style, Typography, Paragraph, Table, Image) and Page setup.

use super::theme::ThemeColors;
use super::widgets;
use crate::assets_embed::{IconAtlas, UiIcon, BUILTIN_DOC_FONTS};
use crate::document::editor::{self, FormatOp};
use crate::document::history::EditCoalesceKind;
use crate::document::{
    Block, BlockStyle, ListKind, PageOrientation, PageSize, PaperTheme, Rgba, TextAlign, ViewMode,
};
use crate::state::AppState;
use egui::{Align, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, Ui, Vec2};

/// Persistent UI state for the right Style / Page inspector sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectorPanelState {
    /// `0 = Style`, `1 = Page`.
    pub active_tab: usize,
}

/// Actions emitted by the right inspector panel.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorAction {
    None,
    SetBlockStyle(BlockStyle),
    ApplyFormat(FormatOp),
    SetAlignment(TextAlign),
    ToggleList(ListKind),
    AdjustIndent(i8),
    SetLineSpacing(f32),
    SetParagraphSpacing { before: f32, after: f32 },
    PageSetupChanged,
    TableAddRow,
    TableRemoveRow,
    TableAddCol,
    TableRemoveCol,
    TableToggleHeader,
    DeleteBlock(usize),
    ImageWidthChanged { block_idx: usize, width: f32 },
    ImageAlignChanged { block_idx: usize, align: TextAlign },
    ImageCaptionChanged { block_idx: usize, caption: String },
}

const STYLE_PILLS: [BlockStyle; 9] = [
    BlockStyle::Normal,
    BlockStyle::Title,
    BlockStyle::Subtitle,
    BlockStyle::Heading1,
    BlockStyle::Heading2,
    BlockStyle::Heading3,
    BlockStyle::Quote,
    BlockStyle::CodeBlock,
    BlockStyle::Callout,
];

const TEXT_SWATCHES: [(Rgba, &str); 8] = [
    ([0x18, 0x18, 0x1b, 0xff], "Ink Black"),
    ([0x52, 0x52, 0x5b, 0xff], "Slate Gray"),
    ([0xdc, 0x26, 0x26, 0xff], "Crimson"),
    ([0xea, 0x58, 0x0c, 0xff], "Orange"),
    ([0xca, 0x8a, 0x04, 0xff], "Amber"),
    ([0x16, 0xa3, 0x4a, 0xff], "Emerald"),
    ([0x25, 0x63, 0xeb, 0xff], "Royal Blue"),
    ([0x7c, 0x3a, 0xed, 0xff], "Violet"),
];

const HIGHLIGHT_SWATCHES: [(Rgba, &str); 8] = [
    ([0xfe, 0xf0, 0x8a, 0xff], "Yellow"),
    ([0xbb, 0xf7, 0xd0, 0xff], "Mint"),
    ([0xbf, 0xdb, 0xfe, 0xff], "Sky"),
    ([0xe9, 0xd5, 0xff, 0xff], "Lavender"),
    ([0xfb, 0xcf, 0xe8, 0xff], "Rose"),
    ([0xfe, 0xd7, 0xaa, 0xff], "Peach"),
    ([0xa5, 0xf3, 0xfc, 0xff], "Cyan"),
    ([0xe4, 0xe4, 0xe7, 0xff], "Stone"),
];

/// Render the right Inspector panel (`Style` | `Page`).
pub fn show_inspector_panel(
    ui: &mut Ui,
    panel: &mut InspectorPanelState,
    state: &mut AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
) -> InspectorAction {
    panel.active_tab = panel.active_tab.min(1);

    ui.add_space(2.0);
    widgets::segmented_control_full_width(ui, theme, &["Style", "Page"], &mut panel.active_tab);
    ui.add_space(8.0);

    match panel.active_tab {
        0 => show_style_tab(ui, state, atlas, theme),
        _ => show_page_tab(ui, state, theme),
    }
}

fn show_style_tab(
    ui: &mut Ui,
    state: &mut AppState,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
) -> InspectorAction {
    let tab = state.active_tab();
    let caret_block = tab.selection.focus.block;
    let eff_fmt = editor::effective_format(&tab.doc, &tab.selection, &tab.typing_format);

    let para_snapshot = tab
        .doc
        .blocks
        .get(caret_block)
        .and_then(|b| b.as_paragraph())
        .cloned();
    let default_font = tab.doc.page_setup.default_font.clone();
    let default_body_size = tab.doc.page_setup.default_font_size;

    let active_table = tab
        .table_focus
        .map(|tf| tf.block_idx)
        .or_else(|| {
            matches!(tab.doc.blocks.get(caret_block), Some(Block::Table(_)))
                .then_some(caret_block)
        })
        .and_then(|idx| match tab.doc.blocks.get(idx) {
            Some(Block::Table(t)) => Some((idx, t.num_rows(), t.num_cols(), t.header_row)),
            _ => None,
        });

    let active_image = tab
        .selected_image_block
        .or_else(|| {
            matches!(tab.doc.blocks.get(caret_block), Some(Block::Image(_)))
                .then_some(caret_block)
        })
        .and_then(|idx| {
            if let Some(Block::Image(img)) = tab.doc.blocks.get(idx) {
                let dims = tab
                    .doc
                    .images
                    .get(&img.image_id)
                    .map(|a| (a.width, a.height));
                Some((
                    idx,
                    img.width_fraction,
                    img.align,
                    img.caption.clone(),
                    dims,
                ))
            } else {
                None
            }
        });

    let cur_style = para_snapshot
        .as_ref()
        .map(|p| p.style)
        .unwrap_or(BlockStyle::Normal);
    let cur_align = para_snapshot
        .as_ref()
        .map(|p| p.align)
        .unwrap_or(TextAlign::Left);
    let cur_list = para_snapshot
        .as_ref()
        .map(|p| p.list)
        .unwrap_or(ListKind::None);
    let cur_indent = para_snapshot.as_ref().map(|p| p.indent).unwrap_or(0);
    let cur_line_spacing = para_snapshot.as_ref().map(|p| p.line_spacing).unwrap_or(1.35);
    let cur_space_before = para_snapshot.as_ref().map(|p| p.space_before).unwrap_or(0.0);
    let cur_space_after = para_snapshot.as_ref().map(|p| p.space_after).unwrap_or(6.0);

    let effective_font = eff_fmt
        .font_family
        .clone()
        .unwrap_or_else(|| default_font.clone());
    let effective_size = eff_fmt.font_size.unwrap_or_else(|| {
        if cur_style == BlockStyle::Normal {
            default_body_size
        } else {
            cur_style.default_font_size()
        }
    });

    let mut action = InspectorAction::None;

    egui::ScrollArea::vertical()
        .id_salt("inspector_style_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            // Contextual IMAGE card at the top when an image is selected
            if let Some((img_idx, width_frac, align, caption, dims)) = active_image {
                let img_action =
                    show_image_card(ui, atlas, theme, img_idx, width_frac, align, caption, dims);
                if img_action != InspectorAction::None {
                    action = img_action;
                }
            }

            // Contextual TABLE card when focused in or on a table
            if let Some((tbl_idx, num_rows, num_cols, header_row)) = active_table {
                let tbl_action =
                    show_table_card(ui, atlas, theme, tbl_idx, num_rows, num_cols, header_row);
                if tbl_action != InspectorAction::None {
                    action = tbl_action;
                }
            }

            // 1. TEXT STYLE card (2-column compact grid of style pills)
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "TEXT STYLE");
                    ui.add_space(6.0);

                    let gap = 4.0;
                    let avail = ui.available_width();
                    let col_w = ((avail - gap) * 0.5).floor().max(48.0);

                    for pair in STYLE_PILLS.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            if pair.len() == 1 {
                                let style = pair[0];
                                if style_pill(
                                    ui,
                                    theme,
                                    style.short_label(),
                                    cur_style == style,
                                    avail,
                                ) {
                                    action = InspectorAction::SetBlockStyle(style);
                                }
                            } else {
                                for &style in pair {
                                    if style_pill(
                                        ui,
                                        theme,
                                        style.short_label(),
                                        cur_style == style,
                                        col_w,
                                    ) {
                                        action = InspectorAction::SetBlockStyle(style);
                                    }
                                }
                            }
                        });
                    }
                });

            // 2. TYPOGRAPHY card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "TYPOGRAPHY");
                    ui.add_space(6.0);

                    // Font family ComboBox
                    let combo_w = ui.available_width();
                    egui::ComboBox::from_id_salt("inspector_font_family")
                        .width(combo_w)
                        .selected_text(&effective_font)
                        .show_ui(ui, |ui| {
                            for &font in BUILTIN_DOC_FONTS {
                                if ui
                                    .selectable_label(effective_font == font, font)
                                    .clicked()
                                {
                                    action = InspectorAction::ApplyFormat(
                                        FormatOp::SetFontFamily(Some(font.to_string())),
                                    );
                                }
                            }
                        });

                    ui.add_space(6.0);

                    // Size slider (8..48) + DragValue (6..96)
                    let mut slider_sz = effective_size.round().clamp(8.0, 48.0) as i32;
                    let mut drag_sz = effective_size;
                    ui.horizontal(|ui| {
                        let slider_w = (ui.available_width() - 62.0).max(52.0);
                        if widgets::slider(ui, theme, &mut slider_sz, 8, 48, slider_w)
                            .changed()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::SetFontSize(Some(
                                slider_sz as f32,
                            )));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let drag = egui::DragValue::new(&mut drag_sz)
                                .range(6.0..=96.0)
                                .speed(0.5)
                                .suffix(" pt");
                            if ui.add(drag).changed() {
                                action = InspectorAction::ApplyFormat(FormatOp::SetFontSize(Some(
                                    drag_sz,
                                )));
                            }
                        });
                    });

                    ui.add_space(6.0);

                    // B / I / U / S / </> compact toggle row (+ Clear Formatting)
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if widgets::icon_button_compact(
                            ui,
                            atlas,
                            theme,
                            UiIcon::Bold,
                            eff_fmt.bold,
                            "Bold (Ctrl+B)",
                        )
                        .clicked()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::ToggleBold);
                        }
                        if widgets::icon_button_compact(
                            ui,
                            atlas,
                            theme,
                            UiIcon::Italic,
                            eff_fmt.italic,
                            "Italic (Ctrl+I)",
                        )
                        .clicked()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::ToggleItalic);
                        }
                        if widgets::icon_button_compact(
                            ui,
                            atlas,
                            theme,
                            UiIcon::Underline,
                            eff_fmt.underline,
                            "Underline (Ctrl+U)",
                        )
                        .clicked()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::ToggleUnderline);
                        }
                        if widgets::icon_button_compact(
                            ui,
                            atlas,
                            theme,
                            UiIcon::Strikethrough,
                            eff_fmt.strikethrough,
                            "Strikethrough (Ctrl+Shift+X)",
                        )
                        .clicked()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::ToggleStrikethrough);
                        }
                        if widgets::icon_button_compact(
                            ui,
                            atlas,
                            theme,
                            UiIcon::Code,
                            eff_fmt.code,
                            "Inline Code (Ctrl+`)",
                        )
                        .clicked()
                        {
                            action = InspectorAction::ApplyFormat(FormatOp::ToggleCode);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                                action = InspectorAction::ApplyFormat(FormatOp::ClearFormatting);
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // Text color inline swatch row + Reset
                    if let Some(picked) = inline_swatch_strip(
                        ui,
                        theme,
                        "Text Color",
                        eff_fmt.color,
                        &TEXT_SWATCHES,
                        "Reset",
                    ) {
                        action = InspectorAction::ApplyFormat(FormatOp::SetColor(picked));
                    }

                    ui.add_space(6.0);

                    // Highlight color inline swatch row + Reset
                    if let Some(picked) = inline_swatch_strip(
                        ui,
                        theme,
                        "Highlight",
                        eff_fmt.highlight,
                        &HIGHLIGHT_SWATCHES,
                        "Reset",
                    ) {
                        action = InspectorAction::ApplyFormat(FormatOp::SetHighlight(picked));
                    }
                });

            // 3. PARAGRAPH card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "PARAGRAPH");
                    ui.add_space(6.0);

                    // Alignment segmented control (L / C / R / J)
                    let mut align_idx = match cur_align {
                        TextAlign::Left => 0,
                        TextAlign::Center => 1,
                        TextAlign::Right => 2,
                        TextAlign::Justify => 3,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["L", "C", "R", "J"],
                        &mut align_idx,
                    )
                    .changed()
                    {
                        let next_align = match align_idx {
                            0 => TextAlign::Left,
                            1 => TextAlign::Center,
                            2 => TextAlign::Right,
                            _ => TextAlign::Justify,
                        };
                        action = InspectorAction::SetAlignment(next_align);
                    }

                    ui.add_space(8.0);

                    // Line spacing slider (1.0 .. 2.5)
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Line Spacing")
                                .size(11.5)
                                .color(theme.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{cur_line_spacing:.2}×"))
                                    .size(11.5)
                                    .monospace()
                                    .color(theme.text_primary),
                            );
                        });
                    });
                    let mut ls_steps = ((cur_line_spacing * 20.0).round() as i32).clamp(20, 50);
                    let slider_w = ui.available_width();
                    if widgets::slider(ui, theme, &mut ls_steps, 20, 50, slider_w)
                        .changed()
                    {
                        action = InspectorAction::SetLineSpacing(ls_steps as f32 / 20.0);
                    }

                    ui.add_space(6.0);

                    // Space Before / After DragValues
                    let mut before = cur_space_before;
                    let mut after = cur_space_after;
                    let mut spacing_changed = false;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Before")
                                .size(11.5)
                                .color(theme.text_secondary),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut before)
                                    .range(0.0..=72.0)
                                    .speed(0.5)
                                    .suffix(" pt"),
                            )
                            .changed()
                        {
                            spacing_changed = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut after)
                                        .range(0.0..=72.0)
                                        .speed(0.5)
                                        .suffix(" pt"),
                                )
                                .changed()
                            {
                                spacing_changed = true;
                            }
                            ui.label(
                                RichText::new("After")
                                    .size(11.5)
                                    .color(theme.text_secondary),
                            );
                        });
                    });
                    if spacing_changed {
                        action = InspectorAction::SetParagraphSpacing { before, after };
                    }

                    ui.add_space(6.0);

                    // Indent - / +
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Indent")
                                .size(11.5)
                                .color(theme.text_secondary),
                        );
                        ui.label(
                            RichText::new(format!("L{cur_indent}"))
                                .size(11.0)
                                .monospace()
                                .color(theme.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.add_enabled_ui(cur_indent < 6, |ui| {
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
                                    action = InspectorAction::AdjustIndent(1);
                                }
                            });
                            ui.add_enabled_ui(cur_indent > 0, |ui| {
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
                                    action = InspectorAction::AdjustIndent(-1);
                                }
                            });
                        });
                    });

                    ui.add_space(6.0);

                    // List segmented control (None / • / 1. / ✓)
                    let mut list_idx = match cur_list {
                        ListKind::None => 0,
                        ListKind::Bullet => 1,
                        ListKind::Numbered => 2,
                        ListKind::Checklist { .. } => 3,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["None", "•", "1.", "✓"],
                        &mut list_idx,
                    )
                    .changed()
                    {
                        let next_list = match list_idx {
                            1 => ListKind::Bullet,
                            2 => ListKind::Numbered,
                            3 => ListKind::Checklist { checked: false },
                            _ => ListKind::None,
                        };
                        action = InspectorAction::ToggleList(next_list);
                    }
                });
        });

    action
}

fn show_table_card(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    block_idx: usize,
    num_rows: usize,
    num_cols: usize,
    header_row: bool,
) -> InspectorAction {
    let mut action = InspectorAction::None;

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "TABLE");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{num_rows} × {num_cols}"))
                            .size(11.0)
                            .monospace()
                            .color(theme.text_muted),
                    );
                });
            });
            ui.add_space(6.0);

            let gap = 4.0;
            let avail = ui.available_width();
            let half = ((avail - gap) * 0.5).floor().max(48.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if small_outlined_button(ui, theme, "+ Row", half, true) {
                    action = InspectorAction::TableAddRow;
                }
                if small_outlined_button(ui, theme, "- Row", half, num_rows > 1) {
                    action = InspectorAction::TableRemoveRow;
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if small_outlined_button(ui, theme, "+ Col", half, true) {
                    action = InspectorAction::TableAddCol;
                }
                if small_outlined_button(ui, theme, "- Col", half, num_cols > 1) {
                    action = InspectorAction::TableRemoveCol;
                }
            });

            ui.add_space(4.0);
            let mut hdr = header_row;
            if ui.checkbox(&mut hdr, "Header Row").changed() {
                action = InspectorAction::TableToggleHeader;
            }

            ui.add_space(4.0);
            if danger_row_button(ui, atlas, theme, "Delete Table") {
                action = InspectorAction::DeleteBlock(block_idx);
            }
        });

    action
}

#[allow(clippy::too_many_arguments)]
fn show_image_card(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    block_idx: usize,
    width_fraction: f32,
    align: TextAlign,
    mut caption: String,
    dims: Option<(u32, u32)>,
) -> InspectorAction {
    let mut action = InspectorAction::None;

    widgets::hairline_frame(theme)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "IMAGE");
                if let Some((w, h)) = dims {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{w}×{h}"))
                                .size(11.0)
                                .monospace()
                                .color(theme.text_muted),
                        );
                    });
                }
            });
            ui.add_space(6.0);

            // Width % slider (15..=100)
            let mut pct = ((width_fraction * 100.0).round() as i32).clamp(15, 100);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Width")
                        .size(11.5)
                        .color(theme.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{pct}%"))
                            .size(11.5)
                            .monospace()
                            .color(theme.text_primary),
                    );
                });
            });
            let slider_w = ui.available_width();
            if widgets::slider(ui, theme, &mut pct, 15, 100, slider_w).changed() {
                action = InspectorAction::ImageWidthChanged {
                    block_idx,
                    width: pct as f32 / 100.0,
                };
            }

            ui.add_space(6.0);

            // Alignment segmented control
            let mut align_idx = match align {
                TextAlign::Left => 0,
                TextAlign::Center => 1,
                TextAlign::Right => 2,
                TextAlign::Justify => 1,
            };
            if widgets::segmented_control_full_width(
                ui,
                theme,
                &["Left", "Center", "Right"],
                &mut align_idx,
            )
            .changed()
            {
                let next = match align_idx {
                    0 => TextAlign::Left,
                    2 => TextAlign::Right,
                    _ => TextAlign::Center,
                };
                action = InspectorAction::ImageAlignChanged {
                    block_idx,
                    align: next,
                };
            }

            ui.add_space(6.0);

            // Caption single-line edit
            ui.label(
                RichText::new("Caption")
                    .size(11.5)
                    .color(theme.text_secondary),
            );
            let resp = ui.add(
                egui::TextEdit::singleline(&mut caption)
                    .desired_width(f32::INFINITY)
                    .hint_text("Add caption…"),
            );
            if resp.changed() {
                action = InspectorAction::ImageCaptionChanged { block_idx, caption };
            }

            ui.add_space(6.0);
            if danger_row_button(ui, atlas, theme, "Delete Image") {
                action = InspectorAction::DeleteBlock(block_idx);
            }
        });

    action
}

fn show_page_tab(ui: &mut Ui, state: &mut AppState, theme: &ThemeColors) -> InspectorAction {
    let before = state.active_tab().doc.page_setup.clone();
    let mut draft = before.clone();
    let mut text_edited = false;

    egui::ScrollArea::vertical()
        .id_salt("inspector_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            // 1. LAYOUT card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "LAYOUT");
                    ui.add_space(6.0);

                    let mut vm_idx = match draft.view_mode {
                        ViewMode::Paginated => 0,
                        ViewMode::Pageless => 1,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["Paginated", "Pageless"],
                        &mut vm_idx,
                    )
                    .changed()
                    {
                        draft.view_mode = if vm_idx == 0 {
                            ViewMode::Paginated
                        } else {
                            ViewMode::Pageless
                        };
                    }

                    ui.add_space(6.0);

                    let mut orient_idx = match draft.orientation {
                        PageOrientation::Portrait => 0,
                        PageOrientation::Landscape => 1,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["Portrait", "Landscape"],
                        &mut orient_idx,
                    )
                    .changed()
                    {
                        draft.orientation = if orient_idx == 0 {
                            PageOrientation::Portrait
                        } else {
                            PageOrientation::Landscape
                        };
                    }

                    ui.add_space(6.0);

                    ui.label(
                        RichText::new("Paper Size")
                            .size(11.5)
                            .color(theme.text_secondary),
                    );
                    let combo_w = ui.available_width();
                    egui::ComboBox::from_id_salt("inspector_paper_size")
                        .width(combo_w)
                        .selected_text(draft.size.short_label())
                        .show_ui(ui, |ui| {
                            for size in PageSize::ALL {
                                ui.selectable_value(&mut draft.size, size, size.label());
                            }
                        });

                    if draft.view_mode == ViewMode::Pageless {
                        ui.add_space(6.0);
                        let mut width_pt = draft.pageless_width.round().clamp(440.0, 1000.0) as i32;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Reading Width")
                                    .size(11.5)
                                    .color(theme.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{width_pt} pt"))
                                        .size(11.5)
                                        .monospace()
                                        .color(theme.text_primary),
                                );
                            });
                        });
                        let slider_w = ui.available_width();
                        if widgets::slider(ui, theme, &mut width_pt, 440, 1000, slider_w)
                            .changed()
                        {
                            draft.pageless_width = width_pt as f32;
                        }
                    }
                });

            // 2. PAPER card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "PAPER");
                    ui.add_space(6.0);

                    let mut paper_idx = match draft.paper_theme {
                        PaperTheme::White => 0,
                        PaperTheme::Sepia => 1,
                        PaperTheme::Dark => 2,
                    };
                    if widgets::segmented_control_full_width(
                        ui,
                        theme,
                        &["White", "Sepia", "Dark"],
                        &mut paper_idx,
                    )
                    .changed()
                    {
                        draft.paper_theme = match paper_idx {
                            0 => PaperTheme::White,
                            1 => PaperTheme::Sepia,
                            _ => PaperTheme::Dark,
                        };
                    }
                });

            // 3. MARGINS card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "MARGINS");
                    ui.add_space(6.0);

                    let is_normal = (draft.margin_top - 72.0).abs() < 0.5
                        && (draft.margin_bottom - 72.0).abs() < 0.5
                        && (draft.margin_left - 72.0).abs() < 0.5
                        && (draft.margin_right - 72.0).abs() < 0.5;
                    let is_narrow = (draft.margin_top - 36.0).abs() < 0.5
                        && (draft.margin_bottom - 36.0).abs() < 0.5
                        && (draft.margin_left - 36.0).abs() < 0.5
                        && (draft.margin_right - 36.0).abs() < 0.5;
                    let is_wide = (draft.margin_top - 108.0).abs() < 0.5
                        && (draft.margin_bottom - 108.0).abs() < 0.5
                        && (draft.margin_left - 108.0).abs() < 0.5
                        && (draft.margin_right - 108.0).abs() < 0.5;
                    let gap = 4.0;
                    let preset_w = ((ui.available_width() - gap * 2.0) / 3.0).floor().max(40.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if style_pill(ui, theme, "Normal", is_normal, preset_w) {
                            draft.margin_top = 72.0;
                            draft.margin_bottom = 72.0;
                            draft.margin_left = 72.0;
                            draft.margin_right = 72.0;
                        }
                        if style_pill(ui, theme, "Narrow", is_narrow, preset_w) {
                            draft.margin_top = 36.0;
                            draft.margin_bottom = 36.0;
                            draft.margin_left = 36.0;
                            draft.margin_right = 36.0;
                        }
                        if style_pill(ui, theme, "Wide", is_wide, preset_w) {
                            draft.margin_top = 108.0;
                            draft.margin_bottom = 108.0;
                            draft.margin_left = 108.0;
                            draft.margin_right = 108.0;
                        }
                    });

                    ui.add_space(6.0);

                    let mut top_in = draft.margin_top / 72.0;
                    let mut bottom_in = draft.margin_bottom / 72.0;
                    let mut left_in = draft.margin_left / 72.0;
                    let mut right_in = draft.margin_right / 72.0;

                    egui::Grid::new("inspector_margins_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            margin_drag_cell(ui, theme, "Top", &mut top_in);
                            margin_drag_cell(ui, theme, "Bottom", &mut bottom_in);
                            ui.end_row();
                            margin_drag_cell(ui, theme, "Left", &mut left_in);
                            margin_drag_cell(ui, theme, "Right", &mut right_in);
                            ui.end_row();
                        });

                    draft.margin_top = (top_in.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_bottom =
                        (bottom_in.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_left = (left_in.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                    draft.margin_right =
                        (right_in.clamp(0.25, 2.5) * 72.0 * 100.0).round() / 100.0;
                });

            // 4. HEADERS & FOOTERS card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "HEADERS & FOOTERS");
                    ui.add_space(6.0);

                    ui.checkbox(&mut draft.show_header, "Header");
                    if draft.show_header
                        && ui
                            .add(
                                egui::TextEdit::singleline(&mut draft.header_text)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Header text…"),
                            )
                            .changed()
                    {
                        text_edited = true;
                    }

                    ui.add_space(2.0);
                    ui.checkbox(&mut draft.show_footer, "Footer");
                    if draft.show_footer
                        && ui
                            .add(
                                egui::TextEdit::singleline(&mut draft.footer_text)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Footer text…"),
                            )
                            .changed()
                    {
                        text_edited = true;
                    }

                    ui.add_space(2.0);
                    ui.checkbox(&mut draft.show_page_numbers, "Show page numbers");
                });

            // 5. DOCUMENT DEFAULTS card
            widgets::hairline_frame(theme)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "DOCUMENT DEFAULTS");
                    ui.add_space(6.0);

                    let combo_w = ui.available_width();
                    egui::ComboBox::from_id_salt("inspector_default_font")
                        .width(combo_w)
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

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Body Size")
                                .size(11.5)
                                .color(theme.text_secondary),
                        );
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

    // Apply page setup changes with undo snapshot (coalescing continuous drags on a single control)
    let drag_key = egui::Id::unique("inspector_page_setup_drag_id");
    let prev_drag_id: Option<egui::Id> = ui.ctx().data(|d| d.get_temp(drag_key));
    let cur_drag_id = ui.ctx().dragged_id();

    let mut action = InspectorAction::None;
    if draft != before {
        let same_active_drag = cur_drag_id.is_some() && cur_drag_id == prev_drag_id;
        let tab = state.active_tab_mut();
        if !same_active_drag {
            let sel = tab.selection;
            let coalesce = if text_edited {
                EditCoalesceKind::InsertText
            } else {
                EditCoalesceKind::None
            };
            tab.history.record_before(&tab.doc, sel, coalesce);
        }
        tab.doc.page_setup = draft;
        action = InspectorAction::PageSetupChanged;
    }

    ui.ctx().data_mut(|d| {
        if let Some(id) = cur_drag_id {
            d.insert_temp(drag_key, id);
        } else {
            d.remove::<egui::Id>(drag_key);
        }
    });

    action
}

fn margin_drag_cell(ui: &mut Ui, theme: &ThemeColors, label: &str, value_in: &mut f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.0).color(theme.text_secondary));
        ui.add(
            egui::DragValue::new(value_in)
                .range(0.25..=2.5)
                .speed(0.05)
                .fixed_decimals(2)
                .suffix("\""),
        );
    });
}

fn style_pill(ui: &mut Ui, theme: &ThemeColors, label: &str, active: bool, width: f32) -> bool {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width.max(32.0), 24.0), Sense::click());
    let fill = if active {
        theme.bg_active
    } else if enabled && response.hovered() {
        theme.bg_hover
    } else {
        theme.bg_elevated
    };
    let stroke = if active || (enabled && response.hovered()) {
        theme.border_strong
    } else {
        theme.border_subtle
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), fill);
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5, theme.focus_ring),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
    }
    let text_color = if active || (enabled && response.hovered()) {
        theme.text_primary
    } else {
        theme.text_secondary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), text_color);
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        text_color,
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    enabled && response.clicked()
}

fn small_outlined_button(
    ui: &mut Ui,
    theme: &ThemeColors,
    label: &str,
    width: f32,
    enabled: bool,
) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let is_enabled = ui.is_enabled();
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width.max(36.0), 24.0), Sense::click());
        let fill = if !is_enabled {
            theme.bg_elevated
        } else if response.is_pointer_button_down_on() {
            theme.bg_active
        } else if response.hovered() {
            theme.bg_hover
        } else {
            theme.bg_elevated
        };
        let border = if is_enabled && response.hovered() {
            theme.border_strong
        } else {
            theme.border_subtle
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), fill);
        if is_enabled && response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(5),
                Stroke::new(1.5, theme.focus_ring),
                egui::StrokeKind::Inside,
            );
        } else {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(5),
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );
        }
        let text_color = if !is_enabled {
            theme.text_muted
        } else if response.hovered() {
            theme.text_primary
        } else {
            theme.text_secondary
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), text_color);
        ui.painter()
            .galley(rect.center() - galley.size() * 0.5, galley, text_color);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, is_enabled, label));
        is_enabled && response.clicked()
    })
    .inner
}

fn danger_row_button(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    label: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let w = ui.available_width().max(60.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, 25.0), Sense::click());
    let fill = if !enabled {
        theme.bg_elevated
    } else if response.is_pointer_button_down_on() {
        theme.bg_active
    } else if response.hovered() {
        theme.bg_hover
    } else {
        theme.bg_elevated
    };
    let border = if enabled && response.hovered() {
        theme.danger
    } else {
        theme.border_subtle
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), fill);
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5, theme.focus_ring),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
    }

    let fg = if !enabled {
        theme.text_muted
    } else if response.hovered() {
        theme.danger
    } else {
        theme.text_secondary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), fg);
    let icon_px = 13.0;
    let total_w = icon_px + 5.0 + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(start_x + icon_px * 0.5, rect.center().y),
        Vec2::splat(icon_px),
    );
    let handle = atlas.texture(ui.ctx(), UiIcon::Trash);
    ui.painter().image(
        handle.id(),
        icon_rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        fg,
    );
    ui.painter().galley(
        egui::pos2(icon_rect.right() + 5.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    enabled && response.clicked()
}

/// Compact inline swatch strip with label + Reset button.
/// Returns `Some(None)` on Reset, `Some(Some(rgba))` on swatch click, or `None` if unchanged.
fn inline_swatch_strip(
    ui: &mut Ui,
    theme: &ThemeColors,
    label: &str,
    current: Option<Rgba>,
    swatches: &[(Rgba, &str)],
    reset_label: &str,
) -> Option<Option<Rgba>> {
    let mut picked: Option<Option<Rgba>> = None;
    let enabled = ui.is_enabled();

    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(theme.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 18.0), Sense::click());
            let hovered = enabled && resp.hovered();
            if hovered || current.is_none() {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(4),
                    if hovered {
                        theme.bg_hover
                    } else {
                        theme.bg_elevated
                    },
                );
            }
            if enabled && resp.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(4),
                    Stroke::new(1.5, theme.focus_ring),
                    egui::StrokeKind::Inside,
                );
            }
            let fg = if hovered {
                theme.text_primary
            } else {
                theme.text_muted
            };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                reset_label,
                FontId::proportional(10.5),
                fg,
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, reset_label));
            if enabled && resp.clicked() {
                picked = Some(None);
            }
        });
    });

    ui.add_space(2.0);

    let count = swatches.len().max(1);
    let gap = 4.0;
    let avail = ui.available_width();
    let sw = (((avail - gap * (count as f32 - 1.0)) / count as f32).floor()).clamp(14.0, 22.0);
    let subtle_border = if theme.dark {
        Color32::from_white_alpha(28)
    } else {
        Color32::from_black_alpha(38)
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for &(rgba, name) in swatches {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(sw), Sense::click());
            let color = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
            let selected = current == Some(rgba);
            ui.painter()
                .rect_filled(rect, CornerRadius::same(4), color);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0, subtle_border),
                egui::StrokeKind::Inside,
            );
            if enabled && resp.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(4),
                    Stroke::new(1.5, theme.focus_ring),
                    egui::StrokeKind::Outside,
                );
            } else if selected {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(4),
                    Stroke::new(1.5, theme.accent),
                    egui::StrokeKind::Outside,
                );
            } else if enabled && resp.hovered() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(4),
                    Stroke::new(1.2, theme.text_primary),
                    egui::StrokeKind::Inside,
                );
            }
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, name)
            });
            if widgets::hover_tooltip(resp, name).clicked() {
                picked = Some(Some(rgba));
            }
        }
    });

    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn inspector_style_and_page_tabs_render_with_canonical_labels() {
        let ctx = egui::Context::default();
        let mut state = AppState::new_with_doc(Document::new_blank());
        let mut atlas = IconAtlas::new();
        let mut panel = InspectorPanelState { active_tab: 0 };

        for theme in [ThemeColors::dark(), ThemeColors::light()] {
            panel.active_tab = 0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let _ = show_inspector_panel(ui, &mut panel, &mut state, &mut atlas, &theme);
            });
            out.textures_delta.clear();

            panel.active_tab = 1;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let _ = show_inspector_panel(ui, &mut panel, &mut state, &mut atlas, &theme);
            });
            out.textures_delta.clear();
        }
    }
}
