//! Exact semantic `Palette` tokens and `egui::Style` matching desktop TPUI
//! (`native/tpui/src/theme.rs`).

use crate::fonts::{Weight, mono_font, ui_font};
use egui::{Color32, CornerRadius, Margin, Stroke, TextStyle, Visuals};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::Light => Palette::light(),
            Self::Dark => Palette::paseo_dark(),
        }
    }
}

const fn premul(c: u8, a: u8) -> u8 {
    ((c as u16 * a as u16 + 127) / 255) as u8
}

const fn rgba_translucent(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(premul(r, a), premul(g, a), premul(b, a), a)
}

/// 10 deterministic project/workspace identity colors matching desktop `native/tpui/src/theme.rs`.
pub const IDENTITY_SQUARE_FILLS: [Color32; 10] = [
    Color32::from_rgb(0x7A, 0x6A, 0xA8), // violet
    Color32::from_rgb(0x3D, 0x7E, 0xA6), // sky
    Color32::from_rgb(0x38, 0x80, 0x68), // emerald
    Color32::from_rgb(0xA4, 0x67, 0x3A), // orange
    Color32::from_rgb(0xB0, 0x5C, 0x80), // pink
    Color32::from_rgb(0x6A, 0x70, 0xB8), // indigo
    Color32::from_rgb(0x36, 0x80, 0x80), // teal
    Color32::from_rgb(0xB0, 0x62, 0x60), // red
    Color32::from_rgb(0x8F, 0x78, 0x38), // amber
    Color32::from_rgb(0x51, 0x79, 0xB0), // blue
];

pub fn identity_color(key: &str) -> Color32 {
    let mut hash: u32 = 2166136261;
    for b in key.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(16777619);
    }
    IDENTITY_SQUARE_FILLS[(hash as usize) % IDENTITY_SQUARE_FILLS.len()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub surface0: Color32,
    pub surface_sidebar: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub surface4: Color32,
    pub surface_hover: Color32,
    pub surface_selected: Color32,
    pub surface_sidebar_hover: Color32,
    pub surface_sidebar_selected: Color32,
    pub border: Color32,
    pub border_accent: Color32,
    pub border_focus: Color32,
    pub tree_guide: Color32,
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
    pub diff_add_text: Color32,
    pub diff_del_text: Color32,
    pub diff_add_bg: Color32,
    pub diff_del_bg: Color32,
    // Syntax highlight accents tuned for Light and Paseo Dark
    pub syn_keyword: Color32,
    pub syn_string: Color32,
    pub syn_comment: Color32,
    pub syn_type: Color32,
    pub syn_number: Color32,
    pub syn_fn: Color32,
}

impl Palette {
    /// Exact Paseo Light palette from `native/tpui/src/theme.rs`.
    pub const fn light() -> Self {
        Self {
            dark: false,
            surface0: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_sidebar: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            surface1: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            surface2: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            surface3: Color32::from_rgb(0xE4, 0xE4, 0xE7),
            surface4: Color32::from_rgb(0xD4, 0xD4, 0xD8),
            surface_hover: Color32::from_rgb(0xF3, 0xF3, 0xF3),
            surface_selected: Color32::from_rgb(0xE9, 0xE9, 0xE9),
            surface_sidebar_hover: Color32::from_rgb(0xE5, 0xE5, 0xE6),
            surface_sidebar_selected: Color32::from_rgb(0xD4, 0xD4, 0xD5),
            border: rgba_translucent(0x1A, 0x1A, 0x1E, 22),
            border_accent: rgba_translucent(0x1A, 0x1A, 0x1E, 36),
            border_focus: rgba_translucent(0x1A, 0x1A, 0x1E, 68),
            tree_guide: rgba_translucent(0x1A, 0x1A, 0x1E, 48),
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
            diff_add_text: Color32::from_rgb(0x15, 0x80, 0x3D),
            diff_del_text: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            diff_add_bg: Color32::from_rgba_premultiplied(5, 18, 7, 28),
            diff_del_bg: Color32::from_rgba_premultiplied(23, 8, 7, 24),
            syn_keyword: Color32::from_rgb(0xCF, 0x22, 0x2E),
            syn_string: Color32::from_rgb(0x0A, 0x30, 0x69),
            syn_comment: Color32::from_rgb(0x6E, 0x77, 0x81),
            syn_type: Color32::from_rgb(0x95, 0x38, 0x00),
            syn_number: Color32::from_rgb(0x05, 0x50, 0xAE),
            syn_fn: Color32::from_rgb(0x66, 0x39, 0xBA),
        }
    }

