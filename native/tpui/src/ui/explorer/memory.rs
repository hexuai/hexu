//! Right-side Memory Viewer shown in the Manager chat window.
//!
//! Displays persisted user facts, preferences, and notes from `paseo-manager`, supports inline
//! editing, adding, confirmed deletion (`confirm_removal`), rollback on write failure, and a
//! one-click **Compress** button that instructs the Manager to tighten saved facts without losing
//! semantic meaning.

use crate::display::relative_time;
use crate::icons::Icon;
use crate::manager::{MEMORY_CATEGORIES, ManagerMemoryDraft, ManagerMemoryEntry};
use crate::pane::Pane;
use crate::state::AppState;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::explorer::tab_scroll;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone,
    badge, confirm_removal, empty_state, hairline, menu_row, muted, paint_icon, search_field,
    select, text_field, tooltip,
};
use egui::{CornerRadius, Frame, Key, RichText, ScrollArea, Stroke, TextEdit, Ui, Vec2};
use fastframe_fonts::Weight;

const HEADER_PAD_X: f32 = 12.0;
const HEADER_PAD_Y: f32 = 10.0;

#[derive(Debug)]
enum MemoryUiAction {
    Refresh,
    Compress,
    StartAdd,
    CancelAdd,
    SaveAdd(ManagerMemoryDraft),
    StartEdit(String),
    CancelEdit,
    SaveEdit {
        original_key: String,
        draft: ManagerMemoryDraft,
    },
    AskDelete(String),
    ConfirmDelete(String),
    CancelDelete,
    DismissError,
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

fn format_updated_at(raw: &str, now_secs: i64) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "just now".to_owned();
    }
    if let Ok(ts) = trimmed.parse::<jiff::Timestamp>() {
        return relative_time(ts.as_second(), now_secs);
    }
    trimmed.chars().take(16).collect()
}

fn category_tone(category: &str) -> Tone {
    match category {
        "preference" => Tone::Accent,
        "sortie" => Tone::Success,
        "workflow" => Tone::Warning,
        _ => Tone::Neutral,
    }
}

