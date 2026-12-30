//! Interactive embedded Paseo Browser workspace tab.

use super::workspace_tab::{Action, Rail, Tab};
use crate::browser::{
    BrowserCommand, BrowserKeyKind, BrowserMouseButton, BrowserMouseKind, BrowserTabSummary,
    PageDialog, normalize_browser_url, open_external_url,
};
use crate::icons::Icon;
use crate::protocol::browser_tools_patch;
use crate::client::UiCommand;
use crate::state::{ActiveView, AppState};
use crate::tabs_layout::{PaneContent, SplitAxis};
use crate::theme::{Palette, ui_row};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, TextButton, Tone, confirm_dialog, empty_state, hairline,
    muted, notice, paint_spinner, text_field,
};
use egui::{
    Align, Color32, CornerRadius, Event, Id, Key, Layout, Modifiers, PointerButton, Pos2, Rect,
    Sense, Ui, UiBuilder, Vec2,
};

const MARGIN: f32 = 8.0;

fn visible_tabs(state: &AppState) -> impl Iterator<Item = &BrowserTabSummary> {
    let workspace = state.selected_workspace_id.as_deref();
    let matches_workspace = move |tab: &BrowserTabSummary| {
        workspace.is_none_or(|id| tab.workspace_id == id || tab.workspace_id.is_empty())
    };
    let has_workspace_tabs = state.browser.tabs.iter().any(matches_workspace);
    state
        .browser
        .tabs
        .iter()
        .filter(move |tab| !has_workspace_tabs || matches_workspace(tab))
}

fn active_tab(state: &AppState) -> Option<&BrowserTabSummary> {
    visible_tabs(state)
        .find(|t| state.browser.selected_tab_id.as_ref() == Some(&t.browser_id))
        .or_else(|| visible_tabs(state).last())
}

/// Takes the tab off the screen at once. The engine can be busy for seconds before it closes it.
fn close_tab(state: &mut AppState, browser_id: String) {
    let browser = &mut state.browser;
    browser.tabs.retain(|tab| tab.browser_id != browser_id);
    browser.textures.remove(&browser_id);
    browser.closing.insert(browser_id.clone());
    if let Some(handle) = &browser.handle {
        handle.close_tab(browser_id.clone());
    }
    let selected = active_tab(state).map(|tab| tab.browser_id.clone());
    state.browser.selected_tab_id = selected;
    state.remove_browser_from_splits(&browser_id);
}

pub fn close_active_tab(state: &mut AppState) {
    if let Some(tab) = active_tab(state) {
        close_tab(state, tab.browser_id.clone());
    }
}

/// Short display title and loading indicator for a browser tab ID, used in split pane headers and drag ghosts.
pub(crate) fn browser_title(state: &AppState, browser_id: Option<&str>) -> (String, bool) {
    let tab = browser_id
        .and_then(|id| state.browser.tabs.iter().find(|t| t.browser_id == id))
        .or_else(|| browser_id.is_none().then(|| active_tab(state)).flatten());
    match tab {
        Some(t) => (tab_label(t), t.is_loading),
        None => ("Browser".to_owned(), false),
    }
}

pub fn show_browser_tab(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    ui.spacing_mut().item_spacing.y = 0.0;
    let active_tab = active_tab(state).cloned();
    if let Some(ref tab) = active_tab
        && state.browser.selected_tab_id.as_deref() != Some(tab.browser_id.as_str())
    {
        state.browser.selected_tab_id = Some(tab.browser_id.clone());
    }

    show_navigation_bar_for(ui, state, &p, active_tab.as_ref(), None);

    let tab_error = active_tab.as_ref().and_then(|tab| tab.error.as_ref());
    if let Some(err) = state.browser.error.as_ref().or(tab_error) {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                notice(ui, &p, Icon::CircleAlert, Tone::Danger, err);
            });
    }

    if !active_tab.as_ref().is_some_and(|tab| tab.dialog.is_some()) {
        state.browser.prompt_draft = None;
    }
    let Some(tab) = active_tab else {
        state.sync_browser_screencast(false);
        show_empty_browser(ui, state, &p, None);
        return;
    };

    if is_blank(&tab) && !tab.is_loading && tab.title.trim().is_empty() {
        state.sync_browser_screencast(false);
        show_blank_tab(ui, state, &p, &tab);
        return;
    }
    state.sync_browser_screencast(true);
    show_viewport_for(ui, state, &p, &tab, None, true);
    if let Some(dialog) = &tab.dialog {
        show_page_dialog(ui, state, &p, &tab, dialog);
    }
}

