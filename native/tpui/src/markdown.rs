use crate::highlight::{LineHighlighter, Tokens, append_line, is_ready, prepare, tokens};
use crate::icons::{FileIcon, Icon};
use crate::session::kept_scroll;
use crate::state::{error_text, home_relative};
use crate::theme::{Palette, ui_font};
use crate::ui::explorer::{sub_bar, sub_bar_height};
use crate::ui::find;
use crate::ui::widgets::{
    IconButton, ScrollKey, Tone, copy_button, dialog_backdrop, empty_state, hairline, hover_fill, notice, paint_edge_fade,
    paint_file_icon, paint_icon, paint_truncated_text, scroll_with_key, segmented_control, titled_block,
};
use egui::emath::GuiRounding as _;
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Galley, Layout, Margin, Rect, Response, Sense,
    Stroke, StrokeKind, TextFormat, Ui, UiBuilder, Vec2, pos2,
    text::{ByteIndex, LayoutJob, LayoutSection},
    vec2,
};
use crate::win2k;
use fastframe_fonts::Weight;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

/// The finished lines of a code block shaped incrementally as `PlacedRow`s.
/// While a code block streams, only newly completed lines and the trailing line are highlighted
/// and shaped; finished `Arc<Row>`s are retained in place without cloning or re-hashing prior
/// `LayoutSection`s.
#[derive(Clone, Debug)]
struct CodeLines {
    gkey: GalleyCacheKey,
    /// Highlighter state right after the lines in `tokens`.
    highlighter: Option<LineHighlighter>,
    /// Of the finished lines at least. They hold in all colours and sizes.
    tokens: Arc<Tokens>,
    /// Incrementally updated galley; mutated in place via `Arc::make_mut` when unique.
    galley: Arc<Galley>,
    /// Byte length of completed lines (including their `\n`s) in `galley.job.text`.
    finished_len: usize,
    finished_lines: usize,
    finished_rows: usize,
    finished_rect: Rect,
    finished_mesh_bounds: Rect,
    finished_vertices: usize,
    finished_indices: usize,
}

impl CodeLines {
    fn new(highlighter: Option<LineHighlighter>, tokens: Arc<Tokens>, gkey: GalleyCacheKey, ppp: f32) -> Self {
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        job.wrap.break_anywhere = false;
        let galley = Arc::new(Galley::concat(Arc::new(job), &[], ppp));
        Self {
            gkey,
            highlighter,
            tokens,
            galley,
            finished_len: 0,
            finished_lines: 0,
            finished_rows: 0,
            finished_rect: Rect::ZERO,
            finished_mesh_bounds: Rect::NOTHING,
            finished_vertices: 0,
            finished_indices: 0,
        }
    }

    /// Updates `self.galley` to match `code`, highlighting and shaping only lines past
    /// `self.finished_len`.
    fn update(&mut self, ui: &Ui, p: &Palette, font_size: f32, code: &str) -> Arc<Galley> {
        let ppp = f32::from_bits(self.gkey.ppp_bits);
        let format = TextFormat {
            font_id: FontId::new(font_size, FontFamily::Monospace),
            color: p.foreground,
            line_height: Some(line_height(font_size, 1.45)),
            ..Default::default()
        };
        let g = Arc::make_mut(&mut self.galley);
        g.rows.truncate(self.finished_rows);
        g.rect = self.finished_rect;
        g.mesh_bounds = self.finished_mesh_bounds;
        g.num_vertices = self.finished_vertices;
        g.num_indices = self.finished_indices;
        {
            let job = Arc::make_mut(&mut g.job);
            job.text.truncate(self.finished_len);
            job.text.push_str(&code[self.finished_len..]);
            job.wrap.max_width = f32::INFINITY;
            job.wrap.break_anywhere = false;
            job.sections.clear();
            if !job.text.is_empty() {
                job.sections.push(LayoutSection {
                    leading_space: 0.0,
                    wrap_indent: 0.0,
                    byte_range: ByteIndex(0)..ByteIndex(job.text.len()),
                    format: format.clone(),
                });
            }
        }

        if code.is_empty() {
            return Arc::clone(&self.galley);
        }

        let append_shaped = |g: &mut Galley, line: &str, spans: &[crate::highlight::Span], ends_with_newline: bool| {
            let mut line_job = LayoutJob::default();
            line_job.wrap.max_width = f32::INFINITY;
            line_job.wrap.break_anywhere = false;
            if line.is_empty() {
                line_job.append("", 0.0, format.clone());
            } else {
                append_line(&mut line_job, line, spans, &format, p);
            }
            let shaped = ui.painter().layout_job(line_job);
            let y_off = g.rect.height();
            for placed in &shaped.rows {
                let new_pos = (placed.pos + y_off * Vec2::Y).round_to_pixels(ppp);
                g.mesh_bounds |= placed.row.visuals.mesh_bounds.translate(new_pos.to_vec2());
                g.rect |= Rect::from_min_size(new_pos, placed.row.size);
                let mut row = placed.clone();
                row.pos = new_pos;
                row.ends_with_newline = ends_with_newline;
                g.rows.push(row);
            }
            g.num_vertices += shaped.num_vertices;
            g.num_indices += shaped.num_indices;
        };

        let mut rest = &code[self.finished_len..];
        while let Some((line, after)) = rest.split_once('\n') {
            if self.finished_lines == self.tokens.len() {
                let spans = self.highlighter.as_mut().map(|h| h.next_line(line));
                Arc::make_mut(&mut self.tokens).push(spans.unwrap_or_default());
            }
            append_shaped(g, line, self.tokens.line(self.finished_lines), true);
            self.finished_len += line.len() + 1;
            self.finished_lines += 1;
            rest = after;
        }
        self.finished_rows = g.rows.len();
        self.finished_rect = g.rect;
        self.finished_mesh_bounds = g.mesh_bounds;
        self.finished_vertices = g.num_vertices;
        self.finished_indices = g.num_indices;

        if self.finished_lines < self.tokens.len() {
            append_shaped(g, rest, self.tokens.line(self.finished_lines), false);
        } else {
            let highlighter = self.highlighter.clone().filter(|_| !rest.is_empty());
            let spans = highlighter.map(|mut h| h.next_line(rest));
            append_shaped(g, rest, spans.as_deref().unwrap_or(&[]), false);
        }
        g.rect = g.rect.round_ui();

        Arc::clone(&self.galley)
    }
}

