use crate::client::UiCommand;
use crate::config::{AgentStepsLevel, AppConfig, ContentWidthPreset, SendBehavior, SendShortcut};
use crate::display::{
    SUMMARY_LENGTH, format_compact_count, format_duration_secs, is_cloud_provider, plural,
    provider_entry_name, provider_name, relative_time, single_line_summary, unlisted_model_name,
};
use crate::icons::{BrandIcon, Icon};
use crate::flow;
use crate::motion;
use crate::plugins::{DaybreakState, SubscriptionAccount, UsageWindow, expand_draft_alias};
use crate::protocol::{
    AgentMode, AgentOptionControl, AgentStatus, BackgroundWorkItem, DiffScope,
    ProviderSnapshotEntry, ScheduleSummary, ScheduleTarget, TodoItem, thinking_label,
};
use crate::session::{kept_scroll, restore_focus};
use crate::state::{
    AppState, ConnectionState, ExplorerTab, ForegroundWaitInfo, ForegroundWaitTarget,
    ScheduleDerivedState,
};
use crate::tabs_layout::{PaneContent, SplitAxis, SplitPreset};
use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::{composer_light, frame_stats, overview, pull_request, queue, schedules, tab_drag};
use crate::ui::completions::{Completions, session_reference};
use crate::ui::subagents::{Link, Mark, draggable_pill, pill, pill_frame, show_agent_links};
use crate::ui::timeline::show_todo_items;
use crate::ui::widgets::{
    CONTROL_HEIGHT, IconButton, MENU_SEPARATOR_HEIGHT, MenuRow, paint_win2k_icon, menu_row_height, ScrollKey, SelectStyle, Tone, confirm_removal, context_menu, hover_fill, menu_caption, menu_message, menu_opened, menu_row, menu_separator, menu_width, message_box_height, message_editor_for_chat, model_menu, model_menu_width, muted, neutral_fill, paint_cached_text, paint_checkbox, paint_hover, paint_icon, paint_quota_ring, paint_spinner, paint_status_indicator, paint_truncated_text, pointer_in, row_galley_top, select, text_tooltip, tooltip,
};
use egui::emath::GuiRounding as _;
use crate::win2k::{self, Edge, Win2kIcon};
use egui::{
    Align, Align2, Color32, CornerRadius, Key, Layout, Margin, Modifiers, Pos2, Rect, RectAlign,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use fastframe_fonts::Weight;
use serde_json::json;

/// Send-disc diameter and minimum toolbar height.
pub const DISC: f32 = 28.0;
/// Side margin between the composer and its panel.
pub const SIDE_MARGIN: f32 = 16.0;

pub(super) struct DraggedSession(pub String);

fn handle_session_drop(response: &egui::Response, ui: &Ui, state: &mut AppState, agent_id: &str) {
    let Some(source) = response.dnd_hover_payload::<DraggedSession>() else {
        return;
    };
    if source.0 == agent_id {
        return;
    }
    let Some(reference) = session_reference(state, &source.0) else {
        return;
    };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
    ui.painter().rect_stroke(
        response.rect,
        CornerRadius::same(18),
        Stroke::new(1.0, state.palette.border_focus),
        StrokeKind::Inside,
    );
    if ui.input(|i| i.pointer.primary_released())
        && response.dnd_release_payload::<DraggedSession>().is_some()
    {
        if state.composer_text.ends_with(|c: char| !c.is_whitespace()) {
            state.composer_text.push(' ');
        }
        state.composer_text.push_str(&reference);
        state.composer_text.push(' ');
        state.history_cursor = None;
        state.cursor_to_end = true;
        state.focus_composer = true;
        ui.ctx().request_repaint();
    }
}

/// Space on each side of the conversation and of the message box. The classic Windows themes keep
/// the text off their wide scroll bar.
fn column_margin() -> f32 {
    if win2k::scroll_bar_room() > 0.0 { win2k::SCROLL_BAR + 8.0 } else { SIDE_MARGIN }
}

/// One toolbar select: what it shows, and what it says when there is only room for its icon.
pub struct Pill<'a> {
    pub icon: Icon,
    pub brand: Option<BrandIcon>,
    pub text: std::borrow::Cow<'a, str>,
    pub tooltip: String,
    pub tint: Option<Color32>,
    pub gauge: Option<(f32, Color32)>,
}

pub(crate) const USAGE_PANEL_WIDTH: f32 = 272.0;

/// Narrow views, such as split panes and phones, give up their margins before the text.
const LEAST: f32 = 560.0;

/// How wide a conversation and its message box are in a view `avail_w` wide.
pub fn column_width(preset: ContentWidthPreset, avail_w: f32) -> f32 {
    // A narrow pane gives up its margins too, down to 8 points.
    let most = (avail_w - 2.0 * column_margin()).max((avail_w - 16.0).clamp(40.0, 200.0));
    (avail_w * preset.share()).max(LEAST).min(most).floor()
}

/// Where a conversation and its message box start in a view `avail_w` wide, and how wide they are.
/// They are in the middle, or next to the overview card if it would cover them there. The card
/// covers them only where it leaves too little room for text.
pub fn conversation_column(preset: ContentWidthPreset, avail_w: f32, overview: bool) -> (f32, f32) {
    let width = column_width(preset, avail_w);
    let left = ((avail_w - width) * 0.5).floor();
    let room = avail_w - overview::space();
    let beside = width.min(room - super::turn_rail::MARGIN).floor();
    if !overview || left + width <= room || beside < LEAST {
        return (left, width);
    }
    ((room - beside).floor(), beside)
}

/// Where the message box goes in the panel: in line with the conversation, and as wide.
pub fn composer_column(ui: &Ui, state: &AppState) -> Rect {
    let avail_w = ui.available_width();
    let overview = !state.is_split() && overview::is_shown(state, avail_w);
    let (side_pad, width) = conversation_column(state.config.content_width, avail_w, overview);
    let origin = ui.cursor().min;
    Rect::from_min_size(
        Pos2::new(origin.x + side_pad, origin.y + 4.0),
        Vec2::new(width, f32::INFINITY),
    )
}

/// The corner radius of the message box.
const BOX_RADIUS: u8 = 18;

/// The rounded frame around the message and its toolbar, in a ring that lights up with the focus.
pub fn composer_frame(p: &Palette, focused: bool, pad_v: i8) -> egui::Frame {
    if p.win2k {
        // The text has a well of its own, see [`composer_text_well`].
        return egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6));
    }
    let border = if let Some(g) = p.glass {
        if focused {
            p.border_focus
        } else if g.kind == crate::theme::GlassKind::LiquidGlass {
            p.border_accent
        } else {
            g.rim_top.gamma_multiply(0.45)
        }
    } else if focused {
        p.border_focus
    } else {
        p.border_accent
    };
    let ring = if focused {
        p.accent_bright.gamma_multiply(if p.glass.is_some() {
            0.28
        } else if p.dark {
            0.20
        } else {
            0.16
        })
    } else {
        p.foreground.gamma_multiply(0.035)
    };
    let fill = if p.glass.is_some() {
        Color32::from_rgba_unmultiplied(p.surface1.r(), p.surface1.g(), p.surface1.b(), 224)
    } else {
        p.surface1
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(BOX_RADIUS))
        .shadow(egui::Shadow {
            offset: [0, 0],
            blur: if focused { 6 } else { 0 },
            spread: 4,
            color: ring,
        })
        .inner_margin(egui::Margin {
            left: 8,
            right: 8,
            top: pad_v,
            bottom: 8,
        })
}

/// Lays the text of the message box out. The Windows 2000 theme puts it in a white field above the
/// buttons.
pub fn composer_text_well<R>(ui: &mut Ui, p: &Palette, content: impl FnOnce(&mut Ui) -> R) -> R {
    if !p.win2k {
        return content(ui);
    }
    let frame = egui::Frame::new()
        .fill(win2k::WINDOW)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(egui::Margin { left: 5, right: 3, top: 5, bottom: 3 });
    frame.show(ui, content).inner
}

/// Space under the message box, more of it when the frame time counter sits there.
pub fn space_below_composer(ui: &mut Ui, state: &AppState) {
    ui.add_space(match frame_stats::strip(state) {
        0.0 if state.palette.win2k => 2.0,
        0.0 => SIDE_MARGIN,
        strip => strip,
    });
}

/// Whether the shortcut that sends a message was pressed. Takes the key.
pub fn take_send_key(ui: &Ui, shortcut: SendShortcut) -> bool {
    ui.input_mut(|i| match shortcut {
        SendShortcut::Enter => take_enter(&mut i.events, |m| !(m.shift || m.command || m.alt)),
        SendShortcut::ModEnter => take_enter(&mut i.events, |m| m.command),
    })
}

/// Consumes send shortcut and returns its send behavior.
fn take_send_keys(ui: &Ui, config: &AppConfig) -> Option<SendBehavior> {
    let behavior = config.send_behavior;
    if take_send_key(ui, config.send_shortcut) {
        return Some(behavior);
    }
    let alternate = config.send_shortcut == SendShortcut::Enter
        && ui.input_mut(|i| take_enter(&mut i.events, |m| m.command && !m.shift && !m.alt));
    alternate.then(|| behavior.alternate())
}

/// Persistent widget ID of the conversation composer text editor.
pub fn composer_id() -> egui::Id {
    egui::Id::unique("paseo_composer_textarea")
}

/// The message box: pasted images, the text, and a toolbar of agent settings with Send or Stop.
pub fn show_composer(ui: &mut Ui, state: &mut AppState) {
    let Some(agent_id) = state.selected_agent_id.clone() else {
        return;
    };
    let p = state.palette;
    let pad_v = state.config.density.composer_pad_v();

    let (is_running, live_provider, live_model, live_mode, live_thinking, live_modes) = state
        .agents
        .get(&agent_id)
        .map(|a| {
            (
                a.snapshot.is_running(),
                a.snapshot.provider.clone(),
                a.snapshot.model.clone(),
                a.snapshot.current_mode_id.clone(),
                a.snapshot
                    .effective_thinking_option_id
                    .clone()
                    .or_else(|| a.snapshot.thinking_option_id.clone()),
                a.snapshot.available_modes.clone().unwrap_or_default(),
            )
        })
        .unwrap_or_default();
    let can_switch = state.supports_provider_switching()
        && state.providers.iter().any(|entry| entry.enabled != Some(false));
    let staged_switch = state.staged_switches.get(&agent_id).cloned();
    let (provider, current_model, current_mode, current_thinking, modes) =
        if let Some(ref sw) = staged_switch {
            let target_modes = state
                .providers
                .iter()
                .find(|e| e.provider == sw.provider)
                .and_then(|e| e.modes.clone())
                .unwrap_or_default();
            (
                sw.provider.clone(),
                sw.model.clone(),
                sw.mode_id.clone(),
                sw.thinking_option_id.clone(),
                target_modes,
            )
        } else {
            (
                live_provider.clone(),
                live_model,
                live_mode,
                live_thinking,
                live_modes,
            )
        };
    let live_cwd = state.agents.get(&agent_id).map(|a| a.snapshot.cwd.clone()).unwrap_or_default();
    let is_staged = staged_switch.is_some();
    if !is_staged && state.agents.get(&agent_id).is_some_and(|a| a.snapshot.controls.is_none()) {
        state.ensure_agent_controls_loaded(&agent_id);
    }
    let (option_controls, option_values): (
        Vec<AgentOptionControl>,
        serde_json::Map<String, serde_json::Value>,
    ) = if let Some(ref sw) = staged_switch {
        let cached = state
            .staged_switch_controls_key(&agent_id)
            .and_then(|key| state.ensure_provider_controls_loaded(key, &sw.provider_options));
        match cached {
            Some(c) if c.error.is_none() => {
                let mut merged = c.default_options;
                for (k, v) in &sw.provider_options {
                    if v.is_null() {
                        merged.remove(k);
                    } else {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                (c.controls, merged)
            }
            _ => (Vec::new(), sw.provider_options.clone()),
        }
    } else if let Some(agent) = state.agents.get(&agent_id) {
        (
            agent.snapshot.effective_controls().into_owned(),
            agent.snapshot.effective_options().into_owned(),
        )
    } else {
        (Vec::new(), serde_json::Map::new())
    };
    let queue_switch = is_staged && is_running && state.supports_agent_message_queue();
    let target_provider_label = staged_switch
        .as_ref()
        .map(|sw| provider_name(&state.providers, &sw.provider));

    let composer_id = composer_id();
    let is_focused = ui.memory(|m| m.has_focus(composer_id));

    let mut link = None;
    let advance = is_focused && !state.broadcast.active
        && ui.input_mut(|i| take_enter(&mut i.events, |m| m.command && m.alt && !m.shift));
    let mut trigger_send = advance.then_some(state.config.send_behavior);
    let mut trigger_cancel = false;
    let mut staged_action: Option<StagedSwitchAction> = None;
    let mut new_provider: Option<String> = None;
    let mut new_model: Option<Option<String>> = None;
    let mut new_mode: Option<String> = None;
    let mut new_thinking: Option<Option<String>> = None;
    let mut new_option: Option<(String, String, serde_json::Value)> = None;
    let mut new_sub_account: Option<AccountPick> = None;
    let mut toggle_daybreak: Option<bool> = None;
    let mut refresh_usage = false;

    // Live alias expansion preview (from `paseo-alias`)
    let alias_preview = state
        .use_builtin_aliases()
        .then(|| expand_draft_alias(&state.aliases.aliases, &state.composer_text))
        .flatten();

    // Current agent's subscription route (from `paseo-subscriptions`)
    let agent_route = (!is_staged && state.use_builtin_subscriptions())
        .then(|| {
            state
                .subscriptions
                .agents
                .iter()
                .find(|r| r.agent_id == agent_id)
                .cloned()
        })
        .flatten();
    let route_family = if state.use_builtin_subscriptions() && (is_staged || state.subscriptions.show_composer_pill) {
        if !is_staged {
            agent_route
                .as_ref()
                .map(|r| r.family.clone())
                .or_else(|| state.subscriptions.providers.get(&provider).cloned())
        } else {
            provider.strip_suffix("-cloud").map(ToOwned::to_owned)
        }
    } else {
        None
    };

    let mut pill_action = None;
    let mut broadcast_action: Option<BroadcastAction> = None;
    let broadcast_targets = state.broadcast_valid_targets();
    let broadcast_count = broadcast_targets.len();

    let in_overview = !state.is_split() && overview::is_shown(state, ui.available_width());
    let column = composer_column(ui, state);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(column)
            .layout(egui::Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(column.width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let area = ui.available_rect_before_wrap();
            let mut pills = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::left_to_right(Align::Min).with_main_wrap(true)),
            );
            pills.spacing_mut().item_spacing = Vec2::splat(6.0);
            link = show_agent_links(&mut pills, state, &p, &agent_id);
            pill_action = show_status_pills(&mut pills, state, &p, &agent_id, in_overview);
            if let Some(ref sw) = staged_switch {
                let can_switch_now = state.supports_imperative_provider_switch() && !is_running;
                staged_action = show_staged_switch_pill(
                    &mut pills,
                    &p,
                    &sw.provider,
                    target_provider_label.as_deref().unwrap_or(&sw.provider),
                    queue_switch,
                    can_switch_now,
                );
            }
            let mut aot_event: Option<(String, crate::plugin_aot::PluginUiEvent)> = None;
            let (aot_selects, pill_items) = if state.config.experimental_aot_plugins {
                partition_aot_composer_items(
                    state
                        .aot_plugins
                        .loaded_outputs()
                        .filter(|(pid, _)| state.lists_compiled(pid)),
                )
            } else {
                (Vec::new(), Vec::new())
            };
            for (pid, item) in pill_items {
                if let Some(ev) = crate::plugin_aot::show_composer_item(&mut pills, &p, &item) {
                    aot_event = Some((pid, ev));
                }
            }
            if let Some(action) = show_cpu_pill(&mut pills, state, &p, &agent_id) {
                pill_action = Some(action);
            }
            let height = pills.min_rect().height();
            if height > 0.0 {
                ui.add_space(height + 6.0);
            }
            queue::show_queue(ui, state, &p);
            if let Some(preview) = &alias_preview {
                show_alias_preview(ui, &p, preview);
            }
            show_dictation_strip(ui, state, &p, LISTENING, true);
            let broadcasting = state.broadcast.active && !broadcast_targets.is_empty();
            if broadcasting {
                if let Some(act) = show_broadcast_bar(ui, state, &p, &broadcast_targets) {
                    broadcast_action = Some(act);
                }
            }
            let base_frame = if broadcasting {
                let mut f = composer_frame(&p, is_focused, pad_v);
                f.stroke = Stroke::new(1.0, p.accent_bright.gamma_multiply(if is_focused { 0.85 } else { 0.55 }));
                f
            } else {
                composer_frame(&p, is_focused, pad_v)
            };
            let frame = base_frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let keys = composer_text_well(ui, &p, |ui| {
                        show_attachments(ui, &mut state.pasted_images, &p, composer_id);
                        show_text(ui, state, &p, composer_id, is_focused, &agent_id, &live_cwd)
                    });
                    trigger_send = trigger_send.or(keys);
                    ui.add_space(8.0);

                    let bar_size =
                        Vec2::new(ui.available_width(), DISC.max(ui_row(CONTROL_HEIGHT)));
                    let (bar, _) = ui.allocate_exact_size(bar_size, Sense::hover());
                    let cy = bar.center().y;
                    attach_button(ui, state, &p, bar, composer_id);

                    let can_send =
                        !state.composer_text.trim().is_empty() || !state.pasted_images.is_empty();
                    let disc_at = Pos2::new(bar.right() - DISC * 0.5, cy);
                    if is_running && !can_send && broadcast_count <= 1 {
                        trigger_cancel = stop_disc(ui, &p, disc_at, composer_id);
                    } else {
                        let keys = state.config.send_shortcut.label();
                        let (icon, label) = if state.broadcast.active && broadcast_count > 1 {
                            (Icon::ArrowUp, format!("Send to {}", plural(broadcast_count, "tab")))
                        } else {
                            match (&target_provider_label, is_running && can_send) {
                                (Some(target), _) if queue_switch => (Icon::Clock, format!("Queue switch to {target}")),
                                (Some(target), _) => (Icon::ArrowUp, format!("Send and switch to {target}")),
                                (None, true) => {
                                    let (icon, label) = match state.config.send_behavior {
                                        SendBehavior::Steer => (Icon::ArrowRight, "Send into the current turn"),
                                        SendBehavior::Queue => (Icon::Clock, "Send after the current turn"),
                                        SendBehavior::Interrupt => (Icon::Zap, "Interrupt and send now"),
                                    };
                                    (icon, label.to_owned())
                                }
                                (None, false) => (Icon::ArrowUp, "Send".to_owned()),
                            }
                        };
                        if send_action_disc(ui, &p, disc_at, composer_id, (icon, &label), keys, can_send) {
                            trigger_send = Some(state.config.send_behavior);
                        }
                    }

                    let mic_at = Pos2::new(bar.right() - DISC - 4.0 - DISC * 0.5, cy);
                    if dictation_disc(ui, state, &p, mic_at, composer_id) {
                        let ctx = ui.ctx().clone();
                        state.toggle_dictation(&ctx);
                    }

                    // Multi-tab broadcast picker button right before the mic and send discs
                    let bc_width = show_broadcast_picker(
                        ui,
                        state,
                        &p,
                        bar.right() - 2.0 * DISC - 10.0,
                        cy,
                        composer_id,
                        broadcast_count,
                        &mut broadcast_action,
                    );

                    let entry = state.providers.iter().find(|e| e.provider == provider);
                    let staged_cloud_account = staged_switch
                        .as_ref()
                        .filter(|sw| is_cloud_provider(&sw.provider))
                        .and_then(|sw| sw.provider_options.get("account"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|id| *id != "auto");
                    let account_id = if is_staged {
                        staged_cloud_account
                    } else {
                        agent_route.as_ref().map(|r| r.account_id.as_str())
                    };
                    let accounts: Vec<&SubscriptionAccount> = route_family
                        .as_ref()
                        .map(|family| {
                            state
                                .subscriptions
                                .accounts
                                .iter()
                                .filter(|a| {
                                    a.family == *family
                                        && (!state.subscriptions.hide_cli_logins
                                            || a.kind != "main"
                                            || !a.paused()
                                            || account_id == Some(a.id.as_str()))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let daybreak = (!is_staged && provider == "codex")
                        .then(|| state.chat_daybreak(&agent_id))
                        .flatten();
                    let settings = Rect::from_min_max(
                        Pos2::new(bar.left() + DISC + 2.0, bar.top()),
                        Pos2::new((bar.right() - 2.0 * DISC - bc_width - 14.0).max(bar.left() + DISC + 2.0), bar.bottom()),
                    );
                    let mut toolbar = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(settings)
                            .layout(egui::Layout::left_to_right(Align::Center)),
                    );
                    toolbar.spacing_mut().item_spacing.x = 2.0;
                    show_agent_settings(
                        &mut toolbar,
                        &p,
                        &AgentSettings {
                            provider: &provider,
                            live_provider: &live_provider,
                            providers: &state.providers,
                            can_switch,
                            staged: is_staged,
                            entry,
                            model: current_model.as_deref(),
                            thinking: current_thinking.as_deref(),
                            modes: &modes,
                            mode: current_mode.as_deref(),
                            option_controls: &option_controls,
                            option_values: &option_values,
                            accounts: &accounts,
                            account: account_id,
                            subscriptions: &state.subscriptions,
                            route: agent_route.as_ref(),
                            refreshing_usage: state.subscriptions_refreshing,
                            session_metrics: state.agents.get(&agent_id).map_or(&[], |agent| {
                                agent.snapshot.session_metrics.as_slice()
                            }),
                            follows_default: if is_staged {
                                staged_cloud_account.is_none()
                            } else {
                                agent_route.as_ref().is_none_or(|r| !r.pinned)
                            },
                            daybreak,
                            aot_selects: &aot_selects,
                        },
                        &mut new_provider,
                        &mut new_model,
                        &mut new_thinking,
                        &mut new_mode,
                        &mut new_option,
                        &mut new_sub_account,
                        &mut toggle_daybreak,
                        &mut refresh_usage,
                        &mut aot_event,
                    );
                });
            let status = state.agent_status(&agent_id);
            let edge = frame.response.rect;
            if let Some(g) = p.glass {
                super::glass::paint_glass_overlay_chrome(
                    ui.painter(),
                    edge,
                    f32::from(BOX_RADIUS),
                    g,
                    if is_focused { 1.0 } else { 0.72 },
                );
            }
            composer_light::show(ui, &p, &agent_id, status, edge, BOX_RADIUS, state.anim_time());
            handle_session_drop(&frame.response, ui, state, &agent_id);
            if let Some((pid, ev)) = aot_event {
                let ctx = ui.ctx().clone();
                state.dispatch_aot_event(&pid, &ev, &ctx);
            }
            if is_focused {
                let completions = Completions { agent_id: Some(&agent_id), cwd: Some(&live_cwd) };
                let at = frame.response.rect;
                if completions.show(ui, &p, state, composer_id, at, |s| &mut s.composer_text) {
                    state.focus_composer = true;
                }
            }
        },
    );
    space_below_composer(ui, state);

    match pill_action {
        Some(PillAction::Steps(level)) => {
            state.config.better_paseo.agent_steps = level;
            state.config.save();
        }
        Some(PillAction::Resources) => state.open_view(crate::state::ActiveView::Processes),
        Some(PillAction::Budgets) => {
            crate::ui::settings::open_budgets_section();
            state.open_view(crate::state::ActiveView::Settings);
        }
        Some(PillAction::Changes) => {
            state.focus_mode = false;
            state.show_right_explorer = true;
            state.explorer.active_tab = ExplorerTab::Changes;
            state.set_diff_scope(DiffScope::All);
            state.sync_explorer_for_selected();
        }
        Some(PillAction::Sortie) => state.open_sortie_explorer(),
        Some(PillAction::Cua) => state.open_cua_explorer(),
        Some(PillAction::SplitCua(axis)) => {
            let content = PaneContent::cua(state.selected_workspace_id.clone());
            state.split_content_tab(content, axis);
        }
        Some(PillAction::MoveCuaToPane(pane_id)) => {
            let content = PaneContent::cua(state.selected_workspace_id.clone());
            state.set_split_pane_content(pane_id, content);
        }
        Some(PillAction::ShowOnlyCua) => {
            let content = PaneContent::cua(state.selected_workspace_id.clone());
            state.unsplit_to_content(Some(content));
        }
        Some(PillAction::CloseCuaPane(pane_id)) => state.close_split_pane(pane_id),
        Some(PillAction::ListBackgroundWork) => state.list_background_work(&agent_id),
        Some(PillAction::StopBackgroundWork(item)) => state.stop_background_work(&agent_id, &item),
        Some(PillAction::JumpToForegroundTool(row_id)) => {
            state.jump_to_timeline_row(&agent_id, row_id);
        }
        Some(PillAction::OpenForegroundProcesses) => state.open_processes_explorer(),
        Some(PillAction::RefreshSchedules) => state.refresh_schedules(),
        Some(PillAction::PauseHeartbeat(id)) => state.pause_schedule(id),
        Some(PillAction::ResumeHeartbeat(id)) => state.resume_schedule(id),
        Some(PillAction::RunHeartbeatNow(id)) => state.run_schedule_once(id),
        Some(PillAction::DeleteHeartbeat(id)) => state.delete_schedule(id),
        Some(PillAction::OpenSchedules(id)) => {
            schedules::focus_agent_heartbeats(state, &id);
            state.open_view(crate::state::ActiveView::Schedules);
        }
        None => {}
    }
    match broadcast_action {
        Some(BroadcastAction::Toggle(id)) => state.toggle_broadcast_target(&id),
        Some(BroadcastAction::FocusTab(id)) => state.select_agent(id),
        Some(BroadcastAction::Remove(id)) => state.broadcast.remove_target(&id),
        Some(BroadcastAction::AllOpenTabs) => state.broadcast_to_open_tabs(),
        Some(BroadcastAction::AllSplitPanes) => state.broadcast_to_split_panes(),
        Some(BroadcastAction::Group(gid)) => state.broadcast_to_group(&gid),
        Some(BroadcastAction::SplitTargets(preset)) => {
            let targets = state.broadcast_valid_targets();
            state.apply_split_preset(targets, preset);
        }
        Some(BroadcastAction::StopRunning) => {
            let running_ids: Vec<String> = state
                .broadcast_valid_targets()
                .into_iter()
                .filter(|id| state.agents.get(id).is_some_and(|a| a.snapshot.is_running()))
                .collect();
            let count = running_ids.len();
            for id in running_ids {
                state.stop_agent(id);
            }
            if count > 0 {
                state.show_toast(format!("Stopping {}", plural(count, "agent")));
            }
        }
        Some(BroadcastAction::Clear) => state.clear_broadcast(),
        None => {}
    }
    if let Some(behavior) = trigger_send {
        let has_text = !state.composer_text.trim().is_empty() && !state.composer_text.trim_start().starts_with('/');
        state.send_composer_message_as(behavior);
        if advance && has_text && state.composer_text.is_empty() {
            super::sidebar::next_attention(state);
        }
    }
    match link {
        Some(Link::Open(id)) => state.select_agent(id),
        Some(Link::Detach(id)) => state.detach_confirm_agent = Some(id),
        Some(Link::Archive(id)) => state.ask_to_archive_agent(id),
        Some(Link::ArchiveFinished(id)) => state.archive_finished_subagents(&id),
        Some(Link::OpenProvider { parent_id, id }) => {
            state.open_provider_subagent(parent_id, id);
        }
        Some(Link::ArchiveProvider { parent_id, id }) => {
            state.archive_provider_subagent(parent_id, id);
        }
        None => {}
    }
    if trigger_cancel {
        state.stop_agent(agent_id.clone());
    }
    match staged_action {
        Some(StagedSwitchAction::Cancel) => state.clear_staged_provider_switch(&agent_id),
        Some(StagedSwitchAction::SwitchNow) => state.switch_provider_now(&agent_id),
        None => {}
    }
    if let Some(provider_id) = new_provider {
        state.stage_provider_switch(&agent_id, provider_id);
    }
    let mut staged_controls_input_changed = false;
    if let Some(model_id) = new_model {
        if let Some(sw) = state.staged_switches.get_mut(&agent_id) {
            sw.model = model_id;
            sw.thinking_option_id = None;
            staged_controls_input_changed = true;
        } else {
            state.request_set_model(&agent_id, model_id);
        }
    }
    if let Some(mode_id) = new_mode {
        if let Some(sw) = state.staged_switches.get_mut(&agent_id) {
            sw.mode_id = Some(mode_id);
            staged_controls_input_changed = true;
        } else {
            state.request_set_mode(&agent_id, mode_id);
        }
    }
    if let Some(thinking_option_id) = new_thinking {
        if let Some(sw) = state.staged_switches.get_mut(&agent_id) {
            sw.thinking_option_id = thinking_option_id;
            staged_controls_input_changed = true;
        } else {
            state.request_set_thinking(&agent_id, thinking_option_id);
        }
    }
    if staged_controls_input_changed {
        state.reconcile_staged_switch_options_if_cached(&agent_id, &option_controls);
        if let Some(key) = state.staged_switch_controls_key(&agent_id)
            && let Some(opts) = state.staged_switches.get(&agent_id).map(|s| s.provider_options.clone())
        {
            state.ensure_provider_controls_loaded(key, &opts);
        }
        state.changes.pane(crate::pane::Pane::Composer);
    }
    if let Some((key, label, value)) = new_option {
        if let Some(sw) = state.staged_switches.get_mut(&agent_id) {
            if value.is_null() {
                sw.provider_options.remove(&key);
            } else {
                sw.provider_options.insert(key, value);
            }
            state.changes.pane(crate::pane::Pane::Composer);
        } else {
            state.request_set_option(&agent_id, key, label, value);
        }
    }
    match &new_sub_account {
        Some(AccountPick::Manage) => state.open_view(crate::state::ActiveView::Subscriptions),
        Some(AccountPick::Redeem(id)) => {
            if let Some(a) = state.subscriptions.accounts.iter().find(|a| &a.id == id).cloned() {
                state.open_account_dialog(crate::accounts::AccountTask::Redeem, a.family.clone(), Some(&a));
                if let Some(dialog) = &mut state.account_dialog {
                    dialog.form.agent = Some(agent_id.clone());
                }
            }
        }
        Some(AccountPick::Fork(destination)) => state.open_account_form(
            crate::accounts::AccountTask::Edit(crate::accounts::Editor::Fork),
            provider.clone(),
            None,
            json!({"agentId":agent_id,"destination":destination}),
        ),
        _ => {}
    }
    if let Some(AccountPick::Switch(account_id, allow_limited)) = new_sub_account {
        if let Some(sw) = state
            .staged_switches
            .get_mut(&agent_id)
            .filter(|sw| is_cloud_provider(&sw.provider))
        {
            match account_id {
                Some(id) => {
                    sw.provider_options.insert("account".into(), json!(id));
                }
                None => {
                    sw.provider_options.remove("account");
                }
            }
        } else {
            state.switch_account(&agent_id, account_id, allow_limited, false);
        }
    }
    if refresh_usage {
        state.refresh_subscriptions_usage();
        ui.ctx().request_repaint();
    }
    if let Some(value) = toggle_daybreak {
        state.set_daybreak(&agent_id, Some(value), false);
    }
}

/// Splits compiled plugin composer contributions into toolbar selects and strip pills,
/// keeping at most one item per `(plugin_id, item_id)` so paired toolbar/pill items do not duplicate.
fn partition_aot_composer_items<'a>(
    outputs: impl Iterator<Item = (&'a str, &'a crate::plugin_aot::AotPluginOutput)>,
) -> (
    Vec<(String, String, crate::plugin_aot::PluginUiNode)>,
    Vec<(String, crate::plugin_aot::AotPluginScreen)>,
) {
    let loaded: Vec<_> = outputs.collect();
    let mut seen_keys: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let mut selects = Vec::new();
    for (pid, out) in &loaded {
        for item in &out.composer_items {
            if item.tree.render_error().is_none()
                && !item.tree.is_effectively_empty()
                && item.tree.as_select().is_some()
                && seen_keys.insert(((*pid).to_owned(), item.id.clone()))
            {
                selects.push(((*pid).to_owned(), item.id.clone(), item.tree.clone()));
            }
        }
    }
    let mut pills = Vec::new();
    for (pid, out) in loaded {
        for item in &out.composer_items {
            if item.tree.render_error().is_none()
                && !item.tree.is_effectively_empty()
                && item.tree.as_select().is_none()
                && seen_keys.insert((pid.to_owned(), item.id.clone()))
            {
                pills.push((pid.to_owned(), item.clone()));
            }
        }
        for item in &out.chat_footers {
            if item.tree.render_error().is_none() && !item.tree.is_effectively_empty() {
                pills.push((pid.to_owned(), item.clone()));
            }
        }
    }
    (selects, pills)
}

fn aot_select_tooltip(sel: &crate::plugin_aot::ComposerSelect<'_>) -> String {
    match sel
        .options
        .iter()
        .find(|o| o.value == sel.value)
        .map(|o| o.detail.as_str())
        .filter(|d| !d.is_empty())
    {
        Some(detail) => format!("{} · {detail}", sel.label),
        None => sel.label.to_owned(),
    }
}

/// Where the pills above the composer lead.
enum PillAction {
    Budgets,
    Resources,
    Steps(AgentStepsLevel),
    Changes,
    Sortie,
    Cua,
    SplitCua(SplitAxis),
    MoveCuaToPane(u64),
    ShowOnlyCua,
    CloseCuaPane(u64),
    ListBackgroundWork,
    StopBackgroundWork(BackgroundWorkItem),
    JumpToForegroundTool(u64),
    OpenForegroundProcesses,
    RefreshSchedules,
    PauseHeartbeat(String),
    ResumeHeartbeat(String),
    RunHeartbeatNow(String),
    DeleteHeartbeat(String),
    OpenSchedules(String),
}

enum BroadcastAction {
    Toggle(String),
    FocusTab(String),
    Remove(String),
    AllOpenTabs,
    AllSplitPanes,
    Group(String),
    SplitTargets(SplitPreset),
    StopRunning,
    Clear,
}

/// Shows the active multi-send mission-control strip above the composer frame.
fn show_broadcast_bar(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    targets: &[String],
) -> Option<BroadcastAction> {
    let mut action = None;
    let area = ui.available_rect_before_wrap();
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(Align::Min).with_main_wrap(true)),
    );
    row.spacing_mut().item_spacing = Vec2::splat(6.0);

    let mut running_count = 0usize;
    let mut asking_count = 0usize;
    for id in targets {
        if let Some(entry) = state.agents.get(id) {
            match entry.snapshot.agent_status() {
                AgentStatus::Running => running_count += 1,
                AgentStatus::NeedsInput => asking_count += 1,
                _ => {}
            }
        }
    }

    // Leading status badge with live cohort pulse
    let header_text = if asking_count > 0 {
        format!("Multi-send · {}, {asking_count} waiting", plural(targets.len(), "tab"))
    } else if running_count > 0 {
        format!("Multi-send · {}, {running_count} running", plural(targets.len(), "tab"))
    } else {
        format!("Multi-send · {}", plural(targets.len(), "tab"))
    };
    let font = ui_font(Weight::Medium, 12.0);
    let galley = row
        .painter()
        .layout_no_wrap(header_text, font.clone(), p.accent_text());
    let (hrect, _, _) = pill_frame(&mut row, p, 14.0 + 5.0 + galley.size().x, true);
    let hcy = hrect.center().y;
    paint_icon(&row, Icon::Users, Pos2::new(hrect.left() + 7.0, hcy), 13.0, p.accent_text());
    row.painter().galley(
        Pos2::new(hrect.left() + 19.0, row_galley_top(row.painter(), hcy, &galley)),
        galley,
        p.accent_text(),
    );

    // Interactive target chips: click body to jump to tab, click X to remove from multi-send
    const MAX_CHIPS: usize = 6;
    for id in targets.iter().take(MAX_CHIPS) {
        let Some(entry) = state.agents.get(id) else {
            continue;
        };
        let is_active = state.selected_agent_id.as_deref() == Some(id.as_str());
        let title = entry.snapshot.display_title();
        let chip_font = ui_font(if is_active { Weight::Medium } else { Weight::Regular }, 12.0);
        let title_w = row
            .painter()
            .layout_no_wrap(title.to_owned(), chip_font.clone(), p.foreground)
            .size()
            .x
            .min(120.0);
        let chip_w = 16.0 + title_w + 18.0;
        let (crect, resp, _) = pill_frame(&mut row, p, chip_w, is_active);
        let ccy = crect.center().y;
        let status = entry.snapshot.agent_status();
        if status != AgentStatus::Idle {
            paint_status_indicator(
                row.painter(),
                Pos2::new(crect.left() + 5.0, ccy),
                status,
                p,
                state.anim_time(),
            );
        } else {
            let dot_color = state
                .tab_groups
                .group_of(id)
                .map_or(p.accent_bright, |g| g.color.color(p.dark));
            row.painter()
                .circle_filled(Pos2::new(crect.left() + 5.0, ccy), 3.0, dot_color);
        }
        paint_truncated_text(
            row.painter(),
            crect.left() + 16.0,
            ccy,
            title_w + 1.0,
            title,
            chip_font,
            p.foreground,
        );
        let close_center = Pos2::new(crect.right() - 5.0, ccy);
        let close_hit = Rect::from_center_size(close_center, Vec2::splat(16.0));
        let close_resp = row.interact(close_hit, row.scope_id().with(("bc_rm", id)), Sense::click());
        let close_tint = if close_resp.hovered() {
            p.foreground
        } else {
            p.foreground_muted
        };
        paint_icon(&row, Icon::X, close_center, 11.0, close_tint);
        if tooltip(close_resp, p, &format!("Remove {title} from multi-send"), None).clicked() {
            action = Some(BroadcastAction::Remove(id.clone()));
        } else if tooltip(resp, p, &format!("Focus {title}"), None).clicked() {
            action = Some(BroadcastAction::FocusTab(id.clone()));
        }
    }
    if targets.len() > MAX_CHIPS {
        let more_text = format!("+{} more", targets.len() - MAX_CHIPS);
        let mg = row
            .painter()
            .layout_no_wrap(more_text, ui_font(Weight::Regular, 12.0), p.foreground_muted);
        let (mrect, _, _) = pill_frame(&mut row, p, mg.size().x, false);
        row.painter().galley(
            Pos2::new(mrect.left(), row_galley_top(row.painter(), mrect.center().y, &mg)),
            mg,
            p.foreground_muted,
        );
    }

    // One-click Stop All when 2+ targeted tabs are running
    if running_count >= 2 {
        let stop_label = format!("Stop {running_count}");
        let stop_g = row
            .painter()
            .layout_no_wrap(stop_label, font.clone(), p.status_danger);
        let (strect, stresp, _) = pill_frame(&mut row, p, 14.0 + 4.0 + stop_g.size().x, false);
        let stcy = strect.center().y;
        paint_icon(&row, Icon::CircleStop, Pos2::new(strect.left() + 7.0, stcy), 12.0, p.status_danger);
        row.painter().galley(
            Pos2::new(strect.left() + 18.0, row_galley_top(row.painter(), stcy, &stop_g)),
            stop_g,
            p.status_danger,
        );
        if tooltip(stresp, p, "Stop all running multi-send agents", None).clicked() {
            action = Some(BroadcastAction::StopRunning);
        }
    }

    // Smart Split / Grid button for broadcast targets
    if targets.len() >= 2 {
        let (preset, label, icon, tip) = if targets.len() >= 3 {
            (
                SplitPreset::Grid2x2,
                "Grid",
                Icon::Blocks,
                "View all multi-send tabs in a 2×2 grid",
            )
        } else {
            (
                SplitPreset::SideBySide,
                "Split",
                Icon::Columns2,
                "Show these tabs side by side",
            )
        };
        let split_g = row
            .painter()
            .layout_no_wrap(label.into(), font.clone(), p.foreground);
        let (srect, sresp, _) = pill_frame(&mut row, p, 14.0 + 4.0 + split_g.size().x, false);
        let scy = srect.center().y;
        paint_icon(&row, icon, Pos2::new(srect.left() + 7.0, scy), 12.0, p.foreground_muted);
        row.painter().galley(
            Pos2::new(srect.left() + 18.0, row_galley_top(row.painter(), scy, &split_g)),
            split_g,
            p.foreground,
        );
        if tooltip(sresp, p, tip, None).clicked() {
            action = Some(BroadcastAction::SplitTargets(preset));
        }
    }

    // Clear button
    let clear_g = row
        .painter()
        .layout_no_wrap("Clear".into(), font, p.foreground_muted);
    let (clrect, clresp, _) = pill_frame(&mut row, p, clear_g.size().x, false);
    row.painter().galley(
        Pos2::new(clrect.left(), row_galley_top(row.painter(), clrect.center().y, &clear_g)),
        clear_g,
        p.foreground_muted,
    );
    if tooltip(clresp, p, "Return to sending to active tab only", None).clicked() {
        action = Some(BroadcastAction::Clear);
    }

    let h = row.min_rect().height();
    if h > 0.0 {
        ui.add_space(h + 6.0);
    }
    action
}

