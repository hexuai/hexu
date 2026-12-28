use crate::arena::{self, ROLES, Round, Stage};
use crate::protocol::AgentStatus;
use crate::state::{AppState, provider_name};

use super::plugins::PAGE_WIDTH;
use super::widgets::{
    ButtonKind, MenuRow, SelectStyle, TextButton, growing_field, menu_row, muted, page,
    page_header, paint_icon, select,
};
use super::workspace_tab::{self, Action, Tab};
use crate::icons::Icon;
use crate::state::ActiveView;
use crate::theme::{Palette, ui_font};
use egui::{Align, Layout, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2};
use fastframe_fonts::Weight;

const RAIL_HEIGHT: f32 = super::workspace_tab::HEIGHT;

pub fn rail_width(state: &AppState, available: f32) -> f32 {
    let pinned = state
        .arena
        .is_pinned_for_active(state.selected_workspace_id.as_deref());
    workspace_tab::rail_width(usize::from(pinned), available)
}

pub fn show_rail(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    left: f32,
    width: f32,
    cy: f32,
) -> f32 {
    if width == 0.0 {
        return left;
    }
    let Some(workspace_id) = state
        .selected_workspace_id
        .clone()
        .filter(|id| state.arena.is_pinned_to(id))
    else {
        return left;
    };
    let tab_width = workspace_tab::WIDTH.min((width - workspace_tab::GAP).max(82.0));
    let rect = Rect::from_min_size(
        pos2(left, cy - RAIL_HEIGHT * 0.5),
        vec2(tab_width, RAIL_HEIGHT),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(child.max_rect().intersect(ui.clip_rect()));
    let entry = Tab {
        id: "workspace_arena_tab",
        title: "Agent arena",
        tooltip: "Agent arena",
        icon: Icon::Swords,
        selected: state.active_view == ActiveView::Arena,
        loading: state
            .arena
            .session(Some(&workspace_id))
            .round
            .as_ref()
            .is_some_and(Round::active),
        pinned: true,
        close_label: "Close Agent arena",
    };
    match entry.show(&mut child, p, tab_width) {
        Some(Action::Select) => state.active_view = ActiveView::Arena,
        Some(Action::Close) => {
            for command in state.arena.close_workspace(&workspace_id) {
                state.send_cmd(command);
            }
            if state.active_view == ActiveView::Arena {
                state.active_view = ActiveView::Conversation;
            }
        }
        None => {}
    }
    left + width
}

fn role_label(ui: &mut Ui, p: &Palette, index: usize) -> egui::Pos2 {
    let color = [p.accent, p.status_merged, p.foreground][index];
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
        let at = rect.center();
        if index == 2 {
            let points = [vec2(0., -11.), vec2(11., 0.), vec2(0., 11.), vec2(-11., 0.)];
            ui.painter().add(egui::Shape::convex_polygon(
                points.map(|v| at + v).to_vec(),
                color,
                Stroke::NONE,
            ));
            ui.painter().circle_filled(at, 3., p.surface0);
        } else {
            ui.painter()
                .circle_filled(at, 11., color.linear_multiply(0.16));
            ui.painter()
                .circle_stroke(at, 10.5, Stroke::new(1.5, color));
            ui.painter().text(
                at,
                egui::Align2::CENTER_CENTER,
                ["A", "B"][index],
                ui_font(Weight::SemiBold, 12.),
                p.foreground,
            );
        }
        ui.label(
            RichText::new(ROLES[index])
                .font(ui_font(Weight::SemiBold, 14.))
                .color(p.foreground),
        );
        at
    })
    .inner
}

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let ws_id = state.selected_workspace_id.clone();
    let session = state.arena.session(ws_id.as_deref());
    let active = session.round.as_ref().is_some_and(Round::active);
    let setup = session.round.is_none();
    let page_id = if setup {
        "arena_setup"
    } else {
        "arena_results"
    };
    page(ui, page_id, if setup { PAGE_WIDTH } else { 1000. }, |ui| {
        let mut reset = false;
        page_header(
            ui,
            &p,
            "Agent arena",
            if setup {
                "Two independent proposals. One judge."
            } else {
                ""
            },
            |ui| {
                if active {
                    if TextButton::new(ButtonKind::Danger, "Stop round")
                        .show(ui, &p)
                        .clicked()
                    {
                        for command in state.arena.stop_for(ws_id.as_deref()) {
                            state.send_cmd(command);
                        }
                    }
                } else if !setup {
                    reset = TextButton::new(ButtonKind::Secondary, "New round")
                        .show(ui, &p)
                        .clicked();
                }
            },
        );
        if reset {
            state.arena.session_mut(ws_id.as_deref()).round = None;
            return;
        }
        let Some(round) = &state.arena.session(ws_id.as_deref()).round else {
            show_setup(ui, state);
            return;
        };
        ui.add(
            egui::Label::new(RichText::new(&round.prompt).size(16.))
                .wrap()
                .selectable(true),
        );
        ui.add_space(14.);
        let mut open = None;
        let judged = matches!(round.roles[2].stage, Stage::Answer(_));
        if judged {
            open = result(ui, state, round, 2);
            ui.add_space(16.);
            ui.separator();
            ui.add_space(12.);
        }
        if ui.available_width() >= 610. {
            ui.columns(2, |cols| {
                for (i, col) in cols.iter_mut().enumerate() {
                    if let Some(id) = result(col, state, round, i) {
                        open = Some(id);
                    }
                }
            });
        } else {
            open = result(ui, state, round, 0).or(open);
            ui.add_space(12.);
            ui.separator();
            open = result(ui, state, round, 1).or(open);
        }
        if !judged {
            ui.add_space(16.);
            ui.separator();
            open = result(ui, state, round, 2).or(open);
        }
        if let Some(id) = open {
            state.select_agent(id);
        }
    });
}

fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    let font = ui_font(Weight::Medium, 12.);
    ui.label(RichText::new(text).font(font).color(p.foreground_muted));
    ui.add_space(6.);
}

/// A [`select`] as wide as a field. Returns the row picked in its menu.
fn pick<T: Clone + PartialEq>(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    text: &str,
    width: f32,
    current: &T,
    rows: impl Iterator<Item = (T, String)>,
) -> Option<T> {
    let mut picked = None;
    let style = SelectStyle { width: Some(width), ..Default::default() };
    select(ui, p, id_salt, text, style, |ui| {
        for (value, label) in rows {
            let row = MenuRow { label: &label, selected: value == *current, ..Default::default() };
            if menu_row(ui, p, row).clicked() {
                picked = Some(value);
            }
        }
    });
    picked
}

fn show_setup(ui: &mut egui::Ui, state: &mut AppState) {
    let p = state.palette;
    let ws_id = state.selected_workspace_id.clone();
    let pinned_ws = ws_id.as_deref().filter(|id| state.arena.is_pinned_to(id));
    ui.spacing_mut().item_spacing.y = 0.;
    field_label(ui, &p, "Workspace");
    let width = ui.available_width();
    if let Some(id) = pinned_ws {
        let workspace_name = state
            .workspaces
            .get(id)
            .map_or(id, |workspace| workspace.display_name());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let (rect, _) = ui.allocate_exact_size(vec2(14., 18.), egui::Sense::hover());
            paint_icon(ui, Icon::Pin, rect.center(), 12., p.accent_bright);
            ui.label(
                RichText::new(workspace_name)
                    .font(ui_font(Weight::Medium, 13.))
                    .color(p.foreground),
            );
            ui.label(muted(&p, "· Pinned to this workspace"));
        });
    } else {
        if state.arena.session(ws_id.as_deref()).workspace.is_none() {
            state.arena.session_mut(ws_id.as_deref()).workspace = ws_id.clone();
        }
        let workspace_name = state
            .arena
            .session(ws_id.as_deref())
            .workspace
            .as_ref()
            .and_then(|id| state.workspaces.get(id))
            .map_or("Choose workspace", |workspace| workspace.display_name());
        let workspaces = state
            .sorted_workspace_ids
            .iter()
            .filter_map(|id| Some((id, state.workspaces.get(id)?)))
            .filter(|(_, workspace)| !workspace.directory().is_empty())
            .map(|(id, workspace)| (Some(id.clone()), workspace.display_name().to_owned()));
        let current = &state.arena.session(ws_id.as_deref()).workspace;
        if let Some(picked) = pick(ui, &p, "arena-workspace", workspace_name, width, current, workspaces) {
            state.arena.session_mut(ws_id.as_deref()).workspace = picked;
        }
    }
    ui.add_space(16.);
    field_label(ui, &p, "Question");
    let hint = "What should the agents solve?";
    growing_field(
        ui,
        &p,
        "arena-question",
        &mut state.arena.session_mut(ws_id.as_deref()).prompt,
        hint,
        width,
    );
    ui.add_space(24.);

    let mut anchors = [egui::Pos2::ZERO; 3];
    let bracket = 24.;
    let column = ui.available_rect_before_wrap();
    let column = column.with_min_x(column.left() + bracket);
    let providers = &state.providers;
    let choices = &mut state.arena.session_mut(ws_id.as_deref()).choices;
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
        for (index, choice) in choices.iter_mut().enumerate() {
            if choice.provider.is_empty()
                && let Some(provider) = providers
                    .iter()
                    .filter(|p| arena::available(p))
                    .nth(index)
                    .or_else(|| providers.iter().find(|p| arena::available(p)))
            {
                choice.provider.clone_from(&provider.provider);
            }
            ui.push_id(("arena-role", index), |ui| {
                anchors[index] = role_label(ui, &p, index);
                ui.add_space(8.);
                let (width, gap) = (ui.available_width(), 8.);
                let field = if width < 360. { width } else { ((width - gap) * 0.5).floor() };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(gap, gap);
                    let label = if choice.provider.is_empty() {
                        "Choose provider".into()
                    } else {
                        provider_name(providers, &choice.provider)
                    };
                    let rows = providers
                        .iter()
                        .filter(|p| arena::available(p))
                        .map(|p| (p.provider.clone(), provider_name(providers, &p.provider)));
                    let picked = pick(ui, &p, "provider", &label, field, &choice.provider, rows);
                    if let Some(provider) = picked.filter(|picked| *picked != choice.provider) {
                        choice.provider = provider;
                        choice.model = None;
                    }
                    let models = providers
                        .iter()
                        .find(|p| p.provider == choice.provider)
                        .and_then(|provider| provider.models.as_deref())
                        .unwrap_or_default();
                    let selected = choice.model.as_deref().map_or("Default model", |id| {
                        models
                            .iter()
                            .find(|model| model.id == id)
                            .map_or(id, |model| model.name())
                    });
                    let rows = models
                        .iter()
                        .filter(|model| !model.id.is_empty() && model.is_selectable != Some(false))
                        .map(|model| (Some(model.id.clone()), model.name().to_owned()));
                    let rows = std::iter::once((None, "Default model".to_owned())).chain(rows);
                    if let Some(model) = pick(ui, &p, "model", selected, field, &choice.model, rows) {
                        choice.model = model;
                    }
                });
                ui.add_space(20.);
            });
        }
    });
    let x = (anchors[0].x - bracket).round() + 0.5;
    let line = Stroke::new(1., p.border_accent);
    for (index, center) in anchors.into_iter().enumerate() {
        let y = center.y.round() + 0.5;
        ui.painter()
            .line_segment([pos2(x, y), pos2(center.x - 11., y)], line);
        if index == 2 {
            ui.painter()
                .line_segment([pos2(x, anchors[0].y.round()), pos2(x, y + 0.5)], line);
        }
    }
    ui.label(muted(&p, "The judge gets your question and both replies. All three chats stay in this workspace and use your normal agent permissions."));
    ui.add_space(16.);
    let reason = state.arena.session(ws_id.as_deref()).start_error(state);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let button = TextButton::new(ButtonKind::Primary, "Start round").icon(Icon::Swords);
        if ui
            .add_enabled_ui(reason.is_none(), |ui| button.show(ui, &p))
            .inner
            .clicked()
        {
            arena::start(state);
            ui.ctx().request_repaint();
        }
        if let Some(reason) = reason {
            ui.add(egui::Label::new(muted(&p, reason)).wrap());
        }
    });
}