/// Renders an embedded browser tab inside a split pane, returning the tab ID if screencasting is needed.
pub fn show_browser_in_pane(
    ui: &mut Ui,
    state: &mut AppState,
    pane_id: u64,
    browser_id: Option<&str>,
    is_active: bool,
) -> Option<String> {
    let p = state.palette;
    ui.spacing_mut().item_spacing.y = 0.0;
    let tab = browser_id
        .and_then(|id| state.browser.tabs.iter().find(|t| t.browser_id == id))
        .or_else(|| browser_id.is_none().then(|| active_tab(state)).flatten())
        .cloned();

    show_navigation_bar_for(ui, state, &p, tab.as_ref(), Some(pane_id));

    let tab_error = tab.as_ref().and_then(|t| t.error.as_ref());
    if let Some(err) = state.browser.error.as_ref().or(tab_error) {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                notice(ui, &p, Icon::CircleAlert, Tone::Danger, err);
            });
    }

    let Some(tab) = tab else {
        show_empty_browser(ui, state, &p, Some(pane_id));
        return None;
    };

    if is_blank(&tab) && !tab.is_loading && tab.title.trim().is_empty() {
        show_blank_tab(ui, state, &p, &tab);
        return None;
    }
    show_viewport_for(ui, state, &p, &tab, Some(pane_id), is_active);
    if let Some(dialog) = &tab.dialog {
        show_page_dialog(ui, state, &p, &tab, dialog);
    }
    Some(tab.browser_id)
}

/// Whether the page in view waits for an answer of the user.
pub fn is_dialog_open(state: &AppState) -> bool {
    if state.active_view == ActiveView::Browser {
        return active_tab(state).is_some_and(|tab| tab.dialog.is_some());
    }
    if state.active_view == ActiveView::Conversation
        && let Some(layout) = &state.split_layout
    {
        return layout.visible_browsers().iter().any(|bid| {
            state
                .browser
                .tabs
                .iter()
                .any(|t| t.browser_id == *bid && t.dialog.is_some())
        });
    }
    false
}

/// Asks the user what the page asks. The page stands still until the answer.
fn show_page_dialog(ui: &mut Ui, state: &mut AppState, p: &Palette, tab: &BrowserTabSummary, dialog: &PageDialog) {
    const WIDTH: f32 = 420.0;
    let is_leaving = dialog.kind == "beforeunload";
    let (title, message, confirm) = if is_leaving {
        ("Leave this page?".to_owned(), "Your changes may not be saved.", "Leave")
    } else {
        (format!("{} asks", site(&tab.url)), dialog.message.as_str(), "OK")
    };
    let mut entered = false;
    let content = |ui: &mut Ui| {
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.add(egui::Label::new(muted(p, message)).wrap());
        });
        if dialog.kind != "prompt" {
            return;
        }
        let is_new = state.browser.prompt_draft.as_ref().is_none_or(|(id, _)| *id != tab.browser_id);
        if is_new {
            state.browser.prompt_draft = Some((tab.browser_id.clone(), dialog.default_text.clone()));
        }
        if let Some((_, draft)) = &mut state.browser.prompt_draft {
            ui.add_space(8.0);
            let width = ui.available_width();
            let field = text_field(ui, p, "page_prompt", draft, "Your answer", width, FieldStyle::default());
            if is_new {
                field.request_focus();
            }
            entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        }
    };
    let confirm = TextButton::new(ButtonKind::Primary, confirm);
    let answer = confirm_dialog(ui.ctx(), p, "page_dialog", WIDTH, &title, content, confirm);
    let Some(accept) = answer.or(entered.then_some(true)) else { return };
    let text = state.browser.prompt_draft.take().map_or(String::new(), |(_, text)| text);
    if let Some(shown) = state.browser.tabs.iter_mut().find(|shown| shown.browser_id == tab.browser_id) {
        shown.dialog = None;
    }
    if let Some(handle) = &state.browser.handle {
        handle.send(BrowserCommand::AnswerDialog { browser_id: tab.browser_id.clone(), accept, text });
    }
    ui.ctx().request_repaint();
}

/// The host and port of an address.
fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    if host.is_empty() { "The page" } else { host }
}