/// Multi-send button & target checklist popover in the composer toolbar. Returns width consumed.
#[allow(clippy::too_many_arguments)]
fn show_broadcast_picker(
    ui: &Ui,
    state: &AppState,
    p: &Palette,
    right_edge: f32,
    cy: f32,
    composer_id: egui::Id,
    broadcast_count: usize,
    action: &mut Option<BroadcastAction>,
) -> f32 {
    let active = state.broadcast.active && broadcast_count > 0;
    let count_text = active.then(|| broadcast_count.to_string());
    let font = ui_font(Weight::Medium, 12.0);
    let count_galley = count_text
        .as_ref()
        .map(|t| ui.painter().layout_no_wrap(t.clone(), font.clone(), p.accent_bright));
    let height = ui_row(CONTROL_HEIGHT).min(DISC);
    let width = match &count_galley {
        Some(g) => (8.0 + 14.0 + 4.0 + g.size().x + 8.0).ceil(),
        None => DISC,
    };
    let rect = Rect::from_min_size(
        Pos2::new(right_edge - width, cy - height * 0.5).round_to_pixels(ui.pixels_per_point()),
        Vec2::new(width, height),
    );
    let btn_id = composer_id.with("broadcast_btn");
    let popup_id = composer_id.with("broadcast_popup");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let resp = ui.interact(rect, btn_id, Sense::click());
    let hot = resp.hovered() || resp.has_focus() || open;

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.accent_tint(0.18));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.accent_bright.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
    } else if hot {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), hover_fill(p));
    }

    let tint = if active {
        p.accent_bright
    } else if hot {
        p.foreground
    } else {
        p.foreground_muted
    };
    if let Some(galley) = count_galley {
        paint_icon(ui, Icon::Users, Pos2::new(rect.left() + 14.0, cy), 14.0, tint);
        ui.painter().galley(
            Pos2::new(rect.left() + 25.0, row_galley_top(ui.painter(), cy, &galley)),
            galley,
            tint,
        );
    } else {
        paint_icon(ui, Icon::Users, rect.center(), 15.0, tint);
    }

    let tip = if active {
        format!("Multi-send to {}, click to choose", plural(broadcast_count, "tab"))
    } else {
        "Send to multiple tabs at once".to_owned()
    };
    let resp = tooltip(resp, p, &tip, Some("Ctrl+Shift+M"));

    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(6.0)
        .align(egui::RectAlign::TOP_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(280.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            menu_caption(ui, p, "Send to");
            let caption_only = ui.min_rect().height();

            let open_tabs = state.visual_workspace_tabs();
            let open_count = open_tabs.len();
            let all_count = plural(open_count, "tab");
            if open_count > 1
                && menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::Users),
                        label: "All tabs of this workspace",
                        detail: &all_count,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
            {
                *action = Some(BroadcastAction::AllOpenTabs);
            }

            if state.is_split() {
                let split_count = state.split_visible_agents().len();
                let split_count = plural(split_count, "pane");
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::Columns2),
                        label: "All panes",
                        detail: &split_count,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::AllSplitPanes);
                }
            }

            for group in &state.tab_groups.groups {
                let count = group
                    .members
                    .iter()
                    .filter(|id| state.agents.contains_key(*id))
                    .count();
                if count == 0 {
                    continue;
                }
                let gname = if group.name.trim().is_empty() {
                    "Tab group"
                } else {
                    group.name.trim()
                };
                let tabs = plural(count, "tab");
                let color = group.color.color(p.dark);
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        swatch: Some([color, color]),
                        label: gname,
                        detail: &tabs,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::Group(group.id.clone()));
                }
            }

            if active {
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::X),
                        label: "Clear multi-send",
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::Clear);
                    ui.close();
                }
            }

            // Build candidate checklist: workspace tabs + split panes + active targets + other open tabs
            let mut candidates: Vec<String> = open_tabs;
            for id in state
                .split_visible_agents()
                .into_iter()
                .chain(state.broadcast.targets.iter().cloned())
                .chain(state.open_tabs.iter().cloned())
            {
                if state.agents.contains_key(&id) && !candidates.contains(&id) {
                    candidates.push(id);
                }
            }

            if !candidates.is_empty() {
                if ui.min_rect().height() > caption_only {
                    menu_separator(ui, p);
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for id in &candidates {
                        let Some(entry) = state.agents.get(id) else {
                            continue;
                        };
                        let checked = state.broadcast.is_targeted(id);
                        let size = Vec2::new(ui.available_width(), menu_row_height());
                        let (r, r_resp) = ui.allocate_exact_size(size, Sense::click());
                        let r_hot = r_resp.has_focus() || pointer_in(ui, r);
                        paint_hover(ui, p, r_resp.id, r, CornerRadius::same(5), r_hot);
                        let rcy = r.center().y;
                        // The box and the name line up with the icons and labels of the rows above.
                        paint_checkbox(ui, p, Pos2::new(r.left() + 15.0, rcy), checked);
                        let tx = r.left() + 30.0;
                        let mut right = r.right() - 8.0;
                        let status = entry.snapshot.agent_status();
                        if status != AgentStatus::Idle {
                            let center = Pos2::new(right - 7.0, rcy);
                            paint_status_indicator(ui.painter(), center, status, p, state.anim_time());
                            right -= 22.0;
                        }
                        if let Some(group) = state.tab_groups.group_of(id) {
                            let center = Pos2::new(right - 7.0, rcy);
                            ui.painter().circle_filled(center, 3.0, group.color.color(p.dark));
                            right -= 22.0;
                        }
                        paint_truncated_text(
                            ui.painter(),
                            tx,
                            rcy,
                            right - tx,
                            entry.snapshot.display_title(),
                            ui_font(Weight::Regular, 13.0),
                            p.foreground,
                        );
                        r_resp.widget_info(|| {
                            let title = entry.snapshot.display_title();
                            egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, title)
                        });
                        if r_resp.clicked() {
                            *action = Some(BroadcastAction::Toggle(id.clone()));
                        }
                    }
                });
            }
        });

    width
}

/// The newest task list of an agent.
pub fn latest_todos<'a>(state: &'a AppState, agent_id: &str) -> Option<&'a [TodoItem]> {
    state.timelines.get(agent_id)?.latest_todos()
}

/// The lines added and removed in the selected workspace.
pub fn changed_lines(state: &AppState) -> (usize, usize) {
    let listed = || {
        // Panel retains files from last-shown workspace.
        let here = state.selected_directory() == Some(state.explorer.current_cwd.as_str());
        let files = if here { state.explorer.diff_files.as_slice() } else { &[] };
        let added = files.iter().map(|f| f.additions as usize).sum();
        (added, files.iter().map(|f| f.deletions as usize).sum())
    };
    state
        .selected_workspace_id
        .as_ref()
        .and_then(|id| state.workspaces.get(id)?.diff_stat)
        .map_or_else(listed, |d| (d.additions, d.deletions))
}

/// The agent's tasks, how much of its work shows, the workspace's changed lines and its pull
/// request. The tasks and the changes are left to the overview card when that is on screen.
fn show_status_pills(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    agent_id: &str,
    in_overview: bool,
) -> Option<PillAction> {
    let mut action = None;
    if let Some(progress) = state
        .agents
        .get(agent_id)
        .and_then(|a| a.snapshot.progress())
        .filter(|progress| !in_overview && (progress.percent < 100 || progress.status.is_some()))
    {
        let label = match progress.status.as_deref() {
            Some(status) => {
                let compact: String = status.chars().take(28).collect();
                if status.chars().count() > 28 {
                    format!("{}% · {}…", progress.percent, compact.trim_end())
                } else {
                    format!("{}% · {compact}", progress.percent)
                }
            }
            None => format!("{}%", progress.percent),
        };
        let tip = match progress.status.as_deref() {
            Some(status) => format!("{status}: {}%", progress.percent),
            None => format!("Progress: {}%", progress.percent),
        };
        let icon = if progress.percent >= 100 {
            Mark::Tinted(Icon::CircleCheck, p.status_success)
        } else {
            Mark::Icon(Icon::Gauge)
        };
        let resp = pill(ui, state, p, &[(icon, label.clone())], false);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, &tip));
        tooltip(resp, p, &tip, None);
    }

    if let Some(items) = latest_todos(state, agent_id).filter(|items| !in_overview && items.iter().any(|item| !item.is_done())) {
        let label = format!("{}/{} tasks", items.iter().filter(|t| t.is_done()).count(), items.len());
        let popup_id = ui.make_persistent_id("composer_tasks");
        let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
        let resp = pill(ui, state, p, &[(Mark::Icon(Icon::ListChecks), label.clone())], open);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
        egui::Popup::menu(&resp)
            .id(popup_id)
            .gap(4.0)
            .align(egui::RectAlign::TOP_START)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(320.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| show_todo_items(ui, p, items, 14.0));
                });
            });
        if !open {
            let now = items.iter().find(|t| t.is_active());
            tooltip(resp, p, now.map_or("Tasks", |t| t.text.as_str()), None);
        }
    }

    if let Some(fg_action) = show_foreground_wait_pill(ui, state, p, agent_id) {
        action = Some(fg_action);
    }

    let background = state.agents.get(agent_id).map_or(0, |a| a.snapshot.background_tasks());
    if background > 0 {
        if let Some(bg_action) = show_background_work(ui, state, p, agent_id, background) {
            action = Some(bg_action);
        }
    }

    if let Some(heartbeat_action) = show_heartbeat_pill(ui, state, p, agent_id) {
        action = Some(heartbeat_action);
    }

    if let Some(current) = state.config.use_better_paseo_agent_steps() {
        let popup_id = ui.make_persistent_id("composer_steps");
        let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
        // In a narrow conversation the name would push the last pill to a line of its own.
        let label = if ui.max_rect().width() < 600.0 { "" } else { current.label() };
        let part = (Mark::Icon(Icon::Summary), label.to_owned());
        let resp = pill(ui, state, p, &[part], open);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, current.label()));
        egui::Popup::menu(&resp)
            .id(popup_id)
            .gap(4.0)
            .align(egui::RectAlign::TOP_START)
            .show(|ui| {
                ui.set_width(140.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for choice in AgentStepsLevel::ALL {
                    let row = MenuRow {
                        label: choice.label(),
                        selected: current == choice,
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked() {
                        action = Some(PillAction::Steps(choice));
                    }
                }
            });
        if !open {
            tooltip(resp, p, &format!("Agent steps: {}", current.description()), None);
        }
    }

    let changed = changed_lines(state);
    if changed != (0, 0) && !in_overview {
        let parts: Vec<_> = [('+', changed.0, p.diff_add_text), ('−', changed.1, p.diff_del_text)]
            .into_iter()
            .filter(|(_, count, _)| *count > 0)
            .map(|(sign, count, color)| {
                let text = format!("{sign}{}", format_compact_count(count));
                ui.painter().layout_no_wrap(text, ui_font(Weight::Medium, 12.0), color)
            })
            .collect();
        let gap = 6.0;
        let width = parts.iter().map(|g| g.size().x + gap).sum::<f32>() - gap;
        let (rect, resp, _) = pill_frame(ui, p, width, false);
        let mut x = rect.left();
        for galley in parts {
            let at = Pos2::new(x, row_galley_top(ui.painter(), rect.center().y, &galley));
            x += galley.size().x + gap;
            ui.painter().galley(at, galley, p.foreground);
        }
        let name = "Changes in this workspace";
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if tooltip(resp, p, name, Some("Ctrl+E")).clicked() {
            action = Some(PillAction::Changes);
        }
    }
    let budgets = state.config.budgets;
    if budgets.enabled()
        && let Some(label) = state.agents.get(agent_id)
            .and_then(|agent| budgets.reached(&agent.snapshot).label())
    {
        let resp = pill(ui, state, p, &[(Mark::Icon(Icon::CircleAlert), label.to_owned())], false);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if tooltip(resp, p, "Open budget settings", None).clicked() {
            action = Some(PillAction::Budgets);
        }
    }
    if state.show_sortie_composer_pill() {
        let open = state.sortie_explorer_open();
        let running = state.sortie_running().filter(|n| *n > 0);
        let text = running.map_or_else(|| "Sortie".to_owned(), |n| format!("Sortie · {n} running"));
        let resp = pill(ui, state, p, &[(Mark::Icon(Icon::Server), text)], open);
        let label = running.map_or_else(
            || "Open Sortie sessions for this workspace".to_owned(),
            |n| format!("Open Sortie sessions for this workspace. {n} running at last refresh."),
        );
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &label));
        if tooltip(resp, p, &label, None).clicked() {
            action = Some(PillAction::Sortie);
        }
    }
    if state.show_cua_composer_pill() {
        let cua_pane = state.cua_split_pane().filter(|_| state.is_split_visible());
        let open = state.cua_explorer_open() || cua_pane.is_some();
        let text = crate::ui::cua::cua_pane_title(state);
        let resp = draggable_pill(ui, state, p, &[(Mark::Icon(Icon::Monitor), text)], open);
        let label = "Computer Use. Drag or right-click it to split the view.";
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
        if resp.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_pressed())
            && let Some(pos) =
                ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
        {
            let content = PaneContent::cua(state.selected_workspace_id.clone());
            tab_drag::begin_content_press(ui.ctx(), state, content, pos, pos - resp.rect.min);
        } else if resp.drag_started_by(egui::PointerButton::Primary)
            && !tab_drag::is_tracking(ui.ctx())
            && let Some(origin) = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .or_else(|| i.pointer.interact_pos())
            })
        {
            let content = PaneContent::cua(state.selected_workspace_id.clone());
            tab_drag::begin_content_press(ui.ctx(), state, content, origin, origin - resp.rect.min);
        }
        context_menu(&resp, |ui| {
            let row = |ui: &mut Ui, icon: Icon, label: &str| {
                menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(icon),
                        label,
                        ..Default::default()
                    },
                )
                .clicked()
            };
            if row(ui, Icon::Columns2, "Split right") {
                action = Some(PillAction::SplitCua(SplitAxis::Horizontal));
            }
            if row(ui, Icon::Rows2, "Split down") {
                action = Some(PillAction::SplitCua(SplitAxis::Vertical));
            }
            if let Some(pane_id) = super::split::replace_rows(ui, state, p, cua_pane) {
                action = Some(PillAction::MoveCuaToPane(pane_id));
            }
            if let Some(pane_id) = cua_pane {
                menu_separator(ui, p);
                if row(ui, Icon::SquareMinus, "Show only this pane") {
                    action = Some(PillAction::ShowOnlyCua);
                }
                if row(ui, Icon::X, "Close pane") {
                    action = Some(PillAction::CloseCuaPane(pane_id));
                }
            }
        });
        if tooltip(resp, p, label, None).clicked() && !tab_drag::is_active(ui.ctx()) {
            action = Some(PillAction::Cua);
        }
    }
    pull_request::show_pill(ui, state, p);
    action
}

fn show_cpu_pill(ui: &mut Ui, state: &AppState, p: &Palette, agent_id: &str) -> Option<PillAction> {
    if let Some(cpu) = state.busy_agents.get(agent_id).filter(|cpu| **cpu >= 100.0)
        && state.sees_processes()
        && state.config.builtin_plugin_uis.use_resources()
    {
        let label = format!("{cpu:.0}% CPU");
        let resp = pill(ui, state, p, &[(Mark::Icon(Icon::Cpu), label)], false);
        if tooltip(resp, p, "Inspect running processes", None).clicked() {
            return Some(PillAction::Resources);
        }
    }
    None
}

/// Compact label for the live foreground-waiting composer pill.
pub(crate) fn foreground_wait_pill_label(wait: &ForegroundWaitInfo) -> String {
    let elapsed = (wait.elapsed_secs > 0).then(|| format_duration_secs(wait.elapsed_secs));
    if wait.is_command {
        match (wait.short_summary.is_empty(), elapsed) {
            (false, Some(dur)) => format!("Waiting on command · {} · {dur}", wait.short_summary),
            (false, None) => format!("Waiting on command · {}", wait.short_summary),
            (true, Some(dur)) => format!("Waiting on command · {dur}"),
            (true, None) => "Waiting on command".to_owned(),
        }
    } else {
        match elapsed {
            Some(dur) => format!("Running {} · {dur}", wait.tool_name),
            None => format!("Running {}", wait.tool_name),
        }
    }
}

/// Descriptive tooltip and accessible button name for the live foreground-waiting pill.
pub(crate) fn foreground_wait_tooltip(wait: &ForegroundWaitInfo) -> String {
    let dur = (wait.elapsed_secs > 0).then(|| format_duration_secs(wait.elapsed_secs));
    let inspect_hint = match wait.target {
        ForegroundWaitTarget::TimelineRow(_) => "Click to inspect or use Stop to cancel.",
        ForegroundWaitTarget::Process { .. } => {
            "Click to inspect processes or use Stop to cancel."
        }
    };
    if wait.is_command {
        let verb = if wait.warning { "Waiting on" } else { "Running" };
        match (dur, wait.full_summary.is_empty()) {
            (Some(d), false) => {
                format!("{verb} foreground command ({d}): {}. {inspect_hint}", wait.full_summary)
            }
            (None, false) => {
                format!("{verb} foreground command: {}. {inspect_hint}", wait.full_summary)
            }
            (Some(d), true) => format!("{verb} foreground command ({d}). {inspect_hint}"),
            (None, true) => format!("{verb} foreground command. {inspect_hint}"),
        }
    } else {
        let verb = if wait.warning { "Waiting on" } else { "Running" };
        match (dur, wait.full_summary.is_empty()) {
            (Some(d), false) => {
                format!("{verb} {} ({d}): {}. {inspect_hint}", wait.tool_name, wait.full_summary)
            }
            (None, false) => {
                format!("{verb} {}: {}. {inspect_hint}", wait.tool_name, wait.full_summary)
            }
            (Some(d), true) => format!("{verb} {} ({d}). {inspect_hint}", wait.tool_name),
            (None, true) => format!("{verb} {}. {inspect_hint}", wait.tool_name),
        }
    }
}