/// Renders the right-side Manager Memory viewer inside the Explorer panel.
pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    if !state.manager_available() {
        empty_state(
            ui,
            p,
            Icon::Brain,
            "Memory unavailable",
            "Connect to a daemon with the Paseo Manager plugin enabled to inspect and edit saved memories.",
            None,
        );
        return;
    }

    if !state.manager.memory.loaded && !state.manager.memory.loading {
        state.refresh_manager_memories();
    }

    let mut action: Option<MemoryUiAction> = None;
    let (count, words, bytes) = state.manager.memory.stats();
    let display_name = state.manager_display_name().to_owned();

    // Header bar: title, compact stats, Compress, Add, Refresh.
    Frame::new()
        .inner_margin(egui::Margin::symmetric(HEADER_PAD_X as i8, HEADER_PAD_Y as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(ui_row(18.0)), egui::Sense::hover());
                paint_icon(ui, Icon::Brain, icon_rect.center(), 14.0, p.accent_bright);
                ui.label(
                    RichText::new("Memory")
                        .font(ui_font(Weight::SemiBold, 13.5))
                        .color(p.foreground),
                );
                let fact_noun = if count == 1 { "fact" } else { "facts" };
                let word_noun = if words == 1 { "word" } else { "words" };
                let stats_text = format!(
                    "{count} {fact_noun} · {words} {word_noun} · {}",
                    format_bytes(bytes)
                );
                ui.label(
                    RichText::new(stats_text)
                        .font(ui_font(Weight::Regular, 11.5))
                        .color(p.foreground_muted),
                );
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let can_compress = count > 0 && !state.manager.ensuring;
                let compress_resp = ui
                    .add_enabled_ui(can_compress, |ui| {
                        TextButton::new(ButtonKind::Secondary, "Compress")
                            .icon(Icon::Sparkles)
                            .show(ui, p)
                    })
                    .inner;
                let compress_tip = format!(
                    "Ask {display_name} to compress all saved memories without losing semantic meaning"
                );
                if tooltip(compress_resp, p, &compress_tip, None).clicked() {
                    action = Some(MemoryUiAction::Compress);
                }

                let add_label = if state.manager.memory.adding {
                    "Close"
                } else {
                    "Add fact"
                };
                let add_btn = TextButton::new(ButtonKind::Secondary, add_label)
                    .icon(if state.manager.memory.adding {
                        Icon::X
                    } else {
                        Icon::Plus
                    })
                    .show(ui, p);
                if add_btn.clicked() {
                    action = Some(if state.manager.memory.adding {
                        MemoryUiAction::CancelAdd
                    } else {
                        MemoryUiAction::StartAdd
                    });
                }

                if IconButton::new(Icon::RefreshCw, "Refresh saved memories")
                    .show(ui, p)
                    .clicked()
                {
                    action = Some(MemoryUiAction::Refresh);
                }
            });
        });
    hairline(ui, p);

    // Error banner on failed load/save/delete (with rollback notice and dismiss).
    if let Some(err) = state.manager.memory.error.clone() {
        Frame::new()
            .fill(p.dot_danger.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0, p.dot_danger.gamma_multiply(0.45)))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&err)
                            .font(ui_font(Weight::Medium, 12.0))
                            .color(p.dot_danger),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if IconButton::new(Icon::X, "Dismiss memory error")
                            .small()
                            .show(ui, p)
                            .clicked()
                        {
                            action = Some(MemoryUiAction::DismissError);
                        }
                    });
                });
            });
    }

    // Optional search filter when there are several facts or an active query.
    if count > 3 || !state.manager.memory.filter.trim().is_empty() {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                let width = ui.available_width();
                search_field(
                    ui,
                    p,
                    "manager_memory_filter",
                    &mut state.manager.memory.filter,
                    "Filter facts by key, text, category, or tag",
                    width,
                );
            });
        hairline(ui, p);
    }

    // Scrollable body: inline Add form + filtered memory cards.
    let area = ScrollArea::vertical()
        .id_salt("explorer_memory_scroll")
        .auto_shrink([false, false]);
    tab_scroll(ui, "explorer/memory", area, |ui, area| {
        area.show(ui, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;

                    if state.manager.memory.adding {
                        if let Some(add_action) =
                            show_add_form(ui, p, &mut state.manager.memory.add_draft)
                        {
                            action = Some(add_action);
                        }
                    }

                    if state.manager.memory.loading && !state.manager.memory.loaded {
                        ui.label(muted(p, "Loading saved memories..."));
                        return;
                    }

                    let query = state.manager.memory.filter.trim().to_ascii_lowercase();
                    let filtered: Vec<ManagerMemoryEntry> = state
                        .manager
                        .memory
                        .entries
                        .iter()
                        .filter(|entry| {
                            if query.is_empty() {
                                return true;
                            }
                            entry.key.to_ascii_lowercase().contains(&query)
                                || entry.value.to_ascii_lowercase().contains(&query)
                                || entry.category.to_ascii_lowercase().contains(&query)
                                || entry
                                    .tags
                                    .iter()
                                    .any(|tag| tag.to_ascii_lowercase().contains(&query))
                        })
                        .cloned()
                        .collect();

                    if filtered.is_empty() && !state.manager.memory.adding {
                        if count == 0 {
                            let hint = format!(
                                "{display_name} remembers your preferences, workflows, and Sortie conventions automatically. You can also add facts directly here."
                            );
                            if empty_state(
                                ui,
                                p,
                                Icon::Brain,
                                "No saved memories yet",
                                &hint,
                                Some(TextButton::new(ButtonKind::Secondary, "Add fact").icon(Icon::Plus)),
                            ) {
                                action = Some(MemoryUiAction::StartAdd);
                            }
                        } else {
                            ui.label(muted(p, "No saved facts match that filter."));
                        }
                        return;
                    }

                    let now_secs = state.frame_now_secs;
                    for entry in &filtered {
                        let is_editing =
                            state.manager.memory.editing_key.as_deref() == Some(entry.key.as_str());
                        let is_confirming_delete = state
                            .manager
                            .memory
                            .confirm_delete_key
                            .as_deref()
                            == Some(entry.key.as_str());
                        if let Some(card_action) = show_memory_card(
                            ui,
                            p,
                            entry,
                            now_secs,
                            is_editing,
                            is_confirming_delete,
                            &mut state.manager.memory.edit_draft,
                        ) {
                            action = Some(card_action);
                        }
                    }
                });
        })
    });

    if let Some(act) = action {
        let ctx = ui.ctx().clone();
        match act {
            MemoryUiAction::Refresh => state.refresh_manager_memories(),
            MemoryUiAction::Compress => state.compress_manager_memories(&ctx),
            MemoryUiAction::StartAdd => {
                state.manager.memory.adding = true;
                state.manager.memory.editing_key = None;
                state.manager.memory.confirm_delete_key = None;
                state.manager.memory.error = None;
                state.changes.pane(Pane::Explorer);
            }
            MemoryUiAction::CancelAdd => {
                state.manager.memory.adding = false;
                state.manager.memory.add_draft = ManagerMemoryDraft::default();
                state.changes.pane(Pane::Explorer);
            }
            MemoryUiAction::SaveAdd(draft) => {
                state.save_manager_memory(None, draft, true);
            }
            MemoryUiAction::StartEdit(key) => {
                if let Some(entry) = state
                    .manager
                    .memory
                    .entries
                    .iter()
                    .find(|e| e.key == key)
                    .cloned()
                {
                    state.manager.memory.edit_draft = ManagerMemoryDraft::from_entry(&entry);
                    state.manager.memory.editing_key = Some(key);
                    state.manager.memory.adding = false;
                    state.manager.memory.confirm_delete_key = None;
                    state.manager.memory.error = None;
                    state.changes.pane(Pane::Explorer);
                }
            }
            MemoryUiAction::CancelEdit => {
                state.manager.memory.editing_key = None;
                state.changes.pane(Pane::Explorer);
            }
            MemoryUiAction::SaveEdit {
                original_key,
                draft,
            } => {
                state.save_manager_memory(Some(original_key), draft, false);
            }
            MemoryUiAction::AskDelete(key) => {
                state.manager.memory.confirm_delete_key = Some(key);
                state.manager.memory.editing_key = None;
                state.changes.pane(Pane::Explorer);
            }
            MemoryUiAction::ConfirmDelete(key) => {
                state.delete_manager_memory(key);
            }
            MemoryUiAction::CancelDelete => {
                state.manager.memory.confirm_delete_key = None;
                state.changes.pane(Pane::Explorer);
            }
            MemoryUiAction::DismissError => {
                state.manager.memory.error = None;
                state.changes.pane(Pane::Explorer);
            }
        }
    }
}

