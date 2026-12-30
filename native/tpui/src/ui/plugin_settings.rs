//! Settings → Plugins: the plugins of the daemon and the app's own UIs. Each has a small drawing of
//! the window in which the parts that it adds to are lit.

use crate::config::{AppConfig, PluginUiMode};
use crate::flow;
use crate::icons::Icon;
use crate::plugin_aot::{AotLoadStatus, AotPluginStatusView, AotPluginTheme, find_client_entry};
use crate::plugins::{PluginCatalogEntry, PluginListItem, PluginLogEntry};
use crate::state::{ActiveView, home_relative, plural};
use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::plugins::list_card;
use crate::ui::processes::format_memory;
use crate::ui::settings::{
    PluginAction, PluginsView, STACK_ROW_WIDTH, SettingsAction, heading_font, row_rule,
    section_gap, section_heading, setting_row,
};
use crate::ui::widgets::{
    CONTROL_HEIGHT, ButtonKind, IconButton, TextButton, Tone, card, confirm_removal, copy_button, hairline, muted,
    paint_cached_text, paint_hover, paint_icon, paint_truncated_text, pointer_in, search_field,
    elided_galley, notice, segmented_control, single_line_summary, titled_block, toggle_switch, tooltip, wrapped_galley,
};
use egui::{
    Align, Align2, Color32, CornerRadius, Id, Layout, Pos2, Rect, Role, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2, WidgetInfo,
};
use fastframe_fonts::Weight;
use std::path::Path;

/// The room between the edge of a card and its rows.
const ROW_PAD: f32 = 16.0;

/// Window region extended by a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Place {
    /// A page, by its row in the sidebar.
    Page,
    Workspaces,
    Chat,
    Details,
    MessageBox,
    /// What drops over the chat from the top.
    Curtain,
}

impl Place {
    /// Paint order (curtain covers underlying regions).
    const ALL: [Self; 6] = [
        Self::Page,
        Self::Workspaces,
        Self::Chat,
        Self::Details,
        Self::MessageBox,
        Self::Curtain,
    ];

    /// Where the part is in a drawing of the window.
    fn within(self, window: Rect) -> Rect {
        let (x, y) = match self {
            Self::Page => (0.06..=0.25, 0.14..=0.26),
            Self::Workspaces => (0.06..=0.25, 0.38..=0.88),
            Self::Chat => (0.36..=0.69, 0.14..=0.66),
            Self::Details => (0.76..=0.94, 0.14..=0.88),
            Self::MessageBox => (0.36..=0.69, 0.75..=0.88),
            Self::Curtain => (0.32..=0.97, 0.05..=0.56),
        };
        let at = |x: f32, y: f32| (window.min + window.size() * Vec2::new(x, y)).round();
        Rect::from_min_max(at(*x.start(), *y.start()), at(*x.end(), *y.end()))
    }
}

/// The app's own UI for a plugin.
struct BuiltinUi {
    id: &'static str,
    name: &'static str,
    summary: &'static str,
    adds: &'static [(Place, &'static str)],
    page: Option<ActiveView>,
    /// Whether it also works on a daemon that does not have the plugin.
    standalone: bool,
}

const BUILTIN_UIS: &[BuiltinUi] = &[
    BuiltinUi {
        id: "paseo-subscriptions",
        name: "Subscriptions",
        summary: "Track account usage and switch accounts from the message box.",
        adds: &[
            (Place::Page, "Page with account cards"),
            (Place::MessageBox, "Account menu"),
        ],
        page: Some(ActiveView::Subscriptions),
        standalone: false,
    },
    BuiltinUi {
        id: "paseo-alias",
        name: "Aliases",
        summary: "Create slash commands and expand them into prompts.",
        adds: &[
            (Place::Page, "Page to edit aliases"),
            (Place::MessageBox, "Slash suggestions and expanded drafts"),
        ],
        page: Some(ActiveView::Aliases),
        standalone: false,
    },
    BuiltinUi {
        id: "paseo-cleanup",
        name: "Cleanup",
        summary: "End stuck subagents and archive what was quiet for a week.",
        adds: &[(Place::Page, "Page with stuck subagents and stale agents, workspaces and projects")],
        page: Some(ActiveView::Cleanup),
        standalone: false,
    },
    BuiltinUi {
        id: "paseo-daybreak",
        name: "Daybreak",
        summary: "Add the Daybreak switch and /daybreak command to Codex chats.",
        adds: &[
            (Place::MessageBox, "Switch for Codex agents"),
            (Place::MessageBox, "/daybreak command"),
        ],
        page: None,
        standalone: false,
    },
    BuiltinUi {
        id: "better-paseo",
        name: "Better Paseo",
        summary: "Tasks board, timeline steps, details panel and /bp-timeline.",
        adds: &[
            (Place::Page, "Tasks board"),
            (Place::Chat, "Timeline steps"),
            (Place::Details, "Details panel"),
            (Place::MessageBox, "/bp-timeline command"),
        ],
        page: Some(ActiveView::BetterPaseoTasks),
        standalone: true,
    },
    BuiltinUi {
        id: "nested-workspaces",
        name: "Nested projects",
        summary: "Projects inside projects in the sidebar and in Resources.",
        adds: &[
            (Place::Workspaces, "Projects inside projects"),
            (Place::Page, "The same nesting in Resources"),
        ],
        page: None,
        standalone: true,
    },
    BuiltinUi {
        id: "paseo-yolo",
        name: "YOLO mode",
        summary: "Auto-approve agent permission requests in this app.",
        adds: &[
            (Place::Page, "Page with the switch and waiting requests"),
            (Place::Chat, "Approval of permission requests"),
        ],
        page: Some(ActiveView::Yolo),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-skills",
        name: "Skills",
        summary: "Review installed skills and check for updates.",
        adds: &[(Place::Page, "Page with skills and their updates")],
        page: Some(ActiveView::Skills),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-schedules",
        name: "Schedules",
        summary: "Manage scheduled runs. Hiding this page keeps schedules running.",
        adds: &[(Place::Page, "Page to edit schedules and read their runs")],
        page: Some(ActiveView::Schedules),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-agent-graph",
        name: "Agent graph",
        summary: "Explore agents and their connections in 2D or 3D.",
        adds: &[(Place::Page, "Page with the galaxy of agents")],
        page: Some(ActiveView::AgentGraph),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-agent-arena",
        name: "Agent arena",
        summary: "Two agents answer the same question and a third one judges them.",
        adds: &[(Place::Page, "Page with the duel, also as a tab of the workspace")],
        page: Some(ActiveView::Arena),
        standalone: true,
    },
    BuiltinUi {
        id: crate::spydr::PLUGIN_ID,
        name: "Spydr",
        summary: "Split work into subtasks and assign them to agents.",
        adds: &[(Place::Page, "Page with the tree of a task")],
        page: Some(ActiveView::Spydr),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-resources",
        name: "Resources",
        summary: "Inspect CPU, memory and disk use by agent.",
        adds: &[
            (Place::Page, "Page with processes, folders and disk use"),
            (Place::MessageBox, "Processor use of a busy agent"),
        ],
        page: Some(ActiveView::Processes),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-map",
        name: "Map",
        summary: "See every workspace as a tile, larger after a recent visit.",
        adds: &[(Place::Page, "Page with all workspaces as tiles")],
        page: Some(ActiveView::Map),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-sweep",
        name: "Sweep",
        summary: "Go through the workspaces that were quiet for a week, and keep or archive them.",
        adds: &[(Place::Page, "Page with one quiet workspace at a time")],
        page: Some(ActiveView::Sweep),
        standalone: true,
    },
    BuiltinUi {
        id: "tpui-import-sessions",
        name: "Import sessions",
        summary: "Go on with conversations from Claude Code, Codex and other apps.",
        adds: &[
            (Place::Page, "Page to find and import sessions"),
            (Place::Page, "Button on the New workspace page"),
        ],
        page: Some(ActiveView::ImportSessions),
        standalone: true,
    },
    BuiltinUi {
        id: "quick-terminal",
        name: "Quick terminal",
        summary: "Ctrl+` slides the workspace shell down and back up. Outside text fields, ` is enough.",
        adds: &[(Place::Curtain, "Shell of the workspace")],
        page: None,
        standalone: true,
    },
    BuiltinUi {
        id: "paseo-statistics",
        name: "Statistics",
        summary: "Track tokens, costs and lines written from agent transcripts.",
        adds: &[(Place::Page, "Page with tokens, cost and lines written")],
        page: Some(ActiveView::Statistics),
        standalone: true,
    },
    BuiltinUi {
        id: crate::bug_reports::PLUGIN_ID,
        name: "Bug reports",
        summary: "Keep crash logs and have an agent take a bug to a pull request.",
        adds: &[
            (Place::Page, "Page with crashes and the bugs you report"),
            (Place::Chat, "Question after a crash"),
        ],
        page: Some(ActiveView::BugReports),
        standalone: true,
    },
];

