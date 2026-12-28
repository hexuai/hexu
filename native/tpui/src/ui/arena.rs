mod anime;
mod art;
mod canvas;
mod stage;

use crate::arena::fight::{Activity, Bout, Corner, Doing, Fight, Ruling, audio};
use crate::arena::{self, ModelChoice, ROLES, Round, Stage, Theme};
use crate::protocol::{AgentStatus, ProviderSnapshotEntry};
use crate::sound::effects::Effects;
use crate::state::{ActiveView, AppState, model_name, provider_name};

use super::plugins::PAGE_WIDTH;
use super::widgets::{
    ButtonKind, IconButton, MenuRow, SelectStyle, TextButton, growing_field, menu_row, muted, page, page_column, page_header,
    paint_icon, segmented_control, select,
};
use super::workspace_tab::{Action, Rail, Tab};
use crate::icons::Icon;
use crate::theme::{Palette, ui_font};
use art::Art;
use egui::{
    Color32, Id, Rect, RichText, Role, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use fastframe_fonts::Weight;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(16);
/// Between frames while the window has no focus.
const SLOW_FRAME: Duration = Duration::from_millis(66);
/// Longer than the victory cheer, the last and longest clip.
const AUDIO_IDLE: Duration = Duration::from_secs(4);
const TITLE: &str = "Agent arena";

pub fn rail(ui: &Ui, state: &AppState, available: f32) -> Rail {
    let pinned = state
        .arena
        .is_pinned_for_active(state.selected_workspace_id.as_deref());
    Rail::new(ui, pinned.then_some(TITLE).into_iter(), true, available)
}

pub fn show_rail(ui: &mut Ui, state: &mut AppState, p: &Palette, left: f32, rail: &Rail, cy: f32) -> f32 {
    let Some(workspace_id) = state
        .selected_workspace_id
        .clone()
        .filter(|id| state.arena.is_pinned_to(id))
    else {
        return left;
    };
    let entry = Tab {
        id: "workspace_arena_tab",
        title: TITLE,
        tooltip: TITLE,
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
    match rail.show(ui, p, "workspace_arena_tab", (left, cy), std::iter::once(entry)) {
        Some((_, Action::Select)) => state.active_view = ActiveView::Arena,
        Some((_, Action::Close)) => {
            for command in state.arena.close_workspace(&workspace_id) {
                state.send_cmd(command);
            }
            if state.active_view == ActiveView::Arena {
                state.active_view = ActiveView::Conversation;
            }
        }
        None => {}
    }
    left + rail.width
}

/// The stage and its audio live only while the arena is open.
#[derive(Clone)]
struct Show {
    theme: Theme,
    art: Arc<OnceLock<Art>>,
    badges: [Option<(Icon, u32, TextureHandle)>; 2],
    last: f64,
    player: Option<Arc<Effects>>,
    last_sound: f64,
    workspace: Option<Arc<str>>,
}

fn show_id() -> Id {
    Id::unique("arena-show")
}

pub fn release(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Show>(show_id()));
}

/// The screen pixels an art pixel takes and the part of the stage that is shown.
fn frame_stage(width: f32, height: f32, ppp: f32, lobby: bool) -> (f32, stage::View) {
    const LEAST_WIDTH: f32 = 400.0;
    const LEAST_ROWS: f32 = 160.0;
    let (across, down) = (width * ppp, height * ppp);
    let zoom = (across / LEAST_WIDTH).min(down / LEAST_ROWS).floor().max(1.0);
    let width = (across / zoom / 2.0).floor() * 2.0;
    let width = width.min(art::STAGE.x);
    let height = (down / zoom).floor().clamp(LEAST_ROWS, art::STAGE.y);
    let view = stage::View {
        left: (art::STAGE.x - width) * 0.5,
        // The sky goes first. Before a round the pit may go as well.
        top: ((art::STAGE.y - height) * if lobby { 0.5 } else { 1.0 }).floor(),
        width,
        height,
    };
    (zoom, view)
}

/// A provider's logo as pixels for the banner of a side.
fn badge(ctx: &egui::Context, kept: &mut Option<(Icon, u32, TextureHandle)>, icon: Icon, size: u32) -> Option<TextureHandle> {
    if let Some((known, at, texture)) = kept
        && *known == icon
        && *at == size
    {
        return Some(texture.clone());
    }
    let hint = egui::SizeHint::Size { width: size, height: size, maintain_aspect_ratio: true };
    let mut image = egui_extras::image::load_svg_bytes_with_size(icon.bytes(), hint, &Default::default()).ok()?;
    for pixel in image.pixels_mut() {
        *pixel = if pixel.a() > 96 { Color32::WHITE } else { Color32::TRANSPARENT };
    }
    let texture = ctx.load_texture("arena-badge", image, TextureOptions::NEAREST);
    *kept = Some((icon, size, texture.clone()));
    Some(texture)
}

/// What the fighters are called: their provider, or their model where both have the same one.
fn fighter_names(providers: &[ProviderSnapshotEntry], choices: [&ModelChoice; 2]) -> [String; 2] {
    let [a, b] = choices;
    if a.provider.is_empty() || b.provider.is_empty() {
        return [ROLES[0].to_owned(), ROLES[1].to_owned()];
    }
    let provider = |choice: &ModelChoice| provider_name(providers, &choice.provider);
    if a.provider != b.provider {
        return [provider(a), provider(b)];
    }
    match (&a.model, &b.model) {
        (Some(first), Some(second)) if first != second => {
            [first, second].map(|id| model_name(providers, &a.provider, id).to_owned())
        }
        _ => ["A", "B"].map(|letter| format!("{} {letter}", provider(a))),
    }
}

fn status_line(corner: Corner, activity: &Activity, fight: &Fight, side: usize, theme: Theme) -> String {
    match fight.winner() {
        Some(winner) if winner == side && fight.is_over() => return "Champion".into(),
        Some(winner) if winner != side && fight.is_over() => {
            return art::set(theme).prey.into();
        }
        Some(winner) => return if winner == side { "Finishing it" } else { "Begs for mercy" }.into(),
        None => {}
    }
    match (corner, &activity.doing) {
        (Corner::Arriving, _) => "Entering".into(),
        (Corner::Waiting, _) => "Needs you".into(),
        (Corner::Done, _) => "Answer ready".into(),
        (Corner::Fallen, _) => "Out of the round".into(),
        (Corner::Fighting, Some(Doing::Thinking)) => "Thinking".into(),
        (Corner::Fighting, Some(Doing::Writing)) => "Writing".into(),
        (Corner::Fighting, Some(Doing::Tool(name))) => format!("Uses {name}"),
        (Corner::Fighting, None) => "Working".into(),
    }
}

/// The picture of the round. `height` is the most it may take. Returns whether the picture is about
/// to reveal the verdict, so the text below does not give it away.
fn show_stage(ui: &mut Ui, state: &mut AppState, height: f32) -> bool {
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let theme = state.arena.theme();
    let workspace = state.selected_workspace_id.clone();
    let workspace = workspace.as_deref();
    let mut show = ctx.data(|d| d.get_temp::<Show>(show_id())).filter(|show| show.theme == theme).unwrap_or_else(|| Show {
        theme,
        art: art::load(&ctx, theme),
        badges: [None, None],
        last: ui.input(|i| i.time),
        player: None,
        last_sound: 0.0,
        workspace: workspace.map(Arc::from),
    });

    let (zoom, view) = frame_stage(ui.available_width(), height, ppp, state.arena.session(workspace).round.is_none());
    let size = vec2(view.width, view.height) * zoom / ppp;
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
    let left = ((row.left() + (row.width() - size.x) * 0.5) * ppp).round() / ppp;
    let rect = Rect::from_min_size(pos2(left, (row.top() * ppp).round() / ppp), size);

    let asks = |id: &str| {
        state.agents.get(id).is_some_and(|agent| agent.snapshot.agent_status() == AgentStatus::NeedsInput)
    };
    let waiting = Bout { corners: [Corner::Arriving; 2], ruling: Ruling::None };
    let bout = state.arena.session(workspace).round.as_ref().map_or(waiting, |round| round.bout(asks));
    let (now, dt, focused) = ui.input(|i| (i.time, i.time - show.last, i.focused));
    show.last = now;
    let visible = ui.is_rect_visible(rect);

    if show.workspace.as_deref() != workspace {
        show.workspace = workspace.map(Arc::from);
        show.player = None;
    }
    if show.player.as_ref().is_some_and(|player| player.has_failed()) {
        state.arena.session_mut(workspace).sound_enabled = false;
        state.show_toast("No audio player available for arena sounds");
    }
    let session = state.arena.session_mut(workspace);
    let fight = session.fight.get_or_insert_with(Fight::lobby);
    let audible = session.sound_enabled && visible && session.round.is_some();
    if !audible || now - show.last_sound >= AUDIO_IDLE.as_secs_f64() {
        show.player = None;
    }
    let before = audible.then(|| audio::Frame::capture(fight));
    let mut idle = [Activity::default(), Activity::default()];
    let [a, b] = match &mut session.round {
        Some(round) => {
            let [a, b, _] = &mut round.roles;
            [&mut a.activity, &mut b.activity]
        }
        None => idle.each_mut(),
    };
    if !state.config.animate_interface {
        fight.still(bout);
    } else if visible {
        fight.advance(dt as f32, bout, [a, b]);
        ctx.request_repaint_after(if focused { FRAME } else { SLOW_FRAME });
    }
    if let Some(before) = before {
        before.play(fight, art::set(theme).wet, |sample| {
            if !cfg!(test) {
                show.player.get_or_insert_with(|| Arc::new(Effects::start())).play(sample);
                show.last_sound = now;
                ctx.request_repaint_after(AUDIO_IDLE);
            }
        });
    }

    let fight = session.fight.as_ref().expect("the fight is set above");
    let round = session.round.as_ref();
    let choices = [0, 1].map(|side| round.map_or(&session.choices[side], |round| &round.roles[side].choice));
    let mut names = fighter_names(&state.providers, choices);
    let cards = std::array::from_fn(|side| {
        let choice = choices[side];
        let icon = Icon::for_provider(&choice.provider);
        let name = std::mem::take(&mut names[side]);
        let status = round.map_or_else(String::new, |round| {
            status_line(bout.corners[side], &round.roles[side].activity, fight, side, theme)
        });
        let radius = show.art.get().map_or(0.0, |art| art.set.disc);
        let badge = (radius > 0.0 && !choice.provider.is_empty())
            .then(|| badge(&ctx, &mut show.badges[side], icon, (radius * 1.3) as u32))
            .flatten();
        stage::Card { name, status, badge }
    });
    response.widget_info(|| {
        let label = match fight.winner() {
            Some(winner) if fight.is_over() => format!("{} wins the duel", cards[winner].name),
            _ => format!("{} against {}", cards[0].name, cards[1].name),
        };
        egui::WidgetInfo::labeled(Role::Image, true, label)
    });
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 0.0, Color32::from_rgb(18, 12, 28));
    if visible && let Some(art) = show.art.get() {
        let notice = (bout.ruling == Ruling::Deliberating).then_some("The judge is thinking");
        let unit = zoom / ppp;
        let origin = rect.min - vec2(0.0, view.top * unit);
        let mut canvas = canvas::Canvas::new(painter, origin, unit, view.left);
        stage::paint(&mut canvas, art, fight, view, &cards, notice);
    }
    ctx.data_mut(|d| d.insert_temp(show_id(), show));
    visible && fight.in_suspense(bout.ruling)
}