/// Composer pill showing the active foreground command or tool call that a running agent is
/// waiting on, with a 1-second timer and warning tint when waiting without new output.
fn show_foreground_wait_pill(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    agent_id: &str,
) -> Option<PillAction> {
    let wait = state.foreground_wait_for(agent_id, state.frame_now_secs)?;
    crate::pane::changes_in(1);

    const PAD: f32 = 10.0;
    const ICON_W: f32 = 14.0;
    const ICON_GAP: f32 = 6.0;
    const MAX_PILL_W: f32 = 420.0;

    let label = foreground_wait_pill_label(&wait);
    let tip = foreground_wait_tooltip(&wait);
    let font = ui_font(Weight::Medium, 12.0);
    let max_pill_w = ui.available_width().clamp(120.0, MAX_PILL_W);
    let max_text_w = (max_pill_w - 2.0 * PAD - ICON_W - ICON_GAP).max(40.0);

    // Measure and, if narrow, shrink only the middle command summary so the elapsed suffix stays
    // visible.
    let mut display_label = label;
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
    };
    let mut measured = measure(&display_label);
    if measured.size().x > max_text_w && wait.is_command && !wait.short_summary.is_empty() {
        let elapsed = (wait.elapsed_secs > 0).then(|| format_duration_secs(wait.elapsed_secs));
        let mut chars: Vec<char> = wait.short_summary.chars().collect();
        while !chars.is_empty() && measured.size().x > max_text_w {
            chars.pop();
            let trimmed: String = chars.iter().collect::<String>().trim_end().to_owned();
            display_label = match (trimmed.is_empty(), &elapsed) {
                (false, Some(dur)) => format!("Waiting on command · {trimmed}… · {dur}"),
                (false, None) => format!("Waiting on command · {trimmed}…"),
                (true, Some(dur)) => format!("Waiting on command · {dur}"),
                (true, None) => "Waiting on command".to_owned(),
            };
            measured = measure(&display_label);
        }
    }

    let width = (2.0 * PAD + ICON_W + ICON_GAP + measured.size().x.min(max_text_w)).ceil();
    let size = Vec2::new(width, ui_row(CONTROL_HEIGHT));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = resp.hovered() || resp.has_focus();
    let hover_alpha = motion::hover(resp.id, hot);

    let base_fill = if wait.warning {
        p.surface1.blend(Tone::Warning.badge_fill(p))
    } else {
        p.surface1
    };
    let fill = base_fill.blend(hover_fill(p).gamma_multiply(hover_alpha));
    let radius = CornerRadius::same((rect.height() * 0.5) as u8);
    let border = if resp.has_focus() {
        Stroke::new(1.5, p.border_focus)
    } else if wait.warning {
        Stroke::new(
            1.0,
            Tone::Warning
                .fill(p)
                .gamma_multiply(if hot { 0.85 } else { 0.65 }),
        )
    } else if !p.win2k {
        Stroke::new(
            1.0,
            p.dot_running.gamma_multiply(if hot { 0.85 } else { 0.55 }),
        )
    } else {
        Stroke::new(1.0, p.border_accent)
    };
    ui.painter()
        .rect(rect, radius, fill, border, StrokeKind::Inside);

    let cy = rect.center().y;
    let icon_at = Pos2::new(rect.left() + PAD + ICON_W * 0.5, cy);
    if wait.is_command {
        let tint = if wait.warning {
            Tone::Warning.color(p)
        } else {
            p.dot_running
        };
        paint_icon(ui, Icon::SquareTerminal, icon_at, 14.0, tint);
    } else if wait.warning {
        paint_icon(ui, Icon::TriangleAlert, icon_at, 14.0, Tone::Warning.color(p));
    } else if motion::is_on() {
        paint_spinner(ui.painter(), icon_at, 5.0, p.dot_running, state.anim_time());
    } else {
        paint_icon(ui, Icon::Clock, icon_at, 14.0, p.dot_running);
    }

    let text_color = if wait.warning {
        Tone::Warning.color(p)
    } else if hot {
        p.foreground
    } else {
        p.foreground_muted
    };
    let text_x = rect.left() + PAD + ICON_W + ICON_GAP;
    let galley = ui
        .painter()
        .layout_no_wrap(display_label, font, text_color);
    let text_pos = Pos2::new(text_x, row_galley_top(ui.painter(), cy, &galley));
    ui.painter().galley(text_pos, galley, text_color);

    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    if tooltip(resp, p, &tip, None).clicked() {
        return Some(match wait.target {
            ForegroundWaitTarget::TimelineRow(row_id) => PillAction::JumpToForegroundTool(row_id),
            ForegroundWaitTarget::Process { .. } => PillAction::OpenForegroundProcesses,
        });
    }
    None
}

/// How many commands and watches the agent left running, with a list of them in daemons that have it.
fn show_background_work(ui: &mut Ui, state: &AppState, p: &Palette, agent_id: &str, count: usize) -> Option<PillAction> {
    let mut action = None;
    let label = format!("{} running", plural(count, "background task"));
    let popup_id = ui.make_persistent_id("composer_background");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let mark = Mark::Tinted(Icon::SquareTerminal, p.dot_running);
    let resp = pill(ui, state, p, &[(mark, label.clone())], open);
    if !p.win2k {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same((resp.rect.height() * 0.5) as u8),
            Stroke::new(1.0, p.dot_running.gamma_multiply(0.65)),
            StrokeKind::Inside,
        );
    }
    let features = state.features();
    if !features.agent_background_work {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
        tooltip(resp, p, "Still running in the background", None);
        return None;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
    if resp.clicked() && !open {
        action = Some(PillAction::ListBackgroundWork);
    }
    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(4.0)
        .align(egui::RectAlign::TOP_START)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(400.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let Some(items) = state.background_work.get(agent_id) else {
                menu_message(ui, p, "Loading");
                return;
            };
            if items.is_empty() {
                menu_message(ui, p, "Nothing runs in the background");
            }
            // The popup keeps the height of its first message otherwise.
            let height = (items.len() as f32 * ui_row(WORK_ROW_HEIGHT)).min(320.0);
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                for item in items {
                    let can_stop = features.agent_background_work_stop && item.is_stoppable();
                    let stopping = state.stopping_work.contains(&item.id);
                    if show_background_item(ui, state, p, item, can_stop, stopping) {
                        action = Some(PillAction::StopBackgroundWork(item.clone()));
                    }
                }
            });
        });
    if !open {
        tooltip(resp, p, "Still running in the background", None);
    }
    action
}

const WORK_ROW_HEIGHT: f32 = 46.0;

/// One running command or watch. Returns whether its stop button was clicked.
fn show_background_item(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    item: &BackgroundWorkItem,
    can_stop: bool,
    stopping: bool,
) -> bool {
    let command = item.command.as_deref().map(|text| single_line_summary(text, SUMMARY_LENGTH));
    let description = item.description.as_deref().map(str::trim).filter(|text| !text.is_empty());
    let kind = if item.kind == "monitor" { "Watch" } else { "Command" };
    let title = description.or(command.as_deref()).unwrap_or(kind);
    let started = item.started_at.parse::<jiff::Timestamp>().ok();
    let age = started.map(|at| relative_time(at.as_second(), state.frame_now_secs)).unwrap_or_default();

    let size = Vec2::new(ui.available_width(), ui_row(WORK_ROW_HEIGHT));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let left = rect.left() + 8.0;
    let icon = if item.kind == "monitor" { Icon::Eye } else { Icon::SquareTerminal };
    let (upper, lower) = (rect.center().y - ui_row(9.0), rect.center().y + ui_row(9.0));
    paint_icon(ui, icon, Pos2::new(left + 8.0, upper), 16.0, p.foreground_muted);
    let left = left + 24.0;
    let right = rect.right() - 8.0 - if can_stop { 28.0 } else { 0.0 };
    let (font, small) = (ui_font(Weight::Regular, 13.0), ui_font(Weight::Regular, 12.0));
    let mut cut = paint_truncated_text(ui.painter(), left, upper, right - left, title, font, p.foreground) > right - left - 12.0;
    let mut below = left;
    if !age.is_empty() {
        below += paint_truncated_text(ui.painter(), left, lower, right - left, &age, small, p.foreground_muted) + 8.0;
    }
    if description.is_some() && let Some(command) = &command {
        let shown = paint_truncated_text(ui.painter(), below, lower, right - below, command, ui_mono(12.0), p.foreground_muted);
        cut |= shown > right - below - 12.0;
    }
    if let Some(command) = item.command.as_ref().filter(|_| cut) {
        text_tooltip(resp, p, command, ui_mono(12.0));
    }
    let at = Pos2::new(rect.right() - 20.0, rect.center().y);
    if stopping {
        paint_spinner(ui.painter(), at, 6.0, p.foreground_muted, ui.input(|i| i.time));
        ui.ctx().request_repaint();
        return false;
    }
    let id = ui.scope_id().with(("stop_background", &item.id));
    can_stop && IconButton::new(Icon::CircleStop, "Stop").small().danger().show_at(ui, p, at, id).clicked()
}

const HEARTBEAT_ROW_HEIGHT: f32 = 48.0;

/// Live (active or paused) heartbeats targeting `agent_id`, sorted with the earliest upcoming
/// active run first, then by creation time and id.
fn agent_heartbeats<'a>(
    state: &'a AppState,
    agent_id: &str,
) -> Vec<(&'a ScheduleSummary, ScheduleDerivedState)> {
    let mut matched: Vec<(&ScheduleSummary, ScheduleDerivedState)> = state
        .schedules
        .items
        .iter()
        .filter_map(|schedule| {
            let matches_agent =
                matches!(&schedule.target, ScheduleTarget::Agent { agent_id: id } if id == agent_id);
            if !matches_agent {
                return None;
            }
            let derived = state.schedule_derived_state(schedule);
            derived.is_runnable().then_some((schedule, derived))
        })
        .collect();
    if matched.len() > 1 {
        matched.sort_by_cached_key(|&(schedule, derived)| {
            let next_run = if derived == ScheduleDerivedState::Active {
                heartbeat_next_run_secs(schedule).unwrap_or(i64::MAX)
            } else {
                i64::MAX
            };
            (next_run, schedule.created_at.as_str(), schedule.id.as_str())
        });
    }
    matched
}

fn heartbeat_next_run_secs(schedule: &ScheduleSummary) -> Option<i64> {
    schedule
        .next_run_at
        .as_deref()?
        .parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_second)
}

/// Formats a heartbeat's next run time in `zone`: `"10:10 AM"` today, `"Wed 10:10 AM"` within
/// the week, and `"Jan 15, 10:10 AM"` after that.
fn format_heartbeat_run_time_in(
    ts: jiff::Timestamp,
    now_secs: i64,
    zone: &jiff::tz::TimeZone,
) -> String {
    let at = ts.to_zoned_datetime(zone.clone());
    let hour24 = at.hour();
    let (hour12, period) = match hour24 {
        0 => (12, "AM"),
        1..=11 => (hour24, "AM"),
        12 => (12, "PM"),
        _ => (hour24 - 12, "PM"),
    };
    let time = format!("{hour12}:{:02} {period}", at.minute());
    let now_ts = jiff::Timestamp::from_second(now_secs).unwrap_or(ts);
    let now_date = now_ts.to_zoned_datetime(zone.clone()).date();
    let days_ahead = now_date
        .until(at.date())
        .map(|span| span.get_days())
        .unwrap_or(0);
    if days_ahead <= 0 {
        time
    } else if days_ahead < 7 {
        format!("{} {time}", at.strftime("%a"))
    } else {
        format!("{}, {time}", at.strftime("%b %-d"))
    }
}

fn heartbeat_when_label(
    derived: ScheduleDerivedState,
    next_run_at: Option<&str>,
    now_secs: i64,
    hide_past: bool,
    zone: &jiff::tz::TimeZone,
) -> Option<String> {
    if derived == ScheduleDerivedState::Paused {
        return Some("Paused".to_owned());
    }
    let ts = next_run_at?.parse::<jiff::Timestamp>().ok()?;
    if hide_past && ts.as_second() <= now_secs {
        return None;
    }
    Some(format!("next {}", format_heartbeat_run_time_in(ts, now_secs, zone)))
}

/// Summary label for the composer heartbeat pill (e.g. `"1 heartbeat · next 10:10 AM"`).
fn heartbeat_pill_label(
    heartbeats: &[(&ScheduleSummary, ScheduleDerivedState)],
    now_secs: i64,
    hide_past: bool,
    zone: &jiff::tz::TimeZone,
) -> String {
    let counted = plural(heartbeats.len(), "heartbeat");
    let all_paused = heartbeats
        .iter()
        .all(|(_, derived)| *derived == ScheduleDerivedState::Paused);
    if all_paused {
        return format!("{counted} · Paused");
    }
    let soonest = heartbeats.iter().find_map(|(schedule, derived)| {
        if *derived != ScheduleDerivedState::Active {
            return None;
        }
        let ts = schedule.next_run_at.as_deref()?.parse::<jiff::Timestamp>().ok()?;
        if hide_past && ts.as_second() <= now_secs {
            return None;
        }
        Some(ts)
    });
    match soonest {
        Some(ts) => format!("{counted} · next {}", format_heartbeat_run_time_in(ts, now_secs, zone)),
        None => counted,
    }
}

/// Seconds until the heartbeat pill's text or visibility can change on its own (next run rollover,
/// heartbeat expiry, or local midnight changing a future-day label).
fn heartbeat_next_change_secs(
    heartbeats: &[(&ScheduleSummary, ScheduleDerivedState)],
    now_secs: i64,
    zone: &jiff::tz::TimeZone,
) -> Option<i64> {
    let mut soonest: Option<i64> = None;
    let mut consider = |delta: i64| {
        if delta > 0 {
            soonest = Some(soonest.map_or(delta, |cur| cur.min(delta)));
        }
    };
    let mut shows_future_day = false;
    let now_date = jiff::Timestamp::from_second(now_secs)
        .ok()
        .map(|ts| ts.to_zoned_datetime(zone.clone()).date());

    for &(schedule, derived) in heartbeats {
        if let Some(exp) = schedule
            .expires_at
            .as_deref()
            .and_then(|iso| iso.parse::<jiff::Timestamp>().ok())
        {
            consider(exp.as_second() - now_secs + 1);
        }
        if derived == ScheduleDerivedState::Active
            && let Some(next) = schedule
                .next_run_at
                .as_deref()
                .and_then(|iso| iso.parse::<jiff::Timestamp>().ok())
        {
            let diff = next.as_second() - now_secs;
            if diff > 0 {
                consider(diff + 1);
                if let Some(today) = now_date
                    && next.to_zoned_datetime(zone.clone()).date() > today
                {
                    shows_future_day = true;
                }
            }
        }
    }
    if shows_future_day
        && let Some(today) = now_date
        && let Ok(tomorrow) = today.tomorrow()
        && let Ok(midnight) = tomorrow.to_zoned_datetime(zone.clone())
    {
        consider(midnight.timestamp().as_second() - now_secs + 1);
    }
    soonest
}

/// Composer pill showing the selected agent's active/paused heartbeats and a popup to manage them.
fn show_heartbeat_pill(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    agent_id: &str,
) -> Option<PillAction> {
    let heartbeats = agent_heartbeats(state, agent_id);
    if heartbeats.is_empty() {
        return None;
    }

    let now_secs = state.frame_now_secs;
    let connected = matches!(state.connection, ConnectionState::Connected(_));
    let hide_past = !connected;
    let zone = jiff::tz::TimeZone::system();

    if let Some(delay) = heartbeat_next_change_secs(&heartbeats, now_secs, &zone) {
        crate::pane::changes_in(delay);
    }

    let mut action = None;
    let has_passed_run = heartbeats.iter().any(|(schedule, derived)| {
        *derived == ScheduleDerivedState::Active
            && heartbeat_next_run_secs(schedule).is_some_and(|at| at <= now_secs)
    });
    if has_passed_run && connected && !state.schedules.loading {
        if state
            .schedules
            .last_fetched
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(5))
        {
            action = Some(PillAction::RefreshSchedules);
        } else if state.schedules.last_fetched.is_some() {
            crate::pane::changes_in(5);
        }
    }

    let label = heartbeat_pill_label(&heartbeats, now_secs, hide_past, &zone);
    let popup_id = ui.make_persistent_id(("composer_heartbeats", agent_id));
    let confirm_id = popup_id.with("confirm_delete");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if !open {
        ui.ctx().data_mut(|d| d.remove_temp::<String>(confirm_id));
    }

    let resp = pill(ui, state, p, &[(Mark::Icon(Icon::Activity), label.clone())], open);
    if resp.has_focus() && !p.win2k {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same((resp.rect.height() * 0.5) as u8),
            Stroke::new(1.0, p.border_focus),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));

    if resp.clicked()
        && !open
        && connected
        && !state.schedules.loading
        && state
            .schedules
            .last_fetched
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(5))
    {
        action = Some(PillAction::RefreshSchedules);
    }

    let mut confirming = ui.ctx().data(|d| d.get_temp::<String>(confirm_id));
    let confirming_before = confirming.clone();

    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(4.0)
        .align(egui::RectAlign::TOP_START)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(380.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            menu_caption(ui, p, "Heartbeats");

            let height = (heartbeats.len() as f32 * ui_row(HEARTBEAT_ROW_HEIGHT)).min(300.0);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    for &(schedule, derived) in &heartbeats {
                        let row_act = ui
                            .push_id(&schedule.id, |ui| {
                                show_heartbeat_row(
                                    ui,
                                    state,
                                    p,
                                    schedule,
                                    derived,
                                    connected,
                                    hide_past,
                                    &zone,
                                    &mut confirming,
                                )
                            })
                            .inner;
                        if let Some(row_act) = row_act {
                            action = Some(row_act);
                        }
                    }
                });

            if state.config.builtin_plugin_uis.use_schedules() {
                menu_separator(ui, p);
                let open_row = MenuRow {
                    icon: Some(Icon::Clock),
                    label: "Open Schedules",
                    ..Default::default()
                };
                if menu_row(ui, p, open_row).clicked() {
                    confirming = None;
                    action = Some(PillAction::OpenSchedules(agent_id.to_owned()));
                    ui.close();
                }
            }
        });

    if confirming != confirming_before {
        ui.ctx().data_mut(|d| match confirming {
            Some(id) => {
                let _ = d.insert_temp(confirm_id, id);
            }
            None => {
                let _ = d.remove_temp::<String>(confirm_id);
            }
        });
    }

    if !open {
        let tip = if heartbeats.len() == 1 {
            let (first, _) = heartbeats[0];
            format!("{} · {}", first.display_title(), schedules::format_cadence(&first.cadence))
        } else {
            "Heartbeats".to_owned()
        };
        tooltip(resp, p, &tip, None);
    }
    action
}

/// One heartbeat entry inside the composer heartbeat popover.
#[allow(clippy::too_many_arguments)]
fn show_heartbeat_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    schedule: &ScheduleSummary,
    derived: ScheduleDerivedState,
    connected: bool,
    hide_past: bool,
    zone: &jiff::tz::TimeZone,
    confirming_delete: &mut Option<String>,
) -> Option<PillAction> {
    let id = &schedule.id;
    let is_pending = state.schedules.pending_actions.contains(id);
    let is_confirming = confirming_delete.as_deref() == Some(id.as_str());
    let paused = derived == ScheduleDerivedState::Paused;

    let size = Vec2::new(ui.available_width(), ui_row(HEARTBEAT_ROW_HEIGHT));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());

    let controls_width = if is_confirming {
        ui_row(140.0)
    } else if is_pending {
        ui_row(34.0)
    } else {
        ui_row(86.0)
    };
    let left = rect.left() + 10.0;
    let text_right = (rect.right() - controls_width - 8.0).max(left);
    let upper = rect.center().y - ui_row(9.0);
    let lower = rect.center().y + ui_row(9.0);

    let title = schedule.display_title();
    let cadence = schedules::format_cadence(&schedule.cadence);
    let when = heartbeat_when_label(
        derived,
        schedule.next_run_at.as_deref(),
        state.frame_now_secs,
        hide_past,
        zone,
    );
    let facts = match when {
        Some(when) => format!("{cadence} · {when}"),
        None => cadence,
    };

    let avail_w = text_right - left;
    let title_w = paint_truncated_text(
        ui.painter(),
        left,
        upper,
        avail_w,
        &title,
        ui_font(Weight::Medium, 13.0),
        p.foreground,
    );
    let facts_w = paint_truncated_text(
        ui.painter(),
        left,
        lower,
        avail_w,
        &facts,
        ui_font(Weight::Regular, 12.0),
        p.foreground_muted,
    );
    if title_w > avail_w - 4.0 || facts_w > avail_w - 4.0 {
        tooltip(resp, p, &format!("{title}\n{facts}"), None);
    }

    let controls_rect = Rect::from_min_max(
        Pos2::new(text_right + 4.0, rect.top()),
        Pos2::new(rect.right() - 8.0, rect.bottom()),
    );
    let mut controls = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(controls_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    controls.spacing_mut().item_spacing.x = 2.0;

    if is_pending {
        let (spin_rect, _) = controls.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        paint_spinner(
            controls.painter(),
            spin_rect.center(),
            5.5,
            p.foreground_muted,
            state.anim_time(),
        );
        controls.ctx().request_repaint();
        return None;
    }

    if is_confirming {
        let answer = confirm_removal(&mut controls, p, "Delete")?;
        *confirming_delete = None;
        return answer.then(|| PillAction::DeleteHeartbeat(id.clone()));
    }

    let mut action = None;
    controls.add_enabled_ui(connected, |ui| {
        let delete_btn = IconButton::new(Icon::Trash, "Delete").small().danger();
        if delete_btn.show(ui, p).clicked() {
            *confirming_delete = Some(id.clone());
        }
        let (toggle_icon, toggle_label) = if paused {
            (Icon::Play, "Resume")
        } else {
            (Icon::Pause, "Pause")
        };
        if IconButton::new(toggle_icon, toggle_label).small().show(ui, p).clicked() {
            *confirming_delete = None;
            action = Some(if paused {
                PillAction::ResumeHeartbeat(id.clone())
            } else {
                PillAction::PauseHeartbeat(id.clone())
            });
        }
        if IconButton::new(Icon::Zap, "Run now").small().show(ui, p).clicked() {
            *confirming_delete = None;
            action = Some(PillAction::RunHeartbeatNow(id.clone()));
        }
    });
    action
}

enum AccountPick {
    Switch(Option<String>, bool),
    Manage,
    Redeem(String),
    Fork(&'static str),
}

/// Selected agent metadata needed by the toolbar.
struct AgentSettings<'a> {
    provider: &'a str,
    live_provider: &'a str,
    providers: &'a [ProviderSnapshotEntry],
    can_switch: bool,
    staged: bool,
    entry: Option<&'a ProviderSnapshotEntry>,
    model: Option<&'a str>,
    thinking: Option<&'a str>,
    modes: &'a [AgentMode],
    mode: Option<&'a str>,
    option_controls: &'a [AgentOptionControl],
    option_values: &'a serde_json::Map<String, serde_json::Value>,
    accounts: &'a [&'a SubscriptionAccount],
    account: Option<&'a str>,
    subscriptions: &'a crate::plugins::SubscriptionsStateView,
    route: Option<&'a crate::plugins::AgentRoute>,
    refreshing_usage: bool,
    session_metrics: &'a [crate::protocol::AgentMetric],
    follows_default: bool,
    daybreak: Option<DaybreakState<'a>>,
    aot_selects: &'a [(String, String, crate::plugin_aot::PluginUiNode)],
}

/// Provider switch menu with cloud providers listed below normal ones.
fn composer_provider_menu(ui: &mut Ui, p: &Palette, agent: &AgentSettings<'_>) -> Option<String> {
    let mut picked = None;
    let count = crate::ui::new_workspace::show_cloud_separated(
        ui,
        p,
        agent.providers.iter().filter(|entry| entry.enabled != Some(false)),
        |entry| is_cloud_provider(&entry.provider),
        |ui, entry| {
            let usable = entry.error.is_none();
            let label = provider_name(agent.providers, &entry.provider);
            let detail = if !usable {
                "Unavailable"
            } else if agent.staged && entry.provider == agent.live_provider {
                "current"
            } else {
                ""
            };
            let brand = BrandIcon::for_provider(&entry.provider);
            let row = MenuRow {
                icon: brand.is_none().then(|| Icon::for_provider(&entry.provider)),
                brand,
                label: &label,
                detail,
                selected: agent.provider == entry.provider,
                ..Default::default()
            };
            let clicked = ui
                .add_enabled_ui(usable || entry.provider == agent.live_provider, |ui| {
                    menu_row(ui, p, row).clicked()
                })
                .inner;
            if clicked && agent.provider != entry.provider {
                picked = Some(entry.provider.clone());
            }
        },
    );
    if count == 0 {
        menu_message(ui, p, "No enabled providers");
    }
    picked
}

enum StagedSwitchAction {
    SwitchNow,
    Cancel,
}

/// Draws a dismissible pill above the composer when a provider switch is staged.
fn show_staged_switch_pill(
    ui: &mut Ui,
    p: &Palette,
    provider_id: &str,
    provider_label: &str,
    queued: bool,
    can_switch_now: bool,
) -> Option<StagedSwitchAction> {
    let mut action = None;
    let text = if queued {
        format!("Switch to {provider_label} after turn")
    } else {
        format!("Switch to {provider_label} on send")
    };
    let font = ui_font(Weight::Medium, 12.0);
    let galley = ui.painter().layout_no_wrap(text, font.clone(), p.accent_text());
    let width = 14.0 + 6.0 + galley.size().x + 6.0 + 12.0;
    let (rect, resp, _) = pill_frame(ui, p, width, true);
    let cy = rect.center().y;
    paint_icon(ui, Icon::for_provider(provider_id), Pos2::new(rect.left() + 7.0, cy), 14.0, p.accent_text());
    let at = Pos2::new(rect.left() + 20.0, row_galley_top(ui.painter(), cy, &galley));
    ui.painter().galley(at, galley, p.accent_text());
    paint_icon(ui, Icon::X, Pos2::new(rect.right() - 6.0, cy), 12.0, p.foreground_muted);
    let tip = "Cancel the switch";
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if tooltip(resp, p, tip, None).clicked() {
        action = Some(StagedSwitchAction::Cancel);
    }
    if can_switch_now {
        let galley = ui.painter().layout_no_wrap("Switch now".into(), font, p.accent_text());
        let width = 12.0 + 5.0 + galley.size().x;
        let (rect, resp, _) = pill_frame(ui, p, width, true);
        let cy = rect.center().y;
        paint_icon(ui, Icon::ArrowRight, Pos2::new(rect.left() + 6.0, cy), 12.0, p.accent_text());
        let at = Pos2::new(rect.left() + 17.0, row_galley_top(ui.painter(), cy, &galley));
        ui.painter().galley(at, galley, p.accent_text());
        let tip = format!("Migrate this session to {provider_label} now");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
        if tooltip(resp, p, &tip, None).clicked() {
            action = Some(StagedSwitchAction::SwitchNow);
        }
    }
    action
}

