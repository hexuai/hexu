use super::Pill;
use crate::icons::Icon;
use crate::protocol::{AgentMode, AgentOptionControl};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    CONTROL_HEIGHT, MenuRow, SelectStyle, Tone, menu_caption, menu_row, menu_width, paint_hover,
    paint_icon, paint_truncated_text, permission_mode_icon, permission_mode_icon_for,
    permission_mode_menu_tint, permission_mode_pill_tint, permission_mode_tone, select, tooltip,
};
use egui::{Color32, CornerRadius, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use serde_json::json;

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

pub(in crate::ui) fn permission_mode_pill<'a>(
    p: &Palette,
    modes: &'a [AgentMode],
    selected_id: Option<&'a str>,
) -> Pill<'a> {
    let selected_mode = selected_id
        .and_then(|id| modes.iter().find(|m| m.id == id))
        .or_else(|| modes.first());
    let text = selected_id
        .and_then(|id| modes.iter().find(|m| m.id == id))
        .map(|m| m.label.as_str())
        .or(selected_id)
        .or_else(|| selected_mode.map(|m| m.label.as_str()))
        .unwrap_or("Default");
    let icon = selected_mode.map_or_else(
        || permission_mode_icon(selected_id.unwrap_or_default()),
        permission_mode_icon_for,
    );
    let tint = selected_mode.and_then(|mode| permission_mode_pill_tint(p, mode));
    let desc = selected_mode
        .and_then(|m| m.description.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tooltip = match desc {
        Some(desc) => format!("Mode: {text} · {desc}"),
        None => format!("Mode: {text}"),
    };
    Pill {
        icon,
        brand: None,
        text: std::borrow::Cow::Borrowed(text),
        tooltip,
        tint,
        gauge: None,
    }
}

pub(in crate::ui) fn permission_mode_menu_width(
    ui: &Ui,
    provider: &str,
    model_id: &str,
    modes: &[AgentMode],
    min_width: f32,
) -> f32 {
    menu_width(
        ui,
        modes.iter().map(|mode| {
            let (detail, _) = crate::ui::mode_rates::agent_mode(provider, model_id, &mode.id);
            (mode.label.as_str(), detail)
        }),
    )
    .max(min_width)
}

pub(in crate::ui) fn permission_mode_menu_rows(
    ui: &mut Ui,
    p: &Palette,
    provider: &str,
    model_id: &str,
    modes: &[AgentMode],
    selected_id: Option<&str>,
) -> Option<String> {
    let mut picked = None;
    for mode in modes {
        let (detail, rate_note) = crate::ui::mode_rates::agent_mode(provider, model_id, &mode.id);
        let usage_note = if !rate_note.is_empty() {
            rate_note
        } else {
            mode.description.as_deref().map(str::trim).unwrap_or("")
        };
        let tone = permission_mode_tone(mode);
        let row = MenuRow {
            icon: Some(permission_mode_icon_for(mode)),
            icon_tint: permission_mode_menu_tint(p, mode),
            danger: tone == Tone::Danger,
            label: &mode.label,
            detail,
            usage_note,
            selected: selected_id == Some(mode.id.as_str()),
            ..Default::default()
        };
        if menu_row(ui, p, row).clicked() {
            picked = Some(mode.id.clone());
        }
    }
    picked
}

pub(in crate::ui) fn option_control_icon(control: &AgentOptionControl) -> Icon {
    // Keep auto_accept visually distinct from the adjacent permission mode selector's shield icon.
    if control
        .key()
        .is_some_and(|key| key.eq_ignore_ascii_case("auto_accept"))
    {
        return Icon::CircleCheck;
    }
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
        "ultracode" => Icon::Waypoints,
        "agent" => Icon::Bot,
        _ => Icon::SlidersHorizontal,
    }
}

