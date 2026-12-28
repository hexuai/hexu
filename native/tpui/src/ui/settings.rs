use crate::motion::Pill;
use crate::alerts;
use crate::config::{
    AgentStepsLevel, AppConfig, BuiltinPluginUisConfig, CODE_FONT_RANGE, CONTENT_FONT_RANGE,
    ChatDisplay, ContentWidthPreset, DEFAULT_CODE_FONT_SIZE, DEFAULT_CONTENT_FONT_SIZE,
    DEFAULT_DAEMON_URL, DEFAULT_UI_FONT_SIZE, DensityPreset, PluginUiMode, SendBehavior,
    SendShortcut, SidebarSort, SidebarTrailing, UI_FONT_RANGE, WorkspaceNames,
};
use crate::icons::Icon;
use crate::plugin_aot::{AotLoadStatus, AotPluginStatusView, AotPluginTheme, find_client_entry};
use crate::plugins::{PluginCatalogEntry, PluginListItem, PluginLogEntry};
use crate::protocol::{DaemonConfig, WorktreeSettings};
use crate::session::{recall, remember};
use crate::state::{home_relative, plural};
use crate::theme::{Palette, ThemeKind, ui_font, ui_mono, ui_row};
use crate::ui::daemon_settings::{self, DaemonView};
use crate::ui::plugins::PAGE_WIDTH;
use crate::ui::processes::format_memory;
use crate::ui::widgets::{
    ButtonKind, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone, card, confirm_removal,
    hairline, menu_row, menu_separator, muted, page, page_header, paint_cached_text, paint_hover,
    paint_icon, paint_truncated_text, segmented_control, select, single_line_summary, text_field,
    text_tooltip, toggle_switch, wrapped_galley, selected_fill,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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
    Notifications,
    BetterPaseo,
    Sidebar,
    Agents,
    Skills,
    Budgets,
    Git,
    Plugins,
    Connection,
    Updates,
}

impl SettingsSection {
    const ALL: [Self; 13] = [
        Self::Appearance,
        Self::Typography,
        Self::Chat,
        Self::Notifications,
        Self::BetterPaseo,
        Self::Sidebar,
        Self::Agents,
        Self::Skills,
        Self::Budgets,
        Self::Git,
        Self::Plugins,
        Self::Connection,
        Self::Updates,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Typography => "Text and layout",
            Self::Chat => "Chat",
            Self::Notifications => "Notifications",
            Self::BetterPaseo => "Better Paseo",
            Self::Sidebar => "Sidebar",
            Self::Agents => "Agents",
            Self::Skills => "Skills",
            Self::Budgets => "Budgets",
            Self::Git => "Git",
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
            Self::Notifications => Icon::Bell,
            Self::BetterPaseo => Icon::Sparkles,
            Self::Sidebar => Icon::PanelLeft,
            Self::Agents => Icon::Bot,
            Self::Skills => Icon::FileText,
            Self::Budgets => Icon::Gauge,
            Self::Git => Icon::GitBranch,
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
    /// Settings of the daemon to change.
    pub daemon_patch: Option<Value>,
    pub test_alert: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub install_tpui_skills: bool,
    pub install_paseo_skills: bool,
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

pub fn open_budgets_section() {
    remember(SECTION_KEY, SettingsSection::Budgets);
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
    daemon: DaemonView<'_>,
    plugins_view: PluginsView<'_>,
    paseo_skills_supported: bool,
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
                daemon,
                plugins_view,
                paseo_skills_supported,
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
                daemon,
                plugins_view,
                paseo_skills_supported,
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
    let pill = Pill::new(ui, egui::Id::unique("settings_pill"));
    for item in SettingsSection::ALL {
        let selected = *active == item;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(NAV_WIDTH, ui_row(NAV_ROW_HEIGHT)), Sense::click());
        let bare = !selected || pill.select(ui, resp.id, rect);
        let hot = bare && (resp.hovered() || resp.has_focus());
        paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hot);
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
    pill.paint(ui, 6, selected_fill(p));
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
    daemon: DaemonView<'_>,
    plugins_view: PluginsView<'_>,
    paseo_skills_supported: bool,
    action: &mut SettingsAction,
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    match section {
        SettingsSection::Appearance => {
            show_appearance_section(ui, config, p, plugins_view.aot_themes, action)
        }
        SettingsSection::Typography => show_typography_section(ui, config, p, action),
        SettingsSection::Chat => show_chat_section(ui, config, p, action),
        SettingsSection::Notifications => show_notifications_section(ui, config, p, action),
        SettingsSection::BetterPaseo => show_better_paseo_section(ui, config, p, action),
        SettingsSection::Sidebar => show_sidebar_section(ui, config, p, action),
        SettingsSection::Agents => action.daemon_patch = daemon_settings::show(ui, p, daemon),
        SettingsSection::Skills => {
            show_skills_section(ui, p, connection.0, paseo_skills_supported, action)
        }
        SettingsSection::Budgets => show_budgets_section(ui, config, p, action),
        SettingsSection::Git => show_git_section(ui, p, &config.daemon_url, daemon.config, action),
        SettingsSection::Plugins => show_plugins_section(ui, config, p, plugins_view, action),
        SettingsSection::Connection => {
            show_connection_section(
                ui,
                config,
                p,
                connection,
                url_draft,
                password_draft,
                action,
            );
        }
        SettingsSection::Updates => show_updates_section(ui, config, p, build, action),
    }
}

/// What a click opened on a plugin's row, for as long as the window is open.
#[derive(Clone, Default)]
struct OpenPlugin {
    logs: Option<String>,
    /// The plugin whose removal waits for a second click.
    removing: Option<String>,
}

/// Plugins whose built-in UI also works on a daemon that does not have them.
const STANDALONE_UIS: [(&str, &str); 3] = [
    ("better-paseo", "Better Paseo"),
    ("nested-workspaces", "Nested workspaces"),
    ("paseo-yolo", "YOLO mode"),
];

/// What the app's own UI for a plugin covers.
fn builtin_ui_summary(plugin_id: &str) -> Option<&'static str> {
    Some(match plugin_id {
        "paseo-subscriptions" => {
            "Sidebar page, account cards and the account menu of the message box."
        }
        "paseo-alias" => "Sidebar page, slash suggestions and expanded drafts.",
        "paseo-cleanup" => "Sidebar page and the scan for stuck subagents.",
        "paseo-yolo" => "Auto-approve agent permission requests in this app.",
        "better-paseo" => "Tasks board, timeline steps, details panel and /bp-timeline.",
        "paseo-daybreak" => {
            "The switch in the message box of Codex agents and the /daybreak command."
        }
        "nested-workspaces" => "Projects inside projects in the sidebar and in Resources.",
        _ => return None,
    })
}

