//! The list above a message box: aliases and slash commands while its text is one slash word, and
//! files after an `@`.

use crate::answers::{FileHit, SlashCommand};
use crate::icons::{FileIcon, Icon};
use crate::state::AppState;
use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::composer::{cursor_char_index, take_key};
use crate::ui::widgets::{
    MENU_ROW_HEIGHT, cached_no_wrap_galley, paint_file_icon, paint_hover, paint_icon, paint_truncated_text,
    selected_fill, text_tooltip,
};
use egui::{Align, Color32, CornerRadius, EventFilter, Id, Key, Layout, Modifiers, Pos2, Rect, Sense, Ui, Vec2};
use fastframe_fonts::Weight;
use std::ops::Range;

const MAX_WIDTH: f32 = 560.0;
const MAX_HEIGHT: f32 = 252.0;

/// The part of a message that the list completes, as bytes of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Token {
    range: Range<usize>,
    /// What stands after the `/` or `@`.
    query: String,
    file: bool,
}

/// One row of the list.
struct Offer {
    label: String,
    /// What a command takes, or the folder of a file.
    after: String,
    detail: String,
    icon: Option<OfferIcon>,
    /// What takes the place of the token.
    insert: String,
}

enum OfferIcon {
    Folder,
    File(FileIcon),
}

#[derive(Clone, Default)]
struct View {
    field: Option<Id>,
    /// The token that `selected` belongs to.
    token: Token,
    selected: usize,
    /// Escape closes the list until another token starts.
    closed: bool,
    /// The pass that last drew the list.
    shown: u64,
    scroll: bool,
}

fn view_id() -> Id {
    Id::unique("completions")
}

fn load(ctx: &egui::Context, field: Id, token: Option<&Token>) -> View {
    let view = ctx.data(|d| d.get_temp::<View>(view_id()))
        .filter(|view| view.field == Some(field))
        .unwrap_or_default();
    match token {
        Some(token) if view.token == *token => view,
        Some(token) => {
            let same = token.range.start == view.token.range.start && token.file == view.token.file;
            View {
                field: Some(field),
                token: token.clone(),
                closed: view.closed && same,
                shown: view.shown,
                ..Default::default()
            }
        }
        None => View { shown: view.shown, ..Default::default() },
    }
}

fn store(ctx: &egui::Context, view: View) {
    ctx.data_mut(|d| d.insert_temp(view_id(), view));
}

/// Whether the list was on screen in the last pass. It gets Escape before anything else.
pub fn is_open(ctx: &egui::Context) -> bool {
    let view: Option<View> = ctx.data(|d| d.get_temp(view_id()));
    view.is_some_and(|v| v.shown > 0 && v.shown + 1 >= ctx.cumulative_pass_nr())
}

/// The token at the cursor, which counts characters.
fn token_at(draft: &str, cursor: Option<usize>) -> Option<Token> {
    if let Some(word) = draft.strip_prefix('/')
        && !word.contains(char::is_whitespace)
    {
        return Some(Token { range: 0..draft.len(), query: word.to_owned(), file: false });
    }
    if !draft.as_bytes().contains(&b'@') {
        return None;
    }
    let end = cursor
        .and_then(|at| draft.char_indices().nth(at))
        .map_or(draft.len(), |(byte, _)| byte);
    let before = &draft[..end];
    let start = before.rfind(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'));
    let word_at = start.map_or(0, |at| at + before[at..].chars().next().map_or(1, char::len_utf8));
    let at = word_at + before[word_at..].find('@')?;
    // An address like `name@example.org` names no file.
    let in_word = before[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '+' | '.' | '-'));
    (!in_word).then(|| Token { range: at..end, query: before[at + 1..].to_owned(), file: true })
}

