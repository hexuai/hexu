use crate::highlight::{LineHighlighter, append_line, is_ready, prepare};
use crate::icons::Icon;
use crate::session::kept_scroll;
use crate::theme::Palette;
use crate::ui::find;
use crate::ui::widgets::{
    copy_button, hairline, hover_fill, paint_edge_fade, paint_icon, titled_block, tooltip,
};
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Galley, Layout, Margin, Rect, Response, Sense,
    Stroke, StrokeKind, TextFormat, Ui, UiBuilder, Vec2, pos2,
    text::{ByteIndex, LayoutJob, LayoutSection},
    vec2,
};
use fastframe_fonts::Weight;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use std::sync::Arc;

/// Fixed line count per cached `Galley` chunk for large code blocks (> 64 lines).
const CODE_CHUNK_LINES: usize = 64;

#[derive(Clone, Debug)]
struct CodeChunk {
    job: LayoutJob,
    galley_key: Option<(u32, u32)>,
    galley: Option<Arc<Galley>>,
    height: f32,
    width: f32,
    text_range: Range<usize>,
}

/// The finished lines of a code block in the colours of its language. While the block is being
/// written, only what was added since has to be highlighted. For blocks longer than
/// `CODE_CHUNK_LINES`, completed chunks are shaped once into independent `Arc<Galley>`s and
/// vertically culled during rendering, keeping streaming deltas O(1).
#[derive(Clone, Debug)]
struct CodeLines {
    key: LayoutCacheKey,
    /// After the last of the lines.
    highlighter: Option<LineHighlighter>,
    /// Completed `CODE_CHUNK_LINES`-line chunks (empty while the block has <= 64 lines).
    chunks: Vec<CodeChunk>,
    /// Maximum rendered width across all completed chunks.
    max_chunk_width: f32,
    /// Finished lines of the current tail chunk (up to and including their `\n` separator).
    job: LayoutJob,
    /// Number of finished lines currently in `job` (`0..CODE_CHUNK_LINES`).
    tail_lines: usize,
    /// Total prefix byte length of `code` already highlighted into `chunks` + `job`.
    consumed: usize,
}

impl CodeLines {
    fn new(lang: &str, key: LayoutCacheKey) -> Self {
        Self {
            key,
            highlighter: LineHighlighter::new(lang),
            chunks: Vec::new(),
            max_chunk_width: 0.0,
            job: LayoutJob::default(),
            tail_lines: 0,
            consumed: 0,
        }
    }

    /// Highlights any newly completed lines in `code` and returns the tail `LayoutJob` (which is
    /// the entire block while `chunks` is empty).
    fn advance(&mut self, code: &str, p: &Palette, font_size: f32) -> LayoutJob {
        let format = TextFormat {
            font_id: FontId::new(font_size, FontFamily::Monospace),
            color: p.foreground,
            line_height: Some(line_height(font_size, 1.45)),
            ..Default::default()
        };
        let mut rest = &code[self.consumed..];
        while let Some((line, after)) = rest.split_once('\n') {
            let spans = self.highlighter.as_mut().map(|h| h.next_line(line));
            if self.tail_lines + 1 == CODE_CHUNK_LINES {
                // Finish this 64-line chunk without a trailing '\n' so stacked chunks have exact
                // 64 * line_height geometry with zero blank separator row.
                let chunk_start = self.consumed - self.job.text.len();
                append_line(&mut self.job, line, &spans.unwrap_or_default(), &format, p);
                let chunk_end = self.consumed + line.len() + 1;
                let finished = std::mem::take(&mut self.job);
                self.chunks.push(CodeChunk {
                    job: finished,
                    galley_key: None,
                    galley: None,
                    height: 0.0,
                    width: 0.0,
                    text_range: chunk_start..chunk_end,
                });
                self.tail_lines = 0;
            } else {
                append_line(&mut self.job, line, &spans.unwrap_or_default(), &format, p);
                self.job.append("\n", 0.0, format.clone());
                self.tail_lines += 1;
            }
            self.consumed += line.len() + 1;
            rest = after;
        }
        let mut job = self.job.clone();
        let spans = self.highlighter.clone().map(|mut h| h.next_line(rest));
        append_line(&mut job, rest, &spans.unwrap_or_default(), &format, p);
        job
    }

    /// Lays out `code`, which starts with the lines so far. The last line can still go on, so it is
    /// not kept.
    fn job(&mut self, code: &str, p: &Palette, font_size: f32) -> LayoutJob {
        self.advance(code, p, font_size)
    }

    fn matches_prefix(&self, code: &str) -> bool {
        if self.consumed > code.len() || !code.is_char_boundary(self.consumed) {
            return false;
        }
        if self.chunks.is_empty() {
            code.starts_with(&self.job.text)
        } else {
            let tail_start = self.consumed - self.job.text.len();
            code[tail_start..self.consumed] == self.job.text
                && self.chunks.last().is_none_or(|c| {
                    code.get(c.text_range.start..c.text_range.end.saturating_sub(1))
                        .is_some_and(|s| s == c.job.text)
                })
        }
    }
}