fn builtin_ui(plugin_id: &str) -> Option<&'static BuiltinUi> {
    BUILTIN_UIS.iter().find(|ui| ui.id == plugin_id)
}

/// What clicks opened, for as long as the window is open.
#[derive(Clone, Default)]
struct Open {
    details: Option<String>,
    logs: Option<String>,
    /// The plugin whose removal waits for a second click.
    removing: Option<String>,
}

/// A daemon plugin or a built-in UI that needs no plugin.
struct Entry<'a> {
    id: &'a str,
    title: &'a str,
    plugin: Option<&'a PluginListItem>,
    builtin: Option<&'static BuiltinUi>,
    /// True if local plugin folder contains client code.
    has_code: bool,
}

impl<'a> Entry<'a> {
    fn installed(plugin: &'a PluginListItem) -> Self {
        let builtin = builtin_ui(&plugin.id);
        let name = plugin.name.as_deref().filter(|name| !name.trim().is_empty());
        Self {
            id: &plugin.id,
            title: name.or(builtin.map(|ui| ui.name)).unwrap_or(&plugin.id),
            plugin: Some(plugin),
            builtin,
            has_code: !plugin.path.is_empty()
                && find_client_entry(Path::new(&plugin.path)).is_some(),
        }
    }

    fn standalone(ui: &'static BuiltinUi) -> Self {
        Self { id: ui.id, title: ui.name, plugin: None, builtin: Some(ui), has_code: false }
    }

    fn matches(&self, query: &str) -> bool {
        [self.title, self.id].iter().any(|text| text.to_lowercase().contains(query))
    }

    fn runs(&self) -> bool {
        self.plugin.is_some_and(|plugin| plugin.enabled && failure(plugin).is_none())
    }

    /// One line on what it does.
    fn summary(&self, shown: &Shown<'_>) -> String {
        let own = self.plugin.and_then(|plugin| plugin.description.as_deref());
        let own = own.filter(|text| !text.trim().is_empty());
        if let Some(text) = own.or(self.builtin.map(|ui| ui.summary)) {
            return with_period(single_line_summary(text, 400));
        }
        if shown.adds.is_empty() {
            return "No description.".to_owned();
        }
        let adds: Vec<&str> = shown.adds.iter().map(|(_, text)| text.as_str()).collect();
        adds.join(", ")
    }
}

/// Some plugins end their description with a period and some do not. Those of settings all do.
fn with_period(mut text: String) -> String {
    if text.ends_with(|c: char| c.is_alphanumeric() || c == ')') {
        text.push('.');
    }
    text
}

fn is_starting(plugin: &PluginListItem) -> bool {
    plugin.status == "failed" && plugin.error.as_deref() == Some("Plugin is still starting")
}

/// Why the daemon could not run a plugin.
fn failure(plugin: &PluginListItem) -> Option<String> {
    if is_starting(plugin) {
        return None;
    }
    let error = plugin.error.as_deref().map(str::trim).filter(|error| !error.is_empty());
    let unknown = (plugin.status == "failed").then_some("The daemon gives no reason.");
    error.or(unknown).map(|error| single_line_summary(error, 600))
}

/// Why a plugin's own UI does not show.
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
            text: format!("Its UI failed: {}", single_line_summary(error, 600)),
            failed: true,
            compile: true,
        }),
    }
}

/// Active window extensions for an entry.
#[derive(Default)]
struct Shown<'a> {
    adds: Vec<(Option<Place>, String)>,
    /// Whether the additions are there now, and not only once the plugin runs.
    live: bool,
    problem: Option<UiProblem>,
    loaded: Option<&'a AotPluginStatusView>,
    theme: Option<&'a AotPluginTheme>,
}

impl<'a> Shown<'a> {
    fn of(entry: &Entry<'_>, config: &AppConfig, view: PluginsView<'a>) -> Self {
        match config.plugin_ui_mode(entry.id) {
            PluginUiMode::BuiltIn => {
                let Some(builtin) = entry.builtin else {
                    return Self::default();
                };
                let adds = builtin.adds.iter();
                Self {
                    adds: adds.map(|(place, text)| (Some(*place), (*text).to_owned())).collect(),
                    live: (builtin.standalone || entry.runs())
                        && (entry.id != "nested-workspaces" || config.effective_nested_workspaces()),
                    ..Default::default()
                }
            }
            PluginUiMode::Plugin if entry.has_code && entry.runs() => {
                let status = view.aot_statuses.iter().find(|status| status.plugin_id == entry.id);
                let problem = compiled_ui_problem(config.experimental_aot_plugins, status);
                let loaded = status
                    .filter(|status| problem.is_none() && status.status == AotLoadStatus::Loaded);
                let own = || view.aot_themes.iter().filter(|(id, _)| id == entry.id).map(|(_, t)| t);
                let used = own().find(|theme| config.active_plugin_theme.as_ref() == Some(&theme.id));
                Self {
                    adds: loaded.map(compiled_adds).unwrap_or_default(),
                    live: loaded.is_some(),
                    problem,
                    loaded,
                    theme: loaded.and_then(|_| used.or_else(|| own().next())),
                }
            }
            PluginUiMode::Plugin | PluginUiMode::Off => Self::default(),
        }
    }

    fn lights(&self, place: Place) -> bool {
        self.live && self.adds.iter().any(|(at, _)| *at == Some(place))
    }
}

/// Compiled UI summary (e.g. "1 page", "2 themes").
fn compiled_adds(loaded: &AotPluginStatusView) -> Vec<(Option<Place>, String)> {
    [
        (loaded.screen_count, Some(Place::Page), "page"),
        (loaded.composer_count, Some(Place::MessageBox), "message box item"),
        (loaded.command_count, None, "command"),
        (loaded.theme_count, None, "theme"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, place, name)| (place, plural(count, name)))
    .collect()
}

#[derive(Clone, Default)]
struct Browse {
    query: String,
    page: usize,
    confirm: Option<String>,
}

