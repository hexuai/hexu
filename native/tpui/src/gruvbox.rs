//! Gruvbox Dark and Light with the medium contrast backgrounds, in the colors of
//! <https://github.com/morhetz/gruvbox> (`colors/gruvbox.vim`, MIT/X11).
//!
//! Text colors have a contrast of at least 4.5 on the page, cards, the sidebar and chips. An official
//! color that falls short is moved toward `light0` in the dark theme and toward black in the light one,
//! and has `_TEXT` in its name. Other dots and fills keep the official color.

use crate::highlight::Token;
use crate::theme::{Palette, TerminalPalette, ThemeKind, rgba_translucent};
use egui::Color32;

const DARK0_HARD: Color32 = Color32::from_rgb(0x1D, 0x20, 0x21);
const DARK0: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
const DARK0_SOFT: Color32 = Color32::from_rgb(0x32, 0x30, 0x2F);
const DARK1: Color32 = Color32::from_rgb(0x3C, 0x38, 0x36);
const DARK2: Color32 = Color32::from_rgb(0x50, 0x49, 0x45);
const DARK3: Color32 = Color32::from_rgb(0x66, 0x5C, 0x54);
const DARK4: Color32 = Color32::from_rgb(0x7C, 0x6F, 0x64);
const GRAY: Color32 = Color32::from_rgb(0x92, 0x83, 0x74);
const LIGHT0_HARD: Color32 = Color32::from_rgb(0xF9, 0xF5, 0xD7);
const LIGHT0: Color32 = Color32::from_rgb(0xFB, 0xF1, 0xC7);
const LIGHT0_SOFT: Color32 = Color32::from_rgb(0xF2, 0xE5, 0xBC);
const LIGHT1: Color32 = Color32::from_rgb(0xEB, 0xDB, 0xB2);
const LIGHT2: Color32 = Color32::from_rgb(0xD5, 0xC4, 0xA1);
const LIGHT3: Color32 = Color32::from_rgb(0xBD, 0xAE, 0x93);

const BRIGHT_RED: Color32 = Color32::from_rgb(0xFB, 0x49, 0x34);
const BRIGHT_GREEN: Color32 = Color32::from_rgb(0xB8, 0xBB, 0x26);
const BRIGHT_YELLOW: Color32 = Color32::from_rgb(0xFA, 0xBD, 0x2F);
const BRIGHT_BLUE: Color32 = Color32::from_rgb(0x83, 0xA5, 0x98);
const BRIGHT_PURPLE: Color32 = Color32::from_rgb(0xD3, 0x86, 0x9B);
const BRIGHT_AQUA: Color32 = Color32::from_rgb(0x8E, 0xC0, 0x7C);
pub const BRIGHT_ORANGE: Color32 = Color32::from_rgb(0xFE, 0x80, 0x19);
const NEUTRAL_RED: Color32 = Color32::from_rgb(0xCC, 0x24, 0x1D);
const NEUTRAL_GREEN: Color32 = Color32::from_rgb(0x98, 0x97, 0x1A);
const NEUTRAL_YELLOW: Color32 = Color32::from_rgb(0xD7, 0x99, 0x21);
const NEUTRAL_BLUE: Color32 = Color32::from_rgb(0x45, 0x85, 0x88);
const NEUTRAL_PURPLE: Color32 = Color32::from_rgb(0xB1, 0x62, 0x86);
const NEUTRAL_AQUA: Color32 = Color32::from_rgb(0x68, 0x9D, 0x6A);
const FADED_RED: Color32 = Color32::from_rgb(0x9D, 0x00, 0x06);
const FADED_GREEN: Color32 = Color32::from_rgb(0x79, 0x74, 0x0E);
const FADED_YELLOW: Color32 = Color32::from_rgb(0xB5, 0x76, 0x14);
const FADED_BLUE: Color32 = Color32::from_rgb(0x07, 0x66, 0x78);
const FADED_PURPLE: Color32 = Color32::from_rgb(0x8F, 0x3F, 0x71);
const FADED_AQUA: Color32 = Color32::from_rgb(0x42, 0x7B, 0x58);
pub const FADED_ORANGE: Color32 = Color32::from_rgb(0xAF, 0x3A, 0x03);