fn highlight_code_job(code: &str, lang: &str, p: &Palette, font_size: f32) -> LayoutJob {
    CodeLines::new(lang, LayoutCacheKey::new(p, font_size)).job(code, p, font_size)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutCacheKey {
    dark: bool,
    surface0: Color32,
    foreground: Color32,
    accent: Color32,
    font_size_bits: u32,
}

impl LayoutCacheKey {
    fn new(p: &Palette, font_size: f32) -> Self {
        Self {
            dark: p.dark,
            surface0: p.surface0,
            foreground: p.foreground,
            accent: p.accent_bright,
            font_size_bits: font_size.to_bits(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GalleyCacheKey {
    layout: LayoutCacheKey,
    wrap_width_px: u32,
    ppp_bits: u32,
    atlas_resets: u32,
}

/// Caches both the built `LayoutJob` and the shaped `Arc<Galley>` per block.
/// Steady-state frames perform zero allocations and zero font shaping.
#[derive(Clone, Debug, Default)]
pub struct CachedJob {
    job_key: Option<LayoutCacheKey>,
    job: Option<Arc<LayoutJob>>,
    galley_key: Option<GalleyCacheKey>,
    galley: Option<Arc<Galley>>,
    /// Holds code without colours, as its grammar was not ready.
    plain: bool,
    /// Whether code is being added, so that its finished lines are worth keeping.
    grows: bool,
    lines: Option<Box<CodeLines>>,
}

impl CachedJob {
    /// Ensures `lines` and the tail `galley` are up to date for `code`, returning the tail galley.
    /// For blocks > `CODE_CHUNK_LINES`, completed chunks live in `self.lines.chunks` and are shaped
    /// once and culled during rendering.
    fn code_galley(&mut self, ui: &Ui, p: &Palette, size: f32, lang: &str, code: &str) -> Arc<Galley> {
        if self.job.is_none() || self.plain {
            let plain = !is_ready(lang, code, ui.ctx());
            if self.plain != plain {
                *self = Self { plain, grows: self.grows, ..Self::default() };
            }
        }
        let lang = if self.plain { "" } else { lang };
        let key = LayoutCacheKey::new(p, size);
        let mut lines = self.lines.take();
        let galley = self.get_or_build_galley(ui, p, size, f32::INFINITY, || {
            let kept = lines.take().filter(|l| l.key == key && l.matches_prefix(code));
            let mut now = kept.unwrap_or_else(|| Box::new(CodeLines::new(lang, key)));
            let job = now.advance(code, p, size);
            lines = Some(now);
            job
        });
        // Keep `lines` while growing OR when the block is split into multiple chunks.
        let keep_chunks = lines.as_ref().is_some_and(|l| !l.chunks.is_empty());
        self.lines = lines.filter(|_| self.grows || keep_chunks);
        galley
    }

    /// Takes over what still holds after code was added to the block that had the cache `old`.
    fn grow_from(&mut self, old: Self) {
        *self = Self { plain: old.plain, grows: true, lines: old.lines, ..Self::default() };
    }

    fn get_or_build_galley(
        &mut self,
        ui: &Ui,
        p: &Palette,
        font_size: f32,
        max_width: f32,
        build: impl FnOnce() -> LayoutJob,
    ) -> Arc<Galley> {
        let layout_key = LayoutCacheKey::new(p, font_size);
        let max_width = max_width.max(24.0);
        let (ppp_bits, atlas_resets) = crate::ui::widgets::frame_render_metrics(ui.ctx());
        let gkey = GalleyCacheKey {
            layout: layout_key,
            wrap_width_px: if max_width.is_finite() {
                max_width.round() as u32
            } else {
                u32::MAX
            },
            ppp_bits,
            atlas_resets,
        };

        if self.galley_key == Some(gkey)
            && let Some(ref g) = self.galley
        {
            return Arc::clone(g);
        }

        if self.job_key != Some(layout_key) || self.job.is_none() {
            self.job = Some(Arc::new(build()));
            self.job_key = Some(layout_key);
        }

        let mut job = (**self.job.as_ref().expect("job initialized")).clone();
        job.wrap.max_width = max_width;
        job.wrap.break_anywhere = false;

        let mut galley = ui.painter().layout_job(job);
        if let Some(job) = without_fill_at_wraps(&galley) {
            galley = ui.painter().layout_job(job);
        }
        align_filled_rows(&mut galley);
        self.galley_key = Some(gkey);
        self.galley = Some(Arc::clone(&galley));
        galley
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Italic(String),
    BoldItalic(String),
    Strikethrough(String),
    Code(String),
    Link { label: String, url: String },
}

impl InlineSpan {
    fn text(&self) -> &str {
        match self {
            Self::Text(t)
            | Self::Bold(t)
            | Self::Italic(t)
            | Self::BoldItalic(t)
            | Self::Strikethrough(t)
            | Self::Code(t) => t,
            Self::Link { label, .. } => label,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMarker {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Debug)]
pub struct TableCell {
    spans: Vec<InlineSpan>,
    cache: CachedJob,
    natural_width: Option<(LayoutCacheKey, f32)>,
}

impl TableCell {
    pub fn new(spans: Vec<InlineSpan>) -> Self {
        Self {
            spans,
            cache: CachedJob::default(),
            natural_width: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum BlockKind {
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    Paragraph {
        spans: Vec<InlineSpan>,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Image {
        alt: String,
        src: String,
    },
    ListItem {
        /// Lists around this item, itself included.
        depth: u8,
        /// Whether this is the first item of its list.
        opens_list: bool,
        marker: ListMarker,
        spans: Vec<InlineSpan>,
    },
    Table {
        alignments: Vec<Alignment>,
        /// Whether the first row is a header.
        has_header: bool,
        rows: Vec<Vec<TableCell>>,
    },
    Rule,
}

#[derive(Clone, Debug, Default)]
struct TableCache {
    natural_key: Option<LayoutCacheKey>,
    measured_rows: usize,
    natural_cols: Vec<f32>,
    layout_key: Option<(LayoutCacheKey, u32, u32, u32)>,
    widths: Vec<f32>,
    row_heights: Vec<f32>,
}

#[derive(Clone, Debug)]
struct MdBlock {
    kind: BlockKind,
    /// Left offset in ems, from the lists around the block.
    indent: f32,
    quoted: bool,
    cache: CachedJob,
    table_cache: Option<Box<TableCache>>,
    /// Height when last drawn, or 0 before the first time.
    height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockGapKind {
    Rule,
    Heading,
    ListItem { depth: u8, opens_list: bool },
    Other,
}

impl BlockGapKind {
    const fn of(kind: &BlockKind) -> Self {
        match kind {
            BlockKind::Rule => Self::Rule,
            BlockKind::Heading { .. } => Self::Heading,
            BlockKind::ListItem {
                depth, opens_list, ..
            } => Self::ListItem {
                depth: *depth,
                opens_list: *opens_list,
            },
            _ => Self::Other,
        }
    }
}

/// Space above a block that follows `prev` (stack-only, zero heap allocation).
fn gap_between_kinds(prev: (BlockGapKind, f32), block: (BlockGapKind, f32)) -> f32 {
    match (prev.0, block.0) {
        (_, BlockGapKind::Rule) | (BlockGapKind::Rule, _) => 16.0,
        (_, BlockGapKind::Heading) => 20.0,
        (BlockGapKind::Heading, _) => 8.0,
        (
            BlockGapKind::ListItem { .. },
            BlockGapKind::ListItem {
                opens_list: true,
                depth: 1,
            },
        ) => 12.0,
        (_, BlockGapKind::ListItem { depth, .. }) if prev.1 > 0.0 && depth >= 1 => 4.0,
        (BlockGapKind::ListItem { .. }, _) if block.1 > 0.0 => 6.0,
        _ => 12.0,
    }
}

fn block_kind_eq(a: &BlockKind, b: &BlockKind) -> bool {
    match (a, b) {
        (
            BlockKind::Heading {
                level: l1,
                spans: s1,
            },
            BlockKind::Heading {
                level: l2,
                spans: s2,
            },
        ) => l1 == l2 && s1 == s2,
        (BlockKind::Paragraph { spans: s1 }, BlockKind::Paragraph { spans: s2 }) => s1 == s2,
        (
            BlockKind::CodeBlock { lang: l1, code: c1 },
            BlockKind::CodeBlock { lang: l2, code: c2 },
        ) => l1 == l2 && c1 == c2,
        (BlockKind::Image { alt: a1, src: s1 }, BlockKind::Image { alt: a2, src: s2 }) => {
            a1 == a2 && s1 == s2
        }
        (
            BlockKind::ListItem {
                depth: d1,
                opens_list: o1,
                marker: m1,
                spans: s1,
            },
            BlockKind::ListItem {
                depth: d2,
                opens_list: o2,
                marker: m2,
                spans: s2,
            },
        ) => d1 == d2 && o1 == o2 && m1 == m2 && s1 == s2,
        (
            BlockKind::Table {
                alignments: a1,
                has_header: h1,
                rows: r1,
            },
            BlockKind::Table {
                alignments: a2,
                has_header: h2,
                rows: r2,
            },
        ) => {
            a1 == a2
                && h1 == h2
                && r1.len() == r2.len()
                && r1.iter().zip(r2).all(|(row1, row2)| {
                    row1.len() == row2.len()
                        && row1
                            .iter()
                            .zip(row2)
                            .all(|(c1, c2)| c1.spans == c2.spans)
                })
        }
        (BlockKind::Rule, BlockKind::Rule) => true,
        _ => false,
    }
}

/// Text sizes and tint of a rendered document.
#[derive(Clone, Copy, Debug)]
pub struct MdStyle {
    pub font_size: f32,
    pub code_font_size: f32,
    pub muted: bool,
}

/// Incremental streaming state for an open top-level fenced code block or GFM table at the end
/// of `CachedMarkdown::blocks`, avoiding O(N) re-parses per streamed delta.
#[derive(Clone, Debug, Default)]
enum OpenTail {
    #[default]
    None,
    FencedCode {
        fence_char: u8,
        fence_len: usize,
        body_start: usize,
    },
    Table {
        header_prefix: String,
        settled_rows: usize,
        tail_start: usize,
    },
}

/// Pre-parsed markdown with per-block `LayoutJob` and `Galley` caching and height culling.
#[derive(Clone, Debug, Default)]
pub struct CachedMarkdown {
    pub source: String,
    blocks: Vec<MdBlock>,
    parsed_len: usize,
    settled: Settled,
    open: OpenTail,
}

/// Byte and block counts for a prefix that survives appends.
///
/// A closed top-level [CommonMark](https://spec.commonmark.org/0.31.2/#phase-1-block-structure)
/// block stays closed once the next block's opening lines are complete. Reference
/// definitions can change earlier blocks and require re-parsing the whole document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Settled {
    len: usize,
    blocks: usize,
}

impl CachedMarkdown {
    pub fn from_text(text: String) -> Self {
        let Parsed { blocks, settled, open, .. } = parse_markdown(&text, 0);
        Self { blocks, parsed_len: text.len(), source: text, settled, open }
    }

    pub fn append(&mut self, delta: &str) {
        self.source.push_str(delta);
    }

    /// Adds a block parsed from another format. The document must not have markdown source.
    pub fn push_block(&mut self, kind: BlockKind, quoted: bool) {
        let indent = if matches!(kind, BlockKind::ListItem { .. }) {
            LIST_INDENT_EMS
        } else {
            0.0
        };
        self.blocks.push(MdBlock::new(kind, indent, quoted));
    }

    /// The prose at the start without its markup, code, tables and images, cut at `max_chars`.
    pub fn excerpt(&self, max_chars: usize) -> String {
        let parsed;
        let blocks = if self.parsed_len == self.source.len() {
            &self.blocks
        } else {
            parsed = parse_markdown(&self.source, 0).blocks;
            &parsed
        };
        let mut out = String::new();
        for block in blocks {
            let (mark, spans) = match &block.kind {
                BlockKind::Heading { spans, .. } | BlockKind::Paragraph { spans } => ("", spans),
                BlockKind::ListItem { spans, .. } => ("• ", spans),
                _ => continue,
            };
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(mark);
            out.extend(spans.iter().map(InlineSpan::text));
            if let Some((end, _)) = out.char_indices().nth(max_chars) {
                out.truncate(end);
                out.truncate(out.trim_end().len());
                out.push('…');
                break;
            }
        }
        out
    }

    /// How often `needle`, folded by [`find::fold`], is in the text as it reads.
    pub fn count_matches(&mut self, needle: &[char]) -> usize {
        let mut scratch = String::new();
        self.count_matches_with(needle, &mut scratch)
    }

    /// Like [`Self::count_matches`], reusing `scratch` across blocks and rows to avoid allocations.
    pub fn count_matches_with(&mut self, needle: &[char], scratch: &mut String) -> usize {
        self.ensure_parsed();
        self.blocks
            .iter()
            .map(|block| block.count_matches_with(needle, scratch))
            .sum()
    }

    /// Fast-path append for an open top-level fenced code block (indent 0, no `\r`, no closing
    /// fence line in the touched lines). Returns `true` if handled in O(|delta|).
    fn try_append_open_fence(&mut self) -> bool {
        let OpenTail::FencedCode {
            fence_char,
            fence_len,
            body_start,
        } = self.open
        else {
            return false;
        };
        let delta = &self.source[self.parsed_len..];
        if delta.as_bytes().contains(&b'\r') {
            return false;
        }
        let line_start = self.source[body_start..self.parsed_len]
            .rfind('\n')
            .map_or(body_start, |i| body_start + i + 1);
        let touched = &self.source[line_start..];
        if touched.as_bytes().contains(&fence_char)
            && has_closing_fence_candidate(touched, fence_char, fence_len)
        {
            return false;
        }
        let Some(last_block) = self.blocks.last_mut() else {
            return false;
        };
        let BlockKind::CodeBlock { code, .. } = &mut last_block.kind else {
            return false;
        };
        let body = &self.source[body_start..];
        let new_len = effective_fence_body_len(body);
        if new_len < code.len() {
            code.truncate(new_len);
        } else if new_len > code.len() {
            code.push_str(&body[code.len()..new_len]);
        }
        last_block.cache.grows = true;
        last_block.cache.galley_key = None;
        last_block.cache.job_key = None;
        self.parsed_len = self.source.len();
        true
    }

    /// Fast-path append for an open top-level GFM table whose prefix rows are complete `\n`-ended
    /// rows. Parses only `header_prefix + source[tail_start..]` in O(|tail|).
    fn try_append_open_table(&mut self) -> bool {
        let OpenTail::Table {
            header_prefix,
            settled_rows,
            tail_start,
        } = &self.open
        else {
            return false;
        };
        let settled_rows = *settled_rows;
        let tail_start = *tail_start;
        let tail = &self.source[tail_start..];
        let mut frag = String::with_capacity(header_prefix.len() + tail.len());
        frag.push_str(header_prefix);
        frag.push_str(tail);
        let parsed = parse_markdown(&frag, 0);
        if parsed.has_definitions {
            return false;
        }
        let Some(first) = parsed.blocks.first() else {
            return false;
        };
        let Some(last_block) = self.blocks.last_mut() else {
            return false;
        };
        let (
            BlockKind::Table {
                alignments: cur_align,
                has_header: true,
                rows: cur_rows,
            },
            BlockKind::Table {
                alignments: new_align,
                has_header: true,
                rows: _,
            },
        ) = (&mut last_block.kind, &first.kind)
        else {
            return false;
        };
        if *cur_align != *new_align || cur_rows.len() < settled_rows {
            return false;
        }
        let mut parsed_blocks = parsed.blocks;
        let first_block = parsed_blocks.remove(0);
        let BlockKind::Table {
            rows: mut frag_rows,
            ..
        } = first_block.kind
        else {
            return false;
        };
        // Drop the synthetic header row (index 0) and splice only the tail rows after `settled_rows`.
        if frag_rows.is_empty() {
            return false;
        }
        frag_rows.remove(0);
        let old_tail = cur_rows.split_off(settled_rows);
        for (new_row, mut old_row) in frag_rows.iter_mut().zip(old_tail) {
            for (new_cell, old_cell) in new_row
                .iter_mut()
                .zip(old_row.iter_mut())
                .filter(|(n, o)| n.spans == o.spans)
            {
                new_cell.cache = std::mem::take(&mut old_cell.cache);
                new_cell.natural_width = old_cell.natural_width;
            }
        }
        cur_rows.append(&mut frag_rows);
        if let Some(tc) = last_block.table_cache.as_mut() {
            tc.measured_rows = tc.measured_rows.min(settled_rows);
            tc.row_heights.truncate(settled_rows);
        }
        if !parsed_blocks.is_empty() {
            // Table has ended and new blocks follow; advance settled state cleanly.
            let prefix_len = header_prefix.len();
            let extra_settled_len = parsed.settled.len.saturating_sub(prefix_len);
            let extra_settled_blocks = parsed.settled.blocks.saturating_sub(1);
            let table_block_idx = self.blocks.len() - 1;
            self.blocks.append(&mut parsed_blocks);
            if extra_settled_len > 0 {
                self.settled = Settled {
                    len: tail_start + extra_settled_len,
                    blocks: table_block_idx + 1 + extra_settled_blocks,
                };
            }
            self.open = rebase_open_tail(parsed.open, prefix_len, tail_start);
        } else if let OpenTail::Table {
            settled_rows: frag_settled,
            tail_start: frag_tail,
            ..
        } = parsed.open
        {
            let prefix_len = header_prefix.len();
            if frag_tail > prefix_len && frag_settled > 1 {
                let added_settled_rows = frag_settled - 1;
                if let OpenTail::Table {
                    settled_rows: sr,
                    tail_start: ts,
                    ..
                } = &mut self.open
                {
                    *sr += added_settled_rows;
                    *ts = tail_start + (frag_tail - prefix_len);
                }
            }
        }
        self.parsed_len = self.source.len();
        true
    }

    fn ensure_parsed(&mut self) {
        if self.parsed_len != self.source.len() {
            if self.try_append_open_fence() || self.try_append_open_table() {
                return;
            }
            let mut kept = self.settled;
            let mut parsed = parse_markdown(&self.source[kept.len..], kept.len);
            if parsed.has_definitions && kept.len > 0 {
                kept = Settled::default();
                parsed = parse_markdown(&self.source, 0);
            }
            let old_blocks = self.blocks.split_off(kept.blocks);
            let last = parsed.blocks.len().saturating_sub(1);
            for (i, (block, mut old)) in parsed.blocks.iter_mut().zip(old_blocks).enumerate() {
                block.height = old.height;
                if let (BlockKind::Table { rows: new_rows, .. }, BlockKind::Table { rows: old_rows, .. }) =
                    (&mut block.kind, &mut old.kind)
                {
                    let mut matching_prefix = 0usize;
                    let mut prefix_open = true;
                    for (new_row, old_row) in new_rows.iter_mut().zip(old_rows) {
                        let mut row_same = new_row.len() == old_row.len();
                        for (new_cell, old_cell) in new_row.iter_mut().zip(old_row) {
                            if new_cell.spans == old_cell.spans {
                                new_cell.cache = std::mem::take(&mut old_cell.cache);
                                new_cell.natural_width = old_cell.natural_width;
                            } else {
                                row_same = false;
                            }
                        }
                        if prefix_open && row_same {
                            matching_prefix += 1;
                        } else {
                            prefix_open = false;
                        }
                    }
                    if let Some(mut tc) = old.table_cache.take() {
                        tc.measured_rows = tc.measured_rows.min(matching_prefix);
                        tc.row_heights.truncate(matching_prefix);
                        block.table_cache = Some(tc);
                    }
                }
                if block.indent == old.indent
                    && block.quoted == old.quoted
                    && block_kind_eq(&block.kind, &old.kind)
                {
                    block.cache = old.cache;
                    if i < last {
                        block.cache.grows = false;
                        if block.cache.lines.as_ref().is_none_or(|l| l.chunks.is_empty()) {
                            block.cache.lines = None;
                        }
                    }
                } else if i == last
                    && let (
                        BlockKind::CodeBlock { lang: new_lang, .. },
                        BlockKind::CodeBlock { lang: old_lang, .. },
                    ) = (&block.kind, &old.kind)
                    && new_lang == old_lang
                {
                    block.cache.grow_from(old.cache);
                }
            }
            self.blocks.append(&mut parsed.blocks);
            self.parsed_len = self.source.len();
            self.settled = Settled {
                len: kept.len + parsed.settled.len,
                blocks: kept.blocks + parsed.settled.blocks,
            };
            self.open = parsed.open;
        }
    }

    pub fn render(&mut self, ui: &mut Ui, p: &Palette, style: MdStyle, cwd: Option<&str>) {
        const QUOTE_INSET: f32 = 16.0;
        self.ensure_parsed();
        ui.spacing_mut().item_spacing.y = 0.0;
        let clip = ui.clip_rect();
        let origin_x = ui.cursor().left();
        let width = ui.available_width();
        let find_active = find::is_active();
        // The first and last blocks of a quote share one bar, drawn when the quote ends.
        let mut quote_top: Option<f32> = None;
        let mut prev_gap: Option<(BlockGapKind, f32)> = None;
        let mut skipped_space = 0.0_f32;
        let mut cur_y = ui.cursor().top();
        for (idx, block) in self.blocks.iter_mut().enumerate() {
            if !block.quoted && quote_top.is_some() {
                if skipped_space > 0.0 {
                    ui.add_space(skipped_space);
                    skipped_space = 0.0;
                }
                let bottom = ui.cursor().top();
                if let Some(top) = quote_top.take() {
                    paint_quote_bar(ui, p, origin_x, top, bottom);
                }
                cur_y = ui.cursor().top();
            }
            let cur_gap = (BlockGapKind::of(&block.kind), block.indent);
            let gap = prev_gap.map_or(0.0, |prev| gap_between_kinds(prev, cur_gap));
            prev_gap = Some(cur_gap);
            let top = cur_y + gap;
            if block.quoted && quote_top.is_none() {
                if skipped_space > 0.0 {
                    ui.add_space(skipped_space);
                    skipped_space = 0.0;
                }
                if gap > 0.0 {
                    ui.add_space(gap);
                }
                cur_y = ui.cursor().top();
                quote_top = Some(cur_y);
            } else if block.height > 0.0
                && (top + block.height < clip.top() - 240.0 || top > clip.bottom() + 240.0)
            {
                if find_active {
                    let area = Rect::from_min_size(pos2(origin_x, top), vec2(width, block.height));
                    find::skip(area, |needle| block.count_matches(needle));
                }
                skipped_space += gap + block.height;
                cur_y = top + block.height;
                continue;
            } else {
                if skipped_space + gap > 0.0 {
                    ui.add_space(skipped_space + gap);
                    skipped_space = 0.0;
                }
                cur_y = ui.cursor().top();
            }
            let render_top = cur_y;
            let mut left = (block.indent * style.font_size).round();
            if block.quoted {
                left += QUOTE_INSET;
            }
            let block_style = MdStyle {
                muted: style.muted || block.quoted,
                ..style
            };
            if left > 0.0 {
                let rect = Rect::from_min_size(
                    pos2(origin_x + left, render_top),
                    vec2((width - left).max(60.0), f32::INFINITY),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| block.render(ui, p, idx, block_style, cwd),
                );
            } else {
                block.render(ui, p, idx, block_style, cwd);
            }
            block.height = (ui.cursor().top() - render_top).max(1.0);
            cur_y = ui.cursor().top();
        }
        if skipped_space > 0.0 {
            ui.add_space(skipped_space);
        }
        if let Some(top) = quote_top {
            paint_quote_bar(ui, p, origin_x, top, ui.cursor().top());
        }
    }
}

fn has_closing_fence_candidate(text: &str, fence_char: u8, fence_len: usize) -> bool {
    for line in text.split('\n') {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() && i < 3 && bytes[i] == b' ' {
            i += 1;
        }
        let mut count = 0;
        while i + count < bytes.len() && bytes[i + count] == fence_char {
            count += 1;
        }
        if count >= fence_len {
            return true;
        }
    }
    false
}

/// Effective length of an unclosed fenced code block body matching `pulldown_cmark` +
/// `trim_end_matches('\n')`: `pulldown_cmark` holds back an incomplete trailing line consisting
/// solely of 1..=3 ASCII spaces (potential closing-fence indentation) at EOF.
fn effective_fence_body_len(body: &str) -> usize {
    let bytes = body.as_bytes();
    let line_start = bytes
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1);
    let last_line = &bytes[line_start..];
    let mut end = if (1..=3).contains(&last_line.len()) && last_line.iter().all(|&b| b == b' ') {
        line_start
    } else {
        bytes.len()
    };
    while end > 0 && bytes[end - 1] == b'\n' {
        end -= 1;
    }
    end
}

fn rebase_open_tail(open: OpenTail, prefix_len: usize, tail_start: usize) -> OpenTail {
    match open {
        OpenTail::None => OpenTail::None,
        OpenTail::FencedCode {
            fence_char,
            fence_len,
            body_start,
        } if body_start >= prefix_len => OpenTail::FencedCode {
            fence_char,
            fence_len,
            body_start: tail_start + (body_start - prefix_len),
        },
        OpenTail::Table {
            header_prefix,
            settled_rows,
            tail_start: ts,
        } if ts >= prefix_len => OpenTail::Table {
            header_prefix,
            settled_rows,
            tail_start: tail_start + (ts - prefix_len),
        },
        _ => OpenTail::None,
    }
}

fn paint_quote_bar(ui: &Ui, p: &Palette, x: f32, top: f32, bottom: f32) {
    let bar = Rect::from_min_max(pos2(x, top), pos2(x + 3.0, bottom));
    ui.painter()
        .rect_filled(bar, CornerRadius::same(2), p.border_accent);
}

impl MdBlock {
    fn new(kind: BlockKind, indent: f32, quoted: bool) -> Self {
        Self {
            kind,
            indent,
            quoted,
            cache: CachedJob::default(),
            table_cache: None,
            height: 0.0,
        }
    }

    /// The matches that [`find::mark`] gets to see when the block is drawn.
    fn count_matches(&self, needle: &[char]) -> usize {
        let mut scratch = String::new();
        self.count_matches_with(needle, &mut scratch)
    }

    fn count_matches_with(&self, needle: &[char], scratch: &mut String) -> usize {
        let mut in_spans = |spans: &[InlineSpan]| match spans {
            [] => 0,
            [span] => find::count(span.text(), needle),
            _ => {
                scratch.clear();
                for span in spans {
                    scratch.push_str(span.text());
                }
                find::count(scratch, needle)
            }
        };
        match &self.kind {
            BlockKind::Heading { spans, .. }
            | BlockKind::Paragraph { spans }
            | BlockKind::ListItem { spans, .. } => in_spans(spans),
            BlockKind::CodeBlock { lang, code } if !is_drawn(lang) => find::count(code, needle),
            BlockKind::Table { rows, .. } => {
                rows.iter().flatten().map(|cell| in_spans(&cell.spans)).sum()
            }
            BlockKind::CodeBlock { .. } | BlockKind::Image { .. } | BlockKind::Rule => 0,
        }
    }

    fn render(&mut self, ui: &mut Ui, p: &Palette, idx: usize, style: MdStyle, cwd: Option<&str>) {
        let cache = &mut self.cache;
        let size = style.font_size;
        let color = if style.muted {
            p.foreground_muted
        } else {
            p.foreground
        };
        match &mut self.kind {
            BlockKind::Heading { level, spans } => {
                let scale = [1.6, 1.4, 1.2, 1.1, 1.0, 1.0][usize::from(level.saturating_sub(1).min(5))];
                let size = (size * scale).round();
                let color = if *level == 6 {
                    p.foreground_muted
                } else {
                    color
                };
                let width = ui.available_width();
                let galley = cache.get_or_build_galley(ui, p, size, width, || {
                    build_inline_job(spans, p, size, Weight::SemiBold, color)
                });
                inline_text(ui, p, galley, spans, cwd);
            }
            BlockKind::Paragraph { spans } => {
                let width = ui.available_width();
                let galley = cache.get_or_build_galley(ui, p, size, width, || {
                    build_inline_job(spans, p, size, Weight::Regular, color)
                });
                inline_text(ui, p, galley, spans, cwd);
            }
            BlockKind::Image { alt, src } => {
                let width = ui.available_width();
                crate::media::show_inline_image(ui, alt, src, cwd, p, width);
            }
            BlockKind::CodeBlock { lang, code } if lang.eq_ignore_ascii_case("svg") => {
                crate::media::show_inline_svg(ui, ("md_svg", idx), code, p, style.code_font_size);
            }
            BlockKind::CodeBlock { lang, code }
                if lang.eq_ignore_ascii_case("mermaid") || lang.eq_ignore_ascii_case("mmd") =>
            {
                crate::mermaid::show_mermaid_viewer(
                    ui,
                    ("md_mermaid", idx),
                    code,
                    None,
                    p,
                    style.code_font_size,
                );
            }
            BlockKind::CodeBlock { lang, code }
                if lang.eq_ignore_ascii_case("html") || lang.eq_ignore_ascii_case("htm") =>
            {
                crate::media::show_html_viewer(
                    ui,
                    ("md_html", idx),
                    code,
                    None,
                    p,
                    style.code_font_size,
                );
            }
            BlockKind::CodeBlock { lang, code } => {
                let title = if lang.is_empty() { "text" } else { lang.as_str() };
                titled_block(
                    ui,
                    p,
                    title,
                    |ui| copy_button(ui, p, "Copy code", code),
                    |ui| {
                        let size = style.code_font_size;
                        let tail = cache.code_galley(ui, p, size, lang, code);
                        let has_chunks = cache.lines.as_ref().is_some_and(|l| !l.chunks.is_empty());
                        if has_chunks {
                            let lines = cache.lines.as_mut().expect("chunks present");
                            code_area_chunked(ui, ("code_block", idx), lines, tail, code);
                        } else {
                            code_area(ui, ("code_block", idx), tail);
                        }
                    },
                );
            }
            BlockKind::ListItem {
                depth,
                marker,
                spans,
                ..
            } => {
                let color = if *marker == ListMarker::Task(true) {
                    p.foreground_muted
                } else {
                    color
                };
                let width = ui.available_width();
                let galley = cache.get_or_build_galley(ui, p, size, width, || {
                    build_inline_job(spans, p, size, Weight::Regular, color)
                });
                let first_row = galley.rows.first().map_or(size, |row| row.size.y);
                let pos = ui.cursor().left_top();
                paint_list_marker(ui, p, *marker, *depth, pos, first_row, size);
                inline_text(ui, p, galley, spans, cwd);
            }
            BlockKind::Table {
                alignments,
                has_header,
                rows,
            } => {
                let size = style.font_size - 1.0;
                let tc = self.table_cache.get_or_insert_with(Default::default);
                render_table(ui, idx, alignments, *has_header, rows, tc, p, size, color, cwd);
            }
            BlockKind::Rule => hairline(ui, p),
        }
    }
}

/// Whether code in this language shows as a picture or a page.
fn is_drawn(lang: &str) -> bool {
    ["svg", "mermaid", "mmd", "html", "htm"].iter().any(|drawn| lang.eq_ignore_ascii_case(drawn))
}

/// Paints a marker to the left of an item's text, whose first row starts at `pos`.
fn paint_list_marker(
    ui: &Ui,
    p: &Palette,
    marker: ListMarker,
    depth: u8,
    pos: egui::Pos2,
    row_height: f32,
    size: f32,
) {
    let painter = ui.painter();
    // Lowercase letters sit below the middle of the row.
    let center = pos2(pos.x - (size * 0.8).round(), pos.y + row_height * 0.5 + 0.5);
    match marker {
        ListMarker::Bullet => {
            let radius = size / 6.0;
            if depth % 2 == 1 {
                painter.circle_filled(center, radius, p.foreground_muted);
            } else {
                painter.circle_stroke(
                    center,
                    radius - 0.25,
                    Stroke::new(1.0, p.foreground_muted),
                );
            }
        }
        ListMarker::Number(n) => {
            let galley = painter.layout_job(LayoutJob::single_section(
                format!("{n}."),
                TextFormat {
                    font_id: Weight::Regular.font_id(size),
                    color: p.foreground_muted,
                    line_height: Some(line_height(size, 1.4)),
                    ..Default::default()
                },
            ));
            let x = pos.x - (size * 0.4).round() - galley.size().x;
            painter.galley(pos2(x, pos.y), galley, p.foreground_muted);
        }
        ListMarker::Task(done) => {
            let side = 14.0;
            let min = pos2(pos.x - side - 7.0, pos.y + (row_height - side) * 0.5);
            let rect = Rect::from_min_size(min.round(), vec2(side, side));
            if done {
                painter.rect_filled(rect, CornerRadius::same(3), p.accent);
                paint_icon(ui, Icon::Check, rect.center(), 12.0, p.accent_foreground);
            } else {
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(3),
                    Stroke::new(1.0, p.foreground_extra_muted),
                    StrokeKind::Inside,
                );
            }
        }
    }
}

/// Shows selectable text whose links open on click and carry their address as a tooltip.
/// Links to files are relative to `cwd`.
fn inline_text(
    ui: &mut Ui,
    p: &Palette,
    galley: Arc<Galley>,
    spans: &[InlineSpan],
    cwd: Option<&str>,
) {
    let slot = find::slot(ui);
    let resp = ui.add(egui::Label::new(Arc::clone(&galley)).selectable(true));
    find::mark(ui, slot, resp.rect.min, &galley);
    let has_lines =
        |s: &InlineSpan| matches!(s, InlineSpan::Link { .. } | InlineSpan::Strikethrough(_));
    if !spans.iter().any(has_lines) {
        return;
    }
    let origin = resp.rect.min.to_vec2();
    let pointer = resp.hover_pos().map(|pointer| pointer - origin);
    let hit = pointer.and_then(|pointer| char_at(&galley, pointer));
    let line = |part: Rect, y: f32, color: Color32| {
        let part = part.translate(origin);
        let y = (y + origin.y).round() + 0.5;
        ui.painter()
            .hline(part.x_range(), y, Stroke::new(1.0, color));
    };
    let mut start = 0;
    let mut target = None;
    for span in spans {
        let range = start..start + span.text().chars().count();
        start = range.end;
        match span {
            InlineSpan::Strikethrough(_) => {
                let size = galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size);
                for (part, baseline) in row_parts(&galley, range) {
                    // Half the height of a lowercase letter.
                    line(part, baseline - size * 0.27 - 0.5, p.foreground_muted);
                }
            }
            InlineSpan::Link { url, .. } => {
                let hot = hit.is_some_and(|hit| range.contains(&hit));
                let color = if hot {
                    p.accent_bright
                } else if p.underlines_links() {
                    p.foreground_extra_muted
                } else {
                    continue;
                };
                for (part, baseline) in row_parts(&galley, range) {
                    line(part, baseline + 2.0, color);
                    if hot && pointer.is_some_and(|pointer| part.y_range().contains(pointer.y)) {
                        target = Some((part.translate(origin), url));
                    }
                }
            }
            _ => {}
        }
    }
    let Some((part, url)) = target else {
        return;
    };
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        if let Err(err) = crate::browser::open_link(url, cwd) {
            log::warn!("failed to open markdown link {url}: {err}");
            // Anything else would open relative to the folder tpui was started in.
            if crate::browser::is_safe_external_url(url) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }
    // A tooltip is placed by `interact_rect`.
    let link = Response {
        rect: part,
        interact_rect: part,
        ..resp
    };
    tooltip(link, p, url, None);
}

/// The area and baseline of the characters in `range` on each row they cover, relative to the
/// galley. The area is as high as its row and leaves out the space the row wraps at.
pub fn row_parts(galley: &Galley, range: Range<usize>) -> impl Iterator<Item = (Rect, f32)> {
    let mut next = 0;
    galley.rows.iter().filter_map(move |row| {
        let first = next;
        next += row.glyphs.len() + usize::from(row.ends_with_newline);
        let from = range.start.saturating_sub(first);
        let to = range.end.saturating_sub(first).min(row.glyphs.len());
        let part = row.glyphs.get(from..to)?;
        let end = part.iter().rfind(|g| !g.chr.is_whitespace())?;
        let x = part.first()?.pos.x..=end.max_x();
        let area = Rect::from_x_y_ranges(x, 0.0..=row.size.y);
        Some((area.translate(row.pos.to_vec2()), row.pos.y + end.pos.y))
    })
}

/// The index of the character drawn at `pos`, relative to the galley.
fn char_at(galley: &Galley, pos: egui::Pos2) -> Option<usize> {
    let mut index = 0;
    for row in &galley.rows {
        if row.rect().y_range().contains(pos.y) {
            let x = pos.x - row.pos.x;
            return row
                .glyphs
                .iter()
                .position(|g| (g.pos.x..g.max_x()).contains(&x))
                .map(|column| index + column);
        }
        index += row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    None
}

/// Highlighted source for a viewer that has no block to cache it in.
pub fn highlighted_source(
    ui: &Ui,
    p: &Palette,
    source: &str,
    lang: &str,
    font_size: f32,
) -> Arc<LayoutJob> {
    let key = LayoutCacheKey::new(p, font_size);
    let id = egui::Id::unique(("highlighted_source", lang, source));
    let cached = ui.data(|d| d.get_temp::<(LayoutCacheKey, Arc<LayoutJob>)>(id));
    if let Some((_, job)) = cached.filter(|(k, _)| *k == key) {
        return job;
    }
    if !is_ready(lang, source, ui.ctx()) {
        return Arc::new(highlight_code_job(source, "", p, font_size));
    }
    let job = Arc::new(highlight_code_job(source, lang, p, font_size));
    ui.data_mut(|d| d.insert_temp(id, (key, Arc::clone(&job))));
    job
}

/// Code that scrolls sideways inside a [`titled_block`].
pub fn code_area(ui: &mut Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, text: impl Into<egui::WidgetText>) {
    let text = text.into();
    /// Radius of the block's corners, which the scroll bar and the fades stay clear of.
    const CORNER: f32 = 8.0;
    let key = format!("code/{:016x}", ui.make_persistent_id(id_salt).value());
    let bar = ui.available_rect_before_wrap().shrink2(vec2(CORNER, 0.0));
    let area = egui::ScrollArea::horizontal().auto_shrink([false, true]).scroll_bar_rect(bar);
    ui.scope(|ui| {
        let fade = std::mem::take(&mut ui.spacing_mut().scroll.fade.strength);
        let output = kept_scroll(ui, &key, area, |ui, area| {
            area.show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        let slot = find::slot(ui);
                        let text = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
                        let resp = ui.add(egui::Label::new(Arc::clone(&text)).selectable(true).extend());
                        find::mark(ui, slot, resp.rect.min, &text);
                    });
            })
        });
        ui.spacing_mut().scroll.fade.strength = fade;
        // The area has no end on a page that scrolls.
        let mut view = output.inner_rect.intersect(ui.min_rect());
        view.max.y -= CORNER;
        let left = output.state.clamped_offset().x;
        let right = output.content_size.x - view.width() - left;
        let fill = ui.stack().bg_color();
        paint_edge_fade(ui, view, egui::Direction::LeftToRight, left, fill);
        paint_edge_fade(ui, view, egui::Direction::RightToLeft, right, fill);
    });
}

/// Chunked variant of [`code_area`] for code blocks exceeding `CODE_CHUNK_LINES`: completed
/// 64-line chunks are shaped once and vertically culled against `ui.clip_rect()`.
fn code_area_chunked(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    lines: &mut CodeLines,
    tail: Arc<Galley>,
    code: &str,
) {
    const CORNER: f32 = 8.0;
    let metrics = crate::ui::widgets::frame_render_metrics(ui.ctx());
    let mut max_width = lines.max_chunk_width;
    let mut need_recompute_max = false;
    for chunk in &mut lines.chunks {
        if chunk.galley_key != Some(metrics) || chunk.galley.is_none() {
            let mut job = chunk.job.clone();
            job.wrap.max_width = f32::INFINITY;
            job.wrap.break_anywhere = false;
            let galley = ui.painter().layout_job(job);
            let size = galley.size();
            chunk.height = size.y;
            chunk.width = size.x;
            chunk.galley = Some(galley);
            chunk.galley_key = Some(metrics);
            if chunk.width > max_width {
                max_width = chunk.width;
            } else {
                need_recompute_max = true;
            }
        }
    }
    if need_recompute_max {
        max_width = lines.chunks.iter().fold(0.0_f32, |acc, c| acc.max(c.width));
    }
    lines.max_chunk_width = max_width;
    let total_width = max_width.max(tail.size().x);

    let key = format!("code/{:016x}", ui.make_persistent_id(id_salt).value());
    let bar = ui.available_rect_before_wrap().shrink2(vec2(CORNER, 0.0));
    let area = egui::ScrollArea::horizontal()
        .auto_shrink([false, true])
        .scroll_bar_rect(bar);
    ui.scope(|ui| {
        let fade = std::mem::take(&mut ui.spacing_mut().scroll.fade.strength);
        let output = kept_scroll(ui, &key, area, |ui, area| {
            area.show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_min_width(total_width);
                        let clip = ui.clip_rect();
                        let origin_x = ui.cursor().left();
                        let find_active = find::is_active();
                        let mut skipped_y = 0.0_f32;
                        let mut cur_y = ui.cursor().top();
                        for chunk in &lines.chunks {
                            let h = chunk.height;
                            if cur_y + h < clip.top() - 240.0 || cur_y > clip.bottom() + 240.0 {
                                if find_active {
                                    let area = Rect::from_min_size(
                                        pos2(origin_x, cur_y),
                                        vec2(total_width, h),
                                    );
                                    let slice = code.get(chunk.text_range.clone()).unwrap_or("");
                                    find::skip(area, |needle| find::count(slice, needle));
                                }
                                skipped_y += h;
                                cur_y += h;
                                continue;
                            }
                            if skipped_y > 0.0 {
                                ui.add_space(skipped_y);
                                skipped_y = 0.0;
                            }
                            let galley = Arc::clone(chunk.galley.as_ref().expect("chunk shaped"));
                            let slot = if find_active { find::slot(ui) } else { None };
                            let resp = ui.add(
                                egui::Label::new(Arc::clone(&galley))
                                    .selectable(true)
                                    .extend(),
                            );
                            if find_active {
                                find::mark(ui, slot, resp.rect.min, &galley);
                            }
                            cur_y = ui.cursor().top();
                        }
                        if skipped_y > 0.0 {
                            ui.add_space(skipped_y);
                        }
                        let tail_h = tail.size().y;
                        let tail_y = ui.cursor().top();
                        if tail_y + tail_h < clip.top() - 240.0 || tail_y > clip.bottom() + 240.0 {
                            if find_active {
                                let area = Rect::from_min_size(
                                    pos2(origin_x, tail_y),
                                    vec2(total_width, tail_h),
                                );
                                let slice = code.get(lines.consumed..).unwrap_or("");
                                find::skip(area, |needle| find::count(slice, needle));
                            }
                            ui.add_space(tail_h);
                        } else {
                            let slot = if find_active { find::slot(ui) } else { None };
                            let resp = ui.add(
                                egui::Label::new(Arc::clone(&tail))
                                    .selectable(true)
                                    .extend(),
                            );
                            if find_active {
                                find::mark(ui, slot, resp.rect.min, &tail);
                            }
                        }
                    });
            })
        });
        ui.spacing_mut().scroll.fade.strength = fade;
        let mut view = output.inner_rect.intersect(ui.min_rect());
        view.max.y -= CORNER;
        let left = output.state.clamped_offset().x;
        let right = output.content_size.x - view.width() - left;
        let fill = ui.stack().bg_color();
        paint_edge_fade(ui, view, egui::Direction::LeftToRight, left, fill);
        paint_edge_fade(ui, view, egui::Direction::RightToLeft, right, fill);
    });
}

/// Gives each column its natural width, or shares `available` out when they do not all fit:
/// narrow columns keep their width and the rest split what is left, down to `min` each.
fn column_widths(natural: &[f32], available: f32, min: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= available {
        return natural.to_vec();
    }
    let mut widths = vec![0.0; natural.len()];
    let mut open: Vec<usize> = (0..natural.len()).collect();
    let mut left = available;
    while !open.is_empty() {
        let share = (left / open.len() as f32).max(min).floor();
        let fits: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&i| natural[i] <= share)
            .collect();
        if fits.is_empty() {
            for i in open {
                widths[i] = share;
            }
            break;
        }
        for i in fits {
            widths[i] = natural[i];
            left -= natural[i];
        }
        open.retain(|&i| widths[i] == 0.0);
    }
    widths
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    ui: &mut Ui,
    idx: usize,
    alignments: &[Alignment],
    has_header: bool,
    rows: &mut [Vec<TableCell>],
    tc: &mut TableCache,
    p: &Palette,
    font_size: f32,
    color: Color32,
    cwd: Option<&str>,
) {
    const PAD_X: f32 = 12.0;
    const PAD_Y: f32 = 7.0;
    const MIN_COLUMN: f32 = 88.0;
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return;
    }
    let weight_of = |row: usize| {
        if row == 0 && has_header {
            Weight::SemiBold
        } else {
            Weight::Regular
        }
    };
    let key = LayoutCacheKey::new(p, font_size);
    let (ppp_bits, atlas_resets) = crate::ui::widgets::frame_render_metrics(ui.ctx());
    if tc.natural_key != Some(key) || tc.natural_cols.len() != columns {
        tc.natural_key = Some(key);
        tc.measured_rows = 0;
        tc.natural_cols.clear();
        tc.natural_cols.resize(columns, 0.0);
        tc.row_heights.clear();
    }
    let start_row = tc.measured_rows.min(rows.len());
    for (r, row) in rows.iter_mut().enumerate().skip(start_row) {
        for (cell, widest) in row.iter_mut().zip(&mut tc.natural_cols) {
            let width = match cell.natural_width {
                Some((k, width)) if k == key => width,
                _ => {
                    let mut job = build_inline_job(&cell.spans, p, font_size, weight_of(r), color);
                    // Save the built job on `cell.cache` so the subsequent layout pass reuses it
                    // without rebuilding the inline job twice.
                    if cell.cache.job_key != Some(key) || cell.cache.job.is_none() {
                        cell.cache.job = Some(Arc::new(job.clone()));
                        cell.cache.job_key = Some(key);
                    }
                    job.wrap.max_width = f32::INFINITY;
                    let width = ui.painter().layout_job(job).size().x.ceil() + 1.0;
                    cell.natural_width = Some((key, width));
                    width
                }
            };
            *widest = widest.max(width + 2.0 * PAD_X);
        }
    }
    // Keep the last row unmeasured if rows are still streaming so partial last-row edits re-measure.
    tc.measured_rows = rows.len().saturating_sub(1);

    let avail_w = ui.available_width() - 2.0;
    let layout_key = (key, avail_w.to_bits(), ppp_bits, atlas_resets);
    let widths = column_widths(&tc.natural_cols, avail_w, MIN_COLUMN);
    if tc.layout_key != Some(layout_key) || tc.widths != widths {
        tc.layout_key = Some(layout_key);
        tc.widths = widths;
        tc.row_heights.clear();
    }
    let total: f32 = tc.widths.iter().sum();

    let framed = |ui: &mut Ui| {
        let key_str = format!("table/{:016x}", ui.make_persistent_id(idx).value());
        kept_scroll(ui, &key_str, egui::ScrollArea::horizontal(), |ui, area| {
            area.show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(total);
                let row_count = rows.len();
                let clip = ui.clip_rect();
                let find_active = find::is_active();
                let origin_x = ui.cursor().left();
                let mut cur_y = ui.cursor().top();
                let mut skipped_y = 0.0_f32;
                for (r, row) in rows.iter_mut().enumerate() {
                    let has_rule = r + 1 < row_count;
                    if let Some(&cached_h) = tc.row_heights.get(r) {
                        let step = cached_h + if has_rule { 1.0 } else { 0.0 };
                        if cur_y + cached_h < clip.top() - 120.0 || cur_y > clip.bottom() + 120.0 {
                            if find_active {
                                let area = Rect::from_min_size(
                                    pos2(origin_x, cur_y),
                                    vec2(total, cached_h),
                                );
                                find::skip(area, |needle| {
                                    row.iter()
                                        .map(|cell| count_spans_matches(&cell.spans, needle))
                                        .sum()
                                });
                            }
                            skipped_y += step;
                            cur_y += step;
                            continue;
                        }
                    }
                    if skipped_y > 0.0 {
                        ui.add_space(skipped_y);
                        skipped_y = 0.0;
                    }
                    let galleys: Vec<_> = row
                        .iter_mut()
                        .zip(&tc.widths)
                        .map(|(cell, width)| {
                            let spans = &cell.spans;
                            cell.cache.get_or_build_galley(
                                ui,
                                p,
                                font_size,
                                width - 2.0 * PAD_X,
                                || build_inline_job(spans, p, font_size, weight_of(r), color),
                            )
                        })
                        .collect();
                    let height = (galleys
                        .iter()
                        .map(|g| g.size().y)
                        .fold(line_height(font_size, 1.4), f32::max)
                        + 2.0 * PAD_Y)
                        .round();
                    if r < tc.row_heights.len() {
                        tc.row_heights[r] = height;
                    } else if r == tc.row_heights.len() {
                        tc.row_heights.push(height);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
                    if r == 0 && has_header {
                        let last = row_count == 1;
                        let bottom = if last { 7 } else { 0 };
                        let radius = CornerRadius {
                            nw: 7,
                            ne: 7,
                            sw: bottom,
                            se: bottom,
                        };
                        ui.painter().rect_filled(rect, radius, hover_fill(p));
                    }
                    let mut x = rect.left();
                    for (c, (galley, width)) in galleys.into_iter().zip(&tc.widths).enumerate() {
                        let slack = width - 2.0 * PAD_X - galley.size().x;
                        let shift = match alignments.get(c) {
                            Some(Alignment::Right) => slack,
                            Some(Alignment::Center) => slack * 0.5,
                            _ => 0.0,
                        };
                        let min = pos2((x + PAD_X + shift).round(), rect.top() + PAD_Y);
                        let mut cell_ui = ui.new_child(
                            UiBuilder::new()
                                .id_salt((r, c))
                                .max_rect(Rect::from_min_size(min, galley.size()))
                                .layout(Layout::top_down(Align::Min)),
                        );
                        inline_text(&mut cell_ui, p, galley, &row[c].spans, cwd);
                        x += width;
                    }
                    if has_rule {
                        hairline(ui, p);
                    }
                    cur_y = ui.cursor().top();
                }
                if skipped_y > 0.0 {
                    ui.add_space(skipped_y);
                }
            })
        });
    };
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .show(ui, framed);
}