fn show_directory(
    ui: &mut Ui,
    p: &Palette,
    view: PluginsView<'_>,
    action: &mut SettingsAction,
    browse: &mut Browse,
) {
    let gallery = view.gallery;
    if !view.features.plugin_registry {
        ui.label(muted(p, "Connect to a daemon with plugin directory support to browse plugins."));
        browse.confirm = None;
        return;
    }
    let busy = gallery.loading || gallery.installing.is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let width = (ui.available_width() - 32.0).max(80.0);
        if search_field(ui, p, "directory_search", &mut browse.query, "Search plugins, authors or categories", width).changed() {
            browse.page = 0;
        }
        ui.add_enabled_ui(!busy, |ui| {
            if IconButton::new(Icon::RefreshCw, "Refresh the directory").small().show(ui, p).clicked() {
                action.plugin_action = Some(PluginAction::Browse);
            }
        });
    });
    ui.add_space(12.0);
    if let Some(error) = &gallery.error {
        notice(ui, p, Icon::CircleAlert, Tone::Danger, error);
        ui.add_space(12.0);
    }
    let Some(listings) = &gallery.listings else {
        if !busy && gallery.error.is_none() {
            action.plugin_action = Some(PluginAction::Browse);
        }
        if gallery.loading {
            ui.label(muted(p, "Loading the plugin directory"));
        }
        return;
    };
    if !view.features.plugin_source_installation {
        notice(ui, p, Icon::Info, Tone::Info, "This daemon cannot install plugins from the directory.");
        ui.add_space(12.0);
    }
    const PAGE: usize = 10;
    let query = browse.query.trim().to_lowercase();
    let results: Vec<_> = listings.iter().filter(|item| item.matches(&query)).collect();
    let last = results.len().saturating_sub(1) / PAGE;
    browse.page = browse.page.min(last);
    if results.is_empty() {
        let text = if query.is_empty() { "The directory is empty." } else { "No matching plugins." };
        card(ui, p, |ui| ui.label(muted(p, text)));
        return;
    }
    ui.horizontal(|ui| {
        ui.set_min_height(ui_row(CONTROL_HEIGHT));
        ui.label(muted(p, plural(results.len(), "plugin")));
        if last == 0 {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let step = |ui: &mut Ui, icon, name, enabled| {
                ui.add_enabled_ui(enabled, |ui| IconButton::new(icon, name).small().show(ui, p).clicked()).inner
            };
            if step(ui, Icon::ChevronRight, "Next page", browse.page < last) {
                browse.page += 1;
            }
            ui.label(muted(p, format!("{} / {}", browse.page + 1, last + 1)));
            if step(ui, Icon::ChevronLeft, "Previous page", browse.page > 0) {
                browse.page -= 1;
            }
        });
    });
    ui.add_space(8.0);
    let installed: std::collections::HashSet<_> = view.plugins.iter()
        .filter_map(|plugin| plugin.installation.as_ref()?.identity.registry.as_ref())
        .map(|registry| registry.id.as_str()).collect();
    card(ui, p, |ui| {
        for (i, item) in results.into_iter().skip(browse.page * PAGE).take(PAGE).enumerate() {
            if i > 0 {
                row_rule(ui, p);
            }
            let author = item.author.as_ref().and_then(|author| author.name.as_deref());
            let source: Vec<&str> = std::iter::once(item.id.as_str())
                .chain(author)
                .chain(item.categories.iter().map(String::as_str))
                .collect();
            let source = source.join(" · ");
            let about = with_period(item.description.trim().to_owned());
            let summary = if about.is_empty() { source } else { format!("{about}\n{source}") };
            ui.push_id(&item.id, |ui| {
                setting_row(ui, p, &item.name, &summary, |ui| {
                    if installed.contains(item.id.as_str()) {
                        ui.label(muted(p, "Installed"));
                    } else if gallery.installing.as_ref() == Some(&item.id) {
                        TextButton::new(ButtonKind::Secondary, "Installing").busy().show(ui, p);
                    } else if view.features.plugin_source_installation {
                        ui.add_enabled_ui(!busy, |ui| {
                            if TextButton::new(ButtonKind::Secondary, "Install").show(ui, p).clicked() {
                                browse.confirm = Some(item.id.clone());
                            }
                        });
                    }
                });
            });
        }
    });
    if let Some(id) = &browse.confirm
        && let Some(item) = listings.iter().find(|item| &item.id == id)
        && let Some(confirmed) = super::widgets::confirm_dialog(
            ui.ctx(), p, "install_plugin", 430.0, &format!("Install {}?", item.name),
            |ui| {
                ui.label(&item.id);
                if let Some(repository) = &item.repository {
                    ui.label(muted(p, &repository.url));
                }
                ui.add_space(12.0);
                ui.label("Plugins run code with the daemon’s permissions. Only install plugins you trust. Some Paseo interfaces may be unavailable in TurboPaseo.");
            },
            TextButton::new(ButtonKind::Primary, "Trust and install"),
        )
    {
        if confirmed && !busy && view.features.plugin_source_installation {
            action.plugin_action = Some(PluginAction::Install(id.clone()));
        }
        browse.confirm = None;
    }
}

pub(super) fn show(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    view: PluginsView<'_>,
    action: &mut SettingsAction,
) {
    let tab = ui.make_persistent_id("plugin_tab");
    let mut browsing = ui.data(|data| data.get_temp::<bool>(tab)).unwrap_or_default();
    if let Some(next) = segmented_control(ui, p, &[(false, "Installed"), (true, "Browse")], browsing) {
        browsing = next;
        ui.data_mut(|data| data.insert_temp(tab, next));
    }
    ui.add_space(16.0);
    if browsing {
        let key = tab.with("directory");
        let mut browse = ui.data(|data| data.get_temp::<Browse>(key)).unwrap_or_default();
        show_directory(ui, p, view, action, &mut browse);
        ui.data_mut(|data| data.insert_temp(key, browse));
        return;
    }
    let mut installed: Vec<Entry<'_>> = view.plugins.iter().map(Entry::installed).collect();
    installed.sort_by_cached_key(|entry| {
        (entry.plugin.and_then(failure).is_none(), entry.title.to_lowercase())
    });
    let standalone = BUILTIN_UIS.iter().filter(|ui| {
        ui.standalone
            && (cfg!(tpui_ghostty) || ui.id != "quick-terminal")
            && !installed.iter().any(|entry| entry.id == ui.id)
    });
    let standalone: Vec<Entry<'_>> = standalone.map(Entry::standalone).collect();
    let enabled = |entry: &Entry<'_>| entry.plugin.is_some_and(|plugin| plugin.enabled);
    let with_code = installed.iter().filter(|entry| entry.has_code && enabled(entry)).count();

    let open_key = Id::unique("settings/open_plugin");
    let mut open = ui.data(|data| data.get_temp::<Open>(open_key)).unwrap_or_default();
    let search_key = ui.make_persistent_id("plugin_search_query");
    let mut search = ui.data(|data| data.get_temp::<String>(search_key)).unwrap_or_default();

    show_heading(ui, p, &installed, &mut search, action);
    let query = search.trim().to_lowercase();
    let keep = |entry: &Entry<'_>| query.is_empty() || entry.matches(&query);
    let installed: Vec<Entry<'_>> = installed.into_iter().filter(keep).collect();
    let standalone: Vec<Entry<'_>> = standalone.into_iter().filter(keep).collect();
    if installed.is_empty() && standalone.is_empty() {
        card(ui, p, |ui| ui.label(muted(p, "No matching plugins.")));
    }
    if !installed.is_empty() {
        show_entries(ui, config, p, &installed, view, &mut open, action);
    }
    if !standalone.is_empty() {
        if installed.is_empty() {
            ui.add_space(12.0);
        } else {
            section_gap(ui);
        }
        section_heading(ui, p, "Built into the app", "These work on any daemon, without a plugin.");
        show_entries(ui, config, p, &standalone, view, &mut open, action);
    }
    ui.data_mut(|data| {
        data.insert_temp(open_key, open);
        data.insert_temp(search_key, search);
    });

    if config.settings_level == crate::config::SettingsLevel::Expert {
        section_gap(ui);
        show_compiler(ui, config, p, with_code, view.catalog, action);
    }
}

/// The title with how many plugins run, the search and the refresh button.
fn show_heading(
    ui: &mut Ui,
    p: &Palette,
    installed: &[Entry<'_>],
    search: &mut String,
    action: &mut SettingsAction,
) {
    const HINT: &str = "Search by name or ID";
    let width = ui.available_width();
    let beside = width >= STACK_ROW_WIDTH;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(38.0)), Sense::hover());
    let layout = Layout::right_to_left(Align::Center);
    let mut right = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    right.spacing_mut().item_spacing.x = 8.0;
    let refresh = IconButton::new(Icon::RefreshCw, "Read the list again").small();
    if refresh.show(&mut right, p).clicked() {
        action.plugin_action = Some(PluginAction::RefreshList);
    }
    if beside {
        search_field(&mut right, p, "plugin_search", search, HINT, 200.0);
    }
    let room = right.min_rect().left() - 16.0 - rect.left();
    let line = |y: f32, left: f32, text: &str, font, color| {
        let room = room - (left - rect.left());
        paint_truncated_text(ui.painter(), left, rect.center().y + ui_row(y), room, text, font, color)
    };
    line(-10.0, rect.left(), "Daemon plugins", heading_font(), p.foreground);
    let count = |keep: &dyn Fn(&PluginListItem) -> bool| {
        installed.iter().filter_map(|entry| entry.plugin).filter(|plugin| keep(plugin)).count()
    };
    let failed = count(&|plugin| failure(plugin).is_some());
    let off = count(&|plugin| !plugin.enabled && failure(plugin).is_none());
    let starting = count(&is_starting);
    let running = installed.len() - failed - off - starting;
    let mut text = if installed.is_empty() {
        "The daemon reports no plugins.".to_owned()
    } else {
        format!("{running} running on the daemon")
    };
    if starting > 0 {
        text += &format!(", {starting} starting");
    }
    if off > 0 {
        text += &format!(", {off} off");
    }
    if failed > 0 {
        text += ", ";
    }
    let font = ui_font(Weight::Regular, 13.0);
    let used = line(10.0, rect.left(), &text, font.clone(), p.foreground_muted);
    if failed > 0 {
        let text = format!("{failed} failed");
        line(10.0, rect.left() + used, &text, font, Tone::Danger.color(p));
    }
    if !beside {
        ui.add_space(10.0);
        search_field(ui, p, "plugin_search", search, HINT, width);
    }
    if starting > 0 {
        ui.add_space(6.0);
        ui.label(muted(
            p,
            "Plugins can take a few minutes to compile on the first start after installation or an update.",
        ));
    }
    ui.add_space(12.0);
}

