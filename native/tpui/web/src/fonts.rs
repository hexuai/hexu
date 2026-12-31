//! Desktop-parity typography: Inter Variable (400/500/600/700, tabular figures, display opsz)
//! and JetBrains Mono for code, diffs, and terminal output.

use egui::epaint::text::VariationCoords;
use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::{Arc, LazyLock};

const INTER_VARIABLE: &[u8] = include_bytes!("../assets/fonts/InterVariable.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMonoNL-Regular.ttf");

/// Inter display optical size matching desktop `fastframe-fonts`.
const INTER_OPSZ: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl Weight {
    const ALL: [Self; 4] = [Self::Regular, Self::Medium, Self::SemiBold, Self::Bold];

    const fn value(self) -> f32 {
        match self {
            Self::Regular => 400.0,
            Self::Medium => 500.0,
            Self::SemiBold => 600.0,
            Self::Bold => 700.0,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Regular => "inter",
            Self::Medium => "inter-medium",
            Self::SemiBold => "inter-semibold",
            Self::Bold => "inter-bold",
        }
    }

    /// Cached `FontFamily` handle for this weight (zero allocation on hot paths).
    pub fn family(self) -> FontFamily {
        static FAMILIES: LazyLock<[FontFamily; 4]> = LazyLock::new(|| {
            Weight::ALL.map(|weight| match weight {
                Weight::Regular => FontFamily::Proportional,
                other => FontFamily::Name(other.name().into()),
            })
        });
        let idx = match self {
            Self::Regular => 0,
            Self::Medium => 1,
            Self::SemiBold => 2,
            Self::Bold => 3,
        };
        FAMILIES[idx].clone()
    }

    pub fn font_id(self, size: f32) -> FontId {
        FontId::new(size, self.family())
    }
}

pub fn ui_font(weight: Weight, size: f32) -> FontId {
    weight.font_id(size)
}

pub fn mono_font(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Builds `FontDefinitions` with Inter Variable (all four weights) and JetBrains Mono.
///
/// Leaves out `epaint_default_fonts` (Ubuntu-Light, Hack, NotoEmoji) to save ~340 KiB raw while
/// matching desktop TPUI typography; on the web `eframe` falls back to Canvas 2D for emoji/CJK.
pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();

    for weight in Weight::ALL {
        let mut data = FontData::from_static(INTER_VARIABLE);
        data.tweak.coords =
            VariationCoords::new([(b"wght", weight.value()), (b"opsz", INTER_OPSZ)]);
        fonts.font_data.insert(weight.name().to_owned(), Arc::new(data));
    }

    let mono_data = FontData::from_static(JETBRAINS_MONO);
    fonts
        .font_data
        .insert("jetbrains-mono".to_owned(), Arc::new(mono_data));

    fonts
        .families
        .insert(FontFamily::Proportional, vec![Weight::Regular.name().to_owned()]);
    for weight in [Weight::Medium, Weight::SemiBold, Weight::Bold] {
        fonts
            .families
            .insert(weight.family(), vec![weight.name().to_owned()]);
    }
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["jetbrains-mono".to_owned(), Weight::Regular.name().to_owned()],
    );

    fonts
}

/// Installs Inter + JetBrains Mono into `ctx` once.
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_all_inter_weights_and_jetbrains_mono() {
        let defs = build_font_definitions();
        assert!(defs.font_data.contains_key("inter"));
        assert!(defs.font_data.contains_key("inter-medium"));
        assert!(defs.font_data.contains_key("inter-semibold"));
        assert!(defs.font_data.contains_key("inter-bold"));
        assert!(defs.font_data.contains_key("jetbrains-mono"));
        assert_eq!(defs.families[&FontFamily::Proportional], vec!["inter"]);
        assert_eq!(defs.families[&FontFamily::Monospace][0], "jetbrains-mono");
        assert_eq!(Weight::Regular.family(), FontFamily::Proportional);
        assert_eq!(Weight::SemiBold.font_id(13.0).size, 13.0);
    }
}
