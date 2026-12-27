//! GitHub-Flavored Markdown importer and exporter for Wooly Docs.

use crate::document::{
    Block, BlockStyle, Document, ImageBlock, ListKind, ParagraphBlock, Run, TableBlock, TableCell,
    TextAlign, TextFormat,
};

/// Export a [`Document`] to clean GitHub-Flavored Markdown.
pub fn to_markdown(doc: &Document) -> String {
    let mut out = String::new();

    for (idx, block) in doc.blocks.iter().enumerate() {
        if idx > 0 {
            let prev_is_list = matches!(
                doc.blocks.get(idx - 1),
                Some(Block::Paragraph(p)) if p.list != ListKind::None
            );
            let cur_is_list = matches!(
                block,
                Block::Paragraph(p) if p.list != ListKind::None
            );
            if prev_is_list && cur_is_list {
                out.push('\n');
            } else {
                out.push_str("\n\n");
            }
        }

        match block {
            Block::Paragraph(p) => write_paragraph_md(doc, idx, p, &mut out),
            Block::Table(t) => write_table_md(t, &mut out),
            Block::Image(img) => {
                let src = doc
                    .images
                    .get(&img.image_id)
                    .map(|a| a.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(img.image_id.as_str());
                out.push_str("![");
                out.push_str(&img.caption.replace(']', "\\]"));
                out.push_str("](");
                out.push_str(src);
                out.push(')');
            }
            Block::HorizontalRule => out.push_str("---"),
            Block::PageBreak => out.push_str("<!-- pagebreak -->"),
        }
    }

    if !out.ends_with('\n') && !out.is_empty() {
        out.push('\n');
    }
    out
}

fn write_paragraph_md(doc: &Document, idx: usize, p: &ParagraphBlock, out: &mut String) {
    if p.style == BlockStyle::CodeBlock {
        let content = p.plain_text();
        let fence = if content.contains("```") {
            "````"
        } else {
            "```"
        };
        out.push_str(fence);
        out.push_str(p.code_language.trim());
        out.push('\n');
        out.push_str(&content);
        if !content.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(fence);
        return;
    }

    let inline = runs_to_markdown(&p.runs);

    if p.list != ListKind::None {
        for _ in 0..p.indent {
            out.push_str("  ");
        }
        match p.list {
            ListKind::Bullet => {
                out.push_str("- ");
                out.push_str(&inline);
            }
            ListKind::Numbered => {
                let num = doc.numbered_list_index(idx);
                out.push_str(&format!("{num}. {inline}"));
            }
            ListKind::Checklist { checked } => {
                if checked {
                    out.push_str("- [x] ");
                } else {
                    out.push_str("- [ ] ");
                }
                out.push_str(&inline);
            }
            ListKind::None => unreachable!(),
        }
        return;
    }

    match p.style {
        BlockStyle::Title | BlockStyle::Heading1 => {
            out.push_str("# ");
            out.push_str(&inline);
        }
        BlockStyle::Heading2 => {
            out.push_str("## ");
            out.push_str(&inline);
        }
        BlockStyle::Heading3 => {
            out.push_str("### ");
            out.push_str(&inline);
        }
        BlockStyle::Heading4 => {
            out.push_str("#### ");
            out.push_str(&inline);
        }
        BlockStyle::Quote => {
            for (li, line) in inline.split('\n').enumerate() {
                if li > 0 {
                    out.push('\n');
                }
                out.push_str("> ");
                out.push_str(line);
            }
        }
        BlockStyle::Callout => {
            out.push_str("> [!NOTE]\n");
            for (li, line) in inline.split('\n').enumerate() {
                if li > 0 {
                    out.push('\n');
                }
                out.push_str("> ");
                out.push_str(line);
            }
        }
        BlockStyle::Normal | BlockStyle::Subtitle => {
            out.push_str(&inline);
        }
        BlockStyle::CodeBlock => unreachable!(),
    }
}

fn runs_to_markdown(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let fmt = &run.format;
        let has_style = fmt.bold || fmt.italic || fmt.strikethrough || fmt.code || fmt.link.is_some();
        if !has_style {
            out.push_str(&run.text);
            continue;
        }

        // Preserve leading and trailing spaces outside emphasis markers.
        let leading_len = run.text.len() - run.text.trim_start_matches(' ').len();
        let trimmed_start = &run.text[leading_len..];
        let trailing_len = trimmed_start.len() - trimmed_start.trim_end_matches(' ').len();
        let core = &trimmed_start[..trimmed_start.len() - trailing_len];

        if core.is_empty() {
            out.push_str(&run.text);
            continue;
        }

        out.push_str(&run.text[..leading_len]);

        let mut styled = if fmt.code {
            if core.contains('`') {
                format!("`` {core} ``")
            } else {
                format!("`{core}`")
            }
        } else {
            let mut s = core.to_string();
            if fmt.bold && fmt.italic {
                s = format!("***{s}***");
            } else if fmt.bold {
                s = format!("**{s}**");
            } else if fmt.italic {
                s = format!("*{s}*");
            }
            if fmt.strikethrough {
                s = format!("~~{s}~~");
            }
            s
        };

        if let Some(url) = &fmt.link {
            styled = format!("[{styled}]({url})");
        }

        out.push_str(&styled);
        out.push_str(&trimmed_start[trimmed_start.len() - trailing_len..]);
    }
    out
}

