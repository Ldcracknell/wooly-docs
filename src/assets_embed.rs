//! Embedded fonts, app icon, and lazily uploaded UI icon textures.

use egui::{Color32, ColorImage, Context, FontData, FontDefinitions, FontFamily, IconData, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) const FONT_ADWAITA_SANS: &[u8] = include_bytes!("../assets/fonts/AdwaitaSans-Regular.ttf");
pub(crate) const FONT_ADWAITA_SANS_ITALIC: &[u8] = include_bytes!("../assets/fonts/AdwaitaSans-Italic.ttf");
pub(crate) const FONT_ADWAITA_MONO: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-Regular.ttf");
pub(crate) const FONT_ADWAITA_MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-Bold.ttf");
pub(crate) const FONT_ADWAITA_MONO_ITALIC: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-Italic.ttf");
pub(crate) const FONT_ADWAITA_MONO_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-BoldItalic.ttf");

pub(crate) const FONT_LIB_SANS: &[u8] = include_bytes!("../assets/fonts/LiberationSans-Regular.ttf");
pub(crate) const FONT_LIB_SANS_BOLD: &[u8] = include_bytes!("../assets/fonts/LiberationSans-Bold.ttf");
pub(crate) const FONT_LIB_SANS_ITALIC: &[u8] = include_bytes!("../assets/fonts/LiberationSans-Italic.ttf");
pub(crate) const FONT_LIB_SANS_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/LiberationSans-BoldItalic.ttf");

pub(crate) const FONT_LIB_SERIF: &[u8] = include_bytes!("../assets/fonts/LiberationSerif-Regular.ttf");
pub(crate) const FONT_LIB_SERIF_BOLD: &[u8] = include_bytes!("../assets/fonts/LiberationSerif-Bold.ttf");
pub(crate) const FONT_LIB_SERIF_ITALIC: &[u8] = include_bytes!("../assets/fonts/LiberationSerif-Italic.ttf");
pub(crate) const FONT_LIB_SERIF_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/LiberationSerif-BoldItalic.ttf");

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

/// Install Adwaita Sans / Mono for the Darkline UI plus all rich-text document font faces.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let insert = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
    };

    insert(&mut fonts, "adwaita_sans", FONT_ADWAITA_SANS);
    insert(&mut fonts, "adwaita_sans_italic", FONT_ADWAITA_SANS_ITALIC);
    insert(&mut fonts, "adwaita_mono", FONT_ADWAITA_MONO);
    insert(&mut fonts, "adwaita_mono_bold", FONT_ADWAITA_MONO_BOLD);
    insert(&mut fonts, "adwaita_mono_italic", FONT_ADWAITA_MONO_ITALIC);
    insert(&mut fonts, "adwaita_mono_bold_italic", FONT_ADWAITA_MONO_BOLD_ITALIC);

    insert(&mut fonts, "lib_sans", FONT_LIB_SANS);
    insert(&mut fonts, "lib_sans_bold", FONT_LIB_SANS_BOLD);
    insert(&mut fonts, "lib_sans_italic", FONT_LIB_SANS_ITALIC);
    insert(&mut fonts, "lib_sans_bold_italic", FONT_LIB_SANS_BOLD_ITALIC);

    insert(&mut fonts, "lib_serif", FONT_LIB_SERIF);
    insert(&mut fonts, "lib_serif_bold", FONT_LIB_SERIF_BOLD);
    insert(&mut fonts, "lib_serif_italic", FONT_LIB_SERIF_ITALIC);
    insert(&mut fonts, "lib_serif_bold_italic", FONT_LIB_SERIF_BOLD_ITALIC);

    // UI Proportional & Monospace (identical to wooly-paint)
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "adwaita_sans".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "adwaita_mono".to_owned());

    // Document rich-text families with fallback chain
    let register_family = |fonts: &mut FontDefinitions, family: &str, primary: &str, fallback: &str| {
        let mut list = vec![primary.to_owned(), fallback.to_owned()];
        if let Some(existing) = fonts.families.get(&FontFamily::Proportional) {
            for f in existing {
                if !list.contains(f) {
                    list.push(f.clone());
                }
            }
        }
        fonts.families.insert(FontFamily::Name(Arc::from(family)), list);
    };

    register_family(&mut fonts, "doc_sans", "adwaita_sans", "lib_sans");
    register_family(&mut fonts, "doc_sans_bold", "lib_sans_bold", "adwaita_sans");
    register_family(&mut fonts, "doc_sans_italic", "adwaita_sans_italic", "lib_sans_italic");
    register_family(&mut fonts, "doc_sans_bold_italic", "lib_sans_bold_italic", "adwaita_sans_italic");

    register_family(&mut fonts, "doc_lib_sans", "lib_sans", "adwaita_sans");
    register_family(&mut fonts, "doc_lib_sans_bold", "lib_sans_bold", "lib_sans");
    register_family(&mut fonts, "doc_lib_sans_italic", "lib_sans_italic", "lib_sans");
    register_family(&mut fonts, "doc_lib_sans_bold_italic", "lib_sans_bold_italic", "lib_sans_bold");

    register_family(&mut fonts, "doc_serif", "lib_serif", "adwaita_sans");
    register_family(&mut fonts, "doc_serif_bold", "lib_serif_bold", "lib_serif");
    register_family(&mut fonts, "doc_serif_italic", "lib_serif_italic", "lib_serif");
    register_family(&mut fonts, "doc_serif_bold_italic", "lib_serif_bold_italic", "lib_serif_bold");

    register_family(&mut fonts, "doc_mono", "adwaita_mono", "adwaita_sans");
    register_family(&mut fonts, "doc_mono_bold", "adwaita_mono_bold", "adwaita_mono");
    register_family(&mut fonts, "doc_mono_italic", "adwaita_mono_italic", "adwaita_mono");
    register_family(&mut fonts, "doc_mono_bold_italic", "adwaita_mono_bold_italic", "adwaita_mono_bold");

    ctx.set_fonts(fonts);
}