const BRIGHT_RED_TEXT: Color32 = Color32::from_rgb(0xFB, 0x7D, 0x62);
const BRIGHT_BLUE_TEXT: Color32 = Color32::from_rgb(0x89, 0xA9, 0x9A);
const BRIGHT_PURPLE_TEXT: Color32 = Color32::from_rgb(0xD6, 0x8E, 0x9E);
const FADED_GREEN_TEXT: Color32 = Color32::from_rgb(0x67, 0x63, 0x0C);
const FADED_YELLOW_TEXT: Color32 = Color32::from_rgb(0x86, 0x57, 0x0F);
const FADED_AQUA_TEXT: Color32 = Color32::from_rgb(0x39, 0x6B, 0x4D);

/// The accent is blue, as in the VS Code port: orange and yellow would read as a failure or a warning.
pub const fn dark(base: Palette) -> Palette {
    Palette {
        swatch: ThemeKind::GruvboxDark.swatch(),
        surface0: DARK0,
        surface_sidebar: DARK0_HARD,
        surface1: DARK0_SOFT,
        surface2: DARK1,
        surface3: DARK2,
        surface4: DARK3,
        // Halfway between a card and a chip.
        surface_hover: Color32::from_rgb(0x37, 0x34, 0x32),
        surface_selected: DARK1,
        surface_sidebar_hover: DARK0_SOFT,
        surface_sidebar_selected: DARK1,
        border: rgba_translucent(0xEB, 0xDB, 0xB2, 24),
        border_accent: rgba_translucent(0xEB, 0xDB, 0xB2, 42),
        border_focus: GRAY,
        tree_guide: rgba_translucent(0xEB, 0xDB, 0xB2, 32),
        foreground: LIGHT1,
        foreground_muted: LIGHT2,
        foreground_extra_muted: LIGHT3,
        accent: BRIGHT_BLUE,
        accent_hover: Color32::from_rgb(0x9B, 0xB8, 0xAC),
        accent_bright: BRIGHT_BLUE_TEXT,
        accent_foreground: DARK0,
        destructive: NEUTRAL_RED,
        status_success: BRIGHT_GREEN,
        status_danger: BRIGHT_RED_TEXT,
        status_warning: BRIGHT_YELLOW,
        status_merged: BRIGHT_PURPLE_TEXT,
        dot_running: BRIGHT_BLUE_TEXT,
        dot_warning: BRIGHT_YELLOW,
        dot_rate_limit: BRIGHT_PURPLE,
        dot_danger: BRIGHT_RED,
        dot_success: BRIGHT_GREEN,
        dot_idle: DARK4,
        diff_add_text: BRIGHT_GREEN,
        diff_del_text: BRIGHT_RED_TEXT,
        diff_add_bg: rgba_translucent(0xB8, 0xBB, 0x26, 34),
        diff_del_bg: rgba_translucent(0xFB, 0x49, 0x34, 34),
        ..base
    }
}

