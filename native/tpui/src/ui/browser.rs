//! Interactive embedded Paseo Browser workspace tab.

use crate::browser::{
    BrowserCommand, BrowserKeyKind, BrowserMouseButton, BrowserMouseKind, BrowserTabSummary,
    normalize_browser_url, open_external_url,
};
use crate::icons::Icon;
use crate::state::{ActiveView, AppState};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, TextButton, Tone, empty_state, hairline,
    muted, notice, paint_hover, paint_icon, paint_spinner, paint_truncated_text, text_field,
};
use egui::{
    Align, Color32, CornerRadius, Event, Id, Key, Layout, Modifiers, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use fastframe_fonts::Weight;
use std::time::Duration;

const MARGIN: f32 = 8.0;
const TAB_BAR_HEIGHT: f32 = 32.0;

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

pub fn show_browser_tab(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    // Ensure selected_tab_id points to a visible tab if one exists.
    let active_tab = visible_tabs(state)
        .find(|t| state.browser.selected_tab_id.as_ref() == Some(&t.browser_id))
        .or_else(|| visible_tabs(state).last())
        .cloned();
    if let Some(ref tab) = active_tab
        && state.browser.selected_tab_id.as_deref() != Some(tab.browser_id.as_str())
    {
        state.browser.selected_tab_id = Some(tab.browser_id.clone());
    }

    // 2. Navigation bar (Back / Forward / Reload / URL bar / Open externally)
    show_navigation_bar(ui, state, &p, active_tab.as_ref());

    // 3. Error banner if Chromium failed or is missing
    if let Some(err) = state.browser.error.clone() {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                notice(ui, &p, Icon::CircleAlert, Tone::Danger, &err);
            });
    }

    // 4. Viewport or empty state
    let Some(tab) = active_tab else {
        state.sync_browser_screencast(false);
        show_empty_browser(ui, state, &p);
        return;
    };

    state.sync_browser_screencast(true);
    show_viewport(ui, state, &p, &tab);
}

pub fn rail_width(state: &AppState, available: f32) -> f32 {
    if state.browser.handle.is_none() && state.browser.tabs.is_empty() {
        return 0.0;
    }
    (visible_tabs(state).count() as f32 * 140.0).min((available * 0.5 - 36.0).max(0.0)) + 36.0
}

pub fn show_rail(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    left: f32,
    width: f32,
    cy: f32,
) -> f32 {
    if width < 30.0 {
        return left;
    }
    let inner = Rect::from_min_size(
        Pos2::new(left + 4.0, cy - TAB_BAR_HEIGHT / 2.0),
        Vec2::new(width - 4.0, TAB_BAR_HEIGHT),
    );
    let mut select_id: Option<String> = None;
    let mut close_id: Option<String> = None;

    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 4.0;

    child.set_clip_rect(child.max_rect().intersect(ui.clip_rect()));
    let open_new = IconButton::new(Icon::Globe, "New browser tab")
        .show(&mut child, p)
        .clicked();
    let strip_w = child.available_width();
    if strip_w > 0.0 {
        child.allocate_ui_with_layout(
            Vec2::new(strip_w, inner.height()),
            Layout::left_to_right(Align::Center),
            |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("paseo_browser_tabs_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for tab in visible_tabs(state) {
                            let is_active = state.active_view == ActiveView::Browser
                                && state.browser.selected_tab_id.as_ref() == Some(&tab.browser_id);
                            let label = tab_label(tab);
                            let pill_w = 136.0_f32.min(strip_w.max(96.0));
                            let pill_h = ui_row(24.0);
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(pill_w, pill_h), Sense::click());
                            let hovered = resp.hovered();
                            let fill = if is_active {
                                p.surface_sidebar_selected
                            } else if hovered {
                                p.surface2
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                            if is_active {
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(6),
                                    Stroke::new(1.0, p.border),
                                    StrokeKind::Inside,
                                );
                            }
                            let cy = rect.center().y;
                            let icon_pos = Pos2::new(rect.left() + 12.0, cy);
                            if tab.is_loading {
                                let t = ui.input(|i| i.time);
                                paint_spinner(ui.painter(), icon_pos, 5.5, p.accent, t);
                                ui.ctx().request_repaint_after(Duration::from_millis(33));
                            } else {
                                paint_icon(
                                    ui,
                                    Icon::Globe,
                                    icon_pos,
                                    12.0,
                                    if is_active {
                                        p.foreground
                                    } else {
                                        p.foreground_muted
                                    },
                                );
                            }
                            let close_rect = Rect::from_center_size(
                                Pos2::new(rect.right() - 12.0, cy),
                                Vec2::splat(16.0),
                            );
                            let close_resp = ui.interact(
                                close_rect,
                                ui.scope_id().with(("bclose", &tab.browser_id)),
                                Sense::click(),
                            );
                            paint_hover(
                                ui,
                                p,
                                close_resp.id,
                                close_rect,
                                CornerRadius::same(4),
                                close_resp.hovered(),
                            );
                            paint_icon(
                                ui,
                                Icon::X,
                                close_rect.center(),
                                10.0,
                                if close_resp.hovered() {
                                    p.foreground
                                } else {
                                    p.foreground_extra_muted
                                },
                            );
                            let text_left = rect.left() + 24.0;
                            let text_w = (close_rect.left() - text_left - 4.0).max(12.0);
                            paint_truncated_text(
                                ui.painter(),
                                text_left,
                                cy,
                                text_w,
                                &label,
                                ui_font(Weight::Medium, 12.0),
                                if is_active {
                                    p.foreground
                                } else {
                                    p.foreground_muted
                                },
                            );
                            if close_resp.clicked() {
                                close_id = Some(tab.browser_id.clone());
                            } else if resp.clicked() {
                                select_id = Some(tab.browser_id.clone());
                            }
                        }
                    });
            },
        );
    }

    if let Some(id) = close_id {
        if let Some(ref handle) = state.browser.handle {
            handle.send(BrowserCommand::CloseTab { browser_id: id });
        }
    } else if let Some(id) = select_id {
        state.open_browser_view();
        state.browser.selected_tab_id = Some(id.clone());
        if let Some(ref handle) = state.browser.handle {
            handle.send(BrowserCommand::SelectTab { browser_id: id });
        }
    } else if open_new {
        state.open_in_paseo_browser("about:blank".into());
        state.browser.focus_url_bar = true;
    }
    left + width
}

