mod board;

use crate::flow;
use crate::client::UiCommand;
use crate::motion::Pill;
use crate::pane::{self, Pane};
use crate::clipboard::write_clipboard_text;
use crate::diff_cache::{
    ChangesLayout, DiffCache, DiffLineKind, DiffMinimapMark, DiffStatusFilter, DiffTreeRow,
    DiffViewMode, FNV_OFFSET, FileStatusBadge, FlatDiffRow, PreviewLine, SplitCell, WordHighlight,
    diffstat_blocks, display_columns, fnv_bytes, format_diff_count, format_file_size, language_of,
    with_explorer_state,
};
use crate::highlight::{append_line, is_ready};
use crate::icons::{FileIcon, Icon};
use crate::markdown::line_height;
use crate::processes::{Owner, ProcessInfo};
use crate::protocol::DiffScope;
use crate::session::kept_scroll;
use crate::state::{
    ActiveView, AppState, ConnectionState, ExplorerTab, error_text, home_relative, plural,
};
use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::disk::show_disk_tab;
use crate::ui::processes::{
    cpu_tone, disk_text, end_button, format_cpu, format_memory, format_uptime, net_split,
    paint_command,
};
use crate::ui::sidebar::BAR_HEIGHT;
use crate::ui::fit::{self, FitPanel};
use crate::ui::{CARD_MARGIN, frame_stats};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, IconButton, MenuRow, ScrollKey, SelectStyle, TextButton, Tone,
    cached_no_wrap_galley, context_menu, copy_button, dialog_backdrop, diff_sign_width,
    empty_state, hairline, has_open_menu, hover_fill, label_at, menu_row, menu_separator, muted,
    neutral_fill, paint_cached_text, paint_file_icon, paint_hover, paint_icon, paint_meter,
    paint_path, paint_spinner, paint_text_fades, paint_truncated_text, paint_vertical_rule,
    pointer_in, row_galley_top, scroll_with_key, search_field, segmented_control, select,
    show_with_end_fades, text_tooltip, tooltip, truncated_galley,
};
use egui::emath::GuiRounding as _;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Galley, Id, Key, Layout, Painter, Pos2,
    Rangef, Rect, Response, Sense, Stroke, TextFormat, Ui, UiBuilder, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub(super) const MARGIN: f32 = 8.0;
const FILE_ROW_HEIGHT: f32 = 28.0;
const DIFF_HEADER_HEIGHT: f32 = 32.0;
const CAN_SCROLL: &str = "explorer can scroll";
/// Time per frame for colouring a file preview that has just opened.
const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(4);

/// Where [`with_explorer_state`] keeps the view state of the explorer.
pub fn view_id() -> Id {
    Id::unique("paseo_right_explorer_view")
}

/// The resizable dock with the selected workspace's files, changes and terminals.
pub fn show_right_explorer(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let id = "paseo_right_explorer";
    let panel = egui::Panel::right(id)
        .show_separator_line(false)
        .default_size(state.right_explorer_width)
        .frame(
            egui::Frame::new()
                .fill(if p.glass.is_some() {
                    Color32::TRANSPARENT
                } else {
                    p.surface_sidebar
                })
                .inner_margin(egui::Margin {
                    left: 1,
                    bottom: if state.frame_stats.show_hud {
                        (frame_stats::STRIP + CARD_MARGIN) as i8
                    } else {
                        0
                    },
                    ..egui::Margin::ZERO
                }),
        );
    FitPanel { id, panel, widths: Rangef::new(310.0, 1200.0) }
        .show(ui, |ui| {
            let rect = ui.max_rect();
            state.right_explorer_width = rect.width() + 1.0;
            pane::show(ui, Pane::Explorer, rect, |ui| {
                show_explorer(ui, state, &p);
                0.0
            });
        });
}

fn show_explorer(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let rect = ui.max_rect();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    match show_tabs(ui, state, p) {
        TabAction::Switch => state.sync_explorer_for_selected(),
        TabAction::Refresh if state.explorer.active_tab == ExplorerTab::Disk => {
            state.worktrees.refresh();
            state.scratch.refresh();
            // The next frame starts to read.
            ui.ctx().request_repaint();
        }
        TabAction::Refresh => state.refresh_explorer_for_selected(),
        TabAction::None => {}
    }
    state.sync_board(true);
    let typing = ui.memory(|m| m.focused().is_some());
    if !typing && ui.rect_contains_pointer(rect) {
        let can_scroll = ui.data(|d| d.get_temp(Id::unique(CAN_SCROLL))).unwrap_or(true);
        scroll_with_key(ui, ui.available_height(), can_scroll);
    }
    match state.explorer.active_tab {
        ExplorerTab::Files => show_files_tab(ui, state),
        ExplorerTab::Changes => show_changes_tab(ui, state),
        ExplorerTab::Disk => show_disk_tab(ui, state),
        ExplorerTab::Processes => show_processes_tab(ui, state),
        ExplorerTab::Board => board::show(ui, state, p),
    }
}

/// Shows the main scroll area of a tab, and keeps whether it can scroll for the keys of the next
/// frame.
pub(super) fn tab_scroll<R>(
    ui: &mut Ui,
    key: &str,
    area: egui::ScrollArea,
    show: impl FnOnce(&mut Ui, egui::ScrollArea) -> egui::scroll_area::ScrollAreaOutput<R>,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let output = kept_scroll(ui, key, area, show);
    let can_scroll = output.content_size.y > output.inner_rect.height();
    ui.data_mut(|d| d.insert_temp(Id::unique(CAN_SCROLL), can_scroll));
    output
}

enum TabAction {
    None,
    Switch,
    Refresh,
}

/// Draws the tab bar. Returns whether the user switched tabs or requested a manual refresh.
fn show_tabs(ui: &mut Ui, state: &mut AppState, p: &Palette) -> TabAction {
    let mut action = TabAction::None;
    // The rule continues the top edge of the page beside it.
    sub_bar(ui, p, BAR_HEIGHT, |ui| {
        let changes = state.explorer.diff_files.len();
        let processes = state.workspace_spawned_processes().len();
        let board = state.features().workspace_board || state.explorer.active_tab == ExplorerTab::Board;
        let compact = ui.available_width() < if board { ui_row(445.0) } else { 380.0 };
        let icons = board && ui.available_width() < ui_row(306.0);
        if compact {
            ui.spacing_mut().item_spacing.x = 2.0;
        }
        let pill = Pill::new(ui, Id::unique("explorer_pill"));
        for (tab, label, count, icon) in [
            (ExplorerTab::Files, "Files", 0, Icon::FolderOpen),
            (ExplorerTab::Changes, "Changes", changes, Icon::FileDiff),
            (ExplorerTab::Disk, "Disk", 0, Icon::HardDrive),
            (ExplorerTab::Processes, "Processes", processes, Icon::Cpu),
            (ExplorerTab::Board, "Board", 0, Icon::MessageSquare),
        ] {
            if tab == ExplorerTab::Board && !board {
                continue;
            }
            let active = state.explorer.active_tab == tab;
            let tip = if tab == ExplorerTab::Board { "Messaging board" } else { label };
            let response = if icons {
                IconButton::new(icon, tip).active(active).show(ui, p)
            } else {
                let count = if board && compact { 0 } else { count };
                let button = tab_button(ui, p, &pill, label, count, active, compact);
                if tab == ExplorerTab::Board { tooltip(button, p, tip, None) } else { button }
            };
            if response.clicked() && !active {
                state.explorer.active_tab = tab;
                action = TabAction::Switch;
            }
        }
        pill.paint_styled(ui, p, 6, p.surface_sidebar_selected);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if IconButton::new(Icon::RefreshCw, "Refresh")
                .show(ui, p)
                .clicked()
            {
                action = TabAction::Refresh;
            }
        });
    });
    action
}

/// Height of the bar under the tabs, its rule excluded.
pub(crate) fn sub_bar_height() -> f32 {
    ui_row(CONTROL_HEIGHT) + 12.0
}

/// A toolbar with a rule under it.
pub(crate) fn sub_bar(ui: &mut Ui, p: &Palette, height: f32, content: impl FnOnce(&mut Ui)) {
    let control_h = ui_row(CONTROL_HEIGHT);
    let size = Vec2::new(ui.available_width(), height);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    // Exactly as tall as the controls, which is what a scroll area inside takes as its height.
    let row = Vec2::new(bar.width() - 2.0 * MARGIN, control_h);
    // Rounds down the page, which lines the tabs up with the main tab bar.
    let top = (bar.center().y - control_h * 0.5).round_to_pixels(ui.pixels_per_point());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::new(bar.left() + MARGIN, top), row))
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 4.0;
    content(&mut child);
    hairline(ui, p);
}

fn tab_button(
    ui: &mut Ui,
    p: &Palette,
    pill: &Pill,
    label: &str,
    count: usize,
    active: bool,
    compact: bool,
) -> Response {
    let font = ui_font(Weight::Medium, 13.0);
    let label_galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let count_galley = (count > 0).then(|| {
        ui.painter().layout_no_wrap(
            count.to_string(),
            ui_font(Weight::Regular, 12.0),
            p.foreground_extra_muted,
        )
    });
    let pad = if compact { 6.0 } else { 10.0 };
    let gap = if compact { 4.0 } else { 6.0 };
    let label_w = label_galley.size().x;
    let count_w = count_galley.as_ref().map_or(0.0, |g| g.size().x + gap);
    let size = Vec2::new((label_w + count_w + pad * 2.0).ceil(), CONTROL_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let bare = !active || pill.select(ui, resp.id, rect);
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hovered && bare);
    let color = if active || hovered {
        p.foreground
    } else {
        p.foreground_muted
    };
    let cy = rect.center().y;
    let left = rect.left() + pad;
    let at = Pos2::new(left, row_galley_top(ui.painter(), cy, &label_galley));
    ui.painter()
        .galley_with_override_text_color(at, label_galley, color);
    if let Some(galley) = count_galley {
        let at = Pos2::new(left + label_w + gap, row_galley_top(ui.painter(), cy, &galley));
        ui.painter().galley(at, galley, p.foreground_extra_muted);
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), active, label)
    });
    resp
}

fn show_error(ui: &mut Ui, p: &Palette, message: &str) {
    empty_state(ui, p, Icon::CircleAlert, "Could not load", message, None);
}

pub(super) fn show_loading(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space((ui.available_height() * 0.46 - 20.0).max(24.0));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        let time = ui.input(|i| i.time);
        paint_spinner(ui.painter(), rect.center(), 8.0, p.foreground_muted, time);
        ui.add_space(8.0);
        ui.label(muted(p, text));
    });
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// A click in the file list.
enum FileAction {
    OpenDirectory(Option<String>),
    Preview(String),
}

fn show_files_tab(ui: &mut Ui, state: &mut AppState) {
    if state.explorer.preview_path.is_some() {
        show_file_preview(ui, state);
        return;
    }
    let p = state.palette;
    if state.selected_workspace_id.is_none() && state.selected_agent_id.is_none() {
        let hint = "Open a workspace to browse its files.";
        empty_state(ui, &p, Icon::Folder, "No workspace open", hint, None);
        return;
    }
    if state.explorer.current_cwd.is_empty() && state.selected_directory().is_some() {
        state.refresh_explorer_for_selected();
    }
    let mut action = None;
    with_explorer_state(view_id(), |view| {
        sub_bar(ui, &p, sub_bar_height(), |ui| {
            let width = ui.available_width();
            let filter = &mut view.file_filter;
            search_field(ui, &p, "file_filter", filter, "Filter files", width);
        });
        if !state.explorer.current_path.is_empty() {
            action = show_breadcrumbs(ui, state, &p);
        }
        if let Some(error) = &state.explorer.file_error {
            show_error(ui, &p, error);
            return;
        }
        if !state.explorer.files_loaded && state.explorer.files.is_empty() {
            ui.add_space((ui.available_height() * 0.46 - 20.0).max(24.0));
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                let time = ui.input(|i| i.time);
                paint_spinner(ui.painter(), rect.center(), 8.0, p.foreground_muted, time);
                ui.add_space(8.0);
                ui.label(muted(&p, "Loading files"));
            });
            return;
        }
        view.file_filter_cache.ensure_fresh(
            &state.explorer.current_cwd,
            &state.explorer.current_path,
            &state.explorer.files,
            &view.file_filter,
        );
        let indices = view.file_filter_cache.indices();
        if indices.is_empty() {
            let (icon, title) = if state.explorer.files.is_empty() {
                (Icon::Folder, "This folder is empty")
            } else {
                (Icon::Search, "No matching files")
            };
            empty_state(ui, &p, icon, title, "", None);
            return;
        }
        ui.add_space(4.0);
        let key = format!("files/{}", state.explorer.current_path);
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        tab_scroll(ui, &key, area, |ui, area| {
            area.show_rows(ui, ui_row(FILE_ROW_HEIGHT), indices.len(), |ui, range| {
                for &index in &indices[range] {
                    let entry = &state.explorer.files[index];
                    if file_row(ui, &p, entry).clicked() {
                        action = Some(if entry.kind == "directory" {
                            FileAction::OpenDirectory(Some(entry.path.clone()))
                        } else {
                            FileAction::Preview(entry.path.clone())
                        });
                    }
                }
            })
        });
    });

    let cwd = state.explorer.current_cwd.clone();
    match action {
        Some(FileAction::OpenDirectory(path)) => {
            with_explorer_state(view_id(), |view| view.file_filter.clear());
            state.explorer.preview_path = None;
            state.explorer.preview_error = None;
            state.explorer.files_loaded = false;
            state.send_cmd(UiCommand::ListFiles { cwd, path });
        }
        Some(FileAction::Preview(path)) if is_raster_image_path(&path) => {
            state.explorer.preview_path = Some(path);
            state.explorer.preview_error = None;
            state.explorer.preview_content.clear();
        }
        Some(FileAction::Preview(path)) => {
            state.explorer.preview_error = None;
            state.send_cmd(UiCommand::ReadFile { cwd, path });
        }
        None => {}
    }
}

fn show_breadcrumbs(ui: &mut Ui, state: &AppState, p: &Palette) -> Option<FileAction> {
    let root = state
        .explorer
        .current_cwd
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("/");
    let path = state.explorer.current_path.trim_matches('/');
    let mut crumbs = vec![(root, None)];
    let ends = path.match_indices('/').map(|(at, _)| at);
    // The daemon calls the workspace's own folder ".".
    let whole = (path != ".").then_some(path.len());
    for end in ends.chain(whole) {
        let name = path[..end].rsplit('/').next().unwrap_or_default();
        crumbs.push((name, Some(path[..end].to_owned())));
    }
    let mut action = None;
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 2,
        })
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let last = crumbs.len() - 1;
                for (i, (name, target)) in crumbs.into_iter().enumerate() {
                    if i > 0 {
                        let (slot, _) =
                            ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                        let tint = p.foreground_extra_muted;
                        paint_icon(ui, Icon::ChevronRight, slot.center(), 12.0, tint);
                    }
                    if crumb(ui, p, name, i == last).clicked() {
                        action = Some(FileAction::OpenDirectory(target));
                    }
                }
            });
        });
    action
}

fn crumb(ui: &mut Ui, p: &Palette, name: &str, current: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        ui_font(Weight::Regular, 12.0),
        Color32::PLACEHOLDER,
    );
    let size = Vec2::new(galley.size().x + 8.0, ui_row(20.0));
    let sense = if current {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = !current && (resp.hovered() || resp.has_focus());
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(4), hovered);
    let color = if current || hovered {
        p.foreground
    } else {
        p.foreground_muted
    };
    let at = rect.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(at, galley, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !current, name));
    resp
}

fn file_row(ui: &mut Ui, p: &Palette, entry: &crate::protocol::FileEntry) -> Response {
    let is_dir = entry.kind == "directory";
    let size = Vec2::new(ui.available_width(), ui_row(FILE_ROW_HEIGHT));
    let (slot, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &entry.name));
    let rect = slot.shrink2(Vec2::new(MARGIN, 0.0));
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), resp.hovered() || resp.has_focus());
    let cy = rect.center().y;
    let icon_at = Pos2::new(rect.left() + 16.0, cy);
    if is_dir {
        let icon = if resp.hovered() {
            Icon::FolderOpen
        } else {
            Icon::Folder
        };
        paint_icon(ui, icon, icon_at, 16.0, p.foreground_muted);
    } else {
        paint_file_icon(ui, FileIcon::for_name(&entry.name), icon_at, 16.0);
    }
    let mut right = rect.right() - 8.0;
    if let Some(bytes) = entry.size.filter(|_| !is_dir) {
        let at = Pos2::new(right, cy);
        let font = ui_font(Weight::Regular, 12.0);
        let text = format_file_size(bytes);
        right -= paint_cached_text(
            ui.painter(),
            at,
            Align2::RIGHT_CENTER,
            text,
            font,
            p.foreground_extra_muted,
        )
            .width()
            + 12.0;
    }
    let left = rect.left() + 32.0;
    let font = ui_font(Weight::Regular, 13.0);
    fit::lacks(ui.painter(), |width| width(&entry.name, &font) - (right - left));
    let name = super::widgets::middle_elided_galley(
        ui.painter(),
        &entry.name,
        font,
        p.foreground,
        right - left,
    );
    let top = super::widgets::row_galley_top(ui.painter(), cy, &name);
    ui.painter().galley(Pos2::new(left, top), name, p.foreground);
    resp
}

/// Has the panel make room for the name of a file and the folder after it.
fn lacks_for_file(painter: &Painter, name: &str, dir: &str, room: f32) {
    fit::lacks(painter, |width| {
        let name = width(name, &ui_font(Weight::Medium, 13.0));
        let dir = if dir.is_empty() { 0.0 } else { 8.0 + width(dir, &ui_font(Weight::Regular, 12.0)) };
        name + dir - room
    });
}

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

pub fn is_raster_image_path(path: &str) -> bool {
    has_extension(path, &["png", "jpg", "jpeg", "webp", "gif"])
}

