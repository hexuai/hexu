use crate::config::{
    AgentStepsLevel, AppConfig, BuiltinPluginUisConfig, CODE_FONT_RANGE, CONTENT_FONT_RANGE,
    ChatDisplay, ContentWidthPreset, DEFAULT_CODE_FONT_SIZE, DEFAULT_CONTENT_FONT_SIZE,
    DEFAULT_DAEMON_URL, DEFAULT_UI_FONT_SIZE, DensityPreset, PluginUiMode, SendBehavior,
    SendShortcut, SidebarSort, SidebarTrailing, UI_FONT_RANGE,
};
use crate::icons::Icon;
use crate::plugin_aot::{AotLoadStatus, AotPluginStatusView, AotPluginTheme, find_client_entry};
use crate::plugins::{PluginCatalogEntry, PluginListItem, PluginLogEntry};
use crate::session::{recall, remember};
use crate::state::home_relative;
use crate::theme::{Palette, ThemeKind, ui_font, ui_mono, ui_row};
use crate::ui::plugins::PAGE_WIDTH;
use crate::ui::processes::format_memory;
use crate::ui::widgets::{
    ButtonKind, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone, card,
    confirm_removal, hairline, hover_fill, menu_row, muted, page, page_header, paint_cached_text,
    paint_icon, paint_truncated_text, segmented_control, select, selected_fill,
    single_line_summary, text_field, text_tooltip, toggle_switch, wrapped_galley,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::Path;

const NAV_WIDTH: f32 = 184.0;
const NAV_ROW_HEIGHT: f32 = 32.0;
const NAV_GAP: f32 = 32.0;
/// Below this column width the section list moves above the settings.
const STACK_WIDTH: f32 = 620.0;
/// Below this row width a control moves under its label.
const STACK_ROW_WIDTH: f32 = 460.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum SettingsSection {
    #[default]
    Appearance,
    Typography,
    Chat,
    BetterPaseo,
    Sidebar,
    Plugins,
    Connection,
    Updates,
}

impl SettingsSection {
    const ALL: [Self; 8] = [
        Self::Appearance,
        Self::Typography,
        Self::Chat,
        Self::BetterPaseo,
        Self::Sidebar,
        Self::Plugins,
        Self::Connection,
        Self::Updates,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Typography => "Text and layout",
            Self::Chat => "Chat",
            Self::BetterPaseo => "Better Paseo",
            Self::Sidebar => "Sidebar",
            Self::Plugins => "Plugins",
            Self::Connection => "Connection",
            Self::Updates => "Updates",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::Appearance => Icon::Palette,
            Self::Typography => Icon::Type,
            Self::Chat => Icon::MessageSquare,
            Self::BetterPaseo => Icon::Sparkles,
            Self::Sidebar => Icon::PanelLeft,
            Self::Plugins => Icon::Blocks,
            Self::Connection => Icon::Plug,
            Self::Updates => Icon::CircleArrowUp,
        }
    }
}

#[derive(Clone, Debug)]
pub enum PluginAction {
    RefreshList,
    SetEnabled(String, bool),
    Reload(String),
    Remove(String),
    FetchLogs(String),
    FetchCatalog,
    CompileAot(String),
    CompileAllAot,
    LoadAot(String),
    UnloadAot(String),
    OpenAotScreen(String, String),
    ApplyPluginTheme(AotPluginTheme),
}

/// Read-only view of daemon plugin state passed into Settings → Plugins.
#[derive(Clone, Copy)]
pub struct PluginsView<'a> {
    pub plugins: &'a [PluginListItem],
    pub catalog: &'a [PluginCatalogEntry],
    pub logs: &'a HashMap<String, Vec<PluginLogEntry>>,
    pub aot_statuses: &'a [AotPluginStatusView],
    pub aot_themes: &'a [(String, AotPluginTheme)],
}

/// Actions emitted by `show_settings_screen` for the host shell to apply.
#[derive(Clone, Debug, Default)]
pub struct SettingsAction {
    pub theme_changed: Option<ThemeKind>,
    pub plugin_theme_changed: Option<AotPluginTheme>,
    pub reconnect: Option<(String, Option<String>)>,
    pub config_changed: bool,
    pub restart: bool,
    pub set_daemon_use_ugit: Option<bool>,
    pub plugin_action: Option<PluginAction>,
}

/// The connection state shown in the Connection section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionTone {
    Connected,
    Connecting,
    Offline,
}

const SECTION_KEY: &str = "settings/section";

/// Makes the Connection section the one the Settings screen opens on.
pub fn open_connection_section() {
    remember(SECTION_KEY, SettingsSection::Connection);
}

/// Full-view structured Settings screen with left section navigation. `build` says whether a new
/// build waits, and when this one was made.
pub fn show_settings_screen(
    ui: &mut Ui,
    config: &mut AppConfig,
    palette: &Palette,
    connection: (ConnectionTone, &str),
    url_draft: &mut String,
    password_draft: &mut String,
    build: (bool, Option<&str>),
    daemon_use_ugit: Option<bool>,
    plugins_view: PluginsView<'_>,
) -> SettingsAction {
    let mut action = SettingsAction::default();
    let p = *palette;

    let mut section = recall::<SettingsSection>(SECTION_KEY).unwrap_or_default();

    page(ui, "paseo_settings_screen", PAGE_WIDTH, |ui| {
        page_header(
            ui,
            &p,
            "Settings",
            &format!("Saved to {}", home_relative(&AppConfig::config_path())),
            |_| {},
        );
        let width = ui.available_width();
        if width < STACK_WIDTH {
            show_section_select(ui, &mut section, &p);
            ui.add_space(20.0);
            show_section_body(
                ui,
                section,
                config,
                &p,
                connection,
                url_draft,
                password_draft,
                build,
                daemon_use_ugit,
                plugins_view,
                &mut action,
            );
            return;
        }
        let area = ui.available_rect_before_wrap();
        let nav = Rect::from_min_size(area.min, Vec2::new(NAV_WIDTH, area.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(nav), |ui| {
            show_left_nav(ui, &mut section, &p);
        });
        // The first heading stands level with the first name on the left.
        let heading_h = ui.fonts_mut(|f| f.row_height(&heading_font()));
        let down = ((ui_row(NAV_ROW_HEIGHT) - heading_h) * 0.5).round();
        let body = Rect::from_min_max(
            Pos2::new(area.left() + NAV_WIDTH + NAV_GAP, area.top() + down),
            area.max,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.set_width(body.width());
            show_section_body(
                ui,
                section,
                config,
                &p,
                connection,
                url_draft,
                password_draft,
                build,
                daemon_use_ugit,
                plugins_view,
                &mut action,
            );
        });
    });

    remember(SECTION_KEY, section);

    if action.config_changed {
        config.clamp();
    }

    action
}

