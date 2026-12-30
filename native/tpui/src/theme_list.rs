//! The themes in the groups that every picker lists them in.
use crate::plugin_aot::AotPluginTheme;
use crate::theme::{Palette, ThemeKind};

/// A heading in the pickers. [`ThemeKind::group`] puts the built-in themes under one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeGroup {
    Light,
    Dark,
    Retro,
    Accessibility,
    Plugins,
}

impl ThemeGroup {
    pub const ALL: [Self; 5] = [Self::Light, Self::Dark, Self::Retro, Self::Accessibility, Self::Plugins];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Retro => "Retro",
            Self::Accessibility => "Accessibility",
            Self::Plugins => "Plugins",
        }
    }
}

/// A theme of the app, or the ID of one of a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Builtin(ThemeKind),
    Plugin(String),
}

/// A theme that a picker can list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemeRef<'a> {
    Builtin(ThemeKind),
    Plugin(&'a AotPluginTheme),
}

impl<'a> ThemeRef<'a> {
    pub fn name(self) -> &'a str {
        match self {
            Self::Builtin(kind) => kind.name(),
            Self::Plugin(theme) => &theme.name,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Builtin(kind) => Palette::for_theme(kind),
            Self::Plugin(theme) => Palette::from_plugin_theme(theme),
        }
    }

    pub fn choice(self) -> ThemeChoice {
        match self {
            Self::Builtin(kind) => ThemeChoice::Builtin(kind),
            Self::Plugin(theme) => ThemeChoice::Plugin(theme.id.clone()),
        }
    }

    /// What tells the theme from the others in a list.
    pub fn key(self) -> (Option<ThemeKind>, &'a str) {
        match self {
            Self::Builtin(kind) => (Some(kind), ""),
            Self::Plugin(theme) => (None, &theme.id),
        }
    }
}

/// Every theme under its group, without the empty groups. Auto comes first and has none.
pub fn sections<'a>(
    plugins: impl IntoIterator<Item = &'a AotPluginTheme>,
) -> Vec<(Option<ThemeGroup>, Vec<ThemeRef<'a>>)> {
    let mut sections: Vec<_> = std::iter::once(None)
        .chain(ThemeGroup::ALL.map(Some))
        .map(|group| {
            let themes = ThemeKind::ALL.into_iter().filter(|kind| kind.group() == group);
            (group, themes.map(ThemeRef::Builtin).collect::<Vec<_>>())
        })
        .collect();
    if let Some((_, themes)) = sections.iter_mut().find(|(group, _)| *group == Some(ThemeGroup::Plugins)) {
        themes.extend(plugins.into_iter().map(ThemeRef::Plugin));
    }
    sections.retain(|(_, themes)| !themes.is_empty());
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_listed_once_in_the_order_of_all() {
        let sections = sections([]);
        assert_eq!(sections[0], (None, vec![ThemeRef::Builtin(ThemeKind::Auto)]));
        let mut count = 0;
        for (group, themes) in &sections {
            assert!(!themes.is_empty(), "{group:?} is an empty heading");
            let places: Vec<_> = themes
                .iter()
                .map(|theme| {
                    let ThemeRef::Builtin(kind) = *theme else { panic!("{theme:?} is not built in") };
                    assert_eq!(kind.group(), *group);
                    ThemeKind::ALL.iter().position(|other| *other == kind).expect("in ALL")
                })
                .collect();
            assert!(places.is_sorted(), "{group:?}: {themes:?}");
            count += places.len();
        }
        assert_eq!(count, ThemeKind::ALL.len());
        assert!(sections.iter().all(|(group, _)| *group != Some(ThemeGroup::Plugins)));
    }

    #[test]
    fn a_theme_in_light_or_dark_looks_like_it() {
        for kind in ThemeKind::ALL {
            match kind.group() {
                Some(ThemeGroup::Light) => assert!(!kind.is_dark(), "{kind:?}"),
                Some(ThemeGroup::Dark) => assert!(kind.is_dark(), "{kind:?}"),
                _ => {}
            }
        }
    }

    #[test]
    fn plugin_themes_stand_last_under_their_own_heading() {
        let plugins = ["one", "two"].map(|id| AotPluginTheme { id: id.into(), ..Default::default() });
        let sections = sections(&plugins);
        let (group, themes) = sections.last().unwrap();
        assert_eq!(*group, Some(ThemeGroup::Plugins));
        assert_eq!(themes.iter().map(|theme| theme.key().1).collect::<Vec<_>>(), ["one", "two"]);
    }
}
