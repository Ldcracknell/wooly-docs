//! Rasterize monochrome Lucide SVGs into 48x48 white PNGs (tinted at runtime in egui)
//! and rasterize the 128x128 app icon.

use resvg::{tiny_skia, usvg};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const UI_ICON_PX: u32 = 48;
const UI_ICON_MARGIN: f32 = 5.0;
const UI_STROKE_WHITE: &str = "#ffffff";
const APP_ICON_PX: u32 = 128;

fn render_svg_to_png(
    svg: &str,
    label: &str,
    png_path: &Path,
    px: u32,
    margin: f32,
    options: &usvg::Options,
) -> Result<(), String> {
    let tree = usvg::Tree::from_str(svg, options).map_err(|e| format!("parse {label}: {e}"))?;
    let w = tree.size().width();
    let h = tree.size().height();
    let inner = px as f32 - 2.0 * margin;
    let scale = inner / w.max(h);
    let tx = margin + (inner - w * scale) * 0.5;
    let ty = margin + (inner - h * scale) * 0.5;
    let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);

    let mut pixmap = tiny_skia::Pixmap::new(px, px).ok_or_else(|| format!("pixmap {label}"))?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap
        .save_png(png_path)
        .map_err(|e| format!("write {}: {e}", png_path.display()))?;
    Ok(())
}

fn rasterize_ui_svg(
    raw: &str,
    label: &str,
    png_path: &Path,
    options: &usvg::Options,
) -> Result<(), String> {
    let svg = raw.replace("currentColor", UI_STROKE_WHITE);
    render_svg_to_png(&svg, label, png_path, UI_ICON_PX, UI_ICON_MARGIN, options)
}

/// Embed `src/assets/icon.ico` so the `.exe` has a shell icon when pinned or when the app is not running.
#[cfg(windows)]
fn embed_windows_exe_icon() {
    println!("cargo:rerun-if-changed=src/assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("src/assets/icon.ico");
    if let Err(e) = res.compile() {
        panic!(
            "Windows resource compile failed: {e}\n\
             Install the Windows SDK (rc.exe) or MinGW windres on PATH."
        );
    }
}

fn main() {
    #[cfg(windows)]
    embed_windows_exe_icon();

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ui_out = out.join("ui");
    fs::create_dir_all(&ui_out).expect("ui out dir");

    println!("cargo:rerun-if-changed=assets/icons/svg");
    println!("cargo:rerun-if-changed=assets/icons/app-icon.svg");

    let options = usvg::Options::default();

    // App icon
    let app_icon_path = Path::new("assets/icons/app-icon.svg");
    let app_raw = fs::read_to_string(app_icon_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", app_icon_path.display()));
    render_svg_to_png(
        &app_raw,
        "app-icon.svg",
        &out.join("app_icon.png"),
        APP_ICON_PX,
        0.0,
        &options,
    )
    .expect("rasterize app icon");

    // Shared suite chrome icons (`file`, `close`, `menu`, `panel_left`, `panel_right`,
    // `plus`, `minus`, `undo`, `redo`, `trash`, `copy`, `arrow_up`, `arrow_down`,
    // `eye`, `eye_off`) are provided directly by `wooly_ui::icons::CoreIcon`.
    let svg_dir = Path::new("assets/icons/svg");
    let icons: &[(&str, &str)] = &[
        ("file_text", "file-text.svg"),
        ("fit", "maximize-2.svg"),
        ("bold", "bold.svg"),
        ("italic", "italic.svg"),
        ("underline", "underline.svg"),
        ("strikethrough", "strikethrough.svg"),
        ("code", "code.svg"),
        ("code_block", "code-block.svg"),
        ("superscript", "superscript.svg"),
        ("subscript", "subscript.svg"),
        ("clear_format", "remove-formatting.svg"),
        ("highlight", "highlighter.svg"),
        ("text_color", "baseline.svg"),
        ("align_left", "align-left.svg"),
        ("align_center", "align-center.svg"),
        ("align_right", "align-right.svg"),
        ("align_justify", "align-justify.svg"),
        ("list_bullet", "list.svg"),
        ("list_ordered", "list-ordered.svg"),
        ("list_todo", "list-todo.svg"),
        ("indent_decrease", "indent-decrease.svg"),
        ("indent_increase", "indent-increase.svg"),
        ("quote", "quote.svg"),
        ("callout", "callout.svg"),
        ("table", "table.svg"),
        ("image", "image.svg"),
        ("link", "link.svg"),
        ("page_break", "separator-horizontal.svg"),
        ("hr", "hr.svg"),
        ("search", "search.svg"),
        ("pageless", "book-open.svg"),
        ("pilcrow", "pilcrow.svg"),
        ("ruler", "ruler.svg"),
        ("comment", "message-square.svg"),
        ("save", "save.svg"),
        ("export", "download.svg"),
        ("sliders", "sliders.svg"),
        ("check", "check.svg"),
        ("focus", "focus.svg"),
    ];

    for (alias, file) in icons {
        let svg = svg_dir.join(file);
        let raw =
            fs::read_to_string(&svg).unwrap_or_else(|e| panic!("read {}: {e}", svg.display()));
        let png = ui_out.join(format!("{alias}.png"));
        rasterize_ui_svg(&raw, &svg.display().to_string(), &png, &options)
            .unwrap_or_else(|e| panic!("ui icon {alias}: {e}"));
    }
}
