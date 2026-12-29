use super::workspace_tab::{Action, Rail, Tab};
use crate::{
    ask::Ask,
    icons::Icon,
    protocol::TerminalInfo,
    state::{ActiveView, AppState},
    theme::Palette,
    ui::widgets::empty_state,
};
use egui::Ui;

#[cfg(tpui_ghostty)]
use crate::{
    client::UiCommand,
    clipboard::write_clipboard_text,
    state::ConnectionState,
    terminal::{
        ImageLayer, KeyAction, KeyCode, KeyInput, MouseAction, Pointer, key_mods, mouse_button,
    },
    theme::{packed_rgb, ui_font},
    ui::widgets::{MenuRow, context_menu, menu_row},
};
#[cfg(tpui_ghostty)]
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontId, Key, Pos2, Rect, Sense, Stroke, TextFormat,
    TextureHandle, TextureOptions, Vec2, emath::GuiRounding, text::LayoutJob,
};
#[cfg(tpui_ghostty)]
use fastframe_fonts::Weight;
#[cfg(tpui_ghostty)]
use std::collections::{HashMap, HashSet};
#[cfg(tpui_ghostty)]
use std::time::Duration;

/// Seconds without a key after which the next one takes the terminal back from another device.
#[cfg(tpui_ghostty)]
const CLAIM_AFTER: f64 = 5.0;

#[cfg(tpui_ghostty)]
pub(super) struct CodeMetrics {
    pub font: FontId,
    bold: FontId,
    row_height: f32,
    column_width: f32,
}

#[cfg(tpui_ghostty)]
impl CodeMetrics {
    /// Cells cover whole pixels, since glyphs start on one. Else the gaps between letters differ,
    /// and fills of neighbouring cells show a seam.
    pub fn new(ctx: &egui::Context, size: f32) -> Self {
        let font = FontId::monospace(size);
        let scale = ctx.pixels_per_point();
        let whole = |length: f32| (length * scale).round().max(1.0) / scale;
        let column_width = ctx.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        Self {
            font,
            bold: crate::theme::mono_bold(size),
            row_height: whole(crate::markdown::line_height(size, 1.25)),
            column_width: whole(column_width),
        }
    }

    /// The rows and columns that fit into `area`.
    pub fn size_in(&self, area: Rect) -> (u16, u16) {
        // A width that is a whole number of cells may come out a little smaller.
        let fit = |length: f32, cell: f32| (length / cell + 0.01) as u16;
        let (rows, cols) = (fit(area.height(), self.row_height), fit(area.width(), self.column_width));
        (rows.clamp(2, 256), cols.clamp(2, 512))
    }
}

/// Where the cells of a terminal in `pane` go.
#[cfg(tpui_ghostty)]
pub(super) fn cell_area(ctx: &egui::Context, pane: Rect) -> Rect {
    let area = pane.shrink2(Vec2::new(12.0, 10.0));
    Rect::from_min_max(area.min.round_to_pixels(ctx.pixels_per_point()), area.max)
}

/// How a terminal looks in its place.
#[cfg(tpui_ghostty)]
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub palette: Palette,
    /// How much its background hides of what is behind it.
    pub opacity: f32,
    /// The corners of the part in view.
    pub corners: CornerRadius,
}

#[cfg(tpui_ghostty)]
impl Look {
    pub fn fill(&self, painter: &egui::Painter, pane: Rect, color: Color32) {
        let square = self.corners == CornerRadius::ZERO;
        let pane = if square { pane } else { pane.intersect(painter.clip_rect()) };
        painter.rect_filled(pane, self.corners, color.gamma_multiply(self.opacity));
    }
}

#[cfg(not(tpui_ghostty))]
pub fn show(ui: &mut Ui, state: &mut AppState) {
    empty_state(
        ui,
        &state.palette,
        Icon::SquareTerminal,
        "Terminal unavailable",
        "This build does not include libghostty-vt.",
        None,
    );
}

#[cfg(tpui_ghostty)]
pub fn show(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let Some(id) = state.terminal_tabs.selected.clone() else {
        let tabs = &state.terminal_tabs;
        let (title, hint) = match &tabs.error {
            Some(error) => ("No terminal", error.as_str()),
            None if tabs.creating => ("Starting a terminal", "The daemon opens a shell in this folder."),
            None => ("No terminals", "Open one from the + menu in the tab bar."),
        };
        empty_state(ui, &p, Icon::SquareTerminal, title, hint, None);
        return;
    };
    let look = Look { palette: p, opacity: 1.0, corners: CornerRadius::ZERO };
    show_session(ui, state, false, id, look);
}

/// Paints what the Quick Terminal showed last, while it goes away.
#[cfg(tpui_ghostty)]
pub(super) fn show_leaving(ui: &Ui, state: &mut AppState, pane: Rect, look: Look) {
    let metrics = CodeMetrics::new(ui.ctx(), state.config.code_font_size);
    let dock = state.dock_mut(true);
    let Some(grid) = &mut dock.grid else {
        look.fill(ui.painter(), pane, look.palette.surface0);
        return;
    };
    let area = cell_area(ui.ctx(), pane);
    let scale = ui.ctx().pixels_per_point();
    paint_terminal(ui, pane, area, &metrics, scale, grid.render(), &dock.kitty_textures, true, &look);
}