fn show_file_preview(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let Some(path) = state.explorer.preview_path.clone() else {
        return;
    };
    let content = &state.explorer.preview_content;
    let is_image = is_raster_image_path(&path);
    let mut back = false;
    sub_bar(ui, &p, sub_bar_height(), |ui| {
        back = IconButton::new(Icon::ArrowLeft, "Back to files")
            .show(ui, &p)
            .clicked();
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !is_image {
                copy_button(ui, &p, "Copy file", content);
                ui.add_space(4.0);
            }
            let rect = ui.available_rect_before_wrap();
            let cy = rect.center().y;
            let icon_at = Pos2::new(rect.left() + 12.0, cy);
            paint_file_icon(ui, FileIcon::for_name(name), icon_at, 16.0);
            let left = rect.left() + 28.0;
            let font = ui_font(Weight::Medium, 13.0);
            let width = rect.right() - left;
            lacks_for_file(ui.painter(), name, dir, width);
            let name_w =
                paint_truncated_text(ui.painter(), left, cy, width, name, font, p.foreground);
            paint_truncated_text(
                ui.painter(),
                left + name_w + 8.0,
                cy,
                width - name_w - 8.0,
                dir,
                ui_font(Weight::Regular, 12.0),
                p.foreground_extra_muted,
            );
        });
    });

    let code_size = state.config.code_font_size;
    let cwd = state.explorer.current_cwd.as_str();
    if let Some(error) = &state.explorer.preview_error {
        show_error(ui, &p, error);
    } else if is_image {
        media_scroll(ui, &path, |ui, width| {
            crate::media::show_inline_image(ui, "", &path, Some(cwd), &p, width);
        });
    } else if has_extension(&path, &["svg"]) {
        media_scroll(ui, &path, |ui, _| {
            crate::media::show_inline_svg(ui, ("explorer_svg", &path), content, &p, code_size);
        });
    } else if has_extension(&path, &["mmd", "mermaid"]) {
        let file_name = path.rsplit('/').next().unwrap_or(&path);
        media_scroll(ui, &path, |ui, _| {
            crate::mermaid::show_mermaid_viewer(
                ui,
                ("explorer_mermaid", &path),
                content,
                Some(file_name),
                &p,
                code_size,
            );
        });
    } else if has_extension(&path, &["html", "htm"]) {
        let full_path = std::path::Path::new(cwd).join(&path);
        let full_path = full_path.to_string_lossy();
        media_scroll(ui, &path, |ui, _| {
            crate::media::show_html_viewer(
                ui,
                ("explorer_html", &path),
                content,
                Some(&full_path),
                &p,
                code_size,
            );
        });
    } else {
        show_source(ui, &p, view_id(), &path, content, code_size);
    }
    if back {
        state.explorer.preview_path = None;
        state.explorer.preview_error = None;
    }
}

/// A text file with line numbers and highlighting, which `id` keeps between frames.
pub fn show_source(ui: &mut Ui, p: &Palette, id: Id, path: &str, content: &str, font_size: f32) {
    with_explorer_state(id, |view| {
        let cache = &mut view.preview_cache;
        cache.ensure_fresh(path, content);
        if cache.needs_colours()
            && is_ready(language_of(path), content, ui.ctx())
            && cache.highlight_more(HIGHLIGHT_BUDGET)
        {
            ui.ctx().request_repaint();
        }
        show_code(ui, p, path, font_size, cache.lines(), cache.max_columns());
    });
}

fn media_scroll(ui: &mut Ui, path: &str, content: impl FnOnce(&mut Ui, f32)) {
    // It fills any width, so the panel gets no narrower.
    fit::lacks(ui.painter(), |_| 0.0);
    let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    tab_scroll(ui, &format!("preview/{path}"), area, |ui, area| {
        area.show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    let width = ui.available_width();
                    content(ui, width);
                });
        })
    });
}

/// Sizes shared by the code, diff and terminal rows.
struct CodeMetrics {
    font: FontId,
    row_height: f32,
    column_width: f32,
}

impl CodeMetrics {
    fn new(ui: &Ui, font_size: f32, spacing: f32) -> Self {
        let font = FontId::monospace(font_size);
        let column_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        Self {
            row_height: line_height(font_size, spacing),
            font,
            column_width,
        }
    }

    /// Width of a line that is not wrapped, of which `width` measures a short one.
    fn line_width(&self, text: &str, width: &dyn Fn(&str, &FontId) -> f32) -> f32 {
        if text.is_ascii() || text.len() > LONG_LINE_SLICE_BYTES {
            display_columns(text) as f32 * self.column_width
        } else {
            width(text, &self.font)
        }
    }

    /// Width of a column of line numbers that go up to `last`.
    fn gutter(&self, last: usize) -> f32 {
        let digits = last.max(1).ilog10() + 1;
        (digits.max(2) as f32 * self.column_width + 20.0).ceil()
    }

    fn paint_number(&self, painter: &Painter, right: f32, cy: f32, number: usize, p: &Palette) {
        let mut buf = [0u8; 20];
        let text = format_usize(number, &mut buf);
        let color = p.foreground_extra_muted;
        let galley = cached_no_wrap_galley(painter, text, self.font.clone(), color);
        let x = right - 8.0 - galley.size().x;
        painter.galley(Pos2::new(x, code_top(cy, galley.size().y)), galley, color);
    }
}

#[inline]
fn format_usize(mut n: usize, buf: &mut [u8; 20]) -> &str {
    let mut i = buf.len();
    if n == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while n > 0 {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    // SAFETY: `buf[i..]` contains only ASCII digits.
    unsafe { std::str::from_utf8_unchecked(&buf[i..]) }
}

/// Horizontal slice of a long line covering the visible viewport columns plus margin.
struct LineWindow<'a> {
    slice: &'a str,
    start_col: usize,
    total_cols: usize,
}

const LONG_LINE_SLICE_BYTES: usize = 512;
const HORIZONTAL_WINDOW_MARGIN_COLS: usize = 32;

fn visible_line_window<'a>(
    content: &'a str,
    scroll_x: f32,
    view_width: f32,
    column_width: f32,
) -> Option<LineWindow<'a>> {
    if content.len() <= LONG_LINE_SLICE_BYTES || column_width <= 0.0 {
        return None;
    }
    let first_col = ((scroll_x / column_width).floor().max(0.0) as usize)
        .saturating_sub(HORIZONTAL_WINDOW_MARGIN_COLS);
    let last_col = (((scroll_x + view_width.max(0.0)) / column_width).ceil().max(0.0) as usize)
        .saturating_add(HORIZONTAL_WINDOW_MARGIN_COLS);

    let bytes = content.as_bytes();
    if bytes.is_ascii() && !bytes.contains(&b'\t') {
        let total_cols = bytes.len();
        let start = first_col.min(total_cols);
        let end = last_col.min(total_cols).max(start);
        return Some(LineWindow {
            slice: &content[start..end],
            start_col: start,
            total_cols,
        });
    }

    let mut col = 0usize;
    let mut start_byte = content.len();
    let mut start_col = 0usize;
    let mut end_byte = content.len();
    let mut found_start = false;
    for (byte_idx, ch) in content.char_indices() {
        let w = if ch == '\t' { 4 } else { 1 };
        if !found_start && col + w > first_col {
            start_byte = byte_idx;
            start_col = col;
            found_start = true;
        }
        col += w;
        if col >= last_col && end_byte == content.len() {
            end_byte = byte_idx + ch.len_utf8();
        }
    }
    if !found_start {
        start_byte = content.len();
        start_col = col;
        end_byte = content.len();
    } else if end_byte < start_byte {
        end_byte = start_byte;
    }
    Some(LineWindow {
        slice: &content[start_byte..end_byte],
        start_col,
        total_cols: col,
    })
}

/// Line-numbered source. The numbers stay in place while long lines scroll sideways.
fn show_code(
    ui: &mut Ui,
    p: &Palette,
    path: &str,
    font_size: f32,
    lines: &[PreviewLine],
    max_columns: usize,
) {
    let metrics = CodeMetrics::new(ui, font_size, 1.5);
    let gutter = metrics.gutter(lines.len());
    ui.add_space(4.0);
    let view = ui.available_rect_before_wrap();
    let code_w = gutter + max_columns as f32 * metrics.column_width + 16.0;
    let width = view.width().max(code_w.ceil());
    let area = egui::ScrollArea::both().auto_shrink([false, false]);
    tab_scroll(ui, &format!("preview/{path}"), area, |ui, area| {
        show_with_end_fades(ui, area, |ui, viewport| {
            ui.set_min_size(Vec2::new(width, lines.len() as f32 * metrics.row_height));
            let origin = ui.max_rect().min;
            let first = (viewport.top() / metrics.row_height) as usize;
            let scroll_x = view.left() - origin.x;
            for (index, line) in lines.iter().enumerate().skip(first) {
                let top = index as f32 * metrics.row_height;
                if top > viewport.bottom() {
                    break;
                }
                let top = origin.y + top;
                let row = Rect::from_x_y_ranges(view.x_range(), top..=top + metrics.row_height);
                let number_right = view.left() + gutter - 4.0;
                metrics.paint_number(ui.painter(), number_right, row.center().y, index + 1, p);
                let rect = row.with_min_x(view.left() + gutter);
                fit::lacks(ui.painter(), |width| metrics.line_width(&line.text, width) + 16.0 - rect.width());
                if let Some(win) =
                    visible_line_window(&line.text, scroll_x, rect.width(), metrics.column_width)
                {
                    let galley = cached_no_wrap_galley(
                        ui.painter(),
                        win.slice,
                        metrics.font.clone(),
                        p.foreground,
                    );
                    paint_code_window(
                        ui,
                        rect,
                        scroll_x,
                        win.start_col as f32 * metrics.column_width,
                        win.total_cols as f32 * metrics.column_width,
                        galley,
                        p.foreground,
                        Color32::TRANSPARENT,
                    );
                } else {
                    let galley = preview_galley(ui, line, &metrics.font, p);
                    paint_code(ui, rect, scroll_x, galley, p.foreground, Color32::TRANSPARENT);
                }
            }
        })
    });
}

/// Where a line of code and its number start in a row around `center`.
fn code_top(center: f32, line_height: f32) -> f32 {
    center - line_height * 0.5
}

/// Paints the part of a line of code in `rect`, which has `fill`, scrolled by `scroll_x`.
fn paint_code(ui: &Ui, rect: Rect, scroll_x: f32, galley: Arc<Galley>, color: Color32, fill: Color32) {
    let size = galley.size();
    let at = Pos2::new(rect.left() - scroll_x, code_top(rect.center().y, size.y));
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .galley(at, galley, color);
    paint_text_fades(ui, rect, Rangef::new(at.x, at.x + size.x), fill);
}

#[allow(clippy::too_many_arguments)]
fn paint_code_window(
    ui: &Ui,
    rect: Rect,
    scroll_x: f32,
    offset_x: f32,
    total_width: f32,
    galley: Arc<Galley>,
    color: Color32,
    fill: Color32,
) {
    let size = galley.size();
    let line_left = rect.left() - scroll_x;
    let at = Pos2::new(line_left + offset_x, code_top(rect.center().y, size.y));
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .galley(at, galley, color);
    paint_text_fades(ui, rect, Rangef::new(line_left, line_left + total_width), fill);
}

fn preview_galley(ui: &Ui, line: &PreviewLine, font: &FontId, p: &Palette) -> Arc<Galley> {
    if line.spans.is_empty() {
        return cached_no_wrap_galley(ui.painter(), &line.text, font.clone(), p.foreground);
    }
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let format = TextFormat {
        font_id: font.clone(),
        ..Default::default()
    };
    append_line(&mut job, &line.text, &line.spans, &format, p);
    ui.painter().layout_job(job)
}

// ---------------------------------------------------------------------------
// Changes
// ---------------------------------------------------------------------------

const TREE_LEFT_PAD: f32 = 12.0;
const TREE_INDENT_STEP: f32 = 16.0;
const TREE_ICON_SLOT: f32 = 16.0;
const TREE_ICON_GAP: f32 = 8.0;
const MINIMAP_GUTTER: f32 = 10.0;

enum ChangeTreeAction {
    ToggleFolder(String),
    CollapseSubtree(String),
    SelectFile(String),
    ToggleReviewed(String),
    OpenFile(String),
    CopyRelative(String),
    CopyFull(String),
}

/// Returns whether the button was clicked.
fn whitespace_button(ui: &mut Ui, p: &Palette, hidden: bool) -> bool {
    let label = if hidden { "Show whitespace changes" } else { "Hide whitespace changes" };
    IconButton::new(Icon::Pilcrow, label).active(hidden).show(ui, p).clicked()
}

fn toggle_whitespace(state: &mut AppState) {
    state.config.hide_whitespace = !state.config.hide_whitespace;
    state.config.save();
    state.refresh_explorer_for_selected();
}

fn show_diff_scope_select(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    picked: &mut Option<DiffScope>,
) {
    let scope = state.explorer.diff_scope;
    let status = state
        .selected_directory()
        .and_then(|dir| state.checkout_statuses.get(dir));
    let has_base = status.is_some_and(|s| s.comparison_base_ref.is_some());
    let base_label = status.and_then(|s| s.base_ref_label());
    let branch_label = status
        .and_then(|s| s.current_branch.as_deref())
        .or_else(|| {
            state
                .selected_workspace_id
                .as_deref()
                .and_then(|id| state.workspaces.get(id))
                .and_then(|ws| ws.branch.as_deref())
        })
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let all_detail = base_label
        .map(|base| format!("vs {base}"))
        .unwrap_or_default();
    let committed_detail = match (branch_label, base_label) {
        (Some(branch), Some(base)) if branch != base => format!("{branch} -> {base}"),
        (_, Some(base)) => format!("vs {base}"),
        _ => String::new(),
    };

    let style = SelectStyle {
        tooltip: "Choose which git changes to show",
        max_text_width: 120.0,
        menu_width: 240.0,
        ..Default::default()
    };
    select(ui, p, "changes_diff_scope", scope.label(), style, |ui| {
        if menu_row(
            ui,
            p,
            MenuRow {
                label: DiffScope::All.label(),
                detail: &all_detail,
                selected: scope == DiffScope::All,
                ..Default::default()
            },
        )
        .clicked()
        {
            *picked = Some(DiffScope::All);
        }
        if menu_row(
            ui,
            p,
            MenuRow {
                label: DiffScope::Uncommitted.label(),
                detail: "Working tree",
                selected: scope == DiffScope::Uncommitted,
                ..Default::default()
            },
        )
        .clicked()
        {
            *picked = Some(DiffScope::Uncommitted);
        }
        if has_base || scope == DiffScope::Committed {
            if menu_row(
                ui,
                p,
                MenuRow {
                    label: DiffScope::Committed.label(),
                    detail: &committed_detail,
                    selected: scope == DiffScope::Committed,
                    ..Default::default()
                },
            )
            .clicked()
            {
                *picked = Some(DiffScope::Committed);
            }
        }
    });
}

/// Renders the Changes top scope bar (Workspace / Turn edits + git diff scope selector) and,
/// when Turn edits is active, renders that view and returns `true`.
fn show_changes_header_or_turn_edits(ui: &mut Ui, state: &mut AppState) -> bool {
    use super::timeline::{DetailStyle, paint_diff_stats, relative_path, show_diff};
    use crate::state::TimelineRowKind;

    let p = state.palette;
    let has_workspace = state.selected_directory().is_some();
    let agent = state
        .selected_agent_id
        .as_deref()
        .filter(|_| state.viewing_provider_subagent.is_none())
        .filter(|id| state.timelines.get(*id).is_some_and(|h| !h.rows.is_empty()))
        .map(ToOwned::to_owned);

    if agent.is_none() && !has_workspace {
        return false;
    }

    let key = agent
        .as_deref()
        .map(|id| ui.make_persistent_id(("review_turn", &state.daemon_url, id)));
    let mut selected = key.and_then(|k| ui.data(|d| d.get_temp::<u64>(k)));
    let mut picked_scope: Option<DiffScope> = None;

    let is_user = |row: &crate::state::TimelineRow| matches!(row.kind, TimelineRowKind::User { .. });
    sub_bar(ui, &p, sub_bar_height(), |ui| {
        if let Some(ref agent_id) = agent
            && let Some(history) = state.timelines.get(agent_id)
        {
            let rows = &history.rows;
            let scopes = [(false, "Workspace"), (true, "Turn edits")];
            if let Some(turn) = segmented_control(ui, &p, &scopes, selected.is_some()) {
                selected = if turn { rows.iter().rfind(|r| is_user(r)).map(|r| r.id) } else { None };
            }
            if let Some(id) = selected {
                let Some(at) = rows.iter().rposition(|r| r.id == id) else {
                    selected = None;
                    return;
                };
                if IconButton::new(Icon::ChevronLeft, "Previous turn").show(ui, &p).clicked()
                    && let Some(row) = rows[..at].iter().rfind(|r| is_user(r))
                {
                    selected = Some(row.id);
                }
                if IconButton::new(Icon::ChevronRight, "Next turn").show(ui, &p).clicked()
                    && let Some(row) = rows[at + 1..].iter().find(|r| is_user(r))
                {
                    selected = Some(row.id);
                }
            } else if has_workspace {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    show_diff_scope_select(ui, state, &p, &mut picked_scope);
                });
            }
        } else if has_workspace {
            show_diff_scope_select(ui, state, &p, &mut picked_scope);
        }
    });

    if let Some(scope) = picked_scope {
        state.set_diff_scope(scope);
    }

    let (Some(agent_id), Some(key)) = (agent, key) else {
        return false;
    };
    let Some(id) = selected else {
        ui.data_mut(|d| d.remove::<u64>(key));
        return false;
    };
    ui.data_mut(|d| d.insert_temp(key, id));
    let Some(history) = state.timelines.get(&agent_id) else {
        return false;
    };
    let rows = &history.rows;
    let Some(at) = rows.iter().rposition(|r| r.id == id) else { return false };
    let style = DetailStyle {
        p: &p,
        cwd: state.selected_directory(),
        font_size: state.config.content_font_size,
        code_font_size: state.config.code_font_size,
        wrap: true,
    };
    egui::ScrollArea::vertical().id_salt((key, id)).show(ui, |ui| {
        egui::Frame::new().inner_margin(10).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if let TimelineRowKind::User { text, .. } = &rows[at].kind {
                ui.label(egui::RichText::new(text).strong().color(p.foreground));
            }
            ui.label(muted(&p, "Recorded tool edits only. Shell changes may be missing."));
            let mut found = false;
            for row in rows[at + 1..].iter().take_while(|r| !is_user(r)) {
                if let TimelineRowKind::ToolCall { detail: Some(detail), status, error: None, .. } = &row.kind
                    && status != "failed"
                    && (detail.unified_diff.as_ref().is_some_and(|d| !d.is_empty())
                        || detail.old_string.is_some()
                        || detail.new_string.is_some())
                {
                    found = true;
                    hairline(ui, &p);
                    let path = detail.file_path.as_deref().or(detail.path.as_deref()).unwrap_or("Patch");
                    let path = relative_path(path, style.cwd);
                    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                    let size = Vec2::new(ui.available_width(), ui_row(20.0));
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let (left, cy) = (rect.left() + 24.0, rect.center().y);
                    paint_file_icon(ui, FileIcon::for_name(name), Pos2::new(rect.left() + 8.0, cy), 16.0);
                    let room = rect.width() - 24.0 - paint_diff_stats(ui, &p, rect.right(), cy, detail.diff_stats());
                    lacks_for_file(ui.painter(), name, dir, room);
                    let font = ui_font(Weight::Medium, 13.0);
                    let used = 8.0 + paint_truncated_text(ui.painter(), left, cy, room, name, font, p.foreground);
                    let font = ui_font(Weight::Regular, 12.0);
                    let room = (room - used).max(0.0);
                    paint_path(ui.painter(), left + used, cy, room, dir, font, p.foreground_extra_muted);
                    tooltip(response, &p, path, None);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        show_diff(ui, detail, style);
                    });
                }
            }
            if !found {
                ui.label(muted(&p, "No recorded edits in this turn."));
            }
        });
    });
    true
}

