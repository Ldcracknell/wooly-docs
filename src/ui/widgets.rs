//! Reusable Wooly UI widgets (re-exported from `wooly-ui`) plus local rich-text color pickers.

use super::theme::ThemeColors;
use crate::assets_embed::{IconAtlas, UiIcon};
use egui::emath::GuiRounding as _;
use egui::{Color32, CornerRadius, Response, Sense, Stroke, Ui, Vec2};

#[allow(unused_imports)]
pub use wooly_ui::widgets::{
    action_button, action_button_response, hairline_frame, hover_tooltip, hover_tooltip_lazy,
    panel_frame, section_label, segmented_control, segmented_control_full_width, slider,
    subtle_divider, tab_pill_item, text_toggle_button_compact, toolbar_action_button,
    toolbar_action_button_response, window_control_button, workspace_card_frame, ButtonKind,
    TabPill, TabPillResponse, WindowControlKind, ICON_BTN_COMPACT, WINDOW_CONTROL_H,
    WINDOW_CONTROL_SPACING, WINDOW_CONTROL_W,
};

#[allow(dead_code)]
pub fn icon_button(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
) -> Response {
    wooly_ui::widgets::icon_button(ui, atlas, theme, icon, active, tooltip)
}

/// Compact 24×24 toolbar icon button for dense formatting toolbars.
pub fn icon_button_compact(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
) -> Response {
    wooly_ui::widgets::icon_button_compact(ui, atlas, theme, icon, active, tooltip)
}

#[allow(dead_code)]
pub fn icon_button_compact_lazy(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    icon: UiIcon,
    active: bool,
    tooltip: impl FnOnce() -> String,
) -> Response {
    wooly_ui::widgets::icon_button_compact_lazy(ui, atlas, theme, icon, active, tooltip)
}

#[cfg(test)]
pub fn tab_pill(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    title: impl Into<String>,
    tooltip: &str,
    active: bool,
    modified: bool,
) -> (Response, bool) {
    wooly_ui::widgets::tab_pill(
        ui,
        atlas,
        UiIcon::File,
        UiIcon::Close,
        theme,
        title,
        tooltip,
        active,
        modified,
    )
}

#[allow(dead_code)]
pub fn tab_pill_with_tooltip(
    ui: &mut Ui,
    atlas: &mut IconAtlas,
    theme: &ThemeColors,
    title: impl Into<String>,
    tooltip: impl FnOnce() -> String,
    active: bool,
    modified: bool,
) -> (Response, bool) {
    wooly_ui::widgets::tab_pill_with_tooltip(
        ui,
        atlas,
        UiIcon::File,
        UiIcon::Close,
        theme,
        title,
        tooltip,
        active,
        modified,
    )
}

