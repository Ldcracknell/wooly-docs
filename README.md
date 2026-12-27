# wooly-docs

Native rich-text document editor written in Rust + `egui` (`eframe` 0.38 / `wgpu`), designed as a Wooly Suite sibling to [wooly-paint](https://github.com/Ldcracknell/wooly-paint).

![wooly-docs](./src/assets/gui-example.png)

## Features

- **Wooly UI & Themes**: Flat, neutral-monochrome, hairline-bordered OLED-dark and crisp light themes (`System` / `Dark` / `Light`), custom borderless CSD tab strip with draggable tabs, inset workspace card, resizable sidebars, and distraction-free Focus Mode (`F11`).
- **Paginated & Pageless Rich-Text Editor**:
  - Real WYSIWYG canvas with multi-page layout, horizontal ruler, headers/footers, page numbers, and `White`, `Sepia`, or `Dark` paper appearances.
  - Block styles (`Normal`, `Title`, `Subtitle`, `Heading 1–4`, `Quote`, `Code Block`, `Callout`), inline formatting (**bold**, *italic*, underline, ~~strikethrough~~, `inline code`, superscript, subscript, text & highlight colors, hyperlinks), alignments, line/paragraph spacing, and indentation.
  - Built-in real Regular/Bold/Italic/BoldItalic fonts (`Adwaita Sans`, `Liberation Sans`, `Liberation Serif`, `Adwaita Mono`).
  - Bulleted lists, numbered lists, interactive clickable checklists, inline editable tables (`Tab`/`Shift+Tab` navigation + row/column controls), embedded images with alignment/width/captions, horizontal rules, and page breaks.
  - Live Markdown triggers (`# `, `## `, `- `, `1. `, `[] `, `> `, `---`, ```` ``` ````), smart Undo/Redo coalescing, rich internal copy/paste, and full Find & Replace (`Ctrl+F` / `Ctrl+H`).
- **Sidebars**:
  - Left: live clickable Heading **Outline**, real-time **Stats** & Writing Goal progress bar, and anchored **Notes** / comments.
  - Right: contextual **Style** inspector (Text Style, Typography, Paragraph, Table, Image) and **Page** setup inspector.
- **File Formats & Templates**:
  - Open & save `.wdoc` (native ZIP archive preserving all formatting, tables, notes, page setup, and embedded images), Markdown (`.md`), Word (`.docx`), HTML (`.html`), and Plain Text (`.txt`).
  - Direct pure-Rust **PDF export** (`.pdf`) with multi-page pagination, Standard 14 fonts, tables, rules, embedded images, and headers/footers.
  - Built-in templates (`Blank`, `Welcome`, `Meeting Notes`, `Technical Spec`, `Essay`, `Project Proposal`, `Resume`), drag-and-drop file opening, persistent settings, recent files, and automatic crash recovery.

## Build & Run

```bash
cargo build --release
./target/release/wooly-docs [FILE]...
```

## Tests

```bash
cargo test
```

## Credits

UI icons follow [Lucide](https://lucide.dev/) (ISC license). Bundled fonts include Adwaita Sans/Mono and Liberation Sans/Serif.