fn highlight_code_job(code: &str, lang: &str, p: &Palette, font_size: f32) -> LayoutJob {
    let format = TextFormat {
        font_id: FontId::new(font_size, FontFamily::Monospace),
        color: p.foreground,
        line_height: Some(line_height(font_size, 1.45)),
        ..Default::default()
    };
    let tokens = tokens(lang, code);
    let mut job = LayoutJob::default();
    for (at, line) in code.split('\n').enumerate() {
        if at > 0 {
            job.append("\n", 0.0, format.clone());
        }
        append_line(&mut job, line, tokens.as_ref().map_or(&[], |t| t.line(at)), &format, p);
    }
    job
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutCacheKey {
    dark: bool,
    surface0: Color32,
    code_fill: Color32,
    foreground: Color32,
    accent: Color32,
    font_size_bits: u32,
}

impl LayoutCacheKey {
    fn new(p: &Palette, font_size: f32) -> Self {
        Self {
            dark: p.dark,
            surface0: p.surface0,
            code_fill: p.surface2,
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

/// Cache each block’s `LayoutJob` and shaped `Arc<Galley>`. Steady frames allocate nothing and shape no
/// text.
#[derive(Clone, Debug, Default)]
pub struct CachedJob {
    job_key: Option<LayoutCacheKey>,
    job: Option<Arc<LayoutJob>>,
    galley_key: Option<GalleyCacheKey>,
    galley: Option<Arc<Galley>>,
    /// Holds code without colours, as its grammar was not ready.
    plain: bool,
    /// True while code is streaming (worth caching finished lines).
    grows: bool,
    lines: Option<Box<CodeLines>>,
}

impl CachedJob {
    fn code_galley(&mut self, ui: &Ui, p: &Palette, size: f32, lang: &str, code: &str) -> Arc<Galley> {
        if (self.galley.is_none() && self.lines.is_none()) || self.plain {
            let plain = !is_ready(lang, code, ui.ctx());
            if self.plain != plain {
                *self = Self { plain, grows: self.grows, ..Self::default() };
            }
        }
        let lang = if self.plain { "" } else { lang };
        let layout_key = LayoutCacheKey::new(p, size);
        let (ppp_bits, atlas_resets) = crate::ui::widgets::frame_render_metrics(ui.ctx());
        let gkey = GalleyCacheKey {
            layout: layout_key,
            wrap_width_px: u32::MAX,
            ppp_bits,
            atlas_resets,
        };
        if self.galley_key == Some(gkey)
            && let Some(ref g) = self.galley
            && g.text() == code
        {
            return Arc::clone(g);
        }
        if let Some(ref lines) = self.lines
            && lines.gkey == gkey
            && lines.galley.text() == code
        {
            return Arc::clone(&lines.galley);
        }

        // Drop any extra Arc reference in `self.galley` so `lines.galley` can mutate in place.
        self.galley = None;
        let ppp = f32::from_bits(ppp_bits);
        let old = self.lines.take().filter(|l| {
            code.len() >= l.finished_len
                && code.as_bytes()[..l.finished_len] == l.galley.job.text.as_bytes()[..l.finished_len]
        });
        let mut now = match old {
            Some(lines) if lines.gkey == gkey => lines,
            Some(lines) => Box::new(CodeLines::new(lines.highlighter, lines.tokens, gkey, ppp)),
            None if self.grows => Box::new(CodeLines::new(LineHighlighter::new(lang), Arc::default(), gkey, ppp)),
            None => Box::new(CodeLines::new(None, tokens(lang, code).unwrap_or_default(), gkey, ppp)),
        };
        let galley = now.update(ui, p, size, code);
        self.galley_key = Some(gkey);
        if self.grows {
            self.lines = Some(now);
        } else {
            self.galley = Some(Arc::clone(&galley));
        }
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
    pub fn text(&self) -> &str {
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

    /// The same style around `text`. A link becomes plain text.
    fn restyle(&self, text: String) -> Self {
        match self {
            Self::Text(_) | Self::Link { .. } => Self::Text(text),
            Self::Bold(_) => Self::Bold(text),
            Self::Italic(_) => Self::Italic(text),
            Self::BoldItalic(_) => Self::BoldItalic(text),
            Self::Strikethrough(_) => Self::Strikethrough(text),
            Self::Code(_) => Self::Code(text),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMarker {
    Bullet,
    Number(u64),
    Task(bool),
}

/// The style, scale and font atlas used to measure a cell.
type TableMeasureKey = (LayoutCacheKey, u32, u32);

#[derive(Clone, Debug)]
pub struct TableCell {
    spans: Vec<InlineSpan>,
    cache: CachedJob,
    natural_width: Option<(TableMeasureKey, f32)>,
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
        /// First item of its list.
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
    natural_key: Option<TableMeasureKey>,
    measured_rows: usize,
    natural_cols: Vec<f32>,
    layout_key: Option<(LayoutCacheKey, u32, u32, u32)>,
    widths: Vec<f32>,
    row_heights: Vec<f32>,
}

#[derive(Clone, Debug)]
struct MdBlock {
    kind: BlockKind,
    /// List nesting indent in ems.
    indent: f32,
    quoted: bool,
    cache: CachedJob,
    table_cache: Option<Box<TableCache>>,
    /// Last painted height (0 before first paint).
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

pub(crate) fn request_file_preview(ctx: &egui::Context, path: PathBuf) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("markdown_preview_request"), path));
    ctx.request_repaint();
}

type FilePreview = (PathBuf, Result<CachedMarkdown, String>);

fn file_preview_id() -> egui::Id {
    egui::Id::unique("markdown_file_preview")
}

pub(crate) fn is_file_preview_open(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Option<FilePreview>>(file_preview_id()).is_some())
}

/// Shows the document a link led to over the window, until it is closed.
pub(crate) fn show_file_preview(ctx: &egui::Context, p: &Palette, style: MdStyle) {
    const MAX_WIDTH: f32 = 960.0;
    /// Keeps the last row clear of the rounded corners.
    const BOTTOM: f32 = 12.0;
    let request = ctx.data_mut(|data| {
        data.remove_temp::<PathBuf>(egui::Id::unique("markdown_preview_request"))
    });
    let previous = ctx
        .data_mut(|data| data.remove_temp::<Option<FilePreview>>(file_preview_id()))
        .flatten();
    let preview = request.map(|path| {
        let document = read_file_preview(&path).map(CachedMarkdown::from_text);
        (path, document)
    });
    let Some((path, mut document)) = preview.or(previous) else {
        return;
    };
    // Keys would still go to a text field behind the document.
    if ctx.text_edit_focused() {
        ctx.memory_mut(|m| m.stop_text_input());
    }
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    let is_markdown = matches!(extension.as_str(), "md" | "markdown");
    let panel = file_preview_id().with(&path);
    let mode_id = panel.with("source");
    let error_id = panel.with("browser_error");
    let mut source = !is_markdown || ctx.data(|data| data.get_temp::<bool>(mode_id)).unwrap_or(false);
    let mut close = dialog_backdrop(ctx, p, panel);
    close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if let Some(key) = ScrollKey::take(ctx) {
        key.set(ctx);
    }

    let screen = ctx.viewport_rect();
    let margin = (screen.size().min_elem() * 0.05).clamp(12.0, 48.0);
    let size = vec2((screen.width() - 2.0 * margin).min(MAX_WIDTH), screen.height() - 2.0 * margin);
    let content = |ui: &mut Ui| {
        // The frame adds a 1 pt border on each side.
        ui.set_width((size.x - 2.0).floor());
        ui.set_height((size.y - 2.0 - BOTTOM).floor());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        sub_bar(ui, p, sub_bar_height(), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close |= IconButton::new(Icon::X, "Close").shortcut("Esc").show(ui, p).clicked();
                let tip = if is_markdown { "Open in browser" } else { "Open externally" };
                if IconButton::new(Icon::ExternalLink, tip).show(ui, p).clicked() {
                    let opened = if is_markdown {
                        let url = crate::browser::path_to_file_url(&path);
                        crate::browser::open_link(ui.ctx(), &url, None, true)
                    } else {
                        crate::browser::open_external_file(&path)
                    };
                    ui.data_mut(|data| {
                        data.remove::<String>(error_id);
                        if let Err(error) = opened {
                            data.insert_temp(error_id, error);
                        }
                    });
                }
                if let Ok(document) = &document {
                    let tip = if is_markdown { "Copy Markdown" } else { "Copy file" };
                    copy_button(ui, p, tip, &document.source);
                    if is_markdown
                        && let Some(picked) =
                            segmented_control(ui, p, &[(false, "Preview"), (true, "Source")], source)
                    {
                        source = picked;
                        ui.data_mut(|data| data.insert_temp(mode_id, source));
                    }
                }
                show_file_name(ui, p, &path);
            });
        });
        if let Some(error) = ui.data(|data| data.get_temp::<String>(error_id)) {
            egui::Frame::new().inner_margin(Margin { left: 12, right: 12, top: 12, bottom: 0 }).show(ui, |ui| {
                notice(ui, p, Icon::CircleAlert, Tone::Danger, &error);
            });
        }
        let document = match &mut document {
            Ok(document) => document,
            Err(error) => {
                empty_state(ui, p, Icon::CircleAlert, "Cannot show this file", error, None);
                return;
            }
        };
        scroll_with_key(ui, ui.available_height(), true);
        let scroll = egui::ScrollArea::vertical().id_salt(("document", source)).auto_shrink(false).show(ui, |ui| {
            if source {
                let syntax = if is_markdown { "markdown" } else { extension.as_str() };
                let job = highlighted_source(ui, p, &document.source, syntax, style.code_font_size);
                code_area(ui, "source", job.as_ref().clone());
            } else {
                let gutter = ((ui.available_width() - 680.0) / 2.0).clamp(16.0, 120.0);
                egui::Frame::new().inner_margin(Margin::symmetric(gutter.round() as i8, 20)).show(ui, |ui| {
                    let cwd = path.parent().and_then(|parent| parent.to_str());
                    document.render(ui, &p.on_card(), style, cwd);
                });
            }
        });
        // How far the reader is, on the rule under the bar.
        let travel = scroll.content_size.y - scroll.inner_rect.height();
        if !source && travel > 1.0 {
            let fraction = (scroll.state.clamped_offset().y / travel).clamp(0.0, 1.0);
            let view = scroll.inner_rect;
            let done = Rect::from_min_size(view.left_top() - vec2(0.0, 1.0), vec2(view.width() * fraction, 2.0));
            ui.painter().with_clip_rect(ui.max_rect()).rect_filled(done, 0.0, p.accent_bright);
        }
    };
    egui::Area::new(panel)
        .order(egui::Order::Foreground)
        .fixed_pos((screen.center() - size * 0.5).floor())
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.surface1)
                .stroke(Stroke::new(1.0, p.surface1.blend(p.border_accent)))
                .corner_radius(egui::CornerRadius::same(12))
                .shadow(ui.visuals().window_shadow)
                .inner_margin(Margin { bottom: BOTTOM as i8, ..Margin::ZERO })
                .show(ui, content);
        });
    if !close {
        ctx.data_mut(|data| data.insert_temp(file_preview_id(), Some((path, document))));
    }
}

