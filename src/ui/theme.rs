//! Flat, neutral-monochrome OLED-dark and crisp light palettes (re-exported from `wooly-ui`) plus local
//! document paper surface palettes.

use crate::document::PaperTheme;
use egui::Color32;

#[allow(unused_imports)]
pub use wooly_ui::theme::{apply_theme, font_atlas_epoch, resolve_theme, ThemeColors};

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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{FontFamily, FontId, TextStyle};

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