fn plugin_title(plugin: &PluginListItem) -> &str {
    plugin.name.as_deref().unwrap_or(&plugin.id)
}

fn show_plugins_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    view: PluginsView<'_>,
    action: &mut SettingsAction,
) {
    let refresh_at = Pos2::new(ui.max_rect().right() - 13.0, ui.cursor().top() + ui_row(10.0));
    section_heading(
        ui,
        p,
        "Installed",
        "The switch runs a plugin on the daemon. The menu picks the UI that the app shows for it.",
    );
    let refresh = IconButton::new(Icon::RefreshCw, "Read the list again").small();
    if refresh.show_at(ui, p, refresh_at, ui.scope_id().with("refresh_plugins")).clicked() {
        action.plugin_action = Some(PluginAction::RefreshList);
    }
    let mut plugins: Vec<(&PluginListItem, bool)> = view
        .plugins
        .iter()
        .map(|plugin| {
            let has_code = !plugin.path.is_empty()
                && find_client_entry(Path::new(&plugin.path)).is_some();
            (plugin, has_code)
        })
        .collect();
    plugins.sort_by_cached_key(|(plugin, _)| plugin_title(plugin).to_lowercase());

    let key = egui::Id::unique("settings/open_plugin");
    let mut open = ui.data(|data| data.get_temp::<OpenPlugin>(key)).unwrap_or_default();
    let search_key = ui.make_persistent_id("plugin_search_query");
    let mut search = ui.data(|data| data.get_temp::<String>(search_key)).unwrap_or_default();
    card(ui, p, |ui| {
        let width = ui.available_width();
        text_field(
            ui,
            p,
            "plugin_search",
            &mut search,
            "Search plugins by name or ID",
            width,
            FieldStyle::default(),
        );
        ui.add_space(8.0);

        let query = search.trim().to_lowercase();
        let matches = |value: &str| query.is_empty() || value.to_lowercase().contains(&query);
        let installed = plugins.iter().filter(|(plugin, _)| {
            matches(plugin_title(plugin)) || matches(&plugin.id)
        });
        let standalone = STANDALONE_UIS.into_iter().filter(|(id, title)| {
            !plugins.iter().any(|(plugin, _)| plugin.id == *id)
                && (matches(title) || matches(id))
        });
        let mut installed = installed.peekable();
        let mut standalone = standalone.peekable();
        if installed.peek().is_none() && standalone.peek().is_none() {
            ui.label(muted(p, "No matching plugins."));
        } else if plugins.is_empty() && query.is_empty() {
            ui.label(muted(p, "The daemon reports no plugins."));
        }
        let has_installed = installed.peek().is_some();
        for (i, &(plugin, has_code)) in installed.enumerate() {
            if i > 0 {
                row_rule(ui, p);
            }
            show_plugin(ui, config, p, plugin, has_code, view, &mut open, action);
            if open.logs.as_ref() == Some(&plugin.id) {
                ui.add_space(12.0);
                if show_plugin_logs(ui, p, view.logs.get(&plugin.id).map(Vec::as_slice)) {
                    open.logs = None;
                }
            }
        }
        for (i, (id, title)) in standalone.enumerate() {
            if i > 0 || has_installed || query.is_empty() {
                row_rule(ui, p);
            }
            let summary = builtin_ui_summary(id).unwrap_or_default();
            let detail = format!("Not on this daemon. {summary}");
            setting_row(ui, p, title, &detail, |ui| {
                action.config_changed |= plugin_ui_picker(ui, config, p, id, false, None);
            });
        }
    });
    ui.data_mut(|data| {
        data.insert_temp(key, open);
        data.insert_temp(search_key, search);
    });

    section_gap(ui);
    section_heading(
        ui,
        p,
        "Compiled plugins",
        "Experimental. Porffor builds the client code of a plugin into a library that the app loads.",
    );
    card(ui, p, |ui| {
        let title = "Run compiled plugins";
        let folder = home_relative(&AppConfig::aot_cache_dir());
        setting_row(ui, p, title, &format!("Loads the libraries in {folder}."), |ui| {
            action.config_changed |=
                toggle_switch(ui, p, &mut config.experimental_aot_plugins, title);
        });
        if config.experimental_aot_plugins {
            row_rule(ui, p);
            let count = plugins.iter().filter(|(plugin, has_code)| plugin.enabled && *has_code).count();
            let summary = if count == 0 {
                "No enabled plugin has client code.".to_owned()
            } else {
                format!("{} with client code.", plural(count, "plugin"))
            };
            setting_row(ui, p, "Build from source", &summary, |ui| {
                ui.add_enabled_ui(count > 0, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Compile all").show(ui, p).clicked() {
                        action.plugin_action = Some(PluginAction::CompileAllAot);
                    }
                });
            });
        }
        row_rule(ui, p);
        show_plugin_catalog(ui, config, p, view.catalog, action);
    });
}