fn show_entries(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entries: &[Entry<'_>],
    view: PluginsView<'_>,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    list_card(ui, p, |ui| {
        for (i, entry) in entries.iter().enumerate() {
            if i > 0 {
                hairline(ui, p);
            }
            let radius = |at_edge| if at_edge { 7 } else { 0 };
            let (top, bottom) = (radius(i == 0), radius(i + 1 == entries.len()));
            let corners = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
            ui.push_id(entry.id, |ui| {
                show_entry(ui, config, p, entry, view, corners, open, action);
            });
        }
    });
}

/// Plugin row with expandable error, details, and log.
#[allow(clippy::too_many_arguments)]
fn show_entry(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    view: PluginsView<'_>,
    mut corners: CornerRadius,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    let shown = Shown::of(entry, config, view);
    let error = entry.plugin.and_then(failure);
    let ui_error = shown.problem.as_ref().filter(|problem| problem.failed);
    let expanded = open.details.as_deref() == Some(entry.id);
    let logs = open.logs.as_deref() == Some(entry.id);
    if expanded || logs || error.is_some() || ui_error.is_some() {
        (corners.sw, corners.se) = (0, 0);
    }
    let cut = show_row(ui, config, p, entry, &shown, expanded, corners, open, action);
    if error.is_none() && ui_error.is_none() && !expanded && !logs {
        return;
    }
    let body = egui::Frame::new().inner_margin(egui::Margin { bottom: 16, ..egui::Margin::symmetric(16, 0) });
    body.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut gap = 6.0;
        let mut separate = |ui: &mut Ui| ui.add_space(std::mem::replace(&mut gap, 16.0));
        if let Some(error) = &error {
            separate(ui);
            show_error(ui, p, error, |ui| {
                let restart = TextButton::new(ButtonKind::Secondary, "Restart").icon(Icon::RotateCcw);
                if restart.show(ui, p).clicked() {
                    action.plugin_action = Some(PluginAction::Reload(entry.id.to_owned()));
                }
                log_button(ui, p, entry.id, open, action);
            });
        }
        if let Some(problem) = ui_error {
            separate(ui);
            show_error(ui, p, &problem.text, |ui| {
                if TextButton::new(ButtonKind::Secondary, "Compile").show(ui, p).clicked() {
                    action.plugin_action = Some(PluginAction::CompileAot(entry.id.to_owned()));
                }
            });
        }
        if expanded {
            separate(ui);
            if let Some(text) = &cut {
                let font = ui_font(Weight::Regular, 13.0);
                let width = ui.available_width();
                ui.label(wrapped_galley(ui, text, font, p.foreground_muted, width));
                ui.add_space(14.0);
            }
            show_details(ui, config, p, entry, &shown, error.is_some(), open, action);
        }
        if open.logs.as_deref() == Some(entry.id) {
            separate(ui);
            show_log(ui, p, entry.id, view.logs.get(entry.id).map(Vec::as_slice), open, action);
        }
    });
}

/// The row of a plugin. Returns its description if the row had no room for all of it.
#[allow(clippy::too_many_arguments)]
fn show_row(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    shown: &Shown<'_>,
    expanded: bool,
    corners: CornerRadius,
    open: &mut Open,
    action: &mut SettingsAction,
) -> Option<String> {
    let summary = entry.summary(shown);
    let problem = shown.problem.as_ref().filter(|problem| !problem.failed);
    let starting = entry.plugin.is_some_and(is_starting);
    let detail = if starting {
        "Starting on the daemon"
    } else {
        problem.map_or(summary.as_str(), |problem| &problem.text)
    };
    let detail = detail.to_owned();
    let small = ui_font(Weight::Regular, 12.0);
    let tile = Vec2::new(ui_row(50.0), ui_row(34.0));
    // The height of the row depends on the room its controls leave the description, which they
    // tell only once laid out: the last frame's is used.
    let controls_id = ui.make_persistent_id(("plugin_controls", entry.id));
    let controls_wide = ui.data(|data| data.get_temp::<f32>(controls_id)).unwrap_or(40.0);
    let room = ui.available_width() - 2.0 * ROW_PAD - tile.x - 14.0 - 20.0 - controls_wide - 16.0;
    let mut job = egui::text::LayoutJob::simple(detail, small, p.foreground_muted, room.max(0.0));
    job.wrap.max_rows = 2;
    let detail = elided_galley(ui.painter(), job);
    let extra = detail.size().y - detail.rows.first().map_or(0.0, |row| row.size.y);
    let size = Vec2::new(ui.available_width(), ui_row(58.0) + extra);
    // Opens at once. [`flow::opens`] would carry the list of sections beside the rows along.
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        open.details = (!expanded).then(|| entry.id.to_owned());
        open.removing = None;
    }
    resp.widget_info(|| {
        let label = format!("{} details", entry.title);
        WidgetInfo::selected(Role::Button, true, expanded, label)
    });
    let hot = pointer_in(ui, rect) || resp.has_focus();
    paint_hover(ui, p, resp.id, rect, corners, hot);
    if resp.has_focus() {
        let ring = Stroke::new(1.0, p.border_focus);
        ui.painter().rect_stroke(rect, corners, ring, StrokeKind::Inside);
    }
    let cy = rect.center().y;
    let chevron = if expanded { Icon::ChevronDown } else { Icon::ChevronRight };
    let tint = if hot { p.foreground } else { p.foreground_muted };
    paint_icon(ui, chevron, Pos2::new(rect.right() - ROW_PAD - 4.0, cy), 12.0, tint);

    let controls = UiBuilder::new()
        .max_rect(rect.with_max_x(rect.right() - ROW_PAD - 20.0))
        .layout(Layout::right_to_left(Align::Center));
    let mut controls = ui.new_child(controls);
    controls.spacing_mut().item_spacing.x = 12.0;
    show_row_controls(&mut controls, config, p, entry, shown, action);
    let wide = controls.min_rect().width();
    if (wide - controls_wide).abs() > 0.5 {
        ui.data_mut(|data| data.insert_temp(controls_id, wide));
        ui.ctx().request_repaint();
    }
    let right = controls.min_rect().left() - 16.0;

    let at = Pos2::new(rect.left() + ROW_PAD, cy - tile.y * 0.5).round();
    let tile = Rect::from_min_size(at, tile);
    let failed = entry.plugin.is_some_and(|plugin| failure(plugin).is_some());
    let colors = shown.theme.map(Palette::from_plugin_theme);
    let mut painter = ui.painter().clone();
    if !shown.live {
        painter.multiply_opacity(0.6);
    }
    let id = resp.id.with("tile");
    paint_window(&painter, tile, colors.as_ref().unwrap_or(p), p.accent_bright, |place| {
        flow::presence(id.with(place), shown.lights(place))
    });
    if failed {
        let at = tile.right_top() + Vec2::new(-2.0, 2.0);
        ui.painter().circle(at, 5.0, Tone::Danger.fill(p), Stroke::new(2.0, p.surface1));
    }

    let left = tile.right() + 14.0;
    let title_y = cy - extra * 0.5 - ui_row(9.0);
    let font = ui_font(Weight::Medium, 13.0);
    paint_truncated_text(ui.painter(), left, title_y, right - left, entry.title, font, p.foreground);
    let first = detail.rows.first().map_or(0.0, |row| row.size.y);
    let top = cy - extra * 0.5 + ui_row(9.0) - first * 0.5;
    let cut = detail.elided;
    ui.painter().galley(Pos2::new(left, top), detail, p.foreground_muted);
    (starting || problem.is_some() || cut).then_some(summary)
}