fn count_spans_matches(spans: &[InlineSpan], needle: &[char]) -> usize {
    match spans {
        [span] => find::count(span.text(), needle),
        _ => find::count(&spans.iter().map(InlineSpan::text).collect::<String>(), needle),
    }
}

/// A line height on whole even points, so rows land on pixels and text stays centred in them.
pub fn line_height(font_size: f32, factor: f32) -> f32 {
    (font_size * factor * 0.5).round() * 2.0
}

/// Moves the rows that start with inline code to the right, so that the fill and not the text in it
/// starts where the other rows do.
fn align_filled_rows(galley: &mut Arc<Galley>) {
    if !galley.job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT) {
        return;
    }
    let mut chars = galley.job.text.char_indices();
    let mut moves = Vec::new();
    for (i, row) in galley.rows.iter().enumerate() {
        let first = chars.clone().next().map(|(at, _)| ByteIndex(at));
        let count = row.char_count_including_newline().0;
        if count > 0 {
            chars.nth(count - 1);
        }
        let section = |at| galley.job.sections.iter().find(|s| s.byte_range.contains(&at));
        let (Some(section), Some(glyph)) = (first.and_then(section), row.glyphs.first()) else {
            continue;
        };
        let missing = f32::from(section.format.background_margin.left) - glyph.pos.x;
        if section.format.background != Color32::TRANSPARENT && missing > 0.0 {
            moves.push((i, missing));
        }
    }
    if moves.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    for (i, by) in moves {
        let row = &mut galley.rows[i];
        row.pos.x += by;
        galley.rect = galley.rect.union(row.rect());
        let drawn = row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        galley.mesh_bounds = galley.mesh_bounds.union(drawn);
    }
}

