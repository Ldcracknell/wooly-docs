//! Darkline OLED-dark and crisp light palettes, paper surface palettes, and egui style application.

use crate::document::PaperTheme;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

const fn rgba(hex: u32, a: u8) -> Color32 {
    let r = ((hex >> 16) & 0xff) as u16;
    let g = ((hex >> 8) & 0xff) as u16;
    let b = (hex & 0xff) as u16;
    let alpha = a as u16;
    Color32::from_rgba_premultiplied(
        ((r * alpha + 127) / 255) as u8,
        ((g * alpha + 127) / 255) as u8,
        ((b * alpha + 127) / 255) as u8,
        a,
    )
}

/// Semantic colors for one UI appearance (OLED dark or crisp light).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub canvas_well: Color32,
    pub accent: Color32,
    pub focus_ring: Color32,
    pub danger: Color32,
    pub dark: bool,
}

/// Semantic colors for rendering the document page inside `canvas_well`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaperPalette {
    pub page_bg: Color32,
    pub page_border: Color32,
    pub ink_primary: Color32,
    pub ink_secondary: Color32,
    pub ink_muted: Color32,
    pub code_bg: Color32,
    pub callout_bg: Color32,
    pub callout_accent: Color32,
    pub quote_bar: Color32,
    pub rule_color: Color32,
    pub table_border: Color32,
    pub table_header_bg: Color32,
    pub selection_bg: Color32,
    pub find_match_bg: Color32,
    pub find_current_bg: Color32,
    pub link_color: Color32,
    pub caret_color: Color32,
}

impl PaperPalette {
    pub const WHITE: Self = Self::white();
    pub const SEPIA: Self = Self::sepia();
    pub const DARK: Self = Self::dark();

    pub const fn for_theme(paper: PaperTheme) -> Self {
        match paper {
            PaperTheme::White => Self::WHITE,
            PaperTheme::Sepia => Self::SEPIA,
            PaperTheme::Dark => Self::DARK,
        }
    }

    pub const fn white() -> Self {
        Self {
            page_bg: rgb(0xffffff),
            page_border: rgb(0xd4d4d8),
            ink_primary: rgb(0x18181b),
            ink_secondary: rgb(0x52525b),
            ink_muted: rgb(0x8e8e98),
            code_bg: rgb(0xf4f4f5),
            callout_bg: rgb(0xf4f4f7),
            callout_accent: rgb(0x3b82f6),
            quote_bar: rgb(0xd4d4d8),
            rule_color: rgb(0xe4e4e7),
            table_border: rgb(0xd4d4d8),
            table_header_bg: rgb(0xf4f4f5),
            selection_bg: rgba(0x3b82f6, 56),
            find_match_bg: rgba(0xfacc15, 96),
            find_current_bg: rgba(0xf97316, 148),
            link_color: rgb(0x2563eb),
            caret_color: rgb(0x18181b),
        }
    }

    pub const fn sepia() -> Self {
        Self {
            page_bg: rgb(0xf8f3e6),
            page_border: rgb(0xded4be),
            ink_primary: rgb(0x2b241d),
            ink_secondary: rgb(0x635547),
            ink_muted: rgb(0x968776),
            code_bg: rgb(0xefe8d6),
            callout_bg: rgb(0xf0e9d6),
            callout_accent: rgb(0xb45309),
            quote_bar: rgb(0xcfc2a8),
            rule_color: rgb(0xded4be),
            table_border: rgb(0xd4c7ae),
            table_header_bg: rgb(0xefe8d6),
            selection_bg: rgba(0xb45309, 54),
            find_match_bg: rgba(0xeab308, 96),
            find_current_bg: rgba(0xea580c, 148),
            link_color: rgb(0x9a4810),
            caret_color: rgb(0x2b241d),
        }
    }

    pub const fn dark() -> Self {
        Self {
            page_bg: rgb(0x141414),
            page_border: rgb(0x262626),
            ink_primary: rgb(0xe8e8e8),
            ink_secondary: rgb(0x9a9a9a),
            ink_muted: rgb(0x666666),
            code_bg: rgb(0x1c1c1c),
            callout_bg: rgb(0x1b1d22),
            callout_accent: rgb(0x60a5fa),
            quote_bar: rgb(0x3a3a3a),
            rule_color: rgb(0x282828),
            table_border: rgb(0x2e2e2e),
            table_header_bg: rgb(0x1c1c1c),
            selection_bg: rgba(0x60a5fa, 72),
            find_match_bg: rgba(0xfacc15, 76),
            find_current_bg: rgba(0xf97316, 138),
            link_color: rgb(0x60a5fa),
            caret_color: rgb(0xe8e8e8),
        }
    }
}