fn show_changes_tab(ui: &mut Ui, state: &mut AppState) {
    if show_changes_header_or_turn_edits(ui, state) { return; }
    let p = state.palette;
    if state.explorer.diff_files.is_empty() {
        if state.selected_directory().is_none() {
            let hint = "Open a workspace to see its changes.";
            empty_state(ui, &p, Icon::FileDiff, "No workspace open", hint, None);
            return;
        }
        if let ConnectionState::Disconnected(reason) = &state.connection {
            empty_state(ui, &p, Icon::Plug, "Not connected", reason, None);
            return;
        }
        if !state.explorer.diff_loaded {
            show_loading(ui, &p, "Loading changes");
            return;
        }
        if let Some(error) = &state.explorer.diff_error {
            show_error(ui, &p, error);
            return;
        }
        let hidden = state.config.hide_whitespace;
        if hidden {
            let show = TextButton::new(ButtonKind::Secondary, "Show whitespace");
            if empty_state(
                ui,
                &p,
                Icon::FileDiff,
                "No changes",
                "Changes of whitespace are hidden.",
                Some(show),
            ) {
                toggle_whitespace(state);
            }
            return;
        }
        let status = state
            .selected_directory()
            .and_then(|dir| state.checkout_statuses.get(dir));
        let workspace_has_changes = state
            .selected_workspace_id
            .as_deref()
            .and_then(|id| state.workspaces.get(id)?.diff_stat)
            .is_some_and(|d| d.additions > 0 || d.deletions > 0);
        let scope = state.explorer.diff_scope;
        if scope == DiffScope::Uncommitted
            && (status.and_then(|s| s.ahead).unwrap_or(0) > 0 || workspace_has_changes)
        {
            let hint = match status.and_then(|s| s.base_ref_label()) {
                Some(base) => format!("Committed changes exist against {base}."),
                None => "Committed branch changes exist.".to_owned(),
            };
            let action = TextButton::new(ButtonKind::Secondary, "Show all changes");
            if empty_state(ui, &p, Icon::FileDiff, "No uncommitted changes", &hint, Some(action)) {
                state.set_diff_scope(DiffScope::All);
            }
            return;
        }
        if scope == DiffScope::Committed && status.and_then(|s| s.is_dirty) == Some(true) {
            let action = TextButton::new(ButtonKind::Secondary, "Show uncommitted");
            if empty_state(
                ui,
                &p,
                Icon::FileDiff,
                "No committed changes",
                "Uncommitted edits exist in the working tree.",
                Some(action),
            ) {
                state.set_diff_scope(DiffScope::Uncommitted);
            }
            return;
        }
        let (title, hint) = match scope {
            DiffScope::All => ("No changes", "Changes in this workspace show up here."),
            DiffScope::Uncommitted => ("No uncommitted changes", "Uncommitted edits show up here."),
            DiffScope::Committed => ("No committed changes", "Commits ahead of the base branch show up here."),
        };
        empty_state(ui, &p, Icon::FileDiff, title, hint, None);
        return;
    }

    let branch = state
        .selected_workspace_id
        .as_deref()
        .and_then(|id| state.workspaces.get(id))
        .and_then(|ws| ws.branch.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let cwd = state.explorer.current_cwd.clone();
    let code_font_size = state.config.code_font_size;
    let diff_version = state.explorer.diff_version;
    let mut tree_action: Option<ChangeTreeAction> = None;
    let hide_whitespace = state.config.hide_whitespace;
    let mut whitespace_toggled = false;
    let mut review = ReviewLine::default();
    let mut local_load: Option<(String, Option<String>, bool)> = None;

    with_explorer_state(view_id(), |view| {
        let files = &state.explorer.diff_files;
        if view.changes_layout == ChangesLayout::Tree {
            if ui.memory(|m| m.focused().is_none())
                && ui.rect_contains_pointer(ui.max_rect())
                && ui.input(|i| {
                    !i.modifiers.any()
                        && i.events
                            .iter()
                            .any(|e| matches!(e, egui::Event::Text(t) if t == "/"))
                })
            {
                view.changes_filter_open = true;
                view.focus_changes_filter = true;
            }
            view.tree_cache.ensure_fresh_filtered(
                files,
                diff_version,
                &view.collapsed_folders,
                view.collapsed_folders_version,
                &view.changes_filter,
                view.changes_status_filter,
                &view.reviewed_files,
                view.reviewed_version,
            );
            let added = view.tree_cache.total_additions();
            let removed = view.tree_cache.total_deletions();
            let has_folders = !view.tree_cache.folder_paths().is_empty();
            let all_folders_folded = view.tree_cache.all_folders_collapsed(&view.collapsed_folders);
            let filter_active = !view.changes_filter.trim().is_empty()
                || view.changes_status_filter != DiffStatusFilter::All;
            let mut tree_mutated = false;

            sub_bar(ui, &p, sub_bar_height(), |ui| {
                if let Some(ref b) = branch {
                    paint_branch_pill(ui, &p, b, files.len(), added, removed);
                } else {
                    paint_diff_summary_labels(ui, &p, files.len(), added, removed);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if has_folders {
                        let (icon, label) = if all_folders_folded {
                            (Icon::ListChevronsUpDown, "Expand all folders")
                        } else {
                            (Icon::ListChevronsDownUp, "Collapse all folders")
                        };
                        if IconButton::new(icon, label).show(ui, &p).clicked() {
                            if all_folders_folded {
                                view.collapsed_folders.clear();
                            } else {
                                view.collapsed_folders
                                    .extend(view.tree_cache.folder_paths().iter().cloned());
                            }
                            view.collapsed_folders_version =
                                view.collapsed_folders_version.wrapping_add(1);
                            tree_mutated = true;
                        }
                    }
                    if IconButton::new(Icon::ListFilter, "Filter changes")
                        .shortcut("/")
                        .active(view.changes_filter_open || filter_active)
                        .show(ui, &p)
                        .clicked()
                    {
                        view.changes_filter_open = !view.changes_filter_open;
                        if view.changes_filter_open {
                            view.focus_changes_filter = true;
                        } else if view.changes_filter.trim().is_empty()
                            && view.changes_status_filter != DiffStatusFilter::All
                        {
                            view.changes_status_filter = DiffStatusFilter::All;
                            tree_mutated = true;
                        }
                    }
                    whitespace_toggled = whitespace_button(ui, &p, hide_whitespace);
                    let layouts = [
                        (ChangesLayout::Tree, "Tree"),
                        (ChangesLayout::Diff, "Diff"),
                    ];
                    if let Some(layout) = segmented_control(ui, &p, &layouts, view.changes_layout) {
                        view.changes_layout = layout;
                    }
                    if branch.is_some() && ui.available_width() >= 90.0 {
                        ui.add_space(4.0);
                        paint_compact_stat_pair(ui, &p, added, removed);
                    }
                });
            });

            if view.changes_filter_open || filter_active {
                if show_changes_filter_strip(
                    ui,
                    &p,
                    view,
                    view.tree_cache.matched_files(),
                    files.len(),
                ) {
                    tree_mutated = true;
                }
            }

            show_change_balance(ui, &p, state.explorer.diff_loaded, added, removed);
            let reviewed_count = view.reviewed_files.len();
            if reviewed_count > 0 && show_review_progress(ui, &p, reviewed_count, files.len()) {
                view.reviewed_files.clear();
                view.reviewed_version = view.reviewed_version.wrapping_add(1);
                if view.changes_status_filter == DiffStatusFilter::Unreviewed {
                    view.changes_status_filter = DiffStatusFilter::All;
                }
                tree_mutated = true;
            }
            if tree_mutated {
                view.tree_cache.ensure_fresh_filtered(
                    files,
                    diff_version,
                    &view.collapsed_folders,
                    view.collapsed_folders_version,
                    &view.changes_filter,
                    view.changes_status_filter,
                    &view.reviewed_files,
                    view.reviewed_version,
                );
            }
            let now_filtering = !view.changes_filter.trim().is_empty()
                || view.changes_status_filter != DiffStatusFilter::All;
            if view.tree_cache.rows().is_empty() && now_filtering {
                let clear = TextButton::new(ButtonKind::Secondary, "Clear filter");
                if empty_state(
                    ui,
                    &p,
                    Icon::Search,
                    "No matching changes",
                    "Adjust the path query or status filter.",
                    Some(clear),
                ) {
                    view.changes_filter.clear();
                    view.changes_status_filter = DiffStatusFilter::All;
                    ui.ctx().request_repaint();
                }
                return;
            }
            tree_action =
                show_changes_tree_rows(ui, &p, view.tree_cache.rows(), &view.reviewed_files);
            if let Some(action) = &tree_action {
                match action {
                    ChangeTreeAction::ToggleFolder(dir) => {
                        if !view.collapsed_folders.remove(dir) {
                            view.collapsed_folders.insert(dir.clone());
                        }
                        view.collapsed_folders_version =
                            view.collapsed_folders_version.wrapping_add(1);
                        ui.ctx().request_repaint();
                    }
                    ChangeTreeAction::CollapseSubtree(dir) => {
                        let to_collapse: Vec<String> = view
                            .tree_cache
                            .subtree_folders(dir)
                            .map(ToOwned::to_owned)
                            .collect();
                        view.collapsed_folders.extend(to_collapse);
                        view.collapsed_folders_version =
                            view.collapsed_folders_version.wrapping_add(1);
                        ui.ctx().request_repaint();
                    }
                    ChangeTreeAction::SelectFile(path) => {
                        view.selected_diff_file = Some(path.clone());
                        view.pending_diff_scroll_y = None;
                        ui.ctx().request_repaint();
                    }
                    ChangeTreeAction::ToggleReviewed(path) => {
                        view.toggle_reviewed(path);
                        ui.ctx().request_repaint();
                    }
                    ChangeTreeAction::OpenFile(_)
                    | ChangeTreeAction::CopyRelative(_)
                    | ChangeTreeAction::CopyFull(_) => {}
                }
            }
            return;
        }

        view.diff_cache.ensure_fresh_versioned(
            files,
            diff_version,
            view.diff_mode,
            &view.collapsed,
        );
        let added = view.diff_cache.total_additions();
        let removed = view.diff_cache.total_deletions();
        let mut diff_mutated = false;
        sub_bar(ui, &p, sub_bar_height(), |ui| {
            paint_diff_summary_labels(ui, &p, files.len(), added, removed);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all_folded = view.collapsed.all_collapsed(files.len());
                let (icon, label) = if all_folded {
                    (Icon::ListChevronsUpDown, "Expand all files")
                } else {
                    (Icon::ListChevronsDownUp, "Collapse all files")
                };
                if IconButton::new(icon, label).show(ui, &p).clicked() {
                    if all_folded {
                        view.collapsed.expand_all();
                    } else {
                        view.collapsed.collapse_all(files.len());
                    }
                    diff_mutated = true;
                }
                whitespace_toggled = whitespace_button(ui, &p, hide_whitespace);
                let modes = [
                    (DiffViewMode::Unified, "Unified"),
                    (DiffViewMode::Split, "Split"),
                ];
                if let Some(mode) = segmented_control(ui, &p, &modes, view.diff_mode) {
                    view.diff_mode = mode;
                    diff_mutated = true;
                }
                let layouts = [
                    (ChangesLayout::Tree, "Tree"),
                    (ChangesLayout::Diff, "Diff"),
                ];
                if let Some(layout) = segmented_control(ui, &p, &layouts, view.changes_layout) {
                    view.changes_layout = layout;
                }
            });
        });
        show_change_balance(ui, &p, state.explorer.diff_loaded, added, removed);
        let reviewed_count = view.reviewed_files.len();
        if reviewed_count > 0 && show_review_progress(ui, &p, reviewed_count, files.len()) {
            view.reviewed_files.clear();
            view.reviewed_version = view.reviewed_version.wrapping_add(1);
            ui.ctx().request_repaint();
        }
        if diff_mutated {
            view.diff_cache.ensure_fresh_versioned(
                files,
                diff_version,
                view.diff_mode,
                &view.collapsed,
            );
        }
        let outcome = show_diff_rows(
            ui,
            &p,
            &mut view.diff_cache,
            files,
            &view.reviewed_files,
            &mut view.pending_diff_scroll_y,
            &mut review,
            view.diff_mode,
            code_font_size,
            match view.diff_mode {
                DiffViewMode::Unified => "changes/unified",
                DiffViewMode::Split => "changes/split",
            },
        );
        if let Some(file_idx) = outcome.visible_loading
            && let Some(file) = files.get(file_idx)
        {
            local_load = Some((file.path.clone(), file.old_path.clone(), file.is_new));
        }
        if let Some(file_idx) = outcome.reviewed_file
            && let Some(file) = files.get(file_idx)
        {
            let now_reviewed = view.toggle_reviewed(&file.path);
            if now_reviewed && !view.collapsed.is_collapsed(file_idx) {
                view.collapsed.toggle(file_idx);
            } else if !now_reviewed && view.collapsed.is_collapsed(file_idx) {
                view.collapsed.toggle(file_idx);
            }
            ui.ctx().request_repaint();
        } else if let Some(file) = outcome.toggled_file {
            view.collapsed.toggle(file);
            ui.ctx().request_repaint();
        }
    });

    if let Some((path, old_path, is_new)) = local_load {
        state.request_local_file_diff(ui.ctx(), &path, old_path.as_deref(), is_new);
    }

    if let Some(reference) = review.0 {
        add_to_draft(state, &reference);
    }
    if whitespace_toggled {
        toggle_whitespace(state);
    }
    match tree_action {
        Some(ChangeTreeAction::OpenFile(path)) => open_changed_file(state, path),
        Some(ChangeTreeAction::CopyRelative(path)) => {
            write_clipboard_text(ui.ctx(), &path);
            state.show_toast("Copied relative path");
        }
        Some(ChangeTreeAction::CopyFull(path)) => {
            let full = std::path::Path::new(&cwd).join(&path);
            write_clipboard_text(ui.ctx(), &full.to_string_lossy());
            state.show_toast("Copied path");
        }
        _ => {}
    }
}

/// Adds a diff line to the message draft. Returns whether there is a conversation to take it.
fn add_to_draft(state: &mut AppState, reference: &str) -> bool {
    if state.selected_agent_id.is_none()
        || state.active_view != crate::state::ActiveView::Conversation
        || state.viewing_provider_subagent.is_some()
        || state.broadcast.active
    {
        state.show_toast("Open a single conversation to add review comments");
        return false;
    }
    if !state.composer_text.is_empty() {
        state.composer_text.push_str("\n\n");
    }
    state.composer_text.push_str(reference);
    state.cursor_to_end = true;
    state.focus_composer = true;
    state.history_cursor = None;
    true
}

/// Shows a changed file in the Files tab.
fn open_changed_file(state: &mut AppState, path: String) {
    state.explorer.active_tab = ExplorerTab::Files;
    if is_raster_image_path(&path) {
        state.explorer.preview_path = Some(path);
        state.explorer.preview_content.clear();
    } else {
        let cwd = state.explorer.current_cwd.clone();
        state.send_cmd(UiCommand::ReadFile { cwd, path });
    }
}

/// The index of the changed file whose diff is open in the popup.
fn open_diff(state: &AppState) -> Option<usize> {
    let explorer = &state.explorer;
    if !state.show_right_explorer || state.focus_mode || explorer.active_tab != ExplorerTab::Changes {
        return None;
    }
    let files = &explorer.diff_files;
    with_explorer_state(view_id(), |view| {
        let path = view.selected_diff_file.as_ref()?;
        let indexed = explorer.diff_index.get(path).copied();
        indexed
            .filter(|&idx| files.get(idx).is_some_and(|f| &f.path == path))
            .or_else(|| files.iter().position(|f| &f.path == path))
    })
}

pub fn is_diff_open(state: &AppState) -> bool {
    open_diff(state).is_some()
}

/// Shows the diff of the file selected in the Changes tab over the whole window, since the panel is
/// too narrow for code.
pub fn show_diff_popup(ctx: &egui::Context, state: &mut AppState) {
    const MAX_WIDTH: f32 = 1400.0;
    /// Keeps the last row clear of the rounded corners.
    const BOTTOM: f32 = 12.0;
    let Some(file_idx) = open_diff(state) else {
        return;
    };
    // Keys would still go to a text field behind the popup.
    if ctx.text_edit_focused() {
        ctx.memory_mut(|m| m.stop_text_input());
    }

    let p = state.palette;
    let screen = ctx.viewport_rect();
    let panel = Id::unique("paseo_diff_popup");
    let can_scroll_id = panel.with("can_scroll");
    let mut close = dialog_backdrop(ctx, &p, panel);
    let mut open_file = false;
    let mut navigate_idx: Option<usize> = None;
    let mut review = ReviewLine::default();
    let diff_version = state.explorer.diff_version;
    let code_font_size = state.config.code_font_size;
    let files = &state.explorer.diff_files;
    let file = &files[file_idx];
    let path = file.path.clone();
    let local_load = file.is_loading().then(|| (file.old_path.clone(), file.is_new));

    with_explorer_state(view_id(), |view| {
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                close = true;
            } else if i.consume_key(egui::Modifiers::NONE, Key::OpenBracket)
                || i.consume_key(egui::Modifiers::ALT, Key::ArrowUp)
            {
                navigate_idx = file_idx.checked_sub(1);
            } else if i.consume_key(egui::Modifiers::NONE, Key::CloseBracket)
                || i.consume_key(egui::Modifiers::ALT, Key::ArrowDown)
            {
                navigate_idx = (file_idx + 1 < files.len()).then_some(file_idx + 1);
            } else if i.consume_key(egui::Modifiers::NONE, Key::V) {
                view.toggle_reviewed(&path);
            } else if i.consume_key(egui::Modifiers::NONE, Key::U) {
                view.diff_mode = DiffViewMode::Unified;
            } else if i.consume_key(egui::Modifiers::NONE, Key::S) {
                view.diff_mode = DiffViewMode::Split;
            } else if FileStatusBadge::from_file(file) != FileStatusBadge::Deleted
                && i.consume_key(egui::Modifiers::NONE, Key::O)
            {
                open_file = true;
            }
        });
        if let Some(key) = ScrollKey::take(ctx) {
            key.set(ctx);
        }

        let margin = (screen.size().min_elem() * 0.05).clamp(12.0, 48.0);
        let size = Vec2::new((screen.width() - 2.0 * margin).min(MAX_WIDTH), screen.height() - 2.0 * margin);
        egui::Area::new(panel)
            .order(egui::Order::Foreground)
            .fixed_pos((screen.center() - size * 0.5).floor())
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.surface1)
                    .stroke(Stroke::new(1.0, p.surface1.blend(p.border_accent)))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(ui.visuals().window_shadow)
                    .inner_margin(egui::Margin { bottom: BOTTOM as i8, ..egui::Margin::ZERO })
                    .show(ui, |ui| {
                        // The frame adds its border of one point on each side.
                        ui.set_width((size.x - 2.0).floor());
                        ui.set_height((size.y - 2.0 - BOTTOM).floor());
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let can_scroll = ui.data(|d| d.get_temp(can_scroll_id)).unwrap_or(true);
                        scroll_with_key(ui, ui.available_height() - sub_bar_height(), can_scroll);
                        show_single_file_diff(
                            ui,
                            &p,
                            files,
                            file_idx,
                            diff_version,
                            view,
                            code_font_size,
                            &mut close,
                            &mut open_file,
                            &mut navigate_idx,
                            &mut review,
                        );
                        // The tree behind the popup writes the same value in each frame.
                        ui.data_mut(|d| {
                            let shown = d.get_temp::<bool>(Id::unique(CAN_SCROLL)).unwrap_or(true);
                            d.insert_temp(can_scroll_id, shown);
                        });
                    });
            });

        if let Some(target) = navigate_idx.and_then(|idx| files.get(idx)) {
            view.selected_diff_file = Some(target.path.clone());
            view.pending_diff_scroll_y = None;
            ctx.request_repaint();
        }
    });

    if let Some((old_path, is_new)) = local_load {
        state.request_local_file_diff(ctx, &path, old_path.as_deref(), is_new);
    }
    // The message box is behind the popup.
    close |= review.0.is_some_and(|reference| add_to_draft(state, &reference));
    if close || open_file {
        with_explorer_state(view_id(), |view| {
            view.selected_diff_file = None;
            view.pending_diff_scroll_y = None;
        });
        ctx.request_repaint();
    }
    if open_file {
        open_changed_file(state, path);
    }
}