/// The job of `galley` with no fill behind the space that a row of inline code wraps at, or `None`
/// when there is no such space.
fn without_fill_at_wraps(galley: &Galley) -> Option<LayoutJob> {
    let filled = |format: &TextFormat| format.background != Color32::TRANSPARENT;
    if !galley.job.sections.iter().any(|s| filled(&s.format)) {
        return None;
    }
    let mut job: Option<LayoutJob> = None;
    let mut bytes = galley.job.text.char_indices().map(|(at, _)| ByteIndex(at));
    let (_, rows) = galley.rows.split_last()?;
    for row in rows {
        let last = row.char_count_including_newline().0.checked_sub(1);
        let Some(at) = last.and_then(|last| bytes.nth(last)) else {
            continue;
        };
        if row.glyphs.last().is_none_or(|glyph| glyph.chr != ' ') {
            continue;
        }
        let job = job.get_or_insert_with(|| (*galley.job).clone());
        let Some(i) = job.sections.iter().position(|s| s.byte_range.contains(&at)) else {
            continue;
        };
        let code = job.sections[i].clone();
        if !filled(&code.format) {
            continue;
        }
        let after = ByteIndex(at.0 + 1);
        let part = |range: Range<ByteIndex>, format: TextFormat| LayoutSection {
            byte_range: range,
            format,
            ..code.clone()
        };
        let space = TextFormat {
            background: Color32::TRANSPARENT,
            background_margin: Margin::ZERO,
            ..code.format.clone()
        };
        let parts = [
            part(code.byte_range.start..at, code.format.clone()),
            part(at..after, space),
            part(after..code.byte_range.end, code.format.clone()),
        ];
        let parts = parts.into_iter().filter(|s| !s.byte_range.is_empty());
        job.sections.splice(i..=i, parts);
    }
    job
}

