//! The process list: what every agent runs on this computer, and what that costs.

use crate::folder_sizes::{FolderSize, workspace_folders};
use crate::icons::Icon;
use crate::processes::{DiskUse, Owner, PERF_HISTORY_LEN, ProcessInfo};
use crate::sidebar_tree::{identity_initial, project_location};
use crate::state::{
    AgentEntry, AppState, ConnectionState, error_text, home_relative, plural, provider_name,
};
use crate::theme::{Palette, identity_color, ui_font, ui_mono, ui_row};
use crate::ui::agent_data::{AgentDataPage, agent_progress_text, show_agent_data};
use crate::ui::fs_stats::{FsPage, GraphSeries, paint_area_graph, show_filesystem};
use crate::ui::plugins::{PAGE_WIDTH, list_card};
use crate::ui::scratch::{ScratchPage, prepare_scratch, progress_text, show_scratch};
use crate::ui::suggestions::{PendingCleanupPrompt, show_cleanup_confirm_modal, show_suggestions};
use crate::ui::units::show_units;
use crate::ui::widgets::{
    IconButton, Tone, empty_state, first_baseline, hairline, hover_fill, muted, page, page_header,
    paint_cached_text, paint_icon, paint_meter, paint_project_icon, paint_spinner,
    paint_status_indicator, paint_truncated_text, paint_vertical_rule, pointer_in, row_galley_top,
    search_field, segmented_control, text_tooltip, tooltip, truncated_galley,
};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

pub const ROW_HEIGHT: f32 = 30.0;
const INDENT: f32 = 20.0;
pub const FIRST_CHEVRON_X: f32 = 18.0;
const ACTION_W: f32 = 36.0;
const PID_W: f32 = 76.0;
/// The memory and the disk column.
const FIGURE_W: f32 = 84.0;
/// The bar in front of the CPU figure.
const BAR_W: f32 = 56.0;
/// The CPU column without its bar.
const NARROW_CPU_W: f32 = 64.0;
/// What each column gives up in a narrow list, so that names stay readable.
const TIGHTER_BY: f32 = 14.0;
/// What the spinner beside the tabs takes with the gap before it.
const SPINNER_ROOM: f32 = 24.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortColumn {
    Name,
    #[default]
    Cpu,
    Memory,
    Disk,
    Pid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessView {
    #[default]
    Running,
    Folders,
    Filesystem,
    Units,
    Scratch,
    AgentData,
    Suggestions,
}

/// View state of the page, with the rows laid out for the last sample.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProcessPage {
    view: ProcessView,
    filter: String,
    column: SortColumn,
    /// Against the column's natural order: names from A, numbers from the largest.
    reversed: bool,
    agents_open: bool,
    /// Rows folded the other way than their default.
    toggled: HashSet<String>,
    /// The process whose end button waits for a second click.
    #[serde(skip)]
    confirming: Option<(u32, u64)>,
    #[serde(skip)]
    rows: Vec<Row>,
    #[serde(skip)]
    built_from: Option<u64>,
    #[serde(skip)]
    scratch: ScratchPage,
    #[serde(skip)]
    agent_data: AgentDataPage,
    #[serde(skip)]
    fs: FsPage,
    #[serde(skip)]
    ui_rev: u64,
    #[serde(skip)]
    pending_prompt: Option<PendingCleanupPrompt>,
    /// The filter that a suggestion set when it opened another tab.
    #[serde(skip)]
    jump_filter: Option<String>,
    /// The suggestions as they were last shown.
    #[serde(skip)]
    suggested: Vec<String>,
}

impl ProcessPage {
    pub const fn view(&self) -> ProcessView {
        self.view
    }

    pub const fn has_prompt(&self) -> bool {
        self.pending_prompt.is_some()
    }

    /// Fast hash of local Resources view state so retained pre-tessellated frame replay works
    /// on the Resources screen at >1M FPS while invalidating immediately on any UI interaction.
    pub fn state_hash(&self) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = crate::ui::widgets::FxHasher::default();
        (self.view as u8).hash(&mut h);
        self.filter.hash(&mut h);
        (self.column as u8).hash(&mut h);
        self.reversed.hash(&mut h);
        self.agents_open.hash(&mut h);
        self.toggled.len().hash(&mut h);
        self.ui_rev.hash(&mut h);
        self.confirming.hash(&mut h);
        self.pending_prompt.is_some().hash(&mut h);
        self.fs.ui_revision().hash(&mut h);
        self.agent_data.kind().hash(&mut h);
        h.finish()
    }
}

#[derive(Clone, Debug)]
enum RowKind {
    Project {
        label: String,
        /// A directory in the project, which its icon is looked up by.
        cwd: String,
        /// The directory of the project itself.
        folder: String,
    },
    /// The daemon, its plugins and this window.
    Paseo,
    /// Processes of agents that are no longer listed.
    Leftover,
    Agent {
        id: String,
    },
    LeftoverAgent {
        label: String,
    },
    Process {
        info: ProcessInfo,
        /// Whether the process that started it is not part of the list.
        is_root: bool,
    },
}

#[derive(Clone, Debug)]
struct Row {
    kind: RowKind,
    key: String,
    depth: u8,
    cpu: f32,
    memory: u64,
    disk: DiskUse,
    /// `None` for a row with nothing below it.
    open: Option<bool>,
}

#[derive(Debug)]
struct Node {
    kind: RowKind,
    key: String,
    name: String,
    /// Totals with everything below it.
    cpu: f32,
    memory: u64,
    disk: DiskUse,
    children: Vec<Self>,
}

impl Node {
    fn new(kind: RowKind, key: String, name: String, children: Vec<Self>) -> Self {
        let (own_cpu, own_memory, own_disk) = match &kind {
            RowKind::Process { info, .. } => (info.cpu, info.memory, info.disk),
            _ => (0.0, 0, DiskUse::default()),
        };
        Self {
            cpu: own_cpu + children.iter().map(|c| c.cpu).sum::<f32>(),
            memory: own_memory + children.iter().map(|c| c.memory).sum::<u64>(),
            disk: own_disk + children.iter().map(|c| c.disk).sum(),
            kind,
            key,
            name,
            children,
        }
    }

    /// Drops what `query` does not match. A match keeps everything below it.
    fn filter(mut self, query: &str) -> Option<Self> {
        let own = match &self.kind {
            RowKind::Process { info, .. } => {
                info.args.to_lowercase().contains(query) || info.pid.to_string() == query
            }
            _ => false,
        };
        if own || self.name.to_lowercase().contains(query) {
            return Some(self);
        }
        let children = std::mem::take(&mut self.children);
        self.children = children.into_iter().filter_map(|c| c.filter(query)).collect();
        (!self.children.is_empty()).then_some(self)
    }

    fn sort(&mut self, order: &impl Fn(&Self, &Self) -> Ordering) {
        self.children.sort_by(order);
        for child in &mut self.children {
            child.sort(order);
        }
    }

    fn push_rows(self, depth: u8, is_open: &impl Fn(&Self) -> bool, rows: &mut Vec<Row>) {
        let open = (!self.children.is_empty()).then(|| is_open(&self));
        // An open process shows its own use, since the rows below it show theirs.
        let (cpu, memory, disk) = match &self.kind {
            RowKind::Process { info, .. } if open == Some(true) => {
                (info.cpu, info.memory, info.disk)
            }
            _ => (self.cpu, self.memory, self.disk),
        };
        rows.push(Row {
            kind: self.kind,
            key: self.key,
            depth,
            cpu,
            memory,
            disk,
            open,
        });
        if open == Some(true) {
            for child in self.children {
                child.push_rows(depth.saturating_add(1), is_open, rows);
            }
        }
    }
}