/// Tells that agents have no browser tools, which is how a daemon starts out, and offers to change it.
fn show_agent_access(ui: &mut Ui, state: &AppState, p: &Palette) {
    let Some(config) = &state.daemon_config else { return };
    let Some(tools) = config.tools else { return };
    let without_tools = tools.enabled == Some(false);
    if !without_tools && tools.groups.browser != Some(false) {
        return;
    }
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        if without_tools {
            ui.label(muted(p, "Agents cannot use these tabs. Their tools are off in the daemon settings."));
            return;
        }
        ui.label(muted(p, "Agents cannot use these tabs. If you let them, they act with your logins."));
        ui.add_space(8.0);
        if TextButton::new(ButtonKind::Secondary, "Let agents use the browser").show(ui, p).clicked() {
            state.send_cmd(UiCommand::SetDaemonConfig(browser_tools_patch(true, config.browser_tools.is_some())));
        }
    });
}

fn is_blank(tab: &BrowserTabSummary) -> bool {
    matches!(tab.url.trim(), "" | "about:blank")
}

fn show_blank_tab(ui: &mut Ui, state: &AppState, p: &Palette, tab: &BrowserTabSummary) {
    let hint = "Enter an address above, or open what runs on this computer.";
    let open = TextButton::new(ButtonKind::Secondary, "Open localhost:3000");
    if empty_state(ui, p, Icon::Globe, "New tab", hint, Some(open))
        && let Some(handle) = &state.browser.handle
    {
        let url = "http://localhost:3000".to_owned();
        handle.send(BrowserCommand::Navigate { browser_id: tab.browser_id.clone(), url });
    }
    show_agent_access(ui, state, p);
}

pub fn rail(ui: &Ui, state: &AppState, available: f32, others: impl FnOnce() -> f32) -> Rail {
    Rail::new(ui, visible_tabs(state).map(tab_label), false, available, others)
}

pub fn open_blank_tab(state: &mut AppState) {
    state.open_in_paseo_browser("about:blank".into());
    state.browser.focus_url_bar = state.browser.handle.is_some();
}