/// The client bundles that the daemon reports, for looking into plugins.
fn show_plugin_catalog(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    catalog: &[PluginCatalogEntry],
    action: &mut SettingsAction,
) {
    let title = "Plugin catalog";
    let mut read = false;
    let subtitle = match catalog.len() {
        count if count > 0 && config.experimental_plugin_catalog => {
            format!("The daemon reports client bundles for {}.", plural(count, "plugin"))
        }
        _ => "Lists the client bundles the daemon reports.".to_owned(),
    };
    setting_row(ui, p, title, &subtitle, |ui| {
        if toggle_switch(ui, p, &mut config.experimental_plugin_catalog, title) {
            action.config_changed = true;
            read = config.experimental_plugin_catalog;
        }
        if config.experimental_plugin_catalog {
            ui.add_space(8.0);
            let again = IconButton::new(Icon::RefreshCw, "Read the catalog again").small();
            read |= again.show(ui, p).clicked();
        }
    });
    if read {
        action.plugin_action = Some(PluginAction::FetchCatalog);
    }
    if !config.experimental_plugin_catalog || catalog.is_empty() {
        return;
    }
    ui.add_space(8.0);
    for entry in catalog {
        let size = Vec2::new(ui.available_width(), ui_row(24.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let cy = rect.center().y;
        let figure = match &entry.client_bundle {
            Some(code) => format_memory(code.len() as u64),
            None => "No client code".to_owned(),
        };
        let font = ui_font(Weight::Regular, 12.0);
        let at = Pos2::new(rect.right(), cy);
        let align = Align2::RIGHT_CENTER;
        let taken =
            paint_cached_text(ui.painter(), at, align, figure, font.clone(), p.foreground_muted);
        let room = rect.width() - taken.width() - 16.0;
        paint_truncated_text(ui.painter(), rect.left(), cy, room, &entry.id, font, p.foreground);
    }
}

/// Why a plugin's own UI does not show, in place of the plugin's description.
#[derive(Debug, PartialEq, Eq)]
struct UiProblem {
    text: String,
    failed: bool,
    /// Whether compiling the plugin is the way out.
    compile: bool,
}

/// What keeps the compiled UI of a plugin from showing. A library that is about to load is no
/// problem.
fn compiled_ui_problem(
    compiled_on: bool,
    status: Option<&AotPluginStatusView>,
) -> Option<UiProblem> {
    let problem = |text: &str, compile| UiProblem { text: text.to_owned(), failed: false, compile };
    if !compiled_on {
        return Some(problem("Its UI needs compiled plugins, which are off.", false));
    }
    let status = status?;
    match &status.status {
        AotLoadStatus::Loaded => None,
        AotLoadStatus::Idle if status.so_path.is_some() => None,
        AotLoadStatus::Idle => Some(problem("Its UI is not compiled yet.", true)),
        AotLoadStatus::Compiling => Some(problem("Compiling its UI", false)),
        AotLoadStatus::Failed(error) => Some(UiProblem {
            text: format!("Its UI failed: {error}"),
            failed: true,
            compile: true,
        }),
    }
}

/// A plugin with its UI, a menu of what else can be done with it, and its switch. The second line
/// describes the plugin unless something is wrong.
#[allow(clippy::too_many_arguments)]
fn show_plugin(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    plugin: &PluginListItem,
    has_code: bool,
    view: PluginsView<'_>,
    open: &mut OpenPlugin,
    action: &mut SettingsAction,
) {
    let id = &plugin.id;
    let title = plugin_title(plugin);
    let status = view.aot_statuses.iter().find(|status| &status.plugin_id == id);
    let runs_own_ui =
        plugin.enabled && has_code && config.plugin_ui_mode(id) == PluginUiMode::Plugin;
    let problem = runs_own_ui
        .then(|| compiled_ui_problem(config.experimental_aot_plugins, status))
        .flatten();
    let loaded = status.filter(|status| {
        runs_own_ui && problem.is_none() && status.status == AotLoadStatus::Loaded
    });
    let error = plugin.error.as_deref().filter(|error| !error.trim().is_empty());
    let (detail, color) = if let Some(error) = error {
        (format!("Failed: {error}"), Tone::Danger.color(p))
    } else if plugin.status == "failed" {
        ("Failed".to_owned(), Tone::Danger.color(p))
    } else if let Some(problem) = &problem {
        let color = if problem.failed { Tone::Danger.color(p) } else { p.foreground_muted };
        (problem.text.clone(), color)
    } else {
        let own = plugin.description.as_deref().filter(|text| !text.trim().is_empty());
        let text = own.or_else(|| builtin_ui_summary(id)).map(ToOwned::to_owned);
        (text.unwrap_or_else(|| home_relative(Path::new(&plugin.path))), p.foreground_muted)
    };
    let detail = single_line_summary(&detail, 400);
    let text = setting_row_with(ui, p, (title, &detail, color), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if open.removing.as_ref() == Some(id) {
            if let Some(remove) = confirm_removal(ui, p, "Remove") {
                open.removing = None;
                action.plugin_action = remove.then(|| PluginAction::Remove(id.clone()));
            }
            return;
        }
        let mut enabled = plugin.enabled;
        // The daemon needs a required plugin, so it can be neither turned off nor removed.
        ui.add_enabled_ui(plugin.required != Some(true), |ui| {
            if toggle_switch(ui, p, &mut enabled, title) {
                action.plugin_action = Some(PluginAction::SetEnabled(id.clone(), enabled));
            }
        });
        ui.add_space(8.0);
        let more = IconButton::new(Icon::Ellipsis, "More").small().show(ui, p);
        egui::Popup::menu(&more).align(egui::RectAlign::BOTTOM_END).gap(4.0).show(|ui| {
            ui.set_min_width(170.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(loaded) = loaded {
                compiled_plugin_rows(ui, config, p, loaded, view.aot_themes, action);
                menu_separator(ui, p);
            }
            plugin_rows(ui, p, plugin, open, action);
        });
        ui.add_space(4.0);
        if BuiltinPluginUisConfig::has_builtin(id)
            || has_code
            || config.disabled_plugin_uis.contains(id)
        {
            action.config_changed |= plugin_ui_picker(ui, config, p, id, has_code, loaded);
        }
        if problem.as_ref().is_some_and(|problem| problem.compile) {
            ui.add_space(4.0);
            if TextButton::new(ButtonKind::Secondary, "Compile").show(ui, p).clicked() {
                action.plugin_action = Some(PluginAction::CompileAot(id.clone()));
            }
        }
    });
    show_cut_detail(ui, p, text, ("plugin", id), &detail, color);
}

/// The menu rows for a compiled UI that is loaded.
fn compiled_plugin_rows(
    ui: &mut Ui,
    config: &AppConfig,
    p: &Palette,
    loaded: &AotPluginStatusView,
    themes: &[(String, AotPluginTheme)],
    action: &mut SettingsAction,
) {
    let id = &loaded.plugin_id;
    let mut row = |ui: &mut Ui, icon, label: &str, detail: &str, picked: PluginAction| {
        let row = MenuRow { icon: Some(icon), label, detail, ..Default::default() };
        if menu_row(ui, p, row).clicked() {
            action.plugin_action = Some(picked);
        }
    };
    let first = loaded.first_screen_id.as_ref();
    if let Some(screen) = first {
        let open = PluginAction::OpenAotScreen(id.clone(), screen.clone());
        row(ui, Icon::ExternalLink, "Open", "", open);
    }
    if let Some(screen) = loaded.settings_screen_id.as_ref().filter(|screen| Some(*screen) != first) {
        let open = PluginAction::OpenAotScreen(id.clone(), screen.clone());
        row(ui, Icon::Settings, "Settings", "", open);
    }
    let mut own = themes.iter().filter(|(plugin_id, _)| plugin_id == id).map(|(_, theme)| theme);
    let in_use = |theme: &AotPluginTheme| config.active_plugin_theme.as_ref() == Some(&theme.id);
    if !own.clone().any(in_use)
        && let Some(theme) = own.next()
    {
        let label = format!("Use {}", theme.name);
        row(ui, Icon::Palette, &label, "Theme", PluginAction::ApplyPluginTheme(theme.clone()));
    }
    row(ui, Icon::Wrench, "Recompile", "", PluginAction::CompileAot(id.clone()));
}

/// What a compiled UI consists of, such as "1 screen, 2 themes".
fn compiled_ui_summary(loaded: &AotPluginStatusView) -> String {
    let parts: Vec<String> = [
        (loaded.screen_count, "screen"),
        (loaded.composer_count, "composer item"),
        (loaded.command_count, "command"),
        (loaded.theme_count, "theme"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, name)| plural(count, name))
    .collect();
    parts.join(", ")
}

/// The menu rows that every plugin has.
fn plugin_rows(
    ui: &mut Ui,
    p: &Palette,
    plugin: &PluginListItem,
    open: &mut OpenPlugin,
    action: &mut SettingsAction,
) {
    let id = &plugin.id;
    let shown = open.logs.as_ref() == Some(id);
    let log = MenuRow {
        icon: Some(Icon::SquareTerminal),
        label: if shown { "Hide the log" } else { "Show the log" },
        ..Default::default()
    };
    if menu_row(ui, p, log).clicked() {
        open.logs = (!shown).then(|| id.clone());
        if !shown {
            action.plugin_action = Some(PluginAction::FetchLogs(id.clone()));
        }
    }
    let restart =
        MenuRow { icon: Some(Icon::RotateCcw), label: "Restart", ..Default::default() };
    if menu_row(ui, p, restart).clicked() {
        action.plugin_action = Some(PluginAction::Reload(id.clone()));
    }
    if plugin.required == Some(true) {
        return;
    }
    menu_separator(ui, p);
    let remove =
        MenuRow { icon: Some(Icon::Trash), label: "Remove", danger: true, ..Default::default() };
    if menu_row(ui, p, remove).clicked() {
        open.removing = Some(id.clone());
    }
}

/// Picks which UI the app shows for a plugin. Returns whether the choice changed.
fn plugin_ui_picker(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    id: &str,
    has_code: bool,
    loaded: Option<&AotPluginStatusView>,
) -> bool {
    let mode = config.plugin_ui_mode(id);
    let builtin = builtin_ui_summary(id);
    let covers = match mode {
        PluginUiMode::BuiltIn => builtin.unwrap_or_default().to_owned(),
        PluginUiMode::Plugin => loaded.map(compiled_ui_summary).unwrap_or_default(),
        PluginUiMode::Off => String::new(),
    };
    let style = SelectStyle {
        tooltip: if covers.is_empty() {
            "The UI that the app shows for this plugin"
        } else {
            &covers
        },
        width: Some(ui_row(108.0)),
        menu_width: 340.0,
        ..Default::default()
    };
    let compiled = if config.experimental_aot_plugins {
        "Compiled code"
    } else {
        "Compiled plugins are off"
    };
    let choices = [
        (PluginUiMode::BuiltIn, "Part of this app", builtin.is_some()),
        (PluginUiMode::Plugin, compiled, has_code || mode == PluginUiMode::Plugin),
        (PluginUiMode::Off, "", true),
    ];
    let mut picked = mode;
    select(ui, p, ("plugin_ui_mode", id), mode.label(), style, |ui| {
        for (choice, detail, offered) in choices {
            let row = MenuRow {
                label: choice.label(),
                detail,
                selected: choice == mode,
                ..Default::default()
            };
            if offered && menu_row(ui, p, row).clicked() {
                picked = choice;
            }
        }
    });
    if picked != mode {
        config.set_plugin_ui_mode(id, picked);
    }
    picked != mode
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

/// The last lines a plugin wrote, or `None` before they arrived. Returns whether to hide them.
fn show_plugin_logs(ui: &mut Ui, p: &Palette, entries: Option<&[PluginLogEntry]>) -> bool {
    const LINES: usize = 200;
    let mut hide = false;
    let frame = egui::Frame::new()
        .fill(p.surface0)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(muted(p, "Log"));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                hide = IconButton::new(Icon::X, "Hide the log").tiny().show(ui, p).clicked();
            });
        });
        ui.add_space(4.0);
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
    hide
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
    section_heading(ui, p, "Motion", "Everything answers in the same frame either way.");
    card(ui, p, |ui| {
        let title = "Animate the interface";
        let detail = "Pages, rows, panels and menus glide into place, and a finished agent throws sparks.";
        setting_row(ui, p, title, detail, |ui| {
            action.config_changed |= toggle_switch(ui, p, &mut config.animate_interface, title);
        });
        row_rule(ui, p);
        let title = "Animate the new conversation page";
        let detail = "The turbine speeds up as the pointer approaches and stops after it rests.";
        setting_row(ui, p, title, detail, |ui| {
            action.config_changed |= toggle_switch(ui, p, &mut config.animate_home, title);
        });
    });
    section_gap(ui);
    section_heading(ui, p, "Conversation", "What surrounds the messages.");
    card(ui, p, |ui| {
        let title = "Overview card";
        let detail = "Changes, context, tasks and subagents beside a conversation in a wide window.";
        setting_row(ui, p, title, detail, |ui| {
            action.config_changed |= toggle_switch(ui, p, &mut config.show_overview, title);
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
            config.send_behavior.description(config.send_shortcut),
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

#[derive(Clone)]
struct BudgetDraft {
    saved: crate::budgets::BudgetSettings,
    tokens: String,
    usd: String,
    stop_running: bool,
}

impl BudgetDraft {
    fn new(saved: crate::budgets::BudgetSettings) -> Self {
        Self {
            saved,
            tokens: (saved.tokens > 0).then(|| saved.tokens.to_string()).unwrap_or_default(),
            usd: (saved.usd > 0.0).then(|| saved.usd.to_string()).unwrap_or_default(),
            stop_running: saved.stop_running,
        }
    }

    fn settings(&self) -> Option<crate::budgets::BudgetSettings> {
        let tokens = self.tokens.trim();
        let usd = self.usd.trim();
        let tokens = if tokens.is_empty() { 0 } else { tokens.parse().ok()? };
        let usd = if usd.is_empty() { 0.0 } else { usd.parse::<f64>().ok()? };
        (usd.is_finite() && usd >= 0.0).then_some(crate::budgets::BudgetSettings {
            tokens,
            usd,
            stop_running: self.stop_running,
        })
    }
}

fn show_skills_section(
    ui: &mut Ui,
    p: &Palette,
    connection: ConnectionTone,
    paseo_skills_supported: bool,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Skills", "Install bundled skills for your agents.");
    card(ui, p, |ui| {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            setting_row(ui, p, "TPUI", "Control tab groups on this computer.", |ui| {
                action.install_tpui_skills |= TextButton::new(ButtonKind::Secondary, "Install TPUI skills")
                    .show(ui, p)
                    .clicked();
            });
            row_rule(ui, p);
        }
        let description = match connection {
            ConnectionTone::Connecting | ConnectionTone::Offline => "Connect to a Paseo daemon to install.",
            ConnectionTone::Connected if !paseo_skills_supported => "Requires a daemon with skill management.",
            ConnectionTone::Connected => "Install help, plugin, and orchestration skills on the daemon.",
        };
        setting_row(ui, p, "Paseo", description, |ui| {
            ui.add_enabled_ui(
                connection == ConnectionTone::Connected && paseo_skills_supported,
                |ui| {
                    action.install_paseo_skills |= TextButton::new(ButtonKind::Secondary, "Install Paseo skills")
                        .show(ui, p)
                        .clicked();
                },
            );
        });
    });
}

fn show_budgets_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Budgets", "Limits for each agent session on the connected daemon.");
    let id = ui.make_persistent_id("budget_draft");
    let mut draft = ui.data(|data| data.get_temp::<BudgetDraft>(id))
        .filter(|draft| draft.saved == config.budgets)
        .unwrap_or_else(|| BudgetDraft::new(config.budgets));

    card(ui, p, |ui| {
        let width = ui.available_width();
        field_label(ui, p, "Session tokens");
        text_field(
            ui, p, "budget_tokens", &mut draft.tokens, "Unlimited", width, FieldStyle::default(),
        );
        ui.add_space(14.0);
        field_label(ui, p, "Session cost (USD)");
        text_field(
            ui, p, "budget_usd", &mut draft.usd, "Unlimited", width, FieldStyle::default(),
        );
        row_rule(ui, p);
        setting_row(ui, p, "Stop the active turn", "Request a stop in addition to showing a warning.", |ui| {
            toggle_switch(ui, p, &mut draft.stop_running, "Stop the active turn");
        });
        row_rule(ui, p);
        ui.label(muted(
            p,
            "Blank or zero means unlimited. Usage can be missing, rounded or reported after a turn ends. \
             A stop requires TPUI to stay connected and may arrive after additional usage.",
        ));
        ui.add_space(14.0);
        let pending = draft.settings();
        if pending.is_none() {
            ui.label(muted(p, "Enter a whole token count and a nonnegative cost."));
            ui.add_space(6.0);
        }
        ui.add_enabled_ui(pending.is_some_and(|settings| settings != config.budgets), |ui| {
            if TextButton::new(ButtonKind::Primary, "Apply budgets").show(ui, p).clicked()
                && let Some(settings) = pending
            {
                config.budgets = settings;
                draft = BudgetDraft::new(settings);
                action.config_changed = true;
            }
        });
    });
    ui.data_mut(|data| data.insert_temp(id, draft));
}

fn show_notifications_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Notifications", "How agents reach you while you look at another window.");
    let mut changed = false;
    ui.add_enabled_ui(alerts::SUPPORTED, |ui| {
        card(ui, p, |ui| {
            let hint = if alerts::SUPPORTED {
                "Off leaves them to your phone, if it is paired."
            } else {
                "This system is not supported yet."
            };
            setting_row(ui, p, "Desktop notifications", hint, |ui| {
                changed |= toggle_switch(ui, p, &mut config.desktop_alerts, "Desktop notifications");
            });
            row_rule(ui, p);
            ui.add_enabled_ui(config.desktop_alerts, |ui| {
                let sound = &mut config.alerts.sound;
                setting_row(ui, p, "Sound", "Plays with each notification.", |ui| {
                    changed |= toggle_switch(ui, p, sound, "Sound");
                });
                row_rule(ui, p);
                setting_row(ui, p, "Test", "Shows one as it is set up here.", |ui| {
                    let send = TextButton::new(ButtonKind::Secondary, "Send a notification");
                    action.test_alert |= send.show(ui, p).clicked();
                });
            });
        });

        section_gap(ui);
        section_heading(ui, p, "Reasons", "What you are told about.");
        ui.add_enabled_ui(config.desktop_alerts, |ui| {
            card(ui, p, |ui| {
                let reasons = &mut config.alerts;
                for (n, (on, title, hint)) in [
                    (
                        &mut reasons.permission,
                        "Agent needs you",
                        "It asks for permission or has a question.",
                    ),
                    (&mut reasons.error, "Agent failed", "It stopped with an error."),
                    (&mut reasons.finished, "Agent finished", "Its turn is over."),
                    (&mut reasons.plugins, "Plugins", "Whatever an installed plugin reports."),
                ]
                .into_iter()
                .enumerate()
                {
                    if n > 0 {
                        row_rule(ui, p);
                    }
                    setting_row(ui, p, title, hint, |ui| changed |= toggle_switch(ui, p, on, title));
                }
            });
        });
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
            "Names",
            "Branch falls back to the title where there is none.",
            |ui| {
                let choices = WorkspaceNames::ALL.map(|c| (c, c.label()));
                if let Some(next) = segmented_control(ui, p, &choices, config.workspace_names) {
                    config.workspace_names = next;
                    changed = true;
                }
            },
        );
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

fn show_connection_section(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    connection: (ConnectionTone, &str),
    url_draft: &mut String,
    password_draft: &mut String,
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
}

fn show_git_section(
    ui: &mut Ui,
    p: &Palette,
    daemon_url: &str,
    daemon: Option<&mut DaemonConfig>,
    action: &mut SettingsAction,
) {
    let worktrees = daemon.as_ref().and_then(|config| config.worktrees.clone());
    section_heading(ui, p, "Git", "What the daemon runs for git commands.");
    card(ui, p, |ui| {
        let connected = daemon.is_some();
        let offered = daemon.and_then(|config| config.git.as_mut()?.use_ugit.as_mut());
        let subtitle = match (&offered, connected) {
            (Some(_), _) => "Runs ugit in place of git.",
            (None, true) => "This daemon only runs git.",
            (None, false) => "Not connected.",
        };
        let mut not_offered = true;
        let (offered, use_ugit) = (offered.is_some(), offered.unwrap_or(&mut not_offered));
        setting_row(ui, p, "Use ugit", subtitle, |ui| {
            ui.add_enabled_ui(offered, |ui| {
                if toggle_switch(ui, p, use_ugit, "Use ugit") {
                    action.daemon_patch = Some(json!({ "git": { "useUgit": *use_ugit } }));
                }
            });
        });
    });
    section_gap(ui);
    show_worktree_settings(ui, p, daemon_url, worktrees.as_ref(), action);
}

fn show_worktree_settings(
    ui: &mut Ui,
    p: &Palette,
    daemon_url: &str,
    worktrees: Option<&WorktreeSettings>,
    action: &mut SettingsAction,
) {
    section_heading(ui, p, "Worktrees", "Where Paseo creates managed worktrees.");
    card(ui, p, |ui| {
        let Some(worktrees) = worktrees else {
            ui.label(muted(p, "Requires a connected daemon that supports this setting."));
            return;
        };
        let saved = worktrees.root.as_deref().unwrap_or_default();
        let id = ui.make_persistent_id(("worktrees_root_draft", daemon_url));
        let mut draft = ui.data(|data| data.get_temp::<(String, String)>(id))
            .filter(|(previous, _)| previous == saved)
            .map(|(_, draft)| draft)
            .unwrap_or_else(|| saved.to_owned());
        field_label(ui, p, "Worktree directory");
        text_field(
            ui, p, "worktrees_root", &mut draft, "Paseo home / worktrees",
            ui.available_width(), FieldStyle::default(),
        );
        ui.label(muted(p, "Leave blank to use the default. Changing this directory requires a daemon restart."));
        if worktrees.restart_required {
            ui.label(muted(p, "Restart the daemon to use the saved directory."));
        }
        let value = draft.trim();
        let root = if value.is_empty() { None } else { Some(value) };
        ui.add_enabled_ui(root != worktrees.root.as_deref(), |ui| {
            if TextButton::new(ButtonKind::Primary, "Save directory").show(ui, p).clicked() {
                action.daemon_patch = Some(json!({ "worktrees": { "root": root } }));
            }
        });
        ui.data_mut(|data| data.insert_temp(id, (saved.to_owned(), draft)));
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

pub(super) fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(ui_font(Weight::Medium, 13.0))
            .color(p.foreground),
    );
    ui.add_space(6.0);
}

pub(super) fn section_gap(ui: &mut Ui) {
    ui.add_space(28.0);
}

fn heading_font() -> egui::FontId {
    ui_font(Weight::SemiBold, 15.0)
}

pub(super) fn section_heading(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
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
pub(super) fn row_rule(ui: &mut Ui, p: &Palette) {
    ui.add_space(12.0);
    hairline(ui, p);
    ui.add_space(12.0);
}

/// A title over a one-line description, with a control centred at the right edge. In a narrow
/// card the control moves below the text.
pub(super) fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_with(ui, p, (title, subtitle, p.foreground_muted), control);
}

/// A [`setting_row`] with a description in its own colour. Returns where the text is.
pub(super) fn setting_row_with(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn status(status: AotLoadStatus, built: bool) -> AotPluginStatusView {
        AotPluginStatusView {
            plugin_id: "a".into(),
            status,
            so_path: built.then(|| "a.so".into()),
            screen_count: 0,
            composer_count: 0,
            command_count: 0,
            theme_count: 0,
            first_screen_id: None,
            settings_screen_id: None,
        }
    }

    #[test]
    fn every_built_in_ui_says_what_it_covers() {
        for id in [
            "paseo-subscriptions",
            "paseo-alias",
            "paseo-cleanup",
            "paseo-yolo",
            "better-paseo",
            "paseo-daybreak",
            "nested-workspaces",
            "windows-2000-theme",
        ] {
            let builtin = BuiltinPluginUisConfig::has_builtin(id);
            assert_eq!(builtin_ui_summary(id).is_some(), builtin, "{id}");
        }
    }

    #[test]
    fn a_plugin_row_offers_to_compile_only_where_that_helps() {
        let problem = |on, status: Option<AotPluginStatusView>| {
            compiled_ui_problem(on, status.as_ref()).map(|p| (p.failed, p.compile))
        };
        assert_eq!(problem(false, None), Some((false, false)));
        assert_eq!(problem(true, None), None, "the app has not looked for a library yet");
        assert_eq!(problem(true, Some(status(AotLoadStatus::Loaded, true))), None);
        assert_eq!(problem(true, Some(status(AotLoadStatus::Idle, true))), None, "about to load");
        assert_eq!(problem(true, Some(status(AotLoadStatus::Idle, false))), Some((false, true)));
        assert_eq!(problem(true, Some(status(AotLoadStatus::Compiling, false))), Some((false, false)));
        let failed = AotLoadStatus::Failed("no such file".into());
        assert_eq!(problem(true, Some(status(failed, true))), Some((true, true)));
    }

    /// The Plugins section with one plugin, clicked by the names of its controls.
    struct Section {
        ctx: egui::Context,
        plugins: [PluginListItem; 1],
        config: AppConfig,
        controls: Vec<(String, Pos2)>,
        actions: Vec<PluginAction>,
        changed: bool,
        time: f64,
    }

    impl Section {
        fn new() -> Self {
            let plugin = PluginListItem {
                id: "paseo-alias".into(),
                name: Some("Alias".into()),
                enabled: true,
                status: "running".into(),
                ..Default::default()
            };
            Self::with_settings(AppConfig::default(), [plugin])
        }

        fn with_settings(config: AppConfig, plugins: [PluginListItem; 1]) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut section = Self {
                ctx,
                plugins,
                config,
                controls: Vec::new(),
                actions: Vec::new(),
                changed: false,
                time: 0.0,
            };
            section.pass(Vec::new());
            section
        }

        fn pass(&mut self, events: Vec<egui::Event>) {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let logs = HashMap::new();
            let view = PluginsView {
                plugins: &self.plugins,
                catalog: &[],
                logs: &logs,
                aot_statuses: &[],
                aot_themes: &[],
            };
            let mut action = SettingsAction::default();
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_width(660.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let p = Palette::for_theme(ThemeKind::Light);
                show_plugins_section(ui, &mut self.config, &p, view, &mut action);
            });
            let update = output.platform_output.accesskit_update.take().expect("accessible names");
            output.drop_without_applying_deltas();
            let named = |(_, node): &(_, egui::accesskit::Node)| {
                let at = node.bounds()?;
                let center = Pos2::new((at.x0 + at.x1) as f32, (at.y0 + at.y1) as f32) * 0.5;
                Some((node.label()?.to_owned(), center))
            };
            self.controls = update.nodes.iter().filter_map(named).collect();
            self.actions.extend(action.plugin_action);
            self.changed |= action.config_changed;
        }

        fn click(&mut self, name: &str) {
            // The topmost one is in the plugin row.
            let named = self.controls.iter().filter(|(control, _)| control == name);
            let pos = named.map(|(_, at)| *at).min_by(|a, b| a.y.total_cmp(&b.y));
            let pos = pos.unwrap_or_else(|| panic!("no {name} in {:?}", self.controls));
            // Long enough after the last click that the two are no double click.
            self.time += 1.0;
            self.pass(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.pass(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            // A menu is measured before it shows.
            for _ in 0..2 {
                self.pass(Vec::new());
            }
        }
    }

    #[test]
    fn a_plugin_is_listed_once_and_its_menu_picks_its_ui() {
        let mut section = Section::new();
        let switches = section.controls.iter().filter(|(name, _)| name == "Alias").count();
        assert_eq!(switches, 1);
        section.click("Built-in UI");
        section.click("No UI");
        assert_eq!(section.config.plugin_ui_mode("paseo-alias"), PluginUiMode::Off);
        assert!(section.changed && section.actions.is_empty());
    }

    #[test]
    fn plugin_controls_stay_independent_after_settings_reload() {
        let id = "paseo-alias";
        let reload = |section: &Section| {
            let json = serde_json::to_string(&section.config).unwrap();
            let config = serde_json::from_str(&json).unwrap();
            Section::with_settings(config, section.plugins.clone())
        };

        let mut section = Section::new();
        let plugin_dir =
            std::env::temp_dir().join(format!("tpui-settings-plugin-{}", std::process::id()));
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join("index.client.ts"), "").unwrap();
        section.plugins[0].path = plugin_dir.to_str().unwrap().into();
        section.pass(Vec::new());

        section.click("Run compiled plugins");
        let mut section = reload(&section);
        assert!(section.config.experimental_aot_plugins);
        assert!(section.config.builtin_plugin_uis.uses_builtin_for(id));

        section.click("Built-in UI");
        section.click("Plugin UI");
        let mut section = reload(&section);
        assert!(section.config.uses_compiled_plugin_ui(id));
        assert!(section.controls.iter().any(|(name, _)| name == "Plugin UI"));

        section.click("Run compiled plugins");
        let mut section = reload(&section);
        assert!(!section.config.experimental_aot_plugins);
        assert!(!section.config.uses_compiled_plugin_ui(id));
        assert!(!section.config.builtin_plugin_uis.uses_builtin_for(id));
        assert!(section.controls.iter().any(|(name, _)| name == "Plugin UI"));

        section.click("Run compiled plugins");
        section.click("Plugin UI");
        section.click("No UI");
        let mut section = reload(&section);
        assert!(section.config.experimental_aot_plugins);
        assert!(!section.config.uses_compiled_plugin_ui(id));
        assert!(!section.config.builtin_plugin_uis.uses_builtin_for(id));
        assert!(section.controls.iter().any(|(name, _)| name == "No UI"));

        section.click("Alias");
        assert!(matches!(
            &section.actions[..],
            [PluginAction::SetEnabled(plugin_id, false)] if plugin_id == id
        ));
        assert!(!section.changed);
        section.plugins[0].enabled = false;
        section.plugins[0].status = "disabled".into();
        let mut section = reload(&section);
        section.click("Alias");
        assert!(matches!(
            &section.actions[..],
            [PluginAction::SetEnabled(plugin_id, true)] if plugin_id == id
        ));
        assert!(!section.changed);

        section.click("No UI");
        section.click("Built-in UI");
        section.click("Run compiled plugins");
        let section = reload(&section);
        std::fs::remove_file(plugin_dir.join("index.client.ts")).unwrap();
        std::fs::remove_dir(plugin_dir).unwrap();
        assert!(!section.config.experimental_aot_plugins);
        assert!(section.config.builtin_plugin_uis.uses_builtin_for(id));
        assert!(section.controls.iter().any(|(name, _)| name == "Built-in UI"));
    }

    #[test]
    fn a_plugin_is_removed_only_after_a_question() {
        let mut section = Section::new();
        section.click("More");
        section.click("Remove");
        assert!(section.actions.is_empty(), "{:?}", section.actions);
        section.click("Remove");
        assert!(matches!(&section.actions[..], [PluginAction::Remove(id)] if id == "paseo-alias"));
    }
}
