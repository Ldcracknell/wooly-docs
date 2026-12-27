//! Embedded document fonts, app icon, and lazily uploaded UI icon textures backed by `wooly-ui`.

use egui::{Context, FontData, FontDefinitions, FontFamily, IconData};
use std::borrow::Cow;
use std::sync::Arc;
use wooly_ui::fonts::{insert_ui_fonts, load_app_icon_png, FONT_KEY_MONO, FONT_KEY_SANS};
use wooly_ui::icons::CoreIcon;
#[allow(unused_imports)]
pub use wooly_ui::icons::{IconAsset, IconProvider};

pub(crate) const FONT_ADWAITA_SANS_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/AdwaitaSans-Italic.ttf");
pub(crate) const FONT_ADWAITA_MONO_BOLD: &[u8] =
    include_bytes!("../assets/fonts/AdwaitaMono-Bold.ttf");
pub(crate) const FONT_ADWAITA_MONO_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/AdwaitaMono-Italic.ttf");
pub(crate) const FONT_ADWAITA_MONO_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/AdwaitaMono-BoldItalic.ttf");

pub(crate) const FONT_LIB_SANS: &[u8] =
    include_bytes!("../assets/fonts/LiberationSans-Regular.ttf");
pub(crate) const FONT_LIB_SANS_BOLD: &[u8] =
    include_bytes!("../assets/fonts/LiberationSans-Bold.ttf");
pub(crate) const FONT_LIB_SANS_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/LiberationSans-Italic.ttf");
pub(crate) const FONT_LIB_SANS_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/LiberationSans-BoldItalic.ttf");

pub(crate) const FONT_LIB_SERIF: &[u8] =
    include_bytes!("../assets/fonts/LiberationSerif-Regular.ttf");
pub(crate) const FONT_LIB_SERIF_BOLD: &[u8] =
    include_bytes!("../assets/fonts/LiberationSerif-Bold.ttf");
pub(crate) const FONT_LIB_SERIF_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/LiberationSerif-Italic.ttf");
pub(crate) const FONT_LIB_SERIF_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/LiberationSerif-BoldItalic.ttf");

const APP_ICON_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app_icon.png"));

/// Supported built-in document font families (each with real Regular/Bold/Italic/BoldItalic faces).
pub const BUILTIN_DOC_FONTS: &[&str] = &[
    "Adwaita Sans",
    "Liberation Sans",
    "Liberation Serif",
    "Adwaita Mono",
];

/// Return the egui [`FontFamily`] matching `(font_name, bold, italic)`.
pub fn doc_font_family(font_name: &str, bold: bool, italic: bool) -> FontFamily {
    let key: &'static str = match (font_name, bold, italic) {
        ("Liberation Serif", false, false) => "doc_serif",
        ("Liberation Serif", true, false) => "doc_serif_bold",
        ("Liberation Serif", false, true) => "doc_serif_italic",
        ("Liberation Serif", true, true) => "doc_serif_bold_italic",

        ("Adwaita Mono", false, false) => "doc_mono",
        ("Adwaita Mono", true, false) => "doc_mono_bold",
        ("Adwaita Mono", false, true) => "doc_mono_italic",
        ("Adwaita Mono", true, true) => "doc_mono_bold_italic",

        ("Liberation Sans", false, false) => "doc_lib_sans",
        ("Liberation Sans", true, false) => "doc_lib_sans_bold",
        ("Liberation Sans", false, true) => "doc_lib_sans_italic",
        ("Liberation Sans", true, true) => "doc_lib_sans_bold_italic",

        // Default / Adwaita Sans (uses Liberation Sans Bold for crisp bold weight)
        (_, false, false) => "doc_sans",
        (_, true, false) => "doc_sans_bold",
        (_, false, true) => "doc_sans_italic",
        (_, true, true) => "doc_sans_bold_italic",
    };
    FontFamily::Name(Arc::from(key))
}