/// The colours of the two fighters and the judge, as on the stage.
fn role_color(p: &Palette, index: usize) -> Color32 {
    [Color32::from_rgb(74, 144, 226), Color32::from_rgb(222, 84, 70), p.foreground][index]
}

fn role_label(ui: &mut Ui, p: &Palette, index: usize) {
    let color = role_color(p, index);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let (rect, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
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
    });
}

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let workspace = state.selected_workspace_id.clone();
    let workspace = workspace.as_deref();
    let round = &state.arena.session(workspace).round;
    let active = round.as_ref().is_some_and(Round::active);
    let setup = round.is_none();
    let page_id = if setup {
        "arena_setup"
    } else {
        "arena_results"
    };
    // The widest stage that still fits its height, and no wider than its picture.
    let ppp = ui.ctx().pixels_per_point();
    let room = ui.clip_rect().height();
    // The fields of a new round take about 490 points.
    let stage_height = if setup { (room * 0.42).min(330.0).max(room - 490.0) } else { room * 0.62 };
    let avail = ui.available_width();
    let (zoom, _) = frame_stage(page_column(avail, f32::INFINITY), stage_height, ppp, setup);
    let stage_width = (art::STAGE.x * zoom / ppp).max(PAGE_WIDTH);
    // The picture may be wider than a page. The title and the text start where they do elsewhere.
    let margin = |max_width: f32| ((avail - page_column(avail, max_width)) * 0.5).floor();
    let inset = margin(PAGE_WIDTH) - margin(stage_width);
    page(ui, page_id, stage_width, |ui| {
        let mut reset = false;
        let mut replay = false;
        let theme = state.arena.theme();
        let mut picked_theme = None;
        in_column(ui, inset, |ui| {
            let roomy = ui.available_width() >= 780.0;
            page_header(
                ui,
                &p,
                "Agent arena",
                if setup {
                    "Two agents fight over your question. A third decides who survives."
                } else {
                    ""
                },
                |ui| {
                    let enabled = &mut state.arena.session_mut(workspace).sound_enabled;
                    let (icon, tip) = if *enabled {
                        (Icon::Volume2, "Mute arena sounds")
                    } else {
                        (Icon::VolumeX, "Unmute arena sounds")
                    };
                    if IconButton::new(icon, tip).active(*enabled).show(ui, &p).clicked() {
                        *enabled = !*enabled;
                    }
                    if active {
                        if TextButton::new(ButtonKind::Danger, "Stop round")
                            .show(ui, &p)
                            .clicked()
                        {
                            for command in state.arena.stop_for(workspace) {
                                state.send_cmd(command);
                            }
                        }
                    } else if !setup {
                        reset = TextButton::new(ButtonKind::Secondary, "New round")
                            .show(ui, &p)
                            .clicked();
                        let ended = state.arena.session(workspace).fight.as_ref().is_some_and(|fight| fight.winner().is_some() && fight.is_over());
                        replay = roomy
                            && ended
                            && state.config.animate_interface
                            && TextButton::new(ButtonKind::Ghost, "Watch the end again").show(ui, &p).clicked();
                    }
                    if roomy {
                        picked_theme = theme_switch(ui, &p, theme);
                    }
                },
            );
            if !roomy && setup {
                picked_theme = theme_switch(ui, &p, theme);
                ui.add_space(12.0);
            }
        });
        if let Some(theme) = picked_theme {
            state.arena.set_theme(theme);
        }
        if reset || replay {
            ui.ctx().data_mut(|d| {
                if let Some(mut show) = d.get_temp::<Show>(show_id()) {
                    show.player = None;
                    d.insert_temp(show_id(), show);
                }
            });
        }
        if reset {
            let session = state.arena.session_mut(workspace);
            session.round = None;
            session.fight = None;
            return;
        }
        if replay && let Some(fight) = &mut state.arena.session_mut(workspace).fight {
            fight.replay();
        }
        let suspense = show_stage(ui, state, stage_height);
        ui.add_space(20.0);
        in_column(ui, inset, |ui| show_text(ui, state, suspense));
    });
}

