//! What the Manager remembers, beside its chat: a list of facts to filter, add, edit and delete, and a
//! button that has the Manager shorten them.

use super::{MARGIN, show_loading, show_waiting, sub_bar, sub_bar_height, tab_scroll};
use crate::diff_cache::format_file_size;
use crate::display::{plural, relative_time};
use crate::icons::Icon;
use crate::manager::{MEMORY_CATEGORIES, ManagerMemoryDraft, ManagerMemoryEntry};
use crate::pane::Pane;
use crate::state::{AppState, ConnectionState};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::composer::take_enter;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone,
    badge, confirm_removal, empty_state, growing_field, menu_row, muted, notice, search_field,
    select, text_field, tooltip,
};
use egui::{Align, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Modifiers, RichText, Role, ScrollArea, Stroke, Ui, Vec2, WidgetInfo};
use fastframe_fonts::Weight;

#[derive(Debug)]
enum Action {
    Compress,
    Add,
    /// Answers the form for a new fact.
    Added(bool),
    Edit(String),
    /// Answers the form for the fact with this key.
    Edited(String, bool),
    AskDelete(String),
    /// Answers whether to delete the fact with this key.
    Delete(String, bool),
    DismissError,
}

fn updated_ago(raw: &str, now_secs: i64) -> String {
    match raw.trim().parse::<jiff::Timestamp>() {
        Ok(at) => relative_time(at.as_second(), now_secs),
        Err(_) => raw.trim().chars().take(16).collect(),
    }
}

fn category_tone(category: &str) -> Tone {
    match category {
        "preference" => Tone::Accent,
        "sortie" => Tone::Success,
        "workflow" => Tone::Warning,
        _ => Tone::Neutral,
    }
}

/// Whether a fact holds the lower-case `query` in its key, text, category or a tag.
fn is_match(entry: &ManagerMemoryEntry, query: &str) -> bool {
    let has = |text: &String| text.to_lowercase().contains(query);
    query.is_empty() || has(&entry.key) || has(&entry.value) || has(&entry.category) || entry.tags.iter().any(has)
}

/// The Memory tab of the explorer beside the Manager's chat.
pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    if !state.manager_available() {
        if matches!(state.connection, ConnectionState::Connected(_)) {
            let detail = "Turn the Manager plugin on in the settings to see what it remembers.";
            empty_state(ui, p, Icon::Brain, "The Manager is off", detail, None);
        } else {
            show_waiting(ui, p, &state.connection, "Loading memories");
        }
        return;
    }
    if !state.manager.memory.loaded && !state.manager.memory.loading {
        state.refresh_manager_memories();
    }
    let mut action = None;
    let count = state.manager.memory.entries.len();
    if count > 0 {
        show_bar(ui, state, p, &mut action);
    }
    let area = ScrollArea::vertical().id_salt("explorer_memory_scroll").auto_shrink([false, false]);
    tab_scroll(ui, "explorer/memory", area, |ui, area| {
        area.show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(MARGIN as i8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                show_facts(ui, state, p, &mut action);
            });
        })
    });
    if let Some(action) = action {
        apply(ui, state, action);
    }
}

fn show_bar(ui: &mut Ui, state: &mut AppState, p: &Palette, action: &mut Option<Action>) {
    sub_bar(ui, p, sub_bar_height(), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if IconButton::new(Icon::Plus, "Add a fact").active(state.manager.memory.adding).show(ui, p).clicked() {
                *action = Some(if state.manager.memory.adding { Action::Added(false) } else { Action::Add });
            }
            let button = TextButton::new(ButtonKind::Secondary, "Compress").icon(Icon::Sparkles);
            let tip = format!("Ask {} to shorten the facts without losing any", state.manager_display_name());
            let button = button.enabled(!state.manager.ensuring).show(ui, p);
            if tooltip(button, p, &tip, None).clicked() {
                *action = Some(Action::Compress);
            }
            let width = ui.available_width();
            let filter = &mut state.manager.memory.filter;
            search_field(ui, p, "manager_memory_filter", filter, "Filter memories", width);
        });
    });
}