#[cfg(tpui_ghostty)]
pub(super) fn show_session(ui: &mut Ui, state: &mut AppState, quick: bool, id: String, look: Look) {
    let p = look.palette;
    let menu_palette = state.palette;
    let metrics = CodeMetrics::new(ui.ctx(), state.config.code_font_size);
    let pane = ui.available_rect_before_wrap();
    let area = cell_area(ui.ctx(), pane);
    let (rows, cols) = metrics.size_in(area);
    if !matches!(state.connection, ConnectionState::Connected(_)) {
        let hint = "The terminal is back once the daemon is connected.";
        empty_state(ui, &p, Icon::SquareTerminal, "Not connected", hint, None);
        return;
    }
    if state.dock_mut(quick).observing.as_ref() != Some(&id) {
        state.observe_terminal(quick, Some(id.clone()), rows, cols);
    }
    let shares_colors = state.features().terminal_palette_ownership;
    let dock = state.dock_mut(quick);
    let Some(grid) = &mut dock.grid else {
        look.fill(ui.painter(), pane, p.surface0);
        let error = dock.error.as_deref().unwrap_or("Could not initialize Ghostty");
        empty_state(ui, &p, Icon::SquareTerminal, "No terminal", error, None);
        return;
    };
    grid.set_colors(theme_colors(&p));
    ui.allocate_space(pane.size());
    let response = ui.interact(
        area,
        ui.scope_id().with(("terminal", &id)),
        Sense::click_and_drag(),
    );
    let first_frame = dock.focus != Some(response.id);
    dock.focus = Some(response.id);
    let pressed = response.clicked() || response.drag_started();
    if first_frame || pressed {
        response.request_focus();
    }
    // The shell takes the size and colours of the device that someone uses last. A window that only
    // lays out again leaves them to a phone with the same terminal.
    let (window_focused, typed, now) = ui.input(|input| {
        let typed = input.events.iter().any(|event| {
            matches!(event, egui::Event::Text(_) | egui::Event::Key { pressed: true, .. })
        });
        (input.focused, typed, input.time)
    });
    let returned = window_focused && !std::mem::replace(&mut dock.window_focused, window_focused);
    if response.has_focus() {
        dock.claim |= returned || pressed || response.gained_focus();
        if typed {
            dock.claim |= now - dock.typed_at > CLAIM_AFTER;
            dock.typed_at = now;
        }
    }
    let claim = dock.ready && std::mem::take(&mut dock.claim);
    let resize = dock.ready
        && (claim
            || ((grid.rows, grid.cols) != (rows, cols)
                && (response.has_focus() || dock.size != Some((rows, cols)))));
    let colors = crate::protocol::TerminalColors::from(&p);
    let recolor = shares_colors && dock.ready && (claim || dock.colors != Some(colors));
    if recolor {
        dock.colors = Some(colors);
    }

    let scale = ui.ctx().pixels_per_point();
    let cell_width = (metrics.column_width * scale).round().max(1.0) as u32;
    let cell_height = (metrics.row_height * scale).round().max(1.0) as u32;
    if resize {
        grid.resize(rows, cols, cell_width, cell_height);
        dock.size = Some((rows, cols));
    } else {
        grid.set_cell_size(cell_width, cell_height);
    }
    let mut output = Vec::new();
    let mods = ui.input(|input| terminal_mods(input.modifiers));
    let pointer = grid.pointer();
    // As in other terminals, Shift takes the mouse back from the program.
    let to_program = dock.ready && pointer == Pointer::Program && mods & 1 == 0;
    let (last_col, last_row) = (grid.cols - 1, grid.rows - 1);
    let cell_at = |position: Pos2| {
        let offset = position - area.min;
        (
            ((offset.x / metrics.column_width) as u16).min(last_col),
            ((offset.y / metrics.row_height) as u16).min(last_row),
        )
    };
    if response.hovered() {
        use egui::MouseWheelUnit::{Line, Page, Point};
        dock.wheel_remainder += ui.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(
                        delta.y
                            * match unit {
                                Point => 1.0 / metrics.row_height,
                                Line => 3.0,
                                Page => f32::from(rows),
                            },
                    ),
                    _ => None,
                })
                .sum::<f32>()
        });
        let lines = dock.wheel_remainder.trunc() as i32;
        if lines != 0 {
            let steps = lines.unsigned_abs() as usize;
            if to_program {
                let button = if lines > 0 { mouse_button::WHEEL_UP } else { mouse_button::WHEEL_DOWN };
                let cell = ui.input(|input| input.pointer.hover_pos()).map(cell_at).unwrap_or_default();
                output.push(grid.mouse(MouseAction::Press, button, mods, cell).repeat(steps));
            } else if pointer == Pointer::Arrows && dock.ready {
                let arrow = if lines > 0 { KeyCode::ArrowUp } else { KeyCode::ArrowDown };
                output.push(
                    grid.key(KeyInput {
                        key: arrow,
                        ..Default::default()
                    })
                    .repeat(steps),
                );
            } else {
                grid.scroll(-lines);
            }
            dock.wheel_remainder -= lines as f32;
        }
    }
    if to_program || dock.mouse_button.is_some() {
        send_mouse(ui, dock, &response, cell_at, mods, &mut output);
    } else if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    let Some(grid) = &mut dock.grid else { return };
    if to_program {
        dock.anchor = None;
    } else if response.drag_started() {
        dock.anchor = ui.input(|input| input.pointer.press_origin()).map(cell_at);
    }
    let tip = response.interact_pointer_pos().map(cell_at);
    if (response.dragged() || response.drag_stopped())
        && let (Some(anchor), Some(tip)) = (dock.anchor, tip)
    {
        grid.select(anchor, tip);
    } else if response.clicked() {
        grid.clear_selection();
    }

    let menu = |ui: &mut Ui| {
        let copy = MenuRow {
            icon: Some(Icon::Copy),
            label: "Copy",
            shortcut: "Ctrl+Shift+C",
            ..Default::default()
        };
        let selected = grid.copy().filter(|text| !text.is_empty());
        let row = ui.add_enabled_ui(selected.is_some(), |ui| menu_row(ui, &menu_palette, copy)).inner;
        if let Some(text) = selected.filter(|_| row.clicked()) {
            write_clipboard_text(ui.ctx(), &text);
        }
        let paste = MenuRow {
            icon: Some(Icon::ClipboardPaste),
            label: "Paste",
            shortcut: "Ctrl+Shift+V",
            ..Default::default()
        };
        let row = ui.add_enabled_ui(dock.ready, |ui| menu_row(ui, &menu_palette, paste)).inner;
        if row.clicked()
            && let Some(text) = crate::clipboard::read_clipboard_text()
            && let Some(bytes) = grid.paste(&text)
        {
            output.push(bytes);
        }
    };
    if !to_program || super::widgets::has_open_menu(ui, &response) {
        context_menu(&response, menu);
    }
    if response.has_focus() && !egui::Popup::is_any_open(ui.ctx()) {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let events = ui.input(|input| input.events.clone());
        let events = with_typed_ahead(&mut dock.typed_ahead, dock.ready, events);
        let ctx = ui.ctx().clone();
        encode_events(
            grid,
            &mut dock.held_keys,
            dock.ready,
            &events,
            &mut output,
            |text| write_clipboard_text(&ctx, text),
            crate::clipboard::read_clipboard_text,
        );
    } else {
        dock.held_keys.clear();
    }

    let now_ms = (now * 1000.0).max(0.0) as u64;
    if let Some(delay_ms) = grid.tick_animations(now_ms) {
        ui.ctx().request_repaint_after(Duration::from_millis(delay_ms));
    }
    let frame = grid.render();
    if dock.kitty_storage_gen != frame.kitty_storage_gen {
        dock.kitty_storage_gen = frame.kitty_storage_gen;
        let visible: HashSet<(u32, u64)> = frame
            .images
            .iter()
            .map(|image| (image.image_id, image.generation))
            .collect();
        dock.kitty_textures.retain(|key, _| visible.contains(key));
    }
    for placement in &frame.images {
        let key = (placement.image_id, placement.generation);
        if !dock.kitty_textures.contains_key(&key)
            && let Some(pixels) = grid.kitty_image(placement.image_id)
        {
            let color_image = ColorImage::from_rgba_unmultiplied(
                [pixels.width as usize, pixels.height as usize],
                &pixels.rgba,
            );
            let texture = ui.ctx().load_texture(
                format!("tpui_kitty_{}_{}", placement.image_id, placement.generation),
                color_image,
                TextureOptions::LINEAR,
            );
            dock.kitty_textures
                .insert(key, (texture, [pixels.width, pixels.height]));
        }
    }
    paint_terminal(
        ui,
        pane,
        area,
        &metrics,
        scale,
        frame,
        &dock.kitty_textures,
        response.has_focus(),
        &look,
    );
    if let Some(error) = dock.error.as_deref() {
        let painter = ui.painter().with_clip_rect(pane);
        let font = ui_font(Weight::Regular, 12.0);
        let galley = painter.layout(error.to_owned(), font, p.status_danger, area.width() - 20.0);
        let text = Align2::LEFT_BOTTOM
            .align_size_within_rect(galley.size(), area.shrink2(Vec2::new(10.0, 6.0)));
        let back = text.expand2(Vec2::new(10.0, 6.0));
        painter.rect(back, 6.0, p.surface1, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        painter.galley(text.min, galley, p.status_danger);
    }
    if resize {
        state.send_cmd(UiCommand::ResizeTerminal {
            terminal_id: id.clone(),
            rows,
            cols,
            claim,
        });
    }
    if recolor {
        state.send_cmd(UiCommand::ColorTerminal {
            terminal_id: id.clone(),
            colors,
            claim,
        });
    }
    for data in output.into_iter().filter(|data| !data.is_empty()) {
        state.send_cmd(UiCommand::SendTerminalInput {
            terminal_id: id.clone(),
            data,
        });
    }
}