/// Warm paper: cards are the lightest sheet, the sidebar and chips are darker ones.
pub const fn light(base: Palette) -> Palette {
    Palette {
        swatch: ThemeKind::GruvboxLight.swatch(),
        surface0: LIGHT0,
        surface_sidebar: LIGHT0_SOFT,
        surface1: LIGHT0_HARD,
        surface2: LIGHT1,
        surface3: LIGHT2,
        surface4: LIGHT3,
        surface_hover: LIGHT0_SOFT,
        surface_selected: LIGHT1,
        surface_sidebar_hover: LIGHT1,
        // Halfway between `light1` and `light2`, on which quiet text would be too faint.
        surface_sidebar_selected: Color32::from_rgb(0xE0, 0xD0, 0xAA),
        border: rgba_translucent(0x3C, 0x38, 0x36, 32),
        border_accent: rgba_translucent(0x3C, 0x38, 0x36, 54),
        border_focus: DARK4,
        tree_guide: rgba_translucent(0x3C, 0x38, 0x36, 52),
        foreground: DARK1,
        foreground_muted: DARK2,
        foreground_extra_muted: DARK3,
        accent: FADED_BLUE,
        accent_hover: Color32::from_rgb(0x05, 0x52, 0x60),
        accent_bright: FADED_BLUE,
        accent_foreground: LIGHT0,
        destructive: NEUTRAL_RED,
        status_success: FADED_GREEN_TEXT,
        status_danger: FADED_RED,
        status_warning: FADED_YELLOW_TEXT,
        status_merged: FADED_PURPLE,
        dot_running: FADED_BLUE,
        dot_warning: FADED_YELLOW,
        dot_rate_limit: FADED_PURPLE,
        dot_danger: NEUTRAL_RED,
        // The official green is too close to the yellow for the roles that Spydr mixes from the two.
        dot_success: FADED_GREEN_TEXT,
        dot_idle: GRAY,
        diff_add_text: FADED_GREEN_TEXT,
        diff_del_text: FADED_RED,
        diff_add_bg: rgba_translucent(0x98, 0x97, 0x1A, 52),
        diff_del_bg: rgba_translucent(0xCC, 0x24, 0x1D, 30),
        ..base
    }
}

