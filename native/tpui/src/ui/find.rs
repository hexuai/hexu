//! In-conversation Find bar, match index, and highlight marks.

use crate::ask::Ask;
use crate::icons::Icon;
use crate::state::{AgentTimeline, AppState, TimelineRow, TimelineRowKind};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::composer::take_enter;
use crate::ui::overview;
use crate::ui::widgets::{IconButton, cached_no_wrap_galley, paint_icon, put_line_edit, row_galley_top};
use crate::win2k::{self, Edge};
use egui::layers::ShapeIdx;
use egui::{Color32, CornerRadius, Galley, Id, Key, Modifiers, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// Room above the first message, which the bar would cover otherwise.
pub const BAR_ROOM: f32 = 44.0;
const MATCH: Color32 = Color32::from_rgb(255, 204, 64);
const CURRENT_MATCH: Color32 = Color32::from_rgb(255, 160, 38);
/// How long typing rests before the daemon looks through what is not loaded.
const SETTLE: Duration = Duration::from_millis(300);
/// Re-search interval for a streaming reply.
const RESCAN: Duration = Duration::from_millis(400);

/// The `nth` match in the message `row`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hit {
    row: u64,
    nth: usize,
}

/// What the matches were looked for in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Searched {
    agent_id: String,
    query: String,
    rows: usize,
    first: Option<u64>,
    /// Length of the last message, which may still grow.
    last: usize,
}

struct HistoryMatch {
    agent_id: String,
    seq: u64,
    requested_before: Option<u64>,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub query: String,
    /// Focuses the Find bar and selects its text.
    pub focus: bool,
    hits: Vec<Hit>,
    /// Row indices in `tl.rows` that matched `searched.query`, enabling prefix-narrowed re-scans.
    matched_rows: Vec<usize>,
    at: usize,
    searched: Option<(Searched, Instant)>,
    /// Scrolls to the current match.
    go: bool,
    /// The first message in view, where a new search starts.
    pub first_row: Option<u64>,
    typed: Option<Instant>,
    /// What the daemon was asked for: the agent and the query.
    asked: Option<(String, String)>,
    /// Daemon match locations and counts across full history.
    places: Vec<(u64, usize)>,
    /// Loads older pages until a match arrives.
    wants_older: bool,
    history_match: Option<HistoryMatch>,
    /// Whether the conversation leaves [`BAR_ROOM`].
    has_room: bool,
}

/// The number of times `needle`, folded by [`fold`], is in `text`.
pub fn count(text: &str, needle: &[char]) -> usize {
    if text.is_ascii() { count_ascii(text.as_bytes(), needle) } else { matches(text.chars(), needle).len() }
}

/// As many as [`matches`] finds, without a folded copy of the text.
fn count_ascii(text: &[u8], needle: &[char]) -> usize {
    let Some(&first_ch) = needle.first() else {
        return 0;
    };
    if !first_ch.is_ascii() {
        return 0;
    }
    let first_lo = first_ch as u8;
    let first_hi = first_lo.to_ascii_uppercase();
    let nlen = needle.len();
    if nlen > text.len() {
        return 0;
    }
    if nlen == 1 {
        return text.iter().filter(|&&b| b == first_lo || b == first_hi).count();
    }
    let mut found = 0usize;
    let mut i = 0usize;
    let limit = text.len() - nlen;
    while i <= limit {
        let b = text[i];
        if (b == first_lo || b == first_hi)
            && text[i + 1..i + nlen]
                .iter()
                .zip(&needle[1..])
                .all(|(&byte, &c)| char::from(byte.to_ascii_lowercase()) == c)
        {
            found += 1;
            i += nlen;
        } else {
            i += 1;
        }
    }
    found
}

pub fn fold(query: &str) -> Vec<char> {
    query.chars().map(lower).collect()
}

/// One character for one, so that places in the folded text are those of the text.
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The character positions at which `needle` starts in `text`, without overlaps.
/// Avoids allocating a `Vec<char>` when `text` is ASCII.
fn matches_str(text: &str, needle: &[char]) -> Vec<usize> {
    if !text.is_ascii() {
        return matches(text.chars(), needle);
    }
    let Some(first) = needle.first() else {
        return Vec::new();
    };
    let is = |byte: &u8, c: &char| char::from(byte.to_ascii_lowercase()) == *c;
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut offset = 0;
    while offset + needle.len() <= bytes.len() {
        let Some(rel) = bytes[offset..].iter().position(|b| is(b, first)) else {
            break;
        };
        offset += rel;
        if offset + needle.len() > bytes.len() {
            break;
        }
        if bytes[offset..offset + needle.len()]
            .iter()
            .zip(needle)
            .all(|(b, c)| is(b, c))
        {
            found.push(offset);
            offset += needle.len();
        } else {
            offset += 1;
        }
    }
    found
}