/// Paints filename followed by parent folder in remaining bar width.
fn show_file_name(ui: &Ui, p: &Palette, path: &std::path::Path) {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let folder = path.parent().map(home_relative).unwrap_or_default();
    let rect = ui.available_rect_before_wrap();
    let cy = rect.center().y;
    paint_file_icon(ui, FileIcon::for_name(&name), pos2(rect.left() + 12.0, cy), 16.0);
    let left = rect.left() + 28.0;
    let width = (rect.right() - left - 12.0).max(0.0);
    let font = ui_font(Weight::Medium, 13.0);
    let shown = paint_truncated_text(ui.painter(), left, cy, width, &name, font, p.foreground);
    if width > shown + 40.0 {
        let room = width - shown - 8.0;
        let font = ui_font(Weight::Regular, 12.0);
        paint_truncated_text(ui.painter(), left + shown + 8.0, cy, room, &folder, font, p.foreground_extra_muted);
    }
}

fn read_file_preview(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read as _;
    const MAX_BYTES: u64 = 2 * 1024 * 1024;
    let metadata = std::fs::metadata(path).map_err(|err| error_text(&err))?;
    if !metadata.is_file() {
        return Err("The link does not lead to a file".into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|err| error_text(&err))?;
    if text.len() as u64 > MAX_BYTES {
        return Err("It is larger than 2 MiB".into());
    }
    Ok(text)
}

/// Tracks a top-level column-0 unclosed fenced code block at the end of `source` so streamed
/// chunks that cannot close the fence append in O(delta) without re-running `pulldown_cmark`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OpenFence {
    fence_char: u8,
    trailing_newlines: usize,
    /// Trailing 1..=3 ASCII spaces on an incomplete final line, which `pulldown_cmark` defers
    /// until a non-space byte or newline arrives (since 0..=3 spaces may start a closing fence).
    pending_spaces: u8,
}

pub fn may_have_code_markup(text: &str) -> bool {
    text.contains('`') || text.contains("~~~")
}

const PREVIEW_SOURCE: usize = 4096;

/// The whole lines in the first `max` bytes of `text`, or those bytes when a line is longer.
fn first_lines(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let head = &text[..text.floor_char_boundary(max)];
    head.rfind('\n').map_or(head, |end| &head[..end])
}