/// Install shared Wooly UI fonts (`wooly-ui`) plus all rich-text document font faces.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    insert_ui_fonts(&mut fonts);

    let insert = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
    };

    insert(&mut fonts, "adwaita_sans_italic", FONT_ADWAITA_SANS_ITALIC);
    insert(&mut fonts, "adwaita_mono_bold", FONT_ADWAITA_MONO_BOLD);
    insert(&mut fonts, "adwaita_mono_italic", FONT_ADWAITA_MONO_ITALIC);
    insert(
        &mut fonts,
        "adwaita_mono_bold_italic",
        FONT_ADWAITA_MONO_BOLD_ITALIC,
    );

    insert(&mut fonts, "lib_sans", FONT_LIB_SANS);
    insert(&mut fonts, "lib_sans_bold", FONT_LIB_SANS_BOLD);
    insert(&mut fonts, "lib_sans_italic", FONT_LIB_SANS_ITALIC);
    insert(&mut fonts, "lib_sans_bold_italic", FONT_LIB_SANS_BOLD_ITALIC);

    insert(&mut fonts, "lib_serif", FONT_LIB_SERIF);
    insert(&mut fonts, "lib_serif_bold", FONT_LIB_SERIF_BOLD);
    insert(&mut fonts, "lib_serif_italic", FONT_LIB_SERIF_ITALIC);
    insert(
        &mut fonts,
        "lib_serif_bold_italic",
        FONT_LIB_SERIF_BOLD_ITALIC,
    );

    // Document rich-text families referencing wooly-ui's FONT_KEY_SANS / FONT_KEY_MONO
    let register_family = |fonts: &mut FontDefinitions, family: &str, primary: &str, fallback: &str| {
        let mut list = vec![primary.to_owned(), fallback.to_owned()];
        if let Some(existing) = fonts.families.get(&FontFamily::Proportional) {
            for f in existing {
                if !list.contains(f) {
                    list.push(f.clone());
                }
            }
        }
        fonts
            .families
            .insert(FontFamily::Name(Arc::from(family)), list);
    };

    register_family(&mut fonts, "doc_sans", FONT_KEY_SANS, "lib_sans");
    register_family(&mut fonts, "doc_sans_bold", "lib_sans_bold", FONT_KEY_SANS);
    register_family(
        &mut fonts,
        "doc_sans_italic",
        "adwaita_sans_italic",
        "lib_sans_italic",
    );
    register_family(
        &mut fonts,
        "doc_sans_bold_italic",
        "lib_sans_bold_italic",
        "adwaita_sans_italic",
    );

    register_family(&mut fonts, "doc_lib_sans", "lib_sans", FONT_KEY_SANS);
    register_family(&mut fonts, "doc_lib_sans_bold", "lib_sans_bold", "lib_sans");
    register_family(
        &mut fonts,
        "doc_lib_sans_italic",
        "lib_sans_italic",
        "lib_sans",
    );
    register_family(
        &mut fonts,
        "doc_lib_sans_bold_italic",
        "lib_sans_bold_italic",
        "lib_sans_bold",
    );

    register_family(&mut fonts, "doc_serif", "lib_serif", FONT_KEY_SANS);
    register_family(
        &mut fonts,
        "doc_serif_bold",
        "lib_serif_bold",
        "lib_serif",
    );
    register_family(
        &mut fonts,
        "doc_serif_italic",
        "lib_serif_italic",
        "lib_serif",
    );
    register_family(
        &mut fonts,
        "doc_serif_bold_italic",
        "lib_serif_bold_italic",
        "lib_serif_bold",
    );

    register_family(&mut fonts, "doc_mono", FONT_KEY_MONO, FONT_KEY_SANS);
    register_family(
        &mut fonts,
        "doc_mono_bold",
        "adwaita_mono_bold",
        FONT_KEY_MONO,
    );
    register_family(
        &mut fonts,
        "doc_mono_italic",
        "adwaita_mono_italic",
        FONT_KEY_MONO,
    );
    register_family(
        &mut fonts,
        "doc_mono_bold_italic",
        "adwaita_mono_bold_italic",
        "adwaita_mono_bold",
    );

    ctx.set_fonts(fonts);
}