/// What a row holds at its right end: the switch, and the way out of a problem.
fn show_row_controls(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    shown: &Shown<'_>,
    action: &mut SettingsAction,
) {
    match entry.plugin {
        None => {
            let mut on = config.plugin_ui_mode(entry.id) == PluginUiMode::BuiltIn;
            if toggle_switch(ui, p, &mut on, entry.title) {
                let mode = if on { PluginUiMode::BuiltIn } else { PluginUiMode::Off };
                config.set_plugin_ui_mode(entry.id, mode);
                action.config_changed = true;
            }
        }
        // Required daemon plugins can't be disabled or removed.
        Some(plugin) if plugin.required == Some(true) => {
            let font = ui_font(Weight::Regular, 12.0);
            let text = ui.painter().layout_no_wrap("Required".into(), font.clone(), p.foreground_muted);
            let size = Vec2::new(text.size().x + 18.0, ui_row(20.0));
            let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
            let at = Pos2::new(rect.left() + 6.0, rect.center().y);
            paint_icon(ui, Icon::Lock, at, 12.0, p.foreground_muted);
            let at = rect.right_center();
            let color = p.foreground_muted;
            paint_cached_text(ui.painter(), at, Align2::RIGHT_CENTER, "Required", font, color);
            tooltip(resp, p, "The daemon does not run without it", None);
        }
        Some(plugin) => {
            let mut enabled = plugin.enabled;
            if toggle_switch(ui, p, &mut enabled, entry.title) {
                let id = entry.id.to_owned();
                action.plugin_action = Some(PluginAction::SetEnabled(id, enabled));
            }
        }
    }
    let Some(problem) = shown.problem.as_ref().filter(|problem| !problem.failed) else {
        return;
    };
    if problem.compile {
        if TextButton::new(ButtonKind::Secondary, "Compile").show(ui, p).clicked() {
            action.plugin_action = Some(PluginAction::CompileAot(entry.id.to_owned()));
        }
    } else if !config.experimental_aot_plugins {
        if TextButton::new(ButtonKind::Secondary, "Turn on").show(ui, p).clicked() {
            config.experimental_aot_plugins = true;
            action.config_changed = true;
        }
    } else {
        ui.add_enabled_ui(false, |ui| {
            let _ = TextButton::new(ButtonKind::Secondary, "Compiling").busy().show(ui, p);
        });
    }
}

/// What went wrong, with ways out of it.
fn show_error(ui: &mut Ui, p: &Palette, text: &str, buttons: impl FnOnce(&mut Ui)) {
    let tint = Tone::Danger.fill(p);
    egui::Frame::new()
        .fill(tint.gamma_multiply(0.08))
        .stroke(Stroke::new(1.0, tint.gamma_multiply(0.25)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            ui.label(wrapped_galley(ui, text, ui_mono(12.0), p.foreground, width));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                buttons(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    copy_button(ui, p, "Copy the error", text);
                });
            });
        });
}

fn log_button(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    let shown = open.logs.as_deref() == Some(id);
    let label = if shown { "Hide the log" } else { "Show the log" };
    let button = TextButton::new(ButtonKind::Ghost, label).icon(Icon::SquareTerminal);
    if button.show(ui, p).clicked() {
        open.logs = (!shown).then(|| id.to_owned());
        if !shown {
            action.plugin_action = Some(PluginAction::FetchLogs(id.to_owned()));
        }
    }
}

