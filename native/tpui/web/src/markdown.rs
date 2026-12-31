//! Cached Markdown parser and desktop-parity renderer for TPUI Web.
//!
//! Parses headings, paragraphs (bold, italic, inline code pills), fenced code blocks with syntax
//! tinting, Markdown tables, bullet/numbered lists, and unified diffs. Parsed documents are cached
//! by content hash and byte length with a bounded LRU-style table so idle/scroll/hover frames
//! never re-parse unchanged messages.

use crate::fonts::{Weight, mono_font, ui_font};
use crate::icons::{Icon, paint_icon};
use crate::theme::Palette;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineSpan {
    Plain(String),
    Bold(String),
    Italic(String),
    Code(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    Paragraph(Vec<InlineSpan>),
    BulletList(Vec<Vec<InlineSpan>>),
    OrderedList(Vec<(String, Vec<InlineSpan>)>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

#[derive(Clone, Debug)]
pub struct ParsedMarkdown {
    pub blocks: Vec<MdBlock>,
}

/// Bounded cache of parsed Markdown documents keyed by `(byte_len, fnv64_hash)`.
#[derive(Default)]
pub struct MarkdownCache {
    entries: HashMap<(usize, u64), Arc<ParsedMarkdown>>,
    order: Vec<(usize, u64)>,
    pub hits: u64,
    pub misses: u64,
}

impl MarkdownCache {
    pub fn get_or_parse(&mut self, text: &str) -> Arc<ParsedMarkdown> {
        let key = (text.len(), fnv1a_64(text.as_bytes()));
        if let Some(doc) = self.entries.get(&key) {
            self.hits += 1;
            return Arc::clone(doc);
        }
        self.misses += 1;
        let parsed = Arc::new(ParsedMarkdown {
            blocks: parse_markdown(text),
        });
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            let remove_count = MAX_CACHE_ENTRIES / 4;
            for old_key in self.order.drain(..remove_count.min(self.order.len())) {
                self.entries.remove(&old_key);
            }
        }
        self.entries.insert(key, Arc::clone(&parsed));
        self.order.push(key);
        parsed
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Parses a subset of GitHub-flavored Markdown used in agent replies.
pub fn parse_markdown(input: &str) -> Vec<MdBlock> {
    let lines: Vec<&str> = input.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_owned();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        // Heading
        if let Some((level, content)) = parse_heading(trimmed) {
            blocks.push(MdBlock::Heading {
                level,
                spans: parse_inline(content),
            });
            i += 1;
            continue;
        }

        // Pipe table (header + separator row)
        if trimmed.contains('|')
            && i + 1 < lines.len()
            && is_table_separator(lines[i + 1].trim())
        {
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row_line = lines[i].trim();
                if row_line.is_empty() || !row_line.contains('|') {
                    break;
                }
                rows.push(split_table_row(row_line));
                i += 1;
            }
            blocks.push(MdBlock::Table { headers, rows });
            continue;
        }

        // Unordered bullet list
        if is_bullet_line(trimmed) {
            let mut items = Vec::new();
            while i < lines.len() {
                let cur = lines[i].trim();
                if let Some(item) = cur
                    .strip_prefix("- ")
                    .or_else(|| cur.strip_prefix("* "))
                    .or_else(|| cur.strip_prefix("• "))
                {
                    items.push(parse_inline(item.trim()));
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::BulletList(items));
            continue;
        }

        // Ordered list
        if let Some((num, _)) = split_ordered_item(trimmed) {
            let _ = num;
            let mut items = Vec::new();
            while i < lines.len() {
                let cur = lines[i].trim();
                if let Some((marker, rest)) = split_ordered_item(cur) {
                    items.push((marker.to_owned(), parse_inline(rest)));
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::OrderedList(items));
            continue;
        }

        // Paragraph (coalesce contiguous plain lines)
        let mut para = Vec::new();
        while i < lines.len() {
            let cur = lines[i].trim();
            if cur.is_empty()
                || cur.starts_with("```")
                || parse_heading(cur).is_some()
                || is_bullet_line(cur)
                || split_ordered_item(cur).is_some()
                || (cur.contains('|')
                    && i + 1 < lines.len()
                    && is_table_separator(lines[i + 1].trim()))
            {
                break;
            }
            para.push(cur);
            i += 1;
        }
        if !para.is_empty() {
            blocks.push(MdBlock::Paragraph(parse_inline(&para.join(" "))));
        }
    }

    blocks
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=3).contains(&hashes) {
        let rest = line[hashes..].strip_prefix(' ')?;
        Some((hashes as u8, rest.trim()))
    } else {
        None
    }
}

fn is_bullet_line(line: &str) -> bool {
    line.starts_with("- ") || line.starts_with("* ") || line.starts_with("• ")
}

fn split_ordered_item(line: &str) -> Option<(&str, &str)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let after = &line[digits..];
    let rest = after.strip_prefix(". ")?;
    Some((&line[..digits + 1], rest.trim()))
}

fn is_table_separator(line: &str) -> bool {
    let stripped = line.trim().trim_matches('|');
    if stripped.is_empty() {
        return false;
    }
    stripped.split('|').all(|cell| {
        let c = cell.trim();
        !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':')) && c.contains('-')
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_owned())
        .collect()
}

pub fn parse_inline(text: &str) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    let flush_plain = |buf: &mut String, spans: &mut Vec<InlineSpan>| {
        if !buf.is_empty() {
            spans.push(InlineSpan::Plain(std::mem::take(buf)));
        }
    };

    while i < bytes.len() {
        // Inline code: `...`
        if bytes[i] == b'`'
            && let Some(end_rel) = text[i + 1..].find('`')
        {
            flush_plain(&mut buf, &mut spans);
            let code = &text[i + 1..i + 1 + end_rel];
            if !code.is_empty() {
                spans.push(InlineSpan::Code(code.to_owned()));
            }
            i = i + 2 + end_rel;
            continue;
        }
        // Bold: **...**
        if bytes[i..].starts_with(b"**")
            && let Some(end_rel) = text[i + 2..].find("**")
            && end_rel > 0
        {
            flush_plain(&mut buf, &mut spans);
            spans.push(InlineSpan::Bold(text[i + 2..i + 2 + end_rel].to_owned()));
            i = i + 4 + end_rel;
            continue;
        }
        // Italic: *...*
        if bytes[i] == b'*'
            && !bytes[i..].starts_with(b"**")
            && let Some(end_rel) = text[i + 1..].find('*')
            && end_rel > 0
        {
            flush_plain(&mut buf, &mut spans);
            spans.push(InlineSpan::Italic(text[i + 1..i + 1 + end_rel].to_owned()));
            i = i + 2 + end_rel;
            continue;
        }

        let ch = text[i..].chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
    }

    flush_plain(&mut buf, &mut spans);
    spans
}