pub(in crate::ui) fn option_control_pill<'a>(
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
                    crate::ui::mode_rates::option_choice_hint(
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
                crate::ui::mode_rates::option_choice_hint(provider, model_id, key, key, label);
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
pub(in crate::ui) fn show_option_control(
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
                        let (rate_detail, usage_note) = crate::ui::mode_rates::option_choice_hint(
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
                        let (rate_detail, rate_note) = crate::ui::mode_rates::option_choice_hint(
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

pub(in crate::ui) fn option_toggle_pill(
    ui: &mut Ui,
    p: &Palette,
    pill: &Pill<'_>,
    max_text_width: f32,
    active: bool,
) -> egui::Response {
    const PAD: f32 = 8.0;
    const ICON_SLOT: f32 = 20.0;
    const END_PAD: f32 = 10.0;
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
        (2.0 * PAD + 14.0).ceil()
    } else {
        (PAD + ICON_SLOT + text_w + END_PAD).ceil()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ui_row(CONTROL_HEIGHT)), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), active, &pill.tooltip)
    });
    let hot = resp.hovered() || resp.has_focus();
    let accent = pill.tint.unwrap_or(p.accent_bright);
    let radius = CornerRadius::same((rect.height() * 0.5) as u8);
    if p.macos9 {
        crate::macos9::button(ui.painter(), rect, &resp, false, active);
    } else if p.win2k {
        crate::ui::widgets::paint_tool_button(ui, rect, hot, active, active);
    } else if p.winxp {
        crate::winxp::paint_button(
            ui.painter(),
            rect,
            crate::winxp::XpButtonKind::Toolbar,
            resp.hovered(),
            active,
            resp.has_focus(),
            active,
        );
    } else if active {
        ui.painter()
            .rect_filled(rect, radius, accent.gamma_multiply(0.14));
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(
                1.0,
                if hot {
                    p.border_focus
                } else {
                    accent.gamma_multiply(0.45)
                },
            ),
            StrokeKind::Inside,
        );
    } else {
        paint_hover(ui, p, resp.id, rect, radius, hot);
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
    let tint = if p.macos9 && resp.is_pointer_button_down_on() && resp.hovered() {
        crate::macos9::PAPER
    } else {
        match pill.tint {
            Some(tint) if active => {
                p.status_text(tint, p.surface1.blend(tint.gamma_multiply(0.14)))
            }
            Some(tint) => p.status_text(tint, p.surface1),
            None if active || hot || p.win2k => p.foreground,
            None => p.foreground_muted,
        }
    };
    let icon_x = if label.is_empty() {
        rect.center().x
    } else {
        rect.left() + PAD + 7.0
    };
    paint_icon(ui, pill.icon, Pos2::new(icon_x, cy), 14.0, tint);
    if !label.is_empty() {
        paint_truncated_text(
            ui.painter(),
            rect.left() + PAD + ICON_SLOT,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::UiCommand;
    use crate::protocol::ProviderSnapshotEntry;
    use crate::state::{AppState, ConnectionState};
    use crate::ui::composer::show_composer;
    use egui::{Modifiers, Rect};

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
        assert_eq!(auto_pill.icon, Icon::CircleCheck);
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

    #[test]
    fn glm_permission_mode_and_auto_accept_share_pill_geometry_with_distinct_icons() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        state.client = Some(crate::client::DaemonClientHandle { cmd_tx, event_rx });
        let mut info = crate::protocol::ServerInfo::default();
        info.features.provider_option_controls = true;
        info.features.agent_config_apply = true;
        state.connection = ConnectionState::Connected(info);

        let mut snap: crate::protocol::AgentSnapshot = serde_json::from_value(json!({
            "id": "agent-glm",
            "provider": "glm",
            "cwd": "/repo",
            "status": "idle",
            "currentModeId": "ask",
            "availableModes": [
                { "id": "ask", "label": "Ask for permission", "description": "Prompts before edits and commands", "icon": "Shield", "permissionTier": "safe" },
                { "id": "full-access", "label": "Full access", "description": "Runs tools without asking", "icon": "ShieldOff", "permissionTier": "dangerous", "colorTier": "dangerous", "isUnattended": true }
            ],
            "controls": [
                {
                    "type": "toggle",
                    "key": "auto_accept",
                    "label": "Auto Accept",
                    "description": "Automatically approves permission prompts.",
                    "icon": "shield-check",
                    "defaultValue": false
                }
            ],
            "options": {
                "auto_accept": false
            }
        }))
        .unwrap();
        snap.normalize_option_controls();
        let mode_pill = permission_mode_pill(
            &state.palette,
            snap.available_modes.as_deref().unwrap(),
            snap.current_mode_id.as_deref(),
        );
        let controls = snap.effective_controls();
        let opts = snap.effective_options();
        let auto_pill = option_control_pill(&state.palette, "glm", "", &controls[0], &opts).unwrap();
        assert_eq!(mode_pill.icon, Icon::ShieldCheck);
        assert_eq!(auto_pill.icon, Icon::CircleCheck);
        assert_ne!(mode_pill.icon, auto_pill.icon, "Auto Accept must not duplicate mode shield icon");
        assert!(mode_pill.tooltip.contains("Prompts before edits and commands"));
        assert!(auto_pill.tooltip.contains("Auto Accept: Off"));
        drop(auto_pill);
        drop(controls);
        drop(opts);

        state.agents.insert(
            "agent-glm".into(),
            crate::state::AgentEntry::from_snapshot(snap, None),
        );
        state.selected_agent_id = Some("agent-glm".into());

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 500.0));
        let run_frame = |ctx: &egui::Context, state: &mut AppState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("test_glm_composer").show(ui, |ui| {
                    show_composer(ui, state);
                });
            });
            out.textures_delta.clear();
            out
        };

        let _ = run_frame(&ctx, &mut state, Vec::new());
        let out = run_frame(&ctx, &mut state, Vec::new());
        let find_text = |out: &egui::FullOutput, label: &str| {
            out.shapes.iter().find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some((
                    text.pos + text.galley.size() * 0.5,
                    Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => None,
            })
        };
        let (mode_pos, mode_rect) = find_text(&out, "Ask for permission").expect("mode pill");
        let (auto_pos, auto_rect) = find_text(&out, "Auto Accept").expect("Auto Accept pill");
        // Both pills sit on the exact same vertical midline inside the toolbar.
        assert!((mode_pos.y - auto_pos.y).abs() < 1.0, "mode_pos={mode_pos:?} auto_pos={auto_pos:?}");
        assert!(auto_rect.left() > mode_rect.right());

        // Click Auto Accept toggle pill -> emits SetOption("auto_accept", true) and turns active.
        let _ = run_frame(
            &ctx,
            &mut state,
            vec![
                egui::Event::PointerMoved(auto_pos),
                egui::Event::PointerButton {
                    pos: auto_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let _ = run_frame(
            &ctx,
            &mut state,
            vec![
                egui::Event::PointerMoved(auto_pos),
                egui::Event::PointerButton {
                    pos: auto_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        match cmd_rx.try_recv().expect("auto_accept RPC") {
            UiCommand::SetOption { key, value, .. } => {
                assert_eq!(key, "auto_accept");
                assert_eq!(value, json!(true));
            }
            other => panic!("expected SetOption for auto_accept, got {other:?}"),
        }
        let active_out = run_frame(&ctx, &mut state, Vec::new());
        let expected_radius = CornerRadius::same((ui_row(CONTROL_HEIGHT) * 0.5) as u8);
        let expected_fill = state
            .palette
            .status_text(state.palette.status_success, state.palette.surface1)
            .gamma_multiply(0.14);
        assert!(
            active_out.shapes.iter().any(|item| match &item.shape {
                egui::Shape::Rect(r) => {
                    r.corner_radius == expected_radius
                        && (r.rect.height() - ui_row(CONTROL_HEIGHT)).abs() < 0.5
                        && r.fill == expected_fill
                }
                _ => false,
            }),
            "active Auto Accept pill should use full-pill radius, CONTROL_HEIGHT, and Palette success tint"
        );
    }

    #[test]
    fn antigravity_composer_renders_full_access_pill_and_all_five_menu_rows() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let snap: crate::protocol::AgentSnapshot = serde_json::from_value(json!({
            "id": "agent-agy",
            "provider": "antigravity",
            "cwd": "/repo",
            "status": "idle",
            "currentModeId": "full-access",
            "availableModes": [
                { "id": "default", "label": "Default", "description": "Ask before edits", "icon": "Shield", "permissionTier": "safe" },
                { "id": "accept-edits", "label": "Accept edits", "description": "Approve workspace edits", "icon": "ShieldPlus", "permissionTier": "moderate" },
                { "id": "auto", "label": "Auto", "description": "Can write outside workspace", "icon": "ShieldAlert", "permissionTier": "dangerous", "isUnattended": false },
                { "id": "plan", "label": "Plan", "description": "Plan before acting", "icon": "ShieldEllipsis", "permissionTier": "safe" },
                { "id": "full-access", "label": "Full access", "description": "Approve tool requests without asking", "icon": "ShieldOff", "permissionTier": "dangerous", "colorTier": "dangerous", "isUnattended": true }
            ]
        }))
        .unwrap();
        let pill = permission_mode_pill(
            &state.palette,
            snap.available_modes.as_deref().unwrap(),
            snap.current_mode_id.as_deref(),
        );
        assert_eq!(pill.icon, Icon::KeyRound);
        assert_eq!(
            pill.tint,
            Some(state.palette.status_text(state.palette.status_danger, state.palette.surface1))
        );
        assert!(pill.tooltip.contains("Approve tool requests without asking"));

        state.agents.insert(
            "agent-agy".into(),
            crate::state::AgentEntry::from_snapshot(snap, None),
        );
        state.selected_agent_id = Some("agent-agy".into());

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 500.0));
        let run_frame = |ctx: &egui::Context, state: &mut AppState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("test_agy_composer").show(ui, |ui| {
                    show_composer(ui, state);
                });
            });
            out.textures_delta.clear();
            out
        };
        let _ = run_frame(&ctx, &mut state, Vec::new());
        let settled = run_frame(&ctx, &mut state, Vec::new());
        let pill_pos = settled
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == "Full access" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("Full access mode pill should render");

        let _ = run_frame(
            &ctx,
            &mut state,
            vec![
                egui::Event::PointerMoved(pill_pos),
                egui::Event::PointerButton {
                    pos: pill_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let _ = run_frame(
            &ctx,
            &mut state,
            vec![
                egui::Event::PointerMoved(pill_pos),
                egui::Event::PointerButton {
                    pos: pill_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let menu_out = run_frame(&ctx, &mut state, Vec::new());
        let texts: Vec<_> = menu_out
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        for expected in ["Default", "Accept edits", "Auto", "Plan", "Full access"] {
            assert!(
                texts.iter().any(|t| t == expected),
                "missing mode row {expected:?} in Antigravity menu: {texts:?}"
            );
        }
    }

    #[test]
    fn option_toggle_pill_reports_checkbox_widget_info_and_exact_height() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        ctx.enable_accesskit();
        let pill = Pill {
            icon: Icon::CircleCheck,
            brand: None,
            text: std::borrow::Cow::Borrowed("Auto Accept"),
            tooltip: "Auto Accept: On".into(),
            tint: Some(state.palette.status_text(state.palette.status_success, state.palette.surface1)),
            gauge: None,
        };
        let mut rect = egui::Rect::NOTHING;
        let mut widget_id = egui::Id::NULL;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 120.0))),
                ..Default::default()
            },
            |ui| {
                let resp = option_toggle_pill(ui, &state.palette, &pill, 160.0, true);
                rect = resp.rect;
                widget_id = resp.id;
            },
        );
        output.textures_delta.clear();
        assert!((rect.height() - ui_row(CONTROL_HEIGHT)).abs() < 0.5);
        let update = output
            .platform_output
            .accesskit_update
            .expect("accesskit update");
        let node = update
            .nodes
            .iter()
            .find_map(|(id, node)| (*id == widget_id.accesskit_id()).then_some(node))
            .expect("checkbox node");
        assert_eq!(node.role(), egui::Role::CheckBox);
        assert_eq!(node.label(), Some("Auto Accept: On"));
        assert_eq!(node.toggled(), Some(egui::accesskit::Toggled::True));
    }
}