/// Processes linked to the ones that started them. One whose parent is not in `processes` is a root.
fn process_nodes(processes: &[&ProcessInfo]) -> Vec<Node> {
    fn node(
        process: &ProcessInfo,
        children: &BTreeMap<u32, Vec<&ProcessInfo>>,
        depth: usize,
    ) -> Node {
        // Parents cannot form a loop, but a sample is not atomic, so bound the walk anyway.
        let below = children.get(&process.pid).filter(|_| depth < 64);
        let nodes = below
            .into_iter()
            .flatten()
            .map(|child| node(child, children, depth + 1))
            .collect();
        let key = format!("{}:{}", process.pid, process.started);
        let kind = RowKind::Process {
            info: process.clone(),
            is_root: depth == 0,
        };
        Node::new(kind, key, process.name.clone(), nodes)
    }
    let pids: HashSet<u32> = processes.iter().map(|p| p.pid).collect();
    let mut children: BTreeMap<u32, Vec<&ProcessInfo>> = BTreeMap::new();
    let mut roots = Vec::new();
    for &process in processes {
        if pids.contains(&process.parent) && process.parent != process.pid {
            children.entry(process.parent).or_default().push(process);
        } else {
            roots.push(process);
        }
    }
    roots.into_iter().map(|p| node(p, &children, 0)).collect()
}

/// Projects with their agents, by host and directory.
type Projects = BTreeMap<(String, String), (RowKind, Vec<Node>)>;

/// One node per project. With `nested`, a project sits inside the one whose directory holds its
/// own, as in the sidebar.
fn project_nodes(mut projects: Projects, nested: bool) -> Vec<Node> {
    let mut roots = Vec::new();
    // A directory sorts before the ones inside it, so from the end every project is complete.
    while let Some(((scope, dir), (kind, agents))) = projects.pop_last() {
        let name = match &kind {
            RowKind::Project { label, .. } => label.clone(),
            _ => String::new(),
        };
        let node = Node::new(kind, format!("project {scope} {dir}"), name, agents);
        let outer = projects.iter_mut().rev().find(|((s, d), _)| {
            nested
                && *s == scope
                && dir.strip_prefix(d.as_str()).is_some_and(|rest| rest.starts_with('/'))
        });
        match outer {
            Some((_, (_, children))) => children.push(node),
            None => roots.push(node),
        }
    }
    roots
}

/// Groups the last sample by project and agent.
fn build_tree(state: &AppState) -> Vec<Node> {
    let mut by_agent: BTreeMap<&str, Vec<&ProcessInfo>> = BTreeMap::new();
    let mut leftover: BTreeMap<&str, (Option<&str>, Vec<&ProcessInfo>)> = BTreeMap::new();
    let mut paseo = Vec::new();
    for process in &state.processes.snapshot.processes {
        if let Some(agent_id) = state.agent_of(&process.owner) {
            by_agent.entry(agent_id).or_default().push(process);
            continue;
        }
        let (key, cwd) = match &process.owner {
            Owner::Agent { id, cwd } => (id.as_str(), cwd.as_deref()),
            Owner::Terminal { .. } => ("Terminal", None),
            Owner::Script { name, .. } => (name.as_str(), None),
            Owner::Paseo => {
                paseo.push(process);
                continue;
            }
        };
        leftover.entry(key).or_insert((cwd, Vec::new())).1.push(process);
    }

    let agent_node = |id: &str, below: Vec<Node>| {
        let title = state.agents[id].snapshot.display_title().to_owned();
        Node::new(RowKind::Agent { id: id.to_owned() }, format!("agent {id}"), title, below)
    };
    // A subagent goes under the agent that the sidebar shows it with.
    let mut below: BTreeMap<&str, Vec<Node>> = BTreeMap::new();
    for (id, processes) in by_agent {
        let nodes = process_nodes(&processes);
        let listed = state.listed_agent(id);
        let under = below.entry(listed).or_default();
        if listed == id {
            under.extend(nodes);
        } else {
            under.push(agent_node(id, nodes));
        }
    }
    let mut projects = Projects::new();
    for (id, nodes) in below {
        let entry = &state.agents[id];
        let node = agent_node(id, nodes);
        let location = project_location(entry);
        projects
            .entry(location.clone())
            .or_insert_with(|| {
                let kind = RowKind::Project {
                    label: entry.project_label.clone(),
                    cwd: entry.snapshot.cwd.clone(),
                    folder: location.1,
                };
                (kind, Vec::new())
            })
            .1
            .push(node);
    }
    let mut roots = project_nodes(projects, state.use_builtin_nested_workspaces());
    if !leftover.is_empty() {
        let agents = leftover
            .into_iter()
            .map(|(id, (cwd, processes))| {
                let folder = cwd.and_then(|cwd| cwd.trim_end_matches('/').rsplit('/').next());
                let label = folder.map_or_else(|| id.to_owned(), |f| format!("Agent in {f}"));
                let kind = RowKind::LeftoverAgent {
                    label: label.clone(),
                };
                Node::new(kind, format!("agent {id}"), label, process_nodes(&processes))
            })
            .collect();
        let name = "Not in the sidebar".to_owned();
        roots.push(Node::new(RowKind::Leftover, "leftover".into(), name, agents));
    }
    if !paseo.is_empty() {
        let nodes = process_nodes(&paseo);
        roots.push(Node::new(RowKind::Paseo, "paseo".into(), "Paseo".into(), nodes));
    }
    roots
}

impl ProcessPage {
    fn compare(&self, a: &Node, b: &Node) -> Ordering {
        let pid = |node: &Node| match &node.kind {
            RowKind::Process { info, .. } => info.pid,
            _ => 0,
        };
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        let order = match self.column {
            SortColumn::Name => by_name,
            // Whole percents, so idle rows do not trade places on every sample.
            SortColumn::Cpu => (b.cpu.round() as u32).cmp(&(a.cpu.round() as u32)),
            SortColumn::Memory => b.memory.cmp(&a.memory),
            SortColumn::Disk => b.disk.total().cmp(&a.disk.total()),
            SortColumn::Pid => pid(b).cmp(&pid(a)),
        };
        let order = if self.reversed { order.reverse() } else { order };
        order.then(by_name).then_with(|| a.key.cmp(&b.key))
    }

    fn rebuild(&mut self, state: &AppState) {
        let query = self.filter.trim().to_lowercase();
        let mut roots = build_tree(state);
        if !query.is_empty() {
            roots = roots.into_iter().filter_map(|n| n.filter(&query)).collect();
        }
        let order = |a: &Node, b: &Node| self.compare(a, b);
        roots.sort_by(order);
        for root in &mut roots {
            root.sort(&order);
        }
        let is_open = |node: &Node| {
            let by_default = match node.kind {
                RowKind::Agent { .. } | RowKind::LeftoverAgent { .. } | RowKind::Paseo => {
                    self.agents_open || !query.is_empty()
                }
                _ => true,
            };
            by_default ^ self.toggled.contains(&node.key)
        };
        let mut rows = Vec::new();
        for root in roots {
            root.push_rows(0, &is_open, &mut rows);
        }
        self.rows = rows;
    }

    fn ensure_fresh(&mut self, state: &AppState) {
        if self.built_from != Some(state.processes.revision) {
            self.rebuild(state);
            self.built_from = Some(state.processes.revision);
        }
    }
}

/// Amber from one whole core, red from half of the machine.
fn cpu_tone(cpu: f32, cores: usize) -> Option<Tone> {
    if cpu >= (cores as f32 * 50.0).max(200.0) {
        Some(Tone::Danger)
    } else if cpu >= 100.0 {
        Some(Tone::Warning)
    } else {
        None
    }
}

pub fn format_cpu(cpu: f32) -> String {
    format!("{:.0}%", cpu.round())
}

pub fn format_memory(bytes: u64) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    if mib >= 1023.5 * 1024.0 {
        format!("{:.1} TB", mib / 1_048_576.0)
    } else if mib >= 99.95 * 1024.0 {
        format!("{:.0} GB", mib / 1024.0)
    } else if mib >= 1023.5 {
        format!("{:.1} GB", mib / 1024.0)
    } else if mib >= 1.0 {
        format!("{mib:.0} MB")
    } else {
        format!("{:.0} KB", mib * 1024.0)
    }
}