fn show_facts(ui: &mut Ui, state: &mut AppState, p: &Palette, action: &mut Option<Action>) {
    if let Some(error) = &state.manager.memory.error {
        notice(ui, p, Icon::CircleAlert, Tone::Danger, error);
        if TextButton::new(ButtonKind::Secondary, "Dismiss").show(ui, p).clicked() {
            *action = Some(Action::DismissError);
        }
    }
    if state.manager.memory.adding
        && let Some(is_saved) = show_form(ui, p, "", "New fact", &mut state.manager.memory.add_draft)
    {
        *action = Some(Action::Added(is_saved));
    }
    if state.manager.memory.loading && !state.manager.memory.loaded {
        return show_loading(ui, p, "Loading memories");
    }
    let (count, words, bytes) = state.manager.memory.stats();
    if count == 0 {
        if !state.manager.memory.adding {
            let name = state.manager_display_name();
            let detail = format!("{name} notes your preferences and workflows as you chat. You can also add facts yourself.");
            let add = TextButton::new(ButtonKind::Secondary, "Add a fact").icon(Icon::Plus);
            if empty_state(ui, p, Icon::Brain, "No memories yet", &detail, Some(add)) {
                *action = Some(Action::Add);
            }
        }
        return;
    }
    let query = state.manager.memory.filter.trim().to_lowercase();
    let entries = std::mem::take(&mut state.manager.memory.entries);
    let shown = entries.iter().filter(|entry| is_match(entry, &query)).count();
    let summary = if query.is_empty() {
        format!("{} · {} · {}", plural(count, "fact"), plural(words, "word"), format_file_size(bytes as u64))
    } else if shown == 0 {
        "No facts match the filter".to_owned()
    } else {
        format!("{shown} of {}", plural(count, "fact"))
    };
    ui.label(muted(p, summary));
    for entry in entries.iter().filter(|entry| is_match(entry, &query)) {
        let memory = &mut state.manager.memory;
        if memory.editing_key.as_ref() == Some(&entry.key) {
            if let Some(is_saved) = show_form(ui, p, &entry.key, "Edit fact", &mut memory.edit_draft) {
                *action = Some(Action::Edited(entry.key.clone(), is_saved));
            }
        } else {
            let asks = memory.confirm_delete_key.as_ref() == Some(&entry.key);
            show_fact(ui, p, entry, state.frame_now_secs, asks, action);
        }
    }
    state.manager.memory.entries = entries;
}

fn apply(ui: &Ui, state: &mut AppState, action: Action) {
    let memory = &mut state.manager.memory;
    if matches!(action, Action::Add | Action::Edit(_)) {
        ui.data_mut(|d| d.insert_temp(focus_id(), ()));
    }
    match action {
        Action::Compress => state.compress_manager_memories(ui.ctx()),
        Action::Add => {
            memory.adding = true;
            memory.editing_key = None;
            memory.confirm_delete_key = None;
            memory.error = None;
        }
        Action::Added(true) => {
            let draft = memory.add_draft.clone();
            state.save_manager_memory(None, draft, true);
        }
        Action::Added(false) => {
            memory.adding = false;
            memory.add_draft = ManagerMemoryDraft::default();
            memory.error = None;
        }
        Action::Edit(key) => {
            if let Some(entry) = memory.entries.iter().find(|entry| entry.key == key) {
                memory.edit_draft = ManagerMemoryDraft::from_entry(entry);
                memory.editing_key = Some(key);
                memory.adding = false;
                memory.confirm_delete_key = None;
                memory.error = None;
            }
        }
        Action::Edited(key, true) => {
            let draft = memory.edit_draft.clone();
            state.save_manager_memory(Some(key), draft, false);
        }
        Action::Edited(_, false) => {
            memory.editing_key = None;
            memory.error = None;
        }
        Action::AskDelete(key) => {
            memory.confirm_delete_key = Some(key);
            memory.editing_key = None;
        }
        Action::Delete(key, true) => state.delete_manager_memory(key),
        Action::Delete(_, false) => memory.confirm_delete_key = None,
        Action::DismissError => memory.error = None,
    }
    state.changes.pane(Pane::Explorer);
}