fn paint_branch_pill(
    ui: &mut Ui,
    p: &Palette,
    branch: &str,
    file_count: usize,
    added: u32,
    removed: u32,
) {
    let font = ui_font(Weight::Medium, 12.0);
    let max_text = (ui.available_width() - 150.0).clamp(48.0, 180.0);
    let galley = crate::ui::widgets::truncated_galley(
        ui.painter(),
        branch,
        font,
        p.foreground,
        max_text,
    );
    let size = Vec2::new((galley.size().x + 30.0).ceil(), ui_row(24.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), neutral_fill(p));
    let cy = rect.center().y;
    paint_icon(
        ui,
        Icon::GitBranch,
        Pos2::new(rect.left() + 12.0, cy),
        12.0,
        p.foreground_muted,
    );
    let text_pos = Pos2::new(rect.left() + 22.0, row_galley_top(ui.painter(), cy, &galley));
    ui.painter().galley(text_pos, galley, p.foreground);
    let noun = if file_count == 1 { "file" } else { "files" };
    let tip = format!(
        "Branch {branch} · {file_count} {noun} · +{} −{}",
        format_diff_count(added),
        format_diff_count(removed)
    );
    tooltip(resp, p, &tip, None);
}

fn show_change_balance(ui: &mut Ui, p: &Palette, complete: bool, added: u32, removed: u32) {
    if !complete {
        ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            paint_spinner(
                ui.painter(),
                rect.center(),
                5.0,
                p.foreground_muted,
                ui.input(|i| i.time),
            );
            ui.label(muted(p, "Loading diff lines"));
        });
        return;
    }

    let total = f64::from(added) + f64::from(removed);
    let width = ui.available_width() - 2.0 * MARGIN;
    if total == 0.0 || width < 8.0 {
        return;
    }

    let (slot, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
    let track = Rect::from_center_size(slot.center(), Vec2::new(width, 4.0));
    let gap = if added > 0 && removed > 0 { 2.0 } else { 0.0 };
    let available = width - gap;
    let add_width = if gap > 0.0 {
        (available * (f64::from(added) / total) as f32).clamp(2.0, available - 2.0)
    } else if added > 0 {
        available
    } else {
        0.0
    };
    for (left, width, color) in [
        (track.left(), add_width, p.diff_add_text),
        (track.left() + add_width + gap, available - add_width, p.diff_del_text),
    ] {
        if width > 0.0 {
            let segment = Rect::from_min_size(
                Pos2::new(left, track.top()),
                Vec2::new(width, track.height()),
            );
            ui.painter().rect_filled(segment, 2.0, color);
        }
    }
    tooltip(response, p, &format!("+{added} added · −{removed} removed"), None);
}

fn paint_diff_summary_labels(
    ui: &mut Ui,
    p: &Palette,
    file_count: usize,
    added: u32,
    removed: u32,
) {
    let noun = if file_count == 1 { "file" } else { "files" };
    let label = |ui: &mut Ui, text: &str, size: f32, color: Color32| {
        let font = ui_font(Weight::Medium, size);
        let galley = cached_no_wrap_galley(ui.painter(), text, font, color);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        let top = row_galley_top(ui.painter(), ui.max_rect().center().y, &galley);
        label_at(ui, Pos2::new(rect.left(), top), galley);
    };
    ui.add_space(4.0);
    // The tab says it too, so it makes way for the controls in a narrow panel.
    if ui.available_width() >= 360.0 {
        label(ui, &format!("{file_count} {noun}"), 13.0, p.foreground);
        ui.add_space(4.0);
    }
    for (text, count, color) in [
        (format!("+{}", format_diff_count(added)), added, p.diff_add_text),
        (format!("−{}", format_diff_count(removed)), removed, p.diff_del_text),
    ] {
        if count > 0 {
            label(ui, &text, 12.0, color);
        }
    }
}

fn paint_compact_stat_pair(ui: &mut Ui, p: &Palette, added: u32, removed: u32) {
    // Caller is in right-to-left layout, so paint deletions first then additions.
    let font = ui_font(Weight::Medium, 11.5);
    for (sign, count, color) in [('−', removed, p.diff_del_text), ('+', added, p.diff_add_text)] {
        if count == 0 {
            continue;
        }
        let text = format!("{sign}{}", format_diff_count(count));
        let galley = cached_no_wrap_galley(ui.painter(), &text, font.clone(), color);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        let top = row_galley_top(ui.painter(), ui.max_rect().center().y, &galley);
        label_at(ui, Pos2::new(rect.left(), top), galley);
    }
}

fn show_changes_filter_strip(
    ui: &mut Ui,
    p: &Palette,
    view: &mut crate::diff_cache::ExplorerViewState,
    matched: usize,
    total: usize,
) -> bool {
    let mut changed = false;
    let width = (ui.available_width() - 2.0 * MARGIN).max(40.0);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        let resp = search_field(
            ui,
            p,
            "changes_tree_filter",
            &mut view.changes_filter,
            "Filter changed files",
            width,
        );
        if view.focus_changes_filter {
            resp.request_focus();
            view.focus_changes_filter = false;
        }
        if resp.changed() {
            changed = true;
        }
        if resp.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if !view.changes_filter.is_empty() {
                view.changes_filter.clear();
                changed = true;
            } else {
                view.changes_filter_open = false;
                resp.surrender_focus();
            }
        }
    });

    ui.add_space(5.0);
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        ui.spacing_mut().item_spacing.x = 4.0;
        let show_unreviewed =
            !view.reviewed_files.is_empty() || view.changes_status_filter == DiffStatusFilter::Unreviewed;
        let font = ui_font(Weight::Medium, 11.0);
        for filter in DiffStatusFilter::ALL {
            if filter == DiffStatusFilter::Unreviewed && !show_unreviewed {
                continue;
            }
            let active = view.changes_status_filter == filter;
            let accent = match filter {
                DiffStatusFilter::All => p.foreground,
                DiffStatusFilter::Modified => p.status_warning,
                DiffStatusFilter::Added => p.diff_add_text,
                DiffStatusFilter::Deleted => p.diff_del_text,
                DiffStatusFilter::Unreviewed => p.accent_bright,
            };
            let text_color = if active {
                accent
            } else {
                p.foreground_muted
            };
            let galley = cached_no_wrap_galley(ui.painter(), filter.label(), font.clone(), text_color);
            let chip_size = Vec2::new((galley.size().x + 12.0).ceil(), 20.0);
            let (rect, resp) = ui.allocate_exact_size(chip_size, Sense::click());
            let fill = if active {
                accent.gamma_multiply(if p.dark { 0.18 } else { 0.13 })
            } else if resp.hovered() {
                neutral_fill(p)
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
            if active {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(5),
                    Stroke::new(1.0, accent.gamma_multiply(0.35)),
                    egui::StrokeKind::Inside,
                );
            }
            let text_pos = Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                row_galley_top(ui.painter(), rect.center().y, &galley),
            );
            ui.painter().galley(text_pos, galley, text_color);
            let tip = match filter {
                DiffStatusFilter::All => "Show all changed files",
                DiffStatusFilter::Modified => "Modified or renamed files",
                DiffStatusFilter::Added => "Added or untracked files",
                DiffStatusFilter::Deleted => "Deleted files",
                DiffStatusFilter::Unreviewed => "Files not yet marked reviewed",
            };
            tooltip(resp.clone(), p, tip, None);
            if resp.clicked() {
                view.changes_status_filter = if active && filter != DiffStatusFilter::All {
                    DiffStatusFilter::All
                } else {
                    filter
                };
                changed = true;
            }
        }

        let filtering = !view.changes_filter.trim().is_empty()
            || view.changes_status_filter != DiffStatusFilter::All;
        if filtering && ui.available_width() >= 48.0 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(MARGIN);
                let label = format!("{matched}/{total}");
                let galley = cached_no_wrap_galley(
                    ui.painter(),
                    &label,
                    ui_font(Weight::Regular, 11.0),
                    p.foreground_extra_muted,
                );
                let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                let top = row_galley_top(ui.painter(), rect.center().y, &galley);
                label_at(ui, Pos2::new(rect.left(), top), galley);
            });
        }
    });
    ui.add_space(4.0);
    hairline(ui, p);
    changed
}

/// Compact review progress row. Returns true when the user clicks Reset to clear reviewed marks.
fn show_review_progress(ui: &mut Ui, p: &Palette, reviewed: usize, total: usize) -> bool {
    if total == 0 {
        return false;
    }
    let mut clear = false;
    let width = ui.available_width();
    let (slot, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
    let cy = slot.center().y;
    let left = slot.left() + MARGIN;
    paint_icon(ui, Icon::CircleCheck, Pos2::new(left + 6.0, cy), 12.0, p.diff_add_text);
    let label = format!("{reviewed}/{total} reviewed");
    let font = ui_font(Weight::Medium, 11.0);
    let text_w = paint_cached_text(
        ui.painter(),
        Pos2::new(left + 16.0, cy),
        Align2::LEFT_CENTER,
        label,
        font.clone(),
        p.foreground_muted,
    )
    .width();

    let clear_galley = cached_no_wrap_galley(
        ui.painter(),
        "Reset",
        ui_font(Weight::Regular, 11.0),
        p.foreground_extra_muted,
    );
    let clear_rect = Rect::from_min_size(
        Pos2::new(slot.right() - MARGIN - clear_galley.size().x - 6.0, slot.top() + 1.0),
        Vec2::new(clear_galley.size().x + 6.0, slot.height() - 2.0),
    );
    let clear_resp = ui.interact(clear_rect, ui.scope_id().with("reset_reviewed"), Sense::click());
    let clear_color = if clear_resp.hovered() {
        p.foreground
    } else {
        p.foreground_extra_muted
    };
    paint_cached_text(
        ui.painter(),
        clear_rect.center(),
        Align2::CENTER_CENTER,
        "Reset",
        ui_font(Weight::Regular, 11.0),
        clear_color,
    );
    if clear_resp.clicked() {
        clear = true;
    }
    tooltip(clear_resp, p, "Clear all reviewed checkmarks", None);

    let bar_left = left + 16.0 + text_w + 8.0;
    let bar_right = clear_rect.left() - 8.0;
    if bar_right - bar_left >= 24.0 {
        let bar = Rect::from_center_size(
            Pos2::new((bar_left + bar_right) * 0.5, cy),
            Vec2::new(bar_right - bar_left, 4.0),
        );
        let frac = (reviewed as f32 / total as f32).clamp(0.0, 1.0);
        paint_meter(ui, p, bar, frac, p.diff_add_text);
    }
    clear
}

/// Paints a 5-block GitHub-style proportional diffstat bar, right-aligned at `right`,
/// and returns the left x-edge (with trailing gap).
fn paint_diffstat_bar(
    painter: &Painter,
    p: &Palette,
    right: f32,
    cy: f32,
    additions: u32,
    deletions: u32,
) -> f32 {
    const BLOCK_W: f32 = 3.5;
    const BLOCK_H: f32 = 8.0;
    const GAP: f32 = 1.5;
    const TOTAL_W: f32 = 5.0 * BLOCK_W + 4.0 * GAP;

    let (add_n, del_n, _) = diffstat_blocks(additions, deletions);
    let start_x = right - TOTAL_W;
    let top = (cy - BLOCK_H * 0.5).round_to_pixels(painter.pixels_per_point());
    let neutral = p.foreground.gamma_multiply(0.14);
    for idx in 0..5u8 {
        let color = if idx < add_n {
            p.diff_add_text
        } else if idx < add_n + del_n {
            p.diff_del_text
        } else {
            neutral
        };
        let x = start_x + f32::from(idx) * (BLOCK_W + GAP);
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(BLOCK_W, BLOCK_H));
        painter.rect_filled(rect, CornerRadius::same(1), color);
    }
    start_x - 8.0
}

fn show_changes_tree_rows(
    ui: &mut Ui,
    p: &Palette,
    rows: &[DiffTreeRow],
    reviewed: &std::collections::BTreeSet<String>,
) -> Option<ChangeTreeAction> {
    let mut action = None;
    let row_h = ui_row(FILE_ROW_HEIGHT);
    ui.add_space(2.0);
    let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    tab_scroll(ui, "changes/tree", area, |ui, area| {
        area.show_rows(ui, row_h, rows.len(), |ui, range| {
            for row in &rows[range] {
                if let Some(picked) = show_diff_tree_row(ui, p, row, row_h, reviewed) {
                    action = Some(picked);
                }
            }
        })
    });
    action
}

fn show_diff_tree_row(
    ui: &mut Ui,
    p: &Palette,
    row: &DiffTreeRow,
    row_h: f32,
    reviewed: &std::collections::BTreeSet<String>,
) -> Option<ChangeTreeAction> {
    let size = Vec2::new(ui.available_width(), row_h);
    let (slot, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut action = None;

    match row {
        DiffTreeRow::Folder {
            dir_path,
            display_name,
            depth,
            additions,
            deletions,
            collapsed,
        } => {
            let id = ui.scope_id().with(("diff_tree_dir", dir_path));
            let resp = ui.interact(slot, id, Sense::click());
            let hot = resp.hovered() || resp.has_focus() || has_open_menu(ui, &resp);
            paint_hover(ui, p, id, slot, CornerRadius::ZERO, hot);
            paint_tree_indent_guides(ui, slot, *depth, p);

            let cy = slot.center().y;
            let icon_center = Pos2::new(
                slot.left() + TREE_LEFT_PAD + f32::from(*depth) * TREE_INDENT_STEP + TREE_ICON_SLOT * 0.5,
                cy,
            );
            let chevron = if *collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            paint_icon(ui, chevron, icon_center, 14.0, p.foreground_muted);

            let mut right = slot.right() - 10.0;
            if slot.width() >= 330.0 && (*additions > 0 || *deletions > 0) {
                right = paint_diffstat_bar(ui.painter(), p, right, cy, *additions, *deletions);
            }
            right = paint_trailing_diff_stats(ui.painter(), p, right, cy, *additions, *deletions);
            let left = slot.left() + TREE_LEFT_PAD + f32::from(*depth) * TREE_INDENT_STEP + TREE_ICON_SLOT + TREE_ICON_GAP;
            let name_color = if hot { p.foreground } else { p.foreground.gamma_multiply(0.86) };
            fit::paint_text(
                ui.painter(),
                left,
                cy,
                (right - left).max(0.0),
                display_name,
                ui_font(Weight::Regular, 13.0),
                name_color,
            );

            resp.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::DisclosureTriangle,
                    ui.is_enabled(),
                    display_name,
                )
            });
            context_menu(&resp, |ui| {
                let toggle = MenuRow {
                    icon: Some(if *collapsed { Icon::ChevronDown } else { Icon::ChevronRight }),
                    label: if *collapsed { "Expand folder" } else { "Collapse folder" },
                    ..Default::default()
                };
                if menu_row(ui, p, toggle).clicked() {
                    action = Some(ChangeTreeAction::ToggleFolder(dir_path.clone()));
                }
                if !*collapsed {
                    let sub = MenuRow {
                        icon: Some(Icon::ListChevronsDownUp),
                        label: "Collapse subtree",
                        ..Default::default()
                    };
                    if menu_row(ui, p, sub).clicked() {
                        action = Some(ChangeTreeAction::CollapseSubtree(dir_path.clone()));
                    }
                }
                menu_separator(ui, p);
                let copy = MenuRow {
                    icon: Some(Icon::Copy),
                    label: "Copy relative path",
                    ..Default::default()
                };
                if menu_row(ui, p, copy).clicked() {
                    action = Some(ChangeTreeAction::CopyRelative(dir_path.clone()));
                }
            });
            flow::opens(&resp);
            if resp.clicked() {
                action = Some(ChangeTreeAction::ToggleFolder(dir_path.clone()));
            }
        }
        DiffTreeRow::File {
            path,
            name,
            status,
            additions,
            deletions,
            depth,
            ..
        } => {
            let is_reviewed = reviewed.contains(path);
            let id = ui.scope_id().with(("diff_tree_file", path));
            let resp = ui.interact(slot, id, Sense::click());
            let hot = resp.hovered() || resp.has_focus() || has_open_menu(ui, &resp);
            paint_hover(ui, p, id, slot, CornerRadius::ZERO, hot);
            paint_tree_indent_guides(ui, slot, *depth, p);

            let cy = slot.center().y;
            let icon_center = Pos2::new(
                slot.left() + TREE_LEFT_PAD + f32::from(*depth) * TREE_INDENT_STEP + TREE_ICON_SLOT * 0.5,
                cy,
            );
            paint_file_icon(ui, FileIcon::for_name(name), icon_center, 16.0);

            let badge_center = Pos2::new(slot.right() - 10.0 - 7.0, cy);
            paint_change_status_icon(ui, *status, badge_center, p);
            let mut stats_right = badge_center.x - 13.0;
            if is_reviewed {
                let check_center = Pos2::new(stats_right - 5.0, cy);
                paint_icon(ui, Icon::CircleCheck, check_center, 13.0, p.diff_add_text);
                stats_right = check_center.x - 12.0;
            }
            if slot.width() >= 330.0 && (*additions > 0 || *deletions > 0) {
                stats_right =
                    paint_diffstat_bar(ui.painter(), p, stats_right, cy, *additions, *deletions);
            }
            let right = paint_trailing_diff_stats(
                ui.painter(),
                p,
                stats_right,
                cy,
                *additions,
                *deletions,
            );
            let left = slot.left() + TREE_LEFT_PAD + f32::from(*depth) * TREE_INDENT_STEP + TREE_ICON_SLOT + TREE_ICON_GAP;
            let name_color = if is_reviewed {
                p.foreground.gamma_multiply(if hot { 0.78 } else { 0.56 })
            } else if hot {
                p.foreground
            } else {
                p.foreground.gamma_multiply(0.86)
            };
            fit::paint_text(
                ui.painter(),
                left,
                cy,
                (right - left).max(0.0),
                name,
                ui_font(Weight::Regular, 13.0),
                name_color,
            );

            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
            context_menu(&resp, |ui| {
                let diff = MenuRow {
                    icon: Some(Icon::FileDiff),
                    label: "View diff",
                    ..Default::default()
                };
                if menu_row(ui, p, diff).clicked() {
                    action = Some(ChangeTreeAction::SelectFile(path.clone()));
                }
                let review_row = MenuRow {
                    icon: Some(Icon::CircleCheck),
                    label: if is_reviewed {
                        "Mark as unreviewed"
                    } else {
                        "Mark as reviewed"
                    },
                    ..Default::default()
                };
                if menu_row(ui, p, review_row).clicked() {
                    action = Some(ChangeTreeAction::ToggleReviewed(path.clone()));
                }
                if *status != FileStatusBadge::Deleted {
                    let open = MenuRow {
                        icon: Some(Icon::Eye),
                        label: "Open file",
                        ..Default::default()
                    };
                    if menu_row(ui, p, open).clicked() {
                        action = Some(ChangeTreeAction::OpenFile(path.clone()));
                    }
                }
                menu_separator(ui, p);
                let copy_rel = MenuRow {
                    icon: Some(Icon::Copy),
                    label: "Copy relative path",
                    ..Default::default()
                };
                if menu_row(ui, p, copy_rel).clicked() {
                    action = Some(ChangeTreeAction::CopyRelative(path.clone()));
                }
                let copy_full = MenuRow {
                    icon: Some(Icon::Copy),
                    label: "Copy full path",
                    ..Default::default()
                };
                if menu_row(ui, p, copy_full).clicked() {
                    action = Some(ChangeTreeAction::CopyFull(path.clone()));
                }
            });
            if resp.clicked() {
                action = Some(ChangeTreeAction::SelectFile(path.clone()));
            }
            if !has_open_menu(ui, &resp) {
                tooltip(resp, p, path, None);
            }
        }
    }

    action
}