/// Decode rasterized app icon into window icon data.
pub fn load_app_icon() -> Option<IconData> {
    load_app_icon_png(APP_ICON_PNG)
}

/// Monochrome UI icons rasterized as white 48×48 PNGs and tinted at draw time.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiIcon {
    File,
    FileText,
    Close,
    Menu,
    PanelLeft,
    PanelRight,
    Plus,
    Minus,
    Undo,
    Redo,
    Trash,
    Copy,
    Fit,
    ArrowUp,
    ArrowDown,
    Eye,
    EyeOff,
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Code,
    CodeBlock,
    Superscript,
    Subscript,
    ClearFormat,
    Highlight,
    TextColor,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    ListBullet,
    ListOrdered,
    ListTodo,
    IndentDecrease,
    IndentIncrease,
    Quote,
    Callout,
    Table,
    Image,
    Link,
    PageBreak,
    Hr,
    Search,
    Pageless,
    Pilcrow,
    Ruler,
    Comment,
    Save,
    Export,
    Sliders,
    Check,
    Focus,
}

impl UiIcon {
    #[cfg(test)]
    pub const ALL: [Self; 54] = [
        Self::File,
        Self::FileText,
        Self::Close,
        Self::Menu,
        Self::PanelLeft,
        Self::PanelRight,
        Self::Plus,
        Self::Minus,
        Self::Undo,
        Self::Redo,
        Self::Trash,
        Self::Copy,
        Self::Fit,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::Eye,
        Self::EyeOff,
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strikethrough,
        Self::Code,
        Self::CodeBlock,
        Self::Superscript,
        Self::Subscript,
        Self::ClearFormat,
        Self::Highlight,
        Self::TextColor,
        Self::AlignLeft,
        Self::AlignCenter,
        Self::AlignRight,
        Self::AlignJustify,
        Self::ListBullet,
        Self::ListOrdered,
        Self::ListTodo,
        Self::IndentDecrease,
        Self::IndentIncrease,
        Self::Quote,
        Self::Callout,
        Self::Table,
        Self::Image,
        Self::Link,
        Self::PageBreak,
        Self::Hr,
        Self::Search,
        Self::Pageless,
        Self::Pilcrow,
        Self::Ruler,
        Self::Comment,
        Self::Save,
        Self::Export,
        Self::Sliders,
        Self::Check,
        Self::Focus,
    ];
}