/// Set for the form that opens in the next frame, whose first empty field takes the focus.
fn focus_id() -> Id {
    Id::unique("memory_form_opened")
}

fn show_card(ui: &mut Ui, p: &Palette, content: impl FnOnce(&mut Ui)) {
    let frame = Frame::new().fill(p.surface1).stroke(Stroke::new(1.0, p.border));
    frame.corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;
        content(ui);
    });
}

fn show_fact(ui: &mut Ui, p: &Palette, entry: &ManagerMemoryEntry, now_secs: i64, asks: bool, action: &mut Option<Action>) {
    show_card(ui, p, |ui| {
        let row = Vec2::new(ui.available_width(), ui_row(24.0));
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !asks {
                let tip = format!("Delete {}", entry.key);
                if IconButton::new(Icon::Trash, &tip).small().danger().show(ui, p).clicked() {
                    *action = Some(Action::AskDelete(entry.key.clone()));
                }
                let tip = format!("Edit {}", entry.key);
                if IconButton::new(Icon::Pencil, &tip).small().show(ui, p).clicked() {
                    *action = Some(Action::Edit(entry.key.clone()));
                }
            }
            let ago = RichText::new(updated_ago(&entry.updated_at, now_secs)).font(ui_font(Weight::Regular, 11.5));
            ui.label(ago.color(p.foreground_extra_muted));
            ui.add_space(4.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let key = RichText::new(&entry.key).font(ui_font(Weight::SemiBold, 13.0)).color(p.foreground);
                ui.add(Label::new(key).truncate());
            });
        });
        let text = RichText::new(&entry.value).font(ui_font(Weight::Regular, 13.0)).color(p.foreground);
        ui.add(Label::new(text).wrap());
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            badge(ui, p, category_tone(&entry.category), &entry.category);
            for tag in &entry.tags {
                badge(ui, p, Tone::Neutral, &format!("#{tag}"));
            }
        });
        if asks {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.set_min_height(ui_row(CONTROL_HEIGHT));
                ui.label(muted(p, "Delete this fact?"));
                ui.add_space(4.0);
                if let Some(is_sure) = confirm_removal(ui, p, "Delete") {
                    *action = Some(Action::Delete(entry.key.clone(), is_sure));
                }
            });
        }
    });
}

