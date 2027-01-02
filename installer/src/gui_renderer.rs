//! Pure-Rust 2D software renderer and UI state model for the Linux installer GUI.
//!
//! Uses `tiny-skia` for anti-aliased vector geometry and `ab_glyph` with embedded OFL Open Sans
//! fonts so rendering has zero system library or fontconfig dependencies.

use super::{
    Args, Component, InstallConfig, InstallOptions, InstallOutcome, ProgressEvent, StepStatus,
    format_transfer,
};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::{path::PathBuf, time::Instant};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

pub const LOGICAL_W: f32 = 540.0;
pub const CONTENT_H: f32 = 446.0;
pub const CSD_BAR_H: f32 = 34.0;

// BRAND.md dark theme ARGB palette (matching gui_windows.rs).
pub const COL_PAGE: u32 = 0xFF03_060D;
pub const COL_GROUND: u32 = 0xFF07_0C18;
pub const COL_PANE: u32 = 0xFF0D_1527;
pub const COL_RAISED: u32 = 0xFF18_223C;
pub const COL_RAISED_HOVER: u32 = 0xFF22_3052;
pub const COL_INK: u32 = 0xFFED_F1FA;
pub const COL_QUIET: u32 = 0xFFA3_AFC8;
pub const COL_MUTED: u32 = 0xFF5D_6B89;
pub const COL_LINE: u32 = 0xFF2A_3654;
pub const COL_AMBER: u32 = 0xFFF5_9E0B;
pub const COL_AMBER_HOVER: u32 = 0xFFFF_B41F;
pub const COL_AMBER_PRESSED: u32 = 0xFFD9_7706;
pub const COL_AMBER_INK: u32 = 0xFF16_0C02;
pub const COL_LOGO_INK: u32 = 0xFF14_1518;
pub const COL_WHITE: u32 = 0xFFFF_FFFF;
pub const COL_GREEN: u32 = 0xFF22_C55E;
pub const COL_RED: u32 = 0xFFEF_4444;
pub const COL_FOCUS_RING: u32 = 0x99ED_F1FA;

const FONT_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/OpenSans-Regular.ttf");
const FONT_SEMIBOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlId {
    CsdClose,
    ToggleUi,
    ToggleDaemon,
    ToggleIntegration,
    PathField,
    EditDir,
    Cancel,
    Install,
    Launch,
    Close,
    Retry,
    CopyLog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
    Text,
}