fn show_add_form(
    ui: &mut Ui,
    p: &Palette,
    draft: &mut ManagerMemoryDraft,
) -> Option<MemoryUiAction> {
    let mut action = None;
    Frame::new()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0, p.accent_bright.gamma_multiply(0.65)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                RichText::new("New memory fact")
                    .font(ui_font(Weight::SemiBold, 12.5))
                    .color(p.foreground),
            );
            let field_w = ui.available_width();
            let key_resp = text_field(
                ui,
                p,
                "memory_add_key",
                &mut draft.key,
                "Key (e.g. sortie_profile)",
                field_w,
                FieldStyle::default(),
            );
            key_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "New memory key")
            });

            show_category_and_tags(ui, p, "memory_add", draft);
            let submit_shortcut = show_value_editor(
                ui,
                p,
                "memory_add_value",
                &mut draft.value,
                "Fact or preference to remember...",
                "New memory value",
            );

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let can_save = !draft.key.trim().is_empty() && !draft.value.trim().is_empty();
                let save = ui
                    .add_enabled_ui(can_save, |ui| {
                        TextButton::new(ButtonKind::Primary, "Save")
                            .icon(Icon::Check)
                            .show(ui, p)
                    })
                    .inner;
                if (save.clicked() || (submit_shortcut && can_save)) && action.is_none() {
                    action = Some(MemoryUiAction::SaveAdd(draft.clone()));
                }
                if TextButton::new(ButtonKind::Secondary, "Cancel")
                    .show(ui, p)
                    .clicked()
                {
                    action = Some(MemoryUiAction::CancelAdd);
                }
            });
        });
    action
}