fn build_inline_job(
    spans: &[InlineSpan],
    p: &Palette,
    size: f32,
    weight: Weight,
    color: Color32,
) -> LayoutJob {
    let factor = if weight == Weight::Regular { 1.4 } else { 1.3 };
    let base = TextFormat {
        font_id: weight.font_id(size),
        color,
        line_height: Some(line_height(size, factor)),
        ..Default::default()
    };
    let bold = TextFormat {
        font_id: Weight::SemiBold.font_id(size),
        ..base.clone()
    };
    let mut job = LayoutJob::default();
    for span in spans {
        let format = match span {
            InlineSpan::Text(_) => base.clone(),
            InlineSpan::Bold(_) => bold.clone(),
            InlineSpan::Italic(_) => TextFormat {
                italics: true,
                ..base.clone()
            },
            InlineSpan::BoldItalic(_) => TextFormat {
                italics: true,
                ..bold.clone()
            },
            InlineSpan::Strikethrough(_) => TextFormat {
                color: p.foreground_muted,
                ..base.clone()
            },
            InlineSpan::Code(_) => TextFormat {
                font_id: FontId::monospace((size * 0.86 * 2.0).round() * 0.5),
                background: p.surface2,
                background_margin: Margin::symmetric(4, 1),
                background_corner_radius: CornerRadius::same(4),
                expand_bg: 0.0,
                ..base.clone()
            },
            InlineSpan::Link { .. } => TextFormat {
                color: p.accent_bright,
                ..base.clone()
            },
        };
        job.append(span.text(), 0.0, format);
    }
    job
}