fn show_left_nav(ui: &mut Ui, active: &mut SettingsSection, p: &Palette) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for item in SettingsSection::ALL {
        let selected = *active == item;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(NAV_WIDTH, ui_row(NAV_ROW_HEIGHT)), Sense::click());
        if selected || resp.hovered() || resp.has_focus() {
            let fill = if selected {
                selected_fill(p)
            } else {
                hover_fill(p)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, item.label())
        });
        let tint = if selected || resp.hovered() {
            p.foreground
        } else {
            p.foreground_muted
        };
        let cy = rect.center().y;
        paint_icon(ui, item.icon(), Pos2::new(rect.left() + 18.0, cy), 16.0, tint);
        paint_cached_text(
            ui.painter(),
            Pos2::new(rect.left() + 34.0, cy),
            Align2::LEFT_CENTER,
            item.label(),
            ui_font(Weight::Medium, 13.0),
            tint,
        );
        if resp.clicked() {
            *active = item;
        }
    }
}

fn show_section_select(ui: &mut Ui, active: &mut SettingsSection, p: &Palette) {
    let width = ui.available_width();
    let style = SelectStyle {
        icon: Some(active.icon()),
        width: Some(width),
        ..Default::default()
    };
    let current = *active;
    select(ui, p, "settings_section", current.label(), style, |ui| {
        for item in SettingsSection::ALL {
            let row = crate::ui::widgets::MenuRow {
                icon: Some(item.icon()),
                label: item.label(),
                selected: item == current,
                ..Default::default()
            };
            if menu_row(ui, p, row).clicked() {
                *active = item;
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn show_section_body(
    ui: &mut Ui,
    section: SettingsSection,
    config: &mut AppConfig,
    p: &Palette,
    connection: (ConnectionTone, &str),
    url_draft: &mut String,
    password_draft: &mut String,
    build: (bool, Option<&str>),
    daemon_use_ugit: Option<bool>,
    plugins_view: PluginsView<'_>,
    action: &mut SettingsAction,
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    match section {
        SettingsSection::Appearance => {
            show_appearance_section(ui, config, p, plugins_view.aot_themes, action)
        }
        SettingsSection::Typography => show_typography_section(ui, config, p, action),
        SettingsSection::Chat => show_chat_section(ui, config, p, action),
        SettingsSection::BetterPaseo => show_better_paseo_section(ui, config, p, action),
        SettingsSection::Sidebar => show_sidebar_section(ui, config, p, action),
        SettingsSection::Plugins => show_plugins_section(ui, config, p, plugins_view, action),
        SettingsSection::Connection => {
            show_connection_section(
                ui,
                config,
                p,
                connection,
                url_draft,
                password_draft,
                daemon_use_ugit,
                action,
            );
        }
        SettingsSection::Updates => show_updates_section(ui, config, p, build, action),
    }
}

/// What the pointer or a click opened on a plugin's row, for as long as the window is open.
#[derive(Clone, Default)]
struct OpenPlugin {
    logs: Option<String>,
    /// The plugin whose removal waits for a second click.
    removing: Option<String>,
}

fn show_plugins_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    view: PluginsView<'_>,
    action: &mut SettingsAction,
) {
    let refresh_at = Pos2::new(ui.max_rect().right() - 13.0, ui.cursor().top() + ui_row(10.0));
    section_heading(ui, p, "Installed", "Plugins that the daemon runs.");
    let refresh = IconButton::new(Icon::RefreshCw, "Read the list again").small();
    if refresh.show_at(ui, p, refresh_at, ui.scope_id().with("refresh_plugins")).clicked() {
        action.plugin_action = Some(PluginAction::RefreshList);
    }
    let key = egui::Id::unique("settings/open_plugin");
    let mut open = ui.data(|data| data.get_temp::<OpenPlugin>(key)).unwrap_or_default();
    card(ui, p, |ui| {
        if view.plugins.is_empty() {
            ui.label(muted(p, "The daemon reports no plugins."));
        }
        for (i, plugin) in view.plugins.iter().enumerate() {
            if i > 0 {
                row_rule(ui, p);
            }
            let has_aot = view.aot_statuses.iter().any(|sv| sv.plugin_id == plugin.id);
            show_plugin(ui, config, p, plugin, has_aot, &mut open, action);
            if open.logs.as_ref() == Some(&plugin.id) {
                ui.add_space(12.0);
                show_plugin_logs(ui, p, view.logs.get(&plugin.id).map(Vec::as_slice));
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(key, open));

    section_gap(ui);
    section_heading(
        ui,
        p,
        "Built-in plugin UIs",
        "Screens the app has for these plugins. A compiled plugin shows its own once this is off.",
    );
    card(ui, p, |ui| {
        let builtins = &mut config.builtin_plugin_uis;
        let mut changed = false;
        setting_row(
            ui,
            p,
            "Use built-in plugin UIs",
            "Off turns off everything below.",
            |ui| {
                changed |= toggle_switch(ui, p, &mut builtins.enabled, "Use built-in plugin UIs");
            },
        );
        ui.add_enabled_ui(builtins.enabled, |ui| {
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Subscriptions",
                "Sidebar page, account cards and the account menu of the message box.",
                |ui| {
                    changed |= toggle_switch(ui, p, &mut builtins.subscriptions, "Subscriptions");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Aliases",
                "Sidebar page, slash suggestions and expanded drafts.",
                |ui| {
                    changed |= toggle_switch(ui, p, &mut builtins.aliases, "Aliases");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Cleanup",
                "Sidebar page and the scan for stuck subagents.",
                |ui| {
                    changed |= toggle_switch(ui, p, &mut builtins.cleanup, "Cleanup");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Better Paseo",
                "Tasks board, timeline steps, details panel and /bp-timeline.",
                |ui| {
                    changed |= toggle_switch(ui, p, &mut builtins.better_paseo, "Better Paseo");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Daybreak",
                "The switch in the message box of Codex agents and the /daybreak command.",
                |ui| {
                    changed |= toggle_switch(ui, p, &mut builtins.daybreak, "Daybreak");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Nested workspaces",
                "Projects inside projects in the sidebar and in Resources.",
                |ui| {
                    changed |= toggle_switch(
                        ui,
                        p,
                        &mut builtins.nested_workspaces,
                        "Nested workspaces",
                    );
                },
            );
        });
        action.config_changed |= changed;
    });

    section_gap(ui);
    section_heading(
        ui,
        p,
        "Compiled plugins",
        "Experimental. Porffor builds the client code of a plugin into a library that the app loads.",
    );
    card(ui, p, |ui| {
        let aot_title = "Run compiled plugins";
        let aot_subtitle = format!(
            "Loads the libraries in {}.",
            home_relative(&AppConfig::aot_cache_dir())
        );
        let mut aot_changed = false;
        setting_row(ui, p, aot_title, &aot_subtitle, |ui| {
            aot_changed = toggle_switch(ui, p, &mut config.experimental_aot_plugins, aot_title);
        });
        action.config_changed |= aot_changed;

        if config.experimental_aot_plugins {
            row_rule(ui, p);
            let compilable: Vec<&PluginListItem> = view
                .plugins
                .iter()
                .filter(|item| {
                    item.enabled
                        && !item.path.is_empty()
                        && find_client_entry(Path::new(&item.path)).is_some()
                })
                .collect();
            let summary = if compilable.is_empty() {
                "No enabled plugin has client code.".to_owned()
            } else {
                format!(
                    "{} with client code.",
                    crate::state::plural(compilable.len(), "plugin")
                )
            };
            setting_row(ui, p, "Build from source", &summary, |ui| {
                ui.add_enabled_ui(!compilable.is_empty(), |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Compile all")
                        .show(ui, p)
                        .clicked()
                    {
                        action.plugin_action = Some(PluginAction::CompileAllAot);
                    }
                });
            });
            for plugin in compilable {
                row_rule(ui, p);
                let status_view = view
                    .aot_statuses
                    .iter()
                    .find(|s| s.plugin_id == plugin.id);
                let title = plugin.name.as_deref().unwrap_or(&plugin.id);
                let has_builtin = BuiltinPluginUisConfig::has_builtin(&plugin.id);
                let using_builtin = config.builtin_plugin_uis.uses_builtin_for(&plugin.id);
                let ui_disabled = config.disabled_plugin_uis.contains(&plugin.id);
                let compiled_allowed = config.uses_compiled_plugin_ui(&plugin.id);
                let (detail, color, is_compiling, is_loaded, first_screen) = if using_builtin {
                    (
                        "Using built-in UI (plugin UI disabled).".to_owned(),
                        p.foreground_muted,
                        false,
                        false,
                        None,
                    )
                } else if ui_disabled {
                    (
                        "UI disabled (daemon plugin stays enabled).".to_owned(),
                        p.foreground_muted,
                        false,
                        false,
                        None,
                    )
                } else {
                    match status_view {
                        Some(sv) => match &sv.status {
                            AotLoadStatus::Compiling => (
                                "Compiling".to_owned(),
                                p.foreground_muted,
                                true,
                                false,
                                None,
                            ),
                            AotLoadStatus::Loaded => {
                                let mut parts = Vec::new();
                                if sv.screen_count > 0 {
                                    parts.push(crate::state::plural(sv.screen_count, "screen"));
                                }
                                if sv.composer_count > 0 {
                                    parts.push(crate::state::plural(
                                        sv.composer_count,
                                        "composer item",
                                    ));
                                }
                                if sv.command_count > 0 {
                                    parts.push(crate::state::plural(sv.command_count, "command"));
                                }
                                if sv.theme_count > 0 {
                                    parts.push(crate::state::plural(sv.theme_count, "theme"));
                                }
                                let desc = if parts.is_empty() {
                                    "Loaded".to_owned()
                                } else {
                                    format!("Loaded · {}", parts.join(", "))
                                };
                                (
                                    desc,
                                    Tone::Success.color(p),
                                    false,
                                    true,
                                    sv.first_screen_id.clone(),
                                )
                            }
                            AotLoadStatus::Failed(err) => (
                                format!("Failed: {}", single_line_summary(err, 220)),
                                Tone::Danger.color(p),
                                false,
                                false,
                                None,
                            ),
                            AotLoadStatus::Idle => (
                                if sv.so_path.is_some() {
                                    "Not loaded.".to_owned()
                                } else {
                                    "Not compiled yet.".to_owned()
                                },
                                p.foreground_muted,
                                false,
                                false,
                                None,
                            ),
                        },
                        None => (
                            "Not compiled yet.".to_owned(),
                            p.foreground_muted,
                            false,
                            false,
                            None,
                        ),
                    }
                };
                let is_unloaded = compiled_allowed
                    && status_view
                        .is_some_and(|sv| sv.status == AotLoadStatus::Idle && sv.so_path.is_some());
                let text = setting_row_with(ui, p, (title, &detail, color), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if !compiled_allowed {
                        if TextButton::new(ButtonKind::Secondary, "Use plugin UI")
                            .show(ui, p)
                            .clicked()
                        {
                            action.plugin_action = Some(PluginAction::LoadAot(plugin.id.clone()));
                        }
                        return;
                    }
                    let compile_label = if is_loaded || is_unloaded {
                        "Recompile"
                    } else {
                        "Compile"
                    };
                    ui.add_enabled_ui(!is_compiling, |ui| {
                        if TextButton::new(ButtonKind::Secondary, compile_label)
                            .show(ui, p)
                            .clicked()
                        {
                            action.plugin_action = Some(PluginAction::CompileAot(plugin.id.clone()));
                        }
                    });
                    if is_unloaded
                        && TextButton::new(ButtonKind::Secondary, "Load")
                            .show(ui, p)
                            .clicked()
                    {
                        action.plugin_action = Some(PluginAction::LoadAot(plugin.id.clone()));
                    }
                    let disable_label = if has_builtin {
                        "Use built-in"
                    } else {
                        "Disable UI"
                    };
                    if TextButton::new(ButtonKind::Secondary, disable_label)
                        .show(ui, p)
                        .clicked()
                    {
                        action.plugin_action = Some(PluginAction::UnloadAot(plugin.id.clone()));
                    }
                    if is_loaded {
                        if let Some(screen_id) = first_screen
                            && TextButton::new(ButtonKind::Secondary, "Open")
                                .show(ui, p)
                                .clicked()
                        {
                            action.plugin_action =
                                Some(PluginAction::OpenAotScreen(plugin.id.clone(), screen_id));
                        }
                        if let Some(settings_id) = status_view
                            .and_then(|sv| sv.settings_screen_id.as_ref())
                            .filter(|sid| Some(*sid) != status_view.and_then(|sv| sv.first_screen_id.as_ref()))
                            && TextButton::new(ButtonKind::Secondary, "Settings")
                                .show(ui, p)
                                .clicked()
                        {
                            action.plugin_action = Some(PluginAction::OpenAotScreen(
                                plugin.id.clone(),
                                settings_id.clone(),
                            ));
                        }
                        let mut themes =
                            view.aot_themes.iter().filter(|(pid, _)| pid == &plugin.id);
                        let in_use = |(_, theme): &(String, AotPluginTheme)| {
                            config.active_plugin_theme.as_ref() == Some(&theme.id)
                        };
                        if !themes.clone().any(in_use)
                            && let Some((_, theme)) = themes.next()
                            && TextButton::new(ButtonKind::Secondary, &format!("Use {}", theme.name))
                                .show(ui, p)
                                .clicked()
                        {
                            action.plugin_action =
                                Some(PluginAction::ApplyPluginTheme(theme.clone()));
                        }
                    }
                });
                show_cut_detail(ui, p, text, ("compiled", &plugin.id), &detail, color);
            }
        }

        row_rule(ui, p);
        let title = "Plugin catalog";
        let subtitle = "Lists the client bundles the daemon reports.";
        let mut changed = false;
        setting_row(ui, p, title, subtitle, |ui| {
            changed = toggle_switch(ui, p, &mut config.experimental_plugin_catalog, title);
        });
        if changed {
            action.config_changed = true;
        }
        if !config.experimental_plugin_catalog {
            return;
        }
        row_rule(ui, p);
        let detail = match view.catalog.len() {
            0 => "Not read yet.".to_owned(),
            count => crate::state::plural(count, "plugin"),
        };
        let mut read = changed;
        setting_row(ui, p, "Contents", &detail, |ui| {
            read |= TextButton::new(ButtonKind::Secondary, "Read again").show(ui, p).clicked();
        });
        if read {
            action.plugin_action = Some(PluginAction::FetchCatalog);
        }
        if !view.catalog.is_empty() {
            ui.add_space(8.0);
        }
        for entry in view.catalog {
            let size = Vec2::new(ui.available_width(), ui_row(24.0));
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let cy = rect.center().y;
            let figure = match &entry.client_bundle {
                Some(code) => format_memory(code.len() as u64),
                None => "No client code".to_owned(),
            };
            let font = ui_font(Weight::Regular, 12.0);
            let at = Pos2::new(rect.right(), cy);
            let taken = paint_cached_text(
                ui.painter(),
                at,
                Align2::RIGHT_CENTER,
                figure,
                font.clone(),
                p.foreground_muted,
            )
                .width();
            let room = rect.width() - taken - 16.0;
            paint_truncated_text(ui.painter(), rect.left(), cy, room, &entry.id, font, p.foreground);
        }
    });
}

fn show_plugin(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    plugin: &PluginListItem,
    has_aot: bool,
    open: &mut OpenPlugin,
    action: &mut SettingsAction,
) {
    let id = &plugin.id;
    let title = plugin.name.as_deref().unwrap_or(id);
    let has_builtin = BuiltinPluginUisConfig::has_builtin(id);
    let has_client_ui =
        has_aot || (!plugin.path.is_empty() && find_client_entry(Path::new(&plugin.path)).is_some());
    let show_ui_picker =
        has_builtin || has_client_ui || config.disabled_plugin_uis.contains(id);
    let error = plugin.error.as_deref().filter(|error| !error.trim().is_empty());
    let (detail, color) = match error {
        Some(error) => (format!("Failed: {error}"), Tone::Danger.color(p)),
        None if plugin.status == "failed" => ("Failed".to_owned(), Tone::Danger.color(p)),
        None => {
            let folder = || home_relative(Path::new(&plugin.path));
            (plugin.description.clone().unwrap_or_else(folder), p.foreground_muted)
        }
    };
    let detail = single_line_summary(&detail, 400);
    let asks = open.removing.as_ref() == Some(id);
    let text = setting_row_with(ui, p, (title, &detail, color), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if asks {
            if let Some(remove) = confirm_removal(ui, p, "Remove") {
                open.removing = None;
                action.plugin_action = remove.then(|| PluginAction::Remove(id.clone()));
            }
            return;
        }
        let mut enabled = plugin.enabled;
        // The daemon needs a required plugin, so it can be neither turned off nor removed.
        let required = plugin.required == Some(true);
        ui.add_enabled_ui(!required, |ui| {
            if toggle_switch(ui, p, &mut enabled, title) {
                action.plugin_action = Some(PluginAction::SetEnabled(id.clone(), enabled));
            }
        });
        ui.add_space(8.0);
        if !required {
            let remove = IconButton::new(Icon::Trash, "Remove").small().danger();
            if remove.show(ui, p).clicked() {
                open.removing = Some(id.clone());
            }
        } else {
            // Keeps the buttons of every row in line.
            ui.add_space(28.0);
        }
        if IconButton::new(Icon::RotateCcw, "Restart").small().show(ui, p).clicked() {
            action.plugin_action = Some(PluginAction::Reload(id.clone()));
        }
        let shown = open.logs.as_ref() == Some(id);
        let tip = if shown { "Hide the log" } else { "Show the log" };
        if IconButton::new(Icon::SquareTerminal, tip).small().active(shown).show(ui, p).clicked() {
            open.logs = (!shown).then(|| id.clone());
            if !shown {
                action.plugin_action = Some(PluginAction::FetchLogs(id.clone()));
            }
        }
        if show_ui_picker {
            ui.add_space(4.0);
            let mode = config.plugin_ui_mode(id);
            let style = SelectStyle {
                tooltip: "UI components for this plugin (daemon plugin stays enabled)",
                width: Some(ui_row(92.0)),
                menu_width: 240.0,
                ..Default::default()
            };
            let mut picked = None;
            select(ui, p, ("plugin_ui_mode", id), mode.label(), style, |ui| {
                if has_builtin {
                    let row = MenuRow {
                        label: PluginUiMode::BuiltIn.label(),
                        detail: "Use built-in UI",
                        selected: mode == PluginUiMode::BuiltIn,
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked() {
                        picked = Some(PluginUiMode::BuiltIn);
                    }
                }
                let plugin_row = MenuRow {
                    label: PluginUiMode::Plugin.label(),
                    detail: if config.experimental_aot_plugins {
                        "Compiled UI"
                    } else {
                        "Compiled off"
                    },
                    selected: mode == PluginUiMode::Plugin,
                    ..Default::default()
                };
                if menu_row(ui, p, plugin_row).clicked() {
                    picked = Some(PluginUiMode::Plugin);
                }
                let off_row = MenuRow {
                    label: PluginUiMode::Off.label(),
                    detail: "Daemon only",
                    selected: mode == PluginUiMode::Off,
                    ..Default::default()
                };
                if menu_row(ui, p, off_row).clicked() {
                    picked = Some(PluginUiMode::Off);
                }
            });
            if let Some(next) = picked
                && next != mode
            {
                config.set_plugin_ui_mode(id, next);
                action.config_changed = true;
            }
        }
    });
    show_cut_detail(ui, p, text, ("plugin", id), &detail, color);
}

/// Shows the description of a [`setting_row_with`] in a tooltip when the row, whose text is in
/// `rect`, had no room for all of it.
fn show_cut_detail(
    ui: &Ui,
    p: &Palette,
    rect: Rect,
    id: (&str, &String),
    detail: &str,
    color: Color32,
) {
    let font = ui_font(Weight::Regular, 12.0);
    let galley = ui.painter().layout_no_wrap(detail.to_owned(), font.clone(), color);
    if galley.size().x > rect.width() {
        let resp = ui.interact(rect, ui.scope_id().with(id), Sense::hover());
        text_tooltip(resp, p, detail, font);
    }
}

/// The last lines a plugin wrote, or `None` before they arrived.
fn show_plugin_logs(ui: &mut Ui, p: &Palette, entries: Option<&[PluginLogEntry]>) {
    const LINES: usize = 200;
    let frame = egui::Frame::new()
        .fill(p.surface0)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let entries = match entries {
            Some([]) => {
                ui.label(muted(p, "Nothing logged yet."));
                return;
            }
            Some(entries) => &entries[entries.len().saturating_sub(LINES)..],
            None => {
                ui.label(muted(p, "Reading the log"));
                return;
            }
        };
        let area = egui::ScrollArea::vertical().max_height(200.0).stick_to_bottom(true);
        area.show(ui, |ui| {
            ui.set_width(ui.available_width());
            for entry in entries {
                let is_error = entry.stream == "stderr";
                let color = if is_error { Tone::Danger.color(p) } else { p.foreground_muted };
                let width = ui.available_width();
                let text = entry.message.trim_end();
                ui.label(wrapped_galley(ui, text, ui_mono(12.0), color, width));
            }
        });
    });
}

fn show_appearance_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    plugin_themes: &[(String, AotPluginTheme)],
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Theme", "Auto follows the system appearance.");
    const GAP: f32 = 12.0;
    let width = ui.available_width();
    let cols = if width >= 460.0 { 3 } else { 2 };
    // Edges on whole points, so the last card ends with the column.
    let left = |col: usize| ((width + GAP) * col as f32 / cols as f32).floor();
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    for row in ThemeKind::ALL.chunks(cols) {
        ui.horizontal(|ui| {
            for (col, &kind) in row.iter().enumerate() {
                let selected =
                    config.active_plugin_theme.is_none() && config.theme == kind;
                let card_w = left(col + 1) - left(col) - GAP;
                let preview: &[Palette] = if kind == ThemeKind::Auto {
                    &[
                        Palette::for_theme(ThemeKind::Light),
                        Palette::for_theme(ThemeKind::PaseoDark),
                    ]
                } else {
                    &[Palette::for_theme(kind)]
                };
                if theme_card(ui, kind.name(), preview, selected, card_w, p).clicked() && !selected
                {
                    config.theme = kind;
                    config.active_plugin_theme = None;
                    action.theme_changed = Some(kind);
                    action.config_changed = true;
                }
            }
        });
    }
    if !plugin_themes.is_empty() {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        section_gap(ui);
        section_heading(
            ui,
            p,
            "Plugin themes",
            "From the compiled plugins that are loaded.",
        );
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        for row in plugin_themes.chunks(cols) {
            ui.horizontal(|ui| {
                for (col, (_, theme)) in row.iter().enumerate() {
                    let selected =
                        config.active_plugin_theme.as_deref() == Some(theme.id.as_str());
                    let card_w = left(col + 1) - left(col) - GAP;
                    let preview = [Palette::from_plugin_theme(theme)];
                    if theme_card(ui, &theme.name, &preview, selected, card_w, p).clicked()
                        && !selected
                    {
                        config.active_plugin_theme = Some(theme.id.clone());
                        action.plugin_theme_changed = Some(theme.clone());
                        action.config_changed = true;
                    }
                }
            });
        }
    }
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    section_gap(ui);
    section_heading(ui, p, "Conversation", "What surrounds the messages.");
    card(ui, p, |ui| {
        let title = "Overview card";
        let detail = "Changes, context, tasks and subagents beside a conversation in a wide window.";
        setting_row(ui, p, title, detail, |ui| {
            action.config_changed |= toggle_switch(ui, p, &mut config.show_overview, title);
        });
        row_rule(ui, p);
        let title = "Animate the new conversation page";
        let detail = "The dust around the mark moves until the pointer rests.";
        setting_row(ui, p, title, detail, |ui| {
            action.config_changed |= toggle_switch(ui, p, &mut config.animate_home, title);
        });
    });
}

/// A miniature of the app in the colours of a theme above its name. A theme that is light or dark
/// has both side by side.
fn theme_card(
    ui: &mut Ui,
    name: &str,
    colors: &[Palette],
    selected: bool,
    width: f32,
    p: &Palette,
) -> egui::Response {
    const PREVIEW_H: f32 = 68.0;
    let label_h = ui_row(34.0);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width, PREVIEW_H + label_h), Sense::click());
    let radius = CornerRadius::same(8);
    ui.painter().rect_filled(
        rect,
        radius,
        if selected || resp.hovered() {
            p.surface2
        } else {
            p.surface1
        },
    );

    let preview = Rect::from_min_size(rect.min, Vec2::new(width, PREVIEW_H));
    let share = width / colors.len() as f32;
    for (index, colors) in colors.iter().enumerate() {
        let part = Rect::from_min_size(
            preview.min + Vec2::new(share * index as f32, 0.0),
            Vec2::new(share, PREVIEW_H),
        );
        paint_theme_preview(&ui.painter_at(part), preview, colors);
    }
    ui.painter().hline(
        rect.x_range().shrink(1.0),
        preview.bottom() - 0.5,
        Stroke::new(1.0, p.border),
    );
    let stroke = if selected {
        Stroke::new(2.0, p.accent_bright)
    } else if resp.hovered() || resp.has_focus() {
        Stroke::new(1.0, p.border_focus)
    } else {
        Stroke::new(1.0, p.border)
    };
    ui.painter()
        .rect_stroke(rect, radius, stroke, StrokeKind::Inside);

    let cy = preview.bottom() + label_h * 0.5;
    paint_cached_text(
        ui.painter(),
        Pos2::new(rect.left() + 12.0, cy),
        Align2::LEFT_CENTER,
        name,
        ui_font(Weight::Medium, 13.0),
        if selected {
            p.foreground
        } else {
            p.foreground_muted
        },
    );
    if selected {
        paint_icon(
            ui,
            Icon::Check,
            Pos2::new(rect.right() - 19.0, cy),
            14.0,
            p.accent_bright,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name)
    });
    resp
}

fn paint_theme_preview(painter: &egui::Painter, rect: Rect, t: &Palette) {
    let top = CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    painter.rect_filled(rect, top, t.surface0);
    let sidebar = Rect::from_min_size(rect.min, Vec2::new((rect.width() * 0.3).round(), rect.height()));
    painter.rect_filled(sidebar, CornerRadius { ne: 0, ..top }, t.surface_sidebar);
    painter.vline(sidebar.right(), rect.y_range(), Stroke::new(1.0, t.border));
    let bar = |x: f32, y: f32, w: f32, color: Color32| {
        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 4.0));
        painter.rect_filled(r, CornerRadius::same(2), color);
    };
    let sx = rect.left() + 10.0;
    let row_w = sidebar.width() - 20.0;
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(sx - 4.0, rect.top() + 21.0),
            Vec2::new(row_w + 8.0, 10.0),
        ),
        CornerRadius::same(3),
        t.surface_sidebar_selected,
    );
    for (i, frac) in [0.7, 1.0, 0.8, 0.6].into_iter().enumerate() {
        let color = if i == 1 {
            t.foreground_muted
        } else {
            t.surface3
        };
        bar(sx, rect.top() + 12.0 + i as f32 * 12.0, row_w * frac, color);
    }
    let left = sidebar.right() + 12.0;
    let width = rect.right() - 12.0 - left;
    let bubble = Rect::from_min_size(
        Pos2::new(left + width * 0.5, rect.top() + 10.0),
        Vec2::new(width * 0.5, 10.0),
    );
    painter.rect_filled(bubble, CornerRadius::same(4), t.surface3);
    bar(left, rect.top() + 27.0, width * 0.8, t.foreground_muted);
    bar(left, rect.top() + 35.0, width * 0.55, t.foreground_muted);
    let composer = Rect::from_min_size(
        Pos2::new(left, rect.bottom() - 21.0),
        Vec2::new(width, 13.0),
    );
    painter.rect(
        composer,
        CornerRadius::same(5),
        t.surface1,
        Stroke::new(1.0, t.border_accent),
        StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(composer.right() - 7.0, composer.center().y),
        3.5,
        t.accent,
    );
}