/// Crisp 24×24 compact color swatch button with label + subtle underline bar for Text Color
/// and Highlight pickers.
pub fn color_swatch_button(
    ui: &mut Ui,
    theme: &ThemeColors,
    color: Option<[u8; 4]>,
    label: &str,
    tooltip: &str,
) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON_BTN_COMPACT), Sense::click());
    let fill = if !enabled {
        Color32::TRANSPARENT
    } else if response.is_pointer_button_down_on() {
        theme.bg_active
    } else if response.hovered() {
        theme.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), fill);
    }
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5, theme.focus_ring),
            egui::StrokeKind::Inside,
        );
    } else if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, theme.border_strong),
            egui::StrokeKind::Inside,
        );
    }

    let text_color = if !enabled {
        Color32::from_rgba_unmultiplied(
            theme.text_muted.r(),
            theme.text_muted.g(),
            theme.text_muted.b(),
            155,
        )
    } else if response.hovered() || color.is_some() {
        theme.text_primary
    } else {
        theme.text_secondary
    };

    let ppp = ui.pixels_per_point();
    ui.painter().text(
        egui::pos2(rect.center().x, rect.top() + 9.5),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.5),
        text_color,
    );

    let bar_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.bottom() - 4.5),
        Vec2::new(14.0, 3.0),
    )
    .round_to_pixels(ppp);

    match color {
        Some([r, g, b, a]) => {
            let swatch = Color32::from_rgba_unmultiplied(r, g, b, a);
            ui.painter()
                .rect_filled(bar_rect, CornerRadius::same(1), swatch);
            ui.painter().rect_stroke(
                bar_rect,
                CornerRadius::same(1),
                Stroke::new(
                    0.75,
                    if theme.dark {
                        Color32::from_white_alpha(36)
                    } else {
                        Color32::from_black_alpha(48)
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
        None => {
            ui.painter()
                .rect_filled(bar_rect, CornerRadius::same(1), theme.border_strong);
        }
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    hover_tooltip(response, tooltip)
}

/// Clean 10-column color swatch grid with an optional "Default / None" action button.
///
/// Returns `Some(None)` when cleared via the none button, `Some(Some(rgba))` when a swatch is
/// clicked, or `None` when nothing was picked this frame.
pub fn color_palette_popup_grid(
    ui: &mut Ui,
    theme: &ThemeColors,
    current: Option<[u8; 4]>,
    swatches: &[([u8; 4], &str)],
    allow_none: bool,
    none_label: &str,
) -> Option<Option<[u8; 4]>> {
    const COLS: usize = 10;
    const SWATCH_SIZE: f32 = 18.0;
    const GAP: f32 = 4.0;
    let grid_w = COLS as f32 * SWATCH_SIZE + (COLS - 1) as f32 * GAP;
    let mut chosen: Option<Option<[u8; 4]>> = None;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(GAP, GAP);

        if allow_none {
            let is_none = current.is_none();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(grid_w, 24.0), Sense::click());
            let fill = if resp.is_pointer_button_down_on() {
                theme.bg_active
            } else if resp.hovered() {
                theme.bg_hover
            } else if is_none {
                theme.bg_active
            } else {
                theme.bg_elevated
            };
            let border = if is_none || resp.hovered() {
                theme.border_strong
            } else {
                theme.border_subtle
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), fill);
            if ui.is_enabled() && resp.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5, theme.focus_ring),
                    egui::StrokeKind::Inside,
                );
            } else {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0, border),
                    egui::StrokeKind::Inside,
                );
            }

            // Subtle crossed swatch chip on the left
            let chip = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 13.0, rect.center().y),
                Vec2::splat(11.0),
            );
            ui.painter().rect_stroke(
                chip,
                CornerRadius::same(2),
                Stroke::new(1.0, theme.text_muted),
                egui::StrokeKind::Inside,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(chip.left() + 2.0, chip.bottom() - 2.0),
                    egui::pos2(chip.right() - 2.0, chip.top() + 2.0),
                ],
                Stroke::new(1.0, theme.danger),
            );

            ui.painter().text(
                egui::pos2(chip.right() + 7.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                none_label,
                egui::FontId::proportional(11.5),
                if is_none || resp.hovered() {
                    theme.text_primary
                } else {
                    theme.text_secondary
                },
            );

            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), none_label)
            });
            if resp.clicked() {
                chosen = Some(None);
            }
            ui.add_space(2.0);
        }

        let subtle_border = if theme.dark {
            Color32::from_white_alpha(28)
        } else {
            Color32::from_black_alpha(38)
        };

        for row in swatches.chunks(COLS) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &(rgba, name) in row {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::splat(SWATCH_SIZE), Sense::click());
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

                    if ui.is_enabled() && resp.has_focus() {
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
                    } else if resp.hovered() {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(1.2, theme.text_primary),
                            egui::StrokeKind::Inside,
                        );
                    }

                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, name)
                    });
                    let resp = hover_tooltip(resp, name);
                    if resp.clicked() {
                        chosen = Some(Some(rgba));
                    }
                }
            });
        }
    });

    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::Shape;

    fn find_text_color(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Color32> {
        fn visit(shape: &Shape, text: &str) -> Option<Color32> {
            match shape {
                Shape::Text(text_shape) if text_shape.galley.job.text == text => {
                    text_shape.galley.job.sections.first().map(|s| s.format.color)
                }
                Shape::Vec(shapes) => shapes.iter().find_map(|s| visit(s, text)),
                _ => None,
            }
        }
        shapes.iter().find_map(|clipped| visit(&clipped.shape, text))
    }

    #[test]
    fn tab_pill_uses_secondary_color_for_inactive_title() {
        let ctx = egui::Context::default();
        let theme = ThemeColors::dark();
        let mut atlas = IconAtlas::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = tab_pill(ui, &mut atlas, &theme, "inactive-tab", "", false, false);
            let _ = tab_pill(ui, &mut atlas, &theme, "active-tab", "", true, false);
        });
        output.textures_delta.clear();
        assert_eq!(
            find_text_color(&output.shapes, "inactive-tab"),
            Some(theme.text_secondary)
        );
        assert_eq!(
            find_text_color(&output.shapes, "active-tab"),
            Some(theme.text_primary)
        );
    }

    #[test]
    fn docs_helper_widgets_render_without_panicking() {
        let ctx = egui::Context::default();
        let theme = ThemeColors::dark();
        let swatches = [
            ([0xef, 0x44, 0x44, 0xff], "Red"),
            ([0x3b, 0x82, 0xf6, 0xff], "Blue"),
        ];
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ =
                color_swatch_button(ui, &theme, Some([0xef, 0x44, 0x44, 0xff]), "A", "Text color");
            let _ = color_swatch_button(ui, &theme, None, "H", "Highlight");
            let _ = color_palette_popup_grid(ui, &theme, None, &swatches, true, "Default");
            let _ = toolbar_action_button(ui, &theme, "Replace", false);
            let _ = action_button(ui, &theme, "Save", ButtonKind::Primary);
            let _ = action_button(ui, &theme, "Cancel", ButtonKind::Secondary);
            let _ = action_button(ui, &theme, "Don't Save", ButtonKind::Danger);
        });
        out.textures_delta.clear();
    }
}