#[derive(Clone, Copy, Debug)]
pub struct RectLogical {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectLogical {
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn offset_y(self, dy: f32) -> Self {
        Self {
            x: self.x,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    PrimaryAmber,
    Secondary,
    Compact,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub id: ControlId,
    pub label: String,
    pub rect: RectLogical,
    pub style: ButtonStyle,
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub id: ControlId,
    pub rect: RectLogical,
    pub cursor: CursorKind,
    pub focusable: bool,
}

#[derive(Clone, Debug)]
pub enum View {
    Welcome,
    Installing,
    Done(InstallOutcome),
    Error {
        message: String,
        hint: Option<String>,
    },
}

pub struct GuiState {
    pub args: Args,
    pub install_dir: PathBuf,
    pub editing_dir: bool,
    pub dir_draft: String,
    pub dir_cursor: usize,
    pub options: InstallOptions,
    pub view: View,
    pub headline: String,
    pub transfer_text: String,
    pub target_progress: f32,
    pub display_progress: f32,
    pub steps: [StepStatus; 4],
    pub buttons: Vec<Button>,
    pub regions: Vec<HitRegion>,
    pub hovered: Option<ControlId>,
    pub pressed: Option<ControlId>,
    pub focused: Option<ControlId>,
    pub anim_started: Instant,
    pub cancelling: bool,
    pub exit_code: i32,
    pub launch_error: Option<String>,
    pub log_copied: bool,
    pub log_lines: Vec<String>,
    pub csd_bar: bool,
}

impl GuiState {
    pub fn new(args: Args) -> Self {
        let config = InstallConfig::from_args(&args);
        let dir_draft = config.prefix.to_string_lossy().into_owned();
        let dir_cursor = dir_draft.len();
        let mut state = Self {
            args,
            install_dir: config.prefix,
            editing_dir: false,
            dir_draft,
            dir_cursor,
            options: InstallOptions::default(),
            view: View::Welcome,
            headline: "Preparing installation".into(),
            transfer_text: String::new(),
            target_progress: 0.0,
            display_progress: 0.0,
            steps: [
                StepStatus::Pending,
                StepStatus::Pending,
                StepStatus::Pending,
                StepStatus::Pending,
            ],
            buttons: Vec::new(),
            regions: Vec::new(),
            hovered: None,
            pressed: None,
            focused: Some(ControlId::Install),
            anim_started: Instant::now(),
            cancelling: false,
            exit_code: 0,
            launch_error: None,
            log_copied: false,
            log_lines: Vec::new(),
            csd_bar: false,
        };
        state.rebuild_layout();
        state
    }

    pub fn logical_height(&self) -> f32 {
        CONTENT_H + if self.csd_bar { CSD_BAR_H } else { 0.0 }
    }

    pub fn content_offset_y(&self) -> f32 {
        if self.csd_bar { CSD_BAR_H } else { 0.0 }
    }

    pub fn csd_drag_rect(&self) -> Option<RectLogical> {
        self.csd_bar.then_some(RectLogical {
            x: 0.0,
            y: 0.0,
            w: LOGICAL_W - 44.0,
            h: CSD_BAR_H,
        })
    }

    pub fn path_field_rect(&self) -> RectLogical {
        let y_off = self.content_offset_y();
        let card_x = 24.0;
        let card_y = 96.0 + y_off;
        let card_w = LOGICAL_W - 48.0;
        let pad = 20.0;
        let inner_w = card_w - pad * 2.0;
        RectLogical {
            x: card_x + pad,
            y: card_y + 212.0,
            w: inner_w - 86.0,
            h: 30.0,
        }
    }

    pub fn default_focus(&self) -> Option<ControlId> {
        match &self.view {
            View::Welcome => Some(ControlId::Install),
            View::Installing => Some(ControlId::Cancel),
            View::Done(outcome) => {
                if outcome.ui_exe.is_some() && !self.args.no_launch {
                    Some(ControlId::Launch)
                } else {
                    Some(ControlId::Close)
                }
            }
            View::Error { .. } => Some(ControlId::Retry),
        }
    }

    pub fn rebuild_layout(&mut self) {
        self.buttons.clear();
        self.regions.clear();
        let y_off = self.content_offset_y();
        let footer_y = CONTENT_H - 64.0 + y_off;
        let btn_h = 38.0;

        if self.csd_bar {
            self.regions.push(HitRegion {
                id: ControlId::CsdClose,
                rect: RectLogical {
                    x: LOGICAL_W - 38.0,
                    y: 4.0,
                    w: 30.0,
                    h: 26.0,
                },
                cursor: CursorKind::Hand,
                focusable: false,
            });
        }

        let show_copy_log = matches!(self.view, View::Done(_) | View::Error { .. });
        if show_copy_log {
            self.push_button(Button {
                id: ControlId::CopyLog,
                label: if self.log_copied { "Copied" } else { "Copy log" }.into(),
                rect: RectLogical {
                    x: 24.0,
                    y: footer_y,
                    w: 108.0,
                    h: btn_h,
                },
                style: ButtonStyle::Secondary,
            });
        }

        match &self.view {
            View::Welcome => {
                let card_x = 24.0;
                let card_y = 96.0 + y_off;
                let card_w = LOGICAL_W - 48.0;
                let pad = 20.0;
                let inner_w = card_w - pad * 2.0;

                for (row_idx, control_id) in [
                    (1usize, ControlId::ToggleUi),
                    (2usize, ControlId::ToggleDaemon),
                    (3usize, ControlId::ToggleIntegration),
                ] {
                    let ry = card_y + 46.0 + (row_idx as f32) * 32.0;
                    self.regions.push(HitRegion {
                        id: control_id,
                        rect: RectLogical {
                            x: card_x + pad - 6.0,
                            y: ry - 4.0,
                            w: inner_w + 12.0,
                            h: 28.0,
                        },
                        cursor: CursorKind::Hand,
                        focusable: true,
                    });
                }

                let field = self.path_field_rect();
                self.regions.push(HitRegion {
                    id: ControlId::PathField,
                    rect: field,
                    cursor: CursorKind::Text,
                    focusable: true,
                });

                self.push_button(Button {
                    id: ControlId::EditDir,
                    label: if self.editing_dir { "Done" } else { "Edit" }.into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 20.0 - 74.0,
                        y: card_y + 212.0,
                        w: 74.0,
                        h: 30.0,
                    },
                    style: ButtonStyle::Compact,
                });
                self.push_button(Button {
                    id: ControlId::Cancel,
                    label: "Cancel".into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 144.0 - 10.0 - 96.0,
                        y: footer_y,
                        w: 96.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::Secondary,
                });
                self.push_button(Button {
                    id: ControlId::Install,
                    label: "Install hexu".into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 144.0,
                        y: footer_y,
                        w: 144.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::PrimaryAmber,
                });
            }
            View::Installing => {
                self.push_button(Button {
                    id: ControlId::Cancel,
                    label: if self.cancelling {
                        "Cancelling"
                    } else {
                        "Cancel"
                    }
                    .into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 108.0,
                        y: footer_y,
                        w: 108.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::Secondary,
                });
            }
            View::Done(outcome) => {
                if outcome.ui_exe.is_some() && !self.args.no_launch {
                    self.push_button(Button {
                        id: ControlId::Close,
                        label: "Close".into(),
                        rect: RectLogical {
                            x: LOGICAL_W - 24.0 - 144.0 - 10.0 - 96.0,
                            y: footer_y,
                            w: 96.0,
                            h: btn_h,
                        },
                        style: ButtonStyle::Secondary,
                    });
                    self.push_button(Button {
                        id: ControlId::Launch,
                        label: "Launch hexu".into(),
                        rect: RectLogical {
                            x: LOGICAL_W - 24.0 - 144.0,
                            y: footer_y,
                            w: 144.0,
                            h: btn_h,
                        },
                        style: ButtonStyle::PrimaryAmber,
                    });
                } else {
                    self.push_button(Button {
                        id: ControlId::Close,
                        label: "Done".into(),
                        rect: RectLogical {
                            x: LOGICAL_W - 24.0 - 120.0,
                            y: footer_y,
                            w: 120.0,
                            h: btn_h,
                        },
                        style: ButtonStyle::PrimaryAmber,
                    });
                }
            }
            View::Error { .. } => {
                self.push_button(Button {
                    id: ControlId::EditDir,
                    label: "Change folder".into(),
                    rect: RectLogical {
                        x: 142.0,
                        y: footer_y,
                        w: 128.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::Secondary,
                });
                self.push_button(Button {
                    id: ControlId::Close,
                    label: "Close".into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 116.0 - 10.0 - 96.0,
                        y: footer_y,
                        w: 96.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::Secondary,
                });
                self.push_button(Button {
                    id: ControlId::Retry,
                    label: "Retry".into(),
                    rect: RectLogical {
                        x: LOGICAL_W - 24.0 - 116.0,
                        y: footer_y,
                        w: 116.0,
                        h: btn_h,
                    },
                    style: ButtonStyle::PrimaryAmber,
                });
            }
        }

        if let Some(foc) = self.focused
            && !self.regions.iter().any(|r| r.id == foc && r.focusable)
        {
            self.focused = self.default_focus();
        }
    }

    fn push_button(&mut self, btn: Button) {
        self.regions.push(HitRegion {
            id: btn.id,
            rect: btn.rect,
            cursor: CursorKind::Hand,
            focusable: true,
        });
        self.buttons.push(btn);
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<(ControlId, CursorKind)> {
        self.regions
            .iter()
            .find(|r| r.rect.contains(lx, ly))
            .map(|r| (r.id, r.cursor))
    }

    pub fn cycle_focus(&mut self, backwards: bool) {
        let focusable: Vec<ControlId> = self
            .regions
            .iter()
            .filter(|r| r.focusable)
            .map(|r| r.id)
            .collect();
        if focusable.is_empty() {
            return;
        }
        let next_idx = match self
            .focused
            .and_then(|id| focusable.iter().position(|&cand| cand == id))
        {
            Some(idx) if backwards => (idx + focusable.len() - 1) % focusable.len(),
            Some(idx) => (idx + 1) % focusable.len(),
            None => 0,
        };
        let next = focusable[next_idx];
        if self.editing_dir && next != ControlId::PathField {
            self.commit_dir_edit();
        }
        self.focused = Some(next);
    }

    pub fn begin_dir_edit(&mut self) {
        self.dir_draft = self.install_dir.to_string_lossy().into_owned();
        self.dir_cursor = self.dir_draft.len();
        self.editing_dir = true;
        self.focused = Some(ControlId::PathField);
        self.rebuild_layout();
    }

    pub fn commit_dir_edit(&mut self) {
        let trimmed = self.dir_draft.trim();
        if !trimmed.is_empty() {
            self.install_dir = expand_tilde(trimmed);
        }
        self.dir_draft = self.install_dir.to_string_lossy().into_owned();
        self.dir_cursor = self.dir_draft.len();
        self.editing_dir = false;
        self.rebuild_layout();
    }

    pub fn cancel_dir_edit(&mut self) {
        self.dir_draft = self.install_dir.to_string_lossy().into_owned();
        self.dir_cursor = self.dir_draft.len();
        self.editing_dir = false;
        self.rebuild_layout();
    }

    pub fn insert_char(&mut self, ch: char) {
        if !self.editing_dir || ch.is_control() {
            return;
        }
        self.dir_cursor = self.dir_cursor.min(self.dir_draft.len());
        self.dir_draft.insert(self.dir_cursor, ch);
        self.dir_cursor += ch.len_utf8();
    }

    pub fn backspace_char(&mut self) {
        if !self.editing_dir || self.dir_cursor == 0 {
            return;
        }
        let cursor = self.dir_cursor.min(self.dir_draft.len());
        if let Some((prev_idx, _)) = self.dir_draft[..cursor].char_indices().next_back() {
            self.dir_draft.drain(prev_idx..cursor);
            self.dir_cursor = prev_idx;
        }
    }

    pub fn delete_char(&mut self) {
        if !self.editing_dir {
            return;
        }
        let cursor = self.dir_cursor.min(self.dir_draft.len());
        if let Some(ch) = self.dir_draft[cursor..].chars().next() {
            self.dir_draft.drain(cursor..cursor + ch.len_utf8());
        }
    }

    pub fn move_cursor_left(&mut self) {
        if !self.editing_dir || self.dir_cursor == 0 {
            return;
        }
        let cursor = self.dir_cursor.min(self.dir_draft.len());
        if let Some((prev_idx, _)) = self.dir_draft[..cursor].char_indices().next_back() {
            self.dir_cursor = prev_idx;
        }
    }

    pub fn move_cursor_right(&mut self) {
        if !self.editing_dir {
            return;
        }
        let cursor = self.dir_cursor.min(self.dir_draft.len());
        if let Some(ch) = self.dir_draft[cursor..].chars().next() {
            self.dir_cursor = cursor + ch.len_utf8();
        }
    }

    pub fn clear_dir_draft(&mut self) {
        if !self.editing_dir {
            return;
        }
        self.dir_draft.clear();
        self.dir_cursor = 0;
    }

    pub fn toggle_component(&mut self, id: ControlId) {
        if !matches!(self.view, View::Welcome) {
            return;
        }
        match id {
            ControlId::ToggleUi => self.options.install_ui = !self.options.install_ui,
            ControlId::ToggleDaemon => self.options.install_daemon = !self.options.install_daemon,
            ControlId::ToggleIntegration => {
                self.options.install_integration = !self.options.install_integration
            }
            _ => {}
        }
    }

    pub fn apply_progress_event(&mut self, event: ProgressEvent) {
        match event {
            ProgressEvent::Headline(text) => {
                if self.headline != text {
                    self.log_lines.push(format!("==> {text}"));
                }
                self.headline = text;
            }
            ProgressEvent::OverallPercent(pct) => {
                self.target_progress = pct.clamp(0.0, 1.0);
            }
            ProgressEvent::Transfer {
                downloaded,
                total,
                bytes_per_sec,
            } => {
                self.transfer_text = format_transfer(downloaded, total, bytes_per_sec);
            }
            ProgressEvent::ClearTransfer => self.transfer_text.clear(),
            ProgressEvent::Step { component, status } => {
                match &status {
                    StepStatus::Done(detail) => self
                        .log_lines
                        .push(format!("[ok] {}: {detail}", component.title())),
                    StepStatus::Skipped(detail) => self
                        .log_lines
                        .push(format!("[skip] {}: {detail}", component.title())),
                    StepStatus::Failed(detail) => self
                        .log_lines
                        .push(format!("[fail] {}: {detail}", component.title())),
                    _ => {}
                }
                self.steps[component.index()] = status;
            }
        }
    }

    pub fn tick_animation(&mut self) -> bool {
        if !matches!(self.view, View::Installing) {
            return false;
        }
        let delta = self.target_progress - self.display_progress;
        if delta.abs() > 0.001 {
            self.display_progress += delta * 0.18;
        } else {
            self.display_progress = self.target_progress;
        }
        true
    }

    pub fn diagnostic_log(&self) -> String {
        let mut lines = self.log_lines.clone();
        match &self.view {
            View::Done(outcome) => {
                lines.push(format!(
                    "Installed hexu {} to {}",
                    outcome.hexu_tag,
                    outcome.prefix.display()
                ));
                if let Some(err) = &self.launch_error {
                    lines.push(format!("launch error: {err}"));
                }
                for warn in &outcome.warnings {
                    lines.push(format!("warning: {warn}"));
                }
            }
            View::Error { message, hint } => {
                lines.push(format!("error: {message}"));
                if let Some(hint) = hint {
                    lines.push(format!("hint: {hint}"));
                }
            }
            _ => {}
        }
        lines.join("\n")
    }
}

fn expand_tilde(input: &str) -> PathBuf {
    if input == "~" {
        return super::fs_ops::user_home();
    }
    if let Some(rest) = input.strip_prefix("~/") {
        let home = super::fs_ops::user_home();
        if !home.as_os_str().is_empty() {
            return home.join(rest);
        }
    }
    PathBuf::from(input)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextAlign {
    Near,
    Center,
    Far,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VertAlign {
    Top,
    Center,
}

pub struct Renderer {
    font_regular: FontRef<'static>,
    font_semibold: FontRef<'static>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self {
            font_regular: FontRef::try_from_slice(FONT_REGULAR_BYTES)
                .expect("embedded OpenSans-Regular.ttf is valid"),
            font_semibold: FontRef::try_from_slice(FONT_SEMIBOLD_BYTES)
                .expect("embedded OpenSans-SemiBold.ttf is valid"),
        }
    }

    pub fn render(&self, state: &GuiState, scale: f32) -> Pixmap {
        let scale = scale.clamp(1.0, 4.0);
        let phys_w = (LOGICAL_W * scale).round().max(1.0) as u32;
        let phys_h = (state.logical_height() * scale).round().max(1.0) as u32;
        let mut pixmap = Pixmap::new(phys_w, phys_h).expect("valid pixmap dimensions");
        pixmap.fill(argb_to_color(COL_PAGE));

        let ts = Transform::from_scale(scale, scale);

        if state.csd_bar {
            self.paint_csd_bar(&mut pixmap, state, scale, ts);
        }

        let y_off = state.content_offset_y();

        // Header: exact vector hexu lockup + version tag + subtitle.
        draw_hexu_lockup(&mut pixmap, 26.0, 22.0 + y_off, 32.0, ts);
        self.draw_text(
            &mut pixmap,
            super::VERSION,
            RectLogical {
                x: LOGICAL_W - 180.0,
                y: 30.0 + y_off,
                w: 154.0,
                h: 20.0,
            },
            11.5,
            false,
            COL_MUTED,
            TextAlign::Far,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        let subtitle = match &state.view {
            View::Welcome => "A blazingly fast home for all your coding agents",
            View::Installing => "Downloading and verifying release assets",
            View::Done(outcome)
                if outcome.ui_exe.is_some()
                    && !state.args.no_launch
                    && state.launch_error.is_none() =>
            {
                "Ready to launch"
            }
            View::Done(_) => "Installation complete",
            View::Error { .. } => "Installation stopped",
        };
        self.draw_text(
            &mut pixmap,
            subtitle,
            RectLogical {
                x: 26.0,
                y: 62.0 + y_off,
                w: LOGICAL_W - 52.0,
                h: 22.0,
            },
            13.5,
            false,
            COL_QUIET,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        // Main card surface (`pane`: #0d1527, 16 px radius).
        let card = RectLogical {
            x: 24.0,
            y: 96.0 + y_off,
            w: LOGICAL_W - 48.0,
            h: 264.0,
        };
        fill_rounded_rect(&mut pixmap, card, 16.0, COL_PANE, ts);

        match &state.view {
            View::Welcome => self.paint_welcome_card(&mut pixmap, state, card, scale, ts),
            View::Installing => self.paint_installing_card(&mut pixmap, state, card, scale, ts),
            View::Done(outcome) => self.paint_done_card(
                &mut pixmap,
                outcome,
                state.launch_error.as_deref(),
                card,
                scale,
                ts,
            ),
            View::Error { message, hint } => {
                self.paint_error_card(&mut pixmap, message, hint.as_deref(), card, scale, ts)
            }
        }

        for btn in &state.buttons {
            let hovered = state.hovered == Some(btn.id);
            let pressed = state.pressed == Some(btn.id);
            let focused = state.focused == Some(btn.id);
            self.draw_button(&mut pixmap, btn, hovered, pressed, focused, scale, ts);
        }

        pixmap
    }

    fn paint_csd_bar(&self, pixmap: &mut Pixmap, state: &GuiState, scale: f32, ts: Transform) {
        fill_rect_logical(
            pixmap,
            RectLogical {
                x: 0.0,
                y: 0.0,
                w: LOGICAL_W,
                h: CSD_BAR_H,
            },
            COL_PAGE,
            ts,
        );
        draw_line(
            pixmap,
            0.0,
            CSD_BAR_H - 0.5,
            LOGICAL_W,
            CSD_BAR_H - 0.5,
            1.0,
            COL_PANE,
            ts,
        );
        self.draw_text(
            pixmap,
            "hexu installer",
            RectLogical {
                x: 16.0,
                y: 0.0,
                w: LOGICAL_W - 64.0,
                h: CSD_BAR_H,
            },
            12.0,
            false,
            COL_QUIET,
            TextAlign::Near,
            VertAlign::Center,
            true,
            false,
            scale,
        );
        let close_rect = RectLogical {
            x: LOGICAL_W - 38.0,
            y: 4.0,
            w: 30.0,
            h: 26.0,
        };
        let close_bg = if state.pressed == Some(ControlId::CsdClose) {
            COL_RED
        } else if state.hovered == Some(ControlId::CsdClose) {
            COL_RAISED
        } else {
            0x0000_0000
        };
        if (close_bg >> 24) > 0 {
            fill_rounded_rect(pixmap, close_rect, 6.0, close_bg, ts);
        }
        draw_cross(
            pixmap,
            close_rect.x + close_rect.w * 0.5,
            close_rect.y + close_rect.h * 0.5,
            4.2,
            1.5,
            COL_INK,
            ts,
        );
    }

    fn paint_welcome_card(
        &self,
        pixmap: &mut Pixmap,
        state: &GuiState,
        card: RectLogical,
        scale: f32,
        ts: Transform,
    ) {
        let pad = 20.0;
        let x = card.x + pad;
        let inner_w = card.w - pad * 2.0;

        self.draw_text(
            pixmap,
            "What will be installed",
            RectLogical {
                x,
                y: card.y + 16.0,
                w: inner_w,
                h: 22.0,
            },
            14.5,
            true,
            COL_INK,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        let toggles: [(Option<ControlId>, bool); 4] = [
            (None, true),
            (Some(ControlId::ToggleUi), state.options.install_ui),
            (Some(ControlId::ToggleDaemon), state.options.install_daemon),
            (
                Some(ControlId::ToggleIntegration),
                state.options.install_integration,
            ),
        ];

        for (i, (name, desc)) in super::WELCOME_ITEMS.iter().enumerate() {
            let ry = card.y + 46.0 + (i as f32) * 32.0;
            let (ctrl_id, enabled) = toggles[i];
            let row_rect = RectLogical {
                x: x - 6.0,
                y: ry - 4.0,
                w: inner_w + 12.0,
                h: 28.0,
            };

            if let Some(id) = ctrl_id {
                if state.hovered == Some(id) {
                    fill_rounded_rect(pixmap, row_rect, 6.0, 0x5518_223C, ts);
                }
                if state.focused == Some(id) {
                    stroke_rounded_rect(pixmap, row_rect, 6.0, 1.4, COL_FOCUS_RING, ts);
                }
            }

            // Checkbox indicator (16x16).
            let box_rect = RectLogical {
                x,
                y: ry + 2.0,
                w: 16.0,
                h: 16.0,
            };
            if ctrl_id.is_none() {
                fill_rounded_rect(pixmap, box_rect, 4.0, COL_RAISED, ts);
                stroke_rounded_rect(pixmap, box_rect, 4.0, 1.0, COL_LINE, ts);
                draw_checkmark(
                    pixmap,
                    box_rect.x + 8.0,
                    box_rect.y + 8.0,
                    3.6,
                    1.6,
                    COL_QUIET,
                    ts,
                );
            } else if enabled {
                fill_rounded_rect(pixmap, box_rect, 4.0, COL_RAISED_HOVER, ts);
                stroke_rounded_rect(pixmap, box_rect, 4.0, 1.2, COL_INK, ts);
                draw_checkmark(
                    pixmap,
                    box_rect.x + 8.0,
                    box_rect.y + 8.0,
                    3.6,
                    1.8,
                    COL_INK,
                    ts,
                );
            } else {
                fill_rounded_rect(pixmap, box_rect, 4.0, COL_GROUND, ts);
                stroke_rounded_rect(pixmap, box_rect, 4.0, 1.0, COL_LINE, ts);
            }

            let name_col = if enabled { COL_INK } else { COL_MUTED };
            let desc_col = if enabled { COL_QUIET } else { COL_MUTED };

            self.draw_text(
                pixmap,
                name,
                RectLogical {
                    x: x + 24.0,
                    y: ry,
                    w: 94.0,
                    h: 20.0,
                },
                13.0,
                true,
                name_col,
                TextAlign::Near,
                VertAlign::Top,
                true,
                false,
                scale,
            );
            self.draw_text(
                pixmap,
                desc,
                RectLogical {
                    x: x + 120.0,
                    y: ry,
                    w: inner_w - 120.0,
                    h: 20.0,
                },
                12.5,
                false,
                desc_col,
                TextAlign::Near,
                VertAlign::Top,
                true,
                false,
                scale,
            );
        }

        // Hairline divider.
        draw_line(
            pixmap,
            x,
            card.y + 182.0,
            x + inner_w,
            card.y + 182.0,
            1.0,
            COL_LINE,
            ts,
        );

        let loc_label = if state.editing_dir {
            "Install location (Enter to save, Escape to cancel)"
        } else {
            "Install location"
        };
        self.draw_text(
            pixmap,
            loc_label,
            RectLogical {
                x,
                y: card.y + 191.0,
                w: inner_w,
                h: 18.0,
            },
            12.0,
            false,
            COL_QUIET,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        let field = state.path_field_rect();
        fill_rounded_rect(pixmap, field, 8.0, COL_GROUND, ts);
        let field_border = if state.editing_dir || state.focused == Some(ControlId::PathField) {
            COL_INK
        } else {
            COL_LINE
        };
        stroke_rounded_rect(pixmap, field, 8.0, 1.0, field_border, ts);

        let text_rect = RectLogical {
            x: field.x + 10.0,
            y: field.y,
            w: field.w - 20.0,
            h: field.h,
        };
        if state.editing_dir {
            self.draw_editable_text(
                pixmap,
                &state.dir_draft,
                state.dir_cursor,
                text_rect,
                12.0,
                COL_INK,
                scale,
                ts,
            );
        } else {
            let dir_str = state.install_dir.to_string_lossy();
            self.draw_text(
                pixmap,
                &dir_str,
                text_rect,
                12.0,
                false,
                COL_INK,
                TextAlign::Near,
                VertAlign::Center,
                true,
                true,
                scale,
            );
        }
    }

    fn paint_installing_card(
        &self,
        pixmap: &mut Pixmap,
        state: &GuiState,
        card: RectLogical,
        scale: f32,
        ts: Transform,
    ) {
        let pad = 20.0;
        let x = card.x + pad;
        let inner_w = card.w - pad * 2.0;

        self.draw_text(
            pixmap,
            &state.headline,
            RectLogical {
                x,
                y: card.y + 20.0,
                w: inner_w * 0.56,
                h: 22.0,
            },
            14.0,
            true,
            COL_INK,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        let right_text = if !state.transfer_text.is_empty() {
            state.transfer_text.clone()
        } else {
            format!("{}%", (state.display_progress * 100.0).round() as u32)
        };
        self.draw_text(
            pixmap,
            &right_text,
            RectLogical {
                x: x + inner_w * 0.52,
                y: card.y + 21.0,
                w: inner_w * 0.48,
                h: 20.0,
            },
            12.0,
            false,
            COL_QUIET,
            TextAlign::Far,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        // Smooth pill progress bar (single amber focus in this view).
        let track = RectLogical {
            x,
            y: card.y + 52.0,
            w: inner_w,
            h: 8.0,
        };
        fill_rounded_rect(pixmap, track, 4.0, COL_GROUND, ts);

        let elapsed = state.anim_started.elapsed().as_secs_f32();
        if state.target_progress < 0.05 {
            let seg_w = track.w * 0.24;
            let phase = (elapsed * 0.85) % 1.0;
            let seg_x = track.x + (track.w - seg_w) * phase;
            fill_rounded_rect(
                pixmap,
                RectLogical {
                    x: seg_x,
                    y: track.y,
                    w: seg_w,
                    h: track.h,
                },
                4.0,
                COL_AMBER,
                ts,
            );
        } else {
            let fill_w = (track.w * state.display_progress.clamp(0.02, 1.0)).max(8.0);
            fill_rounded_rect(
                pixmap,
                RectLogical {
                    x: track.x,
                    y: track.y,
                    w: fill_w,
                    h: track.h,
                },
                4.0,
                COL_AMBER,
                ts,
            );
        }

        draw_line(
            pixmap,
            x,
            card.y + 76.0,
            x + inner_w,
            card.y + 76.0,
            1.0,
            COL_LINE,
            ts,
        );

        for component in Component::ALL {
            let idx = component.index();
            let ry = card.y + 92.0 + (idx as f32) * 38.0;
            let status = &state.steps[idx];

            let cx = x + 9.0;
            let cy = ry + 11.0;
            match status {
                StepStatus::Pending => {
                    stroke_circle(pixmap, cx, cy, 6.0, 1.5, COL_LINE, ts);
                }
                StepStatus::Active(_) | StepStatus::Verifying => {
                    stroke_circle(pixmap, cx, cy, 6.5, 1.8, COL_LINE, ts);
                    let start_deg = (elapsed * 300.0) % 360.0;
                    draw_spinner_arc(pixmap, cx, cy, 6.5, start_deg, 110.0, 2.0, COL_AMBER, ts);
                }
                StepStatus::Done(_) => {
                    fill_circle(pixmap, cx, cy, 7.5, COL_GREEN, ts);
                    draw_checkmark(pixmap, cx, cy, 3.6, 1.8, COL_PAGE, ts);
                }
                StepStatus::Skipped(_) => {
                    fill_circle(pixmap, cx, cy, 7.0, COL_RAISED, ts);
                    draw_line(pixmap, cx - 3.0, cy, cx + 3.0, cy, 1.6, COL_QUIET, ts);
                }
                StepStatus::Failed(_) => {
                    fill_circle(pixmap, cx, cy, 7.5, COL_RED, ts);
                    draw_cross(pixmap, cx, cy, 3.0, 1.8, COL_WHITE, ts);
                }
            }

            let title_col = match status {
                StepStatus::Pending => COL_MUTED,
                _ => COL_INK,
            };
            self.draw_text(
                pixmap,
                component.title(),
                RectLogical {
                    x: x + 26.0,
                    y: ry + 1.0,
                    w: inner_w * 0.54,
                    h: 20.0,
                },
                13.0,
                matches!(status, StepStatus::Active(_) | StepStatus::Verifying),
                title_col,
                TextAlign::Near,
                VertAlign::Top,
                true,
                false,
                scale,
            );

            let (detail, detail_col) = match status {
                StepStatus::Pending => ("Pending".to_owned(), COL_MUTED),
                StepStatus::Active(s) => (s.clone(), COL_QUIET),
                StepStatus::Verifying => ("Verifying SHA-256".to_owned(), COL_QUIET),
                StepStatus::Done(s) => (s.clone(), COL_GREEN),
                StepStatus::Skipped(s) => (s.clone(), COL_QUIET),
                StepStatus::Failed(s) => (s.clone(), COL_RED),
            };
            self.draw_text(
                pixmap,
                &detail,
                RectLogical {
                    x: x + inner_w * 0.56,
                    y: ry + 2.0,
                    w: inner_w * 0.44,
                    h: 20.0,
                },
                12.0,
                false,
                detail_col,
                TextAlign::Far,
                VertAlign::Top,
                true,
                false,
                scale,
            );
        }
    }

    fn paint_done_card(
        &self,
        pixmap: &mut Pixmap,
        outcome: &InstallOutcome,
        launch_error: Option<&str>,
        card: RectLogical,
        scale: f32,
        ts: Transform,
    ) {
        let pad = 22.0;
        let x = card.x + pad;
        let inner_w = card.w - pad * 2.0;

        fill_circle(pixmap, x + 16.0, card.y + 34.0, 16.0, COL_GREEN, ts);
        draw_checkmark(pixmap, x + 16.0, card.y + 34.0, 7.0, 2.6, COL_PAGE, ts);

        self.draw_text(
            pixmap,
            "hexu is installed",
            RectLogical {
                x: x + 44.0,
                y: card.y + 18.0,
                w: inner_w - 44.0,
                h: 24.0,
            },
            17.0,
            true,
            COL_INK,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );
        self.draw_text(
            pixmap,
            &format!("Installed into {}", outcome.prefix.display()),
            RectLogical {
                x: x + 44.0,
                y: card.y + 42.0,
                w: inner_w - 44.0,
                h: 20.0,
            },
            12.0,
            false,
            COL_QUIET,
            TextAlign::Near,
            VertAlign::Top,
            true,
            true,
            scale,
        );

        draw_line(
            pixmap,
            x,
            card.y + 76.0,
            x + inner_w,
            card.y + 76.0,
            1.0,
            COL_LINE,
            ts,
        );

        let rows = super::done_summary_rows(outcome);
        let max_rows = 5 - usize::from(launch_error.is_some());
        for (i, (k, v)) in rows.iter().take(max_rows).enumerate() {
            let ry = card.y + 88.0 + (i as f32) * 22.0;
            self.draw_text(
                pixmap,
                k,
                RectLogical {
                    x,
                    y: ry,
                    w: 106.0,
                    h: 20.0,
                },
                12.5,
                true,
                COL_QUIET,
                TextAlign::Near,
                VertAlign::Top,
                true,
                false,
                scale,
            );
            self.draw_text(
                pixmap,
                v,
                RectLogical {
                    x: x + 110.0,
                    y: ry,
                    w: inner_w - 110.0,
                    h: 20.0,
                },
                12.5,
                false,
                COL_INK,
                TextAlign::Near,
                VertAlign::Top,
                true,
                false,
                scale,
            );
        }

        if let Some(error) = launch_error {
            self.draw_text(
                pixmap,
                error,
                RectLogical {
                    x,
                    y: card.y + 180.0,
                    w: inner_w,
                    h: 44.0,
                },
                11.5,
                false,
                COL_RED,
                TextAlign::Near,
                VertAlign::Top,
                false,
                false,
                scale,
            );
        }
        if let Some(warn) = outcome.warnings.first() {
            let warning = if outcome.warnings.len() > 1 {
                format!("{} warnings. {warn}", outcome.warnings.len())
            } else {
                warn.clone()
            };
            self.draw_text(
                pixmap,
                &warning,
                RectLogical {
                    x,
                    y: card.y + 224.0,
                    w: inner_w,
                    h: 34.0,
                },
                11.5,
                false,
                COL_QUIET,
                TextAlign::Near,
                VertAlign::Top,
                false,
                false,
                scale,
            );
        }
    }

    fn paint_error_card(
        &self,
        pixmap: &mut Pixmap,
        message: &str,
        hint: Option<&str>,
        card: RectLogical,
        scale: f32,
        ts: Transform,
    ) {
        let pad = 22.0;
        let x = card.x + pad;
        let inner_w = card.w - pad * 2.0;

        fill_circle(pixmap, x + 16.0, card.y + 34.0, 16.0, COL_RED, ts);
        draw_cross(pixmap, x + 16.0, card.y + 34.0, 6.0, 2.5, COL_WHITE, ts);

        self.draw_text(
            pixmap,
            "Installation did not complete",
            RectLogical {
                x: x + 44.0,
                y: card.y + 22.0,
                w: inner_w - 44.0,
                h: 24.0,
            },
            16.5,
            true,
            COL_INK,
            TextAlign::Near,
            VertAlign::Top,
            true,
            false,
            scale,
        );

        let box_rect = RectLogical {
            x,
            y: card.y + 68.0,
            w: inner_w,
            h: 130.0,
        };
        fill_rounded_rect(pixmap, box_rect, 10.0, COL_GROUND, ts);
        stroke_rounded_rect(pixmap, box_rect, 10.0, 1.0, COL_LINE, ts);

        self.draw_text(
            pixmap,
            message,
            RectLogical {
                x: box_rect.x + 12.0,
                y: box_rect.y + 12.0,
                w: box_rect.w - 24.0,
                h: box_rect.h - 24.0,
            },
            12.5,
            false,
            COL_INK,
            TextAlign::Near,
            VertAlign::Top,
            false,
            false,
            scale,
        );

        if let Some(hint) = hint {
            self.draw_text(
                pixmap,
                hint,
                RectLogical {
                    x,
                    y: card.y + 210.0,
                    w: inner_w,
                    h: 40.0,
                },
                12.5,
                false,
                COL_QUIET,
                TextAlign::Near,
                VertAlign::Top,
                false,
                false,
                scale,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        pixmap: &mut Pixmap,
        btn: &Button,
        hovered: bool,
        pressed: bool,
        focused: bool,
        scale: f32,
        ts: Transform,
    ) {
        let radius = match btn.style {
            ButtonStyle::Compact => 8.0,
            ButtonStyle::PrimaryAmber | ButtonStyle::Secondary => btn.rect.h * 0.5,
        };

        let (bg, border, fg, bold) = match btn.style {
            ButtonStyle::PrimaryAmber => {
                let bg = if pressed {
                    COL_AMBER_PRESSED
                } else if hovered {
                    COL_AMBER_HOVER
                } else {
                    COL_AMBER
                };
                (bg, None, COL_AMBER_INK, true)
            }
            ButtonStyle::Secondary | ButtonStyle::Compact => {
                let bg = if pressed {
                    COL_GROUND
                } else if hovered {
                    COL_RAISED_HOVER
                } else {
                    COL_RAISED
                };
                (bg, Some(COL_LINE), COL_INK, false)
            }
        };

        fill_rounded_rect(pixmap, btn.rect, radius, bg, ts);
        if let Some(border_col) = border {
            stroke_rounded_rect(pixmap, btn.rect, radius, 1.0, border_col, ts);
        }
        if focused {
            let ring = RectLogical {
                x: btn.rect.x - 2.5,
                y: btn.rect.y - 2.5,
                w: btn.rect.w + 5.0,
                h: btn.rect.h + 5.0,
            };
            stroke_rounded_rect(pixmap, ring, radius + 2.5, 1.6, COL_FOCUS_RING, ts);
        }

        let font_size = match btn.style {
            ButtonStyle::Compact => 12.0,
            _ => 13.5,
        };
        self.draw_text(
            pixmap,
            &btn.label,
            btn.rect,
            font_size,
            bold,
            fg,
            TextAlign::Center,
            VertAlign::Center,
            true,
            false,
            scale,
        );
    }

    fn font(&self, bold: bool) -> &FontRef<'static> {
        if bold {
            &self.font_semibold
        } else {
            &self.font_regular
        }
    }

    fn measure_width(&self, text: &str, px_size: f32, bold: bool) -> f32 {
        let font = self.font(bold);
        let scaled = font.as_scaled(PxScale::from(px_size));
        let mut width = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                width += scaled.kern(p, id);
            }
            width += scaled.h_advance(id);
            prev = Some(id);
        }
        width
    }

    fn truncate_single_line(
        &self,
        text: &str,
        max_w: f32,
        px_size: f32,
        bold: bool,
        path_ellipsis: bool,
    ) -> String {
        if self.measure_width(text, px_size, bold) <= max_w {
            return text.to_owned();
        }
        let ellipsis = "...";
        if path_ellipsis && text.len() > 8 {
            let chars: Vec<char> = text.chars().collect();
            let mut best = String::from(ellipsis);
            for keep in 2..chars.len() {
                let left = keep / 2;
                let right = keep - left;
                if left + right >= chars.len() {
                    break;
                }
                let mut cand = String::new();
                cand.extend(&chars[..left]);
                cand.push_str(ellipsis);
                cand.extend(&chars[chars.len() - right..]);
                if self.measure_width(&cand, px_size, bold) <= max_w {
                    best = cand;
                } else {
                    break;
                }
            }
            return best;
        }

        let mut out = String::new();
        for ch in text.chars() {
            let mut cand = out.clone();
            cand.push(ch);
            cand.push_str(ellipsis);
            if self.measure_width(&cand, px_size, bold) > max_w {
                break;
            }
            out.push(ch);
        }
        out.push_str(ellipsis);
        out
    }

    fn wrap_lines(&self, text: &str, max_w: f32, px_size: f32, bold: bool) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                let cand = if current.is_empty() {
                    word.to_owned()
                } else {
                    format!("{current} {word}")
                };
                if self.measure_width(&cand, px_size, bold) <= max_w {
                    current = cand;
                } else if current.is_empty() {
                    // Break overly long token without spaces.
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut next = chunk.clone();
                        next.push(ch);
                        if self.measure_width(&next, px_size, bold) > max_w && !chunk.is_empty() {
                            lines.push(chunk);
                            chunk = ch.to_string();
                        } else {
                            chunk = next;
                        }
                    }
                    current = chunk;
                } else {
                    lines.push(current);
                    current = word.to_owned();
                }
            }
            if !current.is_empty() {
                lines.push(current);
            }
        }
        lines
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_editable_text(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        cursor_byte: usize,
        rect: RectLogical,
        size_px: f32,
        color: u32,
        scale: f32,
        ts: Transform,
    ) {
        let px = size_px * scale;
        let cursor_byte = cursor_byte.min(text.len());
        let prefix = &text[..cursor_byte];
        let full_w = self.measure_width(text, px, false) / scale;
        let cursor_x_rel = self.measure_width(prefix, px, false) / scale;
        let scroll = if full_w <= rect.w {
            0.0
        } else if cursor_x_rel > rect.w - 4.0 {
            cursor_x_rel - (rect.w - 4.0)
        } else {
            0.0
        };

        let clip = RectLogical {
            x: rect.x * scale,
            y: rect.y * scale,
            w: rect.w * scale,
            h: rect.h * scale,
        };
        let font = self.font(false);
        let scaled = font.as_scaled(PxScale::from(px));
        let ascent = scaled.ascent();
        let descent = scaled.descent();
        let baseline = rect.y * scale + (rect.h * scale + ascent + descent) * 0.5;
        self.rasterize_line(
            pixmap,
            text,
            (rect.x - scroll) * scale,
            baseline,
            px,
            false,
            color,
            clip,
        );

        let caret_x = (rect.x + cursor_x_rel - scroll).clamp(rect.x, rect.x + rect.w - 1.5);
        fill_rect_logical(
            pixmap,
            RectLogical {
                x: caret_x,
                y: rect.y + 6.0,
                w: 1.5,
                h: rect.h - 12.0,
            },
            COL_AMBER,
            ts,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        rect: RectLogical,
        size_px: f32,
        bold: bool,
        color: u32,
        align: TextAlign,
        valign: VertAlign,
        single_line: bool,
        path_ellipsis: bool,
        scale: f32,
    ) {
        if text.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let px = size_px * scale;
        let max_w_px = rect.w * scale;
        let clip = RectLogical {
            x: rect.x * scale,
            y: rect.y * scale,
            w: rect.w * scale,
            h: rect.h * scale,
        };
        let font = self.font(bold);
        let scaled = font.as_scaled(PxScale::from(px));
        let ascent = scaled.ascent();
        let descent = scaled.descent();
        let line_h = (ascent - descent + scaled.line_gap()).max(px * 1.25);

        let lines = if single_line {
            vec![self.truncate_single_line(text, max_w_px, px, bold, path_ellipsis)]
        } else {
            self.wrap_lines(text, max_w_px, px, bold)
        };

        let start_baseline = match valign {
            VertAlign::Top => rect.y * scale + ascent,
            VertAlign::Center => {
                let total_h = (lines.len().saturating_sub(1) as f32) * line_h + (ascent - descent);
                rect.y * scale + (rect.h * scale - total_h) * 0.5 + ascent
            }
        };

        for (i, line) in lines.iter().enumerate() {
            let baseline = start_baseline + (i as f32) * line_h;
            if baseline - ascent > (rect.y + rect.h) * scale + 1.0 {
                break;
            }
            let line_w = self.measure_width(line, px, bold);
            let x = match align {
                TextAlign::Near => rect.x * scale,
                TextAlign::Center => rect.x * scale + (max_w_px - line_w) * 0.5,
                TextAlign::Far => rect.x * scale + (max_w_px - line_w),
            };
            self.rasterize_line(pixmap, line, x, baseline, px, bold, color, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_line(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        start_x: f32,
        baseline_y: f32,
        px_size: f32,
        bold: bool,
        color: u32,
        clip: RectLogical,
    ) {
        let font = self.font(bold);
        let scaled = font.as_scaled(PxScale::from(px_size));
        let fg_a = ((color >> 24) & 0xFF) as f32 / 255.0;
        let fg_r = ((color >> 16) & 0xFF) as f32;
        let fg_g = ((color >> 8) & 0xFF) as f32;
        let fg_b = (color & 0xFF) as f32;

        let img_w = pixmap.width() as i32;
        let img_h = pixmap.height() as i32;
        let clip_x0 = (clip.x.floor() as i32).max(0);
        let clip_y0 = (clip.y.floor() as i32).max(0);
        let clip_x1 = (clip.x + clip.w).ceil().min(img_w as f32) as i32;
        let clip_y1 = (clip.y + clip.h).ceil().min(img_h as f32) as i32;
        let data = pixmap.data_mut();

        let mut pen_x = start_x;
        let mut prev = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                pen_x += scaled.kern(p, id);
            }
            let glyph = id.with_scale_and_position(
                PxScale::from(px_size),
                ab_glyph::point(pen_x, baseline_y),
            );
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let gx0 = bounds.min.x.floor() as i32;
                let gy0 = bounds.min.y.floor() as i32;
                outlined.draw(|dx, dy, cov| {
                    let px = gx0 + dx as i32;
                    let py = gy0 + dy as i32;
                    if px < clip_x0 || px >= clip_x1 || py < clip_y0 || py >= clip_y1 {
                        return;
                    }
                    let alpha = (cov.clamp(0.0, 1.0)) * fg_a;
                    if alpha <= 0.001 {
                        return;
                    }
                    let idx = ((py as usize) * (img_w as usize) + (px as usize)) * 4;
                    let inv = 1.0 - alpha;
                    let dr = data[idx] as f32;
                    let dg = data[idx + 1] as f32;
                    let db = data[idx + 2] as f32;
                    let da = data[idx + 3] as f32;
                    data[idx] = (fg_r * alpha + dr * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 1] = (fg_g * alpha + dg * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 2] = (fg_b * alpha + db * inv).round().clamp(0.0, 255.0) as u8;
                    data[idx + 3] = (255.0 * alpha + da * inv).round().clamp(0.0, 255.0) as u8;
                });
            }
            pen_x += scaled.h_advance(id);
            prev = Some(id);
        }
    }
}

/// Renders the hexu brand tile icon (dark tile + white rounded hexagon + `h` + amber cursor)
/// as packed ARGB32 `u32` pixels for X11 `_NET_WM_ICON`.
pub fn render_app_icon_argb(size: u32) -> Vec<u32> {
    let mut pixmap = Pixmap::new(size, size).expect("valid icon size");
    pixmap.fill(Color::TRANSPARENT);
    let scale = size as f32 / 1024.0;
    let ts = Transform::from_scale(scale, scale);

    // Dark rounded tile background (#141518).
    fill_rounded_rect(
        &mut pixmap,
        RectLogical {
            x: 0.0,
            y: 0.0,
            w: 1024.0,
            h: 1024.0,
        },
        220.0,
        COL_LOGO_INK,
        ts,
    );
    draw_hexu_mark(&mut pixmap, ts);

    pixmap
        .data()
        .chunks_exact(4)
        .map(|px| {
            let a = px[3] as u32;
            let (r, g, b) = if a == 0 {
                (0, 0, 0)
            } else if a == 255 {
                (px[0] as u32, px[1] as u32, px[2] as u32)
            } else {
                (
                    ((px[0] as u32 * 255) / a).min(255),
                    ((px[1] as u32 * 255) / a).min(255),
                    ((px[2] as u32 * 255) / a).min(255),
                )
            };
            (a << 24) | (r << 16) | (g << 8) | b
        })
        .collect()
}

fn argb_to_color(col: u32) -> Color {
    let a = ((col >> 24) & 0xFF) as u8;
    let r = ((col >> 16) & 0xFF) as u8;
    let g = ((col >> 8) & 0xFF) as u8;
    let b = (col & 0xFF) as u8;
    Color::from_rgba8(r, g, b, a)
}

fn solid_paint(col: u32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(argb_to_color(col));
    paint.anti_alias = true;
    paint
}

fn fill_rect_logical(pixmap: &mut Pixmap, rect: RectLogical, col: u32, ts: Transform) {
    if let Some(r) = Rect::from_xywh(rect.x, rect.y, rect.w, rect.h) {
        pixmap.fill_rect(r, &solid_paint(col), ts, None);
    }
}

fn rounded_rect_path(r: RectLogical, radius: f32) -> Option<Path> {
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.5);
    // Cubic Bezier approximation constant for 90-degree arc: 4/3 * (sqrt(2) - 1).
    let k = 0.552_284_8 * rad;
    let x0 = r.x;
    let y0 = r.y;
    let x1 = r.x + r.w;
    let y1 = r.y + r.h;

    let mut pb = PathBuilder::new();
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(pixmap: &mut Pixmap, rect: RectLogical, radius: f32, col: u32, ts: Transform) {
    if let Some(path) = rounded_rect_path(rect, radius) {
        pixmap.fill_path(&path, &solid_paint(col), FillRule::Winding, ts, None);
    }
}

fn stroke_rounded_rect(
    pixmap: &mut Pixmap,
    rect: RectLogical,
    radius: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    if let Some(path) = rounded_rect_path(rect, radius) {
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &solid_paint(col), &stroke, ts, None);
    }
}

fn draw_line(
    pixmap: &mut Pixmap,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &solid_paint(col), &stroke, ts, None);
    }
}

fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, col: u32, ts: Transform) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        pixmap.fill_path(&path, &solid_paint(col), FillRule::Winding, ts, None);
    }
}

fn stroke_circle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &solid_paint(col), &stroke, ts, None);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_spinner_arc(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    let steps = 16;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let deg = start_deg + sweep_deg * (i as f32 / steps as f32);
        let rad = deg.to_radians();
        let x = cx + r * rad.cos();
        let y = cy + r * rad.sin();
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &solid_paint(col), &stroke, ts, None);
    }
}