/// Draws the provider, model, thinking, mode and account selects. When they do not fit, later pills
/// lose their text in order, and the first pill's text is cut last.
#[allow(clippy::too_many_arguments)]
fn show_agent_settings(
    ui: &mut Ui,
    p: &Palette,
    agent: &AgentSettings<'_>,
    new_provider: &mut Option<String>,
    new_model: &mut Option<Option<String>>,
    new_thinking: &mut Option<Option<String>>,
    new_mode: &mut Option<String>,
    new_option: &mut Option<(String, String, serde_json::Value)>,
    new_account: &mut Option<AccountPick>,
    toggle_daybreak: &mut Option<bool>,
    refresh_usage: &mut bool,
    aot_event: &mut Option<(String, crate::plugin_aot::PluginUiEvent)>,
) {
    let models = agent.entry.and_then(|e| e.models.as_deref()).unwrap_or(&[]);
    let model = match agent.model {
        Some(id) => models.iter().find(|m| m.id == id),
        None => models.iter().find(|m| m.is_default == Some(true)),
    };
    let model_text = match (model, agent.model) {
        (None, None) if agent.staged => "Provider default".into(),
        (Some(m), _) => m.name().into(),
        (_, Some(id)) => unlisted_model_name(id),
        _ => std::borrow::Cow::Borrowed("Default model"),
    };
    let model_brand = model
        .and_then(|m| BrandIcon::for_model(&m.id, m.name(), agent.provider))
        .or_else(|| {
            agent
                .model
                .and_then(|id| BrandIcon::for_model(id, &model_text, agent.provider))
        })
        .or_else(|| BrandIcon::for_provider(agent.provider))
        // The provider has its own pill then, so the same mark twice says nothing.
        .filter(|brand| !agent.can_switch || Some(*brand) != BrandIcon::for_provider(agent.provider));
    let provider_name_label = provider_entry_name(
        agent.provider,
        agent.entry.and_then(|e| e.label.as_deref()),
    );
    let mut pills = Vec::new();
    let provider_at = agent.can_switch.then(|| {
        pills.push(Pill {
            icon: Icon::for_provider(agent.provider),
            brand: BrandIcon::for_provider(agent.provider),
            text: provider_name_label.clone(),
            tooltip: if agent.staged {
                format!("Switching to {provider_name_label} on next message")
            } else {
                format!("Provider: {provider_name_label}")
            },
            tint: agent.staged.then_some(p.accent_bright),
            gauge: None,
        });
        pills.len() - 1
    });
    let model_at = {
        pills.push(Pill {
            icon: if agent.can_switch {
                Icon::Sparkles
            } else {
                Icon::for_provider(agent.provider)
            },
            brand: model_brand,
            tooltip: if agent.staged && agent.model.is_none() && model.is_some() {
                format!("Model: {model_text} · Provider default")
            } else {
                format!("Model: {model_text} · {provider_name_label}")
            },
            text: model_text,
            tint: None,
            gauge: None,
        });
        pills.len() - 1
    };

    let thinking = model
        .and_then(|m| m.thinking_options.as_deref())
        .unwrap_or(&[]);
    let thinking_at = (!thinking.is_empty()).then(|| {
        let text = match agent.thinking {
            Some(id) => match thinking.iter().find(|o| o.id == id) {
                Some(option) => std::borrow::Cow::Borrowed(option.label.as_str()),
                None => std::borrow::Cow::Owned(thinking_label(id)),
            },
            None => std::borrow::Cow::Borrowed("Default"),
        };
        pills.push(Pill {
            icon: Icon::Brain,
            brand: None,
            tooltip: format!("Thinking: {text}"),
            text,
            tint: None,
            gauge: None,
        });
        pills.len() - 1
    });
    let mode_at = (!agent.modes.is_empty()).then(|| {
        let text = agent
            .mode
            .and_then(|id| agent.modes.iter().find(|m| m.id == id))
            .map(|m| m.label.as_str())
            .or(agent.mode)
            .unwrap_or("Default");
        pills.push(Pill {
            icon: super::widgets::permission_mode_icon(agent.mode.unwrap_or_default()),
            brand: None,
            text: std::borrow::Cow::Borrowed(text),
            tooltip: format!("Mode: {text}"),
            tint: None,
            gauge: None,
        });
        pills.len() - 1
    });
    let resolved_model_id = model.map(|m| m.id.as_str()).or(agent.model).unwrap_or("");
    let option_entries: Vec<(usize, &AgentOptionControl)> = agent
        .option_controls
        .iter()
        .filter_map(|control| {
            let pill = option_control_pill(
                p,
                agent.provider,
                resolved_model_id,
                control,
                agent.option_values,
            )?;
            pills.push(pill);
            Some((pills.len() - 1, control))
        })
        .collect();
    let account = match agent.account {
        Some(id) => agent.accounts.iter().find(|a| a.id == id),
        None => agent.accounts.iter().find(|a| a.is_default),
    };
    let active_api = account.filter(|a| a.is_api() && agent.account == Some(a.id.as_str()));
    let active_sub = account.copied().filter(|a| !a.is_api());
    let used = active_sub.and_then(current_usage);
    let account_at = (!agent.accounts.is_empty()).then(|| {
        let base = account.map_or("Account", |a| a.label.as_str());
        let running = agent
            .route
            .and_then(|r| r.pending_account_id.as_deref())
            .and_then(|id| agent.accounts.iter().find(|a| a.id == id));
        let text = match used {
            _ if running.is_some() => std::borrow::Cow::Owned(format!("{} → {base}", running.unwrap().label)),
            Some(pct) => std::borrow::Cow::Owned(format!("{base} · {pct:.0}%")),
            None => std::borrow::Cow::Borrowed(base),
        };
        pills.push(Pill {
            icon: if account.is_some_and(|a| a.is_api()) { Icon::KeyRound } else { Icon::CircleUserRound },
            brand: None,
            text,
            tooltip: match account {
                Some(acc) => {
                    let detail = chat_account_detail(agent, acc);
                    format!("Account: {base} · {detail}")
                }
                None => format!("Account: {base}"),
            },
            tint: used.and_then(usage_tone).map(|tone| tone.color(p)),
            gauge: active_sub.and_then(|account| account_gauge(p, account)),
        });
        pills.len() - 1
    });
    let aot_select_entries: Vec<(usize, &str, &str, crate::plugin_aot::ComposerSelect<'_>)> =
        agent
            .aot_selects
            .iter()
            .filter_map(|(pid, item_id, tree)| {
                let sel = tree.as_select()?;
                let icon = sel.icon.unwrap_or(Icon::CircleUserRound);
                let label_text = if sel.shown.is_empty() {
                    sel.label
                } else {
                    sel.shown
                };
                let pct = parse_trailing_percent(label_text);
                let tint = if icon == Icon::CircleAlert {
                    Some(p.status_warning)
                } else {
                    pct.and_then(usage_tone).map(|tone| tone.color(p))
                };
                let gauge = (icon != Icon::CircleAlert)
                    .then(|| pct.map(|used| quota_gauge(p, used)))
                    .flatten();
                pills.push(Pill {
                    icon,
                    brand: None,
                    text: std::borrow::Cow::Borrowed(label_text),
                    tooltip: aot_select_tooltip(&sel),
                    tint,
                    gauge,
                });
                Some((pills.len() - 1, pid.as_str(), item_id.as_str(), sel))
            })
            .collect();
    let eligible_daybreak = agent.daybreak.filter(|db| db.eligible());
    let daybreak_at = eligible_daybreak.map(|db| {
        let label = daybreak_status(Some(db));
        let colors = daybreak_colors(p, db);
        pills.push(Pill {
            icon: Icon::Sunrise,
            brand: None,
            text: std::borrow::Cow::Borrowed(label),
            tooltip: daybreak_tooltip(db),
            tint: Some(colors.text),
            gauge: None,
        });
        pills.len() - 1
    });
    let widths = fit_account_pills(ui, &mut pills, account_at.filter(|_| used.is_some()));
    let style = |i: usize| SelectStyle {
        icon: Some(pills[i].icon),
        brand: pills[i].brand,
        gauge: pills[i].gauge,
        tooltip: &pills[i].tooltip,
        max_text_width: widths[i],
        menu_width: 220.0,
        tint: pills[i].tint,
        ..Default::default()
    };
    let text = |i: usize| if widths[i] > 0.0 { pills[i].text.as_ref() } else { "" };

    if let Some(i) = provider_at {
        let mut provider_style = style(i);
        provider_style.menu_width = 220.0;
        select(ui, p, "composer_provider", text(i), provider_style, |ui| {
            if let Some(picked) = composer_provider_menu(ui, p, agent) {
                *new_provider = Some(picked);
            }
        });
    }
    let may_open_menu = ui.input(|i| {
        i.pointer.any_released()
            || i.key_pressed(Key::Enter)
            || i.key_pressed(Key::Space)
    });
    let mut model_style = style(model_at);
    let model_popup_id = ui.make_persistent_id("composer_model");
    if egui::Popup::is_id_open(ui.ctx(), model_popup_id) || may_open_menu {
        model_style.menu_width = model_menu_width(ui, agent.provider, models, agent.staged);
    }
    select(ui, p, "composer_model", text(model_at), model_style, |ui| {
        let below = if active_sub.is_some() { model_usage_row_height() } else { 0.0 };
        *new_model = model_menu(ui, p, agent.provider, models, agent.model, agent.staged, below);
        if let Some(active) = active_sub {
            *refresh_usage |=
                show_model_usage_submenu(ui, p, "composer_model_usage", active, agent.refreshing_usage);
        }
    });
    if let Some(i) = thinking_at {
        let mut thinking_style = style(i);
        thinking_style.menu_width = super::widgets::thinking_menu_width();
        select(ui, p, "composer_thinking", text(i), thinking_style, |ui| {
            let id = model.map_or("", |m| m.id.as_str());
            if let Some(choice) = super::widgets::thinking_menu(ui, p, thinking, agent.thinking, agent.provider, id) {
                *new_thinking = Some(Some(choice));
            }
        });
    }
    if let Some(i) = mode_at {
        let mut mode_style = style(i);
        if agent.provider == "codex" && agent.daybreak.is_some() {
            mode_style.menu_width = 252.0;
        }
        select(ui, p, "composer_mode", text(i), mode_style, |ui| {
            let id = model.map_or("", |m| m.id.as_str());
            if let Some(picked) = composer_mode_menu(ui, p, agent, id, toggle_daybreak) {
                *new_mode = Some(picked);
            }
        });
    }
    for (i, control) in option_entries {
        if let Some(change) = show_option_control(
            ui,
            p,
            "composer_opt",
            agent.provider,
            resolved_model_id,
            control,
            agent.option_values,
            &pills[i],
            widths[i],
            may_open_menu,
        ) {
            *new_option = Some(change);
        }
    }
    if let Some(i) = account_at {
        let mut account_style = style(i);
        let account_popup_id = ui.make_persistent_id("composer_account");
        let need_details = egui::Popup::is_id_open(ui.ctx(), account_popup_id) || may_open_menu;
        let details: Vec<_> =
            if need_details { agent.accounts.iter().map(|a| account_detail(a)).collect() } else { Vec::new() };
        if need_details {
            let rows = agent.accounts.iter().zip(&details);
            account_style.menu_width = menu_width(ui, rows.map(|(a, d)| (&*a.label, &**d))) + 22.0;
            if active_api.is_some() || active_sub.is_some() {
                account_style.menu_width = account_style.menu_width.max(USAGE_PANEL_WIDTH + 16.0);
            }
        }
        select(ui, p, "composer_account", text(i), account_style, |ui| {
            if let Some(active) = active_api {
                show_api_session_summary(ui, p, active, agent.session_metrics);
            } else if let Some(active) = active_sub {
                *refresh_usage |= show_subscription_usage_card(ui, p, active, agent.refreshing_usage);
                menu_separator(ui, p);
            }
            let movable = agent.route.is_none_or(|r| r.movable);
            let stays = !movable && account.is_some_and(|a| matches!(a.family.as_str(), "grok" | "muse"));
            if let Some(route) = agent.route {
                if let Some(waiting) = route.waiting.as_deref() {
                    menu_message(ui, p, &format!("Switch pending · {waiting}"));
                }
                if let Some(reason) = route.selection_reason.as_deref() {
                    menu_message(ui, p, &format!("Started here · {}", reason.replace('_', " ")));
                }
                if route.pinned {
                    menu_caption(
                        ui,
                        p,
                        if route.allow_limited { "Pinned past limit" } else { "Pinned to this account" },
                    );
                }
            }
            if stays {
                menu_message(ui, p, "This conversation stays on its account.");
            }
            if movable {
                let row = MenuRow {
                    icon: Some(Icon::Undo2),
                    label: if is_cloud_provider(agent.provider) { "Auto" } else { "Follow the default" },
                    selected: agent.follows_default,
                    ..Default::default()
                };
                if menu_row(ui, p, row).clicked() {
                    *new_account = Some(AccountPick::Switch(None, false));
                }
            }
            menu_separator(ui, p);
            for (a, detail) in agent.accounts.iter().zip(&details) {
                let current = account.is_some_and(|current| current.id == a.id);
                let label = if !movable && !stays && !current {
                    format!("Continue on {}", a.label)
                } else if a.is_default {
                    format!("{} · Default", a.label)
                } else {
                    a.label.clone()
                };
                let gauge = (!a.is_api()).then(|| account_gauge(p, a)).flatten();
                let summary = picker_summary(a);
                let row = MenuRow {
                    icon: gauge.is_none().then_some(if a.is_api() { Icon::KeyRound } else { Icon::CircleUserRound }),
                    gauge,
                    label: &label,
                    detail: summary.as_deref().unwrap_or(detail),
                    usage_note: if summary.is_some() { detail } else { "" },
                    selected: !agent.follows_default && current,
                    ..Default::default()
                };
                let enabled =
                    !stays && a.selectable(agent.subscriptions.auto_switch) && (!current || agent.follows_default);
                if ui.add_enabled_ui(enabled, |ui| menu_row(ui, p, row)).inner.clicked() {
                    *new_account = Some(AccountPick::Switch(Some(a.id.clone()), false));
                }
            }
            if !agent.staged
                && let Some(&a) = account
            {
                menu_separator(ui, p);
                if movable && a.selectable(false) && !a.is_api() {
                    let pinned = agent.route.is_some_and(|r| r.allow_limited);
                    let row = MenuRow {
                        icon: Some(Icon::Pin),
                        label: "Stay on this account past its limit",
                        selected: pinned,
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked() {
                        *new_account = Some(AccountPick::Switch(Some(a.id.clone()), !pinned));
                    }
                }
                if a.usable_reset().is_some()
                    && menu_row(
                        ui,
                        p,
                        MenuRow { icon: Some(Icon::TimerReset), label: "Use a banked reset", ..Default::default() },
                    )
                    .clicked()
                {
                    *new_account = Some(AccountPick::Redeem(a.id.clone()));
                }
                let other = match a.family.as_str() {
                    "claude" => "codex",
                    "codex" => "claude",
                    _ => "",
                };
                let stand_in = |candidate: &SubscriptionAccount| {
                    candidate.status == "ready"
                        && candidate.selectable(true)
                        && (!candidate.is_api()
                            || agent.subscriptions.paid_api_fallback
                                && (candidate.fallback_eligible
                                    || candidate.azure.is_some()
                                    || candidate.bedrock.is_some()))
                };
                if a.status == "limited"
                    && !other.is_empty()
                    && !agent.accounts.iter().any(|c| stand_in(c))
                    && agent.subscriptions.accounts.iter().any(|c| c.family == other && stand_in(c))
                    && menu_row(
                        ui,
                        p,
                        MenuRow {
                            icon: Some(Icon::GitFork),
                            label: &format!("Continue on {} in a new agent", crate::display::provider_label(other)),
                            ..Default::default()
                        },
                    )
                    .clicked()
                {
                    *new_account = Some(AccountPick::Fork("other"));
                }
                if a.family == "claude"
                    && agent.subscriptions.open_code_available
                    && menu_row(
                        ui,
                        p,
                        MenuRow {
                            icon: Some(Icon::GitFork),
                            label: "Continue on OpenCode in a new agent",
                            ..Default::default()
                        },
                    )
                    .clicked()
                {
                    *new_account = Some(AccountPick::Fork("opencode"));
                }
            }
            if menu_row(ui, p, MenuRow { icon: Some(Icon::Settings), label: "Manage accounts", ..Default::default() })
                .clicked()
            {
                *new_account = Some(AccountPick::Manage);
            }
        });
    }
    for (i, pid, item_id, sel) in aot_select_entries {
        let mut sel_style = style(i);
        let has_gauges = sel
            .options
            .iter()
            .any(|o| parse_max_percent(&o.detail).is_some());
        if !sel.options.is_empty() {
            sel_style.menu_width = menu_width(
                ui,
                sel.options
                    .iter()
                    .map(|o| (o.label.as_str(), o.detail.as_str())),
            ) + if has_gauges { 22.0 } else { 0.0 };
        }
        ui.add_enabled_ui(!sel.disabled, |ui| {
            select(
                ui,
                p,
                ("composer_aot_select", pid, item_id),
                text(i),
                sel_style,
                |ui| {
                    if sel.options.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(muted(p, sel.label));
                        });
                        ui.add_space(6.0);
                    }
                    for (idx, opt) in sel.options.iter().enumerate() {
                        if idx > 0 && opt.value == "manage" {
                            menu_separator(ui, p);
                        }
                        let gauge = has_gauges
                            .then(|| parse_max_percent(&opt.detail).map(|pct| quota_gauge(p, pct)))
                            .flatten();
                        let icon = if has_gauges && gauge.is_none() {
                            Some(match opt.value.as_str() {
                                "manage" => Icon::Users,
                                "follow" => Icon::Undo2,
                                _ => Icon::CircleUserRound,
                            })
                        } else {
                            None
                        };
                        let row = MenuRow {
                            icon,
                            gauge,
                            label: &opt.label,
                            detail: &opt.detail,
                            selected: opt.value == sel.value,
                            ..Default::default()
                        };
                        if menu_row(ui, p, row).clicked()
                            && opt.value != sel.value
                            && !opt.action_id.is_empty()
                        {
                            *aot_event = Some((
                                pid.to_owned(),
                                crate::plugin_aot::PluginUiEvent::Press(opt.action_id.clone()),
                            ));
                        }
                    }
                },
            );
        });
    }
    if let (Some(i), Some(db)) = (daybreak_at, eligible_daybreak)
        && daybreak_pill(ui, p, &pills[i], widths[i], db).clicked()
        && db.can_toggle()
    {
        *toggle_daybreak = Some(!db.requested);
    }
}

/// Renders the Mode picker menu rows, adding an interactive Daybreak toggle for eligible Codex
/// chats or a muted unavailable row with an info icon and reason tooltip when `paseo-daybreak` is
/// active on an unavailable Codex session.
fn composer_mode_menu(
    ui: &mut Ui,
    p: &Palette,
    agent: &AgentSettings<'_>,
    model_id: &str,
    toggle_daybreak: &mut Option<bool>,
) -> Option<String> {
    let mut picked = None;
    for mode in agent.modes {
        let (detail, usage_note) = super::mode_rates::agent_mode(agent.provider, model_id, &mode.id);
        let row = MenuRow {
            icon: Some(super::widgets::permission_mode_icon(&mode.id)),
            label: &mode.label,
            detail,
            usage_note,
            selected: agent.mode == Some(mode.id.as_str()),
            ..Default::default()
        };
        if menu_row(ui, p, row).clicked() {
            picked = Some(mode.id.clone());
        }
    }
    if agent.provider == "codex"
        && let Some(db) = agent.daybreak
    {
        menu_separator(ui, p);
        if db.eligible() {
            if daybreak_mode_row(ui, p, db).clicked() {
                *toggle_daybreak = Some(!db.requested);
            }
        } else {
            daybreak_unavailable_mode_row(ui, p, db);
        }
    }
    picked
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DaybreakColors {
    dot: Color32,
    text: Color32,
    bg: Color32,
    hover_bg: Color32,
    row_bg: Color32,
    border: Color32,
}

fn daybreak_tone(db: DaybreakState<'_>) -> Tone {
    if db.blocked.is_some() || db.pending || db.error.is_some() {
        Tone::Warning
    } else if db.enabled() {
        Tone::Info
    } else {
        Tone::Danger
    }
}

fn daybreak_colors(p: &Palette, db: DaybreakState<'_>) -> DaybreakColors {
    let tone = daybreak_tone(db);
    let dot = tone.fill(p);
    let text = tone.color(p);
    DaybreakColors {
        dot,
        text,
        bg: dot.gamma_multiply(0.16),
        hover_bg: dot.gamma_multiply(0.24),
        row_bg: dot.gamma_multiply(0.10),
        border: dot.gamma_multiply(0.55),
    }
}

fn daybreak_tooltip(db: DaybreakState<'_>) -> String {
    if let Some(reason) = db.blocked {
        if db.requested {
            format!("{reason} Click to turn off the saved preference.")
        } else {
            db.error.unwrap_or(reason).to_owned()
        }
    } else if db.pending {
        "Daybreak change queued for the next turn".to_owned()
    } else if let Some(err) = db.error {
        err.to_owned()
    } else if db.enabled() {
        "Daybreak is on for this Codex chat (click to turn off)".to_owned()
    } else {
        "Daybreak is off for this Codex chat (click to turn on)".to_owned()
    }
}

fn daybreak_status(daybreak: Option<DaybreakState<'_>>) -> &'static str {
    match daybreak {
        Some(db) if db.blocked.is_some() => "Daybreak unavailable",
        Some(db) if db.pending => "Daybreak (next turn)",
        Some(db) if db.error.is_some() => "Daybreak (unconfirmed)",
        Some(db) if db.enabled() => "Daybreak on",
        _ => "Daybreak off",
    }
}

fn daybreak_unavailable_reason(db: DaybreakState<'_>) -> &str {
    db.blocked.unwrap_or("Daybreak is unavailable for this session.")
}

fn daybreak_unavailable_mode_row(ui: &mut Ui, p: &Palette, db: DaybreakState<'_>) -> egui::Response {
    let p = &p.on_own_surface();
    let label = daybreak_status(Some(db));
    let reason = daybreak_unavailable_reason(db);
    let font = ui_font(Weight::Regular, 13.0);
    let label_w = crate::ui::widgets::cached_no_wrap_galley(
        ui.painter(),
        label,
        font.clone(),
        Color32::PLACEHOLDER,
    )
    .size()
    .x;
    let width = if ui.is_sizing_pass() {
        (8.0 + 14.0 + 8.0 + label_w + 8.0 + 14.0 + 8.0).ceil()
    } else {
        ui.available_width().ceil()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, menu_row_height()), Sense::hover());
    let hot = resp.hovered();
    let cy = rect.center().y;
    let left = rect.left() + 8.0;
    let right = rect.right() - 8.0;
    paint_icon(ui, Icon::Sunrise, Pos2::new(left + 7.0, cy), 14.0, p.foreground_extra_muted);
    let info_tint = if hot { p.foreground } else { p.foreground_muted };
    paint_icon(ui, Icon::Info, Pos2::new(right - 7.0, cy), 14.0, info_tint);
    let text_left = left + 22.0;
    let text_room = (right - 22.0 - text_left).max(0.0);
    paint_truncated_text(ui.painter(), text_left, cy, text_room, label, font, p.foreground_muted);

    let spoken = format!("{label}: {reason}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, &spoken));
    tooltip(resp, p, reason, None)
}

fn daybreak_mode_row(ui: &mut Ui, p: &Palette, db: DaybreakState<'_>) -> egui::Response {
    let p = &p.on_own_surface();
    let label = daybreak_status(Some(db));
    let font = ui_font(Weight::Medium, 13.0);
    let label_w = crate::ui::widgets::cached_no_wrap_galley(
        ui.painter(),
        label,
        font.clone(),
        Color32::PLACEHOLDER,
    )
    .size()
    .x;
    let width = if ui.is_sizing_pass() {
        (8.0 + 7.0 + 5.0 + 14.0 + 6.0 + label_w + 10.0 + 28.0 + 8.0).ceil()
    } else {
        ui.available_width().ceil()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, menu_row_height()), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let row_p = if (p.win2k || p.winxp) && hot {
        p.on_selection()
    } else {
        p.in_row_on(hot, ui.stack().bg_color().blend(hover_fill(p)))
    };
    let colors = daybreak_colors(&row_p, db);
    let radius = if p.win2k {
        CornerRadius::ZERO
    } else if p.winxp {
        CornerRadius::same(2)
    } else {
        CornerRadius::same(5)
    };
    if (p.win2k || p.winxp) && hot {
        ui.painter().rect_filled(rect, radius, p.surface_selected);
    } else {
        let fill = if hot { colors.hover_bg } else { colors.row_bg };
        ui.painter().rect_filled(rect, radius, fill);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, p.border_focus),
                StrokeKind::Inside,
            );
        }
    }
    let cy = rect.center().y;
    let left = rect.left() + 8.0;
    let right = rect.right() - 8.0;
    let dot_color = if (p.win2k || p.winxp) && hot { colors.text } else { colors.dot };
    ui.painter().circle_filled(Pos2::new(left + 3.5, cy), 3.5, dot_color);
    paint_icon(ui, Icon::Sunrise, Pos2::new(left + 19.0, cy), 14.0, colors.text);
    let track = Rect::from_center_size(Pos2::new(right - 14.0, cy), Vec2::new(28.0, 16.0));
    ui.painter().rect_filled(track, CornerRadius::same(8), dot_color);
    if hot {
        ui.painter().rect_stroke(
            track,
            CornerRadius::same(8),
            Stroke::new(1.0, p.border_focus),
            StrokeKind::Inside,
        );
    }
    let knob_x = if db.enabled() { track.right() - 8.0 } else { track.left() + 8.0 };
    ui.painter().circle_filled(Pos2::new(knob_x, cy), 5.5, row_p.on_accent(dot_color));
    let text_left = left + 31.0;
    let text_room = (track.left() - 8.0 - text_left).max(0.0);
    paint_truncated_text(ui.painter(), text_left, cy, text_room, label, font, colors.text);

    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), db.enabled(), label)
    });
    if resp.clicked() {
        ui.close();
    }
    tooltip(resp, p, &daybreak_tooltip(db), None)
}

fn is_speed_control_key(key: &str) -> bool {
    matches!(
        key.trim().to_ascii_lowercase().as_str(),
        "service_tier" | "servicetier" | "fast_mode" | "fast-mode" | "fastmode" | "fast" | "speed" | "ultrafast" | "tier"
    )
}

fn option_control_tint(p: &Palette, key: &str) -> Color32 {
    if is_speed_control_key(key) {
        p.status_text(p.status_warning, p.surface1)
    } else if key.eq_ignore_ascii_case("auto_accept") {
        p.status_text(p.status_success, p.surface1)
    } else {
        p.accent_bright
    }
}

pub(super) fn option_control_icon(control: &AgentOptionControl) -> Icon {
    if let Some(raw_icon) = control.icon() {
        let norm: String = raw_icon
            .chars()
            .filter(|c| !matches!(c, '-' | '_' | ' '))
            .flat_map(char::to_lowercase)
            .collect();
        match norm.as_str() {
            "zap" => return Icon::Zap,
            "listtodo" | "listchecks" => return Icon::ListChecks,
            "shieldcheck" => return Icon::ShieldCheck,
            "workflow" | "waypoints" => return Icon::Waypoints,
            "bot" => return Icon::Bot,
            "sparkles" => return Icon::Sparkles,
            "brain" => return Icon::Brain,
            "gauge" => return Icon::Gauge,
            "globe" => return Icon::Globe,
            "search" => return Icon::Search,
            "wrench" => return Icon::Wrench,
            _ => {}
        }
    }
    match control.key().unwrap_or_default().to_ascii_lowercase().as_str() {
        k if is_speed_control_key(k) => Icon::Zap,
        "plan_mode" => Icon::ListChecks,
        "auto_accept" => Icon::ShieldCheck,
        "ultracode" => Icon::Waypoints,
        "agent" => Icon::Bot,
        _ => Icon::SlidersHorizontal,
    }
}

pub(super) fn option_control_pill<'a>(
    p: &Palette,
    provider: &str,
    model_id: &str,
    control: &'a AgentOptionControl,
    options: &'a serde_json::Map<String, serde_json::Value>,
) -> Option<Pill<'a>> {
    let icon = option_control_icon(control);
    match control {
        AgentOptionControl::Select { key, choices, .. } => {
            if choices.is_empty() {
                return None;
            }
            let selected_value = control.read_select(options);
            let selected_choice = selected_value
                .and_then(|v| choices.iter().find(|choice| choice.value == v));
            let choice_label = selected_choice
                .map(|choice| choice.label.as_str())
                .unwrap_or_else(|| control.label());
            let pill_text: std::borrow::Cow<'a, str> = if selected_choice.is_some()
                && matches!(
                    choice_label.trim().to_ascii_lowercase().as_str(),
                    "on" | "off" | "enabled" | "disabled" | "true" | "false" | "default" | "none"
                )
                && !control.label().eq_ignore_ascii_case(choice_label)
            {
                std::borrow::Cow::Owned(format!("{}: {choice_label}", control.label()))
            } else {
                std::borrow::Cow::Borrowed(choice_label)
            };
            let (rate_detail, _) = selected_choice
                .map(|choice| {
                    super::mode_rates::option_choice_hint(
                        provider,
                        model_id,
                        key,
                        &choice.value,
                        &choice.label,
                    )
                })
                .unwrap_or(("", ""));
            let tooltip = if !rate_detail.is_empty() {
                format!("{}: {choice_label} · {rate_detail}", control.label())
            } else {
                format!("{}: {choice_label}", control.label())
            };
            let active = control.is_active(options);
            let tint = active.then(|| option_control_tint(p, key));
            Some(Pill {
                icon,
                brand: None,
                text: pill_text,
                tooltip,
                tint,
                gauge: None,
            })
        }
        AgentOptionControl::Toggle { key, label, .. } => {
            let enabled = control.read_toggle(options);
            let state_word = if enabled { "On" } else { "Off" };
            let (rate_detail, _) =
                super::mode_rates::option_choice_hint(provider, model_id, key, key, label);
            let tooltip = if !rate_detail.is_empty() {
                format!("{}: {state_word} · {rate_detail}", control.label())
            } else if let Some(desc) = control.description() {
                format!("{}: {state_word} · {desc}", control.label())
            } else {
                format!("{}: {state_word}", control.label())
            };
            let tint = enabled.then(|| option_control_tint(p, key));
            Some(Pill {
                icon,
                brand: None,
                text: std::borrow::Cow::Borrowed(control.label()),
                tooltip,
                tint,
                gauge: None,
            })
        }
        AgentOptionControl::Unknown => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_option_control(
    ui: &mut Ui,
    p: &Palette,
    id_prefix: &str,
    provider: &str,
    model_id: &str,
    control: &AgentOptionControl,
    options: &serde_json::Map<String, serde_json::Value>,
    pill: &Pill<'_>,
    max_text_width: f32,
    may_open_menu: bool,
) -> Option<(String, String, serde_json::Value)> {
    match control {
        AgentOptionControl::Select { key, choices, .. } => {
            let selected_value = control.read_select(options);
            let id_salt = (id_prefix, key.as_str());
            let popup_id = ui.make_persistent_id(id_salt);
            let need_width = egui::Popup::is_id_open(ui.ctx(), popup_id) || may_open_menu;
            let row_hints: Vec<(&str, &str)> = if need_width {
                choices
                    .iter()
                    .map(|choice| {
                        let (rate_detail, usage_note) = super::mode_rates::option_choice_hint(
                            provider,
                            model_id,
                            key,
                            &choice.value,
                            &choice.label,
                        );
                        let note = if !usage_note.is_empty() {
                            usage_note
                        } else {
                            choice.description.as_deref().unwrap_or("")
                        };
                        (rate_detail, note)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let menu_w = if need_width {
                menu_width(
                    ui,
                    choices
                        .iter()
                        .zip(&row_hints)
                        .map(|(choice, (detail, _))| (choice.label.as_str(), *detail)),
                )
                .max(180.0)
            } else {
                180.0
            };
            let style = SelectStyle {
                icon: Some(pill.icon),
                brand: pill.brand,
                gauge: pill.gauge,
                tooltip: &pill.tooltip,
                max_text_width,
                menu_width: menu_w,
                tint: pill.tint,
                ..Default::default()
            };
            let text = if max_text_width > 0.0 {
                pill.text.as_ref()
            } else {
                ""
            };
            let mut picked = None;
            select(ui, p, id_salt, text, style, |ui| {
                menu_caption(ui, p, control.label());
                for (idx, choice) in choices.iter().enumerate() {
                    let (detail, usage_note) = row_hints.get(idx).copied().unwrap_or_else(|| {
                        let (rate_detail, rate_note) = super::mode_rates::option_choice_hint(
                            provider,
                            model_id,
                            key,
                            &choice.value,
                            &choice.label,
                        );
                        let note = if !rate_note.is_empty() {
                            rate_note
                        } else {
                            choice.description.as_deref().unwrap_or("")
                        };
                        (rate_detail, note)
                    });
                    let row = MenuRow {
                        label: &choice.label,
                        detail,
                        usage_note,
                        selected: selected_value == Some(choice.value.as_str()),
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked()
                        && selected_value != Some(choice.value.as_str())
                    {
                        picked = Some((
                            key.clone(),
                            control.label().to_owned(),
                            json!(choice.value),
                        ));
                    }
                }
            });
            picked
        }
        AgentOptionControl::Toggle { key, .. } => {
            let enabled = control.read_toggle(options);
            let resp = option_toggle_pill(ui, p, pill, max_text_width, enabled);
            resp.clicked()
                .then(|| (key.clone(), control.label().to_owned(), json!(!enabled)))
        }
        AgentOptionControl::Unknown => None,
    }
}

pub(super) fn option_toggle_pill(
    ui: &mut Ui,
    p: &Palette,
    pill: &Pill<'_>,
    max_text_width: f32,
    active: bool,
) -> egui::Response {
    let font = ui_font(Weight::Regular, 13.0);
    let label = if max_text_width > 0.0 {
        pill.text.as_ref()
    } else {
        ""
    };
    let text_w = if label.is_empty() {
        0.0
    } else {
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE);
        galley.size().x.min(max_text_width)
    };
    let width = if label.is_empty() {
        ui_row(CONTROL_HEIGHT)
    } else {
        8.0 + 16.0 + 6.0 + text_w + 8.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ui_row(CONTROL_HEIGHT)), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), active, &pill.tooltip)
    });
    let hot = resp.hovered() || resp.has_focus();
    let accent = pill.tint.unwrap_or(p.accent_bright);
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), accent.gamma_multiply(0.16));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, if hot { p.border_focus } else { accent.gamma_multiply(0.5) }),
            StrokeKind::Inside,
        );
    } else {
        paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hot);
        if resp.has_focus() && !p.win2k {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, p.border_focus),
                StrokeKind::Inside,
            );
        }
    }
    let cy = rect.center().y;
    let tint = pill.tint.unwrap_or(if active || hot {
        p.foreground
    } else {
        p.foreground_muted
    });
    let icon_x = if label.is_empty() {
        rect.center().x
    } else {
        rect.left() + 16.0
    };
    paint_icon(ui, pill.icon, Pos2::new(icon_x, cy), 14.0, tint);
    if !label.is_empty() {
        paint_truncated_text(
            ui.painter(),
            rect.left() + 28.0,
            cy,
            text_w + 2.0,
            label,
            font,
            tint,
        );
    }
    tooltip(resp.clone(), p, &pill.tooltip, None);
    resp
}