/// The large drawing beside what is lit in it, the choice of UI, and what can be done with the
/// plugin.
#[allow(clippy::too_many_arguments)]
fn show_details(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    shown: &Shown<'_>,
    failed: bool,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    let mode = config.plugin_ui_mode(entry.id);
    if entry.builtin.is_some() || entry.has_code {
        let size = Vec2::new(ui_row(216.0), ui_row(136.0));
        let wide = ui.available_width() >= STACK_ROW_WIDTH;
        let (drawing, list) = if wide {
            let width = ui.available_width();
            let top = ui.cursor().min;
            let drawing = Rect::from_min_size(top, size);
            let list = Rect::from_min_max(
                Pos2::new(drawing.right() + 20.0, top.y),
                Pos2::new(top.x + width, f32::INFINITY),
            );
            (drawing, list)
        } else {
            let size = Vec2::new(size.x.min(ui.available_width()), size.y);
            let (drawing, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.add_space(12.0);
            (drawing, ui.available_rect_before_wrap())
        };
        let mut column = ui.new_child(UiBuilder::new().max_rect(list));
        column.spacing_mut().item_spacing.y = 0.0;
        if entry.plugin.is_some() {
            show_ui_choice(&mut column, config, p, entry, mode, action);
        }
        let focus = show_additions(&mut column, p, entry, shown, mode, drawing);
        paint_large_window(ui, p, drawing, shown, focus);
        let used = if wide { drawing.union(column.min_rect()) } else { column.min_rect() };
        ui.allocate_rect(used, Sense::hover());
    } else {
        ui.label(muted(p, "It has no UI in this app."));
    }
    let page = entry.builtin.and_then(|ui| ui.page);
    let page = page.filter(|_| mode == PluginUiMode::BuiltIn && shown.live);
    if let Some(plugin) = entry.plugin {
        ui.add_space(12.0);
        fact(ui, p, "ID", &plugin.id, &plugin.id);
        if !plugin.path.is_empty() {
            fact(ui, p, "Folder", &home_relative(Path::new(&plugin.path)), &plugin.path);
        }
    }
    if entry.plugin.is_some() || page.is_some() {
        ui.add_space(12.0);
        show_buttons(ui, config, p, entry, shown, page, failed, open, action);
    }
}

/// Plugin UI mode selector.
fn show_ui_choice(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    mode: PluginUiMode,
    action: &mut SettingsAction,
) {
    let choices = [
        (PluginUiMode::BuiltIn, entry.builtin.is_some()),
        (PluginUiMode::Plugin, entry.has_code || mode == PluginUiMode::Plugin),
        (PluginUiMode::Off, true),
    ];
    let choices: Vec<(PluginUiMode, &str)> = choices
        .into_iter()
        .filter_map(|(choice, offered)| offered.then_some((choice, choice.label())))
        .collect();
    if let Some(picked) = segmented_control(ui, p, &choices, mode) {
        config.set_plugin_ui_mode(entry.id, picked);
        action.config_changed = true;
    }
    ui.add_space(10.0);
}

/// Lists what a plugin adds. Returns the part of the window that the pointer is on, in the list or
/// in the drawing.
fn show_additions(
    ui: &mut Ui,
    p: &Palette,
    entry: &Entry<'_>,
    shown: &Shown<'_>,
    mode: PluginUiMode,
    drawing: Rect,
) -> Option<Place> {
    let row = Vec2::new(ui.available_width(), ui_row(24.0));
    let rows: Vec<Rect> =
        shown.adds.iter().map(|_| ui.allocate_exact_size(row, Sense::hover()).0).collect();
    let listed = shown.adds.iter().zip(&rows).find(|(_, row)| pointer_in(ui, **row));
    let drawn = || {
        let mut lit = Place::ALL.into_iter().filter(|place| shown.lights(*place));
        lit.find(|place| pointer_in(ui, place.within(drawing)))
    };
    let focus = listed.and_then(|((place, _), _)| *place).filter(|_| shown.live).or_else(drawn);
    for ((place, text), rect) in shown.adds.iter().zip(rows) {
        let lit = shown.live && (focus.is_none() || focus == *place);
        let mark = if lit { p.accent_bright } else { p.foreground_extra_muted };
        let at = Pos2::new(rect.left() + 4.0, rect.center().y);
        let mark_at = Rect::from_center_size(at, Vec2::splat(8.0));
        ui.painter().rect_filled(mark_at, CornerRadius::same(2), mark);
        let color = if lit { p.foreground } else { p.foreground_muted };
        let (left, font) = (rect.left() + 18.0, ui_font(Weight::Regular, 13.0));
        let room = rect.right() - left;
        paint_truncated_text(ui.painter(), left, rect.center().y, room, text, font, color);
    }
    let hint = if mode == PluginUiMode::Off {
        if entry.plugin.is_some() {
            "The interface is hidden. The plugin keeps its current state."
        } else {
            "The interface is hidden."
        }
    } else if shown.live || shown.problem.is_some() && !shown.adds.is_empty() {
        ""
    } else if entry.id == "nested-workspaces" && mode == PluginUiMode::Plugin {
        "The plugin only rearranges the web page of Paseo. Once its interface is loaded, this app nests the projects in its own sidebar."
    } else if entry.id == "nested-workspaces" && mode == PluginUiMode::BuiltIn {
        "Turned off in Settings → Sidebar."
    } else if !entry.runs() {
        "Start the plugin to show its interface."
    } else {
        "Features appear here when the interface loads."
    };
    if !hint.is_empty() {
        ui.add_space(4.0);
        let (font, width) = (ui_font(Weight::Regular, 12.0), ui.available_width());
        ui.label(wrapped_galley(ui, hint, font, p.foreground_muted, width));
    }
    focus
}

fn paint_large_window(ui: &Ui, p: &Palette, at: Rect, shown: &Shown<'_>, focus: Option<Place>) {
    let id = ui.scope_id().with("window");
    let colors = shown.theme.map(Palette::from_plugin_theme);
    paint_window(ui.painter(), at, colors.as_ref().unwrap_or(p), p.accent_bright, |place| {
        let on = flow::presence(id.with(place), shown.lights(place));
        let near = focus.is_none_or(|focus| focus == place);
        on * flow::toward(id.with((place, "near")), if near { 1.0 } else { 0.25 }, 0.01)
    });
}

/// Draws the window in the colours `t`. `glow` says how strongly each part is lit, from 0 to 1.
/// A small drawing leaves out what is inside the parts.
fn paint_window(
    painter: &egui::Painter,
    window: Rect,
    t: &Palette,
    lit: Color32,
    glow: impl Fn(Place) -> f32,
) {
    const SMALL: f32 = 120.0;
    let small = window.width() < SMALL * ui_row(100.0) / 100.0;
    let radius = if small { 5 } else { 8 };
    painter.rect_filled(window, CornerRadius::same(radius), t.surface0);
    let edge = (window.left() + window.width() * 0.3).round();
    let left = CornerRadius { nw: radius, sw: radius, ne: 0, se: 0 };
    painter.rect_filled(window.with_max_x(edge), left, t.surface_sidebar);
    painter.vline(edge + 0.5, window.y_range(), Stroke::new(1.0, t.border));
    let idle = t.foreground.gamma_multiply(if t.dark { 0.13 } else { 0.15 });
    for place in Place::ALL {
        let part = place.within(window);
        let glow = glow(place);
        if place == Place::Curtain {
            if glow <= 0.01 {
                continue;
            }
            painter.rect_filled(part, CornerRadius::same(2), t.surface0.gamma_multiply(glow));
        }
        let color = idle.lerp_to_gamma(lit, glow);
        if small {
            painter.rect_filled(part, CornerRadius::same(1), color);
            continue;
        }
        let framed = matches!(place, Place::Details | Place::MessageBox | Place::Curtain);
        let base = if framed { idle } else { Color32::TRANSPARENT };
        let radius = CornerRadius::same(4);
        painter.rect_filled(part, radius, lit.gamma_multiply(0.14 * glow));
        let frame = Stroke::new(1.0, base.lerp_to_gamma(lit, glow));
        painter.rect_stroke(part, radius, frame, StrokeKind::Inside);
        paint_lines(painter, place, part, color);
    }
    painter.rect_stroke(
        window,
        CornerRadius::same(radius),
        Stroke::new(1.0, t.border_accent),
        StrokeKind::Inside,
    );
}

/// Bars in place of the text of a part. Each has where it starts and ends across the part.
fn paint_lines(painter: &egui::Painter, place: Place, part: Rect, color: Color32) {
    const PITCH: f32 = 11.0;
    let lines: &[(f32, f32)] = match place {
        Place::Page => &[(0.0, 0.7)],
        Place::Workspaces => &[(0.0, 0.6), (0.2, 0.9), (0.2, 0.75), (0.0, 0.5), (0.2, 0.8)],
        Place::Chat => &[(0.45, 1.0), (0.0, 0.9), (0.0, 0.65), (0.0, 0.8), (0.0, 0.4)],
        Place::Details => &[(0.0, 0.8), (0.0, 1.0), (0.0, 0.6), (0.0, 0.9), (0.0, 0.5), (0.0, 0.7)],
        Place::MessageBox => &[(0.0, 0.55)],
        Place::Curtain => &[(0.0, 0.3), (0.0, 0.55), (0.0, 0.2)],
    };
    let inner = part.shrink2(Vec2::new(7.0, 0.0));
    let single = lines.len() == 1;
    for (i, (from, to)) in lines.iter().enumerate() {
        let y = if single { part.center().y - 1.5 } else { part.top() + 8.0 + i as f32 * PITCH };
        if y + 3.0 > part.bottom() - 4.0 && !single {
            break;
        }
        let x = |at: f32| inner.left() + inner.width() * at;
        let bar = Rect::from_min_max(Pos2::new(x(*from), y), Pos2::new(x(*to), y + 3.0));
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }
}

/// A label with a value to copy.
fn fact(ui: &mut Ui, p: &Palette, label: &str, shown: &str, value: &str) {
    let size = Vec2::new(ui.available_width(), ui_row(26.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let cy = rect.center().y;
    let font = ui_font(Weight::Regular, 12.0);
    let at = rect.left_center();
    paint_cached_text(ui.painter(), at, Align2::LEFT_CENTER, label, font, p.foreground_muted);
    let left = rect.left() + ui_row(52.0);
    let room = rect.right() - 32.0 - left;
    let used = paint_truncated_text(ui.painter(), left, cy, room, shown, ui_mono(12.0), p.foreground);
    let button = Rect::from_center_size(Pos2::new(left + used + 18.0, cy), Vec2::splat(24.0));
    let mut slot = ui.new_child(UiBuilder::new().id_salt(label).max_rect(button));
    copy_button(&mut slot, p, "Copy", value);
}

#[allow(clippy::too_many_arguments)]
fn show_buttons(
    ui: &mut Ui,
    config: &AppConfig,
    p: &Palette,
    entry: &Entry<'_>,
    shown: &Shown<'_>,
    page: Option<ActiveView>,
    failed: bool,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    if open.removing.as_deref() == Some(entry.id) {
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(ui_row(CONTROL_HEIGHT));
            ui.label(muted(p, format!("Remove {} from the daemon?", entry.title)));
            ui.add_space(6.0);
            if let Some(remove) = confirm_removal(ui, p, "Remove") {
                open.removing = None;
                action.plugin_action = remove.then(|| PluginAction::Remove(entry.id.to_owned()));
            }
        });
        return;
    }
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        // First item outlined to align row with content above.
        let mut kinds = std::iter::once(ButtonKind::Secondary).chain(std::iter::repeat(ButtonKind::Ghost));
        let mut kind = || kinds.next().unwrap_or(ButtonKind::Ghost);
        let mut button = |ui: &mut Ui, kind, icon, label: &str, then: PluginAction| {
            if TextButton::new(kind, label).icon(icon).show(ui, p).clicked() {
                picked = Some(then);
            }
        };
        if let Some(page) = page {
            let open = PluginAction::OpenPage(page);
            button(ui, kind(), Icon::ExternalLink, "Open", open);
        }
        if let Some(loaded) = shown.loaded {
            let first = loaded.first_screen_id.as_ref();
            let screen = |id: &String| PluginAction::OpenAotScreen(entry.id.to_owned(), id.clone());
            if let Some(id) = first {
                button(ui, kind(), Icon::ExternalLink, "Open", screen(id));
            }
            if let Some(id) = loaded.settings_screen_id.as_ref().filter(|id| Some(*id) != first) {
                button(ui, kind(), Icon::Settings, "Settings", screen(id));
            }
            let in_use = |theme: &AotPluginTheme| config.active_plugin_theme.as_ref() == Some(&theme.id);
            if let Some(theme) = shown.theme.filter(|theme| !in_use(theme)) {
                let label = format!("Use {}", theme.name);
                let apply = PluginAction::ApplyPluginTheme(theme.clone());
                button(ui, kind(), Icon::Palette, &label, apply);
            }
        }
        let Some(plugin) = entry.plugin else {
            return;
        };
        // A failed plugin has its restart action beside the error.
        if !failed && !is_starting(plugin) {
            let restart = PluginAction::Reload(entry.id.to_owned());
            button(ui, kind(), Icon::RotateCcw, "Restart", restart);
        }
        if shown.loaded.is_some() {
            let compile = PluginAction::CompileAot(entry.id.to_owned());
            button(ui, kind(), Icon::Wrench, "Recompile", compile);
        }
        if !failed {
            log_button(ui, p, entry.id, open, action);
        }
        if plugin.required != Some(true) {
            let remove = TextButton::new(kind(), "Remove").icon(Icon::Trash);
            if remove.show(ui, p).clicked() {
                open.removing = Some(entry.id.to_owned());
            }
        }
    });
    if picked.is_some() {
        action.plugin_action = picked;
    }
}