/// A list being parsed.
struct OpenList {
    next_number: Option<u64>,
    first_block: usize,
    has_items: bool,
}

/// An item whose first text has not been seen yet.
#[derive(Clone, Copy)]
struct PendingItem {
    depth: u8,
    opens_list: bool,
    marker: ListMarker,
}

/// Collects blocks while `parse_markdown` walks the event stream.
#[derive(Default)]
struct BlockBuilder {
    blocks: Vec<MdBlock>,
    spans: Vec<InlineSpan>,
    heading: Option<u8>,
    quote_depth: usize,
    lists: Vec<OpenList>,
    item: Option<PendingItem>,
}

impl BlockBuilder {
    fn push(&mut self, kind: BlockKind) {
        let indent = LIST_INDENT_EMS * self.lists.len() as f32;
        self.blocks
            .push(MdBlock::new(kind, indent, self.quote_depth > 0));
    }

    /// Ends the current run of inline text as a heading, list item or paragraph.
    fn flush(&mut self) {
        while matches!(self.spans.last(), Some(InlineSpan::Text(t)) if t.trim().is_empty()) {
            self.spans.pop();
        }
        if self.spans.is_empty() {
            return;
        }
        let spans = link_addresses(std::mem::take(&mut self.spans));
        let kind = if let Some(level) = self.heading {
            BlockKind::Heading { level, spans }
        } else if let Some(item) = self.item.take() {
            BlockKind::ListItem {
                depth: item.depth,
                opens_list: item.opens_list,
                marker: item.marker,
                spans,
            }
        } else {
            BlockKind::Paragraph { spans }
        };
        self.push(kind);
    }

    /// Pushes a block that is not inline text. An item that starts with one still gets its marker.
    fn push_standalone(&mut self, kind: BlockKind) {
        self.flush();
        if let Some(item) = self.item.take() {
            self.push(BlockKind::ListItem {
                depth: item.depth,
                opens_list: item.opens_list,
                marker: item.marker,
                spans: vec![InlineSpan::Text(" ".to_owned())],
            });
        }
        self.push(kind);
    }

    fn start_item(&mut self) {
        let depth = self.lists.len().min(usize::from(u8::MAX)) as u8;
        let Some(list) = self.lists.last_mut() else {
            return;
        };
        let marker = match &mut list.next_number {
            Some(n) => {
                *n += 1;
                ListMarker::Number(*n - 1)
            }
            None => ListMarker::Bullet,
        };
        self.item = Some(PendingItem {
            depth,
            opens_list: !list.has_items,
            marker,
        });
        list.has_items = true;
    }

    /// Widens the indent of an ordered list whose numbers have more than one digit.
    fn end_list(&mut self) {
        let Some(list) = self.lists.pop() else {
            return;
        };
        let digits = list
            .next_number
            .map_or(1, |next| next.saturating_sub(1).max(1).ilog10() + 1);
        if digits > 1 {
            let extra = 0.62 * (digits - 1) as f32;
            for block in &mut self.blocks[list.first_block..] {
                block.indent += extra;
            }
        }
    }
}

const LIST_INDENT_EMS: f32 = 1.5;

/// The first paragraph, heading or list item of `source`, without its markup.
pub fn first_text(source: &str) -> Option<String> {
    parse_markdown(source, 0).blocks.iter().find_map(|block| {
        let (BlockKind::Heading { spans, .. } | BlockKind::Paragraph { spans } | BlockKind::ListItem { spans, .. }) =
            &block.kind
        else {
            return None;
        };
        let text: String = spans.iter().map(InlineSpan::text).collect();
        (!text.trim().is_empty()).then_some(text)
    })
}

struct Parsed {
    blocks: Vec<MdBlock>,
    settled: Settled,
    has_definitions: bool,
    open: OpenTail,
}

fn parse_markdown(input: &str, base_offset: usize) -> Parsed {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = BlockBuilder::default();
    let mut code: Option<(String, String)> = None; // (language, text)
    let mut bold_depth: usize = 0;
    let mut italic_depth: usize = 0;
    let mut strike_depth: usize = 0;
    let mut link: Option<(String, String)> = None; // (url, label)
    let mut image: Option<(String, String)> = None; // (src, alt)
    let mut table: Option<(Vec<Alignment>, Vec<Vec<TableCell>>)> = None;
    let mut top_fenced_start: Option<usize> = None;
    let mut top_fenced_end: Option<usize> = None;
    let mut top_table_start: Option<usize> = None;
    let mut top_table_settled: Option<(usize, usize)> = None; // (settled_rows, tail_start_rel)
    let mut top_table_end: Option<usize> = None;

    let parser = Parser::new_ext(input, opts);
    let has_definitions = parser.reference_definitions().iter().next().is_some();
    let mut settled = Settled::default();
    // Two complete lines follow the start of a block up to here.
    let certain = input.rmatch_indices('\n').nth(1).map_or(0, |(at, _)| at);
    let mut depth = 0_usize;
    for (event, range) in parser.into_offset_iter() {
        if depth == 0 && range.start <= certain && !has_definitions && out.spans.is_empty() {
            let line = input[..range.start].trim_end_matches([' ', '\t']);
            settled = Settled { len: line.len(), blocks: out.blocks.len() };
        }
        let was_depth = depth;
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    out.flush();
                    out.heading = Some(level as u8);
                }
                Tag::Paragraph => out.flush(),
                Tag::BlockQuote(_) => {
                    out.flush();
                    out.quote_depth += 1;
                }
                Tag::CodeBlock(kind) => {
                    let is_fenced = matches!(kind, CodeBlockKind::Fenced(_));
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().unwrap_or("").to_owned()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    if was_depth == 0 && is_fenced && !has_definitions {
                        top_fenced_start = Some(range.start);
                        top_fenced_end = None;
                    } else {
                        top_fenced_start = None;
                    }
                    top_table_start = None;
                    code = Some((lang, String::new()));
                }
                Tag::List(start) => {
                    out.flush();
                    out.lists.push(OpenList {
                        next_number: start,
                        first_block: out.blocks.len(),
                        has_items: false,
                    });
                }
                Tag::Item => out.start_item(),
                Tag::Strong => bold_depth += 1,
                Tag::Emphasis => italic_depth += 1,
                Tag::Strikethrough => strike_depth += 1,
                Tag::Link { dest_url, .. } => link = Some((dest_url.into_string(), String::new())),
                Tag::Image { dest_url, .. } => {
                    image = Some((dest_url.into_string(), String::new()));
                }
                Tag::Table(alignments) => {
                    out.flush();
                    if was_depth == 0 && !has_definitions {
                        top_table_start = Some(range.start);
                        top_table_settled = None;
                        top_table_end = None;
                    } else {
                        top_table_start = None;
                    }
                    top_fenced_start = None;
                    table = Some((alignments, Vec::new()));
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some((_, rows)) = &mut table {
                        rows.push(Vec::new());
                    }
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    out.flush();
                    out.heading = None;
                }
                TagEnd::Paragraph => out.flush(),
                TagEnd::BlockQuote(_) => {
                    out.flush();
                    out.quote_depth = out.quote_depth.saturating_sub(1);
                }
                TagEnd::CodeBlock => {
                    if top_fenced_start.is_some() && depth == 0 {
                        top_fenced_end = Some(range.end);
                    }
                    if let Some((lang, text)) = code.take() {
                        prepare(&lang, &text, None);
                        out.push_standalone(BlockKind::CodeBlock {
                            lang,
                            code: text.trim_end_matches('\n').to_owned(),
                        });
                    }
                }
                TagEnd::List(_) => out.end_list(),
                TagEnd::Item => {
                    out.flush();
                    out.item = None;
                }
                TagEnd::Strong => bold_depth = bold_depth.saturating_sub(1),
                TagEnd::Emphasis => italic_depth = italic_depth.saturating_sub(1),
                TagEnd::Strikethrough => strike_depth = strike_depth.saturating_sub(1),
                TagEnd::Link => {
                    if let Some((url, label)) = link.take() {
                        let label = if label.is_empty() { url.clone() } else { label };
                        out.spans.push(InlineSpan::Link { label, url });
                    }
                }
                TagEnd::Image => {
                    if let Some((src, alt)) = image.take() {
                        if table.is_some() {
                            let label = if alt.is_empty() { src.clone() } else { alt };
                            out.spans.push(InlineSpan::Link { label, url: src });
                        } else {
                            out.push_standalone(BlockKind::Image { alt, src });
                        }
                    }
                }
                TagEnd::TableCell => {
                    let cell = TableCell::new(link_addresses(std::mem::take(&mut out.spans)));
                    if let Some(row) = table.as_mut().and_then(|(_, rows)| rows.last_mut()) {
                        row.push(cell);
                    }
                }
                TagEnd::TableRow => {
                    if top_table_start.is_some()
                        && depth == 1
                        && range.end <= input.len()
                        && input.as_bytes().get(range.end.saturating_sub(1)) == Some(&b'\n')
                        && let Some((_, rows)) = &table
                    {
                        top_table_settled = Some((rows.len(), range.end));
                    }
                }
                TagEnd::Table => {
                    if top_table_start.is_some() && depth == 0 {
                        top_table_end = Some(range.end);
                    }
                    if let Some((alignments, rows)) = table.take() {
                        out.push_standalone(BlockKind::Table {
                            alignments,
                            has_header: true,
                            rows,
                        });
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if let Some((_, buf)) = &mut code {
                    buf.push_str(&text);
                } else if let Some((_, alt)) = &mut image {
                    alt.push_str(&text);
                } else if let Some((_, label)) = &mut link {
                    label.push_str(&text);
                } else {
                    push_styled_span(
                        &mut out.spans,
                        text.into_string(),
                        bold_depth > 0,
                        italic_depth > 0,
                        strike_depth > 0,
                    );
                }
            }
            Event::Code(text) => {
                if let Some((_, buf)) = image.as_mut().or(link.as_mut()) {
                    buf.push_str(&text);
                } else {
                    out.spans.push(InlineSpan::Code(text.into_string()));
                }
            }
            Event::SoftBreak => {
                if let Some((_, buf)) = image.as_mut().or(link.as_mut()) {
                    buf.push(' ');
                } else {
                    out.spans.push(InlineSpan::Text(" ".to_owned()));
                }
            }
            Event::HardBreak => out.spans.push(InlineSpan::Text("\n".to_owned())),
            Event::Rule => out.push_standalone(BlockKind::Rule),
            Event::TaskListMarker(done) => {
                if let Some(item) = &mut out.item {
                    item.marker = ListMarker::Task(done);
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                out.spans.push(InlineSpan::Text(html.into_string()));
            }
            _ => {}
        }
    }
    out.flush();
    let open = detect_open_tail(
        input,
        base_offset,
        has_definitions,
        &out.blocks,
        top_fenced_start,
        top_fenced_end,
        top_table_start,
        top_table_settled,
        top_table_end,
    );
    Parsed { blocks: out.blocks, settled, has_definitions, open }
}