/// Renders a parsed Markdown document cleanly onto `surface0` (desktop TPUI prose styling).
pub fn render_markdown(
    ui: &mut Ui,
    palette: Palette,
    doc: &ParsedMarkdown,
    text_color: Color32,
    font_size: f32,
) {
    let max_width = ui.available_width().max(40.0);
    for (idx, block) in doc.blocks.iter().enumerate() {
        if idx > 0 {
            let gap = match block {
                MdBlock::Heading { .. } => 12.0,
                MdBlock::CodeBlock { .. } | MdBlock::Table { .. } => 10.0,
                _ => 8.0,
            };
            ui.add_space(gap);
        }
        match block {
            MdBlock::Heading { level, spans } => {
                let size = match level {
                    1 => font_size + 4.0,
                    2 => font_size + 2.0,
                    _ => font_size + 1.0,
                };
                let job = build_inline_job(spans, palette, text_color, size, Weight::SemiBold, max_width);
                ui.add(egui::Label::new(job).selectable(true));
            }
            MdBlock::Paragraph(spans) => {
                let job = build_inline_job(spans, palette, text_color, font_size, Weight::Regular, max_width);
                ui.add(egui::Label::new(job).selectable(true));
            }
            MdBlock::BulletList(items) => {
                for (row_i, item) in items.iter().enumerate() {
                    if row_i > 0 {
                        ui.add_space(4.0);
                    }
                    ui.horizontal_top(|ui| {
                        ui.add_space(6.0);
                        let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(10.0, font_size * 1.4), Sense::hover());
                        ui.painter().circle_filled(
                            Pos2::new(dot_rect.center().x, dot_rect.top() + font_size * 0.65),
                            2.1,
                            palette.foreground_muted,
                        );
                        let item_w = (ui.available_width()).max(40.0);
                        let job = build_inline_job(item, palette, text_color, font_size, Weight::Regular, item_w);
                        ui.add(egui::Label::new(job).selectable(true));
                    });
                }
            }
            MdBlock::OrderedList(items) => {
                for (row_i, (marker, item)) in items.iter().enumerate() {
                    if row_i > 0 {
                        ui.add_space(4.0);
                    }
                    ui.horizontal_top(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(marker)
                                .font(ui_font(Weight::Medium, font_size))
                                .color(palette.foreground_muted),
                        );
                        let item_w = (ui.available_width()).max(40.0);
                        let job = build_inline_job(item, palette, text_color, font_size, Weight::Regular, item_w);
                        ui.add(egui::Label::new(job).selectable(true));
                    });
                }
            }
            MdBlock::CodeBlock { lang, code } => {
                render_code_block(ui, palette, lang, code);
            }
            MdBlock::Table { headers, rows } => {
                render_table(ui, palette, headers, rows, font_size);
            }
        }
    }
}