/// Pre-parsed markdown with per-block `LayoutJob` and `Galley` caching and height culling.
#[derive(Clone, Debug, Default)]
pub struct CachedMarkdown {
    pub source: String,
    blocks: Vec<MdBlock>,
    parsed_len: usize,
    settled: Settled,
    open_fence: Option<OpenFence>,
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
        let Parsed { blocks, settled, open_fence, .. } = parse_markdown(&text);
        Self { blocks, parsed_len: text.len(), source: text, settled, open_fence }
    }

    pub fn append(&mut self, delta: &str) {
        self.source.push_str(delta);
    }

    /// True if this document contains any standalone inline image blocks.
    pub fn has_image_blocks(&self) -> bool {
        if self.parsed_len == self.source.len() {
            self.blocks.iter().any(|b| matches!(b.kind, BlockKind::Image { .. }))
        } else {
            self.source.contains("![")
        }
    }

    /// Number of standalone inline image blocks in this document.
    pub fn image_block_count(&self) -> usize {
        if self.parsed_len == self.source.len() {
            self.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Image { .. })).count()
        } else {
            self.source.matches("![").count()
        }
    }

    /// Sources of parsed standalone inline image blocks in this document.
    pub fn image_sources(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().filter_map(|b| match &b.kind {
            BlockKind::Image { src, .. } => Some(src.as_str()),
            _ => None,
        })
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
            parsed = parse_markdown(&self.source).blocks;
            &parsed
        };
        let mut out = String::new();
        for block in blocks {
            let Some((mark, spans)) = block.prose() else {
                continue;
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

    /// The prose at the start on one line with its inline styles, cut at `max_chars`. Leaves out a
    /// paragraph that only introduces a block, unless it is all there is. Reads at most
    /// [`PREVIEW_SOURCE`] bytes of a message that grew since it was parsed.
    pub fn preview_spans(&self, max_chars: usize) -> Vec<InlineSpan> {
        self.preview(max_chars, false)
    }

    /// Like [`Self::preview_spans`], with each block on a line of its own and a name in the place of
    /// code, tables and images.
    pub fn preview_lines(&self, max_chars: usize) -> Vec<InlineSpan> {
        self.preview(max_chars, true)
    }

    fn preview(&self, max_chars: usize, in_lines: bool) -> Vec<InlineSpan> {
        let parsed;
        let blocks = if self.parsed_len == self.source.len() {
            &self.blocks
        } else {
            parsed = parse_markdown(first_lines(&self.source, PREVIEW_SOURCE)).blocks;
            &parsed
        };
        let introduces = |i: usize| blocks[i].ends_in_colon() && blocks.get(i + 1).is_some_and(|next| next.stand_in().is_some());
        let skips = !in_lines && (0..blocks.len()).any(|i| blocks[i].prose().is_some() && !introduces(i));
        let mut out = Vec::new();
        let mut left = max_chars;
        let mut after_space = true;
        for (i, block) in blocks.iter().enumerate() {
            let stand_in;
            let (mark, spans) = match block.prose() {
                Some(_) if skips && introduces(i) => continue,
                Some(prose) => prose,
                None => {
                    let Some(name) = block.stand_in().filter(|_| in_lines) else {
                        continue;
                    };
                    stand_in = [InlineSpan::Italic(name.to_owned())];
                    ("", stand_in.as_slice())
                }
            };
            if in_lines && !out.is_empty() {
                out.push(InlineSpan::Text("\n".to_owned()));
                after_space = true;
            }
            let mark = InlineSpan::Text(format!(" {mark}"));
            for span in std::iter::once(&mark).chain(spans) {
                let mut text = String::new();
                for ch in span.text().chars() {
                    let is_space = ch.is_whitespace();
                    if is_space && after_space {
                        continue;
                    }
                    if left == 0 {
                        text.truncate(text.trim_end().len());
                        text.push('…');
                        out.push(span.restyle(text));
                        return out;
                    }
                    text.push(if is_space { ' ' } else { ch });
                    after_space = is_space;
                    left -= 1;
                }
                if !text.is_empty() {
                    out.push(span.restyle(text));
                }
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

    fn ensure_parsed(&mut self) {
        if self.parsed_len != self.source.len() {
            // Fast path: appending into an unclosed top-level fenced code block when no touched
            // line can close the fence.
            if let Some(mut fence) = self.open_fence
                && let Some(last_block) = self.blocks.last_mut()
                && let BlockKind::CodeBlock { code, .. } = &mut last_block.kind
                && !self.source[self.parsed_len..].contains('\r')
                && !lines_may_close_fence(&self.source, self.parsed_len, fence.fence_char)
            {
                let delta = &self.source[self.parsed_len..];
                if let Some(last_nl) = delta.rfind('\n') {
                    let tail = &delta[last_nl + 1..];
                    let (effective, next_pending) =
                        if !tail.is_empty() && tail.len() <= 3 && tail.bytes().all(|b| b == b' ') {
                            (&delta[..=last_nl], tail.len() as u8)
                        } else {
                            (delta, 0)
                        };
                    let new_trailing = effective.bytes().rev().take_while(|&b| b == b'\n').count();
                    if new_trailing == effective.len() && fence.pending_spaces == 0 {
                        fence.trailing_newlines += new_trailing;
                    } else {
                        for _ in 0..fence.trailing_newlines {
                            code.push('\n');
                        }
                        for _ in 0..fence.pending_spaces {
                            code.push(' ');
                        }
                        code.push_str(&effective[..effective.len() - new_trailing]);
                        fence.trailing_newlines = new_trailing;
                    }
                    fence.pending_spaces = next_pending;
                } else {
                    let at_line_start = fence.trailing_newlines > 0 || code.is_empty();
                    if at_line_start
                        && delta.bytes().all(|b| b == b' ')
                        && usize::from(fence.pending_spaces) + delta.len() <= 3
                    {
                        fence.pending_spaces += delta.len() as u8;
                    } else {
                        for _ in 0..fence.trailing_newlines {
                            code.push('\n');
                        }
                        for _ in 0..fence.pending_spaces {
                            code.push(' ');
                        }
                        code.push_str(delta);
                        fence.trailing_newlines = 0;
                        fence.pending_spaces = 0;
                    }
                }
                last_block.cache.grows = true;
                self.open_fence = Some(fence);
                self.parsed_len = self.source.len();
                return;
            }
            let mut kept = self.settled;
            let mut parsed = parse_markdown(&self.source[kept.len..]);
            if parsed.has_definitions && kept.len > 0 {
                kept = Settled::default();
                parsed = parse_markdown(&self.source);
            }
            let old_blocks = self.blocks.split_off(kept.blocks);
            let last = parsed.blocks.len().saturating_sub(1);
            for (i, (block, mut old)) in parsed.blocks.iter_mut().zip(old_blocks).enumerate() {
                block.height = old.height;
                if let (BlockKind::Table { rows: new_rows, .. }, BlockKind::Table { rows: old_rows, .. }) =
                    (&mut block.kind, &mut old.kind)
                {
                    let cells = new_rows.iter_mut().zip(old_rows).flat_map(|(new, old)| new.iter_mut().zip(old));
                    for (new, old) in cells.filter(|(new, old)| new.spans == old.spans) {
                        new.cache = std::mem::take(&mut old.cache);
                        new.natural_width = old.natural_width;
                    }
                }
                if block.indent == old.indent
                    && block.quoted == old.quoted
                    && block_kind_eq(&block.kind, &old.kind)
                {
                    block.cache = old.cache;
                    if i < last {
                        block.cache.grows = false;
                        block.cache.lines = None;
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
            self.open_fence = parsed.open_fence;
            self.settled = Settled {
                len: kept.len + parsed.settled.len,
                blocks: kept.blocks + parsed.settled.blocks,
            };
        }
    }

    pub(crate) fn single_paragraph_galley(
        &mut self,
        ui: &Ui,
        p: &Palette,
        size: f32,
        max_width: f32,
    ) -> Option<Arc<Galley>> {
        self.ensure_parsed();
        let [block] = self.blocks.as_mut_slice() else {
            return None;
        };
        if block.quoted || block.indent != 0.0 {
            return None;
        }
        let BlockKind::Paragraph { spans } = &block.kind else {
            return None;
        };
        Some(block.cache.get_or_build_galley(ui, p, size, max_width, || {
            build_inline_job(spans, p, size, Weight::Regular, p.foreground)
        }))
    }

    pub(crate) fn render_single_paragraph(
        &self,
        ui: &mut Ui,
        p: &Palette,
        galley: Arc<Galley>,
        cwd: Option<&str>,
    ) {
        if let [MdBlock { kind: BlockKind::Paragraph { spans }, .. }] = self.blocks.as_slice() {
            inline_text(ui, p, galley, spans, cwd);
        }
    }

    pub fn render(&mut self, ui: &mut Ui, p: &Palette, style: MdStyle, cwd: Option<&str>) {
        const QUOTE_INSET: f32 = 16.0;
        self.ensure_parsed();
        ui.spacing_mut().item_spacing.y = 0.0;
        let clip = ui.clip_rect();
        let origin_x = ui.cursor().left();
        let width = ui.available_width();
        // Quote blocks share one left bar, drawn at the end of the quote.
        let mut quote_top: Option<f32> = None;
        let mut prev_gap: Option<(BlockGapKind, f32)> = None;
        let mut skipped_space = 0.0;
        for (idx, block) in self.blocks.iter_mut().enumerate() {
            let bottom = ui.cursor().top() + skipped_space;
            if !block.quoted
                && let Some(top) = quote_top.take()
            {
                paint_quote_bar(ui, p, origin_x, top, bottom);
            }
            let cur_gap = (BlockGapKind::of(&block.kind), block.indent);
            if let Some(prev) = prev_gap {
                skipped_space += gap_between_kinds(prev, cur_gap);
            }
            prev_gap = Some(cur_gap);
            let top = ui.cursor().top() + skipped_space;
            if block.quoted && quote_top.is_none() {
                quote_top = Some(top);
            }
            if block.height > 0.0
                && (top + block.height < clip.top() - 240.0 || top > clip.bottom() + 240.0)
            {
                let area = Rect::from_min_size(pos2(origin_x, top), vec2(width, block.height));
                find::skip(area, |needle| block.count_matches(needle));
                skipped_space += block.height;
                continue;
            }
            if skipped_space > 0.0 {
                ui.add_space(std::mem::take(&mut skipped_space));
            }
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
                    pos2(origin_x + left, top),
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
            block.height = (ui.cursor().top() - top).max(1.0);
        }
        if skipped_space > 0.0 {
            ui.add_space(skipped_space);
        }
        if let Some(top) = quote_top {
            paint_quote_bar(ui, p, origin_x, top, ui.cursor().top());
        }
    }
}

fn paint_quote_bar(ui: &Ui, p: &Palette, x: f32, top: f32, bottom: f32) {
    let bar = Rect::from_min_max(pos2(x, top), pos2(x + 3.0, bottom));
    if ui.is_rect_visible(bar) {
        ui.painter().rect_filled(bar, CornerRadius::same(2), p.border_accent);
    }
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

    /// The mark before a block of prose and its text, or `None` for code, tables and images.
    fn prose(&self) -> Option<(&'static str, &[InlineSpan])> {
        match &self.kind {
            BlockKind::Heading { spans, .. } | BlockKind::Paragraph { spans } => Some(("", spans)),
            BlockKind::ListItem { spans, .. } => Some(("• ", spans)),
            _ => None,
        }
    }

    /// What a preview shows for a block without prose.
    fn stand_in(&self) -> Option<&'static str> {
        match &self.kind {
            BlockKind::CodeBlock { lang, .. } if is_drawn(lang) => Some("Diagram"),
            BlockKind::CodeBlock { .. } => Some("Code"),
            BlockKind::Table { .. } => Some("Table"),
            BlockKind::Image { .. } => Some("Image"),
            _ => None,
        }
    }

    fn ends_in_colon(&self) -> bool {
        let BlockKind::Paragraph { spans } = &self.kind else {
            return false;
        };
        let last = spans.iter().rev().map(|span| span.text().trim_end()).find(|text| !text.is_empty());
        last.is_some_and(|text| text.ends_with(':'))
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
                        let galley = cache.code_galley(ui, p, size, lang, code);
                        code_area(ui, ("code_block", idx), galley);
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

/// Paints list marker left of item's first row at `pos`.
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
    // Lowercase glyphs sit below row midpoint.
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
            if p.win2k {
                let rect = Rect::from_min_size(rect.min, vec2(13.0, 13.0));
                win2k::paint_bevel(painter, rect, win2k::WINDOW, win2k::Edge::Sunken);
                if done {
                    win2k::paint_glyph(painter, win2k::Glyph::Tick, rect.center(), Color32::BLACK);
                }
            } else if done {
                painter.rect_filled(rect, CornerRadius::same(3), p.accent);
                paint_icon(ui, Icon::Check, rect.center(), 12.0, p.on_accent(p.accent));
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

/// Shows selectable text with clickable links and previews on hover.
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
    crate::pane::scrub(resp.interact_rect);
    let origin = resp.rect.min.to_vec2();
    let pointer = resp
        .hover_pos()
        .or_else(|| resp.secondary_clicked().then(|| resp.interact_pointer_pos()).flatten())
        .map(|pointer| pointer - origin);
    let hit = pointer.and_then(|pointer| char_at(&galley, pointer));
    let line = |part: Rect, y: f32, color: Color32| {
        let part = part.translate(origin);
        let y = (y + origin.y).round() + 0.5;
        ui.painter()
            .hline(part.x_range(), y, Stroke::new(1.0, color));
    };
    let mut start = 0;
    let mut target = None;
    for (span_idx, span) in spans.iter().enumerate() {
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
                        target = Some((span_idx, part.translate(origin), url.as_str()));
                    }
                }
            }
            _ => {}
        }
    }
    let menu_active = crate::ui::link_menu::show_inline_link_context_menu(
        ui,
        &resp,
        p,
        spans,
        target.map(|(span_idx, _, url)| (span_idx, url)),
        cwd,
    );
    let Some((_, part, url)) = target else {
        return;
    };
    if menu_active {
        return;
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        let external = ui.input(|input| input.modifiers.ctrl || input.modifiers.mac_cmd);
        if let Err(err) = crate::browser::open_link(ui.ctx(), url, cwd, external) {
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
    crate::ui::link_card::link_tooltip(link, p, url, cwd);
}

/// Galley-relative bounds and baseline of `range` on each row. Bounds span the row height but exclude the
/// wrap space.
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

/// Lines of code that are coloured before a page is shown, more than a window has room for.
const LINES_BEFORE: usize = 200;
/// Lines of code that are coloured after that, for scrolling up.
const LINES_AFTER: usize = 1500;

/// Finds the tokens of the code in `texts`, which start with the newest, so that no frame has to. For
/// the thread that loads them: what a window shows is done on return, and another thread goes on.
pub fn prepare_code<'a>(texts: impl Iterator<Item = &'a str>) {
    let mut lines = 0;
    let mut later: Vec<(String, String)> = Vec::new();
    'texts: for text in texts.filter(|text| text.contains("```") || text.contains("~~~")) {
        for block in parse_markdown(text).blocks.into_iter().rev() {
            let BlockKind::CodeBlock { lang, code } = block.kind else {
                continue;
            };
            // Loading a grammar takes too long to wait for here.
            if !prepare(&lang, &code, None) {
                continue;
            }
            lines += code.lines().count();
            if lines <= LINES_BEFORE {
                tokens(&lang, &code);
            } else if lines <= LINES_BEFORE + LINES_AFTER {
                later.push((lang, code));
            } else {
                break 'texts;
            }
        }
    }
    if later.is_empty() {
        return;
    }
    let work = move || {
        crate::perf::lower_worker_thread_priority();
        for (lang, code) in later {
            tokens(&lang, &code);
        }
    };
    if let Err(error) = std::thread::Builder::new().name("paseo-code".into()).spawn(work) {
        log::warn!("no thread to colour code ahead: {error}");
    }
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
    /// Corner radius cleared by scrollbar and edge fades.
    const CORNER: f32 = 8.0;
    let corner = if win2k::is_active() { 0.0 } else { CORNER };
    let key = format!("code/{:016x}", ui.make_persistent_id(id_salt).value());
    let bar = ui.available_rect_before_wrap().shrink2(vec2(corner, 0.0));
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
        view.max.y -= corner;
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
    let header = p.on_card();
    let palette_of = |row: usize| if row == 0 && has_header { &header } else { p };
    let weight_of = |row: usize| {
        if row == 0 && has_header {
            Weight::SemiBold
        } else {
            Weight::Regular
        }
    };
    let key = LayoutCacheKey::new(p, font_size);
    let (ppp_bits, atlas_resets) = crate::ui::widgets::frame_render_metrics(ui.ctx());
    let measure_key = (key, ppp_bits, atlas_resets);
    if tc.natural_key != Some(measure_key) || tc.natural_cols.len() != columns {
        tc.natural_key = Some(measure_key);
        tc.measured_rows = 0;
        tc.natural_cols.clear();
        tc.natural_cols.resize(columns, 0.0);
        tc.row_heights.clear();
    }
    let start_row = tc.measured_rows.min(rows.len());
    for (r, row) in rows.iter_mut().enumerate().skip(start_row) {
        for (cell, widest) in row.iter_mut().zip(&mut tc.natural_cols) {
            let width = match cell.natural_width {
                Some((k, width)) if k == measure_key => width,
                _ => {
                    let mut job = build_inline_job(&cell.spans, palette_of(r), font_size, weight_of(r), color);
                    // Keep the built job on `cell.cache` for the layout pass.
                    if cell.cache.job_key != Some(key) || cell.cache.job.is_none() {
                        cell.cache.job = Some(Arc::new(job.clone()));
                        cell.cache.job_key = Some(key);
                    }
                    job.wrap.max_width = f32::INFINITY;
                    let width = ui.painter().layout_job(job).size().x.ceil() + 1.0;
                    cell.natural_width = Some((measure_key, width));
                    width
                }
            };
            *widest = widest.max(width + 2.0 * PAD_X);
        }
    }
    // Keep the last row unmeasured if rows are still streaming so partial last-row edits re-measure.
    tc.measured_rows = rows.len().saturating_sub(1);

    let avail_w = ui.available_width() - if p.win2k { 4.0 } else { 2.0 };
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
                                || build_inline_job(spans, palette_of(r), font_size, weight_of(r), color),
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
                        if p.win2k {
                            // The header of a list.
                            let mut left = rect.left();
                            for width in &tc.widths {
                                let cell = Rect::from_x_y_ranges(left..=left + width, rect.y_range());
                                win2k::paint_bevel(ui.painter(), cell, win2k::FACE, win2k::Edge::Raised);
                                left = cell.right();
                            }
                        } else {
                            ui.painter().rect_filled(rect, radius, hover_fill(p));
                        }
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
                    let is_header = r == 0 && has_header;
                    if p.win2k && !is_header {
                        // The lines of a grid.
                        let mut right = rect.left();
                        for width in &tc.widths[..columns - 1] {
                            right += width;
                            let line = Rect::from_x_y_ranges(right - 1.0..=right, rect.y_range());
                            ui.painter().rect_filled(line, 0.0, win2k::FACE);
                        }
                        if r + 1 < row_count {
                            let line = rect.with_min_y(rect.bottom() - 1.0);
                            ui.painter().rect_filled(line, 0.0, win2k::FACE);
                        }
                    } else if has_rule && !p.win2k {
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
    let mut frame = egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8));
    if p.win2k {
        frame = frame.fill(win2k::WINDOW).inner_margin(1.0);
    }
    frame.show(ui, framed);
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

/// Shift rows beginning with inline code right so their fill aligns with other rows.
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

/// The font of inline code in text of `size`.
fn inline_code_font(size: f32) -> FontId {
    FontId::monospace((size * 0.86 * 2.0).round() * 0.5)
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
                font_id: inline_code_font(size),
                background: p.surface2,
                background_margin: Margin::symmetric(4, 1),
                background_corner_radius: CornerRadius::same(if p.win2k { 0 } else { 4 }),
                expand_bg: 0.0,
                ..base.clone()
            },
            InlineSpan::Link { .. } => TextFormat {
                color: p.accent_text(),
                ..base.clone()
            },
        };
        job.append(span.text(), 0.0, format);
    }
    job
}

/// `spans` for a small preview that cannot be clicked: in one color, with no fill behind code.
pub fn preview_job(spans: &[InlineSpan], size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        let mut format = TextFormat::simple(Weight::Regular.font_id(size), color);
        match span {
            InlineSpan::Text(_) | InlineSpan::Link { .. } => {}
            InlineSpan::Bold(_) => format.font_id = Weight::SemiBold.font_id(size),
            InlineSpan::Italic(_) => format.italics = true,
            InlineSpan::BoldItalic(_) => {
                format.font_id = Weight::SemiBold.font_id(size);
                format.italics = true;
            }
            InlineSpan::Strikethrough(_) => format.strikethrough = Stroke::new(1.0, color),
            InlineSpan::Code(_) => {
                format.font_id = inline_code_font(size);
                format.valign = Align::Center;
            }
        }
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

/// List item awaiting its first text.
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

    /// Flushes inline text run as heading, list item, or paragraph.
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

    /// Pushes non-inline block (list items starting with one still get markers).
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

    /// Widens ordered-list indent for multi-digit indices.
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
    parse_markdown(source).blocks.iter().find_map(|block| {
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
    open_fence: Option<OpenFence>,
}

/// Conservative check for whether any line spanning `parsed_len..source.len()` starts with up to
/// 3 spaces followed by `fence_char`, which is necessary for a CommonMark closing code fence.
fn lines_may_close_fence(source: &str, parsed_len: usize, fence_char: u8) -> bool {
    let line_start = source[..parsed_len].rfind('\n').map_or(0, |at| at + 1);
    for line in source[line_start..].split('\n') {
        let bytes = line.as_bytes();
        let spaces = bytes.iter().take_while(|&&b| b == b' ').count();
        if spaces <= 3 && bytes.get(spaces) == Some(&fence_char) {
            return true;
        }
    }
    false
}

/// Detects whether a top-level fenced code block slice is an unclosed column-0 code fence.
fn detect_open_fence(slice: &str, trailing_newlines: usize) -> Option<OpenFence> {
    let (open_line, body) = slice.split_once('\n')?;
    let first = *open_line.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let fence_len = open_line.bytes().take_while(|&b| b == first).count();
    if fence_len < 3 {
        return None;
    }
    // Check whether the final line closes the fence (0..=3 spaces, >= fence_len of `first`,
    // followed only by spaces/tabs).
    let raw_last = body.rsplit('\n').next().unwrap_or(body).as_bytes();
    let pending_spaces = if !body.ends_with('\n')
        && !raw_last.is_empty()
        && raw_last.len() <= 3
        && raw_last.iter().all(|&b| b == b' ')
    {
        raw_last.len() as u8
    } else {
        0
    };
    let last_line = body.strip_suffix('\n').unwrap_or(body);
    let last_line = last_line.rsplit('\n').next().unwrap_or(last_line);
    let trimmed_cr = last_line.strip_suffix('\r').unwrap_or(last_line);
    let bytes = trimmed_cr.as_bytes();
    let spaces = bytes.iter().take_while(|&&b| b == b' ').count();
    if spaces <= 3 {
        let run = bytes[spaces..].iter().take_while(|&&b| b == first).count();
        if run >= fence_len
            && bytes[spaces + run..]
                .iter()
                .all(|&b| b == b' ' || b == b'\t')
        {
            return None;
        }
    }
    Some(OpenFence {
        fence_char: first,
        trailing_newlines,
        pending_spaces,
    })
}

fn parse_markdown(input: &str) -> Parsed {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = BlockBuilder::default();
    let mut code: Option<(String, String, Option<usize>)> = None; // (language, text, fenced_start)
    let mut bold_depth: usize = 0;
    let mut italic_depth: usize = 0;
    let mut strike_depth: usize = 0;
    let mut link: Option<(String, String)> = None; // (url, label)
    let mut image: Option<(String, String)> = None; // (src, alt)
    let mut table: Option<(Vec<Alignment>, Vec<Vec<TableCell>>)> = None;

    let parser = Parser::new_ext(input, opts);
    let has_definitions = parser.reference_definitions().iter().next().is_some();
    let mut settled = Settled::default();
    let mut open_fence = None;
    // Two complete lines follow the start of a block up to here.
    let certain = input.rmatch_indices('\n').nth(1).map_or(0, |(at, _)| at);
    let mut depth = 0_usize;
    for (event, range) in parser.into_offset_iter() {
        if depth == 0 && range.start <= certain && !has_definitions && out.spans.is_empty() {
            let line = input[..range.start].trim_end_matches([' ', '\t']);
            settled = Settled { len: line.len(), blocks: out.blocks.len() };
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        match event {
            Event::Start(tag) => {
                open_fence = None;
                match tag {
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
                    let (lang, fenced_start) = match kind {
                        CodeBlockKind::Fenced(info) => {
                            let col0 = range.start == 0
                                || input.as_bytes().get(range.start - 1) == Some(&b'\n');
                            let start = (col0
                                && depth == 1
                                && out.quote_depth == 0
                                && out.lists.is_empty()
                                && !has_definitions
                                && range.end == input.len())
                            .then_some(range.start);
                            (info.split_whitespace().next().unwrap_or("").to_owned(), start)
                        }
                        CodeBlockKind::Indented => (String::new(), None),
                    };
                    code = Some((lang, String::new(), fenced_start));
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
                    table = Some((alignments, Vec::new()));
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some((_, rows)) = &mut table {
                        rows.push(Vec::new());
                    }
                }
                _ => {}
            }
            }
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
                    if let Some((lang, text, fenced_start)) = code.take() {
                        prepare(&lang, &text, None);
                        let trimmed = text.trim_end_matches('\n');
                        let trailing_newlines = text.len() - trimmed.len();
                        if let Some(start) = fenced_start {
                            open_fence = detect_open_fence(&input[start..], trailing_newlines);
                        }
                        out.push_standalone(BlockKind::CodeBlock {
                            lang,
                            code: trimmed.to_owned(),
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
                TagEnd::Table => {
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
                if let Some((_, buf, _)) = &mut code {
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
    Parsed { blocks: out.blocks, settled, has_definitions, open_fence }
}

/// Auto-links bare URLs in plain text.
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
        let ctx = egui::Context::default();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let code = "/* a comment\n over lines */\n\nfn next(cart: &Cart) -> bool {\n    \"é\n  text\"\n}\n\n";
        for lang in ["rust", "ts", "no such language"] {
            while !is_ready(lang, code, &ctx) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let mut incremental = CachedJob { grows: true, ..CachedJob::default() };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                for end in (1..=code.len()).filter(|&end| code.is_char_boundary(end)) {
                    let g = incremental.code_galley(ui, &p, 13.0, lang, &code[..end]);
                    let mut whole_cache = CachedJob::default();
                    let whole = whole_cache.code_galley(ui, &p, 13.0, lang, &code[..end]);
                    assert_eq!(g.text(), &code[..end]);
                    assert_eq!(g.rows.len(), whole.rows.len(), "{lang} {end}");
                    assert_eq!(g.rect, whole.rect, "{lang} {end}");
                    for (a, b) in g.rows.iter().zip(&whole.rows) {
                        assert_eq!(a.pos, b.pos, "{lang} {end}");
                        assert_eq!(a.ends_with_newline, b.ends_with_newline, "{lang} {end}");
                        assert_eq!(a.row.glyphs.len(), b.row.glyphs.len(), "{lang} {end}");
                    }
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn known_code_is_shown_in_other_colours_and_sizes_without_parsing_it_again() {
        use crate::highlight::LINES;
        let ctx = egui::Context::default();
        let [dark, light] = [crate::theme::ThemeKind::PaseoDark, crate::theme::ThemeKind::Light].map(Palette::for_theme);
        assert!(dark.dark != light.dark);
        let code = "fn shown(again: &str) {\n    // twice\n}\nlet end = 1;";
        while !is_ready("rust", code, &ctx) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        prepare_code([format!("Text\n\n```rust\n{code}\n```").as_str()].into_iter());
        let colors = |galley: &Galley| -> Vec<Color32> {
            galley.rows.iter().flat_map(|row| row.row.visuals.mesh.vertices.iter().map(|v| v.color)).collect()
        };
        let mut md = CachedMarkdown::from_text(format!("```rust\n{code}\n```"));
        let mut grown = CachedMarkdown::from_text(String::new());
        for part in ["```rust\nfn shown", "(again: &str) {\n    // twice\n}\nlet", " end = 1;"] {
            grown.append(part);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                grown.render(ui, &dark, MdStyle { font_size: 13.0, code_font_size: 13.0, muted: false }, None);
            });
            output.textures_delta.clear();
        }
        LINES.set(0);
        for (p, size) in [(&dark, 13.0), (&light, 13.0), (&dark, 15.0), (&light, 13.0)] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let BlockKind::CodeBlock { lang, code } = md.blocks[0].kind.clone() else { panic!("a code block") };
                let shown = md.blocks[0].cache.code_galley(ui, p, size, &lang, &code);
                assert_eq!(LINES.get(), 0, "prepared code is not parsed in a frame");
                let BlockKind::CodeBlock { code: written, .. } = grown.blocks[0].kind.clone() else { panic!("a code block") };
                let grown = grown.blocks[0].cache.code_galley(ui, p, size, "rust", &written);
                assert!(LINES.get() <= 1, "only the line that is being written is parsed again");
                // Followed line by line, as before tokens were kept.
                let mut fresh = CachedJob { grows: true, ..CachedJob::default() };
                let fresh = fresh.code_galley(ui, p, size, &lang, &code);
                LINES.set(0);
                for galley in [&shown, &grown] {
                    assert_eq!(galley.rect, fresh.rect);
                    assert_eq!(colors(galley), colors(&fresh));
                }
                assert!(colors(&shown).iter().any(|color| *color != p.foreground));
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn a_table_is_measured_anew_when_a_theme_brings_other_fonts() {
        let ctx = egui::Context::default();
        let mut wide = crate::theme::fonts_of(false);
        for data in wide.font_data.values_mut() {
            Arc::make_mut(data).tweak.scale = 1.5;
        }
        ctx.set_fonts(wide);
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let style = MdStyle { font_size: 13.0, code_font_size: 13.0, muted: false };
        let source = "| Step | Before |\n|---|---|\n| Address | 1840 ms |\n";
        let widths = |md: &CachedMarkdown| -> Vec<f32> {
            let cells = md.blocks.iter().filter_map(|b| match &b.kind {
                BlockKind::Table { rows, .. } => Some(rows.iter().flatten()),
                _ => None,
            });
            cells.flatten().map(|cell| cell.natural_width.expect("measured").1).collect()
        };
        let show = |md: &mut CachedMarkdown| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                crate::ui::widgets::begin_frame(ui.ctx());
                md.render(ui, &p, style, None);
            });
            output.textures_delta.clear();
            widths(md)
        };
        let mut md = CachedMarkdown::from_text(source.to_owned());
        let before = show(&mut md);
        ctx.set_fonts(crate::theme::fonts_of(false));
        crate::ui::widgets::expect_new_atlas();
        let after = show(&mut md);
        assert_ne!(before, after);
        assert_eq!(after, show(&mut CachedMarkdown::from_text(source.to_owned())));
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
            last.map(|b| {
                let galley = b
                    .cache
                    .lines
                    .as_ref()
                    .map(|l| Arc::clone(&l.galley))
                    .or_else(|| b.cache.galley.clone())
                    .expect("laid out");
                (b.cache.lines.is_some(), galley)
            })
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
            let (kept, galley) = show(&mut md, size).expect("a code block");
            let (_, whole) = show(&mut CachedMarkdown::from_text(source.clone()), size).expect("a code block");
            assert_eq!(galley.text(), whole.text(), "{source:?}");
            assert_eq!(galley.rows.len(), whole.rows.len(), "{source:?}");
            assert_eq!(galley.rect, whole.rect, "{source:?}");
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
    fn a_preview_keeps_inline_styles_on_one_line() {
        let text = "## Done\n\n**Meet  Afterburner.** 🔥 A [theme](https://example.com) in `theme.rs`\nwith ~~no~~ *blue*.\n\n```rust\nfn main() {}\n```\n\n- 2 * 3 # 4\n";
        let spans = [
            InlineSpan::Text("Done".into()),
            InlineSpan::Text(" ".into()),
            InlineSpan::Bold("Meet Afterburner.".into()),
            InlineSpan::Text(" 🔥 A ".into()),
            InlineSpan::Text("theme".into()),
            InlineSpan::Text(" in ".into()),
            InlineSpan::Code("theme.rs".into()),
            InlineSpan::Text(" with ".into()),
            InlineSpan::Strikethrough("no".into()),
            InlineSpan::Text(" ".into()),
            InlineSpan::Italic("blue".into()),
            InlineSpan::Text(".".into()),
            InlineSpan::Text(" • ".into()),
            InlineSpan::Text("2 * 3 # 4".into()),
        ];
        assert_eq!(CachedMarkdown::from_text(text.into()).preview_spans(200), spans);

        let mut streamed = CachedMarkdown::default();
        streamed.append(text);
        assert_eq!(streamed.preview_spans(200), spans);
        assert_eq!(streamed.preview_spans(9), [
            InlineSpan::Text("Done".into()),
            InlineSpan::Text(" ".into()),
            InlineSpan::Bold("Meet…".into()),
        ]);
        assert!(CachedMarkdown::from_text("```\ncode\n```".into()).preview_spans(200).is_empty());
    }

    #[test]
    fn a_preview_of_a_growing_message_reads_whole_lines_of_its_start() {
        assert_eq!(first_lines("one\ntwo", 7), "one\ntwo");
        assert_eq!(first_lines("one\ntwo", 6), "one");
        assert_eq!(first_lines("ééé", 3), "é");
        let mut md = CachedMarkdown::default();
        md.append(&"word **bold** ".repeat(1000));
        assert_eq!(md.preview_spans(170), CachedMarkdown::from_text(md.source.clone()).preview_spans(170));
    }

    #[test]
    fn a_preview_in_lines_names_code_and_one_on_a_line_leaves_out_its_introduction() {
        let md = CachedMarkdown::from_text("First.\n\nFlow:\n\n```mermaid\nA-->B\n```\n\nLast.".into());
        let text = |spans: Vec<InlineSpan>| spans.iter().map(InlineSpan::text).collect::<String>();
        assert_eq!(text(md.preview_spans(200)), "First. Last.");
        assert_eq!(text(md.preview_lines(200)), "First.\nFlow:\nDiagram\nLast.");
        let intro = CachedMarkdown::from_text("Example:\n\n```sh\nls\n```".into());
        assert_eq!(text(intro.preview_spans(200)), "Example:");
    }

    #[test]
    fn a_preview_job_styles_each_span_in_one_color() {
        let color = Color32::from_gray(150);
        let md = CachedMarkdown::from_text("a **b** `c` [d](https://example.com) ~~e~~ *f* ***g***".into());
        let job = preview_job(&md.preview_spans(200), 11.5, color);
        assert_eq!(job.text, "a b c d e f g");
        let plain = TextFormat::simple(Weight::Regular.font_id(11.5), color);
        let bold = TextFormat::simple(Weight::SemiBold.font_id(11.5), color);
        for (text, format) in [
            ("a", plain.clone()),
            ("b", bold.clone()),
            ("c", TextFormat { font_id: inline_code_font(11.5), valign: Align::Center, ..plain.clone() }),
            ("d", plain.clone()),
            ("e", TextFormat { strikethrough: Stroke::new(1.0, color), ..plain.clone() }),
            ("f", TextFormat { italics: true, ..plain }),
            ("g", TextFormat { italics: true, ..bold }),
        ] {
            let at = ByteIndex(job.text.find(text).expect("the text"));
            let section = job.sections.iter().find(|s| s.byte_range.contains(&at)).expect("a section");
            assert_eq!(section.format, format, "{text}");
        }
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
    fn inline_code_stands_out_on_a_gray_card() {
        let p = Palette::for_theme(crate::theme::ThemeKind::Windows2000);
        let mut md = CachedMarkdown::from_text("Run `cargo test` now".to_owned());
        let ctx = egui::Context::default();
        let output = ctx.run_ui(Default::default(), |ui| {
            let mut fill = |p: &Palette| {
                let galley = md.single_paragraph_galley(ui, p, 14.0, 400.0).unwrap();
                galley.job.sections.iter().map(|section| section.format.background).find(|c| *c != Color32::TRANSPARENT)
            };
            assert_eq!(fill(&p), Some(p.surface2));
            assert_ne!(fill(&p.on_card()), Some(p.surface1), "one document is shown on a page and on a card");
            assert_eq!(fill(&p), Some(p.surface2));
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
            let blocks = parse_markdown(source).blocks;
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
                let whole = parse_markdown(&md.source).blocks;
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
            rows.iter_mut().flatten().for_each(|cell| cell.natural_width = Some(((key, 1f32.to_bits(), 0), 1.0)));
            had
        };
        widths(&mut md);
        md.append("4 | 5 |\n");
        md.ensure_parsed();
        assert_eq!(widths(&mut md), [true, true, true, true, false, false]);
    }

    /// Each block as `indent|kind|text`.
    fn outline(source: &str) -> Vec<String> {
        parse_markdown(source)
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