    /// Exact Paseo Dark palette from `native/tpui/src/theme.rs`.
    pub const fn paseo_dark() -> Self {
        Self {
            dark: true,
            surface0: Color32::from_rgb(0x18, 0x1B, 0x1A),
            surface_sidebar: Color32::from_rgb(0x14, 0x17, 0x16),
            surface1: Color32::from_rgb(0x1E, 0x21, 0x20),
            surface2: Color32::from_rgb(0x27, 0x2A, 0x29),
            surface3: Color32::from_rgb(0x43, 0x46, 0x45),
            surface4: Color32::from_rgb(0x59, 0x5B, 0x5B),
            surface_hover: Color32::from_rgb(0x22, 0x24, 0x23),
            surface_selected: Color32::from_rgb(0x2B, 0x2D, 0x2C),
            surface_sidebar_hover: Color32::from_rgb(0x1F, 0x21, 0x20),
            surface_sidebar_selected: Color32::from_rgb(0x28, 0x2A, 0x29),
            border: rgba_translucent(0xFA, 0xFA, 0xFA, 18),
            border_accent: rgba_translucent(0xFA, 0xFA, 0xFA, 30),
            border_focus: rgba_translucent(0xFA, 0xFA, 0xFA, 56),
            tree_guide: rgba_translucent(0xFA, 0xFA, 0xFA, 28),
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
            diff_add_text: Color32::from_rgb(0x4A, 0xDE, 0x80),
            diff_del_text: Color32::from_rgb(0xF8, 0x71, 0x71),
            diff_add_bg: Color32::from_rgba_premultiplied(7, 24, 10, 38),
            diff_del_bg: Color32::from_rgba_premultiplied(27, 9, 8, 28),
            syn_keyword: Color32::from_rgb(0xFF, 0x7B, 0x72),
            syn_string: Color32::from_rgb(0xA5, 0xD6, 0xFF),
            syn_comment: Color32::from_rgb(0x8B, 0x94, 0x9E),
            syn_type: Color32::from_rgb(0xFF, 0xA6, 0x57),
            syn_number: Color32::from_rgb(0x79, 0xC0, 0xFF),
            syn_fn: Color32::from_rgb(0xD2, 0xA8, 0xFF),
        }
    }

    /// Subtle tinted hover fill on surfaces.
    pub fn hover_fill(self) -> Color32 {
        self.foreground.gamma_multiply(if self.dark { 0.06 } else { 0.05 })
    }

    /// Subtle neutral button/disc fill.
    pub fn neutral_fill(self) -> Color32 {
        self.foreground.gamma_multiply(if self.dark { 0.11 } else { 0.08 })
    }

    /// Soft badge background tinted by `tone`.
    pub fn badge_fill(self, tone: Color32) -> Color32 {
        tone.gamma_multiply(if self.dark { 0.18 } else { 0.13 })
    }