fn show_typography_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Text size", "Interface, conversation and code scale separately.");
    let mut changed = false;
    card(ui, p, |ui| {
        changed |= font_size_row(
            ui,
            p,
            "Interface",
            "Sidebar, tabs, buttons and menus.",
            &mut config.ui_font_size,
            UI_FONT_RANGE,
            DEFAULT_UI_FONT_SIZE,
        );
        row_rule(ui, p);
        changed |= font_size_row(
            ui,
            p,
            "Conversation",
            "Your messages and the replies.",
            &mut config.content_font_size,
            CONTENT_FONT_RANGE,
            DEFAULT_CONTENT_FONT_SIZE,
        );
        row_rule(ui, p);
        changed |= font_size_row(
            ui,
            p,
            "Code",
            "Code blocks, inline code and diffs.",
            &mut config.code_font_size,
            CODE_FONT_RANGE,
            DEFAULT_CODE_FONT_SIZE,
        );
        row_rule(ui, p);
        ui.add_space(4.0);
        ui.label(
            RichText::new("The retry queue drains in order, so a slow job delays the ones behind it.")
                .size(config.content_font_size)
                .color(p.foreground),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("let next = queue.pop_front().ok_or(Error::Empty)?;")
                .font(FontId::monospace(config.code_font_size))
                .color(p.foreground_muted),
        );
        ui.add_space(4.0);
    });

    section_gap(ui);
    section_heading(ui, p, "Reading width", "How wide a conversation may grow.");
    card(ui, p, |ui| {
        setting_row(ui, p, "Conversation width", config.content_width.detail(), |ui| {
            let choices = ContentWidthPreset::ALL.map(|c| (c, c.label()));
            if let Some(next) = segmented_control(ui, p, &choices, config.content_width) {
                config.content_width = next;
                changed = true;
            }
        });
    });
    action.config_changed |= changed;
}