pub fn show_rail(ui: &mut Ui, state: &mut AppState, p: &Palette, left: f32, rail: &Rail, cy: f32) -> f32 {
    let tabs: Vec<(&BrowserTabSummary, String)> = visible_tabs(state).map(|tab| (tab, tab_label(tab))).collect();
    let split_visible = state.is_split_visible();
    let split_panes: Vec<(u64, String)> = if split_visible {
        state
            .split_layout
            .as_ref()
            .map(|layout| {
                layout
                    .pane_ids()
                    .into_iter()
                    .enumerate()
                    .map(|(i, pid)| (pid, format!("pane {}", i + 1)))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let entries = tabs.iter().map(|(tab, title)| {
        let split_pane_id = if split_visible {
            state
                .split_layout
                .as_ref()
                .and_then(|layout| layout.pane_for_browser(&tab.browser_id))
        } else {
            None
        };
        let active_in_split = split_pane_id.is_some()
            && state
                .split_layout
                .as_ref()
                .is_some_and(|layout| Some(layout.active_pane) == split_pane_id);
        let move_targets = split_panes
            .iter()
            .filter(|(pid, _)| Some(*pid) != split_pane_id)
            .cloned()
            .collect();
        Tab {
            id: &tab.browser_id,
            title,
            tooltip: title,
            icon: Icon::Globe,
            selected: (state.active_view == ActiveView::Browser
                && state.browser.selected_tab_id.as_ref() == Some(&tab.browser_id))
                || active_in_split,
            loading: tab.is_loading,
            command_status: Default::default(),
            pinned: false,
            close_label: "Close browser tab",
            name: None,
            split_content: Some(PaneContent::browser(Some(tab.browser_id.clone()))),
            split_pane_id,
            move_targets,
        }
    });
    let clicked = rail.show(ui, state, p, "paseo_browser_tabs_scroll", (left, cy), entries);
    let clicked = clicked.map(|(i, action)| (tabs[i].0.browser_id.clone(), action));
    match clicked {
        Some((id, Action::Close)) => close_tab(state, id),
        Some((id, Action::Select)) => {
            if state.is_split_visible()
                && let Some(pane_id) = state
                    .split_layout
                    .as_ref()
                    .and_then(|layout| layout.pane_for_browser(&id))
            {
                state.focus_split_pane(pane_id);
            } else {
                state.open_browser_view();
                state.browser.selected_tab_id = Some(id.clone());
                if let Some(ref handle) = state.browser.handle {
                    handle.send(BrowserCommand::SelectTab { browser_id: id });
                }
            }
        }
        Some((id, Action::Split(axis))) => {
            state.split_content_tab(PaneContent::browser(Some(id)), axis);
        }
        Some((id, Action::OpenInSplit)) => {
            state.open_content_in_split(PaneContent::browser(Some(id)), SplitAxis::Horizontal);
        }
        Some((id, Action::MoveToPane(pane_id))) => {
            state.set_split_pane_content(pane_id, PaneContent::browser(Some(id)));
        }
        Some((id, Action::ShowOnlyPane)) => {
            state.unsplit_to_content(Some(PaneContent::browser(Some(id))));
        }
        Some((_, Action::CloseSplitPane(pane_id))) => {
            state.close_split_pane(pane_id);
        }
        Some((_, Action::Rename(_))) | None => {}
    }
    left + rail.width
}

fn show_navigation_bar_for(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    active: Option<&BrowserTabSummary>,
    pane_id: Option<u64>,
) {
    let url_id = match pane_id {
        Some(pid) => Id::unique(("paseo_browser_url_bar", pid)),
        None => Id::unique("paseo_browser_url_bar"),
    };
    let url_focused = ui.memory(|m| m.has_focus(url_id));
    let (draft_ref, synced_ref) = match pane_id {
        Some(pid) => {
            let entry = state.browser.pane_url_drafts.entry(pid).or_default();
            (&mut entry.0, &mut entry.1)
        }
        None => (&mut state.browser.url_draft, &mut state.browser.url_synced_for),
    };
    if let Some(tab) = active {
        let sync_key = (tab.browser_id.clone(), tab.url.clone());
        let new_tab = synced_ref
            .as_ref()
            .is_none_or(|(id, _)| id != &tab.browser_id);
        if new_tab || (!url_focused && synced_ref.as_ref() != Some(&sync_key)) {
            *draft_ref = if tab.url == "about:blank" {
                String::new()
            } else {
                tab.url.clone()
            };
            *synced_ref = Some(sync_key);
        }
    }

    let control_h = ui_row(CONTROL_HEIGHT);
    let bar_h = control_h + 12.0;
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), bar_h), Sense::hover());
    let row = Vec2::new(bar.width() - 2.0 * MARGIN, control_h);
    let top = (bar.center().y - control_h * 0.5).round();
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(bar.left() + MARGIN, top),
                row,
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 4.0;

    let can_back = active.is_some_and(|t| t.can_go_back);
    let can_fwd = active.is_some_and(|t| t.can_go_forward);
    let has_tab = active.is_some();

    let back_clicked = child
        .add_enabled_ui(can_back, |ui| {
            IconButton::new(Icon::ArrowLeft, "Back").small().show(ui, p)
        })
        .inner
        .clicked();
    let fwd_clicked = child
        .add_enabled_ui(can_fwd, |ui| {
            IconButton::new(Icon::ArrowRight, "Forward")
                .small()
                .show(ui, p)
        })
        .inner
        .clicked();
    let reload_clicked = child
        .add_enabled_ui(has_tab, |ui| {
            IconButton::new(Icon::RefreshCw, "Reload")
                .small()
                .show(ui, p)
        })
        .inner
        .clicked();

    let open_ext_w = 28.0;
    let field_w = (child.available_width() - open_ext_w - 6.0).max(80.0);
    let draft_for_field = match pane_id {
        Some(pid) => &mut state.browser.pane_url_drafts.entry(pid).or_default().0,
        None => &mut state.browser.url_draft,
    };
    let url_resp = text_field(
        &mut child,
        p,
        url_id,
        draft_for_field,
        "Enter an address, such as localhost:3000",
        field_w,
        FieldStyle::default(),
    );
    let should_focus = match pane_id {
        Some(pid) if state.browser.focus_url_bar_pane == Some(pid) => {
            state.browser.focus_url_bar_pane = None;
            true
        }
        None if state.browser.focus_url_bar => {
            state.browser.focus_url_bar = false;
            true
        }
        _ => false,
    };
    if should_focus {
        url_resp.request_focus();
    }
    let submitted = url_resp.lost_focus() && child.input(|i| i.key_pressed(Key::Enter));

    let ext_clicked = child
        .add_enabled_ui(
            active.is_some_and(|t| !t.url.is_empty() && t.url != "about:blank"),
            |ui| {
                IconButton::new(Icon::ExternalLink, "Open in external browser")
                    .small()
                    .show(ui, p)
            },
        )
        .inner
        .clicked();

    hairline(ui, p);

    if let Some(tab) = active {
        if back_clicked && let Some(ref h) = state.browser.handle {
            h.send(BrowserCommand::Back {
                browser_id: tab.browser_id.clone(),
            });
        }
        if fwd_clicked && let Some(ref h) = state.browser.handle {
            h.send(BrowserCommand::Forward {
                browser_id: tab.browser_id.clone(),
            });
        }
        if reload_clicked && let Some(ref h) = state.browser.handle {
            h.send(BrowserCommand::Reload {
                browser_id: tab.browser_id.clone(),
            });
        }
        if ext_clicked && let Err(err) = open_external_url(&tab.url) {
            state.show_toast(format!("Could not open the browser: {err}"));
        }
    }

    if submitted {
        let draft = match pane_id {
            Some(pid) => state
                .browser
                .pane_url_drafts
                .get(&pid)
                .map(|(d, _)| d.clone())
                .unwrap_or_default(),
            None => state.browser.url_draft.clone(),
        };
        if let Some(url) = normalize_browser_url(&draft) {
            if let Some(tab) = active {
                if let Some(ref h) = state.browser.handle {
                    h.send(BrowserCommand::Navigate {
                        browser_id: tab.browser_id.clone(),
                        url,
                    });
                }
            } else if let Some(pid) = pane_id {
                if let Some(ref h) = state.browser.handle {
                    let ws_id = state
                        .selected_workspace_id
                        .clone()
                        .unwrap_or_else(|| "default".to_owned());
                    state.browser.pending_split_pane = Some(pid);
                    h.send(BrowserCommand::EnsureStarted);
                    h.send(BrowserCommand::OpenTab {
                        workspace_id: ws_id,
                        url,
                        activate: true,
                    });
                }
            } else {
                state.open_in_paseo_browser(url);
            }
        } else if !draft.trim().is_empty() {
            state.show_toast("Enter a valid http:// or https:// URL");
        }
    }
}