fn write_table_md(t: &TableBlock, out: &mut String) {
    let cols = t.num_cols();
    if cols == 0 || t.rows.is_empty() {
        return;
    }

    let escape_cell = |s: &str| -> String {
        s.replace('|', "\\|").replace('\r', "").replace('\n', "<br>")
    };

    for (ri, row) in t.rows.iter().enumerate() {
        if ri > 0 {
            out.push('\n');
        }
        out.push('|');
        for ci in 0..cols {
            let text = row.get(ci).map(|c| escape_cell(&c.text)).unwrap_or_default();
            out.push(' ');
            out.push_str(&text);
            out.push_str(" |");
        }

        if ri == 0 {
            out.push('\n');
            out.push('|');
            for ci in 0..cols {
                let align = row.get(ci).map(|c| c.align).unwrap_or(TextAlign::Left);
                let sep = match align {
                    TextAlign::Center => " :---: |",
                    TextAlign::Right => " ---: |",
                    TextAlign::Left | TextAlign::Justify => " --- |",
                };
                out.push_str(sep);
            }
        }
    }
}

/// Import a Markdown string into a [`Document`].
pub fn from_markdown(text: &str) -> Document {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Page break comment
        if trimmed.eq_ignore_ascii_case("<!-- pagebreak -->")
            || trimmed.eq_ignore_ascii_case("<!-- page-break -->")
        {
            blocks.push(Block::PageBreak);
            i += 1;
            continue;
        }

        // Fenced code block (``` or ~~~)
        if let Some((fence_char, fence_len, lang)) = parse_code_fence_open(trimmed) {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if is_code_fence_close(t, fence_char, fence_len) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            let mut p = ParagraphBlock::new(BlockStyle::CodeBlock, code_lines.join("\n"));
            p.code_language = lang.to_string();
            blocks.push(Block::Paragraph(p));
            continue;
        }

        // Horizontal rule (---, ***, ___)
        if is_horizontal_rule(trimmed) {
            blocks.push(Block::HorizontalRule);
            i += 1;
            continue;
        }

        // ATX Heading (#..######)
        if let Some((level, content)) = parse_heading(trimmed) {
            let style = match level {
                1 => BlockStyle::Heading1,
                2 => BlockStyle::Heading2,
                3 => BlockStyle::Heading3,
                _ => BlockStyle::Heading4,
            };
            let runs = parse_inline_markdown(content);
            blocks.push(Block::Paragraph(ParagraphBlock::with_runs(style, runs)));
            i += 1;
            continue;
        }

        // Blockquote or GFM Callout (> [!NOTE])
        if trimmed.starts_with('>') {
            let mut quote_lines = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let after = lines[i].trim_start().strip_prefix('>').unwrap_or("");
                let after = after.strip_prefix(' ').unwrap_or(after);
                quote_lines.push(after);
                i += 1;
            }
            if let Some((callout_kind, first_rest)) = parse_callout_header(quote_lines[0].trim()) {
                let mut body_parts = Vec::new();
                if !first_rest.is_empty() {
                    body_parts.push(first_rest.to_string());
                }
                for ql in quote_lines.iter().skip(1) {
                    body_parts.push((*ql).to_string());
                }
                let joined = if body_parts.is_empty() {
                    callout_kind.to_string()
                } else {
                    body_parts.join("\n")
                };
                let runs = parse_inline_markdown(&joined);
                blocks.push(Block::Paragraph(ParagraphBlock::with_runs(
                    BlockStyle::Callout,
                    runs,
                )));
            } else {
                let joined = quote_lines.join("\n");
                let runs = parse_inline_markdown(&joined);
                blocks.push(Block::Paragraph(ParagraphBlock::with_runs(
                    BlockStyle::Quote,
                    runs,
                )));
            }
            continue;
        }

        // GFM Pipe Table
        if i + 1 < lines.len()
            && line.contains('|')
            && parse_table_separator(lines[i + 1]).is_some()
        {
            let aligns = parse_table_separator(lines[i + 1]).unwrap();
            let header_cells = split_table_row(line);
            let mut col_count = header_cells.len().max(aligns.len()).max(1);
            let mut raw_rows: Vec<Vec<String>> = vec![header_cells];
            i += 2;

            while i < lines.len() {
                let row_line = lines[i].trim();
                if row_line.is_empty() || !row_line.contains('|') {
                    break;
                }
                let row_cells = split_table_row(lines[i]);
                col_count = col_count.max(row_cells.len());
                raw_rows.push(row_cells);
                i += 1;
            }

            let mut rows = Vec::with_capacity(raw_rows.len());
            for (ri, raw_row) in raw_rows.into_iter().enumerate() {
                let mut cells = Vec::with_capacity(col_count);
                for ci in 0..col_count {
                    let text = raw_row
                        .get(ci)
                        .cloned()
                        .unwrap_or_default()
                        .replace("<br>", "\n")
                        .replace("<br/>", "\n")
                        .replace("<br />", "\n");
                    let align = aligns.get(ci).copied().unwrap_or(TextAlign::Left);
                    cells.push(TableCell {
                        text,
                        align,
                        bold: ri == 0,
                        bg_color: None,
                    });
                }
                rows.push(cells);
            }

            blocks.push(Block::Table(TableBlock {
                rows,
                header_row: true,
                col_weights: vec![1.0; col_count],
            }));
            continue;
        }

        // Standalone image: ![caption](src)
        if let Some((caption, src)) = parse_standalone_image(trimmed) {
            blocks.push(Block::Image(ImageBlock {
                image_id: src.to_string(),
                width_fraction: 0.75,
                align: TextAlign::Center,
                caption: caption.replace("\\]", "]"),
            }));
            i += 1;
            continue;
        }

        // List item (checklist, bullet, numbered)
        if let Some((list_kind, indent, rest)) = parse_list_item(line) {
            let mut p = ParagraphBlock::with_runs(BlockStyle::Normal, parse_inline_markdown(rest));
            p.list = list_kind;
            p.indent = indent;
            blocks.push(Block::Paragraph(p));
            i += 1;
            continue;
        }

        // Normal paragraph: collect contiguous plain lines
        let mut para_lines = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            let next_trimmed = next.trim();
            if next_trimmed.is_empty()
                || parse_code_fence_open(next_trimmed).is_some()
                || is_horizontal_rule(next_trimmed)
                || parse_heading(next_trimmed).is_some()
                || next_trimmed.starts_with('>')
                || parse_list_item(next).is_some()
                || parse_standalone_image(next_trimmed).is_some()
                || next_trimmed.eq_ignore_ascii_case("<!-- pagebreak -->")
                || (i + 1 < lines.len()
                    && next.contains('|')
                    && parse_table_separator(lines[i + 1]).is_some())
            {
                break;
            }
            para_lines.push(next_trimmed);
            i += 1;
        }
        let joined = para_lines.join(" ");
        let runs = parse_inline_markdown(&joined);
        blocks.push(Block::Paragraph(ParagraphBlock::with_runs(
            BlockStyle::Normal,
            runs,
        )));
    }

    let mut doc = Document::new_blank();
    if !blocks.is_empty() {
        doc.blocks = blocks;
    }
    doc.ensure_non_empty();
    doc
}