fn show_memory_card(
    ui: &mut Ui,
    p: &Palette,
    entry: &ManagerMemoryEntry,
    now_secs: i64,
    is_editing: bool,
    is_confirming_delete: bool,
    edit_draft: &mut ManagerMemoryDraft,
) -> Option<MemoryUiAction> {
    let mut action = None;
    let stroke = if is_editing {
        Stroke::new(1.5, p.accent_bright)
    } else if is_confirming_delete {
        Stroke::new(1.0, p.dot_danger.gamma_multiply(0.65))
    } else {
        Stroke::new(1.0, p.border)
    };
    Frame::new()
        .fill(p.surface1)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            // Top metadata row: category badge, key, updated timestamp, and action buttons.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                badge(ui, p, category_tone(&entry.category), &entry.category);
                ui.label(
                    RichText::new(&entry.key)
                        .font(ui_font(Weight::SemiBold, 12.5))
                        .color(p.foreground),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !is_editing && !is_confirming_delete {
                        let del_tip = format!("Delete memory {}", entry.key);
                        if IconButton::new(Icon::Trash, &del_tip)
                            .small()
                            .show(ui, p)
                            .clicked()
                        {
                            action = Some(MemoryUiAction::AskDelete(entry.key.clone()));
                        }
                        let edit_tip = format!("Edit memory {}", entry.key);
                        if IconButton::new(Icon::Pencil, &edit_tip)
                            .small()
                            .show(ui, p)
                            .clicked()
                        {
                            action = Some(MemoryUiAction::StartEdit(entry.key.clone()));
                        }
                    }
                    ui.label(
                        RichText::new(format_updated_at(&entry.updated_at, now_secs))
                            .font(ui_font(Weight::Regular, 11.0))
                            .color(p.foreground_extra_muted),
                    );
                });
            });

            if is_editing {
                let field_w = ui.available_width();
                let key_resp = text_field(
                    ui,
                    p,
                    ("memory_edit_key", &entry.key),
                    &mut edit_draft.key,
                    "Memory key",
                    field_w,
                    FieldStyle::default(),
                );
                key_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::TextInput,
                        ui.is_enabled(),
                        format!("Edit key for {}", entry.key),
                    )
                });
                show_category_and_tags(ui, p, &format!("memory_edit_{}", entry.key), edit_draft);
                let submit_shortcut = show_value_editor(
                    ui,
                    p,
                    &format!("memory_edit_val_{}", entry.key),
                    &mut edit_draft.value,
                    "Memory fact text...",
                    &format!("Edit value for {}", entry.key),
                );
                let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let can_save =
                        !edit_draft.key.trim().is_empty() && !edit_draft.value.trim().is_empty();
                    let save = ui
                        .add_enabled_ui(can_save, |ui| {
                            TextButton::new(ButtonKind::Primary, "Save")
                                .icon(Icon::Check)
                                .show(ui, p)
                        })
                        .inner;
                    if (save.clicked() || (submit_shortcut && can_save)) && action.is_none() {
                        action = Some(MemoryUiAction::SaveEdit {
                            original_key: entry.key.clone(),
                            draft: edit_draft.clone(),
                        });
                    }
                    if TextButton::new(ButtonKind::Secondary, "Cancel")
                        .show(ui, p)
                        .clicked()
                        || esc
                    {
                        action = Some(MemoryUiAction::CancelEdit);
                    }
                });
            } else {
                ui.add(
                    egui::Label::new(
                        RichText::new(&entry.value)
                            .font(ui_font(Weight::Regular, 12.5))
                            .color(p.foreground),
                    )
                    .wrap(),
                );
                if !entry.tags.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for tag in &entry.tags {
                            badge(ui, p, Tone::Neutral, &format!("#{tag}"));
                        }
                    });
                }
                if is_confirming_delete {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_min_height(ui_row(CONTROL_HEIGHT));
                        ui.label(muted(p, format!("Delete {}?", entry.key)));
                        ui.add_space(6.0);
                        if let Some(confirmed) = confirm_removal(ui, p, "Delete") {
                            action = Some(if confirmed {
                                MemoryUiAction::ConfirmDelete(entry.key.clone())
                            } else {
                                MemoryUiAction::CancelDelete
                            });
                        }
                    });
                }
            }
        });
    action
}

fn show_category_and_tags(
    ui: &mut Ui,
    p: &Palette,
    id_prefix: &str,
    draft: &mut ManagerMemoryDraft,
) {
    let selected_cat = MEMORY_CATEGORIES
        .iter()
        .copied()
        .find(|c| *c == draft.category.as_str())
        .unwrap_or("preference");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let cat_width = 112.0_f32.min((ui.available_width() * 0.42).max(90.0));
        select(
            ui,
            p,
            (id_prefix, "cat"),
            selected_cat,
            SelectStyle {
                width: Some(cat_width),
                menu_width: cat_width.max(132.0),
                tooltip: "Memory category",
                ..Default::default()
            },
            |ui| {
                for &cat in &MEMORY_CATEGORIES {
                    let row = MenuRow {
                        label: cat,
                        selected: cat == selected_cat,
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked() {
                        draft.category = cat.to_owned();
                    }
                }
            },
        );
        let tags_w = ui.available_width().max(60.0);
        let tags_resp = text_field(
            ui,
            p,
            (id_prefix, "tags"),
            &mut draft.tags,
            "Tags (comma-separated)",
            tags_w,
            FieldStyle::default(),
        );
        tags_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "Memory tags")
        });
    });
}

fn show_value_editor(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    value: &mut String,
    hint: &str,
    accessible_label: &str,
) -> bool {
    let mut submit_shortcut = false;
    Frame::new()
        .fill(p.surface0)
        .stroke(Stroke::new(1.0, p.border_accent))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            let resp = ui.add(
                TextEdit::multiline(value)
                    .id_salt(id_salt)
                    .desired_rows(3)
                    .desired_width(ui.available_width())
                    .frame(Frame::NONE)
                    .hint_text(hint)
                    .font(ui_font(Weight::Regular, 12.5))
                    .text_color(p.foreground),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), accessible_label)
            });
            if resp.has_focus()
                && ui.input(|i| i.key_pressed(Key::Enter) && (i.modifiers.command || i.modifiers.ctrl))
            {
                submit_shortcut = true;
            }
        });
    submit_shortcut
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

        assert!(texts.iter().any(|t| t == "Memory"), "{texts:?}");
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