/// Lays out content `inset` points in from both sides.
fn in_column(ui: &mut Ui, inset: f32, content: impl FnOnce(&mut Ui)) {
    let column = ui.available_rect_before_wrap().shrink2(vec2(inset, 0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), content);
}

fn theme_switch(ui: &mut Ui, p: &Palette, theme: Theme) -> Option<Theme> {
    let width = ui.available_width();
    if width >= 390.0 {
        return segmented_control(ui, p, &Theme::ALL, theme);
    }
    let label = Theme::ALL.iter().find(|(value, _)| *value == theme).map_or("", |(_, label)| label);
    let rows = Theme::ALL.into_iter().map(|(value, label)| (value, label.to_owned()));
    pick(ui, p, "arena-theme", label, width, &theme, rows)
}

/// The fields of a new round, or the question, the proposals and the verdict of the current one.
fn show_text(ui: &mut Ui, state: &mut AppState, suspense: bool) {
    let Some(round) = &state.arena.session(state.selected_workspace_id.as_deref()).round else {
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
    let judged = matches!(round.roles[2].stage, Stage::Answer(_)) && !suspense;
    if judged {
        open = result(ui, state, round, 2, false);
        ui.add_space(16.);
        ui.separator();
        ui.add_space(12.);
    }
    if ui.available_width() >= 610. {
        ui.columns(2, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                if let Some(id) = result(col, state, round, i, false) {
                    open = Some(id);
                }
            }
        });
    } else {
        open = result(ui, state, round, 0, false).or(open);
        ui.add_space(12.);
        ui.separator();
        open = result(ui, state, round, 1, false).or(open);
    }
    if !judged {
        ui.add_space(16.);
        ui.separator();
        open = result(ui, state, round, 2, suspense).or(open);
    }
    if let Some(id) = open {
        state.select_agent(id);
    }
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