/// How well `name` fits what was typed, smaller being better.
fn rank(name: &str, query: &str) -> Option<u8> {
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    let at = name.find(&query)?;
    let word_start = name[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
    Some(match at {
        0 => 0,
        _ if word_start => 1,
        _ => 2,
    })
}

fn command_offer(name: &str, after: &str, detail: &str) -> Offer {
    let detail = detail.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    Offer {
        label: format!("/{name}"),
        after: after.to_owned(),
        detail: detail.to_owned(),
        icon: None,
        insert: format!("/{name} "),
    }
}

fn file_offer(hit: &FileHit) -> Offer {
    let path = hit.path.trim_end_matches('/');
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    Offer {
        label: name.to_owned(),
        after: folder.to_owned(),
        detail: String::new(),
        icon: Some(if hit.is_folder() { OfferIcon::Folder } else { OfferIcon::File(FileIcon::for_name(name)) }),
        insert: format!("\"{}\" ", path.replace('"', "\\\"")),
    }
}

/// The commands that match, each name once, those that start with the query first.
fn command_offers(query: &str, all: impl Iterator<Item = SlashCommand>) -> Vec<Offer> {
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(u8, SlashCommand)> = all
        .filter_map(|command| Some((rank(&command.name, query)?, command)))
        .filter(|(_, command)| seen.insert(command.name.clone()))
        .collect();
    found.sort_by_key(|(rank, command)| (*rank, command.name != query));
    found.iter().map(|(_, c)| command_offer(&c.name, &c.argument_hint, &c.description)).collect()
}

/// What the message box completes for the agent on screen, or for a new one in `cwd`.
pub struct Completions<'a> {
    pub agent_id: Option<&'a str>,
    pub cwd: Option<&'a str>,
}

impl Completions<'_> {
    fn offers(&self, state: &mut AppState, token: &Token) -> Vec<Offer> {
        if token.file {
            let hits = self.cwd.map(|cwd| state.files_for(cwd, &token.query)).unwrap_or_default();
            return hits.iter().map(file_offer).collect();
        }
        let from_provider = state.slash_commands_for(self.agent_id);
        let from_plugins = state.plugin_slash_commands();
        let use_aliases = match self.agent_id {
            Some(_) => state.use_builtin_aliases(),
            None => state.use_draft_aliases(),
        };
        let aliases = state.aliases.aliases.iter().filter(|_| use_aliases).map(|(name, text)| SlashCommand {
            name: name.clone(),
            description: text.clone(),
            argument_hint: String::new(),
        });
        let all = aliases.chain(from_plugins).chain(from_provider.iter().cloned());
        let offers = command_offers(&token.query, all);
        match offers.as_slice() {
            // Nothing is left to complete.
            [only] if only.label[1..] == token.query => Vec::new(),
            _ => offers,
        }
    }

    /// Takes the keys of the list before the message box gets them. Returns whether one completed
    /// the text in `draft`.
    pub fn take_keys(&self, ui: &Ui, state: &mut AppState, field: Id, draft: impl Fn(&mut AppState) -> &mut String) -> bool {
        let token = token_at(draft(state), cursor_char_index(ui.ctx(), field));
        let mut view = load(ui.ctx(), field, token.as_ref());
        let Some(token) = token.filter(|_| !view.closed) else {
            store(ui.ctx(), view);
            return false;
        };
        let offers = self.offers(state, &token);
        if offers.is_empty() {
            store(ui.ctx(), view);
            return false;
        }
        let count = offers.len();
        let at = view.selected.min(count - 1);
        let plain = |m: Modifiers| m.is_none();
        // The whole command is there already, so Enter sends it.
        let complete = offers[at].insert.trim_end() == &draft(state)[token.range.clone()];
        let mut pick = false;
        ui.input_mut(|i| {
            let mut pressed = |key| take_key(&mut i.events, key, plain);
            if pressed(Key::ArrowDown) {
                view.selected = (at + 1) % count;
                view.scroll = true;
            } else if pressed(Key::ArrowUp) {
                view.selected = (at + count - 1) % count;
                view.scroll = true;
            } else if pressed(Key::Tab) || (!complete && pressed(Key::Enter)) {
                pick = true;
            } else if pressed(Key::Escape) {
                view.closed = true;
            }
        });
        store(ui.ctx(), view);
        if pick {
            complete_with(ui.ctx(), field, draft(state), &token, &offers[at].insert);
        }
        pick
    }

    /// Shows the list above the message box `field`, which is at `anchor`. Returns whether a click
    /// completed the text in `draft`.
    pub fn show(
        &self,
        ui: &Ui,
        p: &Palette,
        state: &mut AppState,
        field: Id,
        anchor: Rect,
        draft: impl Fn(&mut AppState) -> &mut String,
    ) -> bool {
        let token = token_at(draft(state), cursor_char_index(ui.ctx(), field));
        let mut view = load(ui.ctx(), field, token.as_ref());
        let Some(token) = token.filter(|_| !view.closed) else {
            return false;
        };
        let offers = self.offers(state, &token);
        if offers.is_empty() {
            return false;
        }
        let selected = view.selected.min(offers.len() - 1);
        let scroll = std::mem::take(&mut view.scroll);
        view.shown = ui.ctx().cumulative_pass_nr();
        store(ui.ctx(), view);
        // The keys above would move the focus otherwise.
        let keys = EventFilter { tab: true, escape: true, horizontal_arrows: true, vertical_arrows: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(field, keys));

        let width = anchor.width().min(MAX_WIDTH) - 10.0;
        let picked = show_list(ui, p, &offers, selected, scroll, width, anchor);
        if let Some(at) = picked {
            complete_with(ui.ctx(), field, draft(state), &token, &offers[at].insert);
        }
        picked.is_some()
    }
}