/// The last lines a plugin wrote. `entries` is `None` before they arrived.
fn show_log(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    entries: Option<&[PluginLogEntry]>,
    open: &mut Open,
    action: &mut SettingsAction,
) {
    const LINES: usize = 200;
    let entries = entries.map(|entries| &entries[entries.len().saturating_sub(LINES)..]);
    let buttons = |ui: &mut Ui| {
        if IconButton::new(Icon::X, "Close the log").small().show(ui, p).clicked() {
            open.logs = None;
        }
        if IconButton::new(Icon::RefreshCw, "Read the log again").small().show(ui, p).clicked() {
            action.plugin_action = Some(PluginAction::FetchLogs(id.to_owned()));
        }
        if let Some(entries) = entries.filter(|entries| !entries.is_empty()) {
            let lines: Vec<&str> = entries.iter().map(|entry| entry.message.trim_end()).collect();
            copy_button(ui, p, "Copy the log", &lines.join("\n"));
        }
    };
    titled_block(ui, p, "Log", buttons, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let entries = match entries {
                Some([]) => {
                    ui.label(muted(p, "Nothing logged yet."));
                    return;
                }
                Some(entries) => entries,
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
    });
}

fn show_compiler(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    with_code: usize,
    catalog: &[PluginCatalogEntry],
    action: &mut SettingsAction,
) {
    section_heading(
        ui,
        p,
        "Compiled plugins",
        "Experimental. Porffor builds the client code of a plugin into a library that the app loads.",
    );
    card(ui, p, |ui| {
        let title = "Run compiled plugins";
        let folder = home_relative(&AppConfig::aot_cache_dir());
        setting_row(ui, p, title, &format!("Load the libraries in {folder}."), |ui| {
            action.config_changed |=
                toggle_switch(ui, p, &mut config.experimental_aot_plugins, title);
        });
        if config.experimental_aot_plugins {
            row_rule(ui, p);
            let summary = if with_code == 0 {
                "No enabled plugin has client code.".to_owned()
            } else {
                format!("{} with client code.", plural(with_code, "plugin"))
            };
            setting_row(ui, p, "Build from source", &summary, |ui| {
                ui.add_enabled_ui(with_code > 0, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Compile all").show(ui, p).clicked() {
                        action.plugin_action = Some(PluginAction::CompileAllAot);
                    }
                });
            });
        }
        row_rule(ui, p);
        show_plugin_catalog(ui, config, p, catalog, action);
    });
}