/// The characters at which `needle` starts, without overlaps.
fn matches(text: impl Iterator<Item = char>, needle: &[char]) -> Vec<usize> {
    let text: Vec<char> = text.map(lower).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while !needle.is_empty() && at + needle.len() <= text.len() {
        if text[at..].starts_with(needle) {
            found.push(at);
            at += needle.len();
        } else {
            at += 1;
        }
    }
    found
}

fn hits_in(
    rows: &mut [TimelineRow],
    needle: &[char],
    narrow: Option<&[usize]>,
) -> (Vec<Hit>, Vec<usize>) {
    let mut hits = Vec::new();
    let mut matched_rows = Vec::new();
    let mut scratch = String::new();
    let mut visit = |idx: usize, row: &mut TimelineRow| {
        let found = match &mut row.kind {
            TimelineRowKind::User { text, .. } if crate::markdown::may_have_code_markup(text) => {
                crate::markdown::CachedMarkdown::from_text(text.clone())
                    .count_matches_with(needle, &mut scratch)
            }
            TimelineRowKind::User { text, .. } => count(text, needle),
            TimelineRowKind::Assistant { md, .. } => md.count_matches_with(needle, &mut scratch),
            _ => 0,
        };
        if found > 0 {
            matched_rows.push(idx);
            hits.extend((0..found).map(|nth| Hit { row: row.id, nth }));
        }
    };
    if let Some(indices) = narrow {
        for &idx in indices {
            if let Some(row) = rows.get_mut(idx) {
                visit(idx, row);
            }
        }
    } else {
        for (idx, row) in rows.iter_mut().enumerate() {
            visit(idx, row);
        }
    }
    (hits, matched_rows)
}

impl Find {
    pub fn open(&mut self) {
        self.open = true;
        self.focus = true;
    }

    pub fn open_history_match(&mut self, agent_id: String, query: String, seq: u64) {
        *self = Self {
            query,
            history_match: Some(HistoryMatch { agent_id, seq, requested_before: None }),
            has_room: self.has_room,
            ..Self::default()
        };
        self.open();
    }

    fn close(&mut self) {
        let query = std::mem::take(&mut self.query);
        *self = Self { query, has_room: self.has_room, ..Self::default() };
    }

    /// Looks for the query again if it or the conversation changed.
    fn search(&mut self, agent_id: &str, tl: &mut AgentTimeline) {
        let last = tl.rows.last().map_or(0, |row| match &row.kind {
            TimelineRowKind::Assistant { md, .. } => md.source.len(),
            _ => 0,
        });
        let rows = tl.rows.len();
        let first = tl.rows.first().map(|row| row.id);
        let known = self.searched.as_ref();
        if known.is_some_and(|(searched, at)| {
            searched.agent_id == agent_id
                && searched.query == self.query
                && searched.rows == rows
                && searched.first == first
                && (searched.last == last || at.elapsed() < RESCAN)
        }) {
            return;
        }
        let now = Searched {
            agent_id: agent_id.to_owned(),
            query: self.query.clone(),
            rows,
            first,
            last,
        };
        let same = known.is_some_and(|(s, _)| s.agent_id == now.agent_id && s.query == now.query);
        let can_narrow = known.is_some_and(|(s, _)| {
            s.agent_id == now.agent_id
                && s.rows == now.rows
                && s.first == now.first
                && s.last == now.last
                && !s.query.is_empty()
                && now.query.len() > s.query.len()
                && s.query.is_ascii()
                && now.query.is_ascii()
                && now.query.as_bytes()[..s.query.len()].eq_ignore_ascii_case(s.query.as_bytes())
        });
        let current = self.hits.get(self.at).copied().filter(|_| same);
        let (hits, matched_rows) = hits_in(
            &mut tl.rows,
            &fold(&self.query),
            can_narrow.then_some(self.matched_rows.as_slice()),
        );
        self.hits = hits;
        self.matched_rows = matched_rows;
        self.searched = Some((now, Instant::now()));
        if let Some(at) = current.and_then(|hit| self.hits.iter().position(|h| *h == hit)) {
            // Older messages came in above.
            self.at = at;
            if self.wants_older && at > 0 {
                self.wants_older = false;
                self.at = at - 1;
                self.go = true;
            }
            return;
        }
        // First match at/below here, else closest above (matches follow row order).
        let from = tl.rows.iter().position(|row| Some(row.id) == self.first_row).unwrap_or(0);
        let above: usize = tl.rows[..from].iter().fold(0, |at, row| {
            at + self.hits[at..].iter().take_while(|hit| hit.row == row.id).count()
        });
        self.at = above.min(self.hits.len().saturating_sub(1));
        self.go = !self.hits.is_empty();
    }

