//! The colours of the web, taken from the theme.

use crate::spydr::Role;
use crate::theme::Palette;
use crate::ui::agent_graph::atlas;
use egui::Color32;

/// How strong the tint behind a label of the same colour is.
pub const PILL: f32 = 0.16;

#[derive(Clone, Copy)]
pub struct Look {
    pub p: Palette,
    pub silk: Color32,
    pub done: Color32,
    pub failed: Color32,
    pub asks: Color32,
    pub waiting: Color32,
    /// The middle of a bright light.
    pub core: Color32,
    roles: [Color32; Role::ALL.len()],
}

impl Look {
    pub fn new(p: Palette) -> Self {
        // The theme has a violet and a blue. The other roles get hues that lie apart from these and
        // from the colours of the states.
        let role = |role| match (role, p.dark) {
            (Role::Decomposer, _) => p.dot_rate_limit,
            (Role::Worker, _) => p.dot_running,
            (Role::Synthesizer, true) => Color32::from_rgb(247, 124, 200),
            (Role::Synthesizer, false) => Color32::from_rgb(190, 24, 120),
            (Role::Reviewer, true) => Color32::from_rgb(58, 219, 200),
            (Role::Reviewer, false) => Color32::from_rgb(0, 122, 104),
            (Role::Aggregator, true) => Color32::from_rgb(190, 226, 84),
            (Role::Aggregator, false) => Color32::from_rgb(70, 118, 0),
        };
        Self {
            p,
            silk: p.foreground_muted.lerp_to_gamma(p.accent_bright, 0.25),
            done: p.dot_success,
            failed: p.dot_danger,
            asks: p.dot_warning,
            waiting: p.foreground_extra_muted,
            core: if p.dark { Color32::WHITE } else { p.foreground },
            roles: Role::ALL.map(role),
        }
    }

    /// The colour of a role: of its spiders, and of the task they are at.
    pub const fn role(&self, role: Role) -> Color32 {
        self.roles[role as usize]
    }

    /// `color` for a label or an icon on a panel or on its own tint.
    pub fn text(&self, color: Color32) -> Color32 {
        self.p.status_text(color, self.p.surface1.blend(color.gamma_multiply(PILL)))
    }

    /// `color` as light. On a light theme nothing can be brighter than what is behind it, so there
    /// it stains like ink.
    pub fn light(&self, color: Color32, strength: f32) -> Color32 {
        if self.p.dark { atlas::light(color, strength) } else { color.gamma_multiply(strength.clamp(0.0, 1.0)) }
    }

    /// `color` as a wide mist, as faint for a pale accent as for a deep one.
    pub fn mist(&self, color: Color32, strength: f32) -> Color32 {
        let brightest = color.r().max(color.g()).max(color.b()).max(1);
        self.light(color, if self.p.dark { strength * 100.0 / f32::from(brightest) } else { strength * 0.4 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_aot::AotPluginTheme;
    use crate::theme::{ThemeKind, contrast};

    /// The built-in themes, and a grey one of a plugin with a dark accent.
    fn palettes() -> Vec<(&'static str, Palette)> {
        let colors = [("background", "#d4d0c8"), ("raised", "#d4d0c8"), ("accent", "#0a246a"), ("foreground", "#000000")];
        let plugin = AotPluginTheme {
            appearance: "light".into(),
            colors: colors.map(|(key, value)| (key.to_owned(), value.to_owned())).into_iter().collect(),
            ..Default::default()
        };
        let built_in = ThemeKind::ALL.map(|kind| (kind.name(), Palette::for_theme_resolved(kind, false)));
        built_in.into_iter().chain([("plugin", Palette::from_plugin_theme(&plugin))]).collect()
    }

    #[test]
    fn labels_are_readable_and_lights_show_in_every_theme() {
        for (name, p) in palettes() {
            let look = Look::new(p);
            let states = [look.done, look.failed, look.asks, look.waiting];
            for color in Role::ALL.map(|role| look.role(role)).into_iter().chain(states) {
                let pill = p.surface1.blend(color.gamma_multiply(PILL));
                let ratio = contrast(look.text(color), pill);
                assert!(ratio >= 4.5, "{name} {color:?}: {ratio}");
                let ratio = contrast(p.surface0.blend(look.light(color, 0.5)), p.surface0);
                assert!(ratio >= 1.3, "{name} {color:?}: a light has {ratio}");
            }
        }
    }

    #[test]
    fn colours_that_mean_something_else_differ_in_every_theme() {
        for (name, p) in palettes() {
            let look = Look::new(p);
            let mut colors = Role::ALL.map(|role| look.role(role)).to_vec();
            colors.extend([look.done, look.failed, look.asks, look.waiting]);
            for (i, a) in colors.iter().enumerate() {
                for b in &colors[i + 1..] {
                    let apart = a.to_array().into_iter().zip(b.to_array()).map(|(a, b)| a.abs_diff(b)).max();
                    assert!(apart >= Some(32), "{name}: {a:?} and {b:?}");
                }
            }
        }
    }
}