fn draw_checkmark(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    size: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - size * 0.9, cy + size * 0.05);
    pb.line_to(cx - size * 0.2, cy + size * 0.75);
    pb.line_to(cx + size * 0.95, cy - size * 0.65);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &solid_paint(col), &stroke, ts, None);
    }
}

fn draw_cross(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    size: f32,
    width: f32,
    col: u32,
    ts: Transform,
) {
    draw_line(
        pixmap,
        cx - size,
        cy - size,
        cx + size,
        cy + size,
        width,
        col,
        ts,
    );
    draw_line(
        pixmap,
        cx + size,
        cy - size,
        cx - size,
        cy + size,
        width,
        col,
        ts,
    );
}

fn append_arc_60(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, start_deg: f32, first: bool) {
    let a0 = start_deg.to_radians();
    let a1 = (start_deg + 60.0).to_radians();
    // Exact cubic Bezier tangent length for 60-degree arc: 4/3 * tan(15 deg).
    let k = (4.0 / 3.0) * (15.0f32.to_radians()).tan();
    let x0 = cx + r * a0.cos();
    let y0 = cy + r * a0.sin();
    let x3 = cx + r * a1.cos();
    let y3 = cy + r * a1.sin();
    let x1 = x0 - k * r * a0.sin();
    let y1 = y0 + k * r * a0.cos();
    let x2 = x3 + k * r * a1.sin();
    let y2 = y3 - k * r * a1.cos();
    if first {
        pb.move_to(x0, y0);
    } else {
        pb.line_to(x0, y0);
    }
    pb.cubic_to(x1, y1, x2, y2, x3, y3);
}