fn build_inline_job(
    spans: &[InlineSpan],
    palette: Palette,
    base_color: Color32,
    font_size: f32,
    base_weight: Weight,
    wrap_width: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let line_height = Some((font_size * 1.48).round());

    for span in spans {
        match span {
            InlineSpan::Plain(s) => {
                let mut fmt = TextFormat::simple(ui_font(base_weight, font_size), base_color);
                fmt.line_height = line_height;
                job.append(s, 0.0, fmt);
            }
            InlineSpan::Bold(s) => {
                let mut fmt = TextFormat::simple(ui_font(Weight::SemiBold, font_size), base_color);
                fmt.line_height = line_height;
                job.append(s, 0.0, fmt);
            }
            InlineSpan::Italic(s) => {
                let mut fmt = TextFormat::simple(ui_font(base_weight, font_size), base_color);
                fmt.italics = true;
                fmt.line_height = line_height;
                job.append(s, 0.0, fmt);
            }
            InlineSpan::Code(s) => {
                let mut fmt = TextFormat::simple(mono_font((font_size - 1.5).max(11.0)), palette.foreground);
                fmt.background = palette.surface2;
                fmt.line_height = line_height;
                job.append(&format!(" {s} "), 0.0, fmt);
            }
        }
    }
    job
}

/// Renders a desktop-style fenced code card (`surface1` fill, `1px` border, `8px` radius,
/// language header strip + Copy icon button, syntax-highlighted JetBrains Mono body).
pub fn render_code_block(ui: &mut Ui, palette: Palette, lang: &str, code: &str) {
    let is_diff = lang.eq_ignore_ascii_case("diff");
    Frame::new()
        .fill(palette.surface1)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Header strip
            let header_h = 30.0;
            let (header_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), header_h), Sense::hover());
            let label = if lang.is_empty() { "code" } else { lang };
            ui.painter().text(
                Pos2::new(header_rect.left() + 12.0, header_rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                ui_font(Weight::Medium, 11.5),
                palette.foreground_muted,
            );
            // Copy button
            let copy_rect = Rect::from_center_size(
                Pos2::new(header_rect.right() - 18.0, header_rect.center().y),
                Vec2::splat(22.0),
            );
            let copy_resp = ui
                .interact(copy_rect, ui.scope_id().with(("copy_code", code.len(), lang)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            copy_resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Copy code"));
            if copy_resp.hovered() {
                ui.painter()
                    .rect_filled(copy_rect, CornerRadius::same(4), palette.hover_fill());
            }
            paint_icon(
                ui.painter(),
                Icon::Copy,
                copy_rect.center(),
                13.0,
                if copy_resp.hovered() {
                    palette.foreground
                } else {
                    palette.foreground_muted
                },
            );
            if copy_resp.clicked() {
                ui.ctx().copy_text(code.to_owned());
            }
            ui.painter().hline(
                header_rect.x_range(),
                header_rect.bottom(),
                Stroke::new(1.0, palette.border),
            );

            // Code body
            if is_diff {
                render_diff_block(ui, palette, code);
            } else {
                Frame::new()
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        let job = highlight_code_job(code, palette, 12.0, ui.available_width());
                        ui.add(egui::Label::new(job).selectable(true));
                    });
            }
        });
}