fn font_size_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    default: f32,
) -> bool {
    const STEP: f32 = 0.5;
    let before = *value;
    setting_row(ui, p, title, subtitle, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // The row runs right to left. The reset slot stays reserved so the slider never shifts.
        let is_default = (*value - default).abs() < f32::EPSILON;
        ui.add_enabled_ui(!is_default, |ui| {
            let tip = format!("Reset to {default} px");
            let reset = IconButton::new(Icon::RotateCcw, &tip).small();
            if reset.show(ui, p).clicked() {
                *value = default;
            }
        });
        if IconButton::new(Icon::Plus, "Larger")
            .small()
            .show(ui, p)
            .clicked()
        {
            *value += STEP;
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui_row(48.0), 24.0), Sense::hover());
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            format!("{} px", *value),
            ui_font(Weight::Medium, 12.0),
            p.foreground,
        );
        if IconButton::new(Icon::Minus, "Smaller")
            .small()
            .show(ui, p)
            .clicked()
        {
            *value -= STEP;
        }
        ui.add_space(8.0);
        slider(ui, p, value, range.clone(), STEP, title);
        *value = value.clamp(*range.start(), *range.end());
    });
    (*value - before).abs() > f32::EPSILON
}

/// A thin stepped slider that is filled up to its value.
fn slider(
    ui: &mut Ui,
    p: &Palette,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: &str,
) {
    const KNOB: f32 = 7.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(128.0, 20.0), Sense::click_and_drag());
    let track = rect.left() + KNOB..=rect.right() - KNOB;
    if let Some(pos) = resp.interact_pointer_pos() {
        let raw = egui::remap_clamp(pos.x, track.clone(), range.clone());
        *value = (raw / step).round() * step;
    }
    let x = egui::remap_clamp(*value, range, track);
    let rail = |from: f32, to: f32| {
        Rect::from_x_y_ranges(from..=to, rect.center().y - 2.0..=rect.center().y + 2.0)
    };
    ui.painter().rect_filled(
        rail(rect.left(), rect.right()),
        CornerRadius::same(2),
        if p.dark { p.surface3 } else { p.surface4 },
    );
    ui.painter()
        .rect_filled(rail(rect.left(), x), CornerRadius::same(2), p.accent);
    let center = Pos2::new(x, rect.center().y);
    ui.painter().circle(
        center,
        KNOB,
        Color32::WHITE,
        Stroke::new(
            1.0,
            if resp.hovered() || resp.dragged() {
                p.accent_bright
            } else {
                Color32::from_black_alpha(60)
            },
        ),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*value), label)
    });
}

