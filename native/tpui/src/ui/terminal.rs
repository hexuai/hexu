use crate::{icons::Icon, state::AppState, ui::widgets::empty_state};
use egui::Ui;

#[cfg(tpui_ghostty)]
use crate::{client::UiCommand, clipboard::write_clipboard_text, state::ConnectionState};
#[cfg(tpui_ghostty)]
use egui::{
    Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, TextFormat, Vec2, text::LayoutJob,
};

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
    let metrics = CodeMetrics::new(ui, state.config.code_font_size, 1.25);
    let area = ui.available_rect_before_wrap().shrink(4.0);
    let cols = ((area.width() / metrics.column_width) as u16).clamp(2, 512);
    let rows = ((area.height() / metrics.row_height) as u16).clamp(2, 256);
    let Some(id) = state.terminal_tabs.selected.clone() else {
        let hint = state
            .terminal_tabs
            .error
            .as_deref()
            .unwrap_or("Use New terminal to open a shell.");
        empty_state(ui, &p, Icon::SquareTerminal, "No terminals", hint, None);
        return;
    };
    if !matches!(state.connection, ConnectionState::Connected(_)) {
        return;
    }
    if state.terminal_dock.observing.as_ref() != Some(&id) {
        state.observe_terminal(Some(id.clone()), rows, cols);
    }
    let dock = &mut state.terminal_dock;
    let Some(grid) = &mut dock.grid else {
        ui.label(dock.error.as_deref().unwrap_or("Connecting to terminal…"));
        return;
    };
    ui.allocate_space(area.size());
    let response = ui.interact(
        area,
        ui.scope_id().with(("terminal", &id)),
        Sense::click_and_drag(),
    );
    let first_frame = dock.focus != Some(response.id);
    dock.focus = Some(response.id);
    let claim = first_frame || response.clicked() || response.drag_started();
    if claim {
        response.request_focus();
    }
    let resize = dock.ready
        && (claim
            || ((grid.rows, grid.cols) != (rows, cols)
                && (response.has_focus() || dock.size != Some((rows, cols)))));
    let claim_size = claim || resize;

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
            grid.scroll(-lines);
            dock.wheel_remainder -= lines as f32;
        }
    }
    let cell_at = |position: Pos2| {
        let offset = position - area.min;
        (
            ((offset.x / metrics.column_width) as u16).min(grid.cols - 1),
            ((offset.y / metrics.row_height) as u16).min(grid.rows - 1),
        )
    };
    if response.drag_started() {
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

    let mut output = Vec::new();
    response.context_menu(|ui| {
        if ui.button("Copy").clicked() {
            if let Some(text) = grid.copy() {
                write_clipboard_text(ui.ctx(), &text);
            }
            ui.close();
        }
        if ui
            .add_enabled(dock.ready, egui::Button::new("Paste"))
            .clicked()
        {
            if let Some(text) = crate::clipboard::read_clipboard_text()
                && let Some(bytes) = grid.paste(&text)
            {
                output.push(bytes);
            }
            ui.close();
        }
    });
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
                        let mods = u8::from(modifiers.shift)
                            | (u8::from(modifiers.ctrl) << 1)
                            | (u8::from(modifiers.alt) << 2);
                        output.push(grid.key(code, mods, repeat));
                    }
                }
                _ => {}
            }
        }
    }

    let frame = grid.render();
    paint_terminal(ui, area, &metrics, frame, response.has_focus(), p.accent);
    if let Some(error) = dock.error.as_deref() {
        let painter = ui.painter().with_clip_rect(area);
        let position = area.left_bottom() + Vec2::new(6.0, -6.0);
        painter.text(
            position,
            Align2::LEFT_BOTTOM,
            error,
            metrics.font.clone(),
            p.foreground_muted,
        );
    }
    if resize {
        state.send_cmd(UiCommand::ResizeTerminal {
            terminal_id: id.clone(),
            rows,
            cols,
            claim: claim_size,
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
fn paint_terminal(
    ui: &Ui,
    area: Rect,
    metrics: &CodeMetrics,
    frame: crate::terminal::Frame,
    focused: bool,
    selection: Color32,
) {
    let color = |rgb: u32| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    let painter = ui.painter().with_clip_rect(area);
    painter.rect_filled(area, 0.0, color(frame.background));
    let size = Vec2::new(metrics.column_width, metrics.row_height);
    let rect_at = |x: u16, y: u16| {
        Rect::from_min_size(
            area.min + Vec2::new(x as f32 * size.x, y as f32 * size.y),
            size,
        )
    };
    for cell in &frame.cells {
        if cell.flags & 32 != 0 {
            painter.rect_filled(rect_at(cell.x, cell.y), 0.0, selection.gamma_multiply(0.45));
        } else if cell.background != frame.background {
            painter.rect_filled(rect_at(cell.x, cell.y), 0.0, color(cell.background));
        }
    }
    for cell in &frame.cells {
        let rect = rect_at(cell.x, cell.y);
        let mut foreground = color(cell.foreground);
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
    if let Some((x, y, style)) = frame.cursor {
        let rect = rect_at(x, y);
        let stroke = Stroke::new(1.0, Color32::LIGHT_GRAY);
        match (style, focused) {
            (0, true) => {
                painter.vline(rect.left(), rect.y_range(), stroke);
            }
            (2, true) => {
                painter.hline(rect.x_range(), rect.bottom() - 1.0, stroke);
            }
            (1, true) => {
                painter.rect_filled(rect, 0.0, Color32::from_white_alpha(100));
            }
            _ => {
                painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            }
        }
    }
}

const TAB_WIDTH: f32 = 150.0;

pub fn rail_width(state: &AppState, available: f32) -> f32 {
    if !cfg!(tpui_ghostty) || state.selected_directory().is_none() {
        return 0.0;
    }
    let tabs = if state.terminal_tabs.entries.is_empty() {
        0.0
    } else {
        (state.terminal_tabs.entries.len() as f32 * TAB_WIDTH)
            .min((available * 0.5 - 64.0).max(0.0))
    };
    tabs + 36.0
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
    use crate::theme::ui_font;
    use crate::ui::widgets::{IconButton, tooltip, truncated_galley};
    use egui::{Align, Layout, Pos2, Rect, UiBuilder, Vec2};
    use fastframe_fonts::Weight;

    if width < 30.0 {
        return left;
    }
    let mut selected = None;
    let mut close = None;
    let start = left + 4.0;
    let end = left + width;
    let height = 30.0;
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(start, cy - height / 2.0),
                Vec2::new(width - 4.0, height),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.set_clip_rect(row.max_rect().intersect(ui.clip_rect()));
    let new = row
        .add_enabled_ui(
            !state.terminal_tabs.creating
                && matches!(
                    state.connection,
                    crate::state::ConnectionState::Connected(_)
                ),
            |ui| IconButton::new(Icon::SquareTerminal, "New terminal").show(ui, palette),
        )
        .inner;
    if !state.terminal_tabs.entries.is_empty() {
        egui::ScrollArea::horizontal()
            .id_salt("workspace_terminal_tabs")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut row, |ui| {
                ui.horizontal(|ui| {
                    for terminal in &state.terminal_tabs.entries {
                        let active = state.active_view == ActiveView::Terminal
                            && state.terminal_tabs.selected.as_ref() == Some(&terminal.id);
                        let label = terminal
                            .title
                            .as_deref()
                            .filter(|title| !title.is_empty())
                            .unwrap_or(&terminal.name);
                        let text = truncated_galley(
                            ui.painter(),
                            label,
                            ui_font(Weight::Medium, 13.0),
                            if active {
                                palette.foreground
                            } else {
                                palette.foreground_muted
                            },
                            TAB_WIDTH - 53.0,
                        );
                        ui.push_id(&terminal.id, |ui| {
                            let tab =
                                ui.add(egui::Button::new(text).selected(active).frame(active));
                            if tooltip(tab, palette, label, None).clicked() {
                                selected = Some(terminal.id.clone());
                            }
                            if IconButton::new(Icon::X, "Close terminal")
                                .small()
                                .show(ui, palette)
                                .clicked()
                            {
                                close = Some(terminal.id.clone());
                            }
                        });
                    }
                });
            });
    }
    if let Some(terminal_id) = close {
        state.send_cmd(crate::client::UiCommand::CloseTerminal { terminal_id });
    }
    if new.clicked() {
        state.create_terminal_tab();
    }
    if let Some(id) = selected {
        if state.terminal_dock.error.is_some() {
            state.observe_terminal(None, 24, 80);
        }
        state.terminal_tabs.selected = Some(id);
        state.active_view = ActiveView::Terminal;
    }
    end
}