#[allow(clippy::too_many_arguments)]
fn detect_open_tail(
    input: &str,
    base_offset: usize,
    has_definitions: bool,
    blocks: &[MdBlock],
    top_fenced_start: Option<usize>,
    top_fenced_end: Option<usize>,
    top_table_start: Option<usize>,
    top_table_settled: Option<(usize, usize)>,
    top_table_end: Option<usize>,
) -> OpenTail {
    if has_definitions {
        return OpenTail::None;
    }
    let Some(last) = blocks.last() else {
        return OpenTail::None;
    };
    if last.indent != 0.0 || last.quoted {
        return OpenTail::None;
    }
    if let (BlockKind::CodeBlock { code, .. }, Some(start), Some(end)) =
        (&last.kind, top_fenced_start, top_fenced_end)
        && end == input.len()
        && (start == 0 || input.as_bytes()[start - 1] == b'\n')
    {
        let slice = &input[start..];
        if let Some(nl) = slice.find('\n') {
            let open_line = slice[..nl].as_bytes();
            let fence_char = open_line.first().copied().unwrap_or(0);
            if matches!(fence_char, b'`' | b'~') {
                let fence_len = open_line.iter().take_while(|&&b| b == fence_char).count();
                let body = &slice[nl + 1..];
                if fence_len >= 3
                    && !body.as_bytes().contains(&b'\r')
                    && !has_closing_fence_candidate(body, fence_char, fence_len)
                {
                    let eff_len = effective_fence_body_len(body);
                    if code.as_str() == &body[..eff_len] {
                        return OpenTail::FencedCode {
                            fence_char,
                            fence_len,
                            body_start: base_offset + start + nl + 1,
                        };
                    }
                }
            }
        }
    }
    if let (
        BlockKind::Table {
            has_header: true,
            rows,
            ..
        },
        Some(start),
        Some((settled_rows, tail_rel)),
        Some(end),
    ) = (&last.kind, top_table_start, top_table_settled, top_table_end)
        && end == input.len()
        && (start == 0 || input.as_bytes()[start - 1] == b'\n')
        && settled_rows >= 2
        && settled_rows <= rows.len()
    {
        let slice = &input[start..];
        if let Some(nl1) = slice.find('\n')
            && let Some(nl2_rel) = slice[nl1 + 1..].find('\n')
        {
            let prefix_end = start + nl1 + 1 + nl2_rel + 1;
            if prefix_end <= tail_rel && !slice[..nl1 + 1 + nl2_rel + 1].as_bytes().contains(&b'\r')
            {
                return OpenTail::Table {
                    header_prefix: input[start..prefix_end].to_owned(),
                    settled_rows,
                    tail_start: base_offset + tail_rel,
                };
            }
        }
    }
    OpenTail::None
}

/// Makes links of the web addresses written out in plain text.
fn link_addresses(spans: Vec<InlineSpan>) -> Vec<InlineSpan> {
    // Fast path: skip allocating when there are no adjacent `Text` spans and no `"http"`.
    let mut needs_merge = false;
    let mut has_http = false;
    let mut prev_text = false;
    for span in &spans {
        if let InlineSpan::Text(t) = span {
            if prev_text {
                needs_merge = true;
            }
            if !has_http && t.contains("http") {
                has_http = true;
            }
            prev_text = true;
        } else {
            prev_text = false;
        }
    }
    if !needs_merge && !has_http {
        return spans;
    }

    // The parser splits text at characters that could have been markup, such as "_".
    let merged = if needs_merge {
        let mut merged: Vec<InlineSpan> = Vec::with_capacity(spans.len());
        for span in spans {
            match (merged.last_mut(), span) {
                (Some(InlineSpan::Text(text)), InlineSpan::Text(more)) => text.push_str(&more),
                (_, span) => merged.push(span),
            }
        }
        merged
    } else {
        spans
    };
    if !has_http {
        return merged;
    }

    let mut out = Vec::with_capacity(merged.len());
    for span in merged {
        let InlineSpan::Text(text) = span else {
            out.push(span);
            continue;
        };
        if !text.contains("http") || web_address(&text).is_none() {
            out.push(InlineSpan::Text(text));
            continue;
        }
        let mut rest = text.as_str();
        while let Some(range) = web_address(rest) {
            if range.start > 0 {
                out.push(InlineSpan::Text(rest[..range.start].to_owned()));
            }
            let url = rest[range.clone()].to_owned();
            out.push(InlineSpan::Link { label: url.clone(), url });
            rest = &rest[range.end..];
        }
        if !rest.is_empty() {
            out.push(InlineSpan::Text(rest.to_owned()));
        }
    }
    out
}