fn result(ui: &mut egui::Ui, state: &AppState, round: &Round, index: usize) -> Option<String> {
    let role = &round.roles[index];
    let provider = provider_name(&state.providers, &role.choice.provider);
    let p = &state.palette;
    role_label(ui, p, index);
    ui.weak(match &role.choice.model {
        Some(model) => format!("{provider} · {model}"),
        None => provider,
    });
    let open = role
        .agent_id
        .as_ref()
        .filter(|id| state.agents.contains_key(*id))
        .filter(|_| {
            TextButton::new(ButtonKind::Ghost, "Open chat")
                .show(ui, p)
                .clicked()
        })
        .cloned();
    match &role.stage {
        Stage::Waiting => {
            ui.weak("Waiting for both proposals…");
        }
        Stage::Creating(..) => {
            ui.weak("Starting agent…");
        }
        Stage::Running
            if role
                .agent_id
                .as_ref()
                .and_then(|id| state.agents.get(id))
                .is_some_and(|agent| agent.snapshot.agent_status() == AgentStatus::NeedsInput) =>
        {
            ui.label("Open the chat to answer the agent.");
        }
        Stage::Running => {
            ui.weak("Working…");
        }
        Stage::Reading(..) => {
            ui.weak("Reading reply…");
        }
        Stage::Answer(answer) => {
            ui.add_space(6.);
            super::timeline::show_markdown(
                ui,
                p,
                answer,
                crate::markdown::MdStyle {
                    font_size: state.config.content_font_size,
                    code_font_size: state.config.code_font_size,
                    muted: false,
                },
                None,
            );
        }
        Stage::Failed(error) => {
            ui.colored_label(p.status_danger, error);
        }
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_keeps_the_match_and_action_visible_at_both_widths() {
        for width in [340., 980.] {
            let (ctx, mut state) = super::super::tests::test_ctx_and_state();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(width, 1100.),
                )),
                ..Default::default()
            };
            ctx.run_ui(input.clone(), |ui| show(ui, &mut state))
                .textures_delta
                .clear();
            let mut output = ctx.run_ui(input, |ui| show(ui, &mut state));
            output.textures_delta.clear();
            let mut previous = 0.;
            for label in [
                "Agent arena",
                "Proposal A",
                "Proposal B",
                "Judge",
                "Start round",
            ] {
                let text = output
                    .shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some(text),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {width}"));
                assert!(
                    text.pos.y > previous && text.pos.x + text.galley.size().x <= width,
                    "{label} at {width}"
                );
                previous = text.pos.y;
            }
            for item in &output.shapes {
                if let egui::Shape::Text(text) = &item.shape {
                    let right = text.pos.x + text.galley.size().x;
                    assert!(right <= width - 16., "{} ends at {right} of {width}", text.galley.text());
                }
            }
        }
    }

    #[test]
    fn opening_arena_pins_it_to_the_active_workspace() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        for (id, name) in [("ws-a", "Alpha"), ("ws-b", "Beta")] {
            state.workspaces.insert(
                id.into(),
                crate::protocol::WorkspaceDescriptor {
                    id: id.into(),
                    name: name.into(),
                    workspace_directory: Some(format!("/{id}")),
                    ..Default::default()
                },
            );
        }
        state.selected_workspace_id = Some("ws-a".into());
        state.open_view(ActiveView::Arena);
        assert!(state.arena.is_pinned_to("ws-a"));
        assert!(!state.arena.is_pinned_to("ws-b"));
        assert!(rail_width(&state, 600.) > 0.);

        state.selected_workspace_id = Some("ws-b".into());
        assert_eq!(rail_width(&state, 600.), 0.);

        state.selected_workspace_id = Some("ws-a".into());
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(980., 900.))),
            ..Default::default()
        };
        let p = state.palette;
        let width = rail_width(&state, 600.);
        let mut output = ctx.run_ui(input, |ui| {
            assert_eq!(show_rail(ui, &mut state, &p, 0., width, 20.), width);
            show(ui, &mut state);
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
        assert!(texts.iter().any(|t| t == "Alpha"), "{texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("Pinned to this workspace")),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|t| t == "Choose workspace"), "{texts:?}");
    }
}