    /// Goes to the next match, or to the one before it. `older` tells of matches that are not loaded.
    fn step(&mut self, forward: bool, older: usize) {
        let count = self.hits.len();
        if !forward && self.at == 0 && older > 0 {
            self.wants_older = true;
            return;
        }
        if count > 0 {
            self.at = if forward { (self.at + 1) % count } else { (self.at + count - 1) % count };
            self.go = true;
        }
    }

    /// Matches before the oldest message that is loaded.
    fn older(&self, before: Option<u64>) -> usize {
        let Some(before) = before else {
            return 0;
        };
        self.places.iter().filter(|(seq, _)| *seq < before).map(|(_, count)| count).sum()
    }

    pub fn take_places(&mut self, agent_id: &str, query: &str, answer: &serde_json::Value) {
        if self.asked.as_ref().is_none_or(|(agent, text)| agent != agent_id || text != query) {
            return;
        }
        let places = answer.get("locations").and_then(serde_json::Value::as_array);
        self.places = places
            .into_iter()
            .flatten()
            .filter_map(|place| {
                let count = place.get("count").and_then(serde_json::Value::as_u64).unwrap_or(1);
                Some((place.get("seq")?.as_u64()?, usize::try_from(count).ok()?))
            })
            .collect();
    }
}

// ---- The marks behind the text ----

struct Marks {
    needle: Vec<char>,
    fill: Color32,
    current_fill: Color32,
    current: Option<Hit>,
    /// The message being drawn, and how many matches of it were passed.
    row: Option<u64>,
    seen: usize,
    /// Current match rect and whether exact (drawn) or estimated.
    at: Option<(Rect, bool)>,
}

thread_local! {
    static MARKS: RefCell<Option<Marks>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Marks) -> R) -> Option<R> {
    MARKS.with_borrow_mut(|marks| marks.as_mut().map(f))
}

/// Marks the matches in what is drawn until [`end`].
pub fn begin(find: &Find, p: &Palette) {
    let on = find.open && !find.query.is_empty();
    MARKS.set(on.then(|| Marks {
        needle: fold(&find.query),
        fill: MATCH.gamma_multiply(if p.dark { 0.28 } else { 0.42 }),
        current_fill: CURRENT_MATCH.gamma_multiply(if p.dark { 0.6 } else { 0.8 }),
        current: find.hits.get(find.at).copied(),
        row: None,
        seen: 0,
        at: None,
    }));
}

/// Whether Find highlighting is currently active on this frame.
pub fn is_active() -> bool {
    MARKS.with_borrow(Option::is_some)
}

/// Current match rect and exactness flag.
pub fn end() -> Option<(Rect, bool)> {
    MARKS.take()?.at
}

/// Starts the message `id`, or leaves it with `None`.
pub fn enter_row(id: Option<u64>) {
    with(|m| (m.row, m.seen) = (id, 0));
}

/// Notes that a message of the current match is not drawn, but would be at `rect`.
pub fn skip_row(id: u64, rect: Rect) {
    with(|m| {
        if m.current.is_some_and(|hit| hit.row == id) {
            m.at = Some((rect, false));
        }
    });
}

/// Notes a part of the message that is not drawn. `count` gets the number of matches in it.
pub fn skip(rect: Rect, count: impl FnOnce(&[char]) -> usize) {
    with(|m| {
        if m.row.is_none() || m.current.is_none_or(|hit| Some(hit.row) != m.row) {
            return;
        }
        let next = m.seen + count(&m.needle);
        if m.current.is_some_and(|hit| (m.seen..next).contains(&hit.nth)) {
            m.at = Some((rect, false));
        }
        m.seen = next;
    });
}