/// Paints the hexu rounded hexagon + lowercase `h` + amber cursor in 1024-unit coordinates.
fn draw_hexu_mark(pixmap: &mut Pixmap, ts: Transform) {
    // 1. White rounded hexagon (#ffffff), exact 6 corner arcs of radius 48 in 1024-space.
    let corners: [(f32, f32, f32); 6] = [
        (512.0, 278.92, 240.0),
        (714.0, 395.55, 300.0),
        (714.0, 628.45, 0.0),
        (512.0, 745.08, 60.0),
        (310.0, 628.45, 120.0),
        (310.0, 395.55, 180.0),
    ];
    let mut hex_pb = PathBuilder::new();
    for (idx, (cx, cy, start)) in corners.into_iter().enumerate() {
        append_arc_60(&mut hex_pb, cx, cy, 48.0, start, idx == 0);
    }
    hex_pb.close();
    if let Some(hex_path) = hex_pb.finish() {
        pixmap.fill_path(&hex_path, &solid_paint(COL_WHITE), FillRule::Winding, ts, None);
    }

    // 2. Dark lowercase `h` (#141518) matching `bare-on-dark.svg` and `gui_windows.rs`.
    let mut h_pb = PathBuilder::new();
    h_pb.move_to(380.0, 375.0);
    h_pb.line_to(434.0, 375.0);
    h_pb.line_to(434.0, 470.5);
    h_pb.cubic_to(446.0, 455.0, 464.0, 446.5, 486.5, 446.5);
    h_pb.cubic_to(533.0, 446.5, 559.0, 477.0, 559.0, 523.0);
    h_pb.line_to(559.0, 649.0);
    h_pb.line_to(505.5, 649.0);
    h_pb.line_to(505.5, 535.0);
    h_pb.cubic_to(505.5, 510.0, 492.5, 497.0, 469.5, 497.0);
    h_pb.cubic_to(447.0, 497.0, 434.0, 511.5, 434.0, 537.0);
    h_pb.line_to(434.0, 649.0);
    h_pb.line_to(380.0, 649.0);
    h_pb.close();
    if let Some(h_path) = h_pb.finish() {
        pixmap.fill_path(
            &h_path,
            &solid_paint(COL_LOGO_INK),
            FillRule::Winding,
            ts,
            None,
        );
    }

    // 3. Amber cursor (#f59e0b).
    fill_rect_logical(
        pixmap,
        RectLogical {
            x: 590.5,
            y: 603.5,
            w: 87.0,
            h: 45.0,
        },
        COL_AMBER,
        ts,
    );
}