fn show_empty_browser(ui: &mut Ui, state: &mut AppState, p: &Palette, pane_id: Option<u64>) {
    let hint = if let Some(ref label) = state.browser.registered_host_label {
        &format!(
            "Browse local or web pages inside tpui with persistent logins.\nConnected as Paseo MCP browser host: {label}"
        )
    } else if state.browser.binary_path.is_some() {
        "Browse local or web pages inside tpui with persistent logins."
    } else {
        "Install Chromium or Google Chrome (or set PASEO_BROWSER_BIN) to enable the embedded browser."
    };

    let open_web = empty_state(
        ui,
        p,
        Icon::Globe,
        "No page open",
        hint,
        Some(TextButton::new(ButtonKind::Primary, "New tab")),
    );
    let open_local = ui
        .vertical_centered(|ui| {
            ui.add_space(8.0);
            let clicked = TextButton::new(ButtonKind::Secondary, "Open localhost:3000")
                .show(ui, p)
                .clicked();
            if let Some(ref bin) = state.browser.binary_path {
                ui.add_space(10.0);
                ui.label(muted(p, &format!("Engine: {bin}")));
            }
            clicked
        })
        .inner;
    show_agent_access(ui, state, p);
    if open_web {
        if let Some(pid) = pane_id {
            state.create_browser_in_pane(pid);
        } else {
            open_blank_tab(state);
        }
    } else if open_local {
        if let Some(pid) = pane_id {
            if let Some(ref handle) = state.browser.handle {
                let ws_id = state
                    .selected_workspace_id
                    .clone()
                    .unwrap_or_else(|| "default".to_owned());
                state.browser.pending_split_pane = Some(pid);
                handle.send(BrowserCommand::EnsureStarted);
                handle.send(BrowserCommand::OpenTab {
                    workspace_id: ws_id,
                    url: "http://localhost:3000".to_owned(),
                    activate: true,
                });
            }
        } else {
            state.open_in_paseo_browser("http://localhost:3000".into());
        }
    }
}