fn show_chat_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    let mut changed = false;
    section_heading(ui, p, "Composer", "How messages are sent.");
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Send with",
            config.send_shortcut.description(),
            |ui| {
                let choices = SendShortcut::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, config.send_shortcut) {
                    config.send_shortcut = next;
                    changed = true;
                }
            },
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "While an agent is running",
            config.send_behavior.description(),
            |ui| {
                let choices = SendBehavior::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, config.send_behavior) {
                    config.send_behavior = next;
                    changed = true;
                }
            },
        );
    });

    section_gap(ui);
    section_heading(ui, p, "Conversation", "How much of a turn is shown.");
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Tool calls",
            config.chat_display.description(),
            |ui| {
                let choices = ChatDisplay::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, config.chat_display) {
                    config.chat_display = next;
                    changed = true;
                }
            },
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "Expand reasoning",
            "Opens thinking blocks as they stream.",
            |ui| {
                changed |= toggle_switch(
                    ui,
                    p,
                    &mut config.auto_expand_reasoning,
                    "Expand reasoning",
                );
            },
        );
    });
    action.config_changed |= changed;
}

fn show_better_paseo_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    let mut changed = false;
    let builtin_on = config.builtin_plugin_uis.use_better_paseo();
    let bp = &mut config.better_paseo;
    section_heading(
        ui,
        p,
        "Better Paseo",
        "Extras for the timeline and Tasks, ported from the Better Paseo plugin.",
    );
    if !builtin_on {
        crate::ui::widgets::notice(
            ui,
            p,
            Icon::Info,
            Tone::Warning,
            "The Better Paseo screens are off in the plugin settings.",
        );
        ui.add_space(12.0);
    }
    ui.add_enabled_ui(builtin_on, |ui| {
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Use Better Paseo",
            "Off brings back the plain timeline and Tasks list.",
            |ui| changed |= toggle_switch(ui, p, &mut bp.enabled, "Use Better Paseo"),
        );
    });

    ui.add_enabled_ui(bp.enabled, |ui| {
        section_gap(ui);
        section_heading(ui, p, "Timeline", "How much of a turn shows, and what its rows offer.");
        card(ui, p, |ui| {
            setting_row(ui, p, "Agent steps", bp.agent_steps.description(), |ui| {
                let choices = AgentStepsLevel::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, bp.agent_steps) {
                    bp.agent_steps = next;
                    changed = true;
                }
            });
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Program icons",
                "Shell and MCP calls show the icon of what they run.",
                |ui| changed |= toggle_switch(ui, p, &mut bp.tool_icons, "Program icons"),
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Open failed calls",
                "Failed tool calls show their error without a click.",
                |ui| {
                    changed |=
                        toggle_switch(ui, p, &mut bp.open_failed_calls, "Open failed calls");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Details panel",
                "Tool calls and edited files open beside the conversation.",
                |ui| {
                    changed |=
                        toggle_switch(ui, p, &mut bp.block_details_panel, "Details panel");
                },
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Reply details",
                "The last reply shows its model, thinking level, tokens and cost.",
                |ui| changed |= toggle_switch(ui, p, &mut bp.rich_turn_footer, "Reply details"),
            );
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Quote buttons",
                "Replies and tool calls can be quoted in the message box.",
                |ui| changed |= toggle_switch(ui, p, &mut bp.quote_actions, "Quote buttons"),
            );
        });

        section_gap(ui);
        section_heading(
            ui,
            p,
            "Tasks",
            "Ctrl+Shift+Y opens the page.",
        );
        card(ui, p, |ui| {
            setting_row(
                ui,
                p,
                "Board",
                "Agents in lanes. Off lists workspaces in groups.",
                |ui| {
                    changed |=
                        toggle_switch(ui, p, &mut bp.kanban_tasks_board, "Board");
                },
            );
            row_rule(ui, p);
            ui.add_enabled_ui(bp.kanban_tasks_board, |ui| {
                setting_row(
                    ui,
                    p,
                    "Fold empty lanes",
                    "They open again when a task arrives.",
                    |ui| {
                        changed |= toggle_switch(
                            ui,
                            p,
                            &mut bp.auto_collapse_empty_lanes,
                            "Fold empty lanes",
                        );
                    },
                );
            });
        });
    });
    });

    action.config_changed |= changed;
}