impl IconAsset for UiIcon {
    fn png_bytes(self) -> &'static [u8] {
        match self {
            // Shared suite chrome icons provided directly by `wooly-ui`.
            Self::File => IconAsset::png_bytes(CoreIcon::File),
            Self::Close => IconAsset::png_bytes(CoreIcon::Close),
            Self::Menu => IconAsset::png_bytes(CoreIcon::Menu),
            Self::PanelLeft => IconAsset::png_bytes(CoreIcon::PanelLeft),
            Self::PanelRight => IconAsset::png_bytes(CoreIcon::PanelRight),
            Self::Plus => IconAsset::png_bytes(CoreIcon::Plus),
            Self::Minus => IconAsset::png_bytes(CoreIcon::Minus),
            Self::Undo => IconAsset::png_bytes(CoreIcon::Undo),
            Self::Redo => IconAsset::png_bytes(CoreIcon::Redo),
            Self::Trash => IconAsset::png_bytes(CoreIcon::Trash),
            Self::Copy => IconAsset::png_bytes(CoreIcon::Copy),
            Self::ArrowUp => IconAsset::png_bytes(CoreIcon::ArrowUp),
            Self::ArrowDown => IconAsset::png_bytes(CoreIcon::ArrowDown),
            Self::Eye => IconAsset::png_bytes(CoreIcon::Eye),
            Self::EyeOff => IconAsset::png_bytes(CoreIcon::EyeOff),

            // Wooly Docs-specific icons rasterized by build.rs.
            Self::FileText => include_bytes!(concat!(env!("OUT_DIR"), "/ui/file_text.png")),
            Self::Fit => include_bytes!(concat!(env!("OUT_DIR"), "/ui/fit.png")),
            Self::Bold => include_bytes!(concat!(env!("OUT_DIR"), "/ui/bold.png")),
            Self::Italic => include_bytes!(concat!(env!("OUT_DIR"), "/ui/italic.png")),
            Self::Underline => include_bytes!(concat!(env!("OUT_DIR"), "/ui/underline.png")),
            Self::Strikethrough => {
                include_bytes!(concat!(env!("OUT_DIR"), "/ui/strikethrough.png"))
            }
            Self::Code => include_bytes!(concat!(env!("OUT_DIR"), "/ui/code.png")),
            Self::CodeBlock => include_bytes!(concat!(env!("OUT_DIR"), "/ui/code_block.png")),
            Self::Superscript => include_bytes!(concat!(env!("OUT_DIR"), "/ui/superscript.png")),
            Self::Subscript => include_bytes!(concat!(env!("OUT_DIR"), "/ui/subscript.png")),
            Self::ClearFormat => include_bytes!(concat!(env!("OUT_DIR"), "/ui/clear_format.png")),
            Self::Highlight => include_bytes!(concat!(env!("OUT_DIR"), "/ui/highlight.png")),
            Self::TextColor => include_bytes!(concat!(env!("OUT_DIR"), "/ui/text_color.png")),
            Self::AlignLeft => include_bytes!(concat!(env!("OUT_DIR"), "/ui/align_left.png")),
            Self::AlignCenter => include_bytes!(concat!(env!("OUT_DIR"), "/ui/align_center.png")),
            Self::AlignRight => include_bytes!(concat!(env!("OUT_DIR"), "/ui/align_right.png")),
            Self::AlignJustify => include_bytes!(concat!(env!("OUT_DIR"), "/ui/align_justify.png")),
            Self::ListBullet => include_bytes!(concat!(env!("OUT_DIR"), "/ui/list_bullet.png")),
            Self::ListOrdered => include_bytes!(concat!(env!("OUT_DIR"), "/ui/list_ordered.png")),
            Self::ListTodo => include_bytes!(concat!(env!("OUT_DIR"), "/ui/list_todo.png")),
            Self::IndentDecrease => {
                include_bytes!(concat!(env!("OUT_DIR"), "/ui/indent_decrease.png"))
            }
            Self::IndentIncrease => {
                include_bytes!(concat!(env!("OUT_DIR"), "/ui/indent_increase.png"))
            }
            Self::Quote => include_bytes!(concat!(env!("OUT_DIR"), "/ui/quote.png")),
            Self::Callout => include_bytes!(concat!(env!("OUT_DIR"), "/ui/callout.png")),
            Self::Table => include_bytes!(concat!(env!("OUT_DIR"), "/ui/table.png")),
            Self::Image => include_bytes!(concat!(env!("OUT_DIR"), "/ui/image.png")),
            Self::Link => include_bytes!(concat!(env!("OUT_DIR"), "/ui/link.png")),
            Self::PageBreak => include_bytes!(concat!(env!("OUT_DIR"), "/ui/page_break.png")),
            Self::Hr => include_bytes!(concat!(env!("OUT_DIR"), "/ui/hr.png")),
            Self::Search => include_bytes!(concat!(env!("OUT_DIR"), "/ui/search.png")),
            Self::Pageless => include_bytes!(concat!(env!("OUT_DIR"), "/ui/pageless.png")),
            Self::Pilcrow => include_bytes!(concat!(env!("OUT_DIR"), "/ui/pilcrow.png")),
            Self::Ruler => include_bytes!(concat!(env!("OUT_DIR"), "/ui/ruler.png")),
            Self::Comment => include_bytes!(concat!(env!("OUT_DIR"), "/ui/comment.png")),
            Self::Save => include_bytes!(concat!(env!("OUT_DIR"), "/ui/save.png")),
            Self::Export => include_bytes!(concat!(env!("OUT_DIR"), "/ui/export.png")),
            Self::Sliders => include_bytes!(concat!(env!("OUT_DIR"), "/ui/sliders.png")),
            Self::Check => include_bytes!(concat!(env!("OUT_DIR"), "/ui/check.png")),
            Self::Focus => include_bytes!(concat!(env!("OUT_DIR"), "/ui/focus.png")),
        }
    }

    fn texture_name(self) -> Cow<'static, str> {
        Cow::Owned(format!("ui-icon-{self:?}"))
    }
}