/// The provider and model of one role, the model below the provider or beside it.
fn role_fields(ui: &mut Ui, p: &Palette, providers: &[ProviderSnapshotEntry], choice: &mut ModelChoice, index: usize) {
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
        role_label(ui, p, index);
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
            let picked = pick(ui, p, "provider", &label, field, &choice.provider, rows);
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
            if let Some(model) = pick(ui, p, "model", selected, field, &choice.model, rows) {
                choice.model = model;
            }
        });
    });
}

fn show_setup(ui: &mut egui::Ui, state: &mut AppState) {
    let p = state.palette;
    let ws_id = state.selected_workspace_id.clone();
    ui.spacing_mut().item_spacing.y = 0.;
    let providers = &state.providers;
    let choices = &mut state.arena.session_mut(ws_id.as_deref()).choices;
    if ui.available_width() >= 610. {
        // Each below its place on the stage.
        ui.spacing_mut().item_spacing.x = 24.;
        ui.columns(3, |cols| {
            for (col, index) in cols.iter_mut().zip([0, 2, 1]) {
                role_fields(col, &p, providers, &mut choices[index], index);
            }
        });
    } else {
        for (index, choice) in choices.iter_mut().enumerate() {
            role_fields(ui, &p, providers, choice, index);
            ui.add_space(16.);
        }
    }
    ui.add_space(20.);
    let width = ui.available_width();
    field_label(ui, &p, "Question");
    let hint = "What should the agents solve?";
    let prompt = &mut state.arena.session_mut(ws_id.as_deref()).prompt;
    growing_field(ui, &p, "arena-question", prompt, hint, width);
    ui.add_space(16.);
    field_label(ui, &p, "Workspace");
    let pinned_ws = ws_id.as_deref().filter(|id| state.arena.is_pinned_to(id));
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

/// One agent and its reply. `sealed` holds the reply back.
fn result(ui: &mut egui::Ui, state: &AppState, round: &Round, index: usize, sealed: bool) -> Option<String> {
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
        Stage::Answer(_) if sealed => {
            ui.weak("The judge has decided…");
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
    fn sound_is_opt_in_for_each_arena() {
        for width in [340.0, 980.0] {
            let (ctx, mut state) = super::super::tests::test_ctx_and_state();
            ctx.enable_accesskit();
            state.selected_workspace_id = Some("first".into());
            state.arena.open_in_workspace(Some("first"));
            state.arena.open_in_workspace(Some("second"));
            let frame = |state: &mut AppState, events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 900.))),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| show(ui, state));
                let update = output.platform_output.accesskit_update.take().unwrap();
                output.drop_without_applying_deltas();
                update
            };
            assert!(!state.arena.session(Some("first")).sound_enabled);
            for (tip, enabled) in [("Unmute arena sounds", true), ("Mute arena sounds", false)] {
                let update = frame(&mut state, vec![]);
                let (_, node) = update.nodes.iter().find(|(_, node)| node.label() == Some(tip)).expect(tip);
                let rect = node.bounds().unwrap();
                let pos = pos2((rect.x0 + rect.x1) as f32 * 0.5, (rect.y0 + rect.y1) as f32 * 0.5);
                frame(&mut state, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(&mut state, vec![egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                    }]);
                }
                assert_eq!(state.arena.session(Some("first")).sound_enabled, enabled);
                assert!(!state.arena.session(Some("second")).sound_enabled);
            }
        }
    }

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
                    text.pos.y > 0. && text.pos.x + text.galley.size().x <= width,
                    "{label} at {width}"
                );
                assert!(label != "Start round" || text.pos.y > previous, "{label} at {width}");
                previous = text.pos.y.max(previous);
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
    fn fighters_of_one_provider_have_different_names() {
        let choice = |provider: &str, model: Option<&str>| ModelChoice {
            provider: provider.into(),
            model: model.map(Into::into),
        };
        let names = |a: ModelChoice, b: ModelChoice| fighter_names(&[], [&a, &b]);
        let [a, b] = names(choice("claude", None), choice("codex", None));
        assert!(a != b && !a.is_empty());
        assert_eq!(names(choice("claude", Some("opus")), choice("claude", Some("sonnet"))), ["opus", "sonnet"]);
        let [a, b] = names(choice("claude", Some("opus")), choice("claude", Some("opus")));
        assert!(a.ends_with(" A") && b.ends_with(" B") && a[..a.len() - 1] == b[..b.len() - 1]);
        assert_eq!(names(choice("", None), choice("claude", None)), [ROLES[0], ROLES[1]]);
    }

    /// Shows the arena for `seconds` and returns the texts of the last frame.
    fn watch(ctx: &egui::Context, state: &mut AppState, clock: &mut f64, seconds: f64) -> Vec<String> {
        let mut texts = Vec::new();
        let end = *clock + seconds;
        while *clock < end {
            *clock += 1.0 / 30.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 900.))),
                time: Some(*clock),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| show(ui, state));
            output.textures_delta.clear();
            texts = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        texts
    }

    #[test]
    fn a_round_is_fought_to_the_end_in_every_theme() {
        for (theme, _) in Theme::ALL {
            let (ctx, mut state) = super::super::tests::test_ctx_and_state();
            state.connection = crate::state::ConnectionState::Connected(Default::default());
            state.providers.push(ProviderSnapshotEntry { provider: "claude".into(), ..Default::default() });
            let workspace = crate::protocol::WorkspaceDescriptor {
                id: "ws".into(),
                workspace_directory: Some("/repo".into()),
                ..Default::default()
            };
            state.workspaces.insert("ws".into(), workspace);
            state.selected_workspace_id = Some("ws".into());
            state.arena.open_in_workspace(Some("ws"));
            state.arena.session_mut(Some("ws")).prompt = "Which queue?".into();
            state.arena.set_theme(theme);
            let mut clock = 0.0;
            let setup = watch(&ctx, &mut state, &mut clock, 0.5);
            assert!(setup.iter().any(|text| text == "Start round"));
            assert!(state.arena.session(Some("ws")).fight.as_ref().unwrap().is_lobby());

            arena::start(&mut state);
            let answers = ["Use one writer.", "Use shards.", "Winner: B\n\nIt scales."];
            for (role, answer) in state.arena.session_mut(Some("ws")).round.as_mut().unwrap().roles.iter_mut().zip(answers) {
                role.stage = Stage::Answer(answer.into());
            }
            let told = |texts: &[String]| texts.iter().any(|text| text.contains("It scales."));
            assert!(!told(&watch(&ctx, &mut state, &mut clock, 1.0)), "the picture tells the verdict first");
            assert!(told(&watch(&ctx, &mut state, &mut clock, 8.0)));
            assert_eq!(state.arena.session(Some("ws")).fight.as_ref().unwrap().winner(), Some(1));
            let texts = watch(&ctx, &mut state, &mut clock, 9.0);
            assert!(state.arena.session(Some("ws")).fight.as_ref().unwrap().is_over());
            assert!(texts.iter().any(|text| text == "Watch the end again"));
            assert!(texts.iter().any(|text| text.contains("Use shards.")), "{texts:?}");

            release(&ctx);
            assert!(ctx.data(|d| d.get_temp::<Show>(show_id())).is_none());
        }
    }

    #[test]
    fn the_stage_takes_whole_pixels_and_stays_in_its_room() {
        for (width, height, ppp) in [(308., 500., 1.), (952., 530., 1.), (952., 530., 2.), (1880., 860., 1.), (700., 200., 1.5)] {
            for lobby in [false, true] {
                let (zoom, view) = frame_stage(width, height, ppp, lobby);
                assert_eq!(zoom, zoom.round());
                assert!(view.width * zoom <= width * ppp && view.width <= art::STAGE.x);
                assert!(view.height * zoom <= (height * ppp).max(160.), "{width} {height} {ppp}");
                assert!(view.top >= 0. && view.top + view.height <= art::STAGE.y);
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
        let rail_width = |state: &AppState| {
            let mut width = 0.;
            let mut output = ctx.run_ui(Default::default(), |ui| width = rail(ui, state, 600.).width);
            output.textures_delta.clear();
            width
        };
        assert!(rail_width(&state) > 0.);

        state.selected_workspace_id = Some("ws-b".into());
        assert_eq!(rail_width(&state), 0.);

        state.selected_workspace_id = Some("ws-a".into());
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(980., 900.))),
            ..Default::default()
        };
        let p = state.palette;
        let mut output = ctx.run_ui(input, |ui| {
            let tabs = rail(ui, &state, 600.);
            assert_eq!(show_rail(ui, &mut state, &p, 0., &tabs, 20.), tabs.width);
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