/// The fields of a fact. Returns whether to save them once that is known. Ctrl+Enter saves, and Escape
/// does not.
fn show_form(ui: &mut Ui, p: &Palette, id: &str, title: &str, draft: &mut ManagerMemoryDraft) -> Option<bool> {
    let mut answer = None;
    show_card(ui, p, |ui| {
        ui.label(RichText::new(title).font(ui_font(Weight::SemiBold, 13.0)).color(p.foreground));
        let width = ui.available_width();
        let is_complete = !draft.key.trim().is_empty() && !draft.value.trim().is_empty();
        let is_writing = ui.ctx().memory(|m| m.focused().is_some());
        if is_writing && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            answer = Some(false);
        } else if is_writing && is_complete && ui.input_mut(|i| take_enter(&mut i.events, |m| m.command)) {
            answer = Some(true);
        }
        let key = text_field(ui, p, ("memory_key", id), &mut draft.key, "Name, such as release_day", width, FieldStyle::default());
        key.widget_info(|| WidgetInfo::labeled(Role::TextInput, ui.is_enabled(), "Name of the fact"));
        let hint = "What to remember";
        let text = growing_field(ui, p, ("memory_text", id), &mut draft.value, hint, width);
        text.widget_info(|| WidgetInfo::labeled(Role::TextInput, ui.is_enabled(), hint));
        if ui.data_mut(|d| d.remove_temp::<()>(focus_id())).is_some() {
            if draft.key.is_empty() { key } else { text }.request_focus();
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            show_category(ui, p, id, draft);
            let hint = "Tags: review, writing";
            let width = ui.available_width();
            let tags = text_field(ui, p, ("memory_tags", id), &mut draft.tags, hint, width, FieldStyle::default());
            tags.widget_info(|| WidgetInfo::labeled(Role::TextInput, ui.is_enabled(), "Tags, separated by commas"));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let save = TextButton::new(ButtonKind::Primary, "Save").enabled(is_complete);
            if save.show(ui, p).clicked() {
                answer = Some(true);
            }
            if TextButton::new(ButtonKind::Secondary, "Cancel").show(ui, p).clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

fn show_category(ui: &mut Ui, p: &Palette, id: &str, draft: &mut ManagerMemoryDraft) {
    const WIDTH: f32 = 112.0;
    let style = SelectStyle { width: Some(WIDTH), menu_width: WIDTH, tooltip: "Category", ..Default::default() };
    let current = draft.category.clone();
    select(ui, p, ("memory_category", id), &current, style, |ui| {
        for category in MEMORY_CATEGORIES {
            let row = MenuRow { label: category, selected: category == current, ..Default::default() };
            if menu_row(ui, p, row).clicked() {
                draft.category = category.to_owned();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{DaemonClientHandle, UiCommand};
    use crate::plugins::PluginListItem;
    use crate::protocol::AgentSnapshot;
    use crate::state::{ConnectionState, ExplorerTab};
    use crate::ui::explorer::show_right_explorer;
    use egui::{Pos2, Rect};

    fn manager_memory_state() -> (egui::Context, AppState, tokio::sync::mpsc::UnboundedReceiver<UiCommand>) {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (_ev_tx, ev_rx) = crossbeam_channel::unbounded();
        state.client = Some(DaemonClientHandle {
            cmd_tx: tx,
            event_rx: ev_rx,
        });
        state.connection = ConnectionState::Connected(Default::default());
        state.plugins.push(PluginListItem {
            id: crate::manager::PLUGIN.into(),
            name: Some("Paseo Manager".into()),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        let mut mgr = AgentSnapshot::default();
        mgr.id = "mgr-1".into();
        mgr.title = Some("Jarvis".into());
        state
            .agents
            .insert("mgr-1".into(), crate::state::AgentEntry::from_snapshot(mgr, None));
        state.manager.agent_id = Some("mgr-1".into());
        state.selected_agent_id = Some("mgr-1".into());
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Memory;
        state.manager.memory.loaded = true;
        state.manager.memory.entries = vec![ManagerMemoryEntry {
            key: "sortie_profile".into(),
            value: "Always use the grok shell profile for heavy Rust compilation".into(),
            category: "sortie".into(),
            tags: vec!["sortie".into(), "rust".into()],
            source: Some("user".into()),
            created_at: "2026-12-30T00:00:00Z".into(),
            updated_at: "2026-12-30T00:00:00Z".into(),
        }];
        state.manager.memory_count = 1;
        (ctx, state, rx)
    }

    #[test]
    fn memory_viewer_renders_stats_entries_and_compress_button() {
        let (ctx, mut state, mut rx) = manager_memory_state();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 640.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| show_right_explorer(ui, &mut state),
        );
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        let compress_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Compress" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Compress button must render in Memory header");
        out.textures_delta.clear();

        assert!(texts.iter().any(|t| t == "Filter memories"), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("1 fact")), "{texts:?}");
        assert!(texts.iter().any(|t| t == "sortie_profile"), "{texts:?}");
        assert!(
            texts
                .iter()
                .any(|t| t.contains("grok shell profile for heavy Rust compilation")),
            "{texts:?}"
        );

        // Clicking Compress dispatches the compression prompt straight to the Manager agent.
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(compress_pos),
                        egui::Event::PointerButton {
                            pos: compress_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| show_right_explorer(ui, &mut state),
            );
            out.textures_delta.clear();
        }
        let mut sent = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            sent.push(cmd);
        }
        assert!(
            sent.iter().any(|c| matches!(
                c,
                UiCommand::SendMessage { agent_id, text, .. }
                    if agent_id == "mgr-1" && text.contains("without losing any semantic meaning")
            )),
            "expected Compress click to send prompt to Manager, got {sent:?}"
        );
    }

    #[test]
    fn a_long_name_leaves_room_for_the_age_and_the_buttons() {
        let (ctx, mut state, _rx) = manager_memory_state();
        let entry = &mut state.manager.memory.entries[0];
        entry.key = "orbit/ci_runner_labels_for_the_nightly_websocket_soak_test".into();
        entry.value = "The nightly soak test needs the runners with the label for large machines".into();
        let key = entry.key.clone();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 640.0));
        let mut out = egui::FullOutput::default();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            out = ctx.run_ui(input, |ui| show_right_explorer(ui, &mut state));
            out.textures_delta.clear();
        }
        let texts: Vec<(&str, Rect)> = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if !t.galley.text().is_empty() => Some((t.galley.text(), t.visual_bounding_rect())),
                _ => None,
            })
            .collect();
        let at = texts.iter().position(|(text, _)| *text == key).expect("the name");
        let age = updated_ago(&state.manager.memory.entries[0].updated_at, state.frame_now_secs);
        let age = texts.iter().find(|(text, _)| *text == age).expect("the age").1;
        assert!(texts[at].1.right() < age.left(), "{:?} and {age:?}", texts[at].1);
        assert!(texts.iter().all(|(_, rect)| rect.right() < screen.right()), "{texts:?}");
    }

    #[test]
    fn memory_viewer_inline_edit_and_delete_confirmation_work() {
        let (ctx, mut state, mut rx) = manager_memory_state();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 640.0));

        // Open inline edit for sortie_profile and render editor.
        state.manager.memory.editing_key = Some("sortie_profile".into());
        state.manager.memory.edit_draft =
            ManagerMemoryDraft::from_entry(&state.manager.memory.entries[0]);
        state.manager.memory.edit_draft.value = "Use grok shell for Rust builds".into();

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| show_right_explorer(ui, &mut state),
        );
        let save_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Save" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Save button must appear in inline editor");
        out.textures_delta.clear();

        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(save_pos),
                        egui::Event::PointerButton {
                            pos: save_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| show_right_explorer(ui, &mut state),
            );
            out.textures_delta.clear();
        }
        assert!(state.manager.memory.editing_key.is_none());
        assert_eq!(
            state.manager.memory.entries[0].value,
            "Use grok shell for Rust builds"
        );
        let mut remembered = false;
        while let Ok(cmd) = rx.try_recv() {
            if let UiCommand::PluginCall { method, .. } = cmd
                && method == "manager.memory.remember"
            {
                remembered = true;
            }
        }
        assert!(remembered, "expected manager.memory.remember RPC call");

        // Trigger confirm_removal flow and confirm deletion.
        state.manager.memory.confirm_delete_key = Some("sortie_profile".into());
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| show_right_explorer(ui, &mut state),
        );
        let delete_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Delete" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Delete confirmation button must render via confirm_removal");
        out.textures_delta.clear();

        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(delete_pos),
                        egui::Event::PointerButton {
                            pos: delete_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| show_right_explorer(ui, &mut state),
            );
            out.textures_delta.clear();
        }
        assert!(state.manager.memory.entries.is_empty());
    }
}