impl From<PaperTheme> for PaperPalette {
    fn from(paper: PaperTheme) -> Self {
        Self::for_theme(paper)
    }
}

#[derive(Clone)]
struct FontAtlasStamp {
    pass_nr: u64,
    options: egui::epaint::TextOptions,
    pixels_per_point_bits: u32,
    definitions_ptr: usize,
    max_fill_ratio: f32,
    epoch: u64,
}

/// Monotonic epoch that bumps whenever egui's font glyph atlas is reset or
/// invalidated (e.g. Dark↔Light theme switch, DPI change, font reload, or
/// >80% atlas clear). Any `Arc<egui::Galley>` cached across frames must key on
/// this epoch so it never renders stale UV coordinates into a rebuilt atlas.
pub fn font_atlas_epoch(ctx: &egui::Context) -> u64 {
    let id = egui::Id::unique("wooly_font_atlas_epoch");
    let pass_nr = ctx.cumulative_pass_nr();
    if let Some(epoch) = ctx.data(|d| {
        d.get_temp::<FontAtlasStamp>(id)
            .filter(|stamp| stamp.pass_nr == pass_nr)
            .map(|stamp| stamp.epoch)
    }) {
        return epoch;
    }

    let (options, fill_ratio, definitions_ptr) = ctx.fonts(|fonts| {
        (
            *fonts.options(),
            fonts.font_atlas_fill_ratio(),
            fonts.definitions() as *const egui::FontDefinitions as usize,
        )
    });
    let pixels_per_point_bits = ctx.pixels_per_point().to_bits();

    ctx.data_mut(|d| {
        let stamp = d.get_temp_mut_or_insert_with(id, || FontAtlasStamp {
            pass_nr,
            options,
            pixels_per_point_bits,
            definitions_ptr,
            max_fill_ratio: fill_ratio,
            epoch: 1,
        });
        let invalidated = stamp.options != options
            || stamp.pixels_per_point_bits != pixels_per_point_bits
            || stamp.definitions_ptr != definitions_ptr
            || fill_ratio + 1e-6 < stamp.max_fill_ratio;
        if invalidated {
            stamp.epoch = stamp.epoch.wrapping_add(1);
            stamp.options = options;
            stamp.pixels_per_point_bits = pixels_per_point_bits;
            stamp.definitions_ptr = definitions_ptr;
            stamp.max_fill_ratio = fill_ratio;
        } else {
            stamp.max_fill_ratio = stamp.max_fill_ratio.max(fill_ratio);
        }
        stamp.pass_nr = pass_nr;
        stamp.epoch
    })
}

impl ThemeColors {
    pub const DARK: Self = Self::dark();
    pub const LIGHT: Self = Self::light();

    pub const fn dark() -> Self {
        Self {
            bg_base: rgb(0x090909),
            bg_surface: rgb(0x111111),
            bg_elevated: rgb(0x181818),
            bg_hover: rgb(0x1f1f1f),
            bg_active: rgb(0x242424),
            border_subtle: rgb(0x1f1f1f),
            border_strong: rgb(0x2e2e2e),
            text_primary: rgb(0xededed),
            text_secondary: rgb(0x8f8f8f),
            text_muted: rgb(0x5c5c5c),
            canvas_well: rgb(0x0c0c0c),
            accent: rgb(0xe5e5e5),
            focus_ring: rgb(0x52525b),
            danger: rgb(0xef4444),
            dark: true,
        }
    }

    pub const fn light() -> Self {
        Self {
            bg_base: rgb(0xf5f5f5),
            bg_surface: rgb(0xffffff),
            bg_elevated: rgb(0xebebeb),
            bg_hover: rgb(0xe6e6e6),
            bg_active: rgb(0xdcdce0),
            border_subtle: rgb(0xe4e4e7),
            border_strong: rgb(0xd4d4d8),
            text_primary: rgb(0x18181b),
            text_secondary: rgb(0x71717a),
            text_muted: rgb(0xa1a1aa),
            canvas_well: rgb(0xececef),
            accent: rgb(0x18181b),
            focus_ring: rgb(0x52525b),
            danger: rgb(0xdc2626),
            dark: false,
        }
    }
}