/// The unit for a rate, and how many bytes per second it stands for.
fn rate_unit(bytes: u64) -> (&'static str, f64) {
    const KIB: f64 = 1024.0;
    match bytes as f64 / KIB {
        kib if kib < 1023.5 => ("KB/s", KIB),
        kib if kib < 1023.5 * KIB => ("MB/s", KIB * KIB),
        _ => ("GB/s", KIB * KIB * KIB),
    }
}

/// `bytes` in units of `size`, with a decimal where it carries information.
fn rate_figure(bytes: u64, size: f64) -> String {
    let value = bytes as f64 / size;
    if bytes == 0 || size <= 1024.0 || value >= 9.95 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

fn format_rate(bytes: u64) -> String {
    let (unit, size) = rate_unit(bytes);
    format!("{} {unit}", rate_figure(bytes, size))
}

/// Paints an agent's CPU use so that it ends at `right`. Returns the width it took.
pub fn paint_cpu_use(ui: &Ui, p: &Palette, right: f32, cy: f32, cpu: f32, cores: usize) -> f32 {
    let tint = cpu_tone(cpu, cores).map_or(p.foreground_muted, |tone| tone.color(p));
    let at = Pos2::new(right, cy);
    let font = ui_font(Weight::Medium, 11.0);
    let text = format_cpu(cpu);
    let width = paint_cached_text(ui.painter(), at, Align2::RIGHT_CENTER, &text, font, tint).width();
    let icon_at = Pos2::new(right - width - 9.0, cy);
    paint_icon(ui, Icon::Cpu, icon_at, 12.0, tint);
    width + 15.0
}

pub enum Action {
    Toggle(String),
    /// Shows an agent.
    Open(String),
    OpenWorkspace(String),
    SwitchView(ProcessView, String),
    AskCleanup(PendingCleanupPrompt),
    SendPrompt {
        agent_id: String,
        prompt: String,
    },
    Confirm(u32, u64),
    End(u32, String),
}

pub fn show_processes_screen(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let mut view = std::mem::take(&mut state.process_page);
    let mut action = None;

    page(ui, "paseo_processes_screen", PAGE_WIDTH, |ui| {
        let here = state.sees_processes();
        let snapshot = &state.processes.snapshot;
        let subtitle = if here && snapshot.cores > 0 {
            count_text(&snapshot.processes)
        } else {
            "What your agents run on this computer, and what it takes.".to_owned()
        };
        page_header(ui, &p, "Resources", &subtitle, |ui| {
            if here {
                let width = ui.available_width().min(220.0);
                let hint = match view.view {
                    ProcessView::Running => "Filter processes",
                    ProcessView::Folders => "Filter folders",
                    ProcessView::Filesystem => "Filter filesystems or worktrees",
                    ProcessView::Units => "Filter units",
                    ProcessView::Scratch => "Filter files",
                    ProcessView::AgentData => "Filter sessions and memories",
                    ProcessView::Suggestions => "Filter suggestions",
                };
                let filter = &mut view.filter;
                if search_field(ui, &p, "process_filter", filter, hint, width).changed() {
                    view.built_from = None;
                    view.scratch.invalidate();
                    view.agent_data.invalidate();
                }
            }
        });
        if !here {
            let detail = match &state.connection {
                ConnectionState::Connected(info) if cfg!(target_os = "linux") => format!(
                    "{} is another computer, and only processes on this one can be read.",
                    info.hostname
                ),
                ConnectionState::Connected(_) => "Processes can be read on Linux only.".to_owned(),
                _ => "Connect to a daemon on this computer to see its processes.".to_owned(),
            };
            empty_state(ui, &p, Icon::Cpu, "Processes not available", &detail, None);
            return;
        }
        if state.processes.snapshot.cores == 0 {
            // The first figures take two samples.
            ui.add_space(120.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
            let color = p.foreground_muted;
            paint_spinner(ui.painter(), rect.center(), 8.0, color, state.anim_time());
            ui.ctx().request_repaint();
            return;
        }
        view.ensure_fresh(state);
        show_summary(ui, state, &p);
        ui.add_space(10.0);
        let mut looking = false;
        let tabs = ui.horizontal(|ui| {
            let wide = ui.available_width() >= ui_row(640.0);
            let views = [
                (ProcessView::Running, "Running"),
                (ProcessView::Folders, if wide { "Disk space" } else { "Disk" }),
                (ProcessView::Filesystem, if wide { "Filesystem" } else { "FS" }),
                (ProcessView::Units, if wide { "Systemd units" } else { "Units" }),
                (ProcessView::Scratch, if wide { "Scratch files" } else { "Scratch" }),
                (ProcessView::AgentData, if wide { "Agent data" } else { "Data" }),
                (ProcessView::Suggestions, "Suggestions"),
            ];
            let picked = ui.scope(|ui| {
                ui.set_max_width(ui.available_width() - SPINNER_ROOM);
                segmented_control(ui, &p, &views, view.view)
            });
            if let Some(picked) = picked.inner {
                view.view = picked;
                if view.jump_filter.take().is_some_and(|filter| filter == view.filter) {
                    view.filter.clear();
                    view.built_from = None;
                    view.scratch.invalidate();
                    view.agent_data.invalidate();
                }
            }
            let busy = match view.view {
                ProcessView::Folders => match state.folder_sizes.left() {
                    0 => None,
                    left => Some(format!("Measuring {}", plural(left, "folder"))),
                },
                ProcessView::Scratch => progress_text(state.scratch.listing()),
                ProcessView::AgentData => agent_progress_text(state.agent_data.listing()),
                ProcessView::Suggestions => {
                    if state.units.list().is_none() {
                        Some("Checking systemd units".to_owned())
                    } else if state.folder_sizes.left() > 0 {
                        Some(format!("Measuring {}", plural(state.folder_sizes.left(), "folder")))
                    } else {
                        progress_text(state.scratch.listing())
                            .or_else(|| agent_progress_text(state.agent_data.listing()))
                    }
                }
                ProcessView::Running | ProcessView::Filesystem | ProcessView::Units => None,
            };
            looking = busy.is_some();
            if let Some(busy) = busy {
                ui.add_space(4.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                let color = p.foreground_muted;
                paint_spinner(ui.painter(), rect.center(), 5.0, color, state.anim_time());
                ui.ctx().request_repaint();
                if ui.available_width() >= 220.0 {
                    ui.label(muted(&p, busy));
                }
            }
        });
        ui.add_space(10.0);
        if view.view != ProcessView::Scratch && tabs.response.contains_pointer() {
            let ProcessPage { scratch, filter, toggled, .. } = &mut view;
            prepare_scratch(ui, state, &p, scratch, filter, toggled);
        }
        match view.view {
            ProcessView::Running => {}
            ProcessView::Folders => {
                action = show_folders(ui, state, &p, &view.filter);
                return;
            }
            ProcessView::Filesystem => {
                let ProcessPage { fs, filter, .. } = &mut view;
                action = show_filesystem(ui, state, &p, fs, filter);
                return;
            }
            ProcessView::Units => {
                action = show_units(ui, state, &p, &view.filter);
                return;
            }
            ProcessView::Scratch => {
                let ProcessPage { scratch, filter, toggled, .. } = &mut view;
                action = show_scratch(ui, state, &p, scratch, filter, toggled);
                return;
            }
            ProcessView::AgentData => {
                let ProcessPage { agent_data, filter, toggled, .. } = &mut view;
                action = show_agent_data(ui, state, &p, agent_data, filter, toggled);
                return;
            }
            ProcessView::Suggestions => {
                let ProcessPage { filter, confirming, suggested, .. } = &mut view;
                action = show_suggestions(ui, state, &p, filter, looking, confirming, suggested);
                return;
            }
        }
        if view.rows.is_empty() {
            let (title, detail) = if view.filter.trim().is_empty() {
                ("Nothing is running", "Processes show up here once an agent starts one.")
            } else {
                ("No matching processes", "Try a command, a workspace or a pid.")
            };
            empty_state(ui, &p, Icon::Cpu, title, detail, None);
            return;
        }
        let largest = view.rows.iter().map(|row| row.cpu).fold(100.0, f32::max);
        let list = ListContext {
            state,
            p: &p,
            confirming: view.confirming,
            full_bar: largest,
        };
        let mut still_asking = false;
        list_card(ui, &p, |ui| {
            show_column_titles(ui, &p, &mut view);
            for (i, row) in view.rows.iter().enumerate() {
                if row.depth == 0 {
                    hairline(ui, &p);
                }
                let last = i + 1 == view.rows.len();
                if let Some(picked) = show_row(ui, &list, row, last, &mut still_asking) {
                    action = Some(picked);
                }
            }
        });
        if !still_asking {
            view.confirming = None;
        }
    });

    let behavior = state.config.send_behavior;
    let sent = show_cleanup_confirm_modal(ui.ctx(), &p, behavior, &mut view.pending_prompt);
    action = sent.or(action);

    match action {
        Some(Action::Toggle(key)) => {
            if !view.toggled.remove(&key) {
                view.toggled.insert(key);
            }
            view.ui_rev = view.ui_rev.wrapping_add(1);
            view.built_from = None;
            view.scratch.invalidate();
            view.agent_data.invalidate();
        }
        Some(Action::Open(id)) => state.select_agent(id),
        Some(Action::OpenWorkspace(id)) => state.select_workspace(id),
        Some(Action::SwitchView(target, filter)) => {
            view.view = target;
            view.jump_filter = Some(filter.clone());
            view.filter = filter;
            view.confirming = None;
            view.built_from = None;
            view.scratch.invalidate();
            view.agent_data = AgentDataPage::default();
        }
        Some(Action::AskCleanup(offer)) => {
            view.confirming = None;
            view.pending_prompt = Some(offer);
        }
        Some(Action::SendPrompt { agent_id, prompt }) => {
            state.send_prompt_to_agent(agent_id, prompt);
        }
        Some(Action::Confirm(pid, started)) => view.confirming = Some((pid, started)),
        Some(Action::End(pid, name)) => {
            view.confirming = None;
            let message = match state.processes.end_tree(pid) {
                Ok(()) => format!("Ended {name}"),
                Err(error) => format!("Could not end {name}: {}", error_text(&error)),
            };
            state.show_toast(message);
        }
        None => {}
    }
    state.process_page = view;
}

struct FolderRow<'a> {
    size: FolderSize,
    path: String,
    /// The agent that used the folder last stands for it.
    agent: &'a AgentEntry,
}

impl FolderRow<'_> {
    const fn bytes(&self) -> u64 {
        match self.size {
            FolderSize::Known(bytes) => bytes,
            FolderSize::Pending | FolderSize::Missing => 0,
        }
    }
}

/// The workspace folders that match `query`, the largest first.
fn folder_rows<'a>(state: &'a AppState, query: &str) -> Vec<FolderRow<'a>> {
    let matches = |text: &str| text.to_lowercase().contains(query);
    let mut rows: Vec<_> = workspace_folders(&state.agents)
        .into_iter()
        .filter_map(|(folder, agents)| {
            let agent = agents.into_iter().max_by_key(|a| (a.updated_secs, &a.snapshot.id))?;
            let path = home_relative(std::path::Path::new(&folder));
            (matches(&path) || matches(&agent.project_label)).then(|| FolderRow {
                size: state.folder_sizes.get(&folder),
                path,
                agent,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.bytes().cmp(&a.bytes()).then_with(|| a.path.cmp(&b.path)));
    rows
}

fn show_folders(ui: &mut Ui, state: &AppState, p: &Palette, filter: &str) -> Option<Action> {
    let query = filter.trim().to_lowercase();
    let folders = folder_rows(state, &query);
    let Some(largest) = folders.first().map(FolderRow::bytes) else {
        let (title, detail) = if query.is_empty() {
            ("No workspace folders", "Folders show up here once an agent works in one.")
        } else {
            ("No matching folders", "Try a project or a part of its path.")
        };
        empty_state(ui, p, Icon::Folder, title, detail, None);
        return None;
    };
    let mut action = None;
    list_card(ui, p, |ui| {
        let count = folders.len();
        for (i, row) in folders.iter().enumerate() {
            let FolderRow { size, path, agent } = row;
            if i > 0 {
                hairline(ui, p);
            }
            let row_size = Vec2::new(ui.available_width(), ui_row(36.0));
            let (rect, slot) = ui.allocate_exact_size(row_size, Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let resp = ui.interact(rect, slot.id.with(path), Sense::click());
            let hovered = resp.hovered() || resp.has_focus();
            if hovered {
                let (top, bottom) = (if i == 0 { 7 } else { 0 }, if i + 1 == count { 7 } else { 0 });
                let radius = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
                ui.painter().rect_filled(rect, radius, hover_fill(p));
            }
            let cy = rect.center().y;
            let label = &agent.project_label;
            let icon_at = Pos2::new(rect.left() + 24.0, cy);
            let image = state.project_icon_for_cwd(&agent.snapshot.cwd);
            paint_project_icon(ui, icon_at, 16.0, image, agent.identity());
            let figure = match size {
                FolderSize::Known(bytes) => format_memory(*bytes),
                FolderSize::Pending => "Measuring".to_owned(),
                FolderSize::Missing => "Not found".to_owned(),
            };
            let (weight, color) = match size {
                FolderSize::Known(_) => (Weight::Medium, p.foreground),
                _ => (Weight::Regular, p.foreground_extra_muted),
            };
            let right = rect.right() - 16.0;
            let font = ui_font(weight, 12.0);
            paint_cached_text(
                ui.painter(),
                Pos2::new(right, cy),
                Align2::RIGHT_CENTER,
                figure,
                font,
                color,
            );
            let mut names_end = right - 84.0;
            if rect.width() >= ui_row(480.0) {
                const BAR_W: f32 = 120.0;
                let left = names_end - BAR_W;
                if matches!(size, FolderSize::Known(_)) {
                    let at = Pos2::new(left, (cy - 2.0).round());
                    let bar = Rect::from_min_size(at, Vec2::new(BAR_W, 4.0));
                    paint_meter(ui, p, bar, share(row.bytes(), largest), p.meter());
                }
                names_end = left - 16.0;
            }
            let left = rect.left() + 40.0;
            paint_name(ui, p, left, cy, names_end, (label, path), Weight::Medium);
            let title = agent.snapshot.display_title();
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{label}, {path}"))
            });
            if resp.clicked() {
                action = Some(Action::Open(agent.snapshot.id.clone()));
            }
            tooltip(resp, p, &format!("Open {title}"), None);
        }
    });
    action
}

/// Inline live sparkline inside a summary tile.
struct TileGraph {
    primary: Vec<f32>,
    primary_color: Color32,
    secondary: Option<(Vec<f32>, Color32)>,
    y_max: f32,
    tooltip: String,
}

/// One figure of the summary.
struct Tile {
    label: &'static str,
    value: String,
    detail: String,
    foot: Foot,
    graph: Option<TileGraph>,
}

/// The last line of a tile.
enum Foot {
    /// A filled share of something.
    Meter(f32, Color32),
    Text(String),
}

/// How many processes there are, over which agents.
fn count_text(processes: &[ProcessInfo]) -> String {
    let agents: HashSet<&str> = processes
        .iter()
        .filter_map(|p| match &p.owner {
            Owner::Agent { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let noun = if processes.len() == 1 { "process" } else { "processes" };
    let agents = plural(agents.len(), "agent");
    format!("{} {noun} in {agents} on this computer.", processes.len())
}

/// Totals over every process on the page, filtered out or not.
fn show_summary(ui: &mut Ui, state: &AppState, p: &Palette) {
    const GAP: f32 = 12.0;
    let snapshot = &state.processes.snapshot;
    let cpu: f32 = snapshot.processes.iter().map(|p| p.cpu).sum();
    let memory: u64 = snapshot.processes.iter().map(|p| p.memory).sum();
    let disk: DiskUse = snapshot.processes.iter().map(|p| p.disk).sum();
    let cores = snapshot.cores;
    let share_color = |share: f32| match share {
        0.95.. => Tone::Danger.fill(p),
        0.9.. => Tone::Warning.fill(p),
        _ => p.meter(),
    };
    let cpu_share = cpu / (cores as f32 * 100.0);
    let memory_share = share(memory, snapshot.total_memory);
    let history = &state.processes.history;
    let has_graph = history.len() >= 2;

    let (cpu_graph, mem_graph, disk_graph) = if has_graph {
        let mut cpu_vals = Vec::with_capacity(history.len());
        let mut mem_vals = Vec::with_capacity(history.len());
        let mut read_vals = Vec::with_capacity(history.len());
        let mut write_vals = Vec::with_capacity(history.len());
        let (mut peak_cpu, mut peak_mem, mut peak_r, mut peak_w) = (0.0f32, 0u64, 0u64, 0u64);
        for s in history {
            cpu_vals.push(s.cpu);
            mem_vals.push(s.memory as f32);
            read_vals.push(s.disk_read as f32);
            write_vals.push(s.disk_write as f32);
            peak_cpu = peak_cpu.max(s.cpu);
            peak_mem = peak_mem.max(s.memory);
            peak_r = peak_r.max(s.disk_read);
            peak_w = peak_w.max(s.disk_write);
        }
        let cpu_y_max = (peak_cpu * 1.15).max(100.0);
        let mem_y_max = (peak_mem as f32 * 1.15).max(64.0 * 1_048_576.0);
        let disk_y_max = (peak_r.max(peak_w) as f32 * 1.15).max(64.0 * 1024.0);
        let n = history.len();
        (
            Some(TileGraph {
                primary: cpu_vals,
                primary_color: share_color(cpu_share),
                secondary: None,
                y_max: cpu_y_max,
                tooltip: format!("CPU history ({n} samples)\nCurrent: {}\nPeak: {}", format_cpu(cpu), format_cpu(peak_cpu)),
            }),
            Some(TileGraph {
                primary: mem_vals,
                primary_color: share_color(memory_share),
                secondary: None,
                y_max: mem_y_max,
                tooltip: format!("Memory history ({n} samples)\nCurrent: {}\nPeak: {}", format_memory(memory), format_memory(peak_mem)),
            }),
            Some(TileGraph {
                primary: read_vals,
                primary_color: Tone::Info.fill(p),
                secondary: Some((write_vals, Tone::Warning.fill(p))),
                y_max: disk_y_max,
                tooltip: format!(
                    "Disk I/O history ({n} samples)\nCurrent: {}\nPeak: {} read, {} written",
                    disk_text(disk),
                    format_rate(peak_r),
                    format_rate(peak_w),
                ),
            }),
        )
    } else {
        (None, None, None)
    };

    let mut tiles = vec![
        Tile {
            label: "CPU",
            value: format_cpu(cpu),
            detail: format!("{:.1} of {cores} cores", cpu / 100.0),
            foot: Foot::Meter(cpu_share, share_color(cpu_share)),
            graph: cpu_graph,
        },
        Tile {
            label: "Memory",
            value: format_memory(memory),
            detail: match snapshot.total_memory {
                0 => String::new(),
                total => format!("of {}", format_memory(total)),
            },
            foot: Foot::Meter(memory_share, share_color(memory_share)),
            graph: mem_graph,
        },
        Tile {
            label: "Disk activity",
            value: format_rate(disk.total()),
            detail: String::new(),
            foot: Foot::Text(disk_split(disk)),
            graph: disk_graph,
        },
    ];
    if let Some(space) = snapshot.space {
        let used = space.total.saturating_sub(space.free);
        let used_share = share(used, space.total);
        tiles.push(Tile {
            label: "Disk used",
            value: format_memory(used),
            detail: format!("{} free", format_memory(space.free)),
            foot: Foot::Meter(used_share, share_color(used_share)),
            graph: None,
        });
    }
    let in_row = if ui.available_width() >= ui_row(640.0) { tiles.len() } else { 2 };
    let height = ui_row(if has_graph { 110.0 } else { 84.0 });
    for (i, tiles) in tiles.chunks(in_row).enumerate() {
        if i > 0 {
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let width = ((row.width() + GAP) / in_row as f32 - GAP).floor();
        for (i, tile) in tiles.iter().enumerate() {
            let left = row.left() + i as f32 * (width + GAP);
            // The last tile takes the pixels that rounding left over.
            let right = if i + 1 == tiles.len() { row.right() } else { left + width };
            let rect =
                Rect::from_min_max(Pos2::new(left, row.top()), Pos2::new(right, row.bottom()));
            paint_tile(ui, p, rect, tile);
        }
    }
}

fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64) as f32
    }
}

fn disk_text(disk: DiskUse) -> String {
    let (read, written) = (format_rate(disk.read), format_rate(disk.written));
    format!("{read} read, {written} written")
}

/// Both directions in the unit that [`format_rate`] picks for their total.
fn disk_split(disk: DiskUse) -> String {
    let (_, size) = rate_unit(disk.total());
    let (read, written) = (rate_figure(disk.read, size), rate_figure(disk.written, size));
    format!("{read} read, {written} written")
}

fn paint_tile(ui: &Ui, p: &Palette, rect: Rect, tile: &Tile) {
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(8),
        p.surface1,
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    let x = rect.left() + 16.0;
    let max = rect.width() - 32.0;
    let muted = p.foreground_muted;
    let small = ui_font(Weight::Medium, 12.0);
    let y = rect.top() + ui_row(20.0);
    paint_truncated_text(painter, x, y, max, tile.label, small, muted);
    let y = rect.top() + ui_row(44.0);
    let large = ui_font(Weight::SemiBold, 18.0);
    let value = truncated_galley(painter, &tile.value, large, p.foreground, max);
    let value_top = row_galley_top(painter, y, &value);
    // The detail is left out where only a stub of it would fit.
    let regular = ui_font(Weight::Regular, 12.0);
    let detail = painter.layout_no_wrap(tile.detail.clone(), regular.clone(), muted);
    let detail_x = x + value.size().x + 8.0;
    if detail_x + detail.size().x <= rect.right() - 16.0 {
        let detail_top = value_top + first_baseline(&value) - first_baseline(&detail);
        painter.galley(Pos2::new(detail_x, detail_top), detail, muted);
    }
    painter.galley(Pos2::new(x, value_top), value, p.foreground);
    if let Some(graph) = &tile.graph {
        let foot_top = match &tile.foot {
            Foot::Meter(_, _) => (rect.bottom() - 22.0).round(),
            Foot::Text(_) => (rect.bottom() - 26.0).round(),
        };
        let graph_top = (rect.top() + ui_row(58.0)).round();
        if foot_top - graph_top >= 12.0 {
            let graph_rect = Rect::from_min_max(
                Pos2::new(x, graph_top),
                Pos2::new(rect.right() - 16.0, foot_top),
            );
            let mut series = vec![GraphSeries {
                values: &graph.primary,
                color: graph.primary_color,
                fill_alpha: 0.18,
            }];
            if let Some((sec_vals, sec_col)) = &graph.secondary {
                series.push(GraphSeries {
                    values: sec_vals,
                    color: *sec_col,
                    fill_alpha: 0.16,
                });
            }
            paint_area_graph(painter, p, graph_rect, PERF_HISTORY_LEN, graph.y_max, &series);
            let resp = ui.interact(rect, ui.scope_id().with(("tile_graph", tile.label)), Sense::hover());
            if resp.hovered() {
                text_tooltip(resp, p, &graph.tooltip, ui_mono(11.0));
            }
        }
    }
    match &tile.foot {
        Foot::Meter(share, color) => {
            let bar = Rect::from_min_size(
                Pos2::new(x, (rect.bottom() - 18.0).round()),
                Vec2::new(max, 4.0),
            );
            paint_meter(ui, p, bar, *share, *color);
        }
        Foot::Text(text) => {
            let y = rect.bottom() - 16.0;
            paint_truncated_text(painter, x, y, max, text, regular, muted);
        }
    }
}

/// Right edges of the columns in a row, and whether the CPU column has room for its bar.
struct Columns {
    cpu: f32,
    memory: Option<f32>,
    disk: Option<f32>,
    pid: Option<f32>,
    name: f32,
    bars: bool,
}

impl Columns {
    fn new(row: Rect) -> Self {
        let at_least = |width: f32| row.width() >= ui_row(width);
        let bars = at_least(640.0);
        let mut right = row.right() - ACTION_W;
        let pid = bars.then_some(right);
        if bars {
            right -= ui_row(PID_W);
        }
        let less = if at_least(480.0) { 0.0 } else { TIGHTER_BY };
        let figure_w = ui_row(FIGURE_W - less);
        // In a narrow window names need the room more.
        let disk = at_least(400.0).then_some(right);
        if disk.is_some() {
            right -= figure_w;
        }
        let memory = at_least(280.0).then_some(right);
        let cpu = if memory.is_some() { right - figure_w } else { right };
        let cpu_w = if bars { BAR_W + 12.0 } else { 0.0 } + ui_row(NARROW_CPU_W - less);
        Self {
            cpu,
            memory,
            disk,
            pid,
            name: cpu - cpu_w,
            bars,
        }
    }
}

fn show_column_titles(ui: &mut Ui, p: &Palette, view: &mut ProcessPage) {
    let size = Vec2::new(ui.available_width(), ui_row(32.0));
    let (row, slot) = ui.allocate_exact_size(size, Sense::hover());
    let cy = row.center().y;
    let columns = Columns::new(row);
    let font = ui_font(Weight::Medium, 12.0);
    let titles = [
        (SortColumn::Name, "Name", Some(row.left() + 16.0)),
        (SortColumn::Cpu, "CPU", Some(columns.cpu)),
        (SortColumn::Memory, "Memory", columns.memory),
        (SortColumn::Disk, "Disk", columns.disk),
        (SortColumn::Pid, "PID", columns.pid),
    ];
    for (column, title, at) in titles {
        let Some(x) = at else { continue };
        let galley = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font.clone(), Color32::PLACEHOLDER);
        let text_w = galley.size().x;
        let left = if column == SortColumn::Name { x } else { x - text_w };
        let sorted = view.column == column;
        // The arrow stands on the free side of the title, so titles stay in line with the figures.
        let arrow_x = if column == SortColumn::Name {
            left + text_w + 10.0
        } else {
            left - 10.0
        };
        let hit = Rect::from_x_y_ranges(
            left.min(arrow_x - 6.0) - 4.0..=(left + text_w).max(arrow_x + 6.0) + 4.0,
            row.y_range(),
        );
        let resp = ui
            .interact(hit, slot.id.with(title), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let color = if sorted || resp.hovered() || resp.has_focus() {
            p.foreground
        } else {
            p.foreground_muted
        };
        let pos = Pos2::new(left, row_galley_top(ui.painter(), cy, &galley));
        ui.painter()
            .galley_with_override_text_color(pos, galley, color);
        if sorted {
            let from_top = (column == SortColumn::Name) == view.reversed;
            let arrow = if from_top {
                Icon::ArrowDown
            } else {
                Icon::ArrowUp
            };
            paint_icon(ui, arrow, Pos2::new(arrow_x, cy), 12.0, color);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), sorted, title)
        });
        if resp.clicked() {
            view.reversed = sorted && !view.reversed;
            view.column = column;
            view.built_from = None;
        }
    }
    let (icon, tip) = if view.agents_open {
        (Icon::ListChevronsDownUp, "Collapse all")
    } else {
        (Icon::ListChevronsUpDown, "Expand all")
    };
    let center = Pos2::new(row.right() - ACTION_W * 0.5, cy);
    let fold = IconButton::new(icon, tip).small();
    if fold.show_at(ui, p, center, slot.id.with("fold")).clicked() {
        view.agents_open = !view.agents_open;
        view.toggled.clear();
        view.built_from = None;
    }
}