/// Decode rasterized app icon into window icon data.
pub fn load_app_icon() -> Option<IconData> {
    let img = image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Monochrome UI icons rasterized as white 48x48 PNGs and tinted at draw time.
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
    fn png_bytes(self) -> &'static [u8] {
        match self {
            Self::File => include_bytes!(concat!(env!("OUT_DIR"), "/ui/file.png")),
            Self::FileText => include_bytes!(concat!(env!("OUT_DIR"), "/ui/file_text.png")),
            Self::Close => include_bytes!(concat!(env!("OUT_DIR"), "/ui/close.png")),
            Self::Menu => include_bytes!(concat!(env!("OUT_DIR"), "/ui/menu.png")),
            Self::PanelLeft => include_bytes!(concat!(env!("OUT_DIR"), "/ui/panel_left.png")),
            Self::PanelRight => include_bytes!(concat!(env!("OUT_DIR"), "/ui/panel_right.png")),
            Self::Plus => include_bytes!(concat!(env!("OUT_DIR"), "/ui/plus.png")),
            Self::Minus => include_bytes!(concat!(env!("OUT_DIR"), "/ui/minus.png")),
            Self::Undo => include_bytes!(concat!(env!("OUT_DIR"), "/ui/undo.png")),
            Self::Redo => include_bytes!(concat!(env!("OUT_DIR"), "/ui/redo.png")),
            Self::Trash => include_bytes!(concat!(env!("OUT_DIR"), "/ui/trash.png")),
            Self::Copy => include_bytes!(concat!(env!("OUT_DIR"), "/ui/copy.png")),
            Self::Fit => include_bytes!(concat!(env!("OUT_DIR"), "/ui/fit.png")),
            Self::ArrowUp => include_bytes!(concat!(env!("OUT_DIR"), "/ui/arrow_up.png")),
            Self::ArrowDown => include_bytes!(concat!(env!("OUT_DIR"), "/ui/arrow_down.png")),
            Self::Eye => include_bytes!(concat!(env!("OUT_DIR"), "/ui/eye.png")),
            Self::EyeOff => include_bytes!(concat!(env!("OUT_DIR"), "/ui/eye_off.png")),
            Self::Bold => include_bytes!(concat!(env!("OUT_DIR"), "/ui/bold.png")),
            Self::Italic => include_bytes!(concat!(env!("OUT_DIR"), "/ui/italic.png")),
            Self::Underline => include_bytes!(concat!(env!("OUT_DIR"), "/ui/underline.png")),
            Self::Strikethrough => include_bytes!(concat!(env!("OUT_DIR"), "/ui/strikethrough.png")),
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
            Self::IndentDecrease => include_bytes!(concat!(env!("OUT_DIR"), "/ui/indent_decrease.png")),
            Self::IndentIncrease => include_bytes!(concat!(env!("OUT_DIR"), "/ui/indent_increase.png")),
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

    fn texture_name(self) -> String {
        format!("ui-icon-{self:?}")
    }
}

fn decode_png_rgba(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        img.as_raw(),
    ))
}

/// Lazily uploads white PNG icons as egui textures.
pub struct IconAtlas {
    textures: HashMap<UiIcon, TextureHandle>,
}

impl IconAtlas {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
        }
    }

    fn texture_ref(&mut self, ctx: &Context, icon: UiIcon) -> &TextureHandle {
        self.textures.entry(icon).or_insert_with(|| {
            let image = decode_png_rgba(icon.png_bytes())
                .unwrap_or_else(|| ColorImage::from_rgba_unmultiplied([1, 1], &[0, 0, 0, 0]));
            ctx.load_texture(icon.texture_name(), image, TextureOptions::LINEAR)
        })
    }

    pub(crate) fn texture(&mut self, ctx: &Context, icon: UiIcon) -> TextureHandle {
        self.texture_ref(ctx, icon).clone()
    }

    #[allow(dead_code)]
    pub fn image(
        &mut self,
        ctx: &Context,
        icon: UiIcon,
        size: f32,
        tint: Color32,
    ) -> egui::Image<'static> {
        let handle = self.texture_ref(ctx, icon);
        egui::Image::from_texture(handle)
            .fit_to_exact_size(egui::vec2(size, size))
            .tint(tint)
    }
}