fn show_viewport_for(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    tab: &BrowserTabSummary,
    pane_id: Option<u64>,
    is_active: bool,
) {
    let avail = ui.available_size();
    let vp_w = avail.x.max(1.0);
    let vp_h = avail.y.max(1.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(vp_w, vp_h), Sense::click_and_drag());
    let vp_id = Id::unique(("paseo_browser_viewport", pane_id, &tab.browser_id));
    let interact = ui.interact(rect, vp_id, Sense::click_and_drag());
    let dragging_tab = crate::ui::tab_drag::is_active(ui.ctx());
    if pane_id.is_some() && !dragging_tab {
        crate::pane::scrub(rect);
    }

    let req_w = rect.width().round().max(240.0) as u32;
    let req_h = rect.height().round().max(180.0) as u32;
    let dpr = ui.ctx().pixels_per_point().clamp(1.0, 2.0);
    let size_key = (pane_id, tab.browser_id.clone());
    let size_val = (req_w, req_h, dpr);
    if state.browser.last_viewport_sizes.get(&size_key) != Some(&size_val) {
        state.browser.last_viewport_sizes.insert(size_key, size_val);
        if let Some(ref h) = state.browser.handle {
            h.send(BrowserCommand::Resize {
                browser_id: tab.browser_id.clone(),
                width: req_w,
                height: req_h,
                dpr,
            });
        }
    }

    // Paint background + latest screencast texture
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.surface0);
    if let Some(tex) = state.browser.textures.get(&tab.browser_id) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
    } else {
        let center = rect.center();
        let t = ui.input(|i| i.time);
        paint_spinner(ui.painter(), center, 10.0, p.foreground_muted, t);
    }

    if pane_id.is_some() && !is_active && interact.has_focus() {
        ui.memory_mut(|m| m.surrender_focus(interact.id));
    }
    let focused = interact.has_focus() && (pane_id.is_none() || is_active);
    if !dragging_tab
        && (resp.clicked()
            || interact.clicked()
            || interact.drag_started()
            || (interact.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())))
    {
        interact.request_focus();
    }

    // Forward mouse & wheel events when pointer is over the viewport.
    let Some(ref handle) = state.browser.handle else {
        return;
    };
    if dragging_tab {
        return;
    }
    let bid = &tab.browser_id;
    let scale_x = f64::from(tab.width.max(1)) / f64::from(rect.width().max(1.0));
    let scale_y = f64::from(tab.height.max(1)) / f64::from(rect.height().max(1.0));
    let to_page = |pos: Pos2| -> (f64, f64) {
        (
            f64::from((pos.x - rect.left()).clamp(0.0, rect.width())) * scale_x,
            f64::from((pos.y - rect.top()).clamp(0.0, rect.height())) * scale_y,
        )
    };

    // The dialog lies above the page, and what is typed belongs to it.
    if tab.dialog.is_some() {
        return;
    }
    let events = ui.input(|i| i.events.clone());
    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    let pointer_in = pointer_pos.is_some_and(|pos| rect.contains(pos));

    for ev in &events {
        match ev {
            Event::PointerMoved(pos) if rect.contains(*pos) => {
                let (x, y) = to_page(*pos);
                handle.send(BrowserCommand::Mouse {
                    browser_id: bid.clone(),
                    kind: BrowserMouseKind::Moved,
                    x,
                    y,
                    button: BrowserMouseButton::None,
                    clicks: 0,
                    modifiers: 0,
                    delta_x: 0.0,
                    delta_y: 0.0,
                });
            }
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } if rect.contains(*pos) => {
                let (x, y) = to_page(*pos);
                let btn = match button {
                    PointerButton::Primary => BrowserMouseButton::Left,
                    PointerButton::Secondary => BrowserMouseButton::Right,
                    PointerButton::Middle => BrowserMouseButton::Middle,
                    _ => BrowserMouseButton::Left,
                };
                handle.send(BrowserCommand::Mouse {
                    browser_id: bid.clone(),
                    kind: if *pressed {
                        BrowserMouseKind::Pressed
                    } else {
                        BrowserMouseKind::Released
                    },
                    x,
                    y,
                    button: btn,
                    clicks: 1,
                    modifiers: egui_modifiers(*modifiers),
                    delta_x: 0.0,
                    delta_y: 0.0,
                });
            }
            Event::MouseWheel {
                delta, modifiers, ..
            } if pointer_in => {
                let (x, y) = to_page(pointer_pos.unwrap_or(rect.center()));
                handle.send(BrowserCommand::Mouse {
                    browser_id: bid.clone(),
                    kind: BrowserMouseKind::Wheel,
                    x,
                    y,
                    button: BrowserMouseButton::None,
                    clicks: 0,
                    modifiers: egui_modifiers(*modifiers),
                    delta_x: f64::from(-delta.x * 40.0),
                    delta_y: f64::from(-delta.y * 40.0),
                });
            }
            Event::Text(text) if focused && !text.is_empty() => {
                handle.send(BrowserCommand::InsertText {
                    browser_id: bid.clone(),
                    text: text.clone(),
                });
            }
            Event::Paste(text) if focused && !text.is_empty() => {
                handle.send(BrowserCommand::InsertText {
                    browser_id: bid.clone(),
                    text: text.clone(),
                });
            }
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } if focused => {
                if *pressed && modifiers.command && *key == Key::L {
                    if let Some(pid) = pane_id {
                        state.browser.focus_url_bar_pane = Some(pid);
                    } else {
                        state.browser.focus_url_bar = true;
                    }
                    continue;
                }
                if let Some((cdp_key, cdp_code, key_code, text)) = map_egui_key(*key, *modifiers) {
                    handle.send(BrowserCommand::Key {
                        browser_id: bid.clone(),
                        kind: if *pressed {
                            BrowserKeyKind::Down
                        } else {
                            BrowserKeyKind::Up
                        },
                        key: cdp_key.to_owned(),
                        code: cdp_code.to_owned(),
                        key_code,
                        text: text.map(ToOwned::to_owned),
                        modifiers: egui_modifiers(*modifiers),
                    });
                }
            }
            _ => {}
        }
    }
}