/// Reserves a paint slot behind the next text for highlights.
pub fn slot(ui: &Ui) -> Option<ShapeIdx> {
    with(|m| m.row.is_some()).unwrap_or(false).then(|| ui.painter().add(Shape::Noop))
}

/// Marks matches in `galley` painted at `origin`.
pub fn mark(ui: &Ui, slot: Option<ShapeIdx>, origin: Pos2, galley: &Galley) {
    let Some(slot) = slot else {
        return;
    };
    with(|m| {
        let mut shapes = Vec::new();
        let mut covered = Vec::new();
        for start in matches_str(galley.text(), &m.needle) {
            let hit = m.row.map(|row| Hit { row, nth: m.seen });
            m.seen += 1;
            let is_current = hit.is_some() && hit == m.current;
            for part in crate::markdown::row_parts(galley, start..start + m.needle.len()) {
                let rect = part.0.translate(origin.to_vec2()).expand2(Vec2::new(1.0, 0.0));
                let fill = if is_current { m.current_fill } else { m.fill };
                if has_fill(galley, start) {
                    covered.push((start, rect, fill));
                } else {
                    shapes.push(Shape::rect_filled(rect, CornerRadius::same(2), fill));
                }
                if is_current && m.at.is_none_or(|(_, exact)| !exact) {
                    m.at = Some((rect, true));
                }
            }
        }
        if !shapes.is_empty() || !covered.is_empty() {
            ui.painter().set(slot, Shape::Vec(shapes));
            show_covered(ui, origin, galley, &covered, m.needle.len());
        }
    });
}

/// Draws the marks that the fill of inline code covers again, and the text over them.
fn show_covered(ui: &Ui, origin: Pos2, galley: &Galley, covered: &[(usize, Rect, Color32)], length: usize) {
    if covered.is_empty() {
        return;
    }
    let mut job = (*galley.job).clone();
    for section in &mut job.sections {
        section.format.background = Color32::TRANSPARENT;
    }
    let text = ui.painter().layout_job(job);
    for &(start, rect, fill) in covered {
        ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
        let place = |galley: &Galley| {
            let first = crate::markdown::row_parts(galley, start..start + length).next();
            first.map_or(Vec2::ZERO, |(part, _)| part.min.to_vec2())
        };
        // Rows that start with inline code are moved a little.
        let at = origin + place(galley) - place(&text);
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(at, text.clone(), Color32::PLACEHOLDER);
    }
}

/// Whether the character at `index` stands on a fill of its own.
fn has_fill(galley: &Galley, index: usize) -> bool {
    let byte = galley.text().char_indices().nth(index).map_or(0, |(byte, _)| byte);
    let at = galley.job.sections.iter().find(|s| s.byte_range.start.0 <= byte && byte < s.byte_range.end.0);
    at.is_some_and(|s| s.format.background != Color32::TRANSPARENT)
}

// ---- The bar ----

/// Looks for the query before the conversation is drawn. Returns whether the view has to go to the
/// current match.
pub fn prepare(state: &mut AppState, agent_id: &str) {
    if !state.find.open || state.find.query.is_empty()
        || state.selected_agent_id.as_deref() != Some(agent_id)
    {
        return;
    }
    let find = &mut state.find;
    let Some(tl) = state.timelines.get_mut(agent_id) else {
        return;
    };
    find.search(agent_id, tl);
    if find.go {
        tl.stick_to_bottom = false;
        tl.restoring = None;
        if let Some(hit) = find.hits.get(find.at) {
            crate::ui::timeline::unfold_turn_of(&tl.rows, hit.row);
        }
    }
    let older_than = tl.older_than();
    let mut load_history_match = false;
    if let Some(target) = &mut find.history_match {
        if target.agent_id != agent_id || !find.hits.is_empty() || tl.error.is_some() {
            find.history_match = None;
        } else if !tl.is_fetching() && !tl.is_fetching_older() {
            if older_than.is_some_and(|before| target.seq < before)
                && target.requested_before != older_than
            {
                target.requested_before = older_than;
                load_history_match = true;
            } else {
                find.history_match = None;
            }
        }
    }
    let wanted = (agent_id.to_owned(), find.query.clone());
    if find.asked.as_ref() != Some(&wanted)
        && older_than.is_some()
        && find.typed.is_none_or(|at| at.elapsed() >= SETTLE)
    {
        find.places.clear();
        find.asked = Some(wanted.clone());
        if state.features().agent_history_search {
            state.ask(Ask::FindInHistory { agent_id: wanted.0, query: wanted.1, cursor: None });
        }
    }
    if load_history_match {
        state.fetch_older(agent_id);
    } else if state.find.wants_older {
        if state.find.older(older_than) > 0 {
            state.fetch_older(agent_id);
        } else {
            state.find.wants_older = false;
        }
    }
}