/// Where the first web address in `text` is, without the punctuation of the sentence around it.
fn web_address(text: &str) -> Option<Range<usize>> {
    let starts = text.match_indices("http").filter(|(at, _)| {
        !text[..*at].ends_with(char::is_alphanumeric)
    });
    for (start, _) in starts {
        let address = &text[start..];
        let Some(host) = ["https://", "http://"].iter().find_map(|s| address.strip_prefix(s)) else {
            continue;
        };
        let scheme = address.len() - host.len();
        let ends = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`');
        let mut address = &address[..address.find(ends).unwrap_or(address.len())];
        loop {
            let unopened = |open, close| {
                address.ends_with(close) && address.matches(close).count() > address.matches(open).count()
            };
            let outside = address.ends_with(['.', ',', ':', ';', '!', '?', '\'', '*', '…'])
                || unopened('(', ')')
                || unopened('[', ']')
                || unopened('{', '}');
            if !outside {
                break;
            }
            address = &address[..address.char_indices().next_back()?.0];
        }
        if address.len() > scheme {
            return Some(start..start + address.len());
        }
    }
    None
}

fn push_styled_span(
    spans: &mut Vec<InlineSpan>,
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
) {
    if text.is_empty() {
        return;
    }
    spans.push(if strike {
        InlineSpan::Strikethrough(text)
    } else if bold && italic {
        InlineSpan::BoldItalic(text)
    } else if bold {
        InlineSpan::Bold(text)
    } else if italic {
        InlineSpan::Italic(text)
    } else {
        InlineSpan::Text(text)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_that_is_being_written_looks_like_code_shown_at_once() {
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let key = LayoutCacheKey::new(&p, 13.0);
        let code = "/* a comment\n over lines */\n\nfn next(cart: &Cart) -> bool {\n    \"é\n  text\"\n}\n\n";
        for lang in ["rust", "ts", "no such language"] {
            let mut lines = CodeLines::new(lang, key);
            for end in (1..=code.len()).filter(|&end| code.is_char_boundary(end)) {
                let job = lines.job(&code[..end], &p, 13.0);
                assert_eq!(job.text, code[..end]);
                assert_eq!(job, highlight_code_job(&code[..end], lang, &p, 13.0), "{lang} {end}");
            }
        }
    }

    #[test]
    fn a_growing_code_block_keeps_only_lines_that_still_hold() {
        let ctx = egui::Context::default();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        while !is_ready("rust", "fn a() {}", &ctx) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let show = |md: &mut CachedMarkdown, size: f32| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                md.render(ui, &p, MdStyle { font_size: size, code_font_size: size, muted: false }, None);
            });
            output.textures_delta.clear();
            let last = md.blocks.iter().rev().find(|b| matches!(b.kind, BlockKind::CodeBlock { .. }));
            last.map(|b| (b.cache.lines.is_some(), b.cache.galley.as_ref().expect("laid out").job.clone()))
        };
        let mut md = CachedMarkdown::from_text(String::new());
        let mut source = String::new();
        for (delta, size, keeps) in [
            ("```rust\nfn a() {\n", 13.0, false),
            ("    let b = 1;\n", 13.0, true),
            ("    let c = \"x\"", 13.0, true),
            (";\n}\n``", 15.0, true),
            ("`\n", 15.0, true),
            ("\nText\n", 15.0, false),
        ] {
            source.push_str(delta);
            md.append(delta);
            let (kept, job) = show(&mut md, size).expect("a code block");
            let (_, whole) = show(&mut CachedMarkdown::from_text(source.clone()), size).expect("a code block");
            assert_eq!(job, whole, "{source:?}");
            assert_eq!(kept, keeps, "{source:?}");
        }
    }

    #[test]
    fn code_that_goes_on_sideways_fades_out() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0));
        for (width, fades) in [(10, false), (200, true)] {
            let mut shown = 0;
            for _ in 0..3 {
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let mut output = ctx.run_ui(input, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Frame::new().fill(Color32::DARK_GRAY).show(ui, |ui| {
                            code_area(ui, "code", "x".repeat(width));
                        });
                    });
                });
                output.textures_delta.clear();
                let is_fade = |shape: &&egui::epaint::ClippedShape| match &shape.shape {
                    egui::Shape::Mesh(mesh) => {
                        mesh.calc_bounds().is_finite() && mesh.vertices.iter().any(|v| v.color.a() > 0)
                    }
                    _ => false,
                };
                shown = output.shapes.iter().filter(is_fade).count();
            }
            assert_eq!(shown > 0, fades, "{width}");
        }
    }

    fn text_of(spans: &[InlineSpan]) -> String {
        spans.iter().map(InlineSpan::text).collect()
    }

    #[test]
    fn an_excerpt_has_the_prose_only() {
        let text = "# Plan\n\nThe **new** `flow`:\n\n```mermaid\nA --> B\n```\n\n- one\n- [two](https://example.com)\n";
        let mut md = CachedMarkdown::from_text(text.to_owned());
        assert_eq!(md.excerpt(100), "Plan\nThe new flow:\n• one\n• two");
        assert_eq!(md.excerpt(9), "Plan\nThe…");
        md.append("\nMore.");
        assert!(md.excerpt(100).ends_with("More."));
    }

    #[test]
    fn inline_code_has_no_fill_behind_the_space_it_wraps_at() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(Default::default(), |ui| {
            let spans = [InlineSpan::Code("aaaa bbbb cccc".to_owned())];
            let p = Palette::for_theme(crate::theme::ThemeKind::Light);
            let mut job = build_inline_job(&spans, &p, 14.0, Weight::Regular, p.foreground);
            job.wrap.max_width = 70.0;
            let wrapped = ui.painter().layout_job(job);
            let job = without_fill_at_wraps(&wrapped).unwrap();
            let galley = ui.painter().layout_job(job);
            let texts = |galley: &Galley| galley.rows.iter().map(|row| row.text()).collect::<Vec<_>>();
            assert_eq!(texts(&wrapped), texts(&galley));
            assert!(galley.rows.len() > 1);
            for (before, row) in wrapped.rows.iter().zip(&galley.rows).take(1) {
                assert!(row.visuals.mesh_bounds.right() < before.visuals.mesh_bounds.right());
            }
            assert!(without_fill_at_wraps(&galley).is_none_or(|job| job == *galley.job));
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn a_row_that_starts_with_code_starts_at_its_fill() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(Default::default(), |ui| {
            let spans = [
                InlineSpan::Text("aaaa bbbb ".to_owned()),
                InlineSpan::Code("cccc".to_owned()),
            ];
            let p = Palette::for_theme(crate::theme::ThemeKind::Light);
            let mut job = build_inline_job(&spans, &p, 14.0, Weight::Regular, p.foreground);
            job.wrap.max_width = 76.0;
            let mut galley = ui.painter().layout_job(job);
            align_filled_rows(&mut galley);
            let starts: Vec<_> = galley
                .rows
                .iter()
                .map(|row| (row.text(), row.pos.x + row.glyphs[0].pos.x))
                .collect();
            assert_eq!(starts, [("aaaa bbbb ".to_owned(), 0.0), ("cccc".to_owned(), 4.0)]);
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn web_addresses_in_text_are_links() {
        let linked = |source: &str| {
            let blocks = parse_markdown(source, 0).blocks;
            let BlockKind::Paragraph { spans } = &blocks[0].kind else {
                panic!("expected a paragraph");
            };
            assert_eq!(text_of(spans), source);
            let urls = spans.iter().filter_map(|span| match span {
                InlineSpan::Link { url, .. } => Some(url.clone()),
                _ => None,
            });
            urls.collect::<Vec<_>>()
        };
        assert_eq!(linked("See https://a.dev/x_y_z?q=1."), ["https://a.dev/x_y_z?q=1"]);
        assert_eq!(linked("(http://a.dev/b_(c)), https://b.dev"), ["http://a.dev/b_(c)", "https://b.dev"]);
        assert!(linked("xhttps://a.dev and https:// and http").is_empty());
    }

    #[test]
    fn a_line_under_wrapped_text_leaves_out_the_space_at_the_wrap() {
        let ctx = egui::Context::default();
        let mut parts = Vec::new();
        let output = ctx.run_ui(Default::default(), |ui| {
            let job = LayoutJob::simple(
                "aaaa bbbb cc".to_owned(),
                FontId::monospace(10.0),
                Color32::WHITE,
                40.0,
            );
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            parts = row_parts(&galley, 2..12).collect();
            let row = &galley.rows[0];
            assert_eq!(row.glyphs.last().map(|g| g.chr), Some(' '));
            assert_eq!(parts[0].0.left(), row.glyphs[2].pos.x);
            assert_eq!(parts[0].0.right(), row.glyphs[3].max_x());
            assert_eq!(row_parts(&galley, 0..2).count(), 1);
        });
        output.drop_without_applying_deltas();
        assert_eq!(parts.len(), 3);
        assert!(parts.windows(2).all(|p| p[0].0.bottom() <= p[1].0.top()));
    }

    #[test]
    fn a_streamed_document_reads_like_the_whole() {
        const PARTS: &[&str] = &[
            "\n", "\n", "\n", "\n\n", "\n\n", " ", "  ", "    ", "\t", "\r\n", "a", "word ", "b c", "1", "2", "10", ". ", ") ",
            "-", "- ", "* ", "+ ", "1. ", "2. ", "- [ ] ", "- [x] ", "#", "# ", "### ", "=", "===", "---", "***", "> ", ">", "```", "```rust\n",
            "~~~", "`", "``", "**", "*", "_", "~~", "|", "| a | b |\n", "|---|---|\n", "| 1 | 2 |\n", ":-:", "[", "]", "[a]", "[a]: ", "(", ")",
            "[x](http://y.z)", "![i](j.png)", "http://a.b/c", "<", "<div>", "</div>", "<!--", "-->", "<b>", "&amp;", "\\", "é", "—",
        ];
        let documents = std::env::var("TPUI_FUZZ").map_or(2_000, |n| n.parse().expect("a number"));
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % below
        };
        let mut settled = 0;
        for _ in 0..documents {
            let mut md = CachedMarkdown::default();
            for _ in 0..2 + next(40) {
                md.append(PARTS[next(PARTS.len())]);
                md.ensure_parsed();
                let whole = parse_markdown(&md.source, 0).blocks;
                let same = whole.len() == md.blocks.len()
                    && whole.iter().zip(&md.blocks).all(|(a, b)| {
                        a.indent == b.indent && a.quoted == b.quoted && block_kind_eq(&a.kind, &b.kind)
                    });
                assert!(same, "{:?}\nwhole: {whole:#?}\nstreamed: {:#?}", md.source, md.blocks);
            }
            settled += usize::from(md.settled.blocks > 0);
        }
        assert!(settled > documents / 4, "only {settled} of {documents} documents settled");
    }

    #[test]
    fn a_growing_table_keeps_the_layout_of_its_cells() {
        let mut md = CachedMarkdown::from_text("| a | b |\n|---|---|\n| 1 | 2 |\n| 3".to_owned());
        let widths = |md: &mut CachedMarkdown| {
            let BlockKind::Table { rows, .. } = &mut md.blocks[0].kind else {
                panic!("expected a table");
            };
            let key = LayoutCacheKey::new(&Palette::for_theme(crate::theme::ThemeKind::Light), 14.0);
            let had: Vec<_> = rows.iter().flatten().map(|cell| cell.natural_width.is_some()).collect();
            rows.iter_mut().flatten().for_each(|cell| cell.natural_width = Some((key, 1.0)));
            had
        };
        widths(&mut md);
        md.append("4 | 5 |\n");
        md.ensure_parsed();
        assert_eq!(widths(&mut md), [true, true, true, true, false, false]);
    }

    /// Each block as `indent|kind|text`.
    fn outline(source: &str) -> Vec<String> {
        parse_markdown(source, 0)
            .blocks
            .iter()
            .map(|block| {
                let (kind, text) = match &block.kind {
                    BlockKind::Heading { level, spans } => (format!("h{level}"), text_of(spans)),
                    BlockKind::Paragraph { spans } => ("p".to_owned(), text_of(spans)),
                    BlockKind::CodeBlock { lang, code } => (format!("code {lang}"), code.clone()),
                    BlockKind::Image { alt, .. } => ("img".to_owned(), alt.clone()),
                    BlockKind::ListItem { marker, spans, .. } => {
                        (format!("{marker:?}"), text_of(spans))
                    }
                    BlockKind::Table { rows, .. } => ("table".to_owned(), rows.len().to_string()),
                    BlockKind::Rule => ("rule".to_owned(), String::new()),
                };
                let quote = if block.quoted { ">" } else { "" };
                format!("{quote}{:.2}|{kind}|{text}", block.indent)
            })
            .collect()
    }

    #[test]
    fn content_after_an_item_keeps_its_indent() {
        assert_eq!(
            outline("- one\n\n  more\n\n  ```sh\n  ls\n  ```\n  - nested\n\nafter"),
            [
                "1.50|Bullet|one",
                "1.50|p|more",
                "1.50|code sh|ls",
                "3.00|Bullet|nested",
                "0.00|p|after",
            ]
        );
    }

    #[test]
    fn long_ordered_lists_make_room_for_their_numbers() {
        let items: String = (1..=10).map(|n| format!("{n}. x\n")).collect();
        let blocks = outline(&items);
        assert_eq!(blocks.first().map(String::as_str), Some("2.12|Number(1)|x"));
        assert_eq!(blocks.last().map(String::as_str), Some("2.12|Number(10)|x"));
    }

    #[test]
    fn a_quote_keeps_its_paragraphs_and_lists() {
        assert_eq!(
            outline("> a\n>\n> - b\n\nc"),
            [">0.00|p|a", ">1.50|Bullet|b", "0.00|p|c"]
        );
    }

    #[test]
    fn task_markers_and_tables_parse() {
        assert_eq!(
            outline("- [x] done\n- [ ] open\n\n| a | b |\n|---|--:|\n| 1 | 2 |"),
            ["1.50|Task(true)|done", "1.50|Task(false)|open", "0.00|table|2"]
        );
    }

    #[test]
    fn columns_shrink_only_when_they_must() {
        assert_eq!(column_widths(&[50.0, 60.0], 200.0, 40.0), [50.0, 60.0]);
        // The narrow column keeps its width; the wide ones split the rest.
        assert_eq!(
            column_widths(&[50.0, 400.0, 300.0], 450.0, 40.0),
            [50.0, 200.0, 200.0]
        );
        // Too many columns: each stops at the minimum and the table scrolls.
        assert_eq!(column_widths(&[90.0; 5], 200.0, 60.0), [60.0; 5]);
    }

    #[test]
    fn line_heights_are_even() {
        assert_eq!(line_height(15.0, 1.4), 22.0);
        assert_eq!(line_height(12.0, 1.45), 18.0);
    }
}