fn paint_tree_indent_guides(ui: &Ui, slot: Rect, depth: u16, p: &Palette) {
    for level in 0..depth {
        let x = (slot.left() + TREE_LEFT_PAD + f32::from(level) * TREE_INDENT_STEP + TREE_ICON_SLOT * 0.5)
            .floor();
        paint_vertical_rule(ui, x, slot.y_range(), p.tree_guide);
    }
}

/// Paints right-aligned counts, without those that are 0. Returns where the name has to end.
fn paint_trailing_diff_stats(
    painter: &Painter,
    p: &Palette,
    mut right: f32,
    cy: f32,
    additions: u32,
    deletions: u32,
) -> f32 {
    let font = ui_font(Weight::Regular, 11.5);
    for (sign, count, color) in [('−', deletions, p.diff_del_text), ('+', additions, p.diff_add_text)] {
        if count > 0 {
            let text = format!("{sign}{}", format_diff_count(count));
            let at = Pos2::new(right, cy);
            right -= paint_cached_text(painter, at, Align2::RIGHT_CENTER, text, font.clone(), color).width() + 5.0;
        }
    }
    right - 5.0
}

fn paint_change_status_icon(ui: &Ui, status: FileStatusBadge, center: Pos2, p: &Palette) {
    let (icon, color) = match status {
        FileStatusBadge::Added | FileStatusBadge::Untracked => (Icon::SquarePlus, p.diff_add_text),
        FileStatusBadge::Deleted => (Icon::SquareMinus, p.diff_del_text),
        FileStatusBadge::Modified => (Icon::SquareDot, p.status_warning),
        FileStatusBadge::Renamed => (Icon::SquareDot, p.status_merged),
    };
    paint_icon(ui, icon, center, 14.0, color);
}

#[allow(clippy::too_many_arguments)]
fn show_single_file_diff(
    ui: &mut Ui,
    p: &Palette,
    files: &[crate::protocol::ParsedDiffFile],
    file_idx: usize,
    diff_version: u64,
    view: &mut crate::diff_cache::ExplorerViewState,
    code_font_size: f32,
    close: &mut bool,
    open_file: &mut bool,
    navigate_idx: &mut Option<usize>,
    review: &mut ReviewLine,
) {
    let file = &files[file_idx];
    let status = FileStatusBadge::from_file(file);
    let is_reviewed = view.reviewed_files.contains(&file.path);
    let prev_file = file_idx.checked_sub(1).and_then(|i| files.get(i));
    let next_file = files.get(file_idx + 1);
    sub_bar(ui, p, sub_bar_height(), |ui| {
        let (dir, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            *close |= IconButton::new(Icon::X, "Close").shortcut("Esc").show(ui, p).clicked();
            let modes = [
                (DiffViewMode::Unified, "Unified"),
                (DiffViewMode::Split, "Split"),
            ];
            if let Some(mode) = segmented_control(ui, p, &modes, view.diff_mode) {
                view.diff_mode = mode;
            }
            let review_tip = if is_reviewed {
                "Mark file as not reviewed"
            } else {
                "Mark file as reviewed"
            };
            let review_size = Vec2::splat(24.0);
            let (check_rect, check_resp) = ui.allocate_exact_size(review_size, Sense::click());
            if is_reviewed {
                ui.painter().rect_filled(
                    check_rect,
                    CornerRadius::same(6),
                    p.diff_add_text.gamma_multiply(if p.dark { 0.18 } else { 0.14 }),
                );
            } else if check_resp.hovered() || check_resp.has_focus() {
                ui.painter()
                    .rect_filled(check_rect, CornerRadius::same(6), neutral_fill(p));
            }
            let check_color = if is_reviewed {
                p.diff_add_text
            } else if check_resp.hovered() {
                p.foreground
            } else {
                p.foreground_muted
            };
            paint_icon(ui, Icon::CircleCheck, check_rect.center(), 14.0, check_color);
            tooltip(check_resp.clone(), p, review_tip, Some("V"));
            if check_resp.clicked() {
                view.toggle_reviewed(&file.path);
            }

            if files.len() > 1 {
                let next_tip = next_file
                    .map(|f| format!("Next file: {}", f.path))
                    .unwrap_or_else(|| "Last changed file".to_owned());
                let next_resp = IconButton::new(Icon::ChevronRight, &next_tip)
                    .shortcut("]")
                    .small()
                    .show(ui, p);
                if next_resp.clicked() && next_file.is_some() {
                    *navigate_idx = Some(file_idx + 1);
                }
                if ui.available_width() >= 120.0 {
                    let counter = format!("{}/{}", file_idx + 1, files.len());
                    let galley = cached_no_wrap_galley(
                        ui.painter(),
                        &counter,
                        ui_font(Weight::Medium, 11.0),
                        p.foreground_extra_muted,
                    );
                    let (crect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                    let top = row_galley_top(ui.painter(), crect.center().y, &galley);
                    label_at(ui, Pos2::new(crect.left(), top), galley);
                }
                let prev_tip = prev_file
                    .map(|f| format!("Previous file: {}", f.path))
                    .unwrap_or_else(|| "First changed file".to_owned());
                let prev_resp = IconButton::new(Icon::ChevronLeft, &prev_tip)
                    .shortcut("[")
                    .small()
                    .show(ui, p);
                if prev_resp.clicked()
                    && let Some(prev_idx) = file_idx.checked_sub(1)
                {
                    *navigate_idx = Some(prev_idx);
                }
            }

            let rect = ui.available_rect_before_wrap();
            let cy = rect.center().y;
            let icon_at = Pos2::new(rect.left() + 12.0, cy);
            paint_file_icon(ui, FileIcon::for_name(name), icon_at, 16.0);
            let left = rect.left() + 28.0;
            let width = (rect.right() - left - 4.0).max(0.0);
            lacks_for_file(ui.painter(), name, dir, width);
            let name_w = paint_truncated_text(
                ui.painter(),
                left,
                cy,
                width,
                name,
                ui_font(Weight::Medium, 13.0),
                p.foreground,
            );
            if !dir.is_empty() && width > name_w + 16.0 {
                paint_truncated_text(
                    ui.painter(),
                    left + name_w + 6.0,
                    cy,
                    width - name_w - 6.0,
                    dir,
                    ui_font(Weight::Regular, 12.0),
                    p.foreground_extra_muted,
                );
            }
        });
    });

    if is_reviewed {
        let (strip, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        ui.painter()
            .rect_filled(strip, CornerRadius::ZERO, p.diff_add_text.gamma_multiply(0.7));
    }

    if file.is_loading() {
        show_loading(ui, p, "Loading changes");
        return;
    }
    let hidden = match file.status.as_deref() {
        Some("binary") => Some("Binary file"),
        _ if file.is_binary => Some("Binary file"),
        Some("too_large") => Some("Diff too large to display"),
        _ => None,
    };
    if let Some(reason) = hidden {
        let action = (status != FileStatusBadge::Deleted)
            .then(|| TextButton::new(ButtonKind::Secondary, "Open file").icon(Icon::Eye));
        if empty_state(ui, p, Icon::FileDiff, reason, &file.path, action) {
            *open_file = true;
        }
        return;
    }

    view.single_diff_cache
        .ensure_fresh_single_versioned(file, diff_version, view.diff_mode);
    if view.single_diff_cache.rows().is_empty() {
        let action = (status != FileStatusBadge::Deleted)
            .then(|| TextButton::new(ButtonKind::Secondary, "Open file").icon(Icon::Eye));
        if empty_state(
            ui,
            p,
            Icon::FileDiff,
            "No line changes",
            &file.path,
            action,
        ) {
            *open_file = true;
        }
        return;
    }

    let key = format!("changes/file/{}", file.path);
    let _ = show_diff_rows(
        ui,
        p,
        &mut view.single_diff_cache,
        std::slice::from_ref(file),
        &view.reviewed_files,
        &mut view.pending_diff_scroll_y,
        review,
        view.diff_mode,
        code_font_size,
        &key,
    );
}

/// Where diff lines put their columns.
struct DiffLayout<'a> {
    p: &'a Palette,
    metrics: CodeMetrics,
    gutter: f32,
    wrap_width: f32,
}

#[derive(Default)]
struct ReviewLine(Option<String>);

impl ReviewLine {
    fn target(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        rect: Rect,
        path: &str,
        old: bool,
        number: Option<u32>,
        content: &str,
    ) {
        let Some(line) = number else { return };
        let side = if old { "old" } else { "new" };
        let id = ui.scope_id().with(("comment", path, side, line));
        let response = ui.interact(rect, id, Sense::click());
        if response.clicked() {
            self.0 = Some(format!("Review {path}:{line} ({side})\n> {content}\n"));
        }
        if response.hovered() {
            tooltip(response, p, "Add line to review draft", None);
        }
    }
}

#[derive(Default)]
struct DiffRowsOutcome {
    toggled_file: Option<usize>,
    reviewed_file: Option<usize>,
    visible_loading: Option<usize>,
}