/// Lazily uploads Wooly Docs white PNG icons as egui textures via `wooly_ui::icons::IconAtlas`.
pub type IconAtlas = wooly_ui::icons::IconAtlas<UiIcon>;

#[cfg(test)]
mod tests {
    use super::*;
    use wooly_ui::fonts::{decode_png_rgba, FONT_ADWAITA_MONO, FONT_ADWAITA_SANS};

    #[test]
    fn embedded_fonts_are_valid_sfnt() {
        let fonts: &[(&str, &[u8])] = &[
            ("adwaita_sans", FONT_ADWAITA_SANS),
            ("adwaita_sans_italic", FONT_ADWAITA_SANS_ITALIC),
            ("adwaita_mono", FONT_ADWAITA_MONO),
            ("adwaita_mono_bold", FONT_ADWAITA_MONO_BOLD),
            ("adwaita_mono_italic", FONT_ADWAITA_MONO_ITALIC),
            ("adwaita_mono_bold_italic", FONT_ADWAITA_MONO_BOLD_ITALIC),
            ("lib_sans", FONT_LIB_SANS),
            ("lib_sans_bold", FONT_LIB_SANS_BOLD),
            ("lib_sans_italic", FONT_LIB_SANS_ITALIC),
            ("lib_sans_bold_italic", FONT_LIB_SANS_BOLD_ITALIC),
            ("lib_serif", FONT_LIB_SERIF),
            ("lib_serif_bold", FONT_LIB_SERIF_BOLD),
            ("lib_serif_italic", FONT_LIB_SERIF_ITALIC),
            ("lib_serif_bold_italic", FONT_LIB_SERIF_BOLD_ITALIC),
        ];
        for &(name, bytes) in fonts {
            assert!(bytes.len() > 1024, "{name} font too small");
            let magic = &bytes[..4];
            assert!(
                matches!(
                    magic,
                    [0, 1, 0, 0]
                        | [b'O', b'T', b'T', b'O']
                        | [b't', b'r', b'u', b'e']
                        | [b't', b't', b'c', b'f']
                ),
                "{name} font has unexpected sfnt magic {magic:?}"
            );
        }
    }

    #[test]
    fn all_ui_icons_decode_at_48x48() {
        for icon in UiIcon::ALL {
            let img = decode_png_rgba(icon.png_bytes())
                .unwrap_or_else(|| panic!("{icon:?} failed to decode"));
            assert_eq!(img.resolution(), [48, 48], "{icon:?} dimensions");
        }
    }

    #[test]
    fn app_icon_decodes_cleanly() {
        let icon = load_app_icon().expect("embedded app icon must decode");
        assert_eq!(icon.width, 128);
        assert_eq!(icon.height, 128);
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
    }

    #[test]
    fn install_fonts_registers_ui_and_document_families() {
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.fonts(|fonts| {
            let defs = fonts.definitions();
            assert!(defs.font_data.contains_key(FONT_KEY_SANS));
            assert!(defs.font_data.contains_key(FONT_KEY_MONO));
            assert_eq!(
                defs.families
                    .get(&FontFamily::Proportional)
                    .and_then(|v| v.first())
                    .map(String::as_str),
                Some(FONT_KEY_SANS)
            );
            assert_eq!(
                defs.families
                    .get(&FontFamily::Monospace)
                    .and_then(|v| v.first())
                    .map(String::as_str),
                Some(FONT_KEY_MONO)
            );
            for &name in BUILTIN_DOC_FONTS {
                for bold in [false, true] {
                    for italic in [false, true] {
                        let fam = doc_font_family(name, bold, italic);
                        assert!(
                            defs.families.contains_key(&fam),
                            "missing doc font family {fam:?}"
                        );
                    }
                }
            }
        });
    }
}