fn show_sidebar_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    let mut changed = false;
    section_heading(ui, p, "Workspaces", "How the workspace list is laid out.");
    card(ui, p, |ui| {
        setting_row(ui, p, "Density", config.density.description(), |ui| {
            let choices = DensityPreset::ALL.map(|c| (c, c.label()));
            if let Some(next) = segmented_control(ui, p, &choices, config.density) {
                config.density = next;
                changed = true;
            }
        });
        row_rule(ui, p);
        setting_row(ui, p, "Sort by", "Pinned workspaces stay on top.", |ui| {
            let choices = SidebarSort::ALL.map(|c| (c, c.label()));
            if let Some(next) = segmented_control(ui, p, &choices, config.sidebar_sort) {
                config.sidebar_sort = next;
                changed = true;
            }
        });
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "Row detail",
            "Shown at the right edge of each row.",
            |ui| {
                let choices = SidebarTrailing::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, config.sidebar_trailing) {
                    config.sidebar_trailing = next;
                    changed = true;
                }
            },
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "Agents",
            "Lists them below their workspace.",
            |ui| changed |= toggle_switch(ui, p, &mut config.sidebar_show_agents, "Agents"),
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "Subagents",
            "Lists them below their agent. Needs Agents turned on.",
            |ui| {
                ui.add_enabled_ui(config.sidebar_show_agents, |ui| {
                    changed |= toggle_switch(ui, p, &mut config.list_subagents, "Subagents");
                });
            },
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "CPU use",
            "Marks workspaces and projects that keep the processor busy.",
            |ui| changed |= toggle_switch(ui, p, &mut config.show_cpu_use, "CPU use"),
        );
        row_rule(ui, p);
        let nested_subtitle = if config.builtin_plugin_uis.use_nested_workspaces() {
            "Places a project inside the one that contains it."
        } else {
            "Nested workspaces are off in the plugin settings."
        };
        setting_row(
            ui,
            p,
            "Nest projects",
            nested_subtitle,
            |ui| {
                ui.add_enabled_ui(config.builtin_plugin_uis.use_nested_workspaces(), |ui| {
                    changed |= toggle_switch(ui, p, &mut config.nested_workspaces, "Nest projects");
                });
            },
        );
    });
    action.config_changed |= changed;
}

