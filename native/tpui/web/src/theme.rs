//! Semantic `Palette` tokens matching desktop TPUI (`native/tpui/src/theme.rs`).

use egui::{Color32, CornerRadius, Stroke, Visuals};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette::paseo_dark(),
            Self::Light => Palette::light(),
        }
    }
}

const fn rgba_translucent(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub surface0: Color32,
    pub surface_sidebar: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub surface_hover: Color32,
    pub surface_selected: Color32,
    pub surface_sidebar_hover: Color32,
    pub surface_sidebar_selected: Color32,
    pub border: Color32,
    pub border_accent: Color32,
    pub border_focus: Color32,
    pub foreground: Color32,
    pub foreground_muted: Color32,
    pub foreground_extra_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_bright: Color32,
    pub accent_foreground: Color32,
    pub destructive: Color32,
    pub status_success: Color32,
    pub status_danger: Color32,
    pub status_warning: Color32,
    pub status_merged: Color32,
    pub dot_running: Color32,
    pub dot_warning: Color32,
    pub dot_danger: Color32,
    pub dot_success: Color32,
    pub dot_idle: Color32,
}

impl Palette {
    /// Paseo Dark palette matching `native/tpui/src/theme.rs`.
    pub const fn paseo_dark() -> Self {
        Self {
            dark: true,
            surface0: Color32::from_rgb(0x18, 0x1B, 0x1A),
            surface_sidebar: Color32::from_rgb(0x14, 0x17, 0x16),
            surface1: Color32::from_rgb(0x1E, 0x21, 0x20),
            surface2: Color32::from_rgb(0x27, 0x2A, 0x29),
            surface3: Color32::from_rgb(0x43, 0x46, 0x45),
            surface_hover: Color32::from_rgb(0x22, 0x24, 0x23),
            surface_selected: Color32::from_rgb(0x2B, 0x2D, 0x2C),
            surface_sidebar_hover: Color32::from_rgb(0x1F, 0x21, 0x20),
            surface_sidebar_selected: Color32::from_rgb(0x28, 0x2A, 0x29),
            border: rgba_translucent(0xFA, 0xFA, 0xFA, 24),
            border_accent: rgba_translucent(0xFA, 0xFA, 0xFA, 42),
            border_focus: rgba_translucent(0xFA, 0xFA, 0xFA, 80),
            foreground: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            foreground_muted: Color32::from_rgb(0xA1, 0xA5, 0xA4),
            foreground_extra_muted: Color32::from_rgb(0x8B, 0x8F, 0x8E),
            accent: Color32::from_rgb(0x20, 0x74, 0x4A),
            accent_hover: Color32::from_rgb(0x25, 0x84, 0x55),
            accent_bright: Color32::from_rgb(0x7C, 0xCB, 0xA0),
            accent_foreground: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            destructive: Color32::from_rgb(0xC6, 0x4F, 0x43),
            status_success: Color32::from_rgb(0x6C, 0xB1, 0x7B),
            status_danger: Color32::from_rgb(0xD8, 0x84, 0x7B),
            status_warning: Color32::from_rgb(0xC0, 0x96, 0x64),
            status_merged: Color32::from_rgb(0xA8, 0x90, 0xD5),
            dot_running: Color32::from_rgb(0x5C, 0xAA, 0xF6),
            dot_warning: Color32::from_rgb(0xDB, 0x93, 0x2E),
            dot_danger: Color32::from_rgb(0xF7, 0x79, 0x6D),
            dot_success: Color32::from_rgb(0x35, 0xC2, 0x64),
            dot_idle: Color32::from_rgb(0x5B, 0x5E, 0x5D),
        }
    }

    /// Paseo Light palette matching `native/tpui/src/theme.rs`.
    pub const fn light() -> Self {
        Self {
            dark: false,
            surface0: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_sidebar: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            surface1: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            surface2: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            surface3: Color32::from_rgb(0xE4, 0xE4, 0xE7),
            surface_hover: Color32::from_rgb(0xF3, 0xF3, 0xF3),
            surface_selected: Color32::from_rgb(0xE9, 0xE9, 0xE9),
            surface_sidebar_hover: Color32::from_rgb(0xE5, 0xE5, 0xE6),
            surface_sidebar_selected: Color32::from_rgb(0xD4, 0xD4, 0xD5),
            border: rgba_translucent(0x1A, 0x1A, 0x1E, 28),
            border_accent: rgba_translucent(0x1A, 0x1A, 0x1E, 44),
            border_focus: rgba_translucent(0x1A, 0x1A, 0x1E, 84),
            foreground: Color32::from_rgb(0x1A, 0x1A, 0x1E),
            foreground_muted: Color32::from_rgb(0x5C, 0x5C, 0x65),
            foreground_extra_muted: Color32::from_rgb(0x6C, 0x6C, 0x75),
            accent: Color32::from_rgb(0x20, 0x74, 0x4A),
            accent_hover: Color32::from_rgb(0x1B, 0x62, 0x3E),
            accent_bright: Color32::from_rgb(0x23, 0x99, 0x56),
            accent_foreground: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            destructive: Color32::from_rgb(0xB0, 0x41, 0x38),
            status_success: Color32::from_rgb(0x3E, 0x70, 0x4A),
            status_danger: Color32::from_rgb(0x9D, 0x43, 0x3B),
            status_warning: Color32::from_rgb(0x7B, 0x5D, 0x39),
            status_merged: Color32::from_rgb(0x73, 0x47, 0xAF),
            dot_running: Color32::from_rgb(0x26, 0x8A, 0xE0),
            dot_warning: Color32::from_rgb(0xB3, 0x78, 0x24),
            dot_danger: Color32::from_rgb(0xF1, 0x2E, 0x2F),
            dot_success: Color32::from_rgb(0x29, 0x9F, 0x51),
            dot_idle: Color32::from_rgb(0x94, 0x94, 0x9D),
        }
    }

    pub fn apply_visuals(self, ctx: &egui::Context) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.surface0;
        visuals.window_fill = self.surface1;
        visuals.extreme_bg_color = self.surface1;
        visuals.faint_bg_color = self.surface2;
        visuals.override_text_color = Some(self.foreground);
        visuals.hyperlink_color = self.accent_bright;
        visuals.warn_fg_color = self.status_warning;
        visuals.error_fg_color = self.status_danger;
        visuals.window_stroke = Stroke::new(1.0, self.border_accent);
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.selection.bg_fill = self.accent.gamma_multiply(if self.dark { 0.45 } else { 0.25 });
        visuals.selection.stroke = Stroke::new(1.0, self.border_focus);

        visuals.widgets.noninteractive.bg_fill = self.surface1;
        visuals.widgets.noninteractive.weak_bg_fill = self.surface1;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.foreground);

        visuals.widgets.inactive.bg_fill = self.surface2;
        visuals.widgets.inactive.weak_bg_fill = self.surface2;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.foreground);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

        visuals.widgets.hovered.bg_fill = self.surface_hover;
        visuals.widgets.hovered.weak_bg_fill = self.surface_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border_accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.foreground);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

        visuals.widgets.active.bg_fill = self.surface_selected;
        visuals.widgets.active.weak_bg_fill = self.surface_selected;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5, self.border_focus);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.foreground);
        visuals.widgets.active.corner_radius = CornerRadius::same(6);

        visuals.widgets.open.bg_fill = self.surface2;
        visuals.widgets.open.weak_bg_fill = self.surface2;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.border_accent);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.foreground);
        visuals.widgets.open.corner_radius = CornerRadius::same(6);

        ctx.set_visuals(visuals);
    }
}
