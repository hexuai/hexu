//! The aliases offered above a message box while its text is the start of a slash command.

use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::composer::take_key;
use crate::ui::widgets::{
    MENU_ROW_HEIGHT, cached_no_wrap_galley, hover_fill, paint_truncated_text, selected_fill,
};
use egui::{Align, Color32, CornerRadius, EventFilter, Id, Key, Layout, Modifiers, Rect, Sense, Ui, Vec2};
use fastframe_fonts::Weight;
use std::collections::BTreeMap;

type Aliases = BTreeMap<String, String>;

const MAX_WIDTH: f32 = 560.0;
const MAX_HEIGHT: f32 = 252.0;

#[derive(Clone, Default)]
struct View {
    /// The text that `selected` and `closed` belong to.
    draft: String,
    selected: usize,
    closed: bool,
    /// The pass that last drew the list.
    shown: u64,
    scroll: bool,
}

fn view_id() -> Id {
    Id::unique("alias_list")
}

fn load(ctx: &egui::Context, draft: &str) -> View {
    let view: View = ctx.data(|d| d.get_temp(view_id())).unwrap_or_default();
    if view.draft == draft {
        return view;
    }
    View {
        draft: draft.to_owned(),
        shown: view.shown,
        ..Default::default()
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

/// The aliases that a draft of one slash word can become, with their text.
fn matches<'a>(aliases: &'a Aliases, draft: &str) -> Vec<(&'a str, &'a str)> {
    let start = draft.strip_prefix('/').filter(|word| !word.contains(char::is_whitespace));
    let Some(start) = start else {
        return Vec::new();
    };
    let found: Vec<_> = aliases
        .iter()
        .filter(|(name, _)| name.starts_with(start))
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    match found.as_slice() {
        // Nothing is left to complete.
        [(name, _)] if *name == start => Vec::new(),
        _ => found,
    }
}

/// Takes the keys of the list before the message box gets them. Returns whether one put an alias
/// into `draft`.
pub fn take_keys(ui: &Ui, aliases: &Aliases, draft: &mut String) -> bool {
    let found = matches(aliases, draft);
    let mut view = load(ui.ctx(), draft);
    if found.is_empty() || view.closed {
        return false;
    }
    let count = found.len();
    let at = view.selected.min(count - 1);
    let plain = |m: Modifiers| m.is_none();
    let mut pick = false;
    ui.input_mut(|i| {
        let mut pressed = |key| take_key(&mut i.events, key, plain);
        if pressed(Key::ArrowDown) {
            view.selected = (at + 1) % count;
            view.scroll = true;
        } else if pressed(Key::ArrowUp) {
            view.selected = (at + count - 1) % count;
            view.scroll = true;
        } else if pressed(Key::Tab) || pressed(Key::Enter) {
            pick = true;
        } else if pressed(Key::Escape) {
            view.closed = true;
        }
    });
    store(ui.ctx(), view);
    if pick {
        *draft = format!("/{} ", found[at].0);
    }
    pick
}

/// Shows the list above the message box `field`, which is at `anchor`. Returns whether a click put
/// an alias into `draft`.
pub fn show(
    ui: &Ui,
    p: &Palette,
    aliases: &Aliases,
    draft: &mut String,
    field: Id,
    anchor: Rect,
) -> bool {
    let found = matches(aliases, draft);
    let mut view = load(ui.ctx(), draft);
    if found.is_empty() || view.closed {
        return false;
    }
    let mono = ui_mono(12.0);
    let name_w = |name: &str| {
        let text = format!("/{name}");
        cached_no_wrap_galley(ui.painter(), &text, mono.clone(), Color32::PLACEHOLDER).size().x
    };
    let width = anchor.width().min(MAX_WIDTH) - 10.0;
    let names = found.iter().map(|(name, _)| name_w(name)).fold(0.0, f32::max).min(width * 0.4).ceil();
    let selected = view.selected.min(found.len() - 1);
    let scroll = std::mem::take(&mut view.scroll);
    view.shown = ui.ctx().cumulative_pass_nr();
    store(ui.ctx(), view);
    // The keys above would move the focus otherwise.
    let keys = EventFilter {
        tab: true,
        escape: true,
        horizontal_arrows: true,
        vertical_arrows: true,
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(field, keys));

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
            egui::ScrollArea::vertical().max_height(MAX_HEIGHT).show(ui, |ui| {
                for (i, (name, text)) in found.iter().enumerate() {
                    let size = Vec2::new(ui.available_width(), ui_row(MENU_ROW_HEIGHT));
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    if i == selected && scroll {
                        ui.scroll_to_rect(rect, None);
                    }
                    if i == selected || resp.hovered() {
                        let fill = if i == selected { selected_fill(p) } else { hover_fill(p) };
                        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                    }
                    let (left, cy) = (rect.left() + 8.0, rect.center().y);
                    let label = format!("/{name}");
                    let painter = ui.painter();
                    paint_truncated_text(painter, left, cy, names + 1.0, &label, mono.clone(), p.foreground);
                    let left = left + names + 16.0;
                    let font = ui_font(Weight::Regular, 12.0);
                    let text = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
                    paint_truncated_text(painter, left, cy, rect.right() - 8.0 - left, text, font, p.foreground_muted);
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, i == selected, &label)
                    });
                    if resp.clicked() {
                        picked = Some(*name);
                    }
                }
            });
        });
    if let Some(name) = picked {
        *draft = format!("/{name} ");
    }
    picked.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases() -> Aliases {
        [("fix", "Fix {args}"), ("fixture", "Add a fixture"), ("ship", "Commit and push")]
            .map(|(name, text)| (name.to_owned(), text.to_owned()))
            .into()
    }

    #[test]
    fn a_slash_word_finds_the_aliases_that_start_with_it() {
        let aliases = aliases();
        let names = |draft: &str| matches(&aliases, draft).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names("/"), ["fix", "fixture", "ship"]);
        assert_eq!(names("/fix"), ["fix", "fixture"]);
        assert_eq!(names("/s"), ["ship"]);
        for draft in ["", "fix", "/ship", "/fix it", "/none", "a /fix"] {
            assert!(names(draft).is_empty(), "{draft}");
        }
    }
}