/// Apply Darkline visuals: 6px widgets, 10px windows, 1px hairlines, no heavy shadows.
pub fn apply_theme(ctx: &egui::Context, theme: &ThemeColors) {
    let mut visuals = if theme.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(theme.text_primary);
    visuals.weak_text_color = Some(theme.text_secondary);
    visuals.hyperlink_color = theme.accent;
    visuals.faint_bg_color = theme.bg_elevated;
    visuals.extreme_bg_color = theme.bg_elevated;
    visuals.text_edit_bg_color = Some(theme.bg_elevated);
    visuals.warn_fg_color = theme.danger;
    visuals.error_fg_color = theme.danger;
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.window_fill = theme.bg_surface;
    visuals.window_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.panel_fill = theme.bg_base;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.selection.bg_fill = theme.bg_active;
    visuals.selection.stroke = Stroke::new(1.0, theme.accent);

    let widget_radius = CornerRadius::same(6);
    let hairline = Stroke::new(1.0, theme.border_subtle);
    visuals.widgets.noninteractive.bg_fill = theme.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = theme.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = hairline;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme.text_primary);
    visuals.widgets.noninteractive.corner_radius = widget_radius;

    visuals.widgets.inactive.bg_fill = theme.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = theme.bg_elevated;
    visuals.widgets.inactive.bg_stroke = hairline;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, theme.text_primary);
    visuals.widgets.inactive.corner_radius = widget_radius;

    visuals.widgets.hovered.bg_fill = theme.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = theme.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, theme.text_primary);
    visuals.widgets.hovered.corner_radius = widget_radius;

    visuals.widgets.active.bg_fill = theme.bg_active;
    visuals.widgets.active.weak_bg_fill = theme.bg_active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, theme.focus_ring);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, theme.text_primary);
    visuals.widgets.active.corner_radius = widget_radius;

    visuals.widgets.open.bg_fill = theme.bg_active;
    visuals.widgets.open.weak_bg_fill = theme.bg_active;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, theme.text_primary);
    visuals.widgets.open.corner_radius = widget_radius;

    // egui keeps separate dark/light style slots selected by `ctx.theme()`. Apply the
    // Darkline style to both so fixed Light/Dark preferences and OS theme switches never
    // fall back to the default egui style, and align the active theme with the applied one.
    ctx.set_theme(if theme.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.window_margin = egui::Margin::same(10);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.visuals = visuals.clone();
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(16.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_theme_styles_both_dark_and_light_slots() {
        let ctx = egui::Context::default();
        let theme = ThemeColors::dark();
        apply_theme(&ctx, &theme);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        for slot in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(slot);
            assert_eq!(style.visuals.panel_fill, theme.bg_base);
            assert_eq!(style.visuals.window_fill, theme.bg_surface);
            assert_eq!(style.visuals.override_text_color, Some(theme.text_primary));
            assert_eq!(style.spacing.item_spacing, egui::vec2(6.0, 6.0));
            assert_eq!(
                style.text_styles.get(&TextStyle::Body),
                Some(&FontId::new(13.0, FontFamily::Proportional))
            );
        }
    }

    #[test]
    fn apply_theme_light_styles_both_slots() {
        let ctx = egui::Context::default();
        let theme = ThemeColors::light();
        apply_theme(&ctx, &theme);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        for slot in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(slot);
            assert_eq!(style.visuals.panel_fill, theme.bg_base);
            assert_eq!(style.visuals.window_fill, theme.bg_surface);
            assert!(!style.visuals.dark_mode);
        }
    }

    #[test]
    fn paper_palettes_match_specs() {
        let white = PaperPalette::for_theme(PaperTheme::White);
        assert_eq!(white.page_bg, Color32::from_rgb(0xff, 0xff, 0xff));
        assert_eq!(white.ink_primary, Color32::from_rgb(0x18, 0x18, 0x1b));

        let sepia = PaperPalette::for_theme(PaperTheme::Sepia);
        assert_eq!(sepia.page_bg, Color32::from_rgb(0xf8, 0xf3, 0xe6));
        assert_eq!(sepia.ink_primary, Color32::from_rgb(0x2b, 0x24, 0x1d));

        let dark = PaperPalette::for_theme(PaperTheme::Dark);
        assert_eq!(dark.page_bg, Color32::from_rgb(0x14, 0x14, 0x14));
        assert_eq!(dark.ink_primary, Color32::from_rgb(0xe8, 0xe8, 0xe8));
        assert_eq!(dark.page_border, Color32::from_rgb(0x26, 0x26, 0x26));
    }
}