/// The official light terminal, with the colors that `gruvbox.vim` gives to a terminal in Neovim.
pub const fn light_terminal() -> TerminalPalette {
    TerminalPalette {
        dark: false,
        background: LIGHT0,
        foreground: DARK1,
        cursor: DARK1,
        cursor_unfocused: GRAY,
        selection: rgba_translucent(0x3C, 0x38, 0x36, 48),
        ansi: [
            LIGHT0,
            NEUTRAL_RED,
            NEUTRAL_GREEN,
            NEUTRAL_YELLOW,
            NEUTRAL_BLUE,
            NEUTRAL_PURPLE,
            NEUTRAL_AQUA,
            DARK4,
            GRAY,
            FADED_RED,
            FADED_GREEN,
            FADED_YELLOW,
            FADED_BLUE,
            FADED_PURPLE,
            FADED_AQUA,
            DARK1,
        ],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Dark,
    Light,
}

/// The side of Gruvbox that `p` belongs to. It reads only `dark` and `foreground`, which the caches of
/// highlighted code have in their keys. A plugin theme with the text of Gruvbox gets its code colors too.
pub const fn text_of(p: &Palette) -> Option<Side> {
    const fn is_same(a: Color32, b: Color32) -> bool {
        let ([r, g, b, _], [r2, g2, b2, _]) = (a.to_array(), b.to_array());
        r == r2 && g == g2 && b == b2
    }
    if p.dark && is_same(p.foreground, LIGHT1) {
        Some(Side::Dark)
    } else if !p.dark && is_same(p.foreground, DARK1) {
        Some(Side::Light)
    } else {
        None
    }
}

impl Side {
    /// The color `gruvbox.vim` gives to `token`. Functions, bold green there, are aqua to differ from
    /// strings. `None` for tokens that have the palette's own colors.
    pub const fn syntax(self, token: Token) -> Option<Color32> {
        let (dark, light) = match token {
            Token::Plain | Token::Comment | Token::Added | Token::Removed => return None,
            Token::Keyword => (BRIGHT_RED_TEXT, FADED_RED),
            Token::Text => (BRIGHT_GREEN, FADED_GREEN_TEXT),
            Token::Constant => (BRIGHT_PURPLE_TEXT, FADED_PURPLE),
            Token::Function => (BRIGHT_AQUA, FADED_AQUA_TEXT),
            Token::Class => (BRIGHT_YELLOW, FADED_YELLOW_TEXT),
            Token::Tag => (BRIGHT_BLUE_TEXT, FADED_BLUE),
        };
        Some(match self {
            Self::Dark => dark,
            Self::Light => light,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TerminalTheme;
    use crate::theme::contrast;
    use std::collections::HashSet;

    const BOTH: [ThemeKind; 2] = [ThemeKind::GruvboxDark, ThemeKind::GruvboxLight];

    #[test]
    fn names_reach_the_right_side() {
        for (name, kind) in [
            ("gruvbox", ThemeKind::GruvboxDark),
            ("gruvbox-dark", ThemeKind::GruvboxDark),
            ("Gruvbox Dark", ThemeKind::GruvboxDark),
            ("gruvbox-light", ThemeKind::GruvboxLight),
            ("Gruvbox Light", ThemeKind::GruvboxLight),
        ] {
            assert_eq!(ThemeKind::from_name(name), Some(kind), "{name}");
        }
        for name in ["gruvbox", "gruvbox-dark", "gruvboxDark"] {
            assert_eq!(serde_json::from_value::<ThemeKind>(name.into()).unwrap(), ThemeKind::GruvboxDark, "{name}");
        }
        for name in ["gruvbox-light", "gruvboxLight"] {
            assert_eq!(serde_json::from_value::<ThemeKind>(name.into()).unwrap(), ThemeKind::GruvboxLight, "{name}");
        }
    }

    #[test]
    fn the_theme_shortcut_passes_both_sides() {
        assert_eq!(ThemeKind::GruvboxDark.next(), ThemeKind::GruvboxLight);
        let mut seen = HashSet::new();
        let mut kind = ThemeKind::Light;
        while seen.insert(kind) {
            kind = kind.next();
        }
        assert_eq!((kind, seen.len()), (ThemeKind::Light, ThemeKind::ALL.len()));
    }

    #[test]
    fn text_and_focus_rings_are_readable_on_every_surface() {
        for kind in BOTH {
            let p = Palette::for_theme(kind);
            for surface in [p.surface0, p.surface1, p.surface2, p.surface_sidebar, p.surface_hover, p.surface_selected] {
                let text = [p.foreground, p.foreground_muted, p.foreground_extra_muted, p.accent_bright];
                let status = [p.status_success, p.status_danger, p.status_warning, p.status_merged];
                for color in text.into_iter().chain(status).chain(Token::ALL.map(|token| token.color(&p))) {
                    let ratio = contrast(color, surface);
                    assert!(ratio >= 4.5, "{kind:?} {color:?} on {surface:?}: {ratio}");
                }
                let ring = contrast(p.border_focus, surface);
                assert!(ring >= 3.0, "{kind:?} ring on {surface:?}: {ring}");
            }
        }
    }

    #[test]
    fn code_has_the_hues_of_gruvbox_and_other_themes_keep_theirs() {
        for kind in ThemeKind::ALL {
            let p = Palette::for_theme(kind);
            assert_eq!(text_of(&p).is_some(), BOTH.contains(&kind), "{kind:?}");
        }
        for kind in BOTH {
            let p = Palette::for_theme(kind);
            let code = [Token::Keyword, Token::Text, Token::Constant, Token::Function, Token::Class, Token::Tag];
            let inks: HashSet<_> = code.iter().map(|token| token.color(&p)).collect();
            assert_eq!(inks.len(), code.len(), "{kind:?}");
        }
        assert_eq!(Token::Text.color(&Palette::for_theme(ThemeKind::GruvboxDark)), BRIGHT_GREEN);
    }

    #[test]
    fn a_terminal_that_matches_the_app_has_the_colors_of_the_gruvbox_terminal() {
        for (kind, preset) in BOTH.into_iter().zip([TerminalTheme::GruvboxDark, TerminalTheme::GruvboxLight]) {
            let app = Palette::for_theme(kind);
            let matched = TerminalPalette::resolve(TerminalTheme::MatchApp, &app);
            let own = TerminalPalette::resolve(preset, &app);
            assert_eq!(
                (matched.dark, matched.background, matched.foreground, matched.cursor, matched.ansi),
                (own.dark, own.background, own.foreground, own.cursor, own.ansi),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_light_side_is_warm_paper() {
        let p = Palette::for_theme(ThemeKind::GruvboxLight);
        for sheet in [p.surface0, p.surface1, p.surface2, p.surface3, p.surface_sidebar] {
            assert!(sheet.r() >= sheet.g() && sheet.b() + 30 <= sheet.r(), "{sheet:?}");
        }
    }
}