pub(super) fn daybreak_pill(
    ui: &mut Ui,
    p: &Palette,
    pill: &Pill<'_>,
    max_text_width: f32,
    db: DaybreakState<'_>,
) -> egui::Response {
    let active = db.enabled();
    let interactive = db.can_toggle();
    let colors = daybreak_colors(p, db);
    let font = ui_font(Weight::Regular, 13.0);
    let label = if max_text_width > 0.0 {
        pill.text.as_ref()
    } else {
        ""
    };
    let text_w = if label.is_empty() {
        0.0
    } else {
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font.clone(), colors.text);
        galley.size().x.min(max_text_width)
    };
    let width = if label.is_empty() {
        ui_row(CONTROL_HEIGHT)
    } else {
        (8.0 + 7.0 + 5.0 + 14.0 + 5.0 + text_w + 8.0).ceil()
    };
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, ui_row(CONTROL_HEIGHT)),
        if interactive { Sense::click() } else { Sense::hover() },
    );
    resp.widget_info(|| {
        if db.blocked.is_none() {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), active, pill.text.as_ref())
        } else {
            let role = if interactive { egui::Role::Button } else { egui::Role::Label };
            egui::WidgetInfo::labeled(role, interactive && ui.is_enabled(), &pill.tooltip)
        }
    });
    let hot = interactive && (resp.hovered() || resp.has_focus());
    let bg = if hot { colors.hover_bg } else { colors.bg };
    let border = if hot { p.border_focus } else { colors.border };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let cy = rect.center().y;
    if label.is_empty() {
        paint_icon(ui, pill.icon, Pos2::new(rect.center().x - 2.0, cy), 14.0, colors.text);
        ui.painter().circle_filled(Pos2::new(rect.right() - 6.0, rect.top() + 7.0), 3.0, colors.dot);
    } else {
        ui.painter().circle_filled(Pos2::new(rect.left() + 11.5, cy), 3.5, colors.dot);
        paint_icon(ui, pill.icon, Pos2::new(rect.left() + 27.0, cy), 14.0, colors.text);
        paint_truncated_text(
            ui.painter(),
            rect.left() + 38.0,
            cy,
            text_w + 2.0,
            label,
            font,
            colors.text,
        );
    }
    tooltip(resp.clone(), p, &pill.tooltip, None);
    resp
}

fn chat_account_detail(agent: &AgentSettings<'_>, account: &SubscriptionAccount) -> String {
    let mut detail = account_detail(account);
    if account.is_api() && agent.account == Some(account.id.as_str()) {
        for (label, value) in api_session_metrics(agent.session_metrics) {
            if let Some(value) = value {
                detail.push_str(&format!(" · Session {label}: {value}"));
            }
        }
    }
    detail
}

fn api_session_metrics(metrics: &[crate::protocol::AgentMetric]) -> [(&'static str, Option<&str>); 2] {
    let value = |label| {
        metrics.iter().find(|metric| metric.label == label).map(|metric| metric.value.as_str())
    };
    [
        ("Tokens", value("Total tokens").or_else(|| value("Tokens"))),
        ("Cost", value("Cost")),
    ]
}

fn show_api_session_summary(
    ui: &mut Ui,
    p: &Palette,
    account: &SubscriptionAccount,
    metrics: &[crate::protocol::AgentMetric],
) {
    let metrics = api_session_metrics(metrics);
    let count = metrics.iter().filter(|(_, value)| value.is_some()).count();
    let width = if ui.is_sizing_pass() { 248.0 } else { ui.available_width() };
    let height = if count == 0 { 51.0 } else { 73.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(height)), Sense::hover());
    let painter = ui.painter();
    let card = rect.shrink2(Vec2::new(2.0, 3.0));
    painter.rect_filled(card, CornerRadius::same(7), p.accent_tint(0.09));
    painter.rect_stroke(
        card,
        CornerRadius::same(7),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let left = card.left() + 10.0;
    let title_y = card.top() + ui_row(12.0);
    paint_icon(ui, Icon::KeyRound, Pos2::new(left + 6.0, title_y), 12.0, p.accent_bright);
    paint_truncated_text(
        painter, left + 19.0, title_y, card.width() - 39.0,
        &format!("This chat · {}", account.label), ui_font(Weight::Medium, 11.0), p.foreground,
    );
    if count == 0 {
        painter.text(
            Pos2::new(left, card.top() + ui_row(32.0)), egui::Align2::LEFT_CENTER,
            "No session usage reported", ui_font(Weight::Regular, 11.0), p.foreground_muted,
        );
        return;
    }
    let cell_width = (card.width() - 20.0) / count as f32;
    for (index, (label, value)) in metrics.into_iter()
        .filter_map(|(label, value)| value.map(|value| (label, value)))
        .enumerate()
    {
        let x = left + index as f32 * cell_width;
        painter.text(
            Pos2::new(x, card.top() + ui_row(33.0)), egui::Align2::LEFT_CENTER,
            label, ui_font(Weight::Regular, 11.0), p.foreground_muted,
        );
        paint_truncated_text(
            painter, x, card.top() + ui_row(51.0), cell_width - 6.0, value,
            ui_mono(14.0), p.foreground,
        );
    }
}

/// Groups an account's usage windows into display sections (such as Antigravity's
/// `Gemini models` and `Claude and GPT models`), with cleaned row labels.
fn group_usage_windows(account: &SubscriptionAccount) -> Vec<(Option<&'static str>, Vec<(&UsageWindow, String)>)> {
    let Some(usage) = &account.usage else {
        return Vec::new();
    };
    if usage.windows.is_empty() {
        return Vec::new();
    }
    if account.family == "antigravity" {
        let mut gemini = Vec::new();
        let mut claude_gpt = Vec::new();
        let mut other = Vec::new();
        for window in &usage.windows {
            let id = window.id.to_ascii_lowercase();
            let label = window.label.to_ascii_lowercase();
            if id.starts_with("agy-gemini") || label.contains("gemini") {
                gemini.push(window);
            } else if id.starts_with("agy-claude") || label.contains("claude") || label.contains("gpt") {
                claude_gpt.push(window);
            } else {
                other.push(window);
            }
        }
        let has_named = !gemini.is_empty() || !claude_gpt.is_empty();
        let mut groups = Vec::new();
        for (title, mut windows) in [
            (Some("Gemini models"), gemini),
            (Some("Claude and GPT models"), claude_gpt),
            (has_named.then_some("Other models"), other),
        ] {
            if windows.is_empty() {
                continue;
            }
            windows.sort_by_key(|w| w.rank());
            let rows = windows
                .into_iter()
                .map(|w| (w, usage_window_display_label(w, title.is_some())))
                .collect();
            groups.push((title, rows));
        }
        return groups;
    }
    let mut windows: Vec<_> = usage.windows.iter().collect();
    windows.sort_by_key(|w| w.rank());
    let rows = windows
        .into_iter()
        .map(|w| (w, usage_window_display_label(w, false)))
        .collect();
    vec![(None, rows)]
}

/// Normalises a window label for the compact usage popover (`"5-hour"` -> `"5h limit"`,
/// `"Weekly"` -> `"Weekly limit"`, stripping redundant pool prefixes when grouped).
fn usage_window_display_label(window: &UsageWindow, grouped: bool) -> String {
    let mut raw = window.label.trim();
    if grouped {
        for sep in [" · ", " - ", ": "] {
            if let Some((head, tail)) = raw.split_once(sep) {
                let h = head.to_ascii_lowercase();
                if h.contains("gemini") || h.contains("claude") || h.contains("gpt") {
                    raw = tail.trim();
                    break;
                }
            }
        }
        for prefix in [
            "Gemini models ",
            "Gemini ",
            "Claude and GPT models ",
            "Claude and GPT ",
            "Claude & GPT ",
        ] {
            if let Some(rest) = raw.strip_prefix(prefix) {
                raw = rest.trim();
                break;
            }
        }
    }
    let lower = raw.to_ascii_lowercase();
    if lower == "5-hour" || lower == "5h" || lower == "5 hour" || lower == "5 hours" {
        "5h limit".to_owned()
    } else if lower == "weekly" || lower == "7-day" || lower == "7d" {
        "Weekly limit".to_owned()
    } else if raw.is_empty() {
        let id = window.id.to_ascii_lowercase();
        if id.contains("5h") || id.contains("five") || id.contains("hour") {
            "5h limit".to_owned()
        } else if id.contains("week") {
            "Weekly limit".to_owned()
        } else {
            "Limit".to_owned()
        }
    } else {
        raw.to_owned()
    }
}

/// Paints the Antigravity-style usage breakdown (grouped limits, reset times, and usage rings).
/// Returns whether the user clicked the refresh button.
fn show_usage_panel(
    ui: &mut Ui,
    p: &Palette,
    account: &SubscriptionAccount,
    refreshing: bool,
    show_account_name: bool,
) -> bool {
    let mut refresh = false;
    let width = if ui.is_sizing_pass() {
        USAGE_PANEL_WIDTH - 20.0
    } else {
        ui.available_width()
    };

    // Header row: "Usage" (with optional account name) + refresh button.
    let header_h = ui_row(22.0);
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, header_h), Sense::hover());
    let cy = header.center().y;
    let title = if show_account_name && !account.label.is_empty() {
        format!("Usage · {}", account.label)
    } else {
        "Usage".to_owned()
    };
    let btn_at = Pos2::new(header.right() - 10.0, cy);
    paint_truncated_text(
        ui.painter(),
        header.left(),
        cy,
        (header.width() - 28.0).max(0.0),
        &title,
        ui_font(Weight::Medium, 12.0),
        p.foreground_muted,
    );
    if refreshing {
        let time = if crate::motion::is_on() {
            ui.ctx().request_repaint();
            ui.input(|i| i.time)
        } else {
            0.0
        };
        paint_spinner(ui.painter(), btn_at, 5.5, p.foreground_muted, time);
    } else {
        let refresh_id = ui.scope_id().with(("usage_panel_refresh", &account.id));
        if IconButton::new(Icon::RefreshCw, "Refresh usage").small().show_at(ui, p, btn_at, refresh_id).clicked() {
            refresh = true;
        }
    }

    if let Some(u) = account.usage.as_ref().filter(|_| account.status != "signed_out") {
        if let Some(c) = &u.credits {
            if c.unlimited {
                ui.label(muted(p, "Unlimited credits"));
            } else if let Some(n) = c.balance {
                ui.label(muted(p, format!("{n} credits left")));
            }
        }
        if let Some(n) = u.agy_credits {
            ui.label(muted(p, format!("{n} AI credits left")));
        }
        if u.cached || u.error.is_some() {
            ui.label(muted(p, "Stale usage"));
        }
    }
    let groups = group_usage_windows(account);
    // Old figures of a signed-out account would look current.
    if groups.is_empty() || account.status == "signed_out" {
        ui.add_space(4.0);
        let msg = account
            .usage
            .as_ref()
            .and_then(|u| u.error.as_deref())
            .filter(|e| !e.trim().is_empty())
            .map(std::borrow::Cow::Borrowed)
            .or_else(|| account.problem().map(std::borrow::Cow::Owned))
            .unwrap_or(std::borrow::Cow::Borrowed("No usage data yet"));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(20.0)), Sense::hover());
        paint_truncated_text(
            ui.painter(),
            rect.left(),
            rect.center().y,
            rect.width(),
            &msg,
            ui_font(Weight::Regular, 12.0),
            p.foreground_extra_muted,
        );
        return refresh;
    }

    for (gi, (group_title, windows)) in groups.into_iter().enumerate() {
        ui.add_space(if gi == 0 { 6.0 } else { 10.0 });
        if let Some(heading) = group_title {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(20.0)), Sense::hover());
            paint_truncated_text(
                ui.painter(),
                rect.left(),
                rect.center().y,
                rect.width(),
                heading,
                ui_font(Weight::SemiBold, 13.0),
                p.foreground,
            );
            ui.add_space(4.0);
        }
        for (wi, (window, label)) in windows.into_iter().enumerate() {
            if wi > 0 {
                ui.add_space(4.0);
            }
            let used = current_percent(window).clamp(0.0, 100.0);
            let reset = window
                .resets_at
                .as_deref()
                .and_then(crate::ui::plugins::time_until);
            let row_h = ui_row(if reset.is_some() { 34.0 } else { 20.0 });
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
            let top_y = row.top() + ui_row(10.0);
            let (frac, ring_color) = quota_gauge(p, used);
            let pct_color = usage_tone(used).map_or(p.foreground_muted, |tone| tone.color(p));
            let pct_color = p.status_text(pct_color, p.surface1);
            let max = account.ceiling(window);
            let mut pct_text = format!("{used:.0}% used · {:.0}% left", (max - used).max(0.0));
            if max < 100.0 {
                pct_text.push_str(&format!(" · Max {max:.0}%"));
            }
            let ring_r = 6.5;
            let ring_center = Pos2::new(row.right() - ring_r - 1.5, top_y);
            paint_quota_ring(ui, p, ring_center, ring_r, 2.0, frac, ring_color);
            let pct_rect = paint_cached_text(
                ui.painter(),
                Pos2::new(ring_center.x - ring_r - 8.0, top_y),
                Align2::RIGHT_CENTER,
                pct_text,
                ui_font(Weight::Medium, 12.0),
                pct_color,
            );
            let label_max_w = (pct_rect.left() - row.left() - 10.0).max(40.0);
            paint_truncated_text(
                ui.painter(),
                row.left(),
                top_y,
                label_max_w,
                &label,
                ui_font(Weight::Regular, 12.5),
                p.foreground_muted,
            );
            if let Some(left) = reset {
                paint_truncated_text(
                    ui.painter(),
                    row.left(),
                    row.top() + ui_row(26.0),
                    row.width() - 4.0,
                    &format!("Resets in {left}"),
                    ui_font(Weight::Regular, 11.5),
                    p.foreground_extra_muted,
                );
            }
        }
    }
    refresh
}

/// Framed usage card rendered at the top of the Account menu. Returns whether refresh was clicked.
pub(crate) fn show_subscription_usage_card(
    ui: &mut Ui,
    p: &Palette,
    account: &SubscriptionAccount,
    refreshing: bool,
) -> bool {
    let mut refresh = false;
    let fill = p.foreground.gamma_multiply(if p.dark { 0.035 } else { 0.03 });
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 8))
        .outer_margin(Margin::symmetric(2, 3))
        .show(ui, |ui| {
            refresh = show_usage_panel(ui, p, account, refreshing, true);
        });
    refresh
}

/// The height that [`show_model_usage_submenu`] takes in the menu.
pub(crate) fn model_usage_row_height() -> f32 {
    MENU_SEPARATOR_HEIGHT + menu_row_height()
}

/// Footer row (`View usage >`) inside a model menu that opens a side popover with quota rings.
/// Returns whether refresh was clicked.
pub(crate) fn show_model_usage_submenu(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    account: &SubscriptionAccount,
    refreshing: bool,
) -> bool {
    menu_separator(ui, p);
    let row_resp = menu_row(
        ui,
        p,
        MenuRow {
            icon: Some(Icon::Gauge),
            label: "View usage",
            submenu: true,
            ..Default::default()
        },
    );

    let open_id = ui.make_persistent_id((id_salt, "open"));
    let pinned_id = ui.make_persistent_id((id_salt, "pinned"));
    let rect_id = ui.make_persistent_id((id_salt, "rect"));
    let popup_id = ui.make_persistent_id((id_salt, "popup"));

    let just_opened = menu_opened(ui);
    let mut is_open = !just_opened && ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let mut pinned = !just_opened && ui.ctx().data(|d| d.get_temp::<bool>(pinned_id)).unwrap_or(false);
    let last_pop_rect = (!just_opened)
        .then(|| ui.ctx().data(|d| d.get_temp::<Rect>(rect_id)))
        .flatten();

    if row_resp.clicked() {
        pinned = !pinned;
        is_open = pinned;
    } else if row_resp.hovered() {
        is_open = true;
    } else if is_open && !pinned {
        let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
        let in_popover = pointer.is_some_and(|pos| {
            last_pop_rect.is_some_and(|r| r.expand(12.0).contains(pos))
        });
        let in_bridge = pointer.is_some_and(|pos| {
            last_pop_rect.is_some_and(|r| {
                let min_x = row_resp.rect.left().min(r.left());
                let max_x = row_resp.rect.right().max(r.right());
                let min_y = row_resp.rect.top().min(r.top()) - 6.0;
                let max_y = row_resp.rect.bottom().max(r.bottom()) + 6.0;
                // Keep open while crossing the gap between the menu row and the side popover.
                let over_gap = (pos.x >= row_resp.rect.right() - 2.0 && pos.x <= r.left() + 2.0)
                    || (pos.x >= r.right() - 2.0 && pos.x <= row_resp.rect.left() + 2.0);
                over_gap && pos.x >= min_x && pos.x <= max_x && pos.y >= min_y && pos.y <= max_y
            })
        });
        if !in_popover && !in_bridge {
            let over_parent = pointer.is_some_and(|pos| ui.max_rect().expand(6.0).contains(pos));
            if over_parent {
                is_open = false;
            }
        }
    }

    let mut refresh = false;
    if is_open {
        let screen = ui.ctx().viewport_rect();
        let anchor = row_resp.rect.expand2(Vec2::new(5.0, 0.0));
        let align = if anchor.right() + USAGE_PANEL_WIDTH + 14.0 <= screen.right() {
            RectAlign::RIGHT_END
        } else {
            RectAlign::LEFT_END
        };
        let mut pop_rect = None;
        egui::Popup::new(popup_id, ui.ctx().clone(), anchor, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(egui::containers::menu::menu_style)
            .align(align)
            .gap(6.0)
            .show(|ui| {
                ui.set_width(USAGE_PANEL_WIDTH);
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        refresh = show_usage_panel(ui, p, account, refreshing, true);
                    });
                pop_rect = Some(ui.min_rect());
            });
        if let Some(r) = pop_rect {
            ui.ctx().data_mut(|d| d.insert_temp(rect_id, r));
        }
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(open_id, is_open);
        d.insert_temp(pinned_id, pinned);
    });
    refresh
}

fn current_percent(window: &UsageWindow) -> f64 {
    if let Some(at) = window.resets_at.as_deref().and_then(|s| s.parse::<jiff::Timestamp>().ok()) {
        let left = at.as_second() - jiff::Timestamp::now().as_second();
        if left <= 0 {
            return 0.0;
        }
        crate::pane::changes_in(left);
    }
    window.used_percent
}

pub(crate) fn current_usage(account: &SubscriptionAccount) -> Option<f64> {
    if account.status == "signed_out" {
        return None;
    }
    account.summary_windows().map(current_percent).max_by(f64::total_cmp)
}

pub(crate) fn picker_summary(account: &SubscriptionAccount) -> Option<String> {
    if account.paused() || account.is_api() || account.problem().is_some() {
        return None;
    }
    let mut parts = Vec::new();
    if account.ceiling_hit {
        parts.push("Quota maximum".to_owned());
    } else if account.status == "limited" {
        parts.push("Limit reached".to_owned());
    }
    let mut windows: Vec<_> = account.summary_windows().collect();
    windows.sort_by_key(|w| w.rank());
    for w in windows {
        let name = match w.label.as_str() {
            "5-hour" | "5 hours" => "5h",
            "Weekly" => "7d",
            label => label,
        };
        let left = (account.ceiling(w) - current_percent(w)).max(0.0);
        parts.push(format!("{name} {left:.0}% left"));
    }
    if account.usage.as_ref().is_some_and(|u| u.cached || u.error.is_some()) {
        parts.push("Stale".to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Account details shared by the chat and new-workspace pickers.
pub(crate) fn account_detail(account: &SubscriptionAccount) -> String {
    let problem = if account.paused() { Some("Disabled".to_owned()) } else { account.problem() };
    if account.is_api() {
        let mut detail = String::from("API account");
        if let Some(problem) = problem {
            detail.push_str(&format!(" · {problem}"));
        }
        if let Some(spent) = account.spent {
            let cost = super::better_paseo::format_cost(spent);
            detail.push_str(&format!(" · {cost} est. this billing cycle"));
        }
        return detail;
    }
    if let Some(problem) = problem {
        return problem;
    }
    let mut parts = Vec::new();
    if account.ceiling_hit {
        parts.push("Quota maximum reached".to_owned());
    } else if account.status == "limited" {
        parts.push("Limit reached".to_owned());
    }
    let mut windows: Vec<_> = account.summary_windows().collect();
    windows.sort_by_key(|w| w.rank());
    for window in windows {
        let reset = window.resets_at.as_deref().and_then(crate::ui::plugins::time_until);
        let left = (account.ceiling(window) - current_percent(window)).max(0.0);
        parts.push(format!(
            "{} {left:.0}% left{}",
            window.label,
            reset.map_or_else(String::new, |time| format!(" (resets in {time})"))
        ));
    }
    if let Some(usage) = &account.usage {
        if let Some(c) = &usage.credits {
            if c.unlimited {
                parts.push("Unlimited credits".into());
            } else if let Some(n) = c.balance {
                parts.push(format!("{n} credits"));
            }
        }
        if usage.cached || usage.error.is_some() {
            parts.push("Stale usage".into());
        }
    }
    if parts.is_empty() {
        account.plan_name().unwrap_or_else(|| "No usage data".to_owned())
    } else {
        parts.join(" · ")
    }
}

/// Extracts a trailing percentage such as `"work · 85%"` -> `Some(85.0)`.
fn parse_trailing_percent(text: &str) -> Option<f64> {
    let before = text.trim_end().strip_suffix('%')?;
    let digits = before.rsplit(|c: char| !c.is_ascii_digit()).next()?;
    if digits.is_empty() {
        return None;
    }
    digits.parse::<f64>().ok()
}

/// Extracts the highest percentage mentioned in a usage summary (e.g. `"5-hour 42% · Weekly 80%"` -> `Some(80.0)`).
fn parse_max_percent(text: &str) -> Option<f64> {
    let mut best: Option<f64> = None;
    let bytes = text.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'%' || idx == 0 {
            continue;
        }
        let mut start = idx;
        while start > 0 && bytes[start - 1].is_ascii_digit() {
            start -= 1;
        }
        if start < idx
            && let Ok(val) = text[start..idx].parse::<f64>()
        {
            best = Some(best.map_or(val, |prev| prev.max(val)));
        }
    }
    best
}

/// Radial quota gauge fraction (`0.0..=1.0`) and color matching `usage_tone`.
pub(crate) fn quota_gauge(p: &Palette, used_percent: f64) -> (f32, Color32) {
    let frac = (used_percent / 100.0).clamp(0.0, 1.0) as f32;
    let color = usage_tone(used_percent).map_or_else(|| p.meter(), |tone| tone.fill(p));
    (frac, color)
}

/// The ring of an account. A signed-out one has a bare track.
fn account_gauge(p: &Palette, account: &SubscriptionAccount) -> Option<(f32, Color32)> {
    if account.status == "signed_out" {
        return Some((0.0, p.meter()));
    }
    current_usage(account).map(|used| quota_gauge(p, used))
}

/// Amber from 75% of a limit, red from 90%.
pub fn usage_tone(used_percent: f64) -> Option<Tone> {
    if used_percent >= 90.0 {
        Some(Tone::Danger)
    } else if used_percent >= 75.0 {
        Some(Tone::Warning)
    } else {
        None
    }
}

/// The text width each pill gets, zero for icon only.
pub fn fit_pills(ui: &Ui, pills: &[Pill<'_>]) -> Vec<f32> {
    let mut widths = measure_pills(ui, pills);
    shrink_to_fit(&mut widths, ui.available_width(), ui.spacing().item_spacing.x);
    widths
}

pub(super) fn fit_account_pills(ui: &Ui, pills: &mut [Pill<'_>], usage_at: Option<usize>) -> Vec<f32> {
    let mut widths = measure_pills(ui, pills);
    let available = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    if let Some(i) = usage_at {
        let long = format!("{} used", pills[i].text);
        let wide = pill_text_width(ui, &long);
        if use_wider_pill(&mut widths, i, wide, available, gap) {
            pills[i].text = long.into();
        }
    }
    shrink_to_fit(&mut widths, available, gap);
    widths
}

fn pill_text_width(ui: &Ui, text: &str) -> f32 {
    let font = ui_font(Weight::Regular, 13.0);
    let galley = crate::ui::widgets::cached_no_wrap_galley(ui.painter(), text, font, Color32::WHITE);
    galley.size().x.ceil() + 1.0
}

fn measure_pills(ui: &Ui, pills: &[Pill<'_>]) -> Vec<f32> {
    pills.iter().map(|pill| pill_text_width(ui, &pill.text)).collect()
}

fn pill_row_width(widths: &[f32], gap: f32) -> f32 {
    // Side padding with the icon, and the extra gap and chevron when there is text.
    const ICON_ONLY: f32 = 30.0;
    const TEXT_EXTRA: f32 = 22.0;
    widths.iter().map(|w| ICON_ONLY + if *w > 0.0 { w + TEXT_EXTRA } else { 0.0 }).sum::<f32>()
        + gap * widths.len().saturating_sub(1) as f32
}

fn use_wider_pill(widths: &mut [f32], i: usize, wide: f32, available: f32, gap: f32) -> bool {
    if pill_row_width(widths, gap) + wide - widths[i] > available {
        return false;
    }
    widths[i] = wide;
    true
}

/// Drops texts from the last pill backwards until the row fits `available`, then cuts the first.
fn shrink_to_fit(widths: &mut [f32], available: f32, gap: f32) {
    for i in (1..widths.len()).rev() {
        if pill_row_width(widths, gap) <= available {
            return;
        }
        widths[i] = 0.0;
    }
    let excess = pill_row_width(widths, gap) - available;
    if excess > 0.0
        && let Some(first) = widths.first_mut()
    {
        // The first letter or two of a name say nothing.
        *first -= excess;
        if *first < ui_row(48.0) {
            *first = 0.0;
        }
    }
}

/// Alias expansion preview above composer.
pub fn show_alias_preview(ui: &mut Ui, p: &Palette, preview: &Result<String, String>) {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ui_row(28.0)), Sense::hover());
    let (icon, tint, text) = match preview {
        Ok(text) => (Icon::SquareSlash, p.foreground_muted, text),
        Err(error) => (Icon::CircleAlert, p.status_danger, error),
    };
    let cy = rect.center().y - 2.0;
    paint_icon(ui, icon, Pos2::new(rect.left() + 22.0, cy), 14.0, tint);
    let line = crate::display::single_line_summary(text, 400);
    paint_truncated_text(
        ui.painter(),
        rect.left() + 36.0,
        cy,
        rect.width() - 52.0,
        &line,
        ui_font(Weight::Regular, 12.0),
        tint,
    );
    text_tooltip(resp, p, text, ui_font(Weight::Regular, 12.0));
}

pub fn attach_button(ui: &Ui, state: &mut AppState, p: &Palette, bar: Rect, field: egui::Id) {
    let center = Pos2::new(bar.left() + DISC * 0.5, bar.center().y);
    let menu = field.with("attach_menu");
    let open = egui::Popup::is_id_open(ui.ctx(), menu);
    let button = IconButton::new(Icon::Plus, "Attach files and images").active(open);
    let button = button.show_at(ui, p, center, field.with("attach"));
    let mut paste = false;
    egui::Popup::menu(&button).id(menu).gap(6.0).align(RectAlign::TOP_START).show(|ui| {
        ui.set_width(210.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let files = MenuRow { icon: Some(Icon::File), label: "Choose files", ..Default::default() };
        if crate::file_dialog::SUPPORTED && menu_row(ui, p, files).clicked() {
            state.send_cmd(UiCommand::PickFiles);
        }
        let image = MenuRow {
            icon: Some(Icon::ClipboardPaste),
            label: "Paste image",
            shortcut: "Ctrl+V",
            ..Default::default()
        };
        paste = menu_row(ui, p, image).clicked();
    });
    if paste {
        if let Some(img) = crate::clipboard::read_clipboard_image(state.next_pasted_image_id) {
            state.paste_images([img]);
        } else {
            state.show_toast("No image on the clipboard");
        }
    }
}

pub fn show_attachments(ui: &mut Ui, images: &mut Vec<crate::clipboard::PastedImage>, p: &Palette, field: egui::Id) {
    if images.is_empty() {
        return;
    }
    let mut remove = None;
    egui::ScrollArea::vertical()
        .id_salt("composer_attachments")
        .max_height(2.0 * THUMBNAIL_HEIGHT + 8.0)
        .auto_shrink([false, true])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let width = (ui.available_width() - 8.0).max(0.0);
            let start = ui.cursor().min + Vec2::new(4.0, 0.0);
            let bounds = Rect::from_min_size(start, Vec2::new(width, THUMBNAIL_HEIGHT));
            let layout = egui::Layout::left_to_right(Align::Center).with_main_wrap(true);
            ui.scope_builder(egui::UiBuilder::new().max_rect(bounds).layout(layout), |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (idx, img) in images.iter().enumerate() {
                    let (size, content) = thumbnail_size(img.width, img.height);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::ZoomIn);
                    let active = resp.hovered() || resp.has_focus();
                    let label = format!("Preview image {} · {} × {}", idx + 1, img.width, img.height);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
                    let radius = CornerRadius::same(8);
                    ui.painter().rect_filled(rect, radius, p.surface0);
                    egui::Image::from_bytes(
                        std::borrow::Cow::Owned(img.uri.clone()),
                        egui::load::Bytes::Shared(std::sync::Arc::clone(&img.png_bytes)),
                    )
                    .corner_radius(radius)
                    .paint_at(ui, Rect::from_center_size(rect.center(), content));
                    ui.painter().rect_stroke(
                        rect,
                        radius,
                        if active { Stroke::new(2.0, p.accent_bright) } else { Stroke::new(1.0, p.border_accent) },
                        StrokeKind::Inside,
                    );
                    let center = Pos2::new(rect.right() - 12.0, rect.top() + 12.0);
                    let close = Rect::from_center_size(center, Vec2::splat(24.0));
                    let id = ui.scope_id().with(("remove_image", img.id));
                    let close = ui
                        .interact(close, id, Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fill = if close.hovered() || close.has_focus() {
                        p.destructive
                    } else {
                        Color32::from_black_alpha(190)
                    };
                    ui.painter().circle_filled(center, 9.0, fill);
                    paint_icon(ui, Icon::X, center, 12.0, Color32::WHITE);
                    close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Remove image"));
                    if tooltip(close, p, "Remove image", None).clicked() {
                        remove = Some(idx);
                    } else if resp.clicked() {
                        crate::media::preview_attachments(ui.ctx(), images, idx, field);
                    }
                    let copy = || crate::media::copy_image(ui.ctx(), &img.uri, Some(&img.png_bytes));
                    crate::media::image_menu(&resp, p, copy);
                    tooltip(resp, p, &label, None);
                }
            });
        });
    ui.add_space(10.0);
    if let Some(idx) = remove {
        images.remove(idx);
        ui.memory_mut(|m| m.request_focus(field));
    }
}

const THUMBNAIL_HEIGHT: f32 = 68.0;

/// Fit the whole image while keeping narrow thumbnails wide enough for both actions.
fn thumbnail_size(width: u32, height: u32) -> (Vec2, Vec2) {
    let source = Vec2::new(width.max(1) as f32, height.max(1) as f32);
    let scale = (132.0 / source.x).min(THUMBNAIL_HEIGHT / source.y);
    let content = (source * scale).round().max(Vec2::splat(1.0));
    (Vec2::new(content.x.max(48.0), THUMBNAIL_HEIGHT), content)
}

/// Takes a plain key press out of `events` when `wanted` accepts the modifiers it was pressed with.
pub fn take_key(events: &mut Vec<egui::Event>, key: Key, wanted: impl Fn(Modifiers) -> bool) -> bool {
    let before = events.len();
    events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && wanted(*modifiers)
        )
    });
    events.len() != before
}