/// Whether [`make_room`] scrolls the conversation in this pass.
pub fn moves(find: &Find) -> bool {
    find.has_room != find.open
}

/// Reserves top space for Find bar without shifting viewport.
pub fn make_room(ui: &Ui, find: &mut Find) -> f32 {
    if moves(find) {
        find.has_room = find.open;
        let by = if find.open { -BAR_ROOM } else { BAR_ROOM };
        ui.scroll_with_delta_animation(Vec2::new(0.0, by), egui::style::ScrollAnimation::none());
        ui.ctx().request_discard("room for the find bar");
    }
    if find.open { BAR_ROOM } else { 0.0 }
}

/// Scrolls to the current match once located.
pub fn follow(ui: &Ui, find: &mut Find, at: Option<(Rect, bool)>) {
    if !find.go {
        return;
    }
    let Some((rect, exact)) = at else {
        find.go = false;
        return;
    };
    let clear = ui.clip_rect().shrink2(Vec2::new(0.0, 64.0));
    if !exact || !clear.contains_rect(rect) {
        ui.scroll_to_rect_animation(rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
    find.go = !exact;
}

/// Find bar anchored at top-right of `view`, beside an overview card that `has_card` says is there.
pub fn show_bar(ui: &Ui, state: &mut AppState, p: &Palette, view: Rect, has_card: bool) {
    const WIDTH: f32 = 340.0;
    const MIN_WIDTH: f32 = 240.0;
    const PAD: f32 = 8.0;
    if !state.find.open {
        return;
    }
    let older_than = state.selected_agent_id.as_ref().and_then(|id| state.timelines.get(id)?.older_than());
    let loading = state.find.wants_older || state.find.history_match.is_some();
    let time = state.anim_time();
    let find = &mut state.find;
    let older = find.older(older_than);
    let id = Id::unique("find_in_conversation");
    let mut right = view.right() - 20.0;
    if has_card && view.width() - overview::space() - 12.0 >= MIN_WIDTH {
        right = view.right() - overview::space();
    } else if has_card {
        // The bar and a card that was opened over so narrow a conversation do not fit together.
        state.overview_over = false;
        ui.ctx().request_repaint();
    }
    let width = WIDTH.min(right - view.left() - 12.0);
    let size = Vec2::new(width, ui_row(38.0));
    let bar = Rect::from_min_size(Pos2::new((right - width).round(), view.top() + 12.0), size);
    let (mut close, mut step) = (false, None);
    egui::Area::new(id.with("bar")).order(egui::Order::Middle).fixed_pos(bar.min).show(ui.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().add(ui.visuals().popup_shadow.as_shape(rect, CornerRadius::same(10)));
        let stroke = Stroke::new(1.0, p.surface1.blend(p.border_accent));
        ui.painter().rect(rect, CornerRadius::same(10), p.surface1, stroke, StrokeKind::Inside);
        let cy = rect.center().y;
        paint_icon(ui, Icon::Search, Pos2::new(rect.left() + 18.0, cy), 14.0, p.foreground_muted);

        let button = |icon, tip, keys, right: f32, salt: &str| {
            let at = Pos2::new(rect.right() - PAD - 12.0 - right, cy);
            IconButton::new(icon, tip).shortcut(keys).small().show_at(ui, p, at, id.with(salt)).clicked()
        };
        close |= button(Icon::X, "Close", "Esc", 0.0, "close");
        if button(Icon::ChevronDown, "Next match", "Enter", 26.0, "next") {
            step = Some(true);
        }
        if button(Icon::ChevronUp, "Previous match", "Shift+Enter", 52.0, "previous") {
            step = Some(false);
        }

        let mut right = rect.right() - PAD - 24.0 * 3.0 - 10.0;
        let mut left = rect.left() + 34.0;
        if p.win2k {
            let well = Rect::from_x_y_ranges(left - 2.0..=right + 4.0, cy - 12.0..=cy + 12.0);
            win2k::paint_bevel(ui.painter(), well, win2k::WINDOW, Edge::Sunken);
            left += 4.0;
            right -= 2.0;
        }
        if loading {
            crate::ui::widgets::paint_spinner(ui.painter(), Pos2::new(right - 6.0, cy), 5.0, p.foreground_muted, time);
            ui.ctx().request_repaint();
            right -= 20.0;
        } else if !find.query.is_empty() {
            let text = match find.hits.len() {
                0 if older > 0 => format!("{older} older"),
                0 => "No matches".to_owned(),
                count => format!("{} of {}", older + find.at + 1, older + count),
            };
            let galley = cached_no_wrap_galley(ui.painter(), &text, ui_font(Weight::Regular, 12.0), p.foreground_muted);
            right -= galley.size().x;
            let at = Pos2::new(right, row_galley_top(ui.painter(), cy, &galley));
            ui.painter().galley(at, galley, p.foreground_muted);
            right -= 8.0;
        }

        let field = id.with("field");
        let focused = ui.memory(|m| m.has_focus(field));
        if focused {
            ui.input_mut(|i| {
                if take_enter(&mut i.events, |m| m.shift) {
                    step = Some(false);
                } else if take_enter(&mut i.events, |m| m.is_none()) {
                    step = Some(true);
                }
            });
        }
        let text_rect = Rect::from_x_y_ranges(left..=right, rect.y_range());
        let font = ui_font(Weight::Regular, 13.0);
        let resp = put_line_edit(ui, p, text_rect, field, &mut find.query, "Find in conversation", font, false);
        if resp.changed() {
            find.history_match = None;
            find.typed = Some(Instant::now());
            ui.ctx().request_repaint_after(SETTLE);
        }
        if std::mem::take(&mut find.focus) {
            resp.request_focus();
            let mut edit = egui::TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
            let (from, to) = (egui::text::CCursor::new(0), egui::text::CCursor::new(find.query.chars().count()));
            edit.cursor.set_char_range(Some(egui::text::CCursorRange::two(from, to)));
            edit.store(ui.ctx(), field);
        }
    });
    if let Some(forward) = step {
        find.step(forward, older);
        ui.ctx().request_repaint();
    }
    if close {
        close_bar(state);
    }
}

/// Closes the bar, back to the message box. Returns whether it was open.
pub fn close_bar(state: &mut AppState) -> bool {
    let was_open = state.find.open;
    if was_open {
        state.find.close();
        state.focus_composer = true;
    }
    was_open
}

/// Keys that work with the focus anywhere.
pub fn take_keys(i: &mut egui::InputState, state: &mut AppState) {
    if i.consume_key(Modifiers::COMMAND, Key::F) {
        state.find.open();
    }
    if state.find.open {
        let step = if i.consume_key(Modifiers::SHIFT, Key::F3) || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G) {
            Some(false)
        } else if i.consume_key(Modifiers::NONE, Key::F3) || i.consume_key(Modifiers::COMMAND, Key::G) {
            Some(true)
        } else {
            None
        };
        if let Some(forward) = step {
            let id = state.selected_agent_id.as_ref();
            let older_than = id.and_then(|id| state.timelines.get(id)?.older_than());
            let older = state.find.older(older_than);
            state.find.step(forward, older);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::CachedMarkdown;

    fn row(id: u64, kind: TimelineRowKind) -> TimelineRow {
        TimelineRow { id, time: String::new(), ts_secs: None, last_height: 0.0, kind, turn_id: None, turn_metrics: Vec::new() }
    }

    fn user(id: u64, text: &str) -> TimelineRow {
        row(id, TimelineRowKind::User { text: text.into(), images: Vec::new(), sent: None })
    }

    fn reply(id: u64, text: &str) -> TimelineRow {
        row(id, TimelineRowKind::Assistant { md: CachedMarkdown::from_text(text.into()), message_id: None })
    }

    fn timeline(rows: Vec<TimelineRow>) -> AgentTimeline {
        let mut tl = AgentTimeline::new("a");
        tl.rows = rows;
        tl
    }

    #[test]
    fn the_bar_leaves_the_overview_card_free() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.find.open = true;
        let mut bar = |width: f32, has_card: bool| {
            state.overview_over = has_card;
            let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0));
            let input = egui::RawInput { screen_rect: Some(view), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let p = state.palette;
                show_bar(ui, &mut state, &p, view, has_card);
            });
            out.textures_delta.clear();
            let rect = ctx.memory(|m| m.area_rect(Id::unique("find_in_conversation").with("bar")));
            (rect.expect("the bar is shown"), state.overview_over)
        };
        // The first frame of an area only measures it.
        bar(560.0, true);
        for width in [560.0, 700.0, 1000.0] {
            for _ in 0..2 {
                let (rect, card_stays) = bar(width, true);
                assert!(card_stays && rect.left() >= 12.0, "{width}: {rect:?}");
                assert_eq!(rect.right(), width - overview::space());
            }
        }
        for _ in 0..2 {
            let (rect, card_stays) = bar(500.0, true);
            assert!(!card_stays && rect.right() == 480.0, "{rect:?}");
            assert_eq!(bar(1000.0, false).0.right(), 980.0);
        }
    }

    #[test]
    fn matches_ignore_case_and_do_not_overlap() {
        assert_eq!(count("Test the TEST", &fold("test")), 2);
        assert_eq!(count("aaaa", &fold("aa")), 2);
        assert_eq!(count("Über über", &fold("ÜBER")), 2);
        assert_eq!(count("text", &fold("")), 0);
    }

    #[test]
    fn counting_agrees_with_the_marks() {
        let texts = ["", "a", "aAa", "aab aaab", "Tab\tand\nline", "K k İi", "über ÜBER", "aaaaaa", "abababa"];
        for text in texts {
            for query in ["", "a", "aa", "aab", "aba", "k", "i", "\t", "ü", "über", "abababab"] {
                let needle = fold(query);
                assert_eq!(count(text, &needle), matches(text.chars(), &needle).len(), "{query:?} in {text:?}");
            }
        }
    }

    #[test]
    fn a_reply_is_searched_as_it_reads() {
        let text = "## Fix\n\nA **fix** for `fix`.\n\n- fix\n\n```sh\nfix\n```\n\n| fix |\n|---|\n| fix |";
        let hits = hits_in(&mut [reply(1, text), user(2, "fix")], &fold("fix"), None).0;
        assert_eq!(hits.iter().filter(|hit| hit.row == 1).count(), 7);
        assert_eq!(hits.last(), Some(&Hit { row: 2, nth: 0 }));
        assert!(hits_in(&mut [reply(1, "a **b** c")], &fold("**"), None).0.is_empty(), "markup is not text");
    }

    #[test]
    fn sent_code_is_searched_as_rendered() {
        let mut rows = [user(1, "Try `hello`:\n\n```bash\nhello\n```")];
        assert_eq!(hits_in(&mut rows, &fold("hello"), None).0.len(), 2);
        assert!(hits_in(&mut rows, &fold("`"), None).0.is_empty());
    }

    #[test]
    fn a_search_starts_in_view_and_goes_round() {
        let mut find = Find { open: true, query: "x".into(), first_row: Some(2), ..Default::default() };
        let mut tl = timeline(vec![user(1, "x"), user(2, "y"), user(3, "x x")]);
        find.search("a", &mut tl);
        assert_eq!((find.hits.len(), find.at), (3, 1));
        for expected in [2, 0, 1] {
            find.step(true, 0);
            assert_eq!(find.at, expected);
        }
        find.step(false, 0);
        assert_eq!(find.at, 0);
        find.step(false, 0);
        assert_eq!(find.at, 2);
    }

    #[test]
    fn older_messages_load_when_a_match_is_there() {
        let mut find = Find { open: true, query: "x".into(), ..Default::default() };
        let mut tl = timeline(vec![user(5, "x")]);
        find.search("a", &mut tl);
        find.asked = Some(("a".into(), "x".into()));
        let answer = serde_json::json!({ "locations": [{ "seq": 2, "count": 3 }, { "seq": 9 }] });
        find.take_places("a", "other", &answer);
        assert_eq!(find.older(Some(7)), 0);
        find.take_places("a", "x", &answer);
        assert_eq!((find.older(Some(7)), find.older(None)), (3, 0));
        find.step(false, 3);
        assert!(find.wants_older);
        tl.rows.insert(0, user(2, "x x x"));
        find.search("a", &mut tl);
        assert!(!find.wants_older);
        assert_eq!(find.hits[find.at], Hit { row: 2, nth: 2 });
    }
}