/// Daemon-reported client bundles for plugin inspection.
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
        _ => "List the client bundles the daemon reports.".to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BuiltinPluginUisConfig;
    use std::collections::HashMap;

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
            "spydr",
            "quick-terminal",
            "paseo-statistics",
            "tpui-skills",
            "tpui-schedules",
            "tpui-agent-graph",
            "tpui-agent-arena",
            "tpui-resources",
            "tpui-map",
            "tpui-sweep",
            "tpui-import-sessions",
            "tpui-bug-reports",
            "windows-2000-theme",
        ] {
            let builtin = BuiltinPluginUisConfig::has_builtin(id);
            assert_eq!(builtin_ui(id).is_some(), builtin, "{id}");
        }
        for ui in BUILTIN_UIS {
            assert!(BuiltinPluginUisConfig::has_builtin(ui.id), "{}", ui.id);
            assert!(!ui.adds.is_empty() && !ui.summary.is_empty(), "{}", ui.id);
        }
    }

    #[test]
    fn the_parts_of_a_drawn_window_stay_apart_at_both_sizes() {
        for size in [Vec2::new(50.0, 34.0), Vec2::new(216.0, 136.0)] {
            let window = Rect::from_min_size(Pos2::new(16.0, 12.0), size);
            let parts = Place::ALL.map(|place| (place, place.within(window)));
            for (i, (place, part)) in parts.iter().enumerate() {
                assert!(window.shrink(1.0).contains_rect(*part), "{place:?} leaves {size}");
                assert!(part.width() >= 3.0 && part.height() >= 3.0, "{place:?} at {size}");
                // The curtain hangs over the chat, as it does in the app.
                for (other, there) in &parts[..i] {
                    let apart = part.intersect(*there).is_negative();
                    assert!(apart || *place == Place::Curtain, "{place:?} over {other:?} at {size}");
                }
            }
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

    #[test]
    fn a_part_is_lit_only_while_the_plugin_adds_to_it() {
        let logs = HashMap::new();
        let none = PluginsView { gallery: &Default::default(), features: Default::default(), plugins: &[], catalog: &[], logs: &logs, aot_statuses: &[], aot_themes: &[] };
        let mut config = AppConfig::default();
        let mut plugin = alias();
        let lit = |config: &AppConfig, plugin: &PluginListItem| {
            let entry = Entry::installed(plugin);
            let shown = Shown::of(&entry, config, none);
            Place::ALL.into_iter().filter(|place| shown.lights(*place)).collect::<Vec<_>>()
        };
        assert_eq!(lit(&config, &plugin), [Place::Page, Place::MessageBox]);
        plugin.enabled = false;
        assert!(lit(&config, &plugin).is_empty(), "its page needs the plugin");
        plugin.id = "better-paseo".into();
        assert_eq!(lit(&config, &plugin).len(), 4, "the built-in UI works without the plugin");
        config.set_plugin_ui_mode("better-paseo", PluginUiMode::Off);
        assert!(lit(&config, &plugin).is_empty());
    }

    fn alias() -> PluginListItem {
        PluginListItem {
            id: "paseo-alias".into(),
            name: Some("Alias".into()),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        }
    }

    /// The Plugins section, clicked by the names of its controls.
    struct Section {
        ctx: egui::Context,
        gallery: crate::plugins::Gallery,
        plugins: Vec<PluginListItem>,
        config: AppConfig,
        width: f32,
        /// How far to the right the section reached.
        right: f32,
        controls: Vec<(String, Pos2)>,
        actions: Vec<PluginAction>,
        changed: bool,
        time: f64,
    }

    #[test]
    fn plugin_registry_install_requires_confirmation() {
        let mut section = Section::new();
        section.gallery.listings = Some(serde_json::from_value(serde_json::json!([{
            "id": "studio/tool", "name": "Build tool", "categories": ["automation"],
            "author": {"github":"studio", "name":"Pat"}
        }])).unwrap());
        section.click("Browse");
        section.click("Install");
        assert!(section.actions.is_empty());
        section.click("Cancel");
        assert!(section.actions.is_empty());
        section.click("Install");
        section.click("Trust and install");
        assert!(matches!(section.actions.as_slice(), [PluginAction::Install(id)] if id == "studio/tool"));
    }

    impl Section {
        fn new() -> Self {
            Self::with_settings(AppConfig::default(), vec![alias()], 660.0)
        }

        fn with_settings(config: AppConfig, plugins: Vec<PluginListItem>, width: f32) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut section = Self {
                ctx,
                gallery: Default::default(),
                plugins,
                config,
                width,
                right: 0.0,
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
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 1600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let logs = HashMap::new();
            let view = PluginsView {
                gallery: &self.gallery,
                features: crate::protocol::ServerFeatures {
                    plugin_registry: true,
                    plugin_source_installation: true,
                    ..Default::default()
                },
                plugins: &self.plugins,
                catalog: &[],
                logs: &logs,
                aot_statuses: &[],
                aot_themes: &[],
            };
            let mut action = SettingsAction::default();
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_width(self.width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let p = Palette::for_theme(crate::theme::ThemeKind::Light);
                show(ui, &mut self.config, &p, view, &mut action);
                self.right = ui.min_rect().width();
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

        fn has(&self, name: &str) -> bool {
            self.controls.iter().any(|(control, _)| control == name)
        }

        fn top(&self, name: &str) -> f32 {
            self.controls.iter().find(|(control, _)| control == name).expect(name).1.y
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
            for _ in 0..2 {
                self.pass(Vec::new());
            }
        }
    }

    #[test]
    fn a_plugin_is_listed_once_and_its_details_pick_its_ui() {
        let mut section = Section::new();
        let switches = section.controls.iter().filter(|(name, _)| name == "Alias").count();
        assert_eq!(switches, 1);
        section.click("Alias details");
        section.click("No UI");
        assert_eq!(section.config.plugin_ui_mode("paseo-alias"), PluginUiMode::Off);
        assert!(section.changed && section.actions.is_empty());
        section.click("Alias details");
        assert!(!section.has("No UI"), "a second click closes the details");
    }

    #[test]
    fn the_pages_of_the_app_are_listed_with_a_switch() {
        let mut section = Section::new();
        for (id, name) in [
            ("tpui-skills", "Skills"),
            ("tpui-schedules", "Schedules"),
            ("tpui-agent-graph", "Agent graph"),
            ("tpui-agent-arena", "Agent arena"),
            ("spydr", "Spydr"),
            ("tpui-resources", "Resources"),
            ("tpui-map", "Map"),
            ("tpui-sweep", "Sweep"),
            ("tpui-import-sessions", "Import sessions"),
            ("tpui-bug-reports", "Bug reports"),
            ("paseo-statistics", "Statistics"),
        ] {
            section.changed = false;
            section.click(name);
            assert!(section.changed && !section.config.builtin_plugin_uis.uses_builtin_for(id), "{id}");
            let json = serde_json::to_string(&section.config).unwrap();
            let saved: AppConfig = serde_json::from_str(&json).unwrap();
            assert!(!saved.builtin_plugin_uis.uses_builtin_for(id), "{id} is on after a restart");
            section.click(name);
            assert!(section.config.builtin_plugin_uis.uses_builtin_for(id), "{id}");
        }
    }

    #[test]
    fn plugin_controls_stay_independent_after_settings_reload() {
        let id = "paseo-alias";
        // Plugin details collapse after restart.
        let reload = |section: &Section| {
            let json = serde_json::to_string(&section.config).unwrap();
            let config = serde_json::from_str(&json).unwrap();
            let mut section = Section::with_settings(config, section.plugins.clone(), 660.0);
            section.click("Alias details");
            section
        };

        let mut section = Section::new();
        section.config.settings_level = crate::config::SettingsLevel::Expert;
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

        section.click("Plugin UI");
        let mut section = reload(&section);
        assert!(section.config.uses_compiled_plugin_ui(id));

        section.click("Run compiled plugins");
        let mut section = reload(&section);
        assert!(!section.config.experimental_aot_plugins);
        assert!(!section.config.uses_compiled_plugin_ui(id));
        assert!(!section.config.builtin_plugin_uis.uses_builtin_for(id));

        section.click("Turn on");
        assert!(!section.has("Turn on"));
        section.click("No UI");
        let mut section = reload(&section);
        assert!(section.config.experimental_aot_plugins);
        assert!(!section.config.uses_compiled_plugin_ui(id));
        assert!(!section.config.builtin_plugin_uis.uses_builtin_for(id));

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

        section.click("Built-in UI");
        section.click("Run compiled plugins");
        let section = reload(&section);
        std::fs::remove_file(plugin_dir.join("index.client.ts")).unwrap();
        std::fs::remove_dir(plugin_dir).unwrap();
        assert!(!section.config.experimental_aot_plugins);
        assert!(section.config.builtin_plugin_uis.uses_builtin_for(id));
    }

    #[test]
    fn a_plugin_is_removed_only_after_a_question() {
        let mut section = Section::new();
        section.click("Alias details");
        section.click("Remove");
        assert!(section.actions.is_empty(), "{:?}", section.actions);
        section.click("Keep");
        assert!(section.actions.is_empty(), "{:?}", section.actions);
        section.click("Remove");
        section.click("Remove");
        assert!(matches!(&section.actions[..], [PluginAction::Remove(id)] if id == "paseo-alias"));
    }

    #[test]
    fn a_required_plugin_has_neither_a_switch_nor_a_remove_button() {
        let plugin = PluginListItem { required: Some(true), ..alias() };
        let mut section = Section::with_settings(AppConfig::default(), vec![plugin], 660.0);
        section.click("Alias details");
        assert!(section.has("Restart"));
        assert!(!section.has("Alias") && !section.has("Remove"));
    }

    #[test]
    fn a_starting_plugin_has_no_failure_or_restart_prompt() {
        let starting = PluginListItem {
            status: "failed".into(),
            error: Some("Plugin is still starting".into()),
            ..alias()
        };
        assert!(is_starting(&starting));
        assert!(failure(&starting).is_none());
        let mut section = Section::with_settings(AppConfig::default(), vec![starting], 660.0);
        assert!(!section.has("Restart"));
        assert!(!section.has("Show the log"));
        section.click("Alias details");
        assert!(!section.has("Restart"));
        assert!(section.has("Show the log"));
    }

    #[test]
    fn a_failed_plugin_comes_first_with_its_way_out() {
        let failed = PluginListItem {
            id: "team-board".into(),
            enabled: true,
            status: "failed".into(),
            error: Some("Cannot find module".into()),
            ..Default::default()
        };
        let mut section = Section::with_settings(AppConfig::default(), vec![alias(), failed], 660.0);
        assert!(section.top("team-board details") < section.top("Alias details"));
        section.click("Restart");
        section.click("Show the log");
        assert!(matches!(
            &section.actions[..],
            [PluginAction::Reload(a), PluginAction::FetchLogs(b)] if a == "team-board" && a == b
        ));
        assert!(section.has("Close the log"));
    }

    #[test]
    fn a_page_opens_from_its_plugin_while_that_runs() {
        let mut section = Section::new();
        section.click("Alias details");
        section.click("Open");
        assert!(matches!(&section.actions[..], [PluginAction::OpenPage(ActiveView::Aliases)]));
        section.plugins[0].enabled = false;
        section.pass(Vec::new());
        assert!(!section.has("Open"));
    }

    #[test]
    fn a_ui_without_a_plugin_has_a_switch_in_the_app() {
        let mut section = Section::new();
        section.click("YOLO mode");
        assert_eq!(section.config.plugin_ui_mode("paseo-yolo"), PluginUiMode::Off);
        section.click("YOLO mode");
        assert_eq!(section.config.plugin_ui_mode("paseo-yolo"), PluginUiMode::BuiltIn);
        assert!(section.changed && section.actions.is_empty());
    }

    #[test]
    fn an_unnamed_plugin_goes_by_the_name_of_its_built_in_ui() {
        let plugin = PluginListItem { name: None, ..alias() };
        let section = Section::with_settings(AppConfig::default(), vec![plugin], 660.0);
        assert!(section.has("Aliases details"), "{:?}", section.controls);
    }

    #[test]
    fn the_descriptions_of_all_plugins_end_alike() {
        for (given, shown) in [
            ("Dark schemes and 3D controls", "Dark schemes and 3D controls."),
            ("Ends stuck subagents.", "Ends stuck subagents."),
            ("Cloud agents (beta)", "Cloud agents (beta)."),
            ("Ready?", "Ready?"),
        ] {
            let plugin = PluginListItem { description: Some(given.into()), ..alias() };
            assert_eq!(Entry::installed(&plugin).summary(&Shown::default()), shown);
        }
        assert_eq!(with_period(String::new()), "");
    }

    #[test]
    fn a_plugin_without_a_description_says_so() {
        let plugin = PluginListItem { id: "dark".into(), path: "/srv/plugins/dark".into(), ..alias() };
        let mut shown = Shown::default();
        assert_eq!(Entry::installed(&plugin).summary(&shown), "No description.");
        shown.adds = vec![(Some(Place::Page), "1 page".into()), (None, "2 themes".into())];
        assert_eq!(Entry::installed(&plugin).summary(&shown), "1 page, 2 themes");
    }

    #[test]
    fn open_details_stay_inside_a_narrow_column() {
        let failed = PluginListItem {
            path: "/srv/plugins/a-folder-with-a-long-name/another-one-with-a-long-name/checkout".into(),
            status: "failed".into(),
            error: Some("/srv/plugins/a-folder-with-a-long-name/".repeat(6)),
            ..alias()
        };
        for width in [330.0, 460.0, 660.0] {
            let plugins = vec![failed.clone()];
            let mut section = Section::with_settings(AppConfig::default(), plugins, width);
            section.click("Alias details");
            section.click("Show the log");
            section.click("Remove");
            assert!(section.right <= width + 0.5, "{} in {width}", section.right);
        }
    }
}