/// Takes a press of Enter out of `events` when `wanted` accepts the modifiers it was pressed with.
/// Those of the whole frame may have changed since.
pub fn take_enter(events: &mut Vec<egui::Event>, wanted: impl Fn(Modifiers) -> bool) -> bool {
    take_key(events, Key::Enter, wanted)
}

pub fn cursor_char_index(ctx: &egui::Context, id: egui::Id) -> Option<usize> {
    egui::TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index.into())
}

/// Selects all of the `text` in the field `id`, which was already shown once.
pub fn select_all(ctx: &egui::Context, id: egui::Id, text: &str) {
    let mut edit = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let end = egui::text::CCursor::new(text.chars().count());
    edit.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::default(), end)));
    egui::TextEdit::store_state(ctx, id, edit);
}

pub fn set_cursor_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    if egui::TextEdit::load_state(ctx, id).is_some() {
        set_cursor(ctx, id, text.chars().count());
    }
}

/// Puts the cursor of a text field after `chars` characters.
pub fn set_cursor(ctx: &egui::Context, id: egui::Id, chars: usize) {
    let mut edit_state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let at = egui::text::CCursorRange::one(egui::text::CCursor::new(chars));
    edit_state.cursor.set_char_range(Some(at));
    edit_state.store(ctx, id);
}

fn cursor_on_first_line(text: &str, cursor: Option<usize>) -> bool {
    match (text.find('\n'), cursor) {
        (None, _) => true,
        (Some(nl_byte), Some(char_idx)) => char_idx <= text[..nl_byte].chars().count(),
        (Some(_), None) => text.is_empty(),
    }
}

fn cursor_on_last_line(text: &str, cursor: Option<usize>) -> bool {
    match (text.rfind('\n'), cursor) {
        (None, _) => true,
        (Some(nl_byte), Some(char_idx)) => char_idx > text[..nl_byte].chars().count(),
        (Some(_), None) => true,
    }
}

/// Steps through sent message history when ArrowUp/ArrowDown is pressed at the edge of the editor.
/// Returns `true` if the composer text was replaced from history.
fn handle_history_keys(
    ui: &mut Ui,
    state: &mut AppState,
    id: egui::Id,
    is_focused: bool,
    agent_id: &str,
) -> bool {
    if !is_focused {
        return false;
    }
    let has_arrow = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: Key::ArrowUp | Key::ArrowDown,
                    pressed: true,
                    ..
                }
            )
        })
    });
    if !has_arrow {
        return false;
    }
    let plain = |m: Modifiers| !(m.shift || m.command || m.alt);
    let cursor = cursor_char_index(ui.ctx(), id);
    let can_up = state.composer_text.is_empty()
        || state.history_cursor.is_some()
        || cursor_on_first_line(&state.composer_text, cursor);
    let can_down = state.history_cursor.is_some()
        && (state.composer_text.is_empty() || cursor_on_last_line(&state.composer_text, cursor));

    let up = can_up && ui.input_mut(|i| take_key(&mut i.events, Key::ArrowUp, plain));
    let down = !up && can_down && ui.input_mut(|i| take_key(&mut i.events, Key::ArrowDown, plain));
    if !up && !down {
        return false;
    }

    let history = state.composer_history_for(agent_id);
    if history.is_empty() {
        return false;
    }
    if up {
        let next_idx = match state.history_cursor {
            None => {
                state.history_saved_draft = state.composer_text.clone();
                history.len() - 1
            }
            Some(idx) => idx.saturating_sub(1),
        };
        state.history_cursor = Some(next_idx);
        state.composer_text = history[next_idx].clone();
        set_cursor_to_end(ui.ctx(), id, &state.composer_text);
        return true;
    }
    if down && let Some(idx) = state.history_cursor {
        if idx + 1 < history.len() {
            let next_idx = idx + 1;
            state.history_cursor = Some(next_idx);
            state.composer_text = history[next_idx].clone();
        } else {
            state.history_cursor = None;
            state.composer_text = std::mem::take(&mut state.history_saved_draft);
        }
        set_cursor_to_end(ui.ctx(), id, &state.composer_text);
        return true;
    }
    false
}

/// The message editor. Returns how to send the message if a send shortcut was pressed.
fn show_text(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    id: egui::Id,
    is_focused: bool,
    agent_id: &str,
    cwd: &str,
) -> Option<SendBehavior> {
    if is_focused {
        let completions = Completions { agent_id: Some(agent_id), cwd: Some(cwd) };
        completions.take_keys(ui, state, id, |s| &mut s.composer_text);
    }
    // The send shortcut. Shift+Enter never sends while Enter mode is active.
    let send = is_focused.then(|| take_send_keys(ui, &state.config)).flatten();
    let stepped_history = handle_history_keys(ui, state, id, is_focused, agent_id);
    // Without text these keys have nothing to do here, so they scroll the conversation.
    if is_focused && state.composer_text.is_empty() {
        if ui.input(|i| i.key_pressed(Key::Home)) {
            ScrollKey::End(-1.0).set(ui.ctx());
        } else if ui.input(|i| i.key_pressed(Key::End)) {
            ScrollKey::End(1.0).set(ui.ctx());
        }
    }
    let font = egui::FontId::proportional(state.config.content_font_size);
    let max_height = message_box_height(ui, font.size);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            restore_focus(ui.ctx(), id);
            let area = egui::ScrollArea::vertical().max_height(max_height);
            let bc_targets = state.broadcast_valid_targets();
            let hint: std::borrow::Cow<'_, str> = if state.broadcast.active && bc_targets.len() > 1 {
                format!("Send to {} tabs at once", bc_targets.len()).into()
            } else if state.viewing_provider_subagent.is_some() {
                "Message the main agent".into()
            } else if state.is_split()
                && let Some(entry) = state.agents.get(agent_id)
            {
                format!("Message {}", entry.snapshot.display_title()).into()
            } else {
                "Message the agent".into()
            };
            kept_scroll(ui, "composer", area, |ui, area| {
                area.show(ui, |ui| {
                    let to_end = std::mem::take(&mut state.cursor_to_end);
                    if to_end {
                        set_cursor_to_end(ui.ctx(), id, &state.composer_text);
                    }
                    let (resp, images) = message_editor_for_chat(
                        ui,
                        p,
                        &mut state.composer_text,
                        id,
                        font,
                        &hint,
                        2,
                        state.next_pasted_image_id,
                    );
                    if !images.is_empty() {
                        state.paste_images(images);
                    }
                    if to_end {
                        resp.scroll_to_me(Some(Align::BOTTOM));
                    }
                    if resp.changed() && !stepped_history {
                        state.history_cursor = None;
                    }
                    if state.focus_composer {
                        resp.request_focus();
                        state.focus_composer = false;
                    }
                })
            });
        });
    send
}

/// Voice dictation toggle button beside the send disc.
pub fn dictation_disc(
    ui: &Ui,
    state: &AppState,
    p: &Palette,
    center: Pos2,
    id: egui::Id,
) -> bool {
    let recording = state.dictation.is_recording();
    let transcribing = state.dictation.is_transcribing();
    if p.win2k && !transcribing {
        let label = if recording { "Finish dictation" } else { "Dictate" };
        let button = IconButton::new(Icon::MicVocal, label).shortcut("Ctrl+D").active(recording);
        return button.show_at(ui, p, center, id.with("dictate")).clicked();
    }
    let rect = Rect::from_center_size(center, Vec2::splat(DISC));
    let resp = ui.interact(rect, id.with("dictate"), Sense::click());

    if recording {
        let (pulse, energy) = if motion::is_calm() {
            (0.5, 0.0)
        } else {
            (0.5 + 0.5 * (ui.input(|i| i.time) * 5.0).sin() as f32, state.dictation.energy)
        };
        let halo_r = DISC * 0.5 + 3.0 + energy * 4.5 + pulse * 1.5;
        ui.painter().circle_filled(
            center,
            halo_r,
            p.destructive.gamma_multiply(0.18 + energy * 0.22),
        );
        let fill = if resp.hovered() || resp.has_focus() {
            p.destructive.lerp_to_gamma(Color32::WHITE, 0.12)
        } else {
            p.destructive
        };
        ui.painter().circle_filled(center, DISC * 0.5, fill);
        paint_icon(ui, Icon::MicVocal, center, 15.0, Color32::WHITE);
    } else if transcribing {
        ui.painter().circle_filled(center, DISC * 0.5, neutral_fill(p));
        paint_spinner(
            ui.painter(),
            center,
            7.0,
            p.accent_bright,
            ui.input(|i| i.time),
        );
    } else {
        let glow = motion::hover(resp.id, resp.hovered() || resp.has_focus());
        ui.painter().circle_filled(center, DISC * 0.5, hover_fill(p).gamma_multiply(glow));
        let tint = p.foreground_muted.lerp_to_gamma(p.foreground, glow);
        paint_icon(ui, Icon::MicVocal, center, 15.0, tint);
    }

    let (label, shortcut) = if recording {
        ("Finish dictation", Some("Ctrl+D"))
    } else if transcribing {
        ("Transcribing speech", None)
    } else {
        ("Dictate", Some("Ctrl+D"))
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !transcribing, label));
    tooltip(resp, p, label, shortcut).clicked() && !transcribing
}

/// What [`show_dictation_strip`] says before the first word where Enter ends the recording.
pub const LISTENING: &str = "Listening. Press Enter or Ctrl+D to insert the text.";

/// Live audio-reactive dictation status and partial transcript strip above a message field.
/// `listening` stands in it until the first word, and `escape` says whether Escape cancels it.
pub fn show_dictation_strip(ui: &mut Ui, state: &mut AppState, p: &Palette, listening: &str, escape: bool) {
    let recording = state.dictation.is_recording();
    let transcribing = state.dictation.is_transcribing();
    if !recording && !transcribing {
        return;
    }

    let mut finish = false;
    let mut cancel = false;
    let border = if recording && !p.win2k {
        p.destructive.gamma_multiply(0.45)
    } else {
        p.border_accent
    };
    let partial = state.dictation.partial_text.trim().to_owned();
    let bands = state.dictation.bands;
    let now = ui.input(|i| i.time);

    egui::Frame::new()
        .fill(p.surface1)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row_h = ui_row(24.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
            let cy = rect.center().y;

            // Left: 10 live audio-reactive mini bars (or spinner while transcribing).
            let bars_left = rect.left() + 2.0;
            let bars_w = 42.0;
            if recording {
                for i in 0..10usize {
                    let level = bands[(i * 2).min(bands.len() - 1)];
                    let sway = if motion::is_calm() { 0.0 } else { (now * 5.5 + i as f64 * 0.7).sin() as f32 };
                    let wave = 0.2 + 0.15 * sway.abs();
                    let h = (3.0 + (level * 15.0).max(wave * 4.0)).min(row_h - 4.0);
                    let x = bars_left + i as f32 * 4.0;
                    let bar_rect =
                        Rect::from_center_size(Pos2::new(x + 1.0, cy), Vec2::new(2.2, h));
                    let color = p.destructive.lerp_to_gamma(p.accent_bright, i as f32 / 9.0);
                    ui.painter().rect_filled(bar_rect, CornerRadius::same(2), color);
                }
            } else {
                paint_spinner(
                    ui.painter(),
                    Pos2::new(bars_left + 12.0, cy),
                    6.5,
                    p.accent_bright,
                    now,
                );
            }

            // Right: confirm (Enter) and cancel (Esc) controls.
            let mut right_x = rect.right() - 12.0;
            let id = ui.scope_id().with("dictation_strip");
            let mut stop = IconButton::new(Icon::X, "Cancel dictation").small();
            if escape {
                stop = stop.shortcut("Esc");
            }
            cancel |= stop.show_at(ui, p, Pos2::new(right_x, cy), id.with("cancel")).clicked();
            right_x -= 26.0;
            if recording {
                if IconButton::new(Icon::Check, "Insert dictation")
                    .small()
                    .accent(!p.win2k)
                    .shortcut("Enter")
                    .show_at(ui, p, Pos2::new(right_x, cy), id.with("finish"))
                    .clicked()
                {
                    finish = true;
                }
                right_x -= 26.0;
            }

            // Middle: live partial transcription or calm status text.
            let text_left = bars_left + bars_w + 6.0;
            let text_w = (right_x - text_left + 8.0).max(40.0);
            let (display, color) = if !partial.is_empty() {
                (partial.as_str(), p.foreground)
            } else if recording {
                (listening, p.foreground_muted)
            } else {
                ("Transcribing", p.foreground_muted)
            };
            paint_truncated_text(
                ui.painter(),
                text_left,
                cy,
                text_w,
                display,
                ui_font(Weight::Regular, 12.5),
                color,
            );
        });
    ui.add_space(6.0);

    let ctx = ui.ctx().clone();
    if cancel {
        state.cancel_dictation(&ctx);
    } else if finish {
        state.finish_dictation(&ctx);
    }
}

/// The round button that sends the message. `label` says what it does.
pub fn send_disc(
    ui: &Ui,
    p: &Palette,
    center: Pos2,
    id: egui::Id,
    label: &str,
    keys: &str,
    enabled: bool,
) -> bool {
    send_action_disc(ui, p, center, id, (Icon::ArrowUp, label), keys, enabled)
}

fn send_action_disc(
    ui: &Ui,
    p: &Palette,
    center: Pos2,
    id: egui::Id,
    (icon, label): (Icon, &str),
    keys: &str,
    enabled: bool,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(DISC));
    let resp = ui.interact(rect, id.with("send"), Sense::click());
    if p.win2k {
        paint_push_button(ui, rect, &resp, enabled, Win2kIcon::Send);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        return tooltip(resp, p, label, Some(keys)).clicked() && enabled;
    }
    let glow = motion::hover(resp.id, resp.hovered() || resp.has_focus());
    let ready = flow::presence(resp.id.with("ready"), enabled);
    let accent = p.accent.lerp_to_gamma(p.accent_hover, glow);
    let fill = neutral_fill(p).lerp_to_gamma(accent, ready);
    let tint = p.foreground_extra_muted.lerp_to_gamma(p.on_accent(accent), ready);
    motion::pressable(ui, &resp, || {
        if let Some(g) = p.glass {
            super::glass::paint_glass_orb(ui.painter(), center, DISC * 0.5, fill, g, glow.max(ready * 0.4));
        } else {
            ui.painter().circle_filled(center, DISC * 0.5, fill);
        }
        paint_icon(ui, icon, center, 16.0, tint);
    });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    tooltip(resp, p, label, Some(keys)).clicked() && enabled
}

/// Paints a raised button with an icon, which is faint while the button does nothing.
fn paint_push_button(ui: &Ui, rect: Rect, resp: &egui::Response, enabled: bool, icon: Win2kIcon) {
    let held = enabled && resp.is_pointer_button_down_on() && resp.hovered();
    let edge = if held { Edge::Pressed } else { Edge::Raised };
    win2k::paint_bevel(ui.painter(), rect, win2k::FACE, edge);
    let shift = if held { win2k::line(ui.pixels_per_point()) } else { 0.0 };
    let alpha = if enabled { 255 } else { 90 };
    paint_win2k_icon(ui.painter(), icon, rect.center() + Vec2::splat(shift), 16.0, alpha);
    if resp.has_focus() {
        win2k::paint_focus(ui.painter(), rect.shrink(4.0), Color32::BLACK);
    }
}