/// Puts `insert` in the place of the token, with the cursor after it.
fn complete_with(ctx: &egui::Context, field: Id, draft: &mut String, token: &Token, insert: &str) {
    // The space after the token is already there.
    let spaced = draft[token.range.end..].starts_with(char::is_whitespace);
    let insert = if spaced { insert.trim_end() } else { insert };
    draft.replace_range(token.range.clone(), insert);
    let end = token.range.start + insert.len() + usize::from(spaced);
    crate::ui::composer::set_cursor(ctx, field, draft[..end].chars().count());
}

fn show_list(
    ui: &Ui,
    p: &Palette,
    offers: &[Offer],
    selected: usize,
    scroll: bool,
    width: f32,
    anchor: Rect,
) -> Option<usize> {
    const PAD: f32 = 8.0;
    const ICON_W: f32 = 24.0;
    let name_font = |offer: &Offer| {
        if offer.icon.is_some() { ui_font(Weight::Regular, 13.0) } else { ui_mono(12.0) }
    };
    let names = offers
        .iter()
        .map(|o| cached_no_wrap_galley(ui.painter(), &o.label, name_font(o), Color32::PLACEHOLDER).size().x)
        .fold(0.0, f32::max)
        .min(width * 0.45)
        .ceil();
    let small = ui_font(Weight::Regular, 12.0);
    let mut picked = None;
    egui::Popup::new(view_id(), ui.ctx().clone(), anchor, ui.layer_id())
        .kind(egui::PopupKind::Menu)
        .layout(Layout::top_down_justified(Align::Min))
        .style(egui::containers::menu::menu_style)
        .align(egui::RectAlign::TOP_START)
        .gap(4.0)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            // The popup keeps the height it had, also when more rows arrive.
            let height = (offers.len() as f32 * ui_row(MENU_ROW_HEIGHT)).min(MAX_HEIGHT);
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                for (i, offer) in offers.iter().enumerate() {
                    let size = Vec2::new(ui.available_width(), ui_row(MENU_ROW_HEIGHT));
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    if i == selected && scroll {
                        ui.scroll_to_rect(rect, None);
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    if i == selected {
                        ui.painter().rect_filled(rect, CornerRadius::same(5), selected_fill(p));
                    }
                    paint_hover(ui, p, resp.id, rect, CornerRadius::same(5), i != selected && resp.hovered());
                    let (mut left, cy, right) = (rect.left() + PAD, rect.center().y, rect.right() - PAD);
                    let icon_at = Pos2::new(left + 8.0, cy);
                    match offer.icon {
                        Some(OfferIcon::Folder) => paint_icon(ui, Icon::Folder, icon_at, 16.0, p.foreground_muted),
                        Some(OfferIcon::File(icon)) => paint_file_icon(ui, icon, icon_at, 16.0),
                        None => {}
                    }
                    if offer.icon.is_some() {
                        left += ICON_W;
                    }
                    let painter = ui.painter();
                    paint_truncated_text(painter, left, cy, names + 1.0, &offer.label, name_font(offer), p.foreground);
                    left += names + 12.0;
                    if !offer.after.is_empty() {
                        let room = if offer.detail.is_empty() { right - left } else { (right - left) * 0.4 };
                        let color = p.foreground_extra_muted;
                        left += paint_truncated_text(painter, left, cy, room, &offer.after, small.clone(), color) + 12.0;
                    }
                    let shown = paint_truncated_text(painter, left, cy, right - left, &offer.detail, small.clone(), p.foreground_muted);
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, i == selected, &offer.label)
                    });
                    if resp.clicked() {
                        picked = Some(i);
                    }
                    if shown > right - left - 12.0 {
                        text_tooltip(resp, p, &offer.detail, small.clone());
                    }
                }
            });
        });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str, all: &[&str]) -> Vec<String> {
        let all = all.iter().map(|name| SlashCommand { name: (*name).to_owned(), ..Default::default() });
        command_offers(query, all).into_iter().map(|o| o.label).collect()
    }

    #[test]
    fn commands_that_start_with_the_query_come_first() {
        let all = ["review", "fix", "docs:fix", "prefix", "fix"];
        assert_eq!(names("fix", &all), ["/fix", "/docs:fix", "/prefix"]);
        assert_eq!(names("fix", &["fix-all", "fix"]), ["/fix", "/fix-all"]);
        assert_eq!(names("FIX", &all).len(), 3);
        assert_eq!(names("", &all), ["/review", "/fix", "/docs:fix", "/prefix"]);
        assert!(names("none", &all).is_empty());
    }

    #[test]
    fn closing_completions_in_chat_does_not_hide_them_in_a_new_message() {
        let ctx = egui::Context::default();
        let token = token_at("/fix", None);
        let chat = Id::unique("chat");
        let mut view = load(&ctx, chat, token.as_ref());
        view.closed = true;
        store(&ctx, view);
        assert!(load(&ctx, chat, token.as_ref()).closed);
        assert!(!load(&ctx, Id::unique("draft"), token.as_ref()).closed);
    }

    #[test]
    fn a_token_is_one_slash_word_or_an_at_word_at_the_cursor() {
        let at = |draft: &str, cursor| token_at(draft, cursor).map(|t| (t.range, t.query, t.file));
        assert_eq!(at("/fi", None), Some((0..3, "fi".into(), false)));
        assert_eq!(at("/", Some(1)), Some((0..1, String::new(), false)));
        assert_eq!(at("/fix it", None), None);
        assert_eq!(at("see @src/ma", None), Some((4..11, "src/ma".into(), true)));
        assert_eq!(at("see @src/ma now", Some(11)), Some((4..11, "src/ma".into(), true)));
        assert_eq!(at("see @src now", None), None);
        assert_eq!(at("grüße @ä", Some(8)), Some((8..11, "ä".into(), true)));
        assert_eq!(at("(@a", None), Some((1..3, "a".into(), true)));
        for draft in ["", "fix", "a /fix", "me@example.org", "first.last@host"] {
            assert_eq!(at(draft, None), None, "{draft}");
        }
    }

    #[test]
    fn completing_keeps_the_text_around_the_token() {
        let ctx = egui::Context::default();
        let id = Id::unique("field");
        let complete = |draft: &str, cursor: usize, insert: &str| {
            let mut text = draft.to_owned();
            let token = token_at(draft, Some(cursor)).unwrap();
            complete_with(&ctx, id, &mut text, &token, insert);
            (text, cursor_char_index(&ctx, id).unwrap())
        };
        assert_eq!(complete("see @ma", 7, "\"src/main.rs\" "), ("see \"src/main.rs\" ".into(), 18));
        assert_eq!(complete("see @ma now", 7, "\"src/main.rs\" "), ("see \"src/main.rs\" now".into(), 18));
        assert_eq!(complete("/fi", 3, "/fix "), ("/fix ".into(), 5));
    }

    #[test]
    fn a_file_shows_its_name_before_its_folder() {
        let hit: FileHit = serde_json::from_value(serde_json::json!({"path": "src/ui/a \"b\".rs", "kind": "file"})).unwrap();
        let offer = file_offer(&hit);
        assert_eq!((offer.label.as_str(), offer.after.as_str()), ("a \"b\".rs", "src/ui"));
        assert_eq!(offer.insert, "\"src/ui/a \\\"b\\\".rs\" ");
    }
}