/// Holds input back until the terminal is ready, then hands it out ahead of the new input.
#[cfg(tpui_ghostty)]
fn with_typed_ahead(held: &mut Vec<egui::Event>, ready: bool, new: Vec<egui::Event>) -> Vec<egui::Event> {
    use egui::Event;
    if ready && held.is_empty() {
        return new;
    }
    let input = |event: &Event| matches!(event, Event::Text(_) | Event::Key { .. } | Event::Paste(_) | Event::Ime(_));
    held.extend(new.into_iter().filter(input));
    if ready { std::mem::take(held) } else { Vec::new() }
}

#[cfg(tpui_ghostty)]
fn terminal_mods(modifiers: egui::Modifiers) -> u8 {
    u8::from(modifiers.shift)
        | (u8::from(modifiers.ctrl) << 1)
        | (u8::from(modifiers.alt) << 2)
}

#[cfg(tpui_ghostty)]
fn key_event_mods(modifiers: egui::Modifiers, held_keys: &[Key]) -> u16 {
    let mut mods = u16::from(terminal_mods(modifiers));
    if held_keys.iter().any(|key| matches!(key, Key::SuperLeft | Key::SuperRight)) {
        mods |= key_mods::SUPER;
    }
    mods
}

#[cfg(tpui_ghostty)]
fn encode_events(
    grid: &mut crate::terminal::Terminal,
    held_keys: &mut Vec<Key>,
    ready: bool,
    events: &[egui::Event],
    output: &mut Vec<String>,
    mut on_copy: impl FnMut(&str),
    mut on_paste: impl FnMut() -> Option<String>,
) {
    use egui::Event;

    let mut i = 0;
    while i < events.len() {
        match &events[i] {
            Event::Copy => {
                if let Some(text) = grid.copy() {
                    on_copy(&text);
                } else if ready && !cfg!(target_os = "macos") {
                    if !held_keys.contains(&Key::C) {
                        held_keys.push(Key::C);
                    }
                    output.push(grid.key(KeyInput {
                        key: KeyCode::C,
                        action: KeyAction::Press,
                        mods: key_mods::CTRL,
                        unshifted: Some('c'),
                        text: "c",
                        ..Default::default()
                    }));
                }
            }
            Event::Cut if ready && !cfg!(target_os = "macos") => {
                if !held_keys.contains(&Key::X) {
                    held_keys.push(Key::X);
                }
                output.push(grid.key(KeyInput {
                    key: KeyCode::X,
                    action: KeyAction::Press,
                    mods: key_mods::CTRL,
                    unshifted: Some('x'),
                    text: "x",
                    ..Default::default()
                }));
            }
            Event::Paste(text) if ready => output.extend(grid.paste(text)),
            Event::Text(text) if ready && !text.is_empty() && !text.chars().any(char::is_control) => {
                output.push(text.clone());
            }
            Event::Ime(egui::ImeEvent::Commit(text)) if ready => output.push(text.clone()),
            Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
            } if ready => {
                let paired_text = if *pressed {
                    match events.get(i + 1) {
                        Some(Event::Text(text))
                            if !text.is_empty() && !text.chars().any(char::is_control) =>
                        {
                            Some(text.as_str())
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if *pressed && modifiers.command && modifiers.shift && *key == Key::C {
                    if let Some(text) = grid.copy() {
                        on_copy(&text);
                    }
                    if paired_text.is_some() {
                        i += 1;
                    }
                } else if *pressed && modifiers.command && modifiers.shift && *key == Key::V {
                    if let Some(text) = on_paste() {
                        output.extend(grid.paste(&text));
                    }
                    if paired_text.is_some() {
                        i += 1;
                    }
                } else if !modifiers.mac_cmd {
                    let physical = physical_key.unwrap_or(*key);
                    let code = ghostty_key(physical);
                    let functional = is_functional_key(physical);
                    let unshifted = unshifted_char(*key, *physical_key, *modifiers);
                    if !*pressed {
                        if let Some(pos) = held_keys.iter().position(|held| held == key) {
                            let mods = key_event_mods(*modifiers, held_keys);
                            held_keys.remove(pos);
                            if code != KeyCode::Unidentified || unshifted.is_some() {
                                output.push(grid.key(KeyInput {
                                    key: code,
                                    action: KeyAction::Release,
                                    mods,
                                    unshifted,
                                    ..Default::default()
                                }));
                            }
                        }
                    } else {
                        if !held_keys.contains(key) {
                            held_keys.push(*key);
                        }
                        let mut mods = key_event_mods(*modifiers, held_keys);
                        // Modifier key presses may arrive before egui updates `modifiers`.
                        mods |= modifier_bit_for_key(physical);
                        let action = if *repeat {
                            KeyAction::Repeat
                        } else {
                            KeyAction::Press
                        };
                        let mut consumed_mods = 0u16;
                        let mut fallback = [0u8; 4];
                        let text: &str = if functional {
                            ""
                        } else if let Some(typed) = paired_text {
                            i += 1;
                            if modifiers.shift
                                && unshifted.is_none_or(|plain| {
                                    typed != plain.encode_utf8(&mut [0u8; 4])
                                })
                            {
                                consumed_mods |= key_mods::SHIFT;
                            }
                            if modifiers.alt && !typed.is_ascii() {
                                consumed_mods |= key_mods::ALT;
                            }
                            typed
                        } else if mods & (key_mods::CTRL | key_mods::ALT | key_mods::SUPER) != 0 {
                            if let Some(ch) = shifted_or_unshifted_char(*key, unshifted, modifiers.shift)
                            {
                                ch.encode_utf8(&mut fallback)
                            } else {
                                ""
                            }
                        } else {
                            // Unmodified non-functional key with no Event::Text (e.g. Compose dead key).
                            ""
                        };
                        if functional
                            || paired_text.is_some()
                            || (mods & (key_mods::CTRL | key_mods::ALT | key_mods::SUPER) != 0
                                && (code != KeyCode::Unidentified || unshifted.is_some()))
                        {
                            output.push(grid.key(KeyInput {
                                key: code,
                                action,
                                mods,
                                consumed_mods,
                                unshifted,
                                text,
                            }));
                        }
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Passes presses, releases and drags over the terminal on to the program in it.
#[cfg(tpui_ghostty)]
fn send_mouse(
    ui: &Ui,
    dock: &mut crate::state::TerminalDock,
    response: &egui::Response,
    cell_at: impl Fn(Pos2) -> (u16, u16),
    mods: u8,
    output: &mut Vec<String>,
) {
    use egui::PointerButton::{Middle, Primary, Secondary};
    let Some(grid) = &mut dock.grid else { return };
    let code = |button| match button {
        Primary => Some(mouse_button::LEFT),
        Middle => Some(mouse_button::MIDDLE),
        Secondary => Some(mouse_button::RIGHT),
        _ => None,
    };
    for event in ui.input(|input| input.events.clone()) {
        match event {
            egui::Event::PointerButton { pos, button, pressed, .. } => {
                let Some(code) = code(button) else { continue };
                let action = if pressed { MouseAction::Press } else { MouseAction::Release };
                if pressed && response.hovered() {
                    dock.mouse_button = Some(button);
                } else if pressed || dock.mouse_button.take() != Some(button) {
                    continue;
                }
                dock.mouse_cell = Some(cell_at(pos));
                output.push(grid.mouse(action, code, mods, cell_at(pos)));
            }
            egui::Event::PointerMoved(pos) if response.hovered() || dock.mouse_button.is_some() => {
                let cell = cell_at(pos);
                if dock.mouse_cell.replace(cell) != Some(cell) {
                    let held = dock.mouse_button.and_then(code).unwrap_or(mouse_button::NONE);
                    output.push(grid.mouse(MouseAction::Motion, held, mods, cell));
                }
            }
            _ => {}
        }
    }
}

#[cfg(tpui_ghostty)]
fn modifier_bit_for_key(key: Key) -> u16 {
    match key {
        Key::ShiftLeft | Key::ShiftRight => key_mods::SHIFT,
        Key::ControlLeft | Key::ControlRight => key_mods::CTRL,
        Key::AltLeft | Key::AltRight => key_mods::ALT,
        Key::SuperLeft | Key::SuperRight => key_mods::SUPER,
        _ => 0,
    }
}

#[cfg(tpui_ghostty)]
fn is_functional_key(key: Key) -> bool {
    matches!(
        key,
        Key::Enter
            | Key::Backspace
            | Key::Tab
            | Key::Escape
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Insert
            | Key::Delete
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
            | Key::F13
            | Key::F14
            | Key::F15
            | Key::F16
            | Key::F17
            | Key::F18
            | Key::F19
            | Key::F20
            | Key::F21
            | Key::F22
            | Key::F23
            | Key::F24
            | Key::F25
            | Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
            | Key::CapsLock
            | Key::NumLock
            | Key::ScrollLock
            | Key::PrintScreen
            | Key::Pause
            | Key::Menu
    )
}

#[cfg(tpui_ghostty)]
fn ghostty_key(key: Key) -> KeyCode {
    match key {
        Key::Enter => KeyCode::Enter,
        Key::Backspace => KeyCode::Backspace,
        Key::Tab => KeyCode::Tab,
        Key::Escape => KeyCode::Escape,
        Key::ArrowUp => KeyCode::ArrowUp,
        Key::ArrowDown => KeyCode::ArrowDown,
        Key::ArrowLeft => KeyCode::ArrowLeft,
        Key::ArrowRight => KeyCode::ArrowRight,
        Key::Home => KeyCode::Home,
        Key::End => KeyCode::End,
        Key::PageUp => KeyCode::PageUp,
        Key::PageDown => KeyCode::PageDown,
        Key::Insert => KeyCode::Insert,
        Key::Delete => KeyCode::Delete,
        Key::Space => KeyCode::Space,
        Key::Backtick => KeyCode::Backquote,
        Key::Minus => KeyCode::Minus,
        Key::Equals | Key::Plus => KeyCode::Equal,
        Key::OpenBracket | Key::OpenCurlyBracket => KeyCode::BracketLeft,
        Key::CloseBracket | Key::CloseCurlyBracket => KeyCode::BracketRight,
        Key::Backslash | Key::Pipe => KeyCode::Backslash,
        Key::Semicolon | Key::Colon => KeyCode::Semicolon,
        Key::Quote => KeyCode::Quote,
        Key::Comma => KeyCode::Comma,
        Key::Period => KeyCode::Period,
        Key::Slash | Key::Questionmark => KeyCode::Slash,
        Key::Exclamationmark => KeyCode::Digit1,
        Key::IntlBackslash => KeyCode::IntlBackslash,
        Key::ShiftLeft => KeyCode::ShiftLeft,
        Key::ShiftRight => KeyCode::ShiftRight,
        Key::ControlLeft => KeyCode::ControlLeft,
        Key::ControlRight => KeyCode::ControlRight,
        Key::AltLeft => KeyCode::AltLeft,
        Key::AltRight => KeyCode::AltRight,
        Key::SuperLeft => KeyCode::MetaLeft,
        Key::SuperRight => KeyCode::MetaRight,
        Key::CapsLock => KeyCode::CapsLock,
        Key::NumLock => KeyCode::NumLock,
        Key::ScrollLock => KeyCode::ScrollLock,
        Key::PrintScreen => KeyCode::PrintScreen,
        Key::Pause => KeyCode::Pause,
        Key::Menu => KeyCode::ContextMenu,
        Key::A => KeyCode::A,
        Key::B => KeyCode::B,
        Key::C => KeyCode::C,
        Key::D => KeyCode::D,
        Key::E => KeyCode::E,
        Key::F => KeyCode::F,
        Key::G => KeyCode::G,
        Key::H => KeyCode::H,
        Key::I => KeyCode::I,
        Key::J => KeyCode::J,
        Key::K => KeyCode::K,
        Key::L => KeyCode::L,
        Key::M => KeyCode::M,
        Key::N => KeyCode::N,
        Key::O => KeyCode::O,
        Key::P => KeyCode::P,
        Key::Q => KeyCode::Q,
        Key::R => KeyCode::R,
        Key::S => KeyCode::S,
        Key::T => KeyCode::T,
        Key::U => KeyCode::U,
        Key::V => KeyCode::V,
        Key::W => KeyCode::W,
        Key::X => KeyCode::X,
        Key::Y => KeyCode::Y,
        Key::Z => KeyCode::Z,
        Key::Num0 => KeyCode::Digit0,
        Key::Num1 => KeyCode::Digit1,
        Key::Num2 => KeyCode::Digit2,
        Key::Num3 => KeyCode::Digit3,
        Key::Num4 => KeyCode::Digit4,
        Key::Num5 => KeyCode::Digit5,
        Key::Num6 => KeyCode::Digit6,
        Key::Num7 => KeyCode::Digit7,
        Key::Num8 => KeyCode::Digit8,
        Key::Num9 => KeyCode::Digit9,
        Key::F1 => KeyCode::F1,
        Key::F2 => KeyCode::F2,
        Key::F3 => KeyCode::F3,
        Key::F4 => KeyCode::F4,
        Key::F5 => KeyCode::F5,
        Key::F6 => KeyCode::F6,
        Key::F7 => KeyCode::F7,
        Key::F8 => KeyCode::F8,
        Key::F9 => KeyCode::F9,
        Key::F10 => KeyCode::F10,
        Key::F11 => KeyCode::F11,
        Key::F12 => KeyCode::F12,
        Key::F13 => KeyCode::F13,
        Key::F14 => KeyCode::F14,
        Key::F15 => KeyCode::F15,
        Key::F16 => KeyCode::F16,
        Key::F17 => KeyCode::F17,
        Key::F18 => KeyCode::F18,
        Key::F19 => KeyCode::F19,
        Key::F20 => KeyCode::F20,
        Key::F21 => KeyCode::F21,
        Key::F22 => KeyCode::F22,
        Key::F23 => KeyCode::F23,
        Key::F24 => KeyCode::F24,
        Key::F25 => KeyCode::F25,
        _ => KeyCode::Unidentified,
    }
}

#[cfg(tpui_ghostty)]
fn plain_key_char(key: Key) -> Option<char> {
    match key {
        Key::Space => Some(' '),
        Key::Backtick => Some('`'),
        Key::Minus => Some('-'),
        Key::Equals => Some('='),
        Key::OpenBracket => Some('['),
        Key::CloseBracket => Some(']'),
        Key::Backslash => Some('\\'),
        Key::Semicolon => Some(';'),
        Key::Quote => Some('\''),
        Key::Comma => Some(','),
        Key::Period => Some('.'),
        Key::Slash => Some('/'),
        Key::A => Some('a'),
        Key::B => Some('b'),
        Key::C => Some('c'),
        Key::D => Some('d'),
        Key::E => Some('e'),
        Key::F => Some('f'),
        Key::G => Some('g'),
        Key::H => Some('h'),
        Key::I => Some('i'),
        Key::J => Some('j'),
        Key::K => Some('k'),
        Key::L => Some('l'),
        Key::M => Some('m'),
        Key::N => Some('n'),
        Key::O => Some('o'),
        Key::P => Some('p'),
        Key::Q => Some('q'),
        Key::R => Some('r'),
        Key::S => Some('s'),
        Key::T => Some('t'),
        Key::U => Some('u'),
        Key::V => Some('v'),
        Key::W => Some('w'),
        Key::X => Some('x'),
        Key::Y => Some('y'),
        Key::Z => Some('z'),
        Key::Num0 => Some('0'),
        Key::Num1 => Some('1'),
        Key::Num2 => Some('2'),
        Key::Num3 => Some('3'),
        Key::Num4 => Some('4'),
        Key::Num5 => Some('5'),
        Key::Num6 => Some('6'),
        Key::Num7 => Some('7'),
        Key::Num8 => Some('8'),
        Key::Num9 => Some('9'),
        _ => None,
    }
}

#[cfg(tpui_ghostty)]
fn unshifted_char(key: Key, physical_key: Option<Key>, modifiers: egui::Modifiers) -> Option<char> {
    if let Some(ch) = plain_key_char(key) {
        return Some(ch);
    }
    let shifted_symbol = match key {
        Key::Colon => Some(':'),
        Key::Pipe => Some('|'),
        Key::Questionmark => Some('?'),
        Key::Exclamationmark => Some('!'),
        Key::OpenCurlyBracket => Some('{'),
        Key::CloseCurlyBracket => Some('}'),
        Key::Plus => Some('+'),
        _ => None,
    }?;
    if modifiers.shift
        && let Some(ch) = physical_key.and_then(plain_key_char)
    {
        return Some(ch);
    }
    Some(shifted_symbol)
}

#[cfg(tpui_ghostty)]
fn shifted_or_unshifted_char(key: Key, unshifted: Option<char>, shift: bool) -> Option<char> {
    match key {
        Key::Colon => Some(':'),
        Key::Pipe => Some('|'),
        Key::Questionmark => Some('?'),
        Key::Exclamationmark => Some('!'),
        Key::OpenCurlyBracket => Some('{'),
        Key::CloseCurlyBracket => Some('}'),
        Key::Plus => Some('+'),
        _ => unshifted.map(|ch| if shift { ch.to_ascii_uppercase() } else { ch }),
    }
}

#[cfg(tpui_ghostty)]
fn theme_colors(p: &Palette) -> crate::terminal::Colors {
    crate::terminal::Colors {
        foreground: packed_rgb(p.foreground),
        background: packed_rgb(p.surface0),
        ansi: p.terminal_ansi().map(packed_rgb),
    }
}

/// Paints the cells and Kitty graphics into `area`. The rest of `pane` takes the terminal's background.
#[cfg(tpui_ghostty)]
#[allow(clippy::too_many_arguments)]
fn paint_terminal(
    ui: &Ui,
    pane: Rect,
    area: Rect,
    metrics: &CodeMetrics,
    scale: f32,
    frame: crate::terminal::Frame,
    textures: &HashMap<(u32, u64), (TextureHandle, [u32; 2])>,
    focused: bool,
    look: &Look,
) {
    let p = &look.palette;
    let color = |rgb: u32| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    let painter = ui.painter().with_clip_rect(pane.intersect(ui.clip_rect()));
    let image_painter = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    look.fill(&painter, pane, color(frame.background));

    let paint_images = |layer: ImageLayer| {
        for placement in frame.images.iter().filter(|image| image.layer == layer) {
            let Some((texture, [img_w, img_h])) =
                textures.get(&(placement.image_id, placement.generation))
            else {
                continue;
            };
            if *img_w == 0 || *img_h == 0 {
                continue;
            }
            let x = area.min.x
                + placement.col as f32 * metrics.column_width
                + placement.offset_x as f32 / scale;
            let y = area.min.y
                + placement.row as f32 * metrics.row_height
                + placement.offset_y as f32 / scale;
            let w = placement.pixel_width as f32 / scale;
            let h = placement.pixel_height as f32 / scale;
            let dest = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
            let uv = Rect::from_min_max(
                Pos2::new(
                    placement.source_x as f32 / *img_w as f32,
                    placement.source_y as f32 / *img_h as f32,
                ),
                Pos2::new(
                    (placement.source_x + placement.source_width) as f32 / *img_w as f32,
                    (placement.source_y + placement.source_height) as f32 / *img_h as f32,
                ),
            );
            image_painter.image(texture.id(), dest, uv, Color32::WHITE);
        }
    };

    paint_images(ImageLayer::BelowBackground);

    let selection = p.foreground.gamma_multiply(if p.dark { 0.2 } else { 0.15 });
    let block = frame.cursor.filter(|&(_, _, style)| focused && style == 1);
    let size = Vec2::new(metrics.column_width, metrics.row_height);
    let rect_at = |x: u16, y: u16| {
        Rect::from_min_size(
            area.min + Vec2::new(x as f32 * size.x, y as f32 * size.y),
            size,
        )
    };
    for cell in &frame.cells {
        if cell.flags & 32 != 0 {
            painter.rect_filled(rect_at(cell.x, cell.y), 0.0, selection);
        } else if cell.background != frame.background {
            painter.rect_filled(rect_at(cell.x, cell.y), 0.0, color(cell.background));
        }
    }

    paint_images(ImageLayer::BelowText);

    if let Some((x, y, _)) = block {
        painter.rect_filled(rect_at(x, y), 0.0, p.foreground);
    }
    for cell in &frame.cells {
        let rect = rect_at(cell.x, cell.y);
        let mut foreground = color(cell.foreground);
        if block.is_some_and(|(x, y, _)| (x, y) == (cell.x, cell.y)) {
            foreground = color(frame.background);
        }
        if cell.flags & 16 != 0 {
            foreground = foreground.gamma_multiply(0.65);
        }
        if !cell.text.is_empty() {
            let font = if cell.flags & 4 != 0 { &metrics.bold } else { &metrics.font };
            let mut job = LayoutJob::single_section(
                cell.text.clone(),
                TextFormat {
                    font_id: font.clone(),
                    color: foreground,
                    italics: cell.flags & 8 != 0,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            let galley = painter.layout_job(job);
            let pos = Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5);
            painter.galley(pos, galley, foreground);
        }
        for (flag, y) in [(1, rect.bottom() - 2.0), (2, rect.center().y)] {
            if cell.flags & flag != 0 {
                painter.hline(rect.x_range(), y, Stroke::new(1.0, foreground));
            }
        }
    }
    if let Some((x, y, style)) = frame.cursor.filter(|_| block.is_none()) {
        let rect = rect_at(x, y);
        let stroke = Stroke::new(1.0, if focused { p.foreground } else { p.foreground_muted });
        match (style, focused) {
            (0, true) => {
                painter.vline(rect.left(), rect.y_range(), stroke);
            }
            (2, true) => {
                painter.hline(rect.x_range(), rect.bottom() - 1.0, stroke);
            }
            _ => {
                painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            }
        }
    }

    paint_images(ImageLayer::AboveText);
}


/// The folder out of a shell's "user@host:~/code/shop", which a tab has no room for.
fn short_title(title: &str) -> &str {
    let path = match title.split_once(':') {
        Some((host, path)) if host.contains('@') && !host.contains(' ') => path.trim_start(),
        _ => title,
    };
    if !path.starts_with(['/', '~']) {
        return title;
    }
    path.trim_end_matches('/').rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(path)
}

fn visible_tabs(state: &AppState) -> impl Iterator<Item = &TerminalInfo> {
    let shown = cfg!(tpui_ghostty) && state.selected_directory().is_some();
    state.tab_terminals().filter(move |_| shown)
}

fn full_title(terminal: &TerminalInfo) -> &str {
    terminal.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&terminal.name)
}

pub fn rail(ui: &Ui, state: &AppState, available: f32, others: impl FnOnce() -> f32) -> Rail {
    let titles = visible_tabs(state).map(|terminal| short_title(full_title(terminal)));
    Rail::new(ui, titles, false, available, others)
}

pub fn show_rail(ui: &mut Ui, state: &mut AppState, p: &Palette, left: f32, rail: &Rail, cy: f32) -> f32 {
    let entries = visible_tabs(state).map(|terminal| Tab {
        id: &terminal.id,
        title: short_title(full_title(terminal)),
        tooltip: full_title(terminal),
        icon: Icon::SquareTerminal,
        selected: state.active_view == ActiveView::Terminal
            && state.terminal_tabs.selected.as_ref() == Some(&terminal.id),
        loading: false,
        pinned: false,
        close_label: "Close terminal",
        name: Some(full_title(terminal)),
    });
    let clicked = rail.show(ui, p, "workspace_terminal_tabs", (left, cy), entries);
    let clicked = clicked.and_then(|(i, action)| Some((visible_tabs(state).nth(i)?.id.clone(), action)));
    match clicked {
        Some((id, Action::Close)) => {
            let terminal = state.terminal_tabs.entries.iter().find(|terminal| terminal.id == id);
            let name = terminal.map(|terminal| short_title(full_title(terminal)).to_owned());
            state.ask_to_close_terminal(id, name.unwrap_or_default(), ui.ctx());
        }
        Some((terminal_id, Action::Rename(title))) => state.ask(Ask::RenameTerminal { terminal_id, title }),
        Some((id, Action::Select)) => {
            state.quick_terminal.hide();
            if state.terminal_dock.error.is_some() {
                state.observe_terminal(false, None, 24, 80);
            }
            state.terminal_tabs.selected = Some(id);
            state.active_view = ActiveView::Terminal;
        }
        None => {}
    }
    left + rail.width
}

#[cfg(test)]
mod tests {
    use super::short_title;

    #[cfg(tpui_ghostty)]
    #[test]
    fn keys_typed_before_the_terminal_is_ready_come_first() {
        use egui::Event::Text;
        let mut held = Vec::new();
        assert!(super::with_typed_ahead(&mut held, false, vec![Text("l".into())]).is_empty());
        assert!(super::with_typed_ahead(&mut held, false, vec![egui::Event::PointerGone]).is_empty());
        let all = super::with_typed_ahead(&mut held, true, vec![Text("s".into())]);
        assert_eq!(all, [Text("l".into()), Text("s".into())]);
        assert!(held.is_empty());
    }

    #[cfg(tpui_ghostty)]
    #[test]
    fn cells_cover_whole_pixels() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            crate::theme::add_mono_bold(&mut fonts);
            ctx.set_fonts(fonts);
            let input = egui::RawInput {
                viewports: std::iter::once((
                    egui::ViewportId::ROOT,
                    egui::ViewportInfo { native_pixels_per_point: Some(scale), ..Default::default() },
                ))
                .collect(),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                for size in [11.0, 12.0, 13.0, 14.5] {
                    let metrics = super::CodeMetrics::new(ui.ctx(), size);
                    let widths = [&metrics.font, &metrics.bold].map(|f| ui.fonts_mut(|fonts| fonts.glyph_width(f, 'm')));
                    assert_eq!(widths[0], widths[1], "bold letters keep to their cells");
                    for length in [metrics.column_width, metrics.row_height] {
                        let pixels = length * scale;
                        assert!((pixels - pixels.round()).abs() < 1e-3, "{size} at {scale}: {pixels}");
                    }
                    let cells = egui::vec2(100.0 * metrics.column_width, 20.0 * metrics.row_height);
                    let area = egui::Rect::from_min_size(egui::pos2(7.0, 3.0), cells);
                    assert_eq!(metrics.size_in(area), (20, 100), "{size} at {scale}");
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn a_tab_names_the_folder_of_a_shell_title() {
        for (title, short) in [
            ("dev@host:~/code/shop", "shop"),
            ("@host:/srv/shop/", "shop"),
            ("dev@host: ~", "~"),
            ("~/code/my shop", "my shop"),
            ("/", "/"),
            ("vim src/main.rs", "vim src/main.rs"),
            ("deploy: staging", "deploy: staging"),
            ("Terminal 1", "Terminal 1"),
        ] {
            assert_eq!(short_title(title), short);
        }
    }

    #[cfg(tpui_ghostty)]
    #[test]
    fn egui_events_encode_legacy_and_kitty_keyboard_protocol() {
        use super::encode_events;
        use crate::terminal::Terminal;
        use egui::{Event, Key, Modifiers};

        let mut grid = Terminal::new(5, 20).unwrap();
        let mut held = Vec::new();
        let run = |grid: &mut Terminal, held: &mut Vec<Key>, events: &[Event]| {
            let mut out = Vec::new();
            encode_events(grid, held, true, events, &mut out, |_| {}, || None);
            out.concat()
        };

        // Legacy: paired Key + Text emits the character once, not twice.
        let typed_a = [
            Event::Key {
                key: Key::A,
                physical_key: Some(Key::A),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("a".into()),
            Event::Key {
                key: Key::A,
                physical_key: Some(Key::A),
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ];
        assert_eq!(run(&mut grid, &mut held, &typed_a), "a");
        assert!(held.is_empty());

        // Legacy: Enter -> CR, Shift+Enter -> modifyOtherKeys CSI, Ctrl+C (via Copy) -> ETX.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            ),
            "\r"
        );
        held.clear();
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::SHIFT,
                }]
            ),
            "\x1b[27;2;13~"
        );
        held.clear();
        if !cfg!(target_os = "macos") {
            assert_eq!(run(&mut grid, &mut held, &[Event::Copy]), "\x03");
            held.clear();
        }

        // Enable Kitty keyboard protocol: disambiguate + events + alternates + all + associated (31).
        grid.write(b"\x1b[>31u");

        // Plain 'a' press + release reports associated text and release event.
        assert_eq!(run(&mut grid, &mut held, &typed_a), "\x1b[97;;97u\x1b[97;1:3u");

        // Shift+Enter -> CSI 13;2 u.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[
                    Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    },
                    Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    },
                ]
            ),
            "\x1b[13;2u\x1b[13;2:3u"
        );

        // Shift+1 ('!') reports unshifted '1', shifted '!', and associated '!'.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[
                    Event::Key {
                        key: Key::Exclamationmark,
                        physical_key: Some(Key::Num1),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    },
                    Event::Text("!".into()),
                ]
            ),
            "\x1b[49:33;2;33u"
        );
        held.clear();

        // Standalone ShiftLeft modifier press under report-all.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[Event::Key {
                    key: Key::ShiftLeft,
                    physical_key: Some(Key::ShiftLeft),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            ),
            "\x1b[57441;2u"
        );
        held.clear();

        // Ctrl+[ and Ctrl+C under Kitty.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[Event::Key {
                    key: Key::OpenBracket,
                    physical_key: Some(Key::OpenBracket),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }]
            ),
            "\x1b[91;5u"
        );
        held.clear();
        if !cfg!(target_os = "macos") {
            assert_eq!(run(&mut grid, &mut held, &[Event::Copy]), "\x1b[99;5u");
            held.clear();
        }

        // Unpaired IME text passes through cleanly.
        assert_eq!(
            run(
                &mut grid,
                &mut held,
                &[Event::Ime(egui::ImeEvent::Commit("é".into()))]
            ),
            "é"
        );
    }
}