/// Renders a clean desktop-style Markdown table inside a rounded `1px`-bordered card.
fn render_table(ui: &mut Ui, palette: Palette, headers: &[String], rows: &[Vec<String>], font_size: f32) {
    let cols = headers.len().max(1);
    Frame::new()
        .fill(palette.surface0)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            let total_w = ui.available_width().min(540.0).max(240.0);
            ui.set_width(total_w);
            let col_w = (total_w - 24.0) / cols as f32;

            // Header row
            let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 32.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_rect,
                CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 },
                palette.surface1,
            );
            for (c, cell) in headers.iter().enumerate() {
                let x = hdr_rect.left() + 12.0 + c as f32 * col_w;
                ui.painter().text(
                    Pos2::new(x, hdr_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    cell,
                    ui_font(Weight::SemiBold, font_size - 0.5),
                    palette.foreground,
                );
            }
            ui.painter()
                .hline(hdr_rect.x_range(), hdr_rect.bottom(), Stroke::new(1.0, palette.border));

            // Data rows
            for (r_idx, row) in rows.iter().enumerate() {
                let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 30.0), Sense::hover());
                for (c, cell) in row.iter().take(cols).enumerate() {
                    let x = row_rect.left() + 12.0 + c as f32 * col_w;
                    ui.painter().text(
                        Pos2::new(x, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        cell,
                        ui_font(Weight::Regular, font_size - 0.5),
                        palette.foreground,
                    );
                }
                if r_idx + 1 < rows.len() {
                    ui.painter().hline(
                        row_rect.x_range(),
                        row_rect.bottom(),
                        Stroke::new(1.0, palette.border),
                    );
                }
            }
        });
}

/// Renders unified diff lines (`+`, `-`, context) with exact desktop green/red row highlights.
pub fn render_diff_block(ui: &mut Ui, palette: Palette, text: &str) {
    let width = ui.available_width().max(80.0);
    let line_h = 19.0;
    let font = mono_font(11.5);
    ui.spacing_mut().item_spacing.y = 0.0;
    for line in text.lines() {
        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
            (Some(palette.diff_add_bg), palette.diff_add_text)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (Some(palette.diff_del_bg), palette.diff_del_text)
        } else if line.starts_with("@@") {
            (Some(palette.surface2), palette.foreground_muted)
        } else {
            (None, palette.foreground)
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, line_h), Sense::hover());
        if let Some(fill) = bg {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        }
        ui.painter().text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            line,
            font.clone(),
            fg,
        );
    }
}

/// Counts `(added, removed)` lines in a diff-like output snippet.
pub fn count_diff_lines(text: &str) -> (usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    for line in text.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            removed += 1;
        }
    }
    (added, removed)
}