    pub fn apply_visuals(self, ctx: &egui::Context) {
        ctx.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });

        ctx.all_styles_mut(|style| {
            let mut v = if self.dark {
                Visuals::dark()
            } else {
                Visuals::light()
            };

            v.panel_fill = self.surface0;
            v.window_fill = self.surface1;
            v.extreme_bg_color = self.surface0;
            v.faint_bg_color = self.surface1;
            v.override_text_color = Some(self.foreground);
            v.hyperlink_color = if self.dark { self.accent_bright } else { self.accent };
            v.warn_fg_color = self.status_warning;
            v.error_fg_color = self.status_danger;

            v.window_stroke = Stroke::new(1.0, self.surface1.blend(self.border_accent));
            v.window_corner_radius = CornerRadius::same(10);
            v.menu_corner_radius = CornerRadius::same(8);
            let shadow = egui::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(if self.dark { 110 } else { 32 }),
            };
            v.window_shadow = shadow;
            v.popup_shadow = shadow;

            v.selection.bg_fill = self.accent.gamma_multiply(if self.dark { 0.40 } else { 0.22 });
            v.selection.stroke = Stroke::new(1.0, self.foreground);
            v.text_cursor.stroke = Stroke::new(1.5, self.foreground);

            v.widgets.noninteractive.bg_fill = self.surface0;
            v.widgets.noninteractive.weak_bg_fill = self.surface1;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.foreground);
            v.widgets.noninteractive.corner_radius = CornerRadius::same(6);

            v.widgets.inactive.bg_fill = self.surface1;
            v.widgets.inactive.weak_bg_fill = self.surface1;
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border);
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, self.foreground);
            v.widgets.inactive.corner_radius = CornerRadius::same(6);

            v.widgets.hovered.bg_fill = self.surface2;
            v.widgets.hovered.weak_bg_fill = self.surface_hover;
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border_accent);
            v.widgets.hovered.fg_stroke = Stroke::new(1.0, self.foreground);
            v.widgets.hovered.corner_radius = CornerRadius::same(6);

            v.widgets.active.bg_fill = self.surface3;
            v.widgets.active.weak_bg_fill = self.surface_selected;
            v.widgets.active.bg_stroke = Stroke::new(1.0, self.border_focus);
            v.widgets.active.fg_stroke = Stroke::new(1.0, self.foreground);
            v.widgets.active.corner_radius = CornerRadius::same(6);

            v.widgets.open.bg_fill = self.surface2;
            v.widgets.open.weak_bg_fill = self.surface2;
            v.widgets.open.bg_stroke = Stroke::new(1.0, self.border_accent);
            v.widgets.open.fg_stroke = Stroke::new(1.0, self.foreground);
            v.widgets.open.corner_radius = CornerRadius::same(6);

            style.visuals = v;

            // Match desktop TPUI typography hierarchy (13px body, 11px muted metadata, 12px mono).
            style.text_styles.insert(TextStyle::Body, ui_font(Weight::Regular, 13.0));
            style.text_styles.insert(TextStyle::Button, ui_font(Weight::Medium, 12.5));
            style.text_styles.insert(TextStyle::Small, ui_font(Weight::Regular, 11.0));
            style.text_styles.insert(TextStyle::Heading, ui_font(Weight::SemiBold, 16.0));
            style.text_styles.insert(TextStyle::Monospace, mono_font(12.0));

            style.spacing.item_spacing = egui::vec2(6.0, 6.0);
            style.spacing.button_padding = egui::vec2(9.0, 5.0);
            style.spacing.menu_margin = Margin::same(4);

            // Thin floating translucent scrollbars matching desktop `native/tpui/src/theme.rs`.
            style.spacing.scroll = egui::style::ScrollStyle {
                floating_allocated_width: 0.0,
                bar_outer_margin: 3.0,
                foreground_color: true,
                dormant_background_opacity: 0.0,
                active_background_opacity: 0.0,
                interact_background_opacity: 0.0,
                dormant_handle_opacity: 0.18,
                active_handle_opacity: 0.30,
                interact_handle_opacity: 0.40,
                ..egui::style::ScrollStyle::thin()
            };

            style.interaction.tooltip_delay = 0.25;
            style.interaction.selectable_labels = false;
            // Instant hover/focus transitions: avoids 5+ trailing animation repaints per mouseover.
            style.animation_time = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_light_theme_with_desktop_palette_tokens() {
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
        let light = ThemeMode::Light.palette();
        assert!(!light.dark);
        assert_eq!(light.surface0, Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(light.surface_sidebar, Color32::from_rgb(0xF4, 0xF4, 0xF5));
        assert_eq!(light.accent, Color32::from_rgb(0x20, 0x74, 0x4A));

        let dark = ThemeMode::Dark.palette();
        assert!(dark.dark);
        assert_eq!(dark.surface0, Color32::from_rgb(0x18, 0x1B, 0x1A));
        assert_eq!(dark.surface_sidebar, Color32::from_rgb(0x14, 0x17, 0x16));
    }

    #[test]
    fn identity_color_is_deterministic() {
        assert_eq!(identity_color("checkout"), identity_color("checkout"));
        assert!(IDENTITY_SQUARE_FILLS.contains(&identity_color("shipping")));
    }
}