#[allow(clippy::too_many_arguments)]
fn show_connection_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    connection: (ConnectionTone, &str),
    url_draft: &mut String,
    password_draft: &mut String,
    daemon_use_ugit: Option<bool>,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Daemon", "The Paseo daemon this window talks to.");
    let (tone, status) = connection;
    card(ui, p, |ui| {
        let (title, color) = match tone {
            ConnectionTone::Connected => ("Connected", p.dot_success),
            ConnectionTone::Connecting => ("Connecting", p.dot_warning),
            ConnectionTone::Offline => ("Offline", p.dot_danger),
        };
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), ui_row(40.0)),
            Sense::hover(),
        );
        let title_y = rect.center().y - ui_row(9.0);
        ui.painter()
            .circle_filled(Pos2::new(rect.left() + 4.0, title_y), 4.0, color);
        let left = rect.left() + 16.0;
        paint_cached_text(
            ui.painter(),
            Pos2::new(left, title_y),
            Align2::LEFT_CENTER,
            title,
            ui_font(Weight::Medium, 13.0),
            p.foreground,
        );
        paint_truncated_text(
            ui.painter(),
            left,
            rect.center().y + ui_row(9.0),
            rect.right() - left,
            status,
            ui_font(Weight::Regular, 12.0),
            p.foreground_muted,
        );
        row_rule(ui, p);

        let width = ui.available_width();
        field_label(ui, p, "WebSocket URL");
        let mono = FieldStyle {
            mono: true,
            ..Default::default()
        };
        text_field(ui, p, "daemon_url", url_draft, DEFAULT_DAEMON_URL, width, mono);
        ui.add_space(14.0);
        field_label(ui, p, "Password");
        let masked = FieldStyle {
            password: true,
            ..Default::default()
        };
        let hint = "Leave empty if the daemon has none";
        text_field(ui, p, "daemon_password", password_draft, hint, width, masked);
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let connect = TextButton::new(ButtonKind::Primary, "Save and reconnect");
            if connect.show(ui, p).clicked() {
                let trimmed = url_draft.trim();
                let url = if trimmed.is_empty() {
                    DEFAULT_DAEMON_URL.to_owned()
                } else {
                    trimmed.to_owned()
                };
                url_draft.clone_from(&url);
                config.daemon_url.clone_from(&url);
                let password = (!password_draft.is_empty()).then(|| password_draft.clone());
                action.reconnect = Some((url, password));
                action.config_changed = true;
            }
            if url_draft.trim() != DEFAULT_DAEMON_URL
                && TextButton::new(ButtonKind::Secondary, "Use the default URL")
                    .show(ui, p)
                    .clicked()
            {
                *url_draft = DEFAULT_DAEMON_URL.to_owned();
            }
        });
        ui.add_space(2.0);
    });

    section_gap(ui);
    section_heading(ui, p, "Git", "What the daemon runs for git commands.");
    card(ui, p, |ui| {
        let offered = daemon_use_ugit.filter(|_| tone == ConnectionTone::Connected);
        let mut use_ugit = offered.unwrap_or(true);
        let subtitle = match (offered, tone) {
            (Some(_), _) => "Runs ugit in place of git.",
            (None, ConnectionTone::Connected) => "This daemon only runs git.",
            (None, _) => "Not connected.",
        };
        setting_row(ui, p, "Use ugit", subtitle, |ui| {
            ui.add_enabled_ui(offered.is_some(), |ui| {
                if toggle_switch(ui, p, &mut use_ugit, "Use ugit") {
                    action.set_daemon_use_ugit = Some(use_ugit);
                }
            });
        });
    });
}