/// Draws the visible diff rows with sticky file headers and an interactive right-edge minimap rail.
#[allow(clippy::too_many_arguments)]
fn show_diff_rows(
    ui: &mut Ui,
    p: &Palette,
    cache: &mut DiffCache,
    files: &[crate::protocol::ParsedDiffFile],
    reviewed: &std::collections::BTreeSet<String>,
    pending_scroll_y: &mut Option<f32>,
    review: &mut ReviewLine,
    mode: DiffViewMode,
    font_size: f32,
    scroll_key: &str,
) -> DiffRowsOutcome {
    let metrics = CodeMetrics::new(ui, font_size, 1.7);
    let line_h = metrics.row_height;
    let header_h = ui_row(DIFF_HEADER_HEIGHT);
    let left = ui.available_rect_before_wrap().left();
    let gutter = metrics.gutter(cache.max_line_number());
    let mut outcome = DiffRowsOutcome::default();
    let mut layout_key = [0u32; 4];
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if let Some(target_y) = pending_scroll_y.take() {
        area = area.vertical_scroll_offset(target_y);
    }
    let output = tab_scroll(ui, scroll_key, area, |ui, area| {
        show_with_end_fades(ui, area, |ui, viewport| {
            let origin = ui.max_rect().min;
            let content_right = (left + viewport.width() - MINIMAP_GUTTER).max(left + 1.0);
            let view = Rangef::new(left, content_right);
            let (cell_width, gutters) = match mode {
                DiffViewMode::Unified => (view.span(), 2.0),
                DiffViewMode::Split => {
                    let middle = view.center().floor();
                    ((middle - view.min).min(view.max - middle - 1.0), 1.0)
                }
            };
            let wrap_width = (cell_width - gutters * gutter - diff_sign_width(font_size) - 8.0)
                .floor()
                .max(1.0);
            let layout = DiffLayout {
                p,
                metrics,
                gutter,
                wrap_width,
            };
            let text_height = |source| {
                let text = DiffCache::line_text(files, source);
                if layout.fits_single_line(text) {
                    return line_h;
                }
                let galley = layout.code_galley(
                    ui,
                    text,
                    Color32::PLACEHOLDER,
                    Color32::PLACEHOLDER,
                    None,
                );
                galley.size().y + 2.0 * layout.text_inset(&galley)
            };
            layout_key = [
                wrap_width.to_bits(),
                font_size.to_bits(),
                header_h.to_bits(),
                ui.pixels_per_point().to_bits(),
            ];
            let (rows, offsets, file_headers) = cache.wrapped_offsets(layout_key, |row| {
                let height = match row {
                    FlatDiffRow::FileHeader { .. } => return header_h,
                    FlatDiffRow::UnifiedLine { line_ref, .. } => text_height(*line_ref),
                    FlatDiffRow::SplitLine { left, right } => left
                        .iter()
                        .chain(right)
                        .map(|cell| text_height(cell.line_ref))
                        .fold(0.0, f32::max),
                    FlatDiffRow::HunkHeader { .. } => return line_h,
                };
                height.max(line_h)
            });
            ui.set_min_size(Vec2::new(viewport.width(), offsets[rows.len()]));
            let first = offsets[1..].partition_point(|&bottom| bottom <= viewport.top());
            let next_header = file_headers.partition_point(|&index| offsets[index] < viewport.top());
            let pinned = next_header.checked_sub(1).and_then(|previous| {
                let index = file_headers[previous];
                let end = file_headers.get(next_header).copied().unwrap_or(rows.len());
                let top = viewport.top().min(offsets[end] - header_h);
                (top > offsets[index]).then(|| {
                    let y = origin.y + top;
                    (index, Rect::from_x_y_ranges(view, y..=y + header_h))
                })
            });
            if let Some((_, rect)) = pinned {
                pane::zone(rect);
            }
            let over_pinned = pinned.is_some_and(|(_, rect)| ui.rect_contains_pointer(rect));
            let mut file_header = |ui: &Ui, index: usize, rect: Rect| {
                let row = &rows[index];
                let FlatDiffRow::FileHeader { file_idx, hidden, .. } = row else {
                    return;
                };
                let path = files.get(*file_idx).map_or("", |f| f.path.as_str());
                let is_reviewed = reviewed.contains(path);
                let check_center = Pos2::new(rect.right() - 10.0 - 7.0 - 20.0, rect.center().y);
                let check_rect = Rect::from_center_size(check_center, Vec2::splat(20.0));
                let check_id = ui.scope_id().with(("diff_file_reviewed", file_idx));
                let check_resp = ui.interact(check_rect, check_id, Sense::click());
                let id = ui.scope_id().with(("diff_file", file_idx));
                let sense = if hidden.is_some() { Sense::empty() } else { Sense::click() };
                let resp = ui.interact(rect, id, sense);
                paint_diff_file_header(
                    ui,
                    p,
                    rect,
                    path,
                    row,
                    is_reviewed,
                    &resp,
                    &check_resp,
                    index > 0,
                );
                tooltip(
                    check_resp.clone(),
                    p,
                    if is_reviewed {
                        "Mark file as not reviewed"
                    } else {
                        "Mark file as reviewed"
                    },
                    None,
                );
                flow::opens(&resp);
                if check_resp.clicked() {
                    outcome.reviewed_file = Some(*file_idx);
                } else if resp.clicked() && !check_resp.hovered() {
                    outcome.toggled_file = Some(*file_idx);
                }
            };
            for (index, row) in rows.iter().enumerate().skip(first) {
                let top = offsets[index];
                if top > viewport.bottom() {
                    break;
                }
                let bottom = offsets[index + 1];
                let rect = Rect::from_x_y_ranges(view, origin.y + top..=origin.y + bottom);
                pane::zone(rect);
                if matches!(row, FlatDiffRow::SplitLine { .. }) {
                    pane::zone(rect.with_max_x(rect.center().x.floor()));
                }
                let row_hovered = !over_pinned && ui.rect_contains_pointer(rect);
                if row_hovered {
                    let target = match row {
                        FlatDiffRow::UnifiedLine { old_line, new_line, line_ref, .. } =>
                            Some((new_line.is_none(), new_line.or(*old_line), *line_ref)),
                        FlatDiffRow::SplitLine { left, right } => {
                            let old = ui.rect_contains_pointer(rect.with_max_x(rect.center().x.floor()));
                            (if old { left } else { right }).as_ref().map(|cell| (old, cell.line_num, cell.line_ref))
                        }
                        _ => None,
                    };
                    if let Some((old, line, source)) = target
                        && let Some(file) = files.get(source.file_idx as usize)
                    {
                        review.target(ui, p, rect, &file.path, old, line, DiffCache::line_text(files, source));
                    }
                }
                match row {
                    FlatDiffRow::FileHeader {
                        file_idx,
                        hidden,
                        ..
                    } => {
                        if *hidden == Some("loading") && outcome.visible_loading.is_none() {
                            outcome.visible_loading = Some(*file_idx);
                        }
                        if pinned.is_none_or(|(pinned_index, _)| pinned_index != index) {
                            file_header(ui, index, rect);
                        }
                    }
                    FlatDiffRow::HunkHeader { file_idx, hunk_idx, header_line } => {
                        let header = DiffCache::hunk_header(files, *file_idx, *hunk_idx, *header_line);
                        ui.painter()
                            .rect_filled(rect, CornerRadius::ZERO, neutral_fill(p));
                        paint_truncated_text(
                            ui.painter(),
                            rect.left() + 12.0,
                            rect.center().y,
                            rect.width() - 24.0,
                            header,
                            layout.metrics.font.clone(),
                            p.foreground_extra_muted,
                        );
                    }
                    FlatDiffRow::UnifiedLine {
                        kind,
                        old_line,
                        new_line,
                        line_ref,
                        pair_line,
                    } => {
                        layout.paint_line(
                            ui,
                            rect,
                            *kind,
                            &[*old_line, *new_line],
                            DiffCache::line_text(files, *line_ref),
                            DiffCache::unified_highlight(files, *kind, *line_ref, *pair_line),
                        );
                        if row_hovered {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::ZERO,
                                p.foreground.gamma_multiply(0.035),
                            );
                        }
                    }
                    FlatDiffRow::SplitLine { left, right } => {
                        let middle = rect.center().x.floor();
                        let text = |cell: &SplitCell| DiffCache::line_text(files, cell.line_ref);
                        let (a, b) = match (left, right) {
                            (Some(l), Some(r)) if l.kind != r.kind => crate::diff_cache::compute_word_diff(text(l), text(r)),
                            _ => (None, None),
                        };
                        layout.paint_cell(ui, rect.with_max_x(middle), left.as_ref(), files, a);
                        layout.paint_cell(ui, rect.with_min_x(middle + 1.0), right.as_ref(), files, b);
                        if row_hovered {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::ZERO,
                                p.foreground.gamma_multiply(0.035),
                            );
                        }
                        paint_vertical_rule(ui, middle, rect.y_range(), p.border);
                    }
                }
            }
            if let Some((index, rect)) = pinned {
                ui.painter().rect_filled(rect, CornerRadius::ZERO, p.surface_sidebar);
                file_header(ui, index, rect);
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    Stroke::new(1.0, p.border),
                );
            }
        })
    });

    let viewport_rect = output.inner_rect;
    let total_height = output.content_size.y;
    if total_height > viewport_rect.height() + 1.0 && viewport_rect.height() >= 36.0 {
        paint_diff_minimap(
            ui,
            p,
            cache,
            layout_key,
            scroll_key,
            viewport_rect,
            output.state.clamped_offset().y,
            total_height,
            pending_scroll_y,
        );
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn paint_diff_minimap(
    ui: &Ui,
    p: &Palette,
    cache: &mut DiffCache,
    layout_key: [u32; 4],
    scroll_key: &str,
    viewport_rect: Rect,
    scroll_y: f32,
    total_height: f32,
    pending_scroll_y: &mut Option<f32>,
) {
    let hit_rect = Rect::from_min_max(
        Pos2::new(viewport_rect.right() - MINIMAP_GUTTER, viewport_rect.top()),
        viewport_rect.max,
    );
    let rail = Rect::from_min_max(
        Pos2::new(viewport_rect.right() - 7.0, viewport_rect.top() + 3.0),
        Pos2::new(viewport_rect.right() - 2.0, viewport_rect.bottom() - 3.0),
    );
    if rail.height() < 24.0 {
        return;
    }

    let id = ui.scope_id().with(("diff_minimap", scroll_key));
    let resp = ui.interact(hit_rect, id, Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    let painter = ui.painter().with_clip_rect(viewport_rect.intersect(ui.clip_rect()));

    if active {
        painter.rect_filled(hit_rect, CornerRadius::ZERO, p.foreground.gamma_multiply(0.04));
    }

    let buckets = ((rail.height() / 2.5).round() as usize).clamp(24, 160);
    let marks = cache.cached_minimap_marks(layout_key, buckets);
    if !marks.is_empty() {
        let step = rail.height() / marks.len() as f32;
        let mut idx = 0;
        while idx < marks.len() {
            let mark = marks[idx];
            if mark == DiffMinimapMark::Empty {
                idx += 1;
                continue;
            }
            let start = idx;
            while idx < marks.len() && marks[idx] == mark {
                idx += 1;
            }
            let color = match mark {
                DiffMinimapMark::Add => p.diff_add_text.gamma_multiply(0.75),
                DiffMinimapMark::Remove => p.diff_del_text.gamma_multiply(0.75),
                DiffMinimapMark::Mixed => p.status_warning.gamma_multiply(0.8),
                DiffMinimapMark::Header => p.foreground.gamma_multiply(0.32),
                DiffMinimapMark::Empty => continue,
            };
            let y0 = rail.top() + start as f32 * step;
            let y1 = (rail.top() + idx as f32 * step).max(y0 + 1.5);
            let mark_rect = Rect::from_min_max(Pos2::new(rail.left(), y0), Pos2::new(rail.right(), y1));
            painter.rect_filled(mark_rect, CornerRadius::same(1), color);
        }
    }

    let thumb_h = ((viewport_rect.height() / total_height) * rail.height()).clamp(16.0, rail.height());
    let max_scroll = (total_height - viewport_rect.height()).max(1.0);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_top = rail.top() + frac * (rail.height() - thumb_h);
    let thumb = Rect::from_min_size(
        Pos2::new(rail.left() - 1.0, thumb_top),
        Vec2::new(rail.width() + 2.0, thumb_h),
    );
    painter.rect_filled(
        thumb,
        CornerRadius::same(3),
        p.foreground.gamma_multiply(if active { 0.30 } else { 0.16 }),
    );

    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let click_frac = ((pos.y - rail.top()) / rail.height()).clamp(0.0, 1.0);
        let target = (click_frac * total_height - viewport_rect.height() * 0.5).clamp(0.0, max_scroll);
        *pending_scroll_y = Some(target);
        ui.ctx().request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_diff_file_header(
    ui: &Ui,
    p: &Palette,
    rect: Rect,
    path: &str,
    row: &FlatDiffRow,
    is_reviewed: bool,
    resp: &Response,
    check_resp: &Response,
    ruled: bool,
) {
    let FlatDiffRow::FileHeader {
        status,
        additions,
        deletions,
        collapsed,
        hidden,
        ..
    } = row
    else {
        return;
    };
    let painter = ui.painter();
    paint_hover(ui, p, resp.id, rect, CornerRadius::ZERO, resp.hovered() || resp.has_focus());
    if ruled {
        let y = rect.top() + 0.5;
        painter.hline(rect.x_range(), y, Stroke::new(1.0, p.border));
    }
    let cy = rect.center().y;
    let chevron = if *collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    if hidden.is_none() {
        let at = Pos2::new(rect.left() + 18.0, cy);
        paint_icon(ui, chevron, at, 14.0, p.foreground_muted);
    }
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let at = Pos2::new(rect.left() + 38.0, cy);
    paint_file_icon(ui, FileIcon::for_name(name), at, 16.0);

    let badge_center = Pos2::new(rect.right() - 10.0 - 7.0, cy);
    paint_change_status_icon(ui, *status, badge_center, p);

    let check_rect = check_resp.rect;
    if is_reviewed {
        painter.rect_filled(
            check_rect,
            CornerRadius::same(5),
            p.diff_add_text.gamma_multiply(if p.dark { 0.18 } else { 0.14 }),
        );
    } else if check_resp.hovered() {
        painter.rect_filled(check_rect, CornerRadius::same(5), neutral_fill(p));
    }
    let check_color = if is_reviewed {
        p.diff_add_text
    } else if check_resp.hovered() {
        p.foreground
    } else {
        p.foreground_extra_muted.gamma_multiply(0.7)
    };
    paint_icon(ui, Icon::CircleCheck, check_rect.center(), 13.0, check_color);

    let mut right = check_rect.left() - 6.0;
    let small = ui_font(Weight::Regular, 11.5);
    if let Some(reason) = hidden {
        let at = Pos2::new(right, cy);
        right -= paint_cached_text(
            painter,
            at,
            Align2::RIGHT_CENTER,
            (*reason).to_owned(),
            small.clone(),
            p.foreground_extra_muted,
        )
        .width()
            + 8.0;
    } else if rect.width() >= 340.0 && (*additions > 0 || *deletions > 0) {
        right = paint_diffstat_bar(painter, p, right, cy, *additions, *deletions);
    }
    right = paint_trailing_diff_stats(painter, p, right, cy, *additions, *deletions);

    let left = rect.left() + 52.0;
    let width = (right - left).max(0.0);
    let font = ui_font(Weight::Medium, 13.0);
    let name_color = if is_reviewed {
        p.foreground.gamma_multiply(0.6)
    } else {
        p.foreground
    };
    lacks_for_file(painter, name, dir, width);
    let name_w = paint_truncated_text(painter, left, cy, width, name, font, name_color);
    paint_truncated_text(
        painter,
        left + name_w + 8.0,
        cy,
        (width - name_w - 8.0).max(0.0),
        dir,
        ui_font(Weight::Regular, 12.0),
        p.foreground_extra_muted,
    );
}

#[derive(Default)]
struct HighlightedGalleyCache {
    font_bits: u32,
    dark: bool,
    entries: std::collections::HashMap<u64, Arc<Galley>>,
}

thread_local! {
    static HIGHLIGHTED_GALLEYS: std::cell::RefCell<HighlightedGalleyCache> =
        std::cell::RefCell::new(HighlightedGalleyCache::default());
}

/// Cap wrapped diff line shaping so minified/base64 lines never freeze text layout.
const MAX_WRAPPED_DIFF_LINE_BYTES: usize = 4_096;

impl DiffLayout<'_> {
    #[inline]
    fn fits_single_line(&self, content: &str) -> bool {
        if content.is_empty() {
            return true;
        }
        if !content.is_ascii() || self.metrics.column_width <= 0.0 {
            return false;
        }
        (display_columns(content) as f32 + 1.0) * self.metrics.column_width <= self.wrap_width
    }

    fn text_inset(&self, galley: &Galley) -> f32 {
        let first_row_height = galley.rows.first().map_or(0.0, |row| row.size.y);
        (self.metrics.row_height - first_row_height).max(0.0) * 0.5
    }

    fn paint_cell(&self, ui: &Ui, rect: Rect, cell: Option<&SplitCell>, files: &[crate::protocol::ParsedDiffFile], highlight: Option<WordHighlight>) {
        match cell {
            Some(cell) => self.paint_line(
                ui,
                rect,
                cell.kind,
                &[cell.line_num],
                DiffCache::line_text(files, cell.line_ref),
                highlight,
            ),
            None => {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    self.p.foreground.gamma_multiply(0.025),
                );
            }
        }
    }

    fn paint_line(
        &self,
        ui: &Ui,
        rect: Rect,
        kind: DiffLineKind,
        numbers: &[Option<u32>],
        content: &str,
        highlight: Option<WordHighlight>,
    ) {
        let p = self.p;
        let painter = ui.painter();
        let (fill, accent, sign) = match kind {
            DiffLineKind::Add => (p.diff_add_bg, p.diff_add_text, "+"),
            DiffLineKind::Remove => (p.diff_del_bg, p.diff_del_text, "−"),
            DiffLineKind::Context => (Color32::TRANSPARENT, p.foreground_muted, ""),
        };
        painter.rect_filled(rect, CornerRadius::ZERO, fill);
        if kind != DiffLineKind::Context {
            let accent_bar = Rect::from_min_max(
                rect.min,
                Pos2::new((rect.left() + 2.0).min(rect.right()), rect.bottom()),
            );
            painter.rect_filled(accent_bar, CornerRadius::ZERO, accent.gamma_multiply(0.85));
        }
        let cy = rect.top() + self.metrics.row_height * 0.5;
        let mut x = rect.left();
        for number in numbers {
            x += self.gutter;
            if let Some(number) = number {
                self.metrics
                    .paint_number(painter, x, cy, *number as usize, p);
            }
        }
        let font = self.metrics.font.clone();
        let sign_width = diff_sign_width(font.size);
        if !sign.is_empty() {
            let sign_at = Pos2::new(x + sign_width * 0.375, cy);
            paint_cached_text(painter, sign_at, Align2::CENTER_CENTER, sign, font, accent);
        }
        x += sign_width;

        // Two sides share the width.
        let sides = if numbers.len() == 1 { 2.0 } else { 1.0 };
        fit::lacks(painter, |width| {
            let line = self.metrics.line_width(content, width) + self.metrics.column_width;
            (line - self.wrap_width) * sides
        });
        let text_color = if kind == DiffLineKind::Context {
            p.foreground_muted
        } else {
            p.foreground
        };
        let galley = self.code_galley(ui, content, text_color, accent, highlight);
        let first_row = galley.rows.first().map_or(0.0, |row| row.size.y);
        let top = code_top(cy, first_row);
        painter
            .with_clip_rect(rect.with_min_x(x).intersect(ui.clip_rect()))
            .galley(Pos2::new(x, top), galley, text_color);
    }

    /// Lays out a line with its changed part marked, reusing cached galleys across frames.
    fn code_galley(
        &self,
        ui: &Ui,
        content: &str,
        color: Color32,
        accent: Color32,
        highlight: Option<WordHighlight>,
    ) -> Arc<Galley> {
        let clamped = if content.len() > MAX_WRAPPED_DIFF_LINE_BYTES {
            let mut end = MAX_WRAPPED_DIFF_LINE_BYTES;
            while end > 0 && !content.is_char_boundary(end) {
                end -= 1;
            }
            &content[..end]
        } else {
            content
        };
        let parts = highlight
            .filter(|h| h.start < h.end && h.end <= clamped.len())
            .and_then(|h| {
                Some((
                    clamped.get(..h.start)?,
                    clamped.get(h.start..h.end)?,
                    clamped.get(h.end..)?,
                ))
            });
        if parts.is_none() && self.fits_single_line(clamped) {
            return cached_no_wrap_galley(
                ui.painter(),
                clamped,
                self.metrics.font.clone(),
                Color32::PLACEHOLDER,
            );
        }
        let cache_color = if parts.is_some() {
            color
        } else {
            Color32::PLACEHOLDER
        };
        let hl = parts.and(highlight);
        let mut key = fnv_bytes(FNV_OFFSET, clamped.as_bytes());
        key = fnv_bytes(key, &(clamped.len() as u64).to_le_bytes());
        key = fnv_bytes(key, &self.wrap_width.to_bits().to_le_bytes());
        key = fnv_bytes(key, &ui.pixels_per_point().to_bits().to_le_bytes());
        key = fnv_bytes(key, &cache_color.to_array());
        if let Some(hl) = hl {
            key = fnv_bytes(key, &accent.to_array());
            key = fnv_bytes(key, &(hl.start as u64).to_le_bytes());
            key = fnv_bytes(key, &(hl.end as u64).to_le_bytes());
        } else {
            key = fnv_bytes(key, &[0x55]);
        }

        let font_bits = self.metrics.font.size.to_bits();
        let dark = self.p.dark;
        HIGHLIGHTED_GALLEYS.with(|cell| {
            let mut cache = cell.borrow_mut();
            if cache.font_bits != font_bits || cache.dark != dark || cache.entries.len() > 512 {
                cache.entries.clear();
                cache.font_bits = font_bits;
                cache.dark = dark;
            }
            if let Some(galley) = cache.entries.get(&key) {
                return Arc::clone(galley);
            }
            let galley = if let Some((before, changed, after)) = parts {
                let plain = TextFormat {
                    font_id: self.metrics.font.clone(),
                    color,
                    ..Default::default()
                };
                let marked = TextFormat {
                    background: accent.gamma_multiply(if dark { 0.28 } else { 0.22 }),
                    background_corner_radius: CornerRadius::same(3),
                    ..plain.clone()
                };
                let mut job = LayoutJob::default();
                job.wrap.max_width = self.wrap_width;
                job.append(before, 0.0, plain.clone());
                job.append(changed, 0.0, marked);
                job.append(after, 0.0, plain);
                ui.painter().layout_job(job)
            } else {
                ui.painter().layout(
                    clamped.to_owned(),
                    self.metrics.font.clone(),
                    Color32::PLACEHOLDER,
                    self.wrap_width,
                )
            };
            cache.entries.insert(key, Arc::clone(&galley));
            galley
        })
    }
}

// ---------------------------------------------------------------------------
// Processes (spawned by agents in the active workspace)
// ---------------------------------------------------------------------------

const PROCESS_ROW_HEIGHT: f32 = 30.0;
const PROCESS_INDENT: f32 = 14.0;
const PROCESS_FIRST_X: f32 = 14.0;

struct WorkspaceProcessNode {
    info: ProcessInfo,
    key: String,
    total_cpu: f32,
    total_memory: u64,
    listening_ports: Vec<u16>,
    children: Vec<Self>,
}

impl WorkspaceProcessNode {
    fn new(info: ProcessInfo, children: Vec<Self>) -> Self {
        let mut listening_ports = info.listening_ports.clone();
        for child in &children {
            listening_ports.extend_from_slice(&child.listening_ports);
        }
        listening_ports.sort_unstable();
        listening_ports.dedup();
        let total_cpu = info.cpu + children.iter().map(|c| c.total_cpu).sum::<f32>();
        let total_memory = info.memory + children.iter().map(|c| c.total_memory).sum::<u64>();
        let key = format!("{}:{}", info.pid, info.started);
        Self {
            info,
            key,
            total_cpu,
            total_memory,
            listening_ports,
            children,
        }
    }

    fn matches(&self, query: &str, state: &AppState) -> bool {
        let port_query = query.strip_prefix(':').unwrap_or(query);
        let port_match = port_query
            .parse::<u16>()
            .ok()
            .is_some_and(|p| self.info.listening_ports.contains(&p));
        if port_match
            || self.info.name.to_lowercase().contains(query)
            || self.info.args.to_lowercase().contains(query)
            || self.info.pid.to_string() == query
        {
            return true;
        }
        process_agent_label(state, &self.info.owner)
            .is_some_and(|label| label.to_lowercase().contains(query))
    }

    fn filter(mut self, query: &str, state: &AppState) -> Option<Self> {
        if self.matches(query, state) {
            return Some(self);
        }
        let children = std::mem::take(&mut self.children);
        self.children = children
            .into_iter()
            .filter_map(|c| c.filter(query, state))
            .collect();
        (!self.children.is_empty()).then_some(self)
    }

    fn sort(&mut self) {
        self.children.sort_by(Self::cmp_order);
        for child in &mut self.children {
            child.sort();
        }
    }

    fn cmp_order(a: &Self, b: &Self) -> Ordering {
        (b.total_cpu.round() as u32)
            .cmp(&(a.total_cpu.round() as u32))
            .then_with(|| b.total_memory.cmp(&a.total_memory))
            .then_with(|| a.info.name.to_lowercase().cmp(&b.info.name.to_lowercase()))
            .then_with(|| a.info.pid.cmp(&b.info.pid))
    }

    fn push_rows(
        self,
        depth: u8,
        force_open: bool,
        collapsed: &BTreeSet<String>,
        out: &mut Vec<WorkspaceProcessRow>,
    ) {
        let has_children = !self.children.is_empty();
        let open = has_children.then(|| force_open || !collapsed.contains(&self.key));
        out.push(WorkspaceProcessRow {
            info: self.info,
            key: self.key,
            depth,
            total_cpu: self.total_cpu,
            total_memory: self.total_memory,
            listening_ports: self.listening_ports,
            open,
            has_children,
        });
        if open == Some(true) {
            for child in self.children {
                child.push_rows(depth.saturating_add(1), force_open, collapsed, out);
            }
        }
    }
}

struct WorkspaceProcessRow {
    info: ProcessInfo,
    key: String,
    depth: u8,
    total_cpu: f32,
    total_memory: u64,
    listening_ports: Vec<u16>,
    open: Option<bool>,
    has_children: bool,
}

enum ProcessRowAction {
    ToggleCollapse(String),
    ToggleInspect(String),
    Confirm(u32, u64),
    End(u32, String),
    CopyToast(String, String),
    OpenResources,
}

fn process_agent_label(state: &AppState, owner: &Owner) -> Option<String> {
    let Owner::Agent { id, .. } = owner else {
        return None;
    };
    if let Some(entry) = state.agents.get(id) {
        return Some(entry.snapshot.display_title().to_owned());
    }
    Some("Archived agent".to_owned())
}

fn build_workspace_process_rows(
    state: &AppState,
    spawned: &[&ProcessInfo],
    query: &str,
    collapsed: &BTreeSet<String>,
) -> Vec<WorkspaceProcessRow> {
    fn build_node(
        process: &ProcessInfo,
        children: &BTreeMap<u32, Vec<&ProcessInfo>>,
        depth: usize,
    ) -> WorkspaceProcessNode {
        let below = children.get(&process.pid).filter(|_| depth < 64);
        let nodes = below
            .into_iter()
            .flatten()
            .map(|child| build_node(child, children, depth + 1))
            .collect();
        WorkspaceProcessNode::new(process.clone(), nodes)
    }

    let pids: HashSet<u32> = spawned.iter().map(|p| p.pid).collect();
    let mut children: BTreeMap<u32, Vec<&ProcessInfo>> = BTreeMap::new();
    let mut roots = Vec::new();
    for &process in spawned {
        if pids.contains(&process.parent) && process.parent != process.pid {
            children.entry(process.parent).or_default().push(process);
        } else {
            roots.push(process);
        }
    }
    let query = query.trim().to_lowercase();
    let mut nodes: Vec<WorkspaceProcessNode> = roots
        .into_iter()
        .map(|p| build_node(p, &children, 0))
        .collect();
    if !query.is_empty() {
        nodes = nodes
            .into_iter()
            .filter_map(|n| n.filter(&query, state))
            .collect();
    }
    nodes.sort_by(WorkspaceProcessNode::cmp_order);
    for node in &mut nodes {
        node.sort();
    }
    let mut rows = Vec::new();
    for node in nodes {
        node.push_rows(0, !query.is_empty(), collapsed, &mut rows);
    }
    rows
}

fn show_processes_tab(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    if state.selected_workspace_id.is_none() && state.selected_agent_id.is_none() {
        empty_state(
            ui,
            &p,
            Icon::Cpu,
            "No workspace open",
            "Open a workspace to inspect processes spawned by its agents.",
            None,
        );
        return;
    }
    if !state.has_resources_view() {
        let hint = state
            .remote_resources
            .unsupported
            .as_deref()
            .unwrap_or("Process inspection is not available for this daemon.");
        empty_state(ui, &p, Icon::Cpu, "Processes unavailable", hint, None);
        return;
    }
    let has_sample = if state.sees_processes() {
        state.processes.snapshot.cores > 0
    } else {
        state.remote_resources.received_any || !state.processes.snapshot.processes.is_empty()
    };
    if !has_sample {
        ui.add_space((ui.available_height() * 0.46 - 20.0).max(24.0));
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            let time = ui.input(|i| i.time);
            paint_spinner(ui.painter(), rect.center(), 8.0, p.foreground_muted, time);
            ui.add_space(8.0);
            ui.label(muted(&p, "Loading processes"));
        });
        return;
    }

    let mut action: Option<ProcessRowAction> = None;
    let can_end = state.sees_processes();
    let cores = state.processes.snapshot.cores.max(1);

    let (spawned_count, total_cpu, total_memory, rows) = {
        let spawned = state.workspace_spawned_processes();
        let spawned_count = spawned.len();
        let total_cpu: f32 = spawned.iter().map(|proc| proc.cpu).sum();
        let total_memory: u64 = spawned.iter().map(|proc| proc.memory).sum();
        let rows = with_explorer_state(view_id(), |view| {
            sub_bar(ui, &p, sub_bar_height(), |ui| {
                let width = ui.available_width();
                search_field(
                    ui,
                    &p,
                    "explorer_process_filter",
                    &mut view.process_filter,
                    "Filter processes",
                    width,
                );
            });
            build_workspace_process_rows(state, &spawned, &view.process_filter, &view.process_collapsed)
        });
        (spawned_count, total_cpu, total_memory, rows)
    };

    if spawned_count == 0 {
        empty_state(
            ui,
            &p,
            Icon::Cpu,
            "No spawned processes",
            "Processes started by agents in this workspace appear here.",
            None,
        );
        return;
    }

    // Compact summary strip with shortcut to full Resources view.
    let strip_h = ui_row(26.0);
    let (strip_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), strip_h), Sense::hover());
    let cy = strip_rect.center().y;
    let count_text = if rows.len() < spawned_count {
        format!("{} of {}", rows.len(), plural(spawned_count, "process"))
    } else {
        plural(spawned_count, "process")
    };
    let summary = format!(
        "{count_text} \u{b7} {} CPU \u{b7} {}",
        format_cpu(total_cpu),
        format_memory(total_memory),
    );
    let btn_center = Pos2::new(strip_rect.right() - MARGIN - 12.0, cy);
    paint_truncated_text(
        ui.painter(),
        strip_rect.left() + MARGIN + 4.0,
        cy,
        (btn_center.x - 16.0 - (strip_rect.left() + MARGIN + 4.0)).max(0.0),
        &summary,
        ui_font(Weight::Regular, 11.5),
        p.foreground_muted,
    );
    if IconButton::new(Icon::ArrowRight, "Open Resources")
        .small()
        .show_at(ui, &p, btn_center, ui.scope_id().with("open_resources"))
        .clicked()
    {
        action = Some(ProcessRowAction::OpenResources);
    }
    hairline(ui, &p);

    if rows.is_empty() {
        empty_state(ui, &p, Icon::Search, "No matching processes", "", None);
        return;
    }

    let mut still_asking = false;
    with_explorer_state(view_id(), |view| {
        let confirming = view.process_confirming;
        let inspected_key = view.process_inspected.clone();
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        let key = format!("processes/{}", state.explorer.current_cwd);
        tab_scroll(ui, &key, area, |ui, area| {
            area.show(ui, |ui| {
                ui.add_space(4.0);
                for row in &rows {
                    let inspected = inspected_key.as_deref() == Some(row.key.as_str());
                    if let Some(picked) = show_workspace_process_row(
                        ui,
                        state,
                        &p,
                        row,
                        inspected,
                        confirming,
                        can_end,
                        cores,
                        &mut still_asking,
                    ) {
                        action = Some(picked);
                    }
                    if inspected
                        && let Some(picked) =
                            show_workspace_process_inspector(ui, state, &p, &row.info, row.depth)
                    {
                        action = Some(picked);
                    }
                }
                ui.add_space(8.0);
            })
        });
        if !still_asking {
            view.process_confirming = None;
        }
        if let Some(ref open_key) = view.process_inspected
            && !rows.iter().any(|r| r.key == *open_key)
        {
            view.process_inspected = None;
        }
    });

    match action {
        Some(ProcessRowAction::ToggleCollapse(key)) => {
            with_explorer_state(view_id(), |view| {
                if !view.process_collapsed.remove(&key) {
                    view.process_collapsed.insert(key);
                }
            });
        }
        Some(ProcessRowAction::ToggleInspect(key)) => {
            with_explorer_state(view_id(), |view| {
                if view.process_inspected.as_deref() == Some(key.as_str()) {
                    view.process_inspected = None;
                } else {
                    view.process_inspected = Some(key);
                }
            });
        }
        Some(ProcessRowAction::Confirm(pid, started)) => {
            with_explorer_state(view_id(), |view| {
                view.process_confirming = Some((pid, started));
            });
        }
        Some(ProcessRowAction::End(pid, name)) => {
            with_explorer_state(view_id(), |view| {
                view.process_confirming = None;
            });
            let message = match state.processes.end_tree(pid) {
                Ok(()) => {
                    state.changes.everything();
                    format!("Ended {name}")
                }
                Err(error) => format!("Could not end {name}: {}", error_text(&error)),
            };
            state.show_toast(message);
        }
        Some(ProcessRowAction::CopyToast(text, msg)) => {
            write_clipboard_text(ui.ctx(), &text);
            state.show_toast(msg);
        }
        Some(ProcessRowAction::OpenResources) => {
            state.active_view = ActiveView::Processes;
            state.changes.everything();
        }
        None => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn show_workspace_process_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    row: &WorkspaceProcessRow,
    inspected: bool,
    confirming: Option<(u32, u64)>,
    can_end: bool,
    cores: usize,
    still_asking: &mut bool,
) -> Option<ProcessRowAction> {
    let size = Vec2::new(ui.available_width(), ui_row(PROCESS_ROW_HEIGHT));
    let (slot, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(slot) {
        return None;
    }
    let rect = slot.shrink2(Vec2::new(MARGIN, 0.0));
    let id = ui.scope_id().with(&row.key);
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.has_focus() || pointer_in(ui, rect);
    let menu_open = has_open_menu(ui, &resp);

    if inspected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.accent.gamma_multiply(0.08));
    }
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hovered || menu_open);
    flow::opens(&resp);

    let cy = rect.center().y;
    let vis_depth = row.depth.min(6);
    for level in 0..vis_depth {
        let x = rect.left() + PROCESS_FIRST_X + f32::from(level) * PROCESS_INDENT;
        paint_vertical_rule(ui, x.floor(), rect.y_range(), p.tree_guide);
    }

    let mut action = None;
    let chevron_x = rect.left() + PROCESS_FIRST_X + f32::from(vis_depth) * PROCESS_INDENT;
    if let Some(open) = row.open {
        let chevron_rect = Rect::from_center_size(Pos2::new(chevron_x, cy), Vec2::splat(20.0));
        let chev_resp = ui.interact(chevron_rect, id.with("chev"), Sense::click());
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let tint = if hovered || chev_resp.hovered() {
            p.foreground
        } else {
            p.foreground_muted
        };
        paint_icon(ui, chevron, Pos2::new(chevron_x, cy), 13.0, tint);
        chev_resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::DisclosureTriangle,
                ui.is_enabled(),
                open,
                &row.info.name,
            )
        });
        if chev_resp.clicked() {
            action = Some(ProcessRowAction::ToggleCollapse(row.key.clone()));
        }
    } else if hovered || inspected {
        let dot_col = if inspected { p.accent_bright } else { p.foreground_extra_muted };
        ui.painter().circle_filled(Pos2::new(chevron_x, cy), 2.2, dot_col);
    }

    let left = chevron_x + 12.0;
    let mut right = rect.right() - 8.0;

    // Two-step kill button on hover for local processes.
    let proc_id = (row.info.pid, row.info.started);
    let asked = can_end && hovered && confirming == Some(proc_id);
    if can_end && hovered {
        *still_asking |= asked;
        if end_button(ui, p, rect, asked, row.has_children, id.with("end")) {
            action = Some(if asked {
                ProcessRowAction::End(row.info.pid, row.info.name.clone())
            } else {
                ProcessRowAction::Confirm(proc_id.0, proc_id.1)
            });
        }
        right = if asked {
            (rect.right() - 78.0).max(left)
        } else {
            (rect.right() - 36.0).max(left)
        };
    }

    // Metrics: subtree totals when collapsed, own metrics when expanded or leaf.
    let collapsed = row.open == Some(false);
    let shown_cpu = if collapsed { row.total_cpu } else { row.info.cpu };
    let shown_mem = if collapsed { row.total_memory } else { row.info.memory };
    let shown_ports = if collapsed {
        row.listening_ports.as_slice()
    } else {
        row.info.listening_ports.as_slice()
    };

    if !asked {
        let mem_text = format_memory(shown_mem);
        let mem_galley = ui
            .painter()
            .layout_no_wrap(mem_text, ui_mono(11.0), p.foreground_muted);
        let mem_w = mem_galley.size().x;
        if right - mem_w - 6.0 > left + 60.0 {
            let at = Pos2::new(right - mem_w, row_galley_top(ui.painter(), cy, &mem_galley));
            ui.painter().galley(at, mem_galley, p.foreground_muted);
            right -= mem_w + 8.0;
        }
        if shown_cpu >= 0.5 || rect.width() >= 340.0 {
            let cpu_text = format_cpu(shown_cpu);
            let cpu_color = cpu_tone(shown_cpu, cores)
                .map_or_else(|| {
                    if shown_cpu >= 0.5 {
                        p.foreground
                    } else {
                        p.foreground_extra_muted
                    }
                }, |t| t.color(p));
            let cpu_galley = ui.painter().layout_no_wrap(cpu_text, ui_mono(11.0), cpu_color);
            let cpu_w = cpu_galley.size().x;
            if right - cpu_w - 6.0 > left + 60.0 {
                let at = Pos2::new(right - cpu_w, row_galley_top(ui.painter(), cy, &cpu_galley));
                ui.painter().galley(at, cpu_galley, cpu_color);
                right -= cpu_w + 8.0;
            }
        }
    }

    // Listening TCP port pill.
    if !shown_ports.is_empty() && right - left >= 110.0 {
        let port_text = match shown_ports {
            [a] => format!(":{a}"),
            [a, b] => format!(":{a} :{b}"),
            [a, rest @ ..] => format!(":{a} +{}", rest.len()),
            [] => String::new(),
        };
        let tone = Tone::Info;
        let galley = truncated_galley(ui.painter(), &port_text, ui_mono(10.5), tone.color(p), 84.0);
        let pw = (galley.size().x + 8.0).ceil();
        if right - pw - 6.0 > left + 56.0 {
            let prect = Rect::from_min_size(
                Pos2::new(right - pw, (cy - 8.0).round_to_pixels(ui.pixels_per_point())),
                Vec2::new(pw, 16.0),
            );
            ui.painter()
                .rect_filled(prect, CornerRadius::same(4), tone.fill(p).gamma_multiply(0.14));
            ui.painter()
                .galley(prect.center() - galley.size() * 0.5, galley, tone.color(p));
            right -= pw + 6.0;
        }
    }

    let cut = paint_command(ui, p, left, cy, right, &row.info.name, row.info.args.trim());
    if action.is_none() && resp.clicked() {
        action = Some(ProcessRowAction::ToggleInspect(row.key.clone()));
    }

    let full_cmd = if row.info.args.trim().is_empty() {
        row.info.name.clone()
    } else {
        format!("{} {}", row.info.name, row.info.args.trim())
    };
    context_menu(&resp, |ui| {
        if menu_row(
            ui,
            p,
            MenuRow {
                icon: Some(Icon::Copy),
                label: "Copy command",
                ..Default::default()
            },
        )
        .clicked()
        {
            action = Some(ProcessRowAction::CopyToast(
                full_cmd.clone(),
                "Copied command line".to_owned(),
            ));
            ui.close();
        }
        if menu_row(
            ui,
            p,
            MenuRow {
                icon: Some(Icon::Copy),
                label: "Copy PID",
                ..Default::default()
            },
        )
        .clicked()
        {
            action = Some(ProcessRowAction::CopyToast(
                row.info.pid.to_string(),
                format!("Copied PID {}", row.info.pid),
            ));
            ui.close();
        }
        if !shown_ports.is_empty() {
            let ports_str = shown_ports
                .iter()
                .map(|port| format!(":{port}"))
                .collect::<Vec<_>>()
                .join(", ");
            if menu_row(
                ui,
                p,
                MenuRow {
                    icon: Some(Icon::Copy),
                    label: "Copy ports",
                    ..Default::default()
                },
            )
            .clicked()
            {
                action = Some(ProcessRowAction::CopyToast(
                    ports_str,
                    "Copied listening ports".to_owned(),
                ));
                ui.close();
            }
        }
    });

    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &row.info.name)
    });
    if cut {
        let mut tip = full_cmd;
        if let Some(agent) = process_agent_label(state, &row.info.owner) {
            tip.push_str(&format!("\nPID {} \u{b7} {agent}", row.info.pid));
        }
        text_tooltip(resp, p, &tip, ui_mono(11.5));
    }
    action
}