/// What every row needs to draw itself.
struct ListContext<'a> {
    state: &'a AppState,
    p: &'a Palette,
    confirming: Option<(u32, u64)>,
    /// CPU use that fills a row's bar.
    full_bar: f32,
}

/// Sets `still_asking` when the pointer is on the row whose end button waits for a second click.
fn show_row(
    ui: &mut Ui,
    list: &ListContext<'_>,
    row: &Row,
    last: bool,
    still_asking: &mut bool,
) -> Option<Action> {
    let (state, p) = (list.state, list.p);
    let size = Vec2::new(ui.available_width(), ui_row(ROW_HEIGHT));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let sense = if row.open.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, ui.scope_id().with(&row.key), sense);
    let hovered = resp.has_focus() || pointer_in(ui, rect);
    if hovered {
        let bottom = if last { 7 } else { 0 };
        let radius = CornerRadius {
            nw: 0,
            ne: 0,
            sw: bottom,
            se: bottom,
        };
        ui.painter().rect_filled(rect, radius, hover_fill(p));
    }
    let columns = Columns::new(rect);
    let cy = rect.center().y;
    for level in 0..row.depth {
        let x = rect.left() + FIRST_CHEVRON_X + f32::from(level) * INDENT;
        paint_vertical_rule(ui, x.floor(), rect.y_range(), p.tree_guide);
    }
    let mut left = rect.left() + FIRST_CHEVRON_X + f32::from(row.depth) * INDENT;
    if let Some(open) = row.open {
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let tint = if hovered {
            p.foreground
        } else {
            p.foreground_muted
        };
        paint_icon(ui, chevron, Pos2::new(left, cy), 14.0, tint);
    }
    left += 14.0;

    let mut action = (resp.clicked() && row.open.is_some())
        .then(|| Action::Toggle(row.key.clone()));
    let right = columns.name;
    let icon_at = Pos2::new(left + 8.0, cy);
    let name_at = left + 24.0;
    let mut pid = None;
    let mut full_command = None;
    let name = match &row.kind {
        RowKind::Process { info, is_root } => {
            pid = Some(info.pid);
            if hovered && info.owner != Owner::Paseo {
                let id = (info.pid, info.started);
                let asked = list.confirming == Some(id);
                *still_asking |= asked;
                if asked {
                    pid = None;
                }
                let has_children = row.open.is_some();
                if end_button(ui, p, rect, asked, has_children, resp.id.with("end")) {
                    action = Some(if asked {
                        Action::End(info.pid, info.name.clone())
                    } else {
                        Action::Confirm(id.0, id.1)
                    });
                }
            }
            let command = format!("{} {}", info.name, info.args);
            let (icon, name, detail) = match &info.owner {
                Owner::Terminal { .. } if *is_root => {
                    (Some(Icon::SquareTerminal), "Terminal", command.as_str())
                }
                Owner::Script { name, .. } if *is_root => {
                    (Some(Icon::Play), name.as_str(), command.as_str())
                }
                _ => (None, info.name.as_str(), info.args.as_str()),
            };
            let mut x = left;
            if let Some(icon) = icon {
                paint_icon(ui, icon, icon_at, 14.0, p.foreground_muted);
                x = name_at;
            }
            let cut = paint_command(ui, p, x, cy, right, name, detail.trim());
            full_command = cut.then_some(command);
            info.name.as_str()
        }
        RowKind::Agent { id } => {
            let entry = state.agents.get(id)?;
            let snap = &entry.snapshot;
            let status = state.agent_status(id);
            paint_status_indicator(ui.painter(), icon_at, status, p, state.anim_time());
            if hovered {
                let center = Pos2::new(rect.right() - ACTION_W * 0.5, cy);
                let open = IconButton::new(Icon::ArrowRight, "Open workspace").small();
                if open.show_at(ui, p, center, resp.id.with("open")).clicked() {
                    action = Some(Action::Open(id.clone()));
                }
            }
            let provider = provider_name(&state.providers, &snap.provider);
            let title = snap.display_title();
            paint_name(ui, p, name_at, cy, right, (title, &provider), Weight::Regular);
            title
        }
        RowKind::LeftoverAgent { label } => {
            ui.painter().circle_filled(icon_at, 3.0, p.dot_idle);
            paint_name(ui, p, name_at, cy, right, (label, ""), Weight::Regular);
            label
        }
        RowKind::Project { label, cwd, folder } => {
            let fallback = (identity_color(label), identity_initial(label));
            let image = state.project_icon_for_cwd(cwd);
            paint_project_icon(ui, icon_at, 16.0, image, fallback);
            let size = match state.folder_sizes.get(folder) {
                FolderSize::Known(bytes) => format!("{} on disk", format_memory(bytes)),
                _ => String::new(),
            };
            paint_name(ui, p, name_at, cy, right, (label, &size), Weight::Medium);
            label
        }
        RowKind::Leftover => {
            paint_icon(ui, Icon::Archive, icon_at, 16.0, p.foreground_muted);
            let text = ("Not in the sidebar", "archived agents that still run something");
            paint_name(ui, p, name_at, cy, right, text, Weight::Medium);
            text.0
        }
        RowKind::Paseo => {
            paint_icon(ui, Icon::Server, icon_at, 16.0, p.foreground_muted);
            let text = ("Paseo", "daemon, plugins and this window");
            paint_name(ui, p, name_at, cy, right, text, Weight::Medium);
            text.0
        }
    };

    paint_figures(ui, list, &columns, cy, row, pid);
    if row.open.is_some() {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), name)
        });
    }
    let disk = columns.memory.zip(columns.disk).filter(|_| row.disk.total() >= 512);
    let disk = disk.map(|(memory, disk)| Rect::from_x_y_ranges(memory + 12.0..=disk, rect.y_range()));
    if let Some(disk) = disk.filter(|disk| pointer_in(ui, *disk)) {
        let resp = ui.interact(disk, resp.id.with("disk"), Sense::hover());
        tooltip(resp, p, &disk_text(row.disk), None);
    } else if let Some(command) = full_command {
        text_tooltip(resp, p, &command, ui_mono(12.0));
    }
    action
}