fn show_updates_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    build: (bool, Option<&str>),
    action: &mut SettingsAction,
) {
    let (update_ready, built) = build;
    let subtitle = "A restart comes back to the same view, with your drafts.";
    section_heading(ui, p, "Updates", subtitle);
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Restart by itself",
            "Moves to a newly installed build once you pause for 3 seconds.",
            |ui| {
                let on = &mut config.restart_on_update;
                action.config_changed |= toggle_switch(ui, p, on, "Restart by itself");
            },
        );
        row_rule(ui, p);
        let (kind, title, label) = if update_ready {
            (ButtonKind::Primary, "A new build is installed", "Restart to update")
        } else {
            (ButtonKind::Secondary, "Up to date", "Restart now")
        };
        let version = env!("CARGO_PKG_VERSION");
        let version = match built {
            Some(time) => format!("This is version {version}, built {time}."),
            None => format!("This is version {version}."),
        };
        setting_row(ui, p, title, &version, |ui| {
            action.restart |= TextButton::new(kind, label).show(ui, p).clicked();
        });
    });

    section_gap(ui);
    section_heading(ui, p, "Diagnostics", "How fast this window draws.");
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Frame timing",
            "CPU time per frame, in the bottom right corner. Hover it for graphs.",
            |ui| {
                let on = &mut config.show_fps_hud;
                action.config_changed |= toggle_switch(ui, p, on, "Frame timing");
            },
        );
    });
}

fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(ui_font(Weight::Medium, 13.0))
            .color(p.foreground),
    );
    ui.add_space(6.0);
}

fn section_gap(ui: &mut Ui) {
    ui.add_space(28.0);
}

fn heading_font() -> egui::FontId {
    ui_font(Weight::SemiBold, 15.0)
}

fn section_heading(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(
        RichText::new(title)
            .font(heading_font())
            .color(p.foreground),
    );
    ui.add_space(3.0);
    ui.label(muted(p, subtitle));
    ui.add_space(12.0);
}

/// A rule between two rows of a card.
fn row_rule(ui: &mut Ui, p: &Palette) {
    ui.add_space(12.0);
    hairline(ui, p);
    ui.add_space(12.0);
}

/// A title over a one-line description, with a control centred at the right edge. In a narrow
/// card the control moves below the text.
fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_with(ui, p, (title, subtitle, p.foreground_muted), control);
}

/// A [`setting_row`] with a description in its own colour. Returns where the text is.
fn setting_row_with(
    ui: &mut Ui,
    p: &Palette,
    (title, subtitle, color): (&str, &str, Color32),
    control: impl FnOnce(&mut Ui),
) -> Rect {
    let width = ui.available_width();
    let text_h = ui_row(36.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, text_h), Sense::hover());
    let mut text_right = rect.right();
    if width >= STACK_ROW_WIDTH {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(Align::Center)),
        );
        control(&mut child);
        text_right = child.min_rect().left() - 16.0;
    } else {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            // Controls are written for a right-to-left row, so keep that order here.
            let row = Rect::from_min_size(
                ui.cursor().min,
                Vec2::new(ui.available_width(), ui_row(28.0)),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row)
                    .layout(egui::Layout::right_to_left(Align::Center)),
            );
            control(&mut child);
            ui.allocate_rect(row, Sense::hover());
        });
    }
    let cy = rect.center().y;
    let max_width = text_right - rect.left();
    paint_truncated_text(
        ui.painter(),
        rect.left(),
        cy - ui_row(9.0),
        max_width,
        title,
        ui_font(Weight::Medium, 13.0),
        p.foreground,
    );
    paint_truncated_text(
        ui.painter(),
        rect.left(),
        cy + ui_row(9.0),
        max_width,
        subtitle,
        ui_font(Weight::Regular, 12.0),
        color,
    );
    rect.with_max_x(text_right)
}