fn show_navigation_bar(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    active: Option<&BrowserTabSummary>,
) {
    let url_id = Id::unique("paseo_browser_url_bar");
    let url_focused = ui.memory(|m| m.has_focus(url_id));
    if let Some(tab) = active {
        let sync_key = (tab.browser_id.clone(), tab.url.clone());
        if !url_focused && state.browser.url_synced_for.as_ref() != Some(&sync_key) {
            state.browser.url_draft = if tab.url == "about:blank" {
                String::new()
            } else {
                tab.url.clone()
            };
            state.browser.url_synced_for = Some(sync_key);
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
    let url_resp = text_field(
        &mut child,
        p,
        url_id,
        &mut state.browser.url_draft,
        "Enter URL (e.g. localhost:3000 or https://...)",
        field_w,
        FieldStyle::default(),
    );
    if state.browser.focus_url_bar {
        state.browser.focus_url_bar = false;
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
            state.show_toast(format!("Could not open external browser: {err}"));
        }
    }

    if submitted {
        let draft = state.browser.url_draft.clone();
        if let Some(url) = normalize_browser_url(&draft) {
            if let Some(tab) = active {
                if let Some(ref h) = state.browser.handle {
                    h.send(BrowserCommand::Navigate {
                        browser_id: tab.browser_id.clone(),
                        url,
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

fn show_empty_browser(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let hint = if let Some(ref label) = state.browser.registered_host_label {
        format!(
            "Browse local or web pages inside tpui with persistent logins.\nConnected as Paseo MCP browser host: {label}"
        )
    } else if state.browser.binary_path.is_some() {
        "Browse local or web pages inside tpui with persistent logins.\nAgents can also open tabs here via browser_* tools."
            .to_owned()
    } else {
        "Install Chromium or Google Chrome (or set PASEO_BROWSER_BIN) to enable the embedded browser."
            .to_owned()
    };

    let open_web = empty_state(
        ui,
        p,
        Icon::Globe,
        "Paseo Browser",
        &hint,
        Some(TextButton::new(ButtonKind::Primary, "New Browser Tab")),
    );
    let open_local = ui
        .vertical_centered(|ui| {
            ui.add_space(8.0);
            let clicked = TextButton::new(ButtonKind::Secondary, "Open Localhost")
                .show(ui, p)
                .clicked();
            if let Some(ref bin) = state.browser.binary_path {
                ui.add_space(10.0);
                ui.label(muted(p, &format!("Engine: {bin}")));
            }
            clicked
        })
        .inner;
    if open_web {
        state.open_in_paseo_browser("https://example.com".into());
    } else if open_local {
        state.open_in_paseo_browser("http://localhost:3000".into());
    }
}

fn show_viewport(ui: &mut Ui, state: &mut AppState, p: &Palette, tab: &BrowserTabSummary) {
    let avail = ui.available_size();
    let vp_w = avail.x.max(240.0);
    let vp_h = avail.y.max(180.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(vp_w, vp_h), Sense::click_and_drag());
    let vp_id = Id::unique(("paseo_browser_viewport", &tab.browser_id));
    let interact = ui.interact(rect, vp_id, Sense::click_and_drag());

    let req_w = rect.width().round().max(240.0) as u32;
    let req_h = rect.height().round().max(180.0) as u32;
    let dpr = ui.ctx().pixels_per_point().clamp(1.0, 2.0);
    let size_key = (tab.browser_id.clone(), req_w, req_h);
    if state.browser.last_viewport_size.as_ref() != Some(&size_key) {
        state.browser.last_viewport_size = Some(size_key);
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
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    let focused = interact.has_focus();
    if resp.clicked() || interact.clicked() || interact.drag_started() {
        interact.request_focus();
    }

    // Forward mouse & wheel events when pointer is over the viewport.
    let Some(ref handle) = state.browser.handle else {
        return;
    };
    let bid = &tab.browser_id;
    let scale_x = f64::from(tab.width.max(1)) / f64::from(rect.width().max(1.0));
    let scale_y = f64::from(tab.height.max(1)) / f64::from(rect.height().max(1.0));
    let to_page = |pos: Pos2| -> (f64, f64) {
        (
            f64::from((pos.x - rect.left()).clamp(0.0, rect.width())) * scale_x,
            f64::from((pos.y - rect.top()).clamp(0.0, rect.height())) * scale_y,
        )
    };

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
                    state.browser.focus_url_bar = true;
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
    let title = tab.title.trim();
    if !title.is_empty() {
        return title.to_owned();
    }
    let url = tab.url.trim();
    if url.is_empty() || url == "about:blank" {
        return "New Tab".to_owned();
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