/// Lightweight deterministic syntax highlighter for code blocks (TS/JS/Rust/Shell/JSON).
fn highlight_code_job(code: &str, palette: Palette, size: f32, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width.max(40.0);
    let font = mono_font(size);
    let lh = Some((size * 1.5).round());

    let push = |job: &mut LayoutJob, text: &str, color: Color32| {
        let mut fmt = TextFormat::simple(font.clone(), color);
        fmt.line_height = lh;
        job.append(text, 0.0, fmt);
    };

    for (line_idx, line) in code.lines().enumerate() {
        if line_idx > 0 {
            push(&mut job, "\n", palette.foreground);
        }
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            // Line comment `//` or `# `
            if bytes[i..].starts_with(b"//") || (i == 0 && bytes[i] == b'#') {
                push(&mut job, &line[i..], palette.syn_comment);
                break;
            }
            // String literal
            if matches!(bytes[i], b'"' | b'\'' | b'`') {
                let quote = bytes[i];
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                push(&mut job, &line[start..i], palette.syn_string);
                continue;
            }
            // Number
            if bytes[i].is_ascii_digit()
                && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_') {
                    i += 1;
                }
                push(&mut job, &line[start..i], palette.syn_number);
                continue;
            }
            // Identifier / keyword / type
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &line[start..i];
                let color = if is_keyword(word) {
                    palette.syn_keyword
                } else if word.chars().next().is_some_and(char::is_uppercase) {
                    palette.syn_type
                } else if i < bytes.len() && bytes[i] == b'(' {
                    palette.syn_fn
                } else {
                    palette.foreground
                };
                push(&mut job, word, color);
                continue;
            }
            // Punctuation / whitespace
            let ch = line[i..].chars().next().unwrap();
            let end = i + ch.len_utf8();
            push(&mut job, &line[i..end], palette.foreground);
            i = end;
        }
    }
    job
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "export"
            | "import"
            | "from"
            | "function"
            | "const"
            | "let"
            | "var"
            | "return"
            | "if"
            | "else"
            | "for"
            | "while"
            | "match"
            | "pub"
            | "fn"
            | "struct"
            | "enum"
            | "impl"
            | "use"
            | "async"
            | "await"
            | "true"
            | "false"
            | "null"
            | "undefined"
            | "type"
            | "interface"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_inline_markup_code_blocks_lists_and_tables() {
        let md = "\
## Summary

Updated `src/total.ts` to **round once** instead of *per item*.

- Keeps exact cents
- Matches receipt

```ts
export function total(sum: number) {
  return Math.round(sum);
}
```

| Case | Cart | Receipt |
| --- | --- | --- |
| 15% off | 8.62 | 8.62 |
";
        let blocks = parse_markdown(md);
        assert!(matches!(blocks[0], MdBlock::Heading { level: 2, .. }));
        assert!(matches!(blocks[1], MdBlock::Paragraph(ref s) if s.iter().any(|x| matches!(x, InlineSpan::Code(c) if c == "src/total.ts"))));
        assert!(matches!(blocks[2], MdBlock::BulletList(ref items) if items.len() == 2));
        assert!(matches!(blocks[3], MdBlock::CodeBlock { ref lang, .. } if lang == "ts"));
        assert!(matches!(blocks[4], MdBlock::Table { ref headers, ref rows } if headers.len() == 3 && rows.len() == 1));
    }

    #[test]
    fn markdown_cache_records_hits_and_bounds_size() {
        let mut cache = MarkdownCache::default();
        let a = cache.get_or_parse("Hello **world**");
        let b = cache.get_or_parse("Hello **world**");
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(cache.misses, 1);
        assert_eq!(cache.hits, 1);

        // Changing input produces a fresh parse.
        let c = cache.get_or_parse("Hello `world`");
        assert!(!Arc::ptr_eq(&a, &c));
        assert_eq!(cache.misses, 2);

        // Bound check: never grows past MAX_CACHE_ENTRIES.
        for i in 0..(MAX_CACHE_ENTRIES + 40) {
            let _ = cache.get_or_parse(&format!("entry {i}"));
        }
        assert!(cache.len() <= MAX_CACHE_ENTRIES);
    }
}