fn show_workspace_process_inspector(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    info: &ProcessInfo,
    depth: u8,
) -> Option<ProcessRowAction> {
    let mut action = None;
    let indent_left = (MARGIN + PROCESS_FIRST_X + f32::from(depth.min(6)) * PROCESS_INDENT + 10.0)
        .round()
        .clamp(0.0, 96.0) as i8;
    let full_cmd = if info.args.trim().is_empty() {
        info.name.clone()
    } else {
        format!("{} {}", info.name, info.args.trim())
    };
    let mut meta = vec![format!("PID {}", info.pid)];
    if let Some(up) = format_uptime(info.started_at) {
        meta.push(format!("up {up}"));
    }
    if info.threads > 0 {
        meta.push(plural(info.threads as usize, "thread"));
    }
    if info.open_fds > 0 {
        meta.push(plural(info.open_fds as usize, "fd"));
    }
    if let Some(agent) = process_agent_label(state, &info.owner) {
        meta.push(format!("by {agent}"));
    }

    let frame = egui::Frame::new()
        .fill(neutral_fill(p).gamma_multiply(0.65))
        .corner_radius(CornerRadius::same(6))
        .outer_margin(egui::Margin {
            left: indent_left,
            right: MARGIN as i8,
            top: 2,
            bottom: 4,
        })
        .inner_margin(egui::Margin::symmetric(8, 6));
    let out = frame.show(ui, |ui| {
        ui.set_width((ui.available_width()).max(80.0));
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(&full_cmd)
                    .font(ui_mono(11.0))
                    .color(p.foreground),
            )
            .wrap(),
        );
        ui.horizontal_wrapped(|ui| {
            let pill = |ui: &mut Ui, label: &str| -> Response {
                let g = ui
                    .painter()
                    .layout_no_wrap(label.to_owned(), ui_mono(10.5), p.foreground_muted);
                let size = Vec2::new((g.size().x + 10.0).ceil(), 18.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().rect(
                    rect,
                    CornerRadius::same(4),
                    if resp.hovered() || resp.has_focus() {
                        hover_fill(p)
                    } else {
                        p.surface1
                    },
                    Stroke::new(1.0, p.border),
                    egui::StrokeKind::Inside,
                );
                ui.painter()
                    .galley(rect.center() - g.size() * 0.5, g, p.foreground_muted);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
                });
                resp
            };
            if pill(ui, "Copy cmd").clicked() {
                action = Some(ProcessRowAction::CopyToast(
                    full_cmd.clone(),
                    "Copied command line".to_owned(),
                ));
            }
            if pill(ui, "Copy PID").clicked() {
                action = Some(ProcessRowAction::CopyToast(
                    info.pid.to_string(),
                    format!("Copied PID {}", info.pid),
                ));
            }
        });
        ui.add(
            egui::Label::new(
                egui::RichText::new(meta.join(" \u{b7} "))
                    .font(ui_font(Weight::Regular, 11.0))
                    .color(p.foreground_muted),
            )
            .wrap(),
        );
        if let Some(cwd) = info.live_cwd.as_deref().filter(|c| !c.is_empty()) {
            let short = home_relative(Path::new(cwd));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("cwd {short}"))
                        .font(ui_mono(10.5))
                        .color(p.foreground_extra_muted),
                )
                .wrap(),
            );
        }
        if !info.listening_ports.is_empty() {
            let ports = info
                .listening_ports
                .iter()
                .map(|port| format!("localhost:{port}"))
                .collect::<Vec<_>>()
                .join(", ");
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("listening {ports}"))
                        .font(ui_mono(10.5))
                        .color(Tone::Info.color(p)),
                )
                .wrap(),
            );
        }
        let mut io_parts = Vec::new();
        if info.disk.total() >= 512 {
            io_parts.push(format!("disk {}", disk_text(info.disk)));
        }
        if info.net.total() >= 512 {
            io_parts.push(format!("net {}", net_split(info.net.rx, info.net.tx)));
        }
        if info.gpu > 0.0 || info.vram > 0 {
            let mut g = format!("GPU {:.0}%", info.gpu.round());
            if info.vram > 0 {
                g.push_str(&format!(" ({})", format_memory(info.vram)));
            }
            io_parts.push(g);
        }
        if !io_parts.is_empty() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(io_parts.join(" \u{b7} "))
                        .font(ui_mono(10.5))
                        .color(p.foreground_extra_muted),
                )
                .wrap(),
            );
        }
    });
    // Left accent rule linking inspector to its process row.
    ui.painter().vline(
        out.response.rect.left() - 4.0,
        (out.response.rect.top() + 3.0)..=(out.response.rect.bottom() - 3.0),
        Stroke::new(2.0, p.accent.gamma_multiply(0.65)),
    );
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gutter_digits_share_code_baselines_across_sizes_and_scales() {
        for scale in [1.0, 1.25, 1.5] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let p = Palette::for_theme(crate::theme::ThemeKind::Light);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for size in 10..=21 {
                    let metrics = CodeMetrics::new(ui, size as f32, 1.4);
                    let y = 20.0 + (size - 10) as f32 * 32.0;
                    let row = Rect::from_min_size(Pos2::new(40.0, y), Vec2::new(200.0, metrics.row_height));
                    metrics.paint_number(ui.painter(), row.left(), row.center().y, 12, &p);
                    let galley = cached_no_wrap_galley(ui.painter(), "12", metrics.font, p.foreground);
                    paint_code(ui, row, 0.0, galley, p.foreground, Color32::TRANSPARENT);
                }
            });
            output.textures_delta.clear();
            let baselines: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.pos.y + super::super::widgets::first_baseline(&text.galley)),
                _ => None,
            }).collect();
            assert_eq!(baselines.len(), 24);
            for pair in baselines.chunks_exact(2) {
                assert_eq!(pair[0], pair[1], "scale {scale}");
            }
        }
    }

    #[test]
    fn code_fades_where_it_is_cut_and_the_gutter_does_not() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let sides = |scroll: f32| {
            let mut found = Vec::new();
            for _ in 0..8 {
                let events = vec![
                    egui::Event::PointerMoved(screen.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(-scroll, 0.0),
                        source: egui::MouseWheelSource::Wheel,
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ];
                let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
                let mut output = ctx.run_ui(input, |ui| {
                    let long = "x".repeat(200);
                    show_source(ui, &p, Id::unique("source"), "a.txt", &format!("{long}\nshort"), 12.0);
                });
                output.textures_delta.clear();
                found = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Mesh(mesh) => Some(mesh.calc_bounds()),
                        _ => None,
                    })
                    .collect();
            }
            found
        };
        let unmoved = sides(0.0);
        assert_eq!(unmoved.len(), 1, "{unmoved:?}");
        assert_eq!(unmoved[0].right(), screen.right());
        let moved = sides(20.0);
        let first_row = moved.iter().filter(|fade| fade.top() < 10.0).count();
        assert_eq!(first_row, 2, "{moved:?}");
        assert!(moved.iter().all(|fade| fade.left() >= 30.0), "{moved:?}");
    }

    #[test]
    fn no_changes_are_only_reported_once_the_daemon_has_answered() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            Some(crate::client::DaemonClientHandle { cmd_tx, event_rx }),
            crate::config::AppConfig::default(),
        );
        let workspace = serde_json::json!({ "id": "w", "workspaceDirectory": "/w" });
        state.workspaces.insert("w".into(), serde_json::from_value(workspace).unwrap());
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Changes;
        let shows = |state: &mut AppState, text: &str| {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 480.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
            out.textures_delta.clear();
            out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
        };
        let answer = |state: &mut AppState, error: Option<&str>| {
            let (cwd, error) = ("/w".to_owned(), error.map(ToOwned::to_owned));
            let compare = crate::protocol::DiffCompare::uncommitted();
            let answer = crate::client::DaemonEvent::DiffLoaded { cwd, compare, files: Vec::new(), error, complete: true };
            events.send(answer).unwrap();
            state.drain_daemon_events(&ctx);
        };

        assert!(shows(&mut state, "No workspace open"));
        state.selected_workspace_id = Some("w".into());
        state.checkout_statuses.insert(
            "/w".into(),
            crate::protocol::CheckoutStatus {
                cwd: "/w".into(),
                is_git: true,
                ..Default::default()
            },
        );
        for _ in 0..2 {
            state.refresh_explorer_for_selected();
            assert!(matches!(sent.try_recv(), Ok(UiCommand::FetchCheckoutStatus { cwd }) if cwd == "/w"));
            assert!(matches!(sent.try_recv(), Ok(UiCommand::FetchDiff { cwd, .. }) if cwd == "/w"));
            assert!(shows(&mut state, "Loading changes"));
            assert!(!shows(&mut state, "No changes"));
            answer(&mut state, None);
            assert!(shows(&mut state, "No changes"));
        }
        answer(&mut state, Some("Not a git repository"));
        assert!(shows(&mut state, "Not a git repository"));
        state.connection = ConnectionState::Disconnected("gone".into());
        state.refresh_explorer_for_selected();
        assert!(shows(&mut state, "Not connected"));
    }

    #[test]
    fn uncommitted_empty_state_offers_all_changes_when_branch_has_diff_stat() {
        let ctx = egui::Context::default();
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            Some(crate::client::DaemonClientHandle { cmd_tx, event_rx }),
            crate::config::AppConfig::default(),
        );
        let workspace = serde_json::json!({
            "id": "w",
            "workspaceDirectory": "/w",
            "branch": "wip/feature",
            "diffStat": { "additions": 113000, "deletions": 85200 }
        });
        state.workspaces.insert("w".into(), serde_json::from_value(workspace).unwrap());
        state.selected_workspace_id = Some("w".into());
        state.checkout_statuses.insert(
            "/w".into(),
            crate::protocol::CheckoutStatus {
                cwd: "/w".into(),
                is_git: true,
                current_branch: Some("wip/feature".into()),
                is_dirty: Some(false),
                base_ref: Some("main".into()),
                comparison_base_ref: Some("refs/remotes/origin/main".into()),
                ahead: Some(5),
                behind: Some(0),
            },
        );
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.current_cwd = "/w".into();
        state.explorer.diff_scope = DiffScope::Uncommitted;
        state.explorer.diff_loaded = true;

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 480.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, &mut state));
        out.textures_delta.clear();
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "No uncommitted changes"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Show all changes"), "{texts:?}");
    }

    #[test]
    fn changes_tree_renders_compressed_folders_and_opens_file_diff_on_click() {
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        state.selected_agent_id = Some("review".into());
        state.active_view = crate::state::ActiveView::Conversation;
        state.composer_text = "Existing draft".into();
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_files = vec![
            serde_json::from_value(serde_json::json!({
                "path": ".github/workflows/release.yml",
                "additions": 141,
                "deletions": 26,
                "hunks": [{
                    "oldStart": 1,
                    "newStart": 1,
                    "header": "@@ -1,1 +1,2 @@",
                    "lines": [
                        { "type": "context", "content": "name: release" },
                        { "type": "add", "content": "on: push" }
                    ]
                }]
            }))
            .unwrap(),
            serde_json::from_value(serde_json::json!({
                "path": "native/tpui/src/main.rs",
                "additions": 67320,
                "deletions": 16,
                "isNew": true,
                "hunks": []
            }))
            .unwrap(),
        ];

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 480.0));
        let mut run = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show_right_explorer(ui, &mut state);
                show_diff_popup(ui.ctx(), &mut state);
            });
            out.textures_delta.clear();
            out.shapes
        };

        let _ = run(Vec::new());
        let shapes = run(Vec::new());
        let text_pos = |needle: &str| {
            shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == needle => Some(t.pos),
                _ => None,
            })
        };
        assert!(text_pos(".github/workflows").is_some(), "should show compressed folder");
        assert!(text_pos("+67.3k").is_some(), "should format large counts with k suffix");
        let file_pos = text_pos("release.yml").expect("should show file basename");

        let click = |pressed| {
            vec![egui::Event::PointerButton {
                pos: file_pos + Vec2::new(10.0, 6.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        let _ = run(click(true));
        let _ = run(click(false));
        let shapes = run(Vec::new());
        assert!(
            shapes.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) => t.galley.text().contains("on: push"),
                _ => false,
            }),
            "clicking a file row in the Changes tree should open its diff"
        );
        let pos = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("on: push") => Some(t.pos + Vec2::new(4.0, 6.0)),
            _ => None,
        }).unwrap();
        run(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            run(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(!is_diff_open(&state), "the popup makes way for the draft");
        assert_eq!(state.composer_text, "Existing draft\n\nReview .github/workflows/release.yml:2 (new)\n> on: push\n");
        assert!(state.focus_composer);
    }

    #[test]
    fn single_file_diff_supports_keyboard_navigation_and_reviewed_toggle() {
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        state.show_right_explorer = true;
        state.right_explorer_width = 420.0;
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_loaded = true;
        state.explorer.diff_files = vec![
            serde_json::from_value(serde_json::json!({
                "path": "src/alpha.rs",
                "additions": 1,
                "deletions": 0,
                "hunks": [{
                    "oldStart": 1,
                    "newStart": 1,
                    "header": "@@ -1,0 +1,1 @@",
                    "lines": [{ "type": "add", "content": "fn alpha() {}" }]
                }]
            }))
            .unwrap(),
            serde_json::from_value(serde_json::json!({
                "path": "src/beta.rs",
                "additions": 1,
                "deletions": 0,
                "hunks": [{
                    "oldStart": 1,
                    "newStart": 1,
                    "header": "@@ -1,0 +1,1 @@",
                    "lines": [{ "type": "add", "content": "fn beta() {}" }]
                }]
            }))
            .unwrap(),
        ];
        state.explorer.diff_version = 1;
        // Wide enough for the place among the files.
        state.right_explorer_width = 520.0;

        with_explorer_state(view_id(), |view| {
            view.changes_layout = ChangesLayout::Tree;
            view.selected_diff_file = Some("src/alpha.rs".to_owned());
            view.reviewed_files.clear();
            view.changes_filter.clear();
            view.changes_filter_open = false;
            view.changes_status_filter = DiffStatusFilter::All;
        });

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0));
        let mut run = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show_right_explorer(ui, &mut state);
                show_diff_popup(ui.ctx(), &mut state);
            });
            out.textures_delta.clear();
            out.shapes
        };

        // The first frame only measures the popup.
        run(Vec::new());
        let shapes = run(Vec::new());
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("fn alpha()"))));
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "1/2")));

        // Press 'v' to mark alpha.rs reviewed.
        let _ = run(vec![egui::Event::Key {
            key: Key::V,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let alpha_reviewed = with_explorer_state(view_id(), |view| {
            view.reviewed_files.contains("src/alpha.rs")
        });
        assert!(alpha_reviewed, "pressing V should mark the current file reviewed");

        // Press ']' to advance to beta.rs.
        let _ = run(vec![egui::Event::Key {
            key: Key::CloseBracket,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let shapes = run(Vec::new());
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("fn beta()"))));
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "2/2")));

        // Press '[' to step back to alpha.rs.
        let _ = run(vec![egui::Event::Key {
            key: Key::OpenBracket,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let shapes = run(Vec::new());
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("fn alpha()"))));

        // Press Escape to return to the tree and verify reviewed progress displays "1/2 reviewed".
        let _ = run(vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let shapes = run(Vec::new());
        assert!(
            shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "1/2 reviewed")),
            "tree view should show reviewed progress strip"
        );
    }

    fn test_process(
        pid: u32,
        parent: u32,
        name: &str,
        args: &str,
        owner: Owner,
        cpu: f32,
        ports: Vec<u16>,
    ) -> ProcessInfo {
        ProcessInfo {
            live_cwd: Some("/repo".into()),
            pid,
            parent,
            started: 1,
            started_at: 1_000,
            name: name.into(),
            args: args.into(),
            owner,
            cpu,
            memory: 64 * 1024 * 1024,
            disk: crate::processes::DiskUse::default(),
            net: crate::processes::NetUse::default(),
            gpu: 0.0,
            vram: 0,
            listening_ports: ports,
            active_connections: Vec::new(),
            open_scratch_paths: Vec::new(),
            threads: 2,
            open_fds: 12,
        }
    }

    fn test_agent_entry(id: &str, workspace_id: Option<&str>, cwd: &str, title: &str) -> crate::state::AgentEntry {
        let snap: crate::protocol::AgentSnapshot = serde_json::from_value(serde_json::json!({
            "id": id,
            "workspaceId": workspace_id,
            "provider": "claude",
            "cwd": cwd,
            "title": title,
            "status": "running",
        }))
        .unwrap();
        crate::state::AgentEntry::from_snapshot(snap, None)
    }

    #[test]
    fn workspace_spawned_processes_excludes_agent_itself_and_keeps_children_and_detached() {
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        let ws1 = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        let ws2 = serde_json::json!({ "id": "ws-2", "workspaceDirectory": "/repo" });
        state.workspaces.insert("ws-1".into(), serde_json::from_value(ws1).unwrap());
        state.workspaces.insert("ws-2".into(), serde_json::from_value(ws2).unwrap());
        state.agents.insert("a1".into(), test_agent_entry("a1", Some("ws-1"), "/repo", "Main agent"));
        state.agents.insert("a2".into(), test_agent_entry("a2", Some("ws-2"), "/repo", "Other ws agent"));
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());

        let agent1 = Owner::Agent { id: "a1".into(), cwd: Some("/repo".into()), workspace: Some("ws-1".into()) };
        let agent2 = Owner::Agent { id: "a2".into(), cwd: Some("/repo".into()), workspace: Some("ws-2".into()) };
        let archived1 = Owner::Agent { id: "old".into(), cwd: Some("/repo".into()), workspace: Some("ws-1".into()) };
        state.processes.snapshot.cores = 8;
        state.processes.snapshot.processes = vec![
            // Paseo daemon itself.
            test_process(10, 1, "paseo-bun", "daemon-worker.js", Owner::Paseo, 1.0, vec![]),
            // Agent 1 itself (direct child of daemon) -> excluded.
            test_process(20, 10, "claude", "--output-format stream-json", agent1.clone(), 5.0, vec![]),
            // Child and grandchild spawned by Agent 1 -> included.
            test_process(21, 20, "cargo", "build --locked", agent1.clone(), 42.0, vec![]),
            test_process(22, 21, "rustc", "--crate-name tpui", agent1.clone(), 80.0, vec![]),
            // Detached server spawned by Agent 1 (reparented to init) -> included.
            test_process(30, 1, "vite", "--port 5173", agent1, 2.0, vec![5173]),
            // Detached process from an archived agent in the same workspace -> included.
            test_process(31, 1, "node", "server.mjs", archived1, 1.0, vec![3000]),
            // Agent 2 in a different workspace sharing /repo -> excluded.
            test_process(40, 10, "claude", "", agent2.clone(), 2.0, vec![]),
            test_process(41, 40, "bun", "test", agent2, 15.0, vec![]),
            // Workspace terminal and script -> excluded.
            test_process(50, 10, "zsh", "", Owner::Terminal { workspace: Some("ws-1".into()) }, 0.0, vec![]),
            test_process(51, 10, "npm", "run dev", Owner::Script { workspace: Some("ws-1".into()), name: "dev".into() }, 3.0, vec![]),
        ];

        let spawned = state.workspace_spawned_processes();
        let pids: Vec<u32> = spawned.iter().map(|p| p.pid).collect();
        assert_eq!(pids, vec![21, 22, 30, 31]);

        let rows = build_workspace_process_rows(&state, &spawned, "", &BTreeSet::new());
        let order: Vec<(u32, u8)> = rows.iter().map(|r| (r.info.pid, r.depth)).collect();
        // cargo subtree (42+80=122% CPU) comes first with rustc nested at depth 1.
        assert_eq!(order, vec![(21, 0), (22, 1), (30, 0), (31, 0)]);
    }

    #[test]
    fn explorer_processes_tab_renders_spawned_tree_filters_and_empty_states() {
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap_or_default()
            .trim()
            .to_owned();
        state.connection = ConnectionState::Connected(
            serde_json::from_value(serde_json::json!({ "hostname": host })).unwrap(),
        );
        state.show_right_explorer = true;
        state.right_explorer_width = 360.0;
        state.explorer.active_tab = ExplorerTab::Processes;

        let render = |state: &mut AppState| -> Vec<String> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 480.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        // 1. No workspace open.
        let texts = render(&mut state);
        assert!(texts.iter().any(|t| t == "No workspace open"), "{texts:?}");

        // 2. Workspace open, waiting for first sample.
        let ws = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        state.workspaces.insert("ws-1".into(), serde_json::from_value(ws).unwrap());
        state.agents.insert("a1".into(), test_agent_entry("a1", Some("ws-1"), "/repo", "Builder"));
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());
        let texts = render(&mut state);
        assert!(texts.iter().any(|t| t == "Loading processes"), "{texts:?}");

        // 3. Only the agent itself is running -> empty state.
        let owner = Owner::Agent { id: "a1".into(), cwd: Some("/repo".into()), workspace: Some("ws-1".into()) };
        state.processes.snapshot.cores = 8;
        state.processes.snapshot.processes = vec![
            test_process(10, 1, "paseo-bun", "daemon-worker.js", Owner::Paseo, 0.5, vec![]),
            test_process(20, 10, "claude", "--stream", owner.clone(), 4.0, vec![]),
        ];
        with_explorer_state(view_id(), |view| view.process_filter.clear());
        let texts = render(&mut state);
        assert!(texts.iter().any(|t| t == "No spawned processes"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("claude")), "agent itself must not be listed: {texts:?}");

        // 4. Spawned child + detached server -> rendered with badge count and port, agent excluded.
        state.processes.snapshot.processes.push(test_process(
            21,
            20,
            "cargo",
            "test --locked",
            owner.clone(),
            50.0,
            vec![],
        ));
        state.processes.snapshot.processes.push(test_process(
            30,
            1,
            "vite",
            "--port 5173",
            owner,
            3.0,
            vec![5173],
        ));
        let texts = render(&mut state);
        assert!(texts.iter().any(|t| t == "Processes"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "2"), "tab count badge should show 2: {texts:?}");
        assert!(texts.iter().any(|t| t == "cargo"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "vite"), "{texts:?}");
        assert!(texts.iter().any(|t| t == ":5173"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "claude"), "{texts:?}");

        // 5. Filtering by port shows only vite.
        with_explorer_state(view_id(), |view| view.process_filter = ":5173".into());
        let texts = render(&mut state);
        assert!(texts.iter().any(|t| t == "vite"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "cargo"), "{texts:?}");
        with_explorer_state(view_id(), |view| view.process_filter.clear());
    }
}