fn stop_disc(ui: &Ui, p: &Palette, center: Pos2, id: egui::Id) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(DISC));
    let resp = ui.interact(rect, id.with("stop"), Sense::click());
    if p.win2k {
        paint_push_button(ui, rect, &resp, true, Win2kIcon::Stop);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Stop"));
        return tooltip(resp, p, "Stop", Some("Esc")).clicked();
    }
    let glow = motion::hover(resp.id, resp.hovered() || resp.has_focus());
    let fill = p.surface3.lerp_to_gamma(p.destructive, glow);
    let tint = p.foreground.lerp_to_gamma(Color32::WHITE, glow);
    motion::pressable(ui, &resp, || {
        if let Some(g) = p.glass {
            super::glass::paint_glass_orb(ui.painter(), center, DISC * 0.5, fill, g, glow);
        } else {
            ui.painter().circle_filled(center, DISC * 0.5, fill);
        }
        let square = Rect::from_center_size(center, Vec2::splat(10.0));
        ui.painter().rect_filled(square, CornerRadius::same(2), tint);
    });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Stop"));
    tooltip(resp, p, "Stop", Some("Esc")).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::daybreak_state;

    #[test]
    fn daybreak_pill_never_offers_to_enable_an_unconfirmed_session() {
        let mut agent = crate::protocol::AgentSnapshot::default();
        agent.metadata.insert(crate::plugins::DAYBREAK_PENDING_KEY.into(), json!(true));
        agent.metadata.insert(crate::plugins::DAYBREAK_ERROR_KEY.into(), json!("Sign in again"));
        for requested in [false, true] {
            agent.metadata.insert(crate::plugins::DAYBREAK_KEY.into(), json!(requested));
            let db = daybreak_state(&agent);
            assert_eq!(daybreak_status(Some(db)), "Daybreak unavailable");
            assert!(!db.eligible());
            assert!(!db.enabled());
            assert_eq!(db.can_toggle(), requested);
        }
    }

    #[test]
    fn daybreak_colors_use_palette_blue_vs_red_and_warning_across_all_themes() {
        for kind in crate::theme::ThemeKind::ALL {
            let p = crate::theme::Palette::for_theme(kind);
            let on = DaybreakState { requested: true, blocked: None, pending: false, error: None };
            let off = DaybreakState { requested: false, blocked: None, pending: false, error: None };
            let pending = DaybreakState { requested: true, blocked: None, pending: true, error: None };
            let err = DaybreakState { requested: false, blocked: None, pending: false, error: Some("unconfirmed") };

            let c_on = daybreak_colors(&p, on);
            let c_off = daybreak_colors(&p, off);
            let c_pending = daybreak_colors(&p, pending);
            let c_err = daybreak_colors(&p, err);

            assert_eq!(c_on.dot, Tone::Info.fill(&p), "{kind:?} ON dot must use Info blue");
            assert_eq!(c_on.text, Tone::Info.color(&p), "{kind:?} ON text must use Info blue");
            assert_eq!(c_off.dot, Tone::Danger.fill(&p), "{kind:?} OFF dot must use Danger red");
            assert_eq!(c_off.text, Tone::Danger.color(&p), "{kind:?} OFF text must use Danger red");
            assert_ne!(c_on.dot, c_off.dot, "{kind:?} ON and OFF indicators must differ");
            assert_eq!(c_pending.dot, Tone::Warning.fill(&p), "{kind:?} pending dot must use Warning");
            assert_eq!(c_err.dot, Tone::Warning.fill(&p), "{kind:?} error dot must use Warning");
        }
    }

    #[test]
    fn mode_menu_hides_daybreak_when_plugin_absent_or_non_codex() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let modes = vec![
            AgentMode { id: "default".into(), label: "Default".into(), description: None, is_unattended: false },
            AgentMode { id: "plan".into(), label: "Plan".into(), description: None, is_unattended: false },
        ];
        let hidden_cases = [
            ("codex", None),
            (
                "claude",
                Some(DaybreakState { requested: true, blocked: None, pending: false, error: None }),
            ),
            (
                "claude",
                Some(DaybreakState {
                    requested: false,
                    blocked: Some("Daybreak requires a confirmed hardware-key sign-in for this session."),
                    pending: false,
                    error: None,
                }),
            ),
        ];
        let empty_options = serde_json::Map::new();
        for (provider, daybreak) in hidden_cases {
            let settings = AgentSettings {
                provider,
                live_provider: provider,
                providers: &[],
                can_switch: false,
                staged: false,
                entry: None,
                model: None,
                thinking: None,
                modes: &modes,
                mode: Some("default"),
                option_controls: &[],
                option_values: &empty_options,
                accounts: &[],
                account: None,
                subscriptions: &Default::default(),
                route: None,
                refreshing_usage: false,
                session_metrics: &[],
                follows_default: true,
                daybreak,
                aot_selects: &[],
            };
            let mut toggle = None;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(240.0);
                composer_mode_menu(ui, &state.palette, &settings, "", &mut toggle);
            });
            output.textures_delta.clear();
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            let has_separator = output
                .shapes
                .iter()
                .any(|item| matches!(&item.shape, egui::Shape::LineSegment { .. }));
            assert!(!has_separator, "unexpected separator for provider={provider}, daybreak={daybreak:?}");
            assert!(
                texts.iter().all(|t| !t.contains("Daybreak")),
                "Daybreak row must be hidden for provider={provider}, daybreak={daybreak:?}, got {texts:?}"
            );
            assert_eq!(toggle, None);
        }
    }

    #[test]
    fn mode_menu_shows_non_interactive_daybreak_unavailable_row_with_reason_tooltip() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let p = &state.palette;
        let modes = vec![
            AgentMode { id: "default".into(), label: "Default".into(), description: None, is_unattended: false },
            AgentMode { id: "plan".into(), label: "Plan".into(), description: None, is_unattended: false },
        ];
        let empty_options = serde_json::Map::new();
        let blocked_cases = [
            DaybreakState {
                requested: false,
                blocked: Some("Daybreak requires a confirmed hardware-key sign-in for this session."),
                pending: false,
                error: None,
            },
            DaybreakState {
                requested: true,
                blocked: Some("This model does not support Daybreak."),
                pending: true,
                error: Some("Sign in again"),
            },
        ];
        for (idx, db) in blocked_cases.into_iter().enumerate() {
            let base_time = (idx as f64 + 1.0) * 10.0;
            let reason = db.blocked.unwrap();
            let settings = AgentSettings {
                provider: "codex",
                live_provider: "codex",
                providers: &[],
                can_switch: false,
                staged: false,
                entry: None,
                model: None,
                thinking: None,
                modes: &modes,
                mode: Some("default"),
                option_controls: &[],
                option_values: &empty_options,
                accounts: &[],
                account: None,
                subscriptions: &Default::default(),
                route: None,
                refreshing_usage: false,
                session_metrics: &[],
                follows_default: true,
                daybreak: Some(db),
                aot_selects: &[],
            };
            let mut toggle = None;
            let mut row_center = Pos2::ZERO;
            let mut out0 = ctx.run_ui(
                egui::RawInput {
                    time: Some(base_time),
                    events: vec![egui::Event::PointerMoved(Pos2::new(1.0, 1.0))],
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(240.0);
                    composer_mode_menu(ui, p, &settings, "", &mut toggle);
                    row_center = Pos2::new(120.0, ui.min_rect().bottom() - menu_row_height() * 0.5);
                },
            );
            out0.textures_delta.clear();
            let texts0: Vec<_> = out0
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            assert!(
                texts0.iter().any(|t| t == "Daybreak unavailable"),
                "expected 'Daybreak unavailable' row, got {texts0:?}"
            );
            // Non-interactive: no toggle knob circles painted.
            assert!(
                out0.shapes.iter().all(|item| !matches!(&item.shape, egui::Shape::Circle(_))),
                "unavailable row must not render a toggle switch or status dot"
            );

            // Move pointer over the row, hold still past tooltip_delay, and run the paint pass.
            let hover_start = egui::RawInput {
                time: Some(base_time + 0.1),
                events: vec![egui::Event::PointerMoved(row_center)],
                ..Default::default()
            };
            let mut out1 = ctx.run_ui(hover_start, |ui| {
                ui.set_width(240.0);
                composer_mode_menu(ui, p, &settings, "", &mut toggle);
            });
            out1.textures_delta.clear();
            let mut out2 = ctx.run_ui(
                egui::RawInput { time: Some(base_time + 2.0), ..Default::default() },
                |ui| {
                    ui.set_width(240.0);
                    composer_mode_menu(ui, p, &settings, "", &mut toggle);
                },
            );
            out2.textures_delta.clear();
            let mut out3 = ctx.run_ui(
                egui::RawInput { time: Some(base_time + 2.1), ..Default::default() },
                |ui| {
                    ui.set_width(240.0);
                    composer_mode_menu(ui, p, &settings, "", &mut toggle);
                },
            );
            out3.textures_delta.clear();
            let hover_texts: Vec<_> = out2
                .shapes
                .iter()
                .chain(&out3.shapes)
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            assert!(
                hover_texts.iter().any(|t| t.contains(reason)),
                "hover tooltip must explain '{reason}', got {hover_texts:?}"
            );

            // Clicking the unavailable row must NOT toggle Daybreak.
            for pressed in [true, false] {
                let click = egui::RawInput {
                    time: Some(base_time + 2.1),
                    events: vec![
                        egui::Event::PointerMoved(row_center),
                        egui::Event::PointerButton {
                            pos: row_center,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let mut out_click = ctx.run_ui(click, |ui| {
                    ui.set_width(240.0);
                    composer_mode_menu(ui, p, &settings, "", &mut toggle);
                });
                out_click.textures_delta.clear();
            }
            assert_eq!(toggle, None, "clicking unavailable row must not toggle Daybreak");
        }
    }

    #[test]
    fn mode_menu_renders_interactive_daybreak_toggle_with_blue_vs_red_indicator() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let p = &state.palette;
        let modes = vec![AgentMode { id: "default".into(), label: "Default".into(), description: None, is_unattended: false }];

        let empty_options = serde_json::Map::new();
        let run_case = |db: DaybreakState<'_>, click: bool| {
            let settings = AgentSettings {
                provider: "codex",
                live_provider: "codex",
                providers: &[],
                can_switch: false,
                staged: false,
                entry: None,
                model: None,
                thinking: None,
                modes: &modes,
                mode: Some("default"),
                option_controls: &[],
                option_values: &empty_options,
                accounts: &[],
                account: None,
                subscriptions: &Default::default(),
                route: None,
                refreshing_usage: false,
                session_metrics: &[],
                follows_default: true,
                daybreak: Some(db),
                aot_selects: &[],
            };
            // First pass measures layout and finds the Daybreak row center.
            let mut toggle = None;
            let mut row_center = Pos2::ZERO;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(240.0);
                composer_mode_menu(ui, p, &settings, "", &mut toggle);
                row_center = Pos2::new(120.0, ui.min_rect().bottom() - menu_row_height() * 0.5);
            });
            output.textures_delta.clear();
            if !click {
                return (output.shapes, toggle);
            }
            // Simulate mouse press then release on the Daybreak row.
            let press = egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(row_center),
                    egui::Event::PointerButton {
                        pos: row_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let mut out1 = ctx.run_ui(press, |ui| {
                ui.set_width(240.0);
                composer_mode_menu(ui, p, &settings, "", &mut toggle);
            });
            out1.textures_delta.clear();
            let release = egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(row_center),
                    egui::Event::PointerButton {
                        pos: row_center,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let mut out2 = ctx.run_ui(release, |ui| {
                ui.set_width(240.0);
                composer_mode_menu(ui, p, &settings, "", &mut toggle);
            });
            out2.textures_delta.clear();
            (out2.shapes, toggle)
        };

        let has_circle_color = |shapes: &[egui::epaint::ClippedShape], color: Color32| {
            shapes
                .iter()
                .any(|item| matches!(&item.shape, egui::Shape::Circle(c) if c.fill == color))
        };
        let texts_of = |shapes: &[egui::epaint::ClippedShape]| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        // Daybreak ON -> Blue dot/track, "Daybreak on", clicking requests false.
        let on = DaybreakState { requested: true, blocked: None, pending: false, error: None };
        let (shapes_on, toggle_on) = run_case(on, true);
        assert!(texts_of(&shapes_on).iter().any(|t| t == "Daybreak on"));
        assert!(has_circle_color(&shapes_on, Tone::Info.fill(p)), "ON row must paint Info blue dot");
        assert_eq!(toggle_on, Some(false));

        // Daybreak OFF -> Red dot/track, "Daybreak off", clicking requests true.
        let off = DaybreakState { requested: false, blocked: None, pending: false, error: None };
        let (shapes_off, toggle_off) = run_case(off, true);
        assert!(texts_of(&shapes_off).iter().any(|t| t == "Daybreak off"));
        assert!(has_circle_color(&shapes_off, Tone::Danger.fill(p)), "OFF row must paint Danger red dot");
        assert_eq!(toggle_off, Some(true));

        // Pending and error states -> Warning indicator + clear labels.
        let pending = DaybreakState { requested: true, blocked: None, pending: true, error: None };
        let (shapes_pending, _) = run_case(pending, false);
        assert!(texts_of(&shapes_pending).iter().any(|t| t == "Daybreak (next turn)"));
        assert!(has_circle_color(&shapes_pending, Tone::Warning.fill(p)));

        let err = DaybreakState { requested: false, blocked: None, pending: false, error: Some("err") };
        let (shapes_err, _) = run_case(err, false);
        assert!(texts_of(&shapes_err).iter().any(|t| t == "Daybreak (unconfirmed)"));
        assert!(has_circle_color(&shapes_err, Tone::Warning.fill(p)));
    }

    #[test]
    fn composer_settings_hides_daybreak_pill_when_ineligible_and_shows_blue_vs_red_when_eligible() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let p = &state.palette;
        let modes = vec![AgentMode { id: "default".into(), label: "Default".into(), description: None, is_unattended: false }];

        let empty_options = serde_json::Map::new();
        let render_bar = |daybreak: Option<DaybreakState<'_>>| {
            let settings = AgentSettings {
                provider: "codex",
                live_provider: "codex",
                providers: &[],
                can_switch: false,
                staged: false,
                entry: None,
                model: Some("gpt-5.3-codex"),
                thinking: None,
                modes: &modes,
                mode: Some("default"),
                option_controls: &[],
                option_values: &empty_options,
                accounts: &[],
                account: None,
                subscriptions: &Default::default(),
                route: None,
                refreshing_usage: false,
                session_metrics: &[],
                follows_default: true,
                daybreak,
                aot_selects: &[],
            };
            let mut new_provider = None;
            let mut new_model = None;
            let mut new_thinking = None;
            let mut new_mode = None;
            let mut new_option = None;
            let mut new_account = None;
            let mut toggle_daybreak = None;
            let mut refresh_usage = false;
            let mut aot_event = None;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(720.0);
                ui.horizontal(|ui| {
                    show_agent_settings(
                        ui,
                        p,
                        &settings,
                        &mut new_provider,
                        &mut new_model,
                        &mut new_thinking,
                        &mut new_mode,
                        &mut new_option,
                        &mut new_account,
                        &mut toggle_daybreak,
                        &mut refresh_usage,
                        &mut aot_event,
                    );
                });
            });
            output.textures_delta.clear();
            output.shapes
        };

        let texts_of = |shapes: &[egui::epaint::ClippedShape]| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };
        let has_circle_color = |shapes: &[egui::epaint::ClippedShape], color: Color32| {
            shapes
                .iter()
                .any(|item| matches!(&item.shape, egui::Shape::Circle(c) if c.fill == color))
        };

        // Ineligible / absent -> no Daybreak pill in the composer bar.
        assert!(texts_of(&render_bar(None)).iter().all(|t| !t.contains("Daybreak")));
        let blocked = DaybreakState {
            requested: true,
            blocked: Some("Daybreak requires a confirmed hardware-key sign-in for this session."),
            pending: false,
            error: None,
        };
        assert!(texts_of(&render_bar(Some(blocked))).iter().all(|t| !t.contains("Daybreak")));

        // Eligible ON -> Blue pill with "Daybreak on".
        let on = DaybreakState { requested: true, blocked: None, pending: false, error: None };
        let shapes_on = render_bar(Some(on));
        assert!(texts_of(&shapes_on).iter().any(|t| t == "Daybreak on"));
        assert!(has_circle_color(&shapes_on, Tone::Info.fill(p)));

        // Eligible OFF -> Red pill with "Daybreak off".
        let off = DaybreakState { requested: false, blocked: None, pending: false, error: None };
        let shapes_off = render_bar(Some(off));
        assert!(texts_of(&shapes_off).iter().any(|t| t == "Daybreak off"));
        assert!(has_circle_color(&shapes_off, Tone::Danger.fill(p)));
    }

    #[test]
    fn account_usage_uses_the_longest_label_that_fits_the_row() {
        let mut widths = [60.0, 40.0, 70.0];
        assert!(!use_wider_pill(&mut widths, 2, 100.0, 350.0, 2.0));
        assert_eq!(widths, [60.0, 40.0, 70.0]);
        shrink_to_fit(&mut widths, 250.0, 2.0);
        assert_eq!(widths[2], 0.0);
        let mut widths = [60.0, 40.0, 70.0];
        assert!(use_wider_pill(&mut widths, 2, 100.0, 360.0, 2.0));
        assert_eq!(widths, [60.0, 40.0, 100.0]);
    }

    #[test]
    fn a_conversation_takes_its_share_of_the_view() {
        let widths = |avail_w| ContentWidthPreset::ALL.map(|preset| column_width(preset, avail_w));
        assert_eq!(widths(2000.0), [900.0, 1200.0, 1600.0, 1968.0]);
        assert_eq!(widths(1000.0), [560.0, 600.0, 800.0, 968.0]);
        assert_eq!(widths(400.0), [368.0; 4]);
        // The start of the text stays in view in a pane of any width.
        for avail_w in [60.0, 120.0, 175.0, 215.0, 240.0] {
            for preset in ContentWidthPreset::ALL {
                let (left, width) = conversation_column(preset, avail_w, false);
                assert!(left >= 8.0 && left + width <= avail_w - 8.0, "{avail_w}: {left}, {width}");
            }
        }
    }

    #[test]
    fn a_conversation_makes_room_for_the_overview_card() {
        let columns = |avail_w| ContentWidthPreset::ALL.map(|preset| conversation_column(preset, avail_w, true));
        let rail = crate::ui::turn_rail::MARGIN;
        for avail_w in [900.0, 1152.0, 1632.0, 2400.0] {
            for (left, width) in columns(avail_w) {
                assert!(left + width <= avail_w - overview::space(), "{avail_w}: {left}, {width}");
                assert!(left >= rail && width >= LEAST, "{avail_w}: {left}, {width}");
            }
        }
        assert_eq!(columns(2400.0)[1], (480.0, 1440.0), "the middle is free");
        assert_eq!(columns(1152.0)[1], (165.0, 691.0));
        assert_eq!(columns(1152.0)[3], (rail, 816.0));
        for preset in ContentWidthPreset::ALL {
            let alone = conversation_column(preset, 1152.0, false);
            assert_eq!(alone.1, column_width(preset, 1152.0));
            // The card covers a conversation that has no width to give.
            assert_eq!(conversation_column(preset, 800.0, true), conversation_column(preset, 800.0, false));
        }
    }

    #[test]
    fn pills_keep_their_text_when_the_row_fits() {
        let mut widths = [60.0, 40.0, 70.0];
        shrink_to_fit(&mut widths, 500.0, 2.0);
        assert_eq!(widths, [60.0, 40.0, 70.0]);
    }

    #[test]
    fn pills_lose_text_from_the_end_before_the_model_is_cut() {
        let mut widths = [60.0, 40.0, 70.0];
        shrink_to_fit(&mut widths, 250.0, 2.0);
        assert_eq!(widths, [60.0, 40.0, 0.0]);

        let mut widths = [60.0, 40.0, 70.0];
        shrink_to_fit(&mut widths, 170.0, 2.0);
        assert_eq!(widths, [54.0, 0.0, 0.0]);

        let mut widths = [60.0, 40.0, 70.0];
        shrink_to_fit(&mut widths, 150.0, 2.0);
        assert_eq!(widths, [0.0, 0.0, 0.0], "a few letters of the model say nothing");
    }

    #[test]
    fn thumbnails_show_the_whole_image_even_for_extreme_aspect_ratios() {
        assert_eq!(thumbnail_size(1600, 900), (Vec2::new(121.0, 68.0), Vec2::new(121.0, 68.0)));
        assert_eq!(thumbnail_size(100, 1000), (Vec2::new(48.0, 68.0), Vec2::new(7.0, 68.0)));
        assert_eq!(thumbnail_size(1000, 100), (Vec2::new(132.0, 68.0), Vec2::new(132.0, 13.0)));
    }

    #[test]
    fn enter_counts_with_the_modifiers_it_was_pressed_with() {
        let press = |modifiers| egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let plain = |m: Modifiers| !(m.shift || m.command || m.alt);
        let mut events = vec![press(Modifiers::SHIFT)];
        assert!(!take_enter(&mut events, plain));
        assert_eq!(events.len(), 1);
        events.push(press(Modifiers::NONE));
        assert!(take_enter(&mut events, plain));
        assert_eq!(events, [press(Modifiers::SHIFT)]);
    }

    #[test]
    fn ctrl_enter_does_the_other_thing_where_enter_sends() {
        let press = |modifiers, config: &AppConfig| {
            let key = egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers };
            let input = egui::RawInput { events: vec![key], ..Default::default() };
            let mut sent = None;
            let output = egui::Context::default().run_ui(input, |ui| sent = take_send_keys(ui, config));
            output.drop_without_applying_deltas();
            sent
        };
        let mut config = AppConfig::default();
        assert_eq!(press(Modifiers::NONE, &config), Some(SendBehavior::Steer));
        assert_eq!(press(Modifiers::CTRL | Modifiers::COMMAND, &config), Some(SendBehavior::Queue));
        assert_eq!(press(Modifiers::SHIFT, &config), None);
        config.send_behavior = SendBehavior::Queue;
        assert_eq!(press(Modifiers::CTRL | Modifiers::COMMAND, &config), Some(SendBehavior::Steer));
        config.send_shortcut = SendShortcut::ModEnter;
        assert_eq!(press(Modifiers::CTRL | Modifiers::COMMAND, &config), Some(SendBehavior::Queue));
        assert_eq!(press(Modifiers::NONE, &config), None);
    }

    #[test]
    fn history_edge_detection_respects_multiline_cursor() {
        assert!(cursor_on_first_line("single line", Some(5)));
        assert!(cursor_on_last_line("single line", Some(5)));
        assert!(cursor_on_first_line("first\nsecond", Some(3)));
        assert!(!cursor_on_first_line("first\nsecond", Some(7)));
        assert!(!cursor_on_last_line("first\nsecond", Some(3)));
        assert!(cursor_on_last_line("first\nsecond", Some(7)));
    }

    #[test]
    fn aot_composer_items_deduplicate_same_id_and_surface_selected_detail() {
        use crate::plugin_aot::AotPluginOutput;

        let select_node = json!({
            "kind": "vstack",
            "children": [{
                "kind": "select",
                "label": "ChatGPT account",
                "value": "codex-main",
                "display": "Work · 50%",
                "icon": "CircleUserRound",
                "options": [{
                    "value": "codex-main",
                    "label": "Work",
                    "detail": "Weekly 50% (resets 3d)",
                    "actionId": "p_1"
                }],
                "disabled": false
            }]
        });
        let pill_node = json!({
            "kind": "pill",
            "icon": "provider:codex",
            "label": "Work · 50%",
            "tooltip": "ChatGPT account: Work",
            "actionId": "p_2",
            "disabled": false
        });
        let out: AotPluginOutput = serde_json::from_value(json!({
            "composerItems": [
                { "id": "account", "title": "Composer", "tree": select_node },
                { "id": "account", "title": "Account", "tree": pill_node }
            ]
        }))
        .expect("valid AotPluginOutput");
        let (selects, pills) =
            partition_aot_composer_items(std::iter::once(("paseo-subscriptions", &out)));
        assert_eq!(selects.len(), 1);
        assert!(pills.is_empty(), "same-id pill should be suppressed when select renders");
        let sel = selects[0].2.as_select().expect("select");
        assert_eq!(sel.shown, "Work · 50%");
        assert_eq!(aot_select_tooltip(&sel), "ChatGPT account · Weekly 50% (resets 3d)");
        assert_eq!(parse_trailing_percent("Work · 85%"), Some(85.0));
        assert_eq!(parse_trailing_percent("Work"), None);
        assert_eq!(
            parse_max_percent("5-hour 42% (resets 2h13m) · Weekly 88% (resets 3d11h)"),
            Some(88.0)
        );
        assert_eq!(parse_max_percent("No usage data"), None);

        // Duplicate non-select items with the same id also collapse to one pill.
        let dup_non_select: AotPluginOutput = serde_json::from_value(json!({
            "composerItems": [
                { "id": "account", "title": "Composer", "tree": pill_node },
                { "id": "account", "title": "Account", "tree": pill_node }
            ]
        }))
        .expect("valid AotPluginOutput");
        let (selects, pills) =
            partition_aot_composer_items(std::iter::once(("paseo-subscriptions", &dup_non_select)));
        assert!(selects.is_empty());
        assert_eq!(pills.len(), 1);
    }

    #[test]
    fn usage_panel_groups_antigravity_pools_and_formats_labels() {
        let account: SubscriptionAccount = serde_json::from_value(json!({
            "id": "agy-1",
            "family": "antigravity",
            "label": "Personal",
            "usage": {
                "windows": [
                    {"id": "agy-claude-and-gpt-weekly", "label": "Claude and GPT · Weekly", "usedPercent": 100.0},
                    {"id": "agy-claude-and-gpt-5h", "label": "Claude and GPT · 5-hour", "usedPercent": 0.0},
                    {"id": "agy-gemini-models-weekly", "label": "Gemini Models · Weekly", "usedPercent": 33.0},
                    {"id": "agy-gemini-models-5h", "label": "Gemini Models · 5-hour", "usedPercent": 1.0}
                ]
            }
        }))
        .unwrap();

        let groups = group_usage_windows(&account);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, Some("Gemini models"));
        assert_eq!(
            groups[0].1.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>(),
            vec!["5h limit", "Weekly limit"]
        );
        assert_eq!(groups[1].0, Some("Claude and GPT models"));
        assert_eq!(
            groups[1].1.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>(),
            vec!["5h limit", "Weekly limit"]
        );

        let claude: SubscriptionAccount = serde_json::from_value(json!({
            "id": "cl-1",
            "family": "claude",
            "label": "Work",
            "usage": {
                "windows": [
                    {"id": "weekly", "label": "Weekly", "usedPercent": 61.0},
                    {"id": "five_hour", "label": "5-hour", "usedPercent": 42.0}
                ]
            }
        }))
        .unwrap();
        let claude_groups = group_usage_windows(&claude);
        assert_eq!(claude_groups.len(), 1);
        assert_eq!(claude_groups[0].0, None);
        assert_eq!(
            claude_groups[0].1.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>(),
            vec!["5h limit", "Weekly limit"]
        );

        let p = crate::theme::Palette::for_theme(crate::theme::ThemeKind::Antigravity);
        assert_eq!(quota_gauge(&p, 0.0), (0.0, p.meter()));
        assert_eq!(quota_gauge(&p, 75.0), (0.75, Tone::Warning.fill(&p)));
        assert_eq!(quota_gauge(&p, 92.0), (0.92, Tone::Danger.fill(&p)));
        assert_eq!(quota_gauge(&p, 100.0), (1.0, Tone::Danger.fill(&p)));
        let signed_out: SubscriptionAccount = serde_json::from_value(serde_json::json!({
            "id": "a", "family": "claude", "status": "signed_out",
            "usage": { "windows": [{ "id": "7d", "label": "Weekly", "usedPercent": 45 }] }
        }))
        .unwrap();
        assert_eq!(account_gauge(&p, &signed_out), Some((0.0, p.meter())));
    }

    #[test]
    fn composer_provider_menu_puts_cloud_providers_below_a_line_and_names_grok_build() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let entry = |provider: &str, label: &str| ProviderSnapshotEntry {
            provider: provider.into(),
            label: Some(label.into()),
            ..Default::default()
        };
        let providers = vec![
            entry("claude", "Claude"),
            entry("antigravity-cloud", "Antigravity Cloud"),
            entry("grok-cloud", "Grok Build Cloud"),
            entry("grok", "Grok"),
        ];
        let settings = AgentSettings {
            provider: "claude",
            live_provider: "claude",
            providers: &providers,
            can_switch: true,
            staged: false,
            entry: providers.first(),
            model: None,
            thinking: None,
            modes: &[],
            mode: None,
            option_controls: &[],
            option_values: &serde_json::Map::new(),
            accounts: &[],
            account: None,
            subscriptions: &Default::default(),
            route: None,
            refreshing_usage: false,
            session_metrics: &[],
            follows_default: false,
            daybreak: None,
            aot_selects: &[],
        };
        let mut output = ctx.run_ui(Default::default(), |ui| {
            composer_provider_menu(ui, &state.palette, &settings);
        });
        output.textures_delta.clear();
        let mut rows: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some((text.pos.y, text.galley.text().to_owned())),
                egui::Shape::LineSegment { points, .. } => Some((points[0].y, "-".to_owned())),
                _ => None,
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rows: Vec<_> = rows.into_iter().map(|(_, text)| text).collect();
        assert_eq!(rows, ["Claude", "Grok Build", "-", "Antigravity Cloud", "Grok Build Cloud"]);
    }

    #[test]
    fn sortie_and_cua_pills_hide_when_idle_and_show_when_actively_used() {
        use crate::cua::{CuaStatus, EffectiveTarget, PrivateDesktopState};
        use crate::plugins::PluginListItem;
        use crate::state::ConnectionState;

        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.config.experimental_aot_plugins = true;
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("agent-0".into());
        state.show_right_explorer = false;
        state.focus_mode = false;
        state.explorer.active_tab = ExplorerTab::Files;
        state.plugins.push(PluginListItem {
            id: "sortie".into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        state.plugins.push(PluginListItem {
            id: crate::cua::PLUGIN.into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });

        let render_pills = |state: &AppState| -> Vec<String> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 200.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| {
                    show_status_pills(ui, state, &state.palette, "agent-0", false);
                });
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        // Both plugins are installed and accessible in Explorer, but idle: both pills stay hidden.
        assert!(state.sortie_available());
        assert!(state.cua_available());
        assert!(!state.show_sortie_composer_pill());
        assert!(!state.show_cua_composer_pill());
        let idle_texts = render_pills(&state);
        assert!(!idle_texts.iter().any(|t| t.starts_with("Sortie")), "{idle_texts:?}");
        assert!(!idle_texts.iter().any(|t| t.starts_with("Computer Use")), "{idle_texts:?}");

        // Sortie with 0 running or running in another workspace stays hidden.
        state.set_sortie_running(Some(("ws-1".into(), 0)));
        assert!(!state.show_sortie_composer_pill());
        state.set_sortie_running(Some(("ws-other".into(), 3)));
        assert!(!state.show_sortie_composer_pill());

        // Sortie with running sessions in this workspace shows the pill.
        state.set_sortie_running(Some(("ws-1".into(), 2)));
        assert!(state.show_sortie_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Sortie · 2 running"));

        // Sortie with 0 running shows while its Explorer tab is open, and hides in focus mode.
        state.set_sortie_running(None);
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Sortie;
        assert!(state.show_sortie_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Sortie"));
        state.focus_mode = true;
        assert!(!state.show_sortie_composer_pill());
        state.focus_mode = false;
        state.show_right_explorer = false;
        state.explorer.active_tab = ExplorerTab::Files;

        // Computer Use with idle/off status stays hidden even if local driver binary is available.
        let mut status = CuaStatus::default();
        status.workspace_id = Some("ws-1".into());
        status.agent_id = Some("agent-0".into());
        status.local.available = true;
        status.resolution.effective = EffectiveTarget::Off;
        status.private_desktop.state = PrivateDesktopState::Stopped;
        state.cua.status = Some(status.clone());
        assert!(!state.show_cua_composer_pill());
        assert!(!render_pills(&state).iter().any(|t| t.starts_with("Computer Use")));

        // Active status for a different workspace or agent stays hidden.
        let mut other_ws = status.clone();
        other_ws.workspace_id = Some("ws-other".into());
        other_ws.resolution.effective = EffectiveTarget::ThisComputer;
        state.cua.status = Some(other_ws);
        assert!(!state.show_cua_composer_pill());

        let mut other_agent = status.clone();
        other_agent.agent_id = Some("agent-other".into());
        other_agent.resolution.effective = EffectiveTarget::ThisComputer;
        state.cua.status = Some(other_agent);
        assert!(!state.show_cua_composer_pill());

        // Active via effective target (Local / Desktop), takeover pause, running driver/desktop,
        // pending call, open Explorer tab, or open split pane all show the pill.
        let mut local_active = status.clone();
        local_active.resolution.effective = EffectiveTarget::ThisComputer;
        state.cua.status = Some(local_active);
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use · Local"));

        let mut desktop_active = status.clone();
        desktop_active.resolution.effective = EffectiveTarget::PrivateDesktop;
        state.cua.status = Some(desktop_active);
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use · Desktop"));

        let mut paused = status.clone();
        paused.takeover.paused = true;
        state.cua.status = Some(paused);
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use · Paused"));

        let mut local_running = status.clone();
        local_running.local.running = true;
        state.cua.status = Some(local_running);
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use"));

        let mut desktop_running = status.clone();
        desktop_running.private_desktop.state = PrivateDesktopState::Running;
        state.cua.status = Some(desktop_running);
        assert!(state.show_cua_composer_pill());

        state.cua.status = Some(status.clone());
        state.cua.pending_call = Some(1);
        assert!(state.show_cua_composer_pill());
        state.cua.pending_call = None;

        // Idle Computer Use shows while its Explorer tab is open (unless in focus mode).
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Cua;
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use"));
        state.focus_mode = true;
        assert!(!state.show_cua_composer_pill());
        state.focus_mode = false;
        state.show_right_explorer = false;
        state.explorer.active_tab = ExplorerTab::Files;
        assert!(!state.show_cua_composer_pill());

        // Idle Computer Use shows while its split pane is open.
        state.open_content_in_split(PaneContent::cua(Some("ws-1".into())), SplitAxis::Horizontal);
        assert!(state.show_cua_composer_pill());
        assert!(render_pills(&state).iter().any(|t| t == "Computer Use"));
    }

    fn make_heartbeat_schedule(
        id: &str,
        agent_id: &str,
        name: Option<&str>,
        status: &str,
        next_run_at: Option<&str>,
        every_ms: u64,
    ) -> ScheduleSummary {
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "prompt": "Check CI status",
            "cadence": { "type": "every", "everyMs": every_ms },
            "target": { "type": "agent", "agentId": agent_id },
            "status": status,
            "createdAt": "2026-12-30T09:00:00Z",
            "updatedAt": "2026-12-30T09:00:00Z",
            "nextRunAt": next_run_at,
        }))
        .unwrap()
    }

    fn make_new_agent_schedule(id: &str, next_run_at: Option<&str>) -> ScheduleSummary {
        serde_json::from_value(json!({
            "id": id,
            "name": "Nightly job",
            "prompt": "Run nightly build",
            "cadence": { "type": "every", "everyMs": 3_600_000 },
            "target": { "type": "new-agent", "config": { "provider": "claude", "cwd": "/repo" } },
            "status": "active",
            "createdAt": "2026-12-30T09:00:00Z",
            "updatedAt": "2026-12-30T09:00:00Z",
            "nextRunAt": next_run_at,
        }))
        .unwrap()
    }

    #[test]
    fn heartbeat_pill_hides_when_agent_has_no_live_heartbeats() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.frame_now_secs = "2026-12-30T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();

        let render_pills = |state: &AppState| -> Vec<String> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 200.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| {
                    show_status_pills(ui, state, &state.palette, "agent-0", false);
                });
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|item| match item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        // Empty schedule list: hidden.
        assert!(agent_heartbeats(&state, "agent-0").is_empty());
        assert!(!render_pills(&state).iter().any(|t| t.contains("heartbeat")));

        // Only schedules for other agents, new-agent schedules, completed, and expired heartbeats: hidden.
        let mut expired = make_heartbeat_schedule(
            "hb-expired",
            "agent-0",
            Some("Expired"),
            "active",
            Some("2026-12-30T10:10:00Z"),
            600_000,
        );
        expired.expires_at = Some("2026-12-30T09:59:00Z".into());
        state.schedules.items = vec![
            make_new_agent_schedule("sched-1", Some("2026-12-30T10:10:00Z")),
            make_heartbeat_schedule(
                "hb-other",
                "agent-other",
                Some("Other agent"),
                "active",
                Some("2026-12-30T10:10:00Z"),
                600_000,
            ),
            make_heartbeat_schedule(
                "hb-done",
                "agent-0",
                Some("Done"),
                "completed",
                None,
                600_000,
            ),
            expired,
        ];
        assert!(agent_heartbeats(&state, "agent-0").is_empty());
        let texts = render_pills(&state);
        assert!(
            !texts.iter().any(|t| t.contains("heartbeat")),
            "pill should stay hidden, got {texts:?}"
        );
    }

    #[test]
    fn heartbeat_pill_formats_counts_earliest_next_run_and_paused_states() {
        let (_, mut state) = crate::ui::tests::test_ctx_and_state();
        let utc = jiff::tz::TimeZone::UTC;
        let now = "2026-12-30T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        state.frame_now_secs = now;

        // 1 active heartbeat today.
        state.schedules.items = vec![make_heartbeat_schedule(
            "hb-1",
            "agent-0",
            Some("Watch CI"),
            "active",
            Some("2026-12-30T10:10:00Z"),
            600_000,
        )];
        let one = agent_heartbeats(&state, "agent-0");
        assert_eq!(one.len(), 1);
        assert_eq!(
            heartbeat_pill_label(&one, now, false, &utc),
            "1 heartbeat · next 10:10 AM"
        );
        assert_eq!(heartbeat_next_change_secs(&one, now, &utc), Some(601));

        // 2 active heartbeats (out of order): picks earliest next_run_at and pluralizes.
        state.schedules.items = vec![
            make_heartbeat_schedule(
                "hb-later",
                "agent-0",
                Some("Later"),
                "active",
                Some("2026-12-30T14:30:00Z"),
                1_800_000,
            ),
            make_heartbeat_schedule(
                "hb-sooner",
                "agent-0",
                Some("Sooner"),
                "active",
                Some("2026-12-30T10:10:00Z"),
                600_000,
            ),
        ];
        let two = agent_heartbeats(&state, "agent-0");
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].0.id, "hb-sooner");
        assert_eq!(two[1].0.id, "hb-later");
        assert_eq!(
            heartbeat_pill_label(&two, now, false, &utc),
            "2 heartbeats · next 10:10 AM"
        );

        // Within the week and beyond a week formatting.
        let next_day = "2027-01-01T08:05:00Z".parse::<jiff::Timestamp>().unwrap();
        assert_eq!(format_heartbeat_run_time_in(next_day, now, &utc), "Fri 8:05 AM");
        let next_month = "2027-01-15T00:15:00Z".parse::<jiff::Timestamp>().unwrap();
        assert_eq!(
            format_heartbeat_run_time_in(next_month, now, &utc),
            "Jan 15, 12:15 AM"
        );

        // All paused shows compact Paused status.
        state.schedules.items = vec![make_heartbeat_schedule(
            "hb-paused",
            "agent-0",
            Some("Paused watch"),
            "paused",
            None,
            600_000,
        )];
        let paused = agent_heartbeats(&state, "agent-0");
        assert_eq!(
            heartbeat_pill_label(&paused, now, false, &utc),
            "1 heartbeat · Paused"
        );

        // Active without next_run_at (or past while disconnected) omits next time cleanly.
        state.schedules.items = vec![make_heartbeat_schedule(
            "hb-no-next",
            "agent-0",
            Some("Resuming"),
            "active",
            None,
            600_000,
        )];
        let no_next = agent_heartbeats(&state, "agent-0");
        assert_eq!(heartbeat_pill_label(&no_next, now, false, &utc), "1 heartbeat");

        state.schedules.items = vec![make_heartbeat_schedule(
            "hb-past",
            "agent-0",
            Some("Past"),
            "active",
            Some("2026-12-30T09:55:00Z"),
            600_000,
        )];
        let past = agent_heartbeats(&state, "agent-0");
        assert_eq!(heartbeat_pill_label(&past, now, true, &utc), "1 heartbeat");
    }

    #[test]
    fn heartbeat_pill_popup_lists_details_and_opens_schedules_or_mutates() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        state.client = Some(crate::client::DaemonClientHandle { cmd_tx, event_rx });
        state.connection = ConnectionState::Connected(Default::default());
        state.frame_now_secs = "2026-12-30T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        let snapshot = serde_json::from_value(json!({
            "id": "agent-0",
            "title": "CI Watcher",
            "cwd": "/repo",
            "status": "idle",
            "provider": "claude"
        }))
        .unwrap();
        state
            .agents
            .insert("agent-0".into(), crate::state::AgentEntry::from_snapshot(snapshot, None));
        state.selected_agent_id = Some("agent-0".into());
        state.schedules.items = vec![
            make_heartbeat_schedule(
                "hb-1",
                "agent-0",
                Some("Check PR"),
                "active",
                Some("2026-12-30T10:10:00Z"),
                600_000,
            ),
            make_heartbeat_schedule(
                "hb-2",
                "agent-0",
                Some("Nightly check"),
                "paused",
                None,
                3_600_000,
            ),
        ];

        let run_frame = |state: &mut AppState, events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 700.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("test_hb_composer").show(ui, |ui| show_composer(ui, state));
            });
            out.textures_delta.clear();
            out.shapes
        };

        let click_at = |state: &mut AppState, at: Pos2| {
            run_frame(state, vec![egui::Event::PointerMoved(at)]);
            run_frame(
                state,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
            );
            run_frame(
                state,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        };

        // Let the bottom panel settle its layout height before locating the pill.
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = run_frame(&mut state, Vec::new());
        }
        let pill_pos = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("2 heartbeats · next ") => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("composer should render 2 heartbeats pill");
        click_at(&mut state, pill_pos);

        // Measure and render the opened popup.
        let mut popup_shapes = Vec::new();
        for _ in 0..3 {
            popup_shapes = run_frame(&mut state, Vec::new());
        }
        let texts: Vec<String> = popup_shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Heartbeats"), "texts={texts:?}");
        assert!(texts.iter().any(|t| t == "Check PR"), "texts={texts:?}");
        assert!(texts.iter().any(|t| t == "Nightly check"), "texts={texts:?}");
        assert!(
            texts.iter().any(|t| t.starts_with("Every 10 minutes · next ")),
            "texts={texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Every hour · Paused"),
            "texts={texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Open Schedules"), "texts={texts:?}");

        // Click "Open Schedules" and verify view switches to Schedules and requests a refresh.
        let open_pos = popup_shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Open Schedules" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("popup should contain Open Schedules");
        click_at(&mut state, open_pos);
        assert_eq!(state.active_view, crate::state::ActiveView::Schedules);
        assert!(std::iter::from_fn(|| cmd_rx.try_recv().ok())
            .any(|cmd| matches!(cmd, UiCommand::ListSchedules)));
    }

    #[test]
    fn heartbeat_row_actions_dispatch_pause_resume_run_now_and_confirmed_delete() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.frame_now_secs = "2026-12-30T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        let zone = jiff::tz::TimeZone::UTC;

        let active = make_heartbeat_schedule(
            "hb-active",
            "agent-0",
            Some("Check PR"),
            "active",
            Some("2026-12-30T10:10:00Z"),
            600_000,
        );
        let paused = make_heartbeat_schedule(
            "hb-paused",
            "agent-0",
            Some("Nightly check"),
            "paused",
            None,
            3_600_000,
        );

        let click_row_x = |schedule: &ScheduleSummary,
                           derived: ScheduleDerivedState,
                           confirming: &mut Option<String>,
                           x: f32|
         -> Option<PillAction> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(380.0, 100.0));
            let mut result = None;
            let mut run = |events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    ui.set_width(380.0);
                    if let Some(act) = show_heartbeat_row(
                        ui,
                        &state,
                        &state.palette,
                        schedule,
                        derived,
                        true,
                        false,
                        &zone,
                        confirming,
                    ) {
                        result = Some(act);
                    }
                });
                out.textures_delta.clear();
            };
            let at = Pos2::new(x, ui_row(HEARTBEAT_ROW_HEIGHT) * 0.5);
            run(Vec::new());
            run(vec![egui::Event::PointerMoved(at)]);
            run(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
            run(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }]);
            result
        };

        // Right-to-left icons at the right end of 380px row: Delete (~360), Pause/Resume (~334), Run now (~308).
        let mut confirming = None;
        let pause_act = click_row_x(&active, ScheduleDerivedState::Active, &mut confirming, 334.0);
        assert!(
            matches!(pause_act, Some(PillAction::PauseHeartbeat(ref id)) if id == "hb-active"),
            "expected PauseHeartbeat"
        );

        let run_act = click_row_x(&active, ScheduleDerivedState::Active, &mut confirming, 308.0);
        assert!(
            matches!(run_act, Some(PillAction::RunHeartbeatNow(ref id)) if id == "hb-active"),
            "expected RunHeartbeatNow"
        );

        let resume_act = click_row_x(&paused, ScheduleDerivedState::Paused, &mut confirming, 334.0);
        assert!(
            matches!(resume_act, Some(PillAction::ResumeHeartbeat(ref id)) if id == "hb-paused"),
            "expected ResumeHeartbeat"
        );

        // First click on Delete asks for confirmation instead of deleting immediately.
        let del_first = click_row_x(&active, ScheduleDerivedState::Active, &mut confirming, 360.0);
        assert!(del_first.is_none());
        assert_eq!(confirming.as_deref(), Some("hb-active"));

        // Clicking "Delete" in the confirmation bar dispatches DeleteHeartbeat.
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(380.0, 100.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                ui.set_width(380.0);
                show_heartbeat_row(
                    ui,
                    &state,
                    &state.palette,
                    &active,
                    ScheduleDerivedState::Active,
                    true,
                    false,
                    &zone,
                    &mut confirming,
                );
            },
        );
        out.textures_delta.clear();
        let confirm_delete_x = out
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Delete" => {
                    Some(text.visual_bounding_rect().center().x)
                }
                _ => None,
            })
            .expect("confirmation bar should render Delete button");
        let del_confirmed = click_row_x(
            &active,
            ScheduleDerivedState::Active,
            &mut confirming,
            confirm_delete_x,
        );
        assert!(
            matches!(del_confirmed, Some(PillAction::DeleteHeartbeat(ref id)) if id == "hb-active"),
            "expected DeleteHeartbeat after confirmation"
        );
        assert!(confirming.is_none());
    }

    #[test]
    fn foreground_wait_pill_formats_labels_and_tooltips() {
        let cmd_early = ForegroundWaitInfo {
            is_command: true,
            tool_name: "Shell".into(),
            short_summary: "cargo test --locked".into(),
            full_summary: "cargo test --locked".into(),
            elapsed_secs: 18,
            quiet_secs: 18,
            warning: false,
            process_pid: None,
            target: ForegroundWaitTarget::TimelineRow(7),
        };
        assert_eq!(
            foreground_wait_pill_label(&cmd_early),
            "Waiting on command · cargo test --locked · 18s"
        );
        assert_eq!(
            foreground_wait_tooltip(&cmd_early),
            "Running foreground command (18s): cargo test --locked. Click to inspect or use Stop to cancel."
        );

        let cmd_warn = ForegroundWaitInfo {
            elapsed_secs: 42,
            quiet_secs: 42,
            warning: true,
            ..cmd_early.clone()
        };
        assert_eq!(
            foreground_wait_pill_label(&cmd_warn),
            "Waiting on command · cargo test --locked · 42s"
        );
        assert_eq!(
            foreground_wait_tooltip(&cmd_warn),
            "Waiting on foreground command (42s): cargo test --locked. Click to inspect or use Stop to cancel."
        );

        let non_shell = ForegroundWaitInfo {
            is_command: false,
            tool_name: "Fetch".into(),
            short_summary: "https://example.com".into(),
            full_summary: "https://example.com".into(),
            elapsed_secs: 18,
            quiet_secs: 18,
            warning: false,
            process_pid: None,
            target: ForegroundWaitTarget::TimelineRow(8),
        };
        assert_eq!(foreground_wait_pill_label(&non_shell), "Running Fetch · 18s");
        assert!(foreground_wait_tooltip(&non_shell).contains("Running Fetch (18s)"));
    }

    #[test]
    fn foreground_wait_pill_renders_tints_warning_clicks_to_jump_and_hides_when_done() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        let t0 = "2026-12-30T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        state.frame_now_secs = t0 + 18;
        state.agents.get_mut("agent-0").unwrap().snapshot.status = "running".into();
        state.agents.get_mut("agent-0").unwrap().snapshot.cwd = "/repo".into();

        let mut tl = crate::state::AgentTimeline::new("agent-0");
        tl.loaded = true;
        tl.push_item(
            crate::protocol::TimelineItem::ToolCall {
                call_id: "fg-1".into(),
                name: "Bash".into(),
                mcp: None,
                status: "running".into(),
                error: None,
                detail: Some(crate::protocol::ToolCallDetail {
                    kind: "shell".into(),
                    command: Some("cd /repo && cargo test --locked".into()),
                    ..Default::default()
                }),
                metadata: None,
            },
            "2026-12-30T10:00:00Z",
            Some(1),
        );
        let row_id = tl.rows[0].id;
        state.timelines.insert("agent-0".into(), tl);

        let render_shapes = |state: &AppState| -> Vec<egui::epaint::ClippedShape> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 200.0));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        show_status_pills(ui, state, &state.palette, "agent-0", false);
                    });
                },
            );
            out.textures_delta.clear();
            out.shapes
        };

        // 18s running: shows command pill with normal tint (not warning color).
        let shapes_18s = render_shapes(&state);
        let pill_text_18s = shapes_18s.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text().contains("Waiting on command") => {
                Some((text.galley.text().to_owned(), text.override_text_color, text.galley.job.sections.first().map(|sec| sec.format.color)))
            }
            _ => None,
        });
        let (label_18s, _, color_18s) = pill_text_18s.expect("should render foreground wait pill at 18s");
        assert_eq!(label_18s, "Waiting on command · cargo test --locked · 18s");
        assert_ne!(color_18s, Some(Tone::Warning.color(&state.palette)));

        // 42s waiting without output: switches to Tone::Warning tint.
        state.frame_now_secs = t0 + 42;
        let shapes_42s = render_shapes(&state);
        let (label_42s, color_42s) = shapes_42s
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Waiting on command") => {
                    Some((
                        text.galley.text().to_owned(),
                        text.galley.job.sections.first().map(|sec| sec.format.color),
                    ))
                }
                _ => None,
            })
            .expect("should render foreground wait pill at 42s");
        assert_eq!(label_42s, "Waiting on command · cargo test --locked · 42s");
        assert_eq!(color_42s, Some(Tone::Warning.color(&state.palette)));

        // Clicking the pill in show_composer requests jumping to and expanding the tool call row.
        let run_composer = |state: &mut AppState, events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 700.0));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::bottom("test_fg_composer").show(ui, |ui| show_composer(ui, state));
                },
            );
            out.textures_delta.clear();
            out.shapes
        };
        let mut composer_shapes = Vec::new();
        for _ in 0..3 {
            composer_shapes = run_composer(&mut state, Vec::new());
        }
        let pill_center = composer_shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Waiting on command · cargo test --locked · 42s" =>
                {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("composer should render foreground wait pill");
        run_composer(&mut state, vec![egui::Event::PointerMoved(pill_center)]);
        run_composer(
            &mut state,
            vec![egui::Event::PointerButton {
                pos: pill_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        run_composer(
            &mut state,
            vec![egui::Event::PointerButton {
                pos: pill_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.pending_timeline_jump,
            Some(("agent-0".into(), row_id)),
            "clicking foreground wait pill must queue timeline jump to the running tool row"
        );
        assert!(matches!(
            state.timelines["agent-0"].rows[0].kind,
            crate::state::TimelineRowKind::ToolCall { expanded: true, .. }
        ));

        // Completing the tool call hides the pill.
        state.timelines.get_mut("agent-0").unwrap().push_item(
            crate::protocol::TimelineItem::ToolCall {
                call_id: "fg-1".into(),
                name: "Bash".into(),
                mcp: None,
                status: "completed".into(),
                error: None,
                detail: Some(crate::protocol::ToolCallDetail {
                    kind: "shell".into(),
                    command: Some("cd /repo && cargo test --locked".into()),
                    output: Some("ok".into()),
                    ..Default::default()
                }),
                metadata: None,
            },
            "2026-12-30T10:00:45Z",
            Some(2),
        );
        let shapes_done = render_shapes(&state);
        assert!(
            !shapes_done.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Waiting on command"))),
            "pill must hide once tool call completes"
        );

        // Non-shell running tool call renders "Running <tool> · 18s", then hides when agent goes idle.
        state.timelines.get_mut("agent-0").unwrap().push_item(
            crate::protocol::TimelineItem::ToolCall {
                call_id: "fg-2".into(),
                name: "WebFetch".into(),
                mcp: None,
                status: "running".into(),
                error: None,
                detail: Some(crate::protocol::ToolCallDetail {
                    kind: "fetch".into(),
                    url: Some("https://example.com".into()),
                    ..Default::default()
                }),
                metadata: None,
            },
            "2026-12-30T10:00:50Z",
            Some(3),
        );
        state.frame_now_secs = t0 + 68;
        let shapes_tool = render_shapes(&state);
        assert!(
            shapes_tool.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Running Fetch · 18s")),
            "non-shell running tool should render Running <tool> pill"
        );

        state.agents.get_mut("agent-0").unwrap().snapshot.status = "idle".into();
        let shapes_idle = render_shapes(&state);
        assert!(
            !shapes_idle.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Running Fetch"))),
            "pill must hide once agent goes idle"
        );
    }

    #[test]
    fn composer_speed_control_displays_multipliers_and_emits_rpc_for_fast_and_ultrafast() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        state.client = Some(crate::client::DaemonClientHandle { cmd_tx, event_rx });
        let mut info = crate::protocol::ServerInfo::default();
        info.features.provider_option_controls = true;
        info.features.agent_config_apply = true;
        state.connection = ConnectionState::Connected(info);
        state.providers = vec![ProviderSnapshotEntry {
            provider: "codex".into(),
            label: Some("Codex".into()),
            enabled: Some(true),
            models: Some(vec![serde_json::from_value(json!({
                "provider": "codex",
                "id": "gpt-6.2-sol",
                "label": "GPT-6.2-Sol"
            }))
            .unwrap()]),
            ..Default::default()
        }];
        let mut snap: crate::protocol::AgentSnapshot = serde_json::from_value(json!({
            "id": "agent-speed",
            "provider": "codex",
            "cwd": "/repo",
            "model": "gpt-6.2-sol",
            "status": "idle",
            "controls": [
                {
                    "type": "select",
                    "key": "service_tier",
                    "label": "Speed",
                    "icon": "zap",
                    "desktopTrigger": "icon",
                    "defaultValue": "default",
                    "choices": [
                        { "value": "default", "label": "Standard" },
                        { "value": "flex", "label": "Flex", "description": "Slower processing, reduced usage" },
                        { "value": "fast", "label": "Fast" },
                        { "value": "ultrafast", "label": "Ultrafast" }
                    ]
                },
                {
                    "type": "toggle",
                    "key": "plan_mode",
                    "label": "Plan",
                    "icon": "list-todo",
                    "defaultValue": false
                }
            ],
            "options": {
                "service_tier": "default",
                "plan_mode": false
            }
        }))
        .unwrap();
        snap.normalize_option_controls();
        state.agents.insert(
            "agent-speed".into(),
            crate::state::AgentEntry::from_snapshot(snap, None),
        );
        state.selected_agent_id = Some("agent-speed".into());

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 500.0));
        let run_frame = |ctx: &egui::Context, state: &mut AppState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("test_composer").show(ui, |ui| {
                    show_composer(ui, state);
                });
            });
            out.textures_delta.clear();
            let texts: Vec<(String, Pos2)> = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.pos + text.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect();
            texts
        };

        let click_at = |ctx: &egui::Context, state: &mut AppState, pos: Pos2| {
            let _ = run_frame(
                ctx,
                state,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            run_frame(
                ctx,
                state,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
        };

        // Settle bottom panel layout before clicking pills.
        let _ = run_frame(&ctx, &mut state, Vec::new());
        let texts = run_frame(&ctx, &mut state, Vec::new());
        let standard_pos = texts
            .iter()
            .find(|(t, _)| t == "Standard")
            .map(|(_, pos)| *pos)
            .expect("Standard speed pill should render");
        assert!(texts.iter().any(|(t, _)| t == "Plan"), "Plan toggle pill should render");

        // Open speed dropdown and verify rate multiplier details ("2×", "6× included") appear.
        let _ = click_at(&ctx, &mut state, standard_pos);
        let menu_texts = run_frame(&ctx, &mut state, Vec::new());
        assert!(
            menu_texts.iter().any(|(t, _)| t == "2×"),
            "Fast multiplier 2× should appear in dropdown, got: {:?}",
            menu_texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );
        assert!(
            menu_texts.iter().any(|(t, _)| t == "6× included"),
            "Ultrafast multiplier 6× included should appear in dropdown, got: {:?}",
            menu_texts.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );

        // Select "Fast": emits SetOption("service_tier", "fast") and updates pill label & tooltip.
        let fast_pos = menu_texts
            .iter()
            .find(|(t, _)| t == "Fast")
            .map(|(_, pos)| *pos)
            .expect("Fast row in dropdown");
        let _ = click_at(&ctx, &mut state, fast_pos);
        match cmd_rx.try_recv().expect("Fast RPC") {
            UiCommand::SetOption {
                agent_id,
                key,
                value,
                use_config_apply,
                ..
            } => {
                assert_eq!(agent_id, "agent-speed");
                assert_eq!(key, "service_tier");
                assert_eq!(value, json!("fast"));
                assert!(use_config_apply);
            }
            other => panic!("expected SetOption for fast, got {other:?}"),
        }
        let after_fast = run_frame(&ctx, &mut state, Vec::new());
        let fast_pill_pos = after_fast
            .iter()
            .find(|(t, _)| t == "Fast")
            .map(|(_, pos)| *pos)
            .expect("pill label should update to Fast");
        let controls = state.agents["agent-speed"].snapshot.effective_controls();
        let options = state.agents["agent-speed"].snapshot.effective_options();
        let fast_pill = option_control_pill(
            &state.palette,
            "codex",
            "gpt-6.2-sol",
            &controls[0],
            &options,
        )
        .unwrap();
        assert_eq!(fast_pill.text.as_ref(), "Fast");
        assert!(fast_pill.tooltip.contains("2×"), "tooltip: {}", fast_pill.tooltip);
        drop(fast_pill);
        drop(controls);
        drop(options);

        // Re-open dropdown and select "Ultrafast": emits SetOption("service_tier", "ultrafast").
        let _ = click_at(&ctx, &mut state, fast_pill_pos);
        let menu_texts2 = run_frame(&ctx, &mut state, Vec::new());
        let ultra_pos = menu_texts2
            .iter()
            .find(|(t, _)| t == "Ultrafast")
            .map(|(_, pos)| *pos)
            .expect("Ultrafast row in dropdown");
        let _ = click_at(&ctx, &mut state, ultra_pos);
        match cmd_rx.try_recv().expect("Ultrafast RPC") {
            UiCommand::SetOption {
                agent_id,
                key,
                value,
                ..
            } => {
                assert_eq!(agent_id, "agent-speed");
                assert_eq!(key, "service_tier");
                assert_eq!(value, json!("ultrafast"));
            }
            other => panic!("expected SetOption for ultrafast, got {other:?}"),
        }
        let after_ultra = run_frame(&ctx, &mut state, Vec::new());
        assert!(
            after_ultra.iter().any(|(t, _)| t == "Ultrafast"),
            "pill label should update to Ultrafast"
        );
        let controls = state.agents["agent-speed"].snapshot.effective_controls();
        let options = state.agents["agent-speed"].snapshot.effective_options();
        let ultra_pill = option_control_pill(
            &state.palette,
            "codex",
            "gpt-6.2-sol",
            &controls[0],
            &options,
        )
        .unwrap();
        assert_eq!(ultra_pill.text.as_ref(), "Ultrafast");
        assert!(
            ultra_pill.tooltip.contains("6× included"),
            "tooltip: {}",
            ultra_pill.tooltip
        );
        drop(ultra_pill);
        drop(controls);
        drop(options);

        // Click Plan toggle pill: emits SetOption("plan_mode", true).
        let plan_pos = after_ultra
            .iter()
            .find(|(t, _)| t == "Plan")
            .map(|(_, pos)| *pos)
            .expect("Plan pill");
        let _ = click_at(&ctx, &mut state, plan_pos);
        match cmd_rx.try_recv().expect("Plan toggle RPC") {
            UiCommand::SetOption {
                agent_id,
                key,
                value,
                ..
            } => {
                assert_eq!(agent_id, "agent-speed");
                assert_eq!(key, "plan_mode");
                assert_eq!(value, json!(true));
            }
            other => panic!("expected SetOption for plan_mode, got {other:?}"),
        }
    }

    #[test]
    fn composer_option_controls_cover_claude_cursor_grok_opencode_omp_factory_and_copilot() {
        let (_, state) = crate::ui::tests::test_ctx_and_state();
        let p = &state.palette;

        // 1. Claude: fast_mode toggle + ultracode toggle with PascalCase "Workflow" icon.
        let claude_fast: AgentOptionControl = serde_json::from_value(json!({
            "type": "toggle",
            "key": "fast_mode",
            "label": "Fast",
            "icon": "zap"
        }))
        .unwrap();
        let claude_ultracode: AgentOptionControl = serde_json::from_value(json!({
            "type": "toggle",
            "key": "ultracode",
            "label": "Ultracode",
            "icon": "Workflow"
        }))
        .unwrap();
        let opts = json!({ "fast_mode": true, "ultracode": true }).as_object().unwrap().clone();
        let fast_pill = option_control_pill(p, "claude", "claude-opus-5-5", &claude_fast, &opts).unwrap();
        assert_eq!(fast_pill.icon, Icon::Zap);
        assert!(fast_pill.tooltip.contains("2× · credits only"), "tooltip: {}", fast_pill.tooltip);
        assert!(fast_pill.tint.is_some());
        let ultra_pill = option_control_pill(p, "claude", "claude-opus-5-5", &claude_ultracode, &opts).unwrap();
        assert_eq!(ultra_pill.icon, Icon::Waypoints);
        assert_eq!(ultra_pill.tint, Some(p.accent_bright));

        // 2. Cursor ACP: fast select without defaultValue ("off" inactive, "on" active + rate detail).
        let cursor_fast: AgentOptionControl = serde_json::from_value(json!({
            "type": "select",
            "key": "fast",
            "label": "Fast",
            "icon": "zap",
            "choices": [
                { "value": "off", "label": "Off" },
                { "value": "on", "label": "On" }
            ]
        }))
        .unwrap();
        let off_opts = json!({ "fast": "off" }).as_object().unwrap().clone();
        let off_pill = option_control_pill(p, "cursor", "grok-4.7-500k", &cursor_fast, &off_opts).unwrap();
        assert_eq!(off_pill.text.as_ref(), "Fast: Off");
        assert!(off_pill.tint.is_none(), "Cursor Fast=off must not highlight as active");
        let on_opts = json!({ "fast": "on" }).as_object().unwrap().clone();
        let on_pill = option_control_pill(p, "cursor", "grok-4.7-500k", &cursor_fast, &on_opts).unwrap();
        assert_eq!(on_pill.text.as_ref(), "Fast: On");
        assert!(on_pill.tint.is_some(), "Cursor Fast=on must highlight as active");
        assert!(on_pill.tooltip.contains("1.5× vs 500K"), "tooltip: {}", on_pill.tooltip);

        // 3. Grok Build & Factory & OpenCode & OMP speed/auto_accept controls.
        let grok_speed: AgentOptionControl = serde_json::from_value(json!({
            "type": "select",
            "key": "service_tier",
            "label": "Speed",
            "defaultValue": "default",
            "choices": [
                { "value": "default", "label": "Standard" },
                { "value": "fast", "label": "Fast" }
            ]
        }))
        .unwrap();
        let fast_tier = json!({ "service_tier": "fast" }).as_object().unwrap().clone();
        let grok_pill = option_control_pill(p, "grok", "grok-4.5", &grok_speed, &fast_tier).unwrap();
        assert!(grok_pill.tooltip.contains("2× in · 3× out"), "tooltip: {}", grok_pill.tooltip);

        let factory_speed: AgentOptionControl = serde_json::from_value(json!({
            "type": "select",
            "key": "service_tier",
            "label": "Speed",
            "defaultValue": "default",
            "choices": [
                { "value": "default", "label": "Standard" },
                { "value": "ultrafast", "label": "Ultrafast" }
            ]
        }))
        .unwrap();
        let ultra_tier = json!({ "service_tier": "ultrafast" }).as_object().unwrap().clone();
        let factory_pill = option_control_pill(p, "factory-droid", "gpt-6.2-sol", &factory_speed, &ultra_tier).unwrap();
        assert!(factory_pill.tooltip.contains("3×"), "tooltip: {}", factory_pill.tooltip);

        let omp_pill = option_control_pill(p, "omp", "openai/gpt-6-astra", &claude_fast, &opts).unwrap();
        assert!(omp_pill.tooltip.contains("2×"), "tooltip: {}", omp_pill.tooltip);

        let opencode_auto: AgentOptionControl = serde_json::from_value(json!({
            "type": "toggle",
            "key": "auto_accept",
            "label": "Auto Accept",
            "icon": "shield-check"
        }))
        .unwrap();
        let auto_opts = json!({ "auto_accept": true }).as_object().unwrap().clone();
        let auto_pill = option_control_pill(p, "opencode", "openai/gpt-6.2-sol", &opencode_auto, &auto_opts).unwrap();
        assert_eq!(auto_pill.icon, Icon::ShieldCheck);
        assert_eq!(auto_pill.tint, Some(p.status_text(p.status_success, p.surface1)));

        // 4. Copilot ACP: agent select without defaultValue treats ""="Default" as inactive.
        let copilot_agent: AgentOptionControl = serde_json::from_value(json!({
            "type": "select",
            "key": "agent",
            "label": "Agent",
            "choices": [
                { "value": "", "label": "Default" },
                { "value": "reviewer", "label": "Reviewer" }
            ]
        }))
        .unwrap();
        let def_agent = json!({ "agent": "" }).as_object().unwrap().clone();
        let def_pill = option_control_pill(p, "copilot", "claude-opus-4.8", &copilot_agent, &def_agent).unwrap();
        assert_eq!(def_pill.icon, Icon::Bot);
        assert_eq!(def_pill.text.as_ref(), "Agent: Default");
        assert!(def_pill.tint.is_none());
    }
}
