use crate::{icons::Icon, state::AppState, ui::widgets::empty_state};
use egui::Ui;

#[cfg(tpui_ghostty)]
use crate::{
    client::UiCommand,
    clipboard::write_clipboard_text,
    state::ConnectionState,
    terminal::{MouseAction, Pointer, mouse_button},
    theme::{Palette, packed_rgb, ui_font},
    ui::widgets::{MenuRow, context_menu, menu_row},
};
#[cfg(tpui_ghostty)]
use fastframe_fonts::Weight;
#[cfg(tpui_ghostty)]
use egui::{
    Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, TextFormat, Vec2, text::LayoutJob,
};

/// Seconds without a key after which the next one takes the terminal back from another device.
#[cfg(tpui_ghostty)]
const CLAIM_AFTER: f64 = 5.0;

#[cfg(tpui_ghostty)]
struct CodeMetrics {
    font: FontId,
    row_height: f32,
    column_width: f32,
}

#[cfg(tpui_ghostty)]
impl CodeMetrics {
    fn new(ui: &Ui, size: f32, spacing: f32) -> Self {
        let font = FontId::monospace(size);
        let column_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0')).max(1.0);
        Self {
            font,
            row_height: crate::markdown::line_height(size, spacing),
            column_width,
        }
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
    show_session(ui, state, id);
}

#[cfg(tpui_ghostty)]
pub(super) fn show_session(ui: &mut Ui, state: &mut AppState, id: String) {
    let p = state.palette;
    let metrics = CodeMetrics::new(ui, state.config.code_font_size, 1.25);
    let pane = ui.available_rect_before_wrap();
    let area = pane.shrink2(Vec2::new(12.0, 10.0));
    let cols = ((area.width() / metrics.column_width) as u16).clamp(2, 512);
    let rows = ((area.height() / metrics.row_height) as u16).clamp(2, 256);
    if !matches!(state.connection, ConnectionState::Connected(_)) {
        let hint = "The terminal is back once the daemon is connected.";
        empty_state(ui, &p, Icon::SquareTerminal, "Not connected", hint, None);
        return;
    }
    if state.terminal_dock.observing.as_ref() != Some(&id) {
        state.observe_terminal(Some(id.clone()), rows, cols);
    }
    let shares_colors = state.features().terminal_palette_ownership;
    let dock = &mut state.terminal_dock;
    let Some(grid) = &mut dock.grid else {
        let (title, hint) = match &dock.error {
            Some(error) => ("No terminal", error.as_str()),
            None => ("Opening the terminal", "The daemon sends what the shell printed so far."),
        };
        empty_state(ui, &p, Icon::SquareTerminal, title, hint, None);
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

    if resize {
        let scale = ui.ctx().pixels_per_point();
        grid.resize(
            rows,
            cols,
            (metrics.column_width * scale).round() as u32,
            (metrics.row_height * scale).round() as u32,
        );
        dock.size = Some((rows, cols));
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
                let arrow = if lines > 0 { Key::ArrowUp } else { Key::ArrowDown };
                if let Some(code) = terminal_key(arrow, false) {
                    output.push(grid.key(code, 0, false).repeat(steps));
                }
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
        let row = ui.add_enabled_ui(selected.is_some(), |ui| menu_row(ui, &p, copy)).inner;
        if let Some(text) = selected.filter(|_| row.clicked()) {
            write_clipboard_text(ui.ctx(), &text);
        }
        let paste = MenuRow {
            icon: Some(Icon::ClipboardPaste),
            label: "Paste",
            shortcut: "Ctrl+Shift+V",
            ..Default::default()
        };
        let row = ui.add_enabled_ui(dock.ready, |ui| menu_row(ui, &p, paste)).inner;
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
        let (events, alt) = ui.input(|input| (input.events.clone(), input.modifiers.alt));
        for event in events {
            use egui::Event;
            match event {
                Event::Copy => {
                    if let Some(text) = grid.copy() {
                        write_clipboard_text(ui.ctx(), &text);
                    } else if dock.ready && !cfg!(target_os = "macos") {
                        output.push("\x03".into());
                    }
                }
                Event::Cut if dock.ready && !cfg!(target_os = "macos") => {
                    output.push("\x18".into())
                }
                Event::Paste(text) if dock.ready => output.extend(grid.paste(&text)),
                Event::Text(text)
                    if dock.ready
                        && !text.chars().any(char::is_control)
                        && !(alt && text.is_ascii()) =>
                {
                    output.push(text)
                }
                Event::Ime(egui::ImeEvent::Commit(text)) if dock.ready => output.push(text),
                Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } if dock.ready => {
                    if modifiers.command && modifiers.shift && key == Key::C {
                        if let Some(text) = grid.copy() {
                            write_clipboard_text(ui.ctx(), &text);
                        }
                    } else if modifiers.command && modifiers.shift && key == Key::V {
                        if let Some(text) = crate::clipboard::read_clipboard_text() {
                            output.extend(grid.paste(&text));
                        }
                    } else if !modifiers.mac_cmd
                        && let Some(code) = terminal_key(key, modifiers.ctrl || modifiers.alt)
                    {
                        output.push(grid.key(code, terminal_mods(modifiers), repeat));
                    }
                }
                _ => {}
            }
        }
    }

    let frame = grid.render();
    paint_terminal(ui, pane, area, &metrics, frame, response.has_focus(), &p);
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

#[cfg(tpui_ghostty)]
fn terminal_mods(modifiers: egui::Modifiers) -> u8 {
    u8::from(modifiers.shift)
        | (u8::from(modifiers.ctrl) << 1)
        | (u8::from(modifiers.alt) << 2)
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
fn terminal_key(key: Key, modified: bool) -> Option<u8> {
    let keys = [
        Key::Enter,
        Key::Backspace,
        Key::Tab,
        Key::Escape,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Insert,
        Key::Delete,
        Key::Space,
    ];
    let functions = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    if let Some(index) = keys.iter().position(|&k| k == key)
        && (key != Key::Space || modified)
    {
        return Some(index as u8);
    }
    if let Some(index) = functions.iter().position(|&k| k == key) {
        return Some(16 + index as u8);
    }
    let bytes = key.name().as_bytes();
    (modified && bytes.len() == 1 && bytes[0].is_ascii_alphanumeric())
        .then(|| bytes[0].to_ascii_lowercase())
}

#[cfg(tpui_ghostty)]
fn theme_colors(p: &Palette) -> crate::terminal::Colors {
    crate::terminal::Colors {
        foreground: packed_rgb(p.foreground),
        background: packed_rgb(p.surface0),
        ansi: p.terminal_ansi().map(packed_rgb),
    }
}

/// Paints the cells into `area`. The rest of `pane` takes the terminal's background.
#[cfg(tpui_ghostty)]
fn paint_terminal(
    ui: &Ui,
    pane: Rect,
    area: Rect,
    metrics: &CodeMetrics,
    frame: crate::terminal::Frame,
    focused: bool,
    p: &Palette,
) {
    let color = |rgb: u32| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    let painter = ui.painter().with_clip_rect(pane.intersect(ui.clip_rect()));
    painter.rect_filled(pane, 0.0, color(frame.background));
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
            let mut job = LayoutJob::single_section(
                cell.text.clone(),
                TextFormat {
                    font_id: metrics.font.clone(),
                    color: foreground,
                    italics: cell.flags & 8 != 0,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            let galley = painter.layout_job(job);
            let pos = Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5);
            painter.galley(pos, galley.clone(), foreground);
            if cell.flags & 4 != 0 {
                painter.galley(pos + Vec2::new(0.4, 0.0), galley, foreground);
            }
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
}

use super::workspace_tab::{self, Action, Tab};
use crate::protocol::TerminalInfo;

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

pub fn rail_width(state: &AppState, available: f32) -> f32 {
    if !cfg!(tpui_ghostty) || state.selected_directory().is_none() {
        return 0.0;
    }
    workspace_tab::rail_width(visible_tabs(state).count(), available)
}

/// The terminals with a tab. An open Quick Terminal shows in its own panel.
fn visible_tabs(state: &AppState) -> impl Iterator<Item = &TerminalInfo> {
    let quick = state.quick_terminal.open_id();
    state.terminal_tabs.entries.iter().filter(move |terminal| quick != Some(terminal.id.as_str()))
}

pub fn show_rail(
    ui: &mut Ui,
    state: &mut AppState,
    palette: &crate::theme::Palette,
    left: f32,
    width: f32,
    cy: f32,
) -> f32 {
    use crate::state::ActiveView;
    use egui::{Align, Layout, Pos2, Rect, UiBuilder, Vec2};

    if width == 0.0 {
        return left;
    }
    let mut selected = None;
    let mut close = None;
    let start = left + 4.0;
    let end = left + width;
    let height = crate::theme::ui_row(workspace_tab::HEIGHT);
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(start, cy - height / 2.0),
                Vec2::new(width - 4.0, height),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.set_clip_rect(row.max_rect().intersect(ui.clip_rect()));
    row.spacing_mut().item_spacing.x = workspace_tab::GAP;
    let strip_width = row.available_width();
    let tab_width = workspace_tab::tab_width(visible_tabs(state).count(), strip_width);
    if strip_width > 0.0 {
        egui::ScrollArea::horizontal()
            .id_salt("workspace_terminal_tabs")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut row, |ui| {
                ui.spacing_mut().item_spacing.x = workspace_tab::GAP;
                for terminal in visible_tabs(state) {
                    let title = terminal
                        .title
                        .as_deref()
                        .filter(|title| !title.is_empty())
                        .unwrap_or(&terminal.name);
                    let entry = Tab {
                        id: &terminal.id,
                        title: short_title(title),
                        tooltip: title,
                        icon: Icon::SquareTerminal,
                        selected: state.active_view == ActiveView::Terminal
                            && state.terminal_tabs.selected.as_ref() == Some(&terminal.id),
                        loading: false,
                        pinned: false,
                        close_label: "Close terminal tab",
                    };
                    match entry.show(ui, palette, tab_width) {
                        Some(Action::Select) => selected = Some(terminal.id.clone()),
                        Some(Action::Close) => close = Some(terminal.id.clone()),
                        None => {}
                    }
                }
            });
    }
    if let Some(terminal_id) = close {
        state.send_cmd(crate::client::UiCommand::CloseTerminal { terminal_id });
    }
    if let Some(id) = selected {
        state.quick_terminal.hide();
        if state.terminal_dock.error.is_some() {
            state.observe_terminal(None, 24, 80);
        }
        state.terminal_tabs.selected = Some(id);
        state.active_view = ActiveView::Terminal;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::short_title;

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
}