/// Paints the exact hexu vector lockup (rounded hexagon + lowercase `h` + amber cursor +
/// Archivo wordmark `hexu`) matching `gui_windows.rs` and `brand/logo/lockup-on-dark.svg`.
fn draw_hexu_lockup(pixmap: &mut Pixmap, x: f32, y: f32, height: f32, base_ts: Transform) {
    let mark_scale = height / 563.0;
    let mark_ts = base_ts
        .pre_translate(x, y)
        .pre_scale(mark_scale, mark_scale)
        .pre_translate(-230.5, -230.5);
    draw_hexu_mark(pixmap, mark_ts);

    let lockup_scale = height / 280.0;
    let word_scale = 0.215 * lockup_scale;
    let word_ts = base_ts
        .pre_translate(x + 337.51 * lockup_scale, y + 217.77 * lockup_scale)
        .pre_scale(word_scale, word_scale);
    draw_hexu_wordmark(pixmap, COL_WHITE, word_ts);
}

/// Renders the exact `hexu` Archivo 600 110% wordmark outlines matching `gui_windows.rs`.
fn draw_hexu_wordmark(pixmap: &mut Pixmap, color: u32, ts: Transform) {
    let mut pb = PathBuilder::new();

    // 'h'
    pb.move_to(67.4, 0.0);
    pb.line_to(67.4, -723.4);
    pb.line_to(195.8, -723.4);
    pb.line_to(195.8, -461.2);
    pb.line_to(202.8, -461.2);
    pb.quad_to(224.2, -487.0, 252.0, -504.0);
    pb.quad_to(279.8, -521.0, 312.7, -529.7);
    pb.quad_to(345.6, -538.4, 381.6, -538.4);
    pb.quad_to(441.2, -538.4, 484.1, -518.4);
    pb.quad_to(527.0, -498.4, 550.2, -455.6);
    pb.quad_to(573.4, -412.8, 573.4, -343.4);
    pb.line_to(573.4, 0.0);
    pb.line_to(444.4, 0.0);
    pb.line_to(444.4, -320.6);
    pb.quad_to(444.4, -351.0, 436.7, -371.5);
    pb.quad_to(429.0, -392.0, 414.5, -404.5);
    pb.quad_to(400.0, -417.0, 379.4, -422.4);
    pb.quad_to(358.8, -427.8, 333.6, -427.8);
    pb.quad_to(296.2, -427.8, 264.9, -411.0);
    pb.quad_to(233.6, -394.2, 214.7, -364.6);
    pb.quad_to(195.8, -335.0, 195.8, -295.6);
    pb.line_to(195.8, 0.0);
    pb.close();

    // 'e' outer
    pb.move_to(963.2, 12.0);
    pb.quad_to(872.0, 12.0, 809.0, -17.5);
    pb.quad_to(746.0, -47.0, 713.2, -108.0);
    pb.quad_to(680.4, -169.0, 680.4, -263.0);
    pb.quad_to(680.4, -356.8, 712.8, -417.7);
    pb.quad_to(745.2, -478.6, 808.0, -508.5);
    pb.quad_to(870.8, -538.4, 961.2, -538.4);
    pb.quad_to(1048.8, -538.4, 1108.3, -509.1);
    pb.quad_to(1167.8, -479.8, 1197.8, -421.0);
    pb.quad_to(1227.8, -362.2, 1227.8, -272.2);
    pb.line_to(1227.8, -231.4);
    pb.line_to(813.4, -231.4);
    pb.quad_to(815.8, -182.4, 833.0, -150.5);
    pb.quad_to(850.2, -118.6, 883.3, -103.5);
    pb.quad_to(916.4, -88.4, 965.4, -88.4);
    pb.quad_to(988.0, -88.4, 1011.0, -94.0);
    pb.quad_to(1034.0, -99.6, 1053.2, -111.1);
    pb.quad_to(1072.4, -122.6, 1084.7, -140.6);
    pb.quad_to(1097.0, -158.6, 1098.2, -183.2);
    pb.line_to(1226.2, -183.2);
    pb.quad_to(1226.2, -137.2, 1207.5, -100.8);
    pb.quad_to(1188.8, -64.4, 1153.9, -39.4);
    pb.quad_to(1119.0, -14.4, 1070.6, -1.2);
    pb.quad_to(1022.2, 12.0, 963.2, 12.0);
    pb.close();

    // 'e' counter
    pb.move_to(814.6, -319.8);
    pb.line_to(1093.2, -319.8);
    pb.quad_to(1093.2, -351.2, 1083.3, -373.4);
    pb.quad_to(1073.4, -395.6, 1055.7, -410.0);
    pb.quad_to(1038.0, -424.4, 1014.2, -430.9);
    pb.quad_to(990.4, -437.4, 962.0, -437.4);
    pb.quad_to(918.2, -437.4, 886.5, -424.6);
    pb.quad_to(854.8, -411.8, 837.2, -385.6);
    pb.quad_to(819.6, -359.4, 814.6, -319.8);
    pb.close();

    // 'x'
    pb.move_to(1281.8, 0.0);
    pb.line_to(1494.6, -272.2);
    pb.line_to(1295.6, -526.4);
    pb.line_to(1454.8, -526.4);
    pb.line_to(1579.2, -361.8);
    pb.line_to(1585.6, -361.8);
    pb.line_to(1710.4, -526.4);
    pb.line_to(1859.8, -526.4);
    pb.line_to(1660.2, -273.2);
    pb.line_to(1871.4, 0.0);
    pb.line_to(1713.8, 0.0);
    pb.line_to(1576.0, -183.6);
    pb.line_to(1569.6, -183.6);
    pb.line_to(1431.6, 0.0);
    pb.close();

    // 'u'
    pb.move_to(2127.2, 12.0);
    pb.quad_to(2037.6, 12.0, 1986.5, -33.7);
    pb.quad_to(1935.4, -79.4, 1935.4, -183.0);
    pb.line_to(1935.4, -526.4);
    pb.line_to(2063.8, -526.4);
    pb.line_to(2063.8, -205.8);
    pb.quad_to(2063.8, -175.4, 2071.5, -154.9);
    pb.quad_to(2079.2, -134.4, 2093.7, -121.9);
    pb.quad_to(2108.2, -109.4, 2128.8, -104.0);
    pb.quad_to(2149.4, -98.6, 2174.6, -98.6);
    pb.quad_to(2212.0, -98.6, 2243.3, -115.4);
    pb.quad_to(2274.6, -132.2, 2293.5, -162.1);
    pb.quad_to(2312.4, -192.0, 2312.4, -230.8);
    pb.line_to(2312.4, -526.4);
    pb.line_to(2440.8, -526.4);
    pb.line_to(2440.8, 0.0);
    pb.line_to(2335.8, 0.0);
    pb.line_to(2325.8, -78.0);
    pb.line_to(2318.0, -78.0);
    pb.quad_to(2296.0, -48.0, 2266.3, -28.1);
    pb.quad_to(2236.6, -8.2, 2201.3, 1.9);
    pb.quad_to(2166.0, 12.0, 2127.2, 12.0);
    pb.close();

    if let Some(path) = pb.finish() {
        pixmap.fill_path(&path, &solid_paint(color), FillRule::EvenOdd, ts, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UserPathStatus;

    fn count_matching_pixels(pixmap: &Pixmap, target_rgb: (u8, u8, u8), tol: i16) -> usize {
        pixmap
            .data()
            .chunks_exact(4)
            .filter(|px| {
                px[3] >= 240
                    && (px[0] as i16 - target_rgb.0 as i16).abs() <= tol
                    && (px[1] as i16 - target_rgb.1 as i16).abs() <= tol
                    && (px[2] as i16 - target_rgb.2 as i16).abs() <= tol
            })
            .count()
    }

    fn assert_non_overlapping_buttons(state: &GuiState) {
        for (i, a) in state.buttons.iter().enumerate() {
            assert!(a.rect.x >= 0.0 && a.rect.y >= 0.0);
            assert!(a.rect.x + a.rect.w <= LOGICAL_W);
            assert!(a.rect.y + a.rect.h <= state.logical_height());
            for b in &state.buttons[i + 1..] {
                let overlap_x = a.rect.x < b.rect.x + b.rect.w && a.rect.x + a.rect.w > b.rect.x;
                let overlap_y = a.rect.y < b.rect.y + b.rect.h && a.rect.y + a.rect.h > b.rect.y;
                assert!(
                    !(overlap_x && overlap_y),
                    "buttons {:?} and {:?} overlap",
                    a.id,
                    b.id
                );
            }
        }
    }

    #[test]
    fn renders_all_views_with_brand_palette_and_clean_layout() {
        let renderer = Renderer::new();

        // 1. Welcome view (1x and 2x HiDPI + CSD).
        let mut state = GuiState::new(Args::default());
        assert_non_overlapping_buttons(&state);
        let welcome_1x = renderer.render(&state, 1.0);
        assert_eq!((welcome_1x.width(), welcome_1x.height()), (540, 446));
        assert!(count_matching_pixels(&welcome_1x, (0x03, 0x06, 0x0D), 2) > 40_000);
        assert!(count_matching_pixels(&welcome_1x, (0x0D, 0x15, 0x27), 2) > 50_000);
        assert!(count_matching_pixels(&welcome_1x, (0xF5, 0x9E, 0x0B), 10) > 2_000);
        assert!(count_matching_pixels(&welcome_1x, (0xED, 0xF1, 0xFA), 25) > 500);

        // Toggle components + inline edit mode + CSD bar at 2x scale.
        state.toggle_component(ControlId::ToggleDaemon);
        assert!(!state.options.install_daemon);
        state.begin_dir_edit();
        state.insert_char('/');
        state.insert_char('x');
        state.csd_bar = true;
        state.rebuild_layout();
        assert_non_overlapping_buttons(&state);
        let welcome_2x = renderer.render(&state, 2.0);
        assert_eq!((welcome_2x.width(), welcome_2x.height()), (1080, 960));

        // 2. Installing view with live progress & transfer rate.
        let mut installing = GuiState::new(Args::default());
        installing.view = View::Installing;
        installing.apply_progress_event(ProgressEvent::Headline("Downloading hexu-ui-linux-x64".into()));
        installing.apply_progress_event(ProgressEvent::OverallPercent(0.48));
        installing.display_progress = 0.48;
        installing.apply_progress_event(ProgressEvent::Transfer {
            downloaded: 12 * 1024 * 1024,
            total: Some(25 * 1024 * 1024),
            bytes_per_sec: 8.5 * 1024.0 * 1024.0,
        });
        installing.apply_progress_event(ProgressEvent::Step {
            component: Component::Cli,
            status: StepStatus::Done("hexu-v1.1.13".into()),
        });
        installing.apply_progress_event(ProgressEvent::Step {
            component: Component::Ui,
            status: StepStatus::Active("Downloading 48%".into()),
        });
        installing.rebuild_layout();
        assert_non_overlapping_buttons(&installing);
        let img_inst = renderer.render(&installing, 1.0);
        assert!(count_matching_pixels(&img_inst, (0xF5, 0x9E, 0x0B), 10) > 1_000);
        assert!(count_matching_pixels(&img_inst, (0x22, 0xC5, 0x5E), 10) > 50);

        // 3. Complete / Done view.
        let outcome = InstallOutcome {
            prefix: PathBuf::from("/home/alex/.local"),
            bin_dir: PathBuf::from("/home/alex/.local/bin"),
            hexu_exe: PathBuf::from("/home/alex/.local/bin/hexu"),
            hexu_tag: "hexu-v1.1.13".into(),
            ui_exe: Some(PathBuf::from("/home/alex/.local/opt/hexu/current/hexu-ui")),
            ui_tag: Some("hexu-ui-v1.2.0".into()),
            daemon_exe: Some(PathBuf::from("/home/alex/.local/opt/hexu/current/hexu-server")),
            daemon_tag: Some("hexu-server-v0.24.0".into()),
            user_path: UserPathStatus::Added,
            shortcut_path: Some(PathBuf::from("/home/alex/.local/share/applications/hexu.desktop")),
            url_handlers_registered: true,
            warnings: vec!["sample warning".into()],
        };
        let mut done = GuiState::new(Args::default());
        done.view = View::Done(outcome);
        done.rebuild_layout();
        assert_non_overlapping_buttons(&done);
        let img_done = renderer.render(&done, 1.0);
        assert!(count_matching_pixels(&img_done, (0x22, 0xC5, 0x5E), 10) > 400);
        assert!(count_matching_pixels(&img_done, (0xF5, 0x9E, 0x0B), 10) > 2_000);

        // 4. Error view.
        let mut err_state = GuiState::new(Args::default());
        err_state.view = View::Error {
            message: "SHA-256 checksum mismatch for hexu-ui-linux-x64 while downloading release assets from remote mirror".into(),
            hint: Some("Check your network connection or proxy and select Retry.".into()),
        };
        err_state.rebuild_layout();
        assert_non_overlapping_buttons(&err_state);
        let img_err = renderer.render(&err_state, 1.0);
        assert!(count_matching_pixels(&img_err, (0xEF, 0x44, 0x44), 10) > 400);
        assert!(count_matching_pixels(&img_err, (0xF5, 0x9E, 0x0B), 10) > 1_500);

        // 5. App icon generation.
        let icon = render_app_icon_argb(48);
        assert_eq!(icon.len(), 48 * 48);
        assert!(icon.iter().any(|&px| (px & 0x00FF_FFFF) == 0x00F5_9E0B));
    }
}