fn parse_code_fence_open(trimmed: &str) -> Option<(char, usize, &str)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    let rest = trimmed[count..].trim();
    // Backtick info string cannot contain backticks
    if first == '`' && rest.contains('`') {
        return None;
    }
    Some((first, count, rest))
}

fn is_code_fence_close(trimmed: &str, fence_char: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if matches!(ch, '-' | '*' | '_') {
            if let Some(m) = marker {
                if m != ch {
                    return false;
                }
            } else {
                marker = Some(ch);
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn parse_heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let content = rest.trim().trim_end_matches('#').trim_end();
    Some((hashes as u8, content))
}

fn parse_callout_header(line: &str) -> Option<(&'static str, &str)> {
    let upper = line.to_ascii_uppercase();
    for (tag, label) in [
        ("[!NOTE]", "NOTE"),
        ("[!TIP]", "TIP"),
        ("[!IMPORTANT]", "IMPORTANT"),
        ("[!WARNING]", "WARNING"),
        ("[!CAUTION]", "CAUTION"),
    ] {
        if upper.starts_with(tag) {
            let rest = line[tag.len()..].trim();
            return Some((label, rest));
        }
    }
    None
}

fn parse_table_separator(line: &str) -> Option<Vec<TextAlign>> {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return None;
    }
    let inner = trimmed.trim_start_matches('|').trim_end_matches('|');
    let mut aligns = Vec::new();
    for cell in inner.split('|') {
        let c = cell.trim();
        if c.is_empty() {
            return None;
        }
        let left_colon = c.starts_with(':');
        let right_colon = c.ends_with(':');
        let core = c.trim_start_matches(':').trim_end_matches(':');
        if core.is_empty() || !core.chars().all(|ch| ch == '-') {
            return None;
        }
        let align = match (left_colon, right_colon) {
            (true, true) => TextAlign::Center,
            (false, true) => TextAlign::Right,
            _ => TextAlign::Left,
        };
        aligns.push(align);
    }
    if aligns.is_empty() {
        None
    } else {
        Some(aligns)
    }
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('|') {
        trimmed = rest;
    }
    if trimmed.ends_with('|') && !trimmed.ends_with("\\|") {
        trimmed = &trimmed[..trimmed.len() - 1];
    }

    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            current.push('|');
        } else if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    cells
}