/// Asks to end a process, then does it: a cross first, and a worded button after a click on it.
pub fn end_button(
    ui: &Ui,
    p: &Palette,
    row: Rect,
    asked: bool,
    has_children: bool,
    id: egui::Id,
) -> bool {
    let cy = row.center().y;
    if !asked {
        let tip = if has_children {
            "End this process and everything under it"
        } else {
            "End this process"
        };
        let center = Pos2::new(row.right() - ACTION_W * 0.5, cy);
        let button = IconButton::new(Icon::X, tip).small().danger();
        return button.show_at(ui, p, center, id).clicked();
    }
    let label = if has_children { "End all" } else { "End" };
    let font = ui_font(Weight::Medium, 12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, p.status_danger);
    let size = Vec2::new((galley.size().x + 16.0).ceil(), 22.0);
    let right = row.right() - 6.0;
    let button = Rect::from_min_size(Pos2::new(right - size.x, (cy - 11.0).round()), size);
    let resp = ui.interact(button, id.with("confirm"), Sense::click());
    let alpha = if resp.hovered() { 0.28 } else { 0.16 };
    ui.painter().rect(
        button,
        CornerRadius::same(5),
        p.status_danger.gamma_multiply(alpha),
        Stroke::new(1.0, p.status_danger.gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    let pos = button.center() - galley.size() * 0.5;
    ui.painter().galley(pos, galley, p.status_danger);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    // The second half of a double click on the cross is no answer.
    resp.clicked() && !resp.double_clicked()
}

/// Paints a title and a muted detail after it, both cut at `right`.
pub fn paint_name(
    ui: &Ui,
    p: &Palette,
    left: f32,
    cy: f32,
    right: f32,
    (title, detail): (&str, &str),
    weight: Weight,
) {
    let font = ui_font(weight, 13.0);
    let width = paint_truncated_text(
        ui.painter(),
        left,
        cy,
        right - left,
        title,
        font,
        p.foreground,
    );
    let x = left + width + 8.0;
    let font = ui_font(Weight::Regular, 12.0);
    let color = p.foreground_extra_muted;
    // A few words that end in dots say nothing.
    let fits = || {
        let galley = ui.painter().layout_no_wrap(detail.to_owned(), font.clone(), color);
        galley.size().x <= right - x
    };
    if right - x >= 120.0 || fits() {
        paint_truncated_text(ui.painter(), x, cy, right - x, detail, font, color);
    }
}

/// Paints a program and its arguments. Returns whether they did not fit.
fn paint_command(
    ui: &Ui,
    p: &Palette,
    left: f32,
    cy: f32,
    right: f32,
    name: &str,
    args: &str,
) -> bool {
    let font = ui_font(Weight::Regular, 13.0);
    let painter = ui.painter();
    let name_w = paint_truncated_text(painter, left, cy, right - left, name, font, p.foreground);
    let x = left + name_w + 8.0;
    let mono = ui_mono(12.0);
    let needed = painter
        .layout_no_wrap(args.to_owned(), mono.clone(), Color32::PLACEHOLDER)
        .size()
        .x;
    let color = p.foreground_extra_muted;
    paint_truncated_text(painter, x, cy, right - x, args, mono, color);
    needed > right - x
}

fn paint_figures(
    ui: &Ui,
    list: &ListContext<'_>,
    columns: &Columns,
    cy: f32,
    row: &Row,
    pid: Option<u32>,
) {
    let p = list.p;
    let tone = cpu_tone(row.cpu, list.state.processes.snapshot.cores);
    let idle = row.cpu < 0.5;
    if columns.bars && !idle {
        let left = columns.cpu - ui_row(NARROW_CPU_W) - BAR_W + 8.0;
        let bar = Rect::from_min_size(
            Pos2::new(left, (cy - 2.0).round()),
            Vec2::new(BAR_W, 4.0),
        );
        let share = row.cpu / list.full_bar;
        let color = tone.map_or(p.meter(), |tone| tone.fill(p));
        paint_meter(ui, p, bar, share, color);
    }
    let color = if idle {
        p.foreground_extra_muted
    } else {
        tone.map_or(p.foreground, |tone| tone.color(p))
    };
    let figure = ui_font(Weight::Regular, 12.0);
    let paint = |x: f32, text: String, color: Color32| {
        let at = Pos2::new(x, cy);
        paint_cached_text(ui.painter(), at, Align2::RIGHT_CENTER, text, figure.clone(), color);
    };
    paint(columns.cpu, format_cpu(row.cpu), color);
    if let Some(x) = columns.memory {
        paint(x, format_memory(row.memory), p.foreground_muted);
    }
    let disk = row.disk.total();
    let color = match disk {
        ..512 => p.foreground_extra_muted,
        512..1_048_576 => p.foreground_muted,
        _ => p.foreground,
    };
    if let Some(x) = columns.disk {
        paint(x, format_rate(disk), color);
    }
    if let (Some(x), Some(pid)) = (columns.pid, pid) {
        paint(x, pid.to_string(), p.foreground_extra_muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::AgentSnapshot;
    use crate::state::AgentEntry;
    use crate::theme::ThemeKind;
    use crate::ui::widgets::text_baselines;

    fn process(pid: u32, parent: u32, agent: &str, name: &str, cpu: f32) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent,
            started: 1,
            name: name.into(),
            args: String::new(),
            owner: Owner::Agent {
                id: agent.into(),
                cwd: Some("/w/old".into()),
            },
            cpu,
            memory: 1_048_576,
            disk: DiskUse {
                read: 1024,
                written: u64::from(pid),
            },
        }
    }

    #[test]
    fn the_detail_of_a_tile_stands_on_the_baseline_of_its_figure() {
        let p = Palette::for_theme(ThemeKind::Light);
        let tile = Tile {
            label: "CPU",
            value: "85%".to_owned(),
            detail: "0.9 of 32 cores".to_owned(),
            foot: Foot::Meter(0.1, p.meter()),
            graph: None,
        };
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for top in [40.0, 131.2] {
                let rect = Rect::from_min_size(Pos2::new(20.0, top), Vec2::new(220.0, 84.0));
                let baselines = text_baselines(ppp, |ui| paint_tile(ui, &p, rect, &tile));
                assert_eq!(baselines.len(), 3);
                assert_eq!(baselines[1], baselines[2], "at {ppp}, {top}");
            }
        }
    }

    fn state() -> AppState {
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        for (id, cwd) in [("a", "/w/app"), ("b", "/w/lib")] {
            let snapshot = AgentSnapshot {
                id: id.into(),
                cwd: cwd.into(),
                title: Some(format!("Task {id}")),
                ..Default::default()
            };
            let entry = AgentEntry::from_snapshot(snapshot, None);
            state.agents.insert(id.into(), entry);
        }
        state.rebuild_sorted_agents();
        state.processes.snapshot.cores = 8;
        state.processes.snapshot.processes = vec![
            process(10, 1, "a", "claude", 5.0),
            process(11, 10, "a", "zsh", 0.0),
            process(12, 11, "a", "cargo", 90.0),
            process(20, 1, "b", "codex", 200.0),
            process(30, 1, "gone", "vite", 1.0),
        ];
        state
    }

    fn summary(page: &ProcessPage) -> Vec<(u8, String, f32)> {
        let name = |row: &Row| match &row.kind {
            RowKind::Project { label, .. } | RowKind::LeftoverAgent { label } => label.clone(),
            RowKind::Agent { id } => id.clone(),
            RowKind::Leftover => "leftover".into(),
            RowKind::Paseo => "paseo".into(),
            RowKind::Process { info, .. } => info.name.clone(),
        };
        page.rows.iter().map(|r| (r.depth, name(r), r.cpu)).collect()
    }

    #[test]
    fn totals_roll_up_and_the_busiest_project_comes_first() {
        let state = state();
        let mut page = ProcessPage::default();
        page.rebuild(&state);
        let rows = summary(&page);
        let expected = [
            (0, "lib", 200.0),
            (1, "b", 200.0),
            (0, "app", 95.0),
            (1, "a", 95.0),
            (0, "leftover", 1.0),
            (1, "Agent in old", 1.0),
        ];
        let expected: Vec<_> = expected.map(|(d, n, c)| (d, n.to_owned(), c)).into();
        assert_eq!(rows, expected);
    }

    #[test]
    fn a_project_inside_another_is_part_of_its_total() {
        let mut state = state();
        let agent = state.agents.get_mut("b").expect("listed");
        agent.snapshot.cwd = "/w/app/lib".into();
        let mut page = ProcessPage::default();
        page.rebuild(&state);
        let expected = [
            (0, "app", 295.0),
            (1, "lib", 200.0),
            (2, "b", 200.0),
            (1, "a", 95.0),
        ];
        let expected: Vec<_> = expected.map(|(d, n, c)| (d, n.to_owned(), c)).into();
        assert_eq!(summary(&page)[..4], expected);
    }

    #[test]
    fn an_open_process_shows_its_own_use() {
        let state = state();
        let mut page = ProcessPage {
            filter: "cargo".into(),
            ..Default::default()
        };
        page.rebuild(&state);
        let rows = summary(&page);
        let expected = [
            (0, "app", 95.0),
            (1, "a", 95.0),
            (2, "claude", 5.0),
            (3, "zsh", 0.0),
            (4, "cargo", 90.0),
        ];
        let expected: Vec<_> = expected.map(|(d, n, c)| (d, n.to_owned(), c)).into();
        assert_eq!(rows, expected);
        page.toggled.insert("11:1".into());
        page.rebuild(&state);
        assert_eq!(summary(&page)[3], (3, "zsh".to_owned(), 90.0));
    }

    #[test]
    fn disk_use_rolls_up_and_sorts() {
        let state = state();
        let mut page = ProcessPage {
            column: SortColumn::Disk,
            ..Default::default()
        };
        page.rebuild(&state);
        let disk: Vec<_> = page.rows.iter().map(|r| (r.depth, r.disk.read, r.disk.written)).collect();
        let expected = [
            (0, 3072, 33),
            (1, 3072, 33),
            (0, 1024, 30),
            (1, 1024, 30),
            (0, 1024, 20),
            (1, 1024, 20),
        ];
        assert_eq!(disk, expected);
    }

    #[test]
    fn workspace_folders_are_listed_by_size_without_the_home_folder() {
        let mut state = state();
        let home = std::env::home_dir().expect("home");
        for (id, cwd) in [("c", "/w/new/"), ("d", home.to_str().expect("utf-8"))] {
            let snapshot = AgentSnapshot { id: id.into(), cwd: cwd.into(), ..Default::default() };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snapshot, None));
        }
        state.folder_sizes.set(&[("/w/app", 5), ("/w/lib", 9)]);
        let rows = |query| -> Vec<_> {
            let rows = folder_rows(&state, query);
            rows.into_iter().map(|row| (row.path, row.size)).collect()
        };
        let lib = ("/w/lib".to_owned(), FolderSize::Known(9));
        let app = ("/w/app".to_owned(), FolderSize::Known(5));
        let new = ("/w/new".to_owned(), FolderSize::Pending);
        assert_eq!(rows(""), [lib.clone(), app, new]);
        assert_eq!(rows("lib"), [lib]);
    }

    #[test]
    fn figures_keep_a_steady_width() {
        assert_eq!(format_cpu(0.0), "0%");
        assert_eq!(format_cpu(0.5), "1%");
        assert_eq!(format_cpu(3.44), "3%");
        assert_eq!(format_cpu(312.4), "312%");
        assert_eq!(format_cpu(566.5), "567%");
        assert_eq!(format_memory(0), "0 KB");
        assert_eq!(format_memory(300 * 1024), "300 KB");
        assert_eq!(format_memory(1_048_576 * 812), "812 MB");
        assert_eq!(format_memory(1_048_576 * 2048), "2.0 GB");
        assert_eq!(format_memory(810 << 30), "810 GB");
        assert_eq!(format_memory(1 << 41), "2.0 TB");
        assert_eq!(format_rate(0), "0 KB/s");
        assert_eq!(format_rate(100), "0 KB/s");
        assert_eq!(format_rate(6700), "7 KB/s");
        assert_eq!(format_rate(700 * 1024), "700 KB/s");
        assert_eq!(format_rate(1_048_576 * 3 / 2), "1.5 MB/s");
        assert_eq!(format_rate(1_048_576 * 240), "240 MB/s");
        assert_eq!(format_rate(1 << 31), "2.0 GB/s");
        let disk = DiskUse {
            read: 1_048_576 * 6,
            written: 1_048_576 * 88,
        };
        assert_eq!(disk_split(disk), "6.0 read, 88 written");
        assert_eq!(disk_split(DiskUse::default()), "0 read, 0 written");
    }
}