fn tab_label(tab: &BrowserTabSummary) -> String {
    let url = tab.url.trim();
    if is_blank(tab) {
        return "New tab".to_owned();
    }
    let title = tab.title.trim();
    if !title.is_empty() {
        return title.to_owned();
    }
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .to_owned()
}

fn egui_modifiers(m: Modifiers) -> u32 {
    let mut mask = 0u32;
    if m.alt {
        mask |= 1;
    }
    if m.ctrl {
        mask |= 2;
    }
    if m.mac_cmd {
        mask |= 4;
    }
    if m.shift {
        mask |= 8;
    }
    mask
}

fn map_egui_key(
    key: Key,
    modifiers: Modifiers,
) -> Option<(&'static str, &'static str, i32, Option<&'static str>)> {
    let has_cmd = modifiers.ctrl || modifiers.mac_cmd || modifiers.alt;
    match key {
        Key::Enter => Some(("Enter", "Enter", 13, Some("\r"))),
        Key::Escape => Some(("Escape", "Escape", 27, None)),
        Key::Tab => Some(("Tab", "Tab", 9, None)),
        Key::Backspace => Some(("Backspace", "Backspace", 8, None)),
        Key::Delete => Some(("Delete", "Delete", 46, None)),
        Key::ArrowUp => Some(("ArrowUp", "ArrowUp", 38, None)),
        Key::ArrowDown => Some(("ArrowDown", "ArrowDown", 40, None)),
        Key::ArrowLeft => Some(("ArrowLeft", "ArrowLeft", 37, None)),
        Key::ArrowRight => Some(("ArrowRight", "ArrowRight", 39, None)),
        Key::Home => Some(("Home", "Home", 36, None)),
        Key::End => Some(("End", "End", 35, None)),
        Key::PageUp => Some(("PageUp", "PageUp", 33, None)),
        Key::PageDown => Some(("PageDown", "PageDown", 34, None)),
        Key::A if has_cmd => Some(("a", "KeyA", 65, None)),
        Key::C if has_cmd => Some(("c", "KeyC", 67, None)),
        Key::V if has_cmd => Some(("v", "KeyV", 86, None)),
        Key::X if has_cmd => Some(("x", "KeyX", 88, None)),
        Key::Z if has_cmd => Some(("z", "KeyZ", 90, None)),
        Key::R if has_cmd => Some(("r", "KeyR", 82, None)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::DaemonClientHandle;
    use crate::ui::tests::{key_press, run_pass, test_ctx_and_state};
    use serde_json::json;

    /// Draws the pane for some input and returns the texts in it, with their places.
    fn show(ctx: &egui::Context, state: &mut AppState, events: Vec<Event>) -> Vec<(String, Rect)> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| show_browser_tab(ui, state));
        out.textures_delta.clear();
        let texts = out.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
            _ => None,
        });
        texts.collect()
    }

    fn click(ctx: &egui::Context, state: &mut AppState, label: &str) {
        show(ctx, state, Vec::new());
        let texts = show(ctx, state, Vec::new());
        let at = texts.iter().find(|(text, _)| text == label).expect(label).1.center();
        for pressed in [true, false] {
            let button = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            show(ctx, state, vec![Event::PointerMoved(at), button]);
        }
    }

    #[test]
    fn a_page_asks_the_user_and_gets_the_typed_answer() {
        let (ctx, mut state) = test_ctx_and_state();
        let (handle, mut commands) = crate::browser::BrowserHandle::for_tests();
        state.browser.handle = Some(handle);
        let dialog = PageDialog { kind: "prompt".into(), message: "Your name?".into(), default_text: "A".into() };
        state.browser.tabs = vec![BrowserTabSummary {
            browser_id: "tab".into(),
            url: "http://user@localhost:3000/page".into(),
            dialog: Some(dialog),
            ..BrowserTabSummary::default()
        }];
        // The dialog is measured in its first frame and drawn from the second.
        show(&ctx, &mut state, Vec::new());
        let texts = show(&ctx, &mut state, Vec::new());
        assert!(texts.iter().any(|(text, _)| text == "localhost:3000 asks"), "{texts:?}");
        assert!(texts.iter().any(|(text, _)| text == "Your name?"), "{texts:?}");
        show(&ctx, &mut state, vec![Event::Text("da".into())]);
        click(&ctx, &mut state, "OK");
        let mut answers = Vec::new();
        while let Ok(command) = commands.try_recv() {
            match command {
                BrowserCommand::AnswerDialog { accept, text, .. } => answers.push((accept, text)),
                BrowserCommand::Mouse { .. } | BrowserCommand::Key { .. } | BrowserCommand::InsertText { .. } => {
                    panic!("the page got input meant for the dialog")
                }
                _ => {}
            }
        }
        assert_eq!(answers.len(), 1);
        assert!(answers[0].0);
        assert!(answers[0].1.contains("da"), "{answers:?}");
        assert_eq!(state.browser.tabs[0].dialog, None);
    }

    #[test]
    fn escape_answers_a_page_with_no_and_stays_there() {
        let (ctx, mut state) = test_ctx_and_state();
        let (handle, mut commands) = crate::browser::BrowserHandle::for_tests();
        state.browser.handle = Some(handle);
        state.active_view = ActiveView::Browser;
        let dialog = PageDialog { kind: "confirm".into(), message: "Sure?".into(), ..PageDialog::default() };
        state.browser.tabs = vec![BrowserTabSummary {
            browser_id: "tab".into(),
            url: "http://localhost:3000/".into(),
            dialog: Some(dialog),
            ..BrowserTabSummary::default()
        }];
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Browser);
        let mut answers = Vec::new();
        while let Ok(command) = commands.try_recv() {
            if let BrowserCommand::AnswerDialog { accept, .. } = command {
                answers.push(accept);
            }
        }
        assert_eq!(answers, [false]);
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Conversation, "without a question it leaves the page");
    }

    #[test]
    fn agents_without_browser_tools_get_them_with_one_click() {
        let (ctx, mut state) = test_ctx_and_state();
        const LET: &str = "Let agents use the browser";
        for (groups, offered) in [(json!({ "browser": true }), false), (json!({}), false), (json!({ "browser": false }), true)] {
            let config = json!({ "tools": { "enabled": true, "groups": groups } });
            state.daemon_config = Some(serde_json::from_value(config).unwrap());
            let texts = show(&ctx, &mut state, Vec::new());
            assert_eq!(texts.iter().any(|(text, _)| text == LET), offered, "{groups}");
        }
        let (cmd_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        state.client = Some(DaemonClientHandle { cmd_tx, event_rx: crossbeam_channel::never() });
        click(&ctx, &mut state, LET);
        let mut patches = Vec::new();
        while let Ok(command) = commands.try_recv() {
            if let UiCommand::SetDaemonConfig(patch) = command {
                patches.push(patch);
            }
        }
        assert_eq!(patches, [json!({ "tools": { "groups": { "browser": true } } })]);
    }

    #[test]
    fn a_failed_navigation_shows_only_in_its_own_tab() {
        let (ctx, mut state) = test_ctx_and_state();
        let error = "Navigation failed: net::ERR_CONNECTION_REFUSED";
        let tab = |id: &str, error: Option<&str>| BrowserTabSummary {
            browser_id: id.into(),
            url: "http://localhost:3000/".into(),
            error: error.map(Into::into),
            ..BrowserTabSummary::default()
        };
        state.browser.tabs = vec![tab("refused", Some(error)), tab("loaded", None)];
        for (id, shown) in [("refused", true), ("loaded", false)] {
            state.browser.selected_tab_id = Some(id.into());
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0)));
            let input = egui::RawInput { screen_rect, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show_browser_tab(ui, &mut state));
            out.textures_delta.clear();
            let found = out.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == error)
            });
            assert_eq!(found, shown, "{id}");
        }
    }
}