fn parse_standalone_image(trimmed: &str) -> Option<(&str, &str)> {
    let rest = trimmed.strip_prefix("![")?;
    let mut idx = 0usize;
    let bytes = rest.as_bytes();
    while idx < bytes.len() {
        if bytes[idx] == b'\\' && idx + 1 < bytes.len() {
            idx += 2;
            continue;
        }
        if bytes[idx] == b']' {
            break;
        }
        idx += 1;
    }
    if idx >= bytes.len() {
        return None;
    }
    let caption = &rest[..idx];
    let after = &rest[idx + 1..];
    let inside = after.strip_prefix('(')?.strip_suffix(')')?;
    if inside.is_empty() {
        return None;
    }
    Some((caption, inside.trim()))
}

fn parse_list_item(line: &str) -> Option<(ListKind, u8, &str)> {
    let leading_spaces: usize = line
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum();
    let indent = (leading_spaces / 2).min(6) as u8;
    let rest = line.trim_start_matches([' ', '\t']);

    // Unordered or checklist: "- ", "* ", "+ "
    if let Some(after) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        if let Some(task) = after.strip_prefix("[ ] ") {
            return Some((ListKind::Checklist { checked: false }, indent, task));
        }
        if let Some(task) = after
            .strip_prefix("[x] ")
            .or_else(|| after.strip_prefix("[X] "))
        {
            return Some((ListKind::Checklist { checked: true }, indent, task));
        }
        if after == "[ ]" {
            return Some((ListKind::Checklist { checked: false }, indent, ""));
        }
        if after == "[x]" || after == "[X]" {
            return Some((ListKind::Checklist { checked: true }, indent, ""));
        }
        return Some((ListKind::Bullet, indent, after));
    }

    // Ordered list: "1. " or "1) "
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 6 {
        let after_num = &rest[digits..];
        if let Some(content) = after_num
            .strip_prefix(". ")
            .or_else(|| after_num.strip_prefix(") "))
        {
            return Some((ListKind::Numbered, indent, content));
        }
    }

    None
}

/// Parse inline Markdown formatting into normalized [`Run`]s.
pub fn parse_inline_markdown(input: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    parse_inline_rec(input, &TextFormat::default(), &mut runs);
    let mut p = ParagraphBlock {
        runs,
        ..Default::default()
    };
    p.normalize_runs();
    p.runs
}

fn parse_inline_rec(input: &str, base: &TextFormat, out: &mut Vec<Run>) {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut plain = String::new();

    let flush_plain = |plain: &mut String, out: &mut Vec<Run>| {
        if !plain.is_empty() {
            out.push(Run::styled(std::mem::take(plain), base.clone()));
        }
    };

    while i < bytes.len() {
        let rest = &input[i..];

        // Backslash escape
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_ch = input[i + 1..].chars().next().unwrap();
            if matches!(
                next_ch,
                '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-' | '.' | '!' | '~' | '|'
            ) {
                plain.push(next_ch);
                i += 1 + next_ch.len_utf8();
                continue;
            }
        }

        // Inline code: `...` or ``...``
        if bytes[i] == b'`' {
            let tick_count = rest.bytes().take_while(|&b| b == b'`').count();
            let delim = &rest[..tick_count];
            if let Some(close_rel) = rest[tick_count..].find(delim) {
                flush_plain(&mut plain, out);
                let mut code_text = &rest[tick_count..tick_count + close_rel];
                if tick_count >= 2 && code_text.starts_with(' ') && code_text.ends_with(' ') && code_text.len() >= 2 {
                    code_text = &code_text[1..code_text.len() - 1];
                }
                let mut fmt = base.clone();
                fmt.code = true;
                out.push(Run::styled(code_text.to_string(), fmt));
                i += tick_count + close_rel + tick_count;
                continue;
            }
        }

        // Link: [label](url)
        if bytes[i] == b'[' {
            if let Some((label, url, consumed)) = parse_inline_link(rest) {
                flush_plain(&mut plain, out);
                let mut fmt = base.clone();
                fmt.link = Some(url.to_string());
                parse_inline_rec(label, &fmt, out);
                i += consumed;
                continue;
            }
        }

        // Bold + Italic: ***...*** or ___...___
        if rest.starts_with("***") || rest.starts_with("___") {
            let delim = &rest[..3];
            if let Some(close_rel) = find_closing_delim(&rest[3..], delim) {
                if close_rel > 0 {
                    flush_plain(&mut plain, out);
                    let mut fmt = base.clone();
                    fmt.bold = true;
                    fmt.italic = true;
                    parse_inline_rec(&rest[3..3 + close_rel], &fmt, out);
                    i += 3 + close_rel + 3;
                    continue;
                }
            }
        }

        // Bold: **...** or __...__
        if rest.starts_with("**") || rest.starts_with("__") {
            let delim = &rest[..2];
            if let Some(close_rel) = find_closing_delim(&rest[2..], delim) {
                if close_rel > 0 {
                    flush_plain(&mut plain, out);
                    let mut fmt = base.clone();
                    fmt.bold = true;
                    parse_inline_rec(&rest[2..2 + close_rel], &fmt, out);
                    i += 2 + close_rel + 2;
                    continue;
                }
            }
        }

        // Strikethrough: ~~...~~
        if let Some(after_open) = rest.strip_prefix("~~") {
            if let Some(close_rel) = find_closing_delim(after_open, "~~") {
                if close_rel > 0 {
                    flush_plain(&mut plain, out);
                    let mut fmt = base.clone();
                    fmt.strikethrough = true;
                    parse_inline_rec(&after_open[..close_rel], &fmt, out);
                    i += 2 + close_rel + 2;
                    continue;
                }
            }
        }

        // Italic: *...* or _..._ (avoid snake_case intraword underscores)
        if bytes[i] == b'*' || bytes[i] == b'_' {
            let marker = bytes[i];
            let prev_alnum = i > 0 && input[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric());
            let next_space = rest.get(1..).and_then(|s| s.chars().next()).is_none_or(|c| c.is_whitespace());
            let intraword_underscore = marker == b'_' && prev_alnum;
            if !next_space && !intraword_underscore {
                let delim = if marker == b'*' { "*" } else { "_" };
                if let Some(close_rel) = find_closing_single(&rest[1..], marker) {
                    if close_rel > 0 {
                        flush_plain(&mut plain, out);
                        let mut fmt = base.clone();
                        fmt.italic = true;
                        parse_inline_rec(&rest[1..1 + close_rel], &fmt, out);
                        i += 1 + close_rel + delim.len();
                        continue;
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        plain.push(ch);
        i += ch.len_utf8();
    }

    flush_plain(&mut plain, out);
}

fn find_closing_delim(s: &str, delim: &str) -> Option<usize> {
    let mut offset = 0usize;
    while let Some(pos) = s[offset..].find(delim) {
        let abs = offset + pos;
        if abs > 0 && s.as_bytes()[abs - 1] == b'\\' {
            offset = abs + delim.len();
            continue;
        }
        return Some(abs);
    }
    None
}

fn find_closing_single(s: &str, marker: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        if bytes[idx] == b'\\' && idx + 1 < bytes.len() {
            idx += 2;
            continue;
        }
        if bytes[idx] == marker {
            // Skip double markers like ** inside *...*
            if idx + 1 < bytes.len() && bytes[idx + 1] == marker {
                idx += 2;
                continue;
            }
            // Don't close on whitespace before marker or intraword underscore
            let prev_ws = idx > 0 && s[..idx].chars().next_back().is_some_and(|c| c.is_whitespace());
            let next_alnum = marker == b'_'
                && idx + 1 < bytes.len()
                && s[idx + 1..].chars().next().is_some_and(|c| c.is_alphanumeric());
            if !prev_ws && !next_alnum {
                return Some(idx);
            }
        }
        idx += 1;
    }
    None
}

fn parse_inline_link(s: &str) -> Option<(&str, &str, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut close_bracket = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'[' {
            depth += 1;
        } else if bytes[i] == b']' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                close_bracket = Some(i);
                break;
            }
        }
        i += 1;
    }
    let cb = close_bracket?;
    if bytes.get(cb + 1) != Some(&b'(') {
        return None;
    }
    let mut paren_depth = 0usize;
    let mut close_paren = None;
    let mut j = cb + 1;
    while j < bytes.len() {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
        }
        if bytes[j] == b'(' {
            paren_depth += 1;
        } else if bytes[j] == b')' {
            paren_depth = paren_depth.saturating_sub(1);
            if paren_depth == 0 {
                close_paren = Some(j);
                break;
            }
        }
        j += 1;
    }
    let cp = close_paren?;
    let label = &s[1..cb];
    let url = s[cb + 2..cp].trim();
    if url.is_empty() {
        return None;
    }
    Some((label, url, cp + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_full_roundtrip() {
        let md = "\
# Main Title

## Section Two

Paragraph with **bold**, *italic*, ***both***, ~~strike~~, `code`, and [Wooly](https://example.com).

> Quoted wisdom

> [!NOTE]
> Important callout text

- Bullet one
  - Nested bullet
1. Step one
2. Step two
- [ ] Todo item
- [x] Done item

```rust
fn main() {
    println!(\"hi\");
}
```

---

| Name | Score | Notes |
| --- | :---: | ---: |
| Alice | 98 | Great |
| Bob | 85 | Solid |

![Diagram](diagram.png)
";
        let doc = from_markdown(md);

        // Headings
        assert_eq!(doc.blocks[0].as_paragraph().unwrap().style, BlockStyle::Heading1);
        assert_eq!(doc.blocks[0].plain_text(), "Main Title");
        assert_eq!(doc.blocks[1].as_paragraph().unwrap().style, BlockStyle::Heading2);

        // Inline formatting check
        let p2 = doc.blocks[2].as_paragraph().unwrap();
        assert!(p2.runs.iter().any(|r| r.text == "bold" && r.format.bold));
        assert!(p2.runs.iter().any(|r| r.text == "italic" && r.format.italic));
        assert!(p2.runs.iter().any(|r| r.text == "both" && r.format.bold && r.format.italic));
        assert!(p2.runs.iter().any(|r| r.text == "strike" && r.format.strikethrough));
        assert!(p2.runs.iter().any(|r| r.text == "code" && r.format.code));
        assert!(p2
            .runs
            .iter()
            .any(|r| r.text == "Wooly" && r.format.link.as_deref() == Some("https://example.com")));

        // Quote & Callout
        assert_eq!(doc.blocks[3].as_paragraph().unwrap().style, BlockStyle::Quote);
        assert_eq!(doc.blocks[4].as_paragraph().unwrap().style, BlockStyle::Callout);
        assert_eq!(doc.blocks[4].plain_text(), "Important callout text");

        // Lists
        assert_eq!(doc.blocks[5].as_paragraph().unwrap().list, ListKind::Bullet);
        assert_eq!(doc.blocks[6].as_paragraph().unwrap().indent, 1);
        assert_eq!(doc.blocks[7].as_paragraph().unwrap().list, ListKind::Numbered);
        assert_eq!(
            doc.blocks[9].as_paragraph().unwrap().list,
            ListKind::Checklist { checked: false }
        );
        assert_eq!(
            doc.blocks[10].as_paragraph().unwrap().list,
            ListKind::Checklist { checked: true }
        );

        // Code block
        let code_p = doc.blocks[11].as_paragraph().unwrap();
        assert_eq!(code_p.style, BlockStyle::CodeBlock);
        assert_eq!(code_p.code_language, "rust");
        assert!(code_p.plain_text().contains("println!"));

        // HR, Table, Image
        assert!(matches!(doc.blocks[12], Block::HorizontalRule));
        match &doc.blocks[13] {
            Block::Table(t) => {
                assert_eq!(t.num_rows(), 3);
                assert_eq!(t.num_cols(), 3);
                assert_eq!(t.rows[0][1].align, TextAlign::Center);
                assert_eq!(t.rows[0][2].align, TextAlign::Right);
                assert_eq!(t.rows[1][0].text, "Alice");
            }
            _ => panic!("expected table"),
        }
        match &doc.blocks[14] {
            Block::Image(img) => {
                assert_eq!(img.caption, "Diagram");
                assert_eq!(img.image_id, "diagram.png");
            }
            _ => panic!("expected image"),
        }

        // Export and re-import should preserve structure
        let exported = to_markdown(&doc);
        let reparsed = from_markdown(&exported);
        assert_eq!(reparsed.blocks.len(), doc.blocks.len());
        assert_eq!(reparsed.blocks[2], doc.blocks[2]);
        assert_eq!(reparsed.blocks[11].plain_text(), doc.blocks[11].plain_text());
        assert_eq!(reparsed.blocks[13], doc.blocks[13]);
    }
}
