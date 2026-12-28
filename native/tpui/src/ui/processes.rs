//! The process list: what every agent runs on this computer, and what that costs.

use crate::clipboard::write_clipboard_text;
use crate::flow;
use crate::folder_sizes::{FolderSize, workspace_folders};
use crate::gpu::{GpuInfo, summary_utilization, summary_vram};
use crate::icons::Icon;
use crate::processes::{DiskUse, Owner, PERF_HISTORY_LEN, ProcessInfo, ROW_SPARKLINE_LEN};
use crate::sidebar_tree::{identity_initial, project_location};
use crate::state::{
    AgentEntry, AppState, ConnectionState, error_text, home_relative, plural, provider_name,
};
use crate::theme::{Palette, identity_color, ui_font, ui_mono, ui_row};
use crate::ui::agent_data::{AgentDataPage, agent_progress_text, show_agent_data};
use crate::ui::fs_stats::{FsPage, GraphSeries, GraphWindow, paint_area_graph, show_filesystem};
use crate::ui::plugins::{PAGE_WIDTH, list_card};
use crate::ui::scratch::{ScratchPage, prepare_scratch, progress_text, show_scratch};
use crate::ui::suggestions::{PendingCleanupPrompt, show_cleanup_confirm_modal, show_suggestions};
use crate::ui::units::show_units;
use crate::ui::widgets::{
    IconButton, Tone, empty_state, first_baseline, hairline, hover_fill, muted, neutral_fill, page,
    page_header, paint_cached_text, paint_hover, paint_icon, paint_meter, paint_project_icon,
    paint_spinner, paint_status_indicator, paint_truncated_text, paint_vertical_rule, pointer_in,
    row_galley_top, search_field, segmented_control, text_tooltip, tooltip, truncated_galley,
};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const ROW_HEIGHT: f32 = 30.0;
const INDENT: f32 = 20.0;
pub const FIRST_CHEVRON_X: f32 = 18.0;
const ACTION_W: f32 = 36.0;
const PID_W: f32 = 76.0;
/// The memory and the disk column.
const FIGURE_W: f32 = 84.0;
const GPU_W: f32 = 58.0;
const VRAM_W: f32 = 78.0;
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
    Gpu,
    Vram,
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
    /// Cached zero-walk build/cache directory names detected inside each workspace folder.
    #[serde(skip)]
    cache_dir_hints: HashMap<String, Vec<String>>,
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
    gpu: f32,
    vram: u64,
    disk: DiskUse,
    listening_ports: Vec<u16>,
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
    gpu: f32,
    vram: u64,
    disk: DiskUse,
    listening_ports: Vec<u16>,
    children: Vec<Self>,
}

impl Node {
    fn new(kind: RowKind, key: String, name: String, children: Vec<Self>) -> Self {
        let (own_cpu, own_memory, own_gpu, own_vram, own_disk, mut listening_ports) = match &kind {
            RowKind::Process { info, .. } => (
                info.cpu,
                info.memory,
                info.gpu,
                info.vram,
                info.disk,
                info.listening_ports.clone(),
            ),
            _ => (0.0, 0, 0.0, 0, DiskUse::default(), Vec::new()),
        };
        for child in &children {
            listening_ports.extend_from_slice(&child.listening_ports);
        }
        listening_ports.sort_unstable();
        listening_ports.dedup();
        Self {
            cpu: own_cpu + children.iter().map(|c| c.cpu).sum::<f32>(),
            memory: own_memory + children.iter().map(|c| c.memory).sum::<u64>(),
            gpu: own_gpu + children.iter().map(|c| c.gpu).sum::<f32>(),
            vram: own_vram + children.iter().map(|c| c.vram).sum::<u64>(),
            disk: own_disk + children.iter().map(|c| c.disk).sum(),
            listening_ports,
            kind,
            key,
            name,
            children,
        }
    }

    /// Drops what `query` does not match. A match keeps everything below it.
    fn filter(mut self, query: &str) -> Option<Self> {
        let port_query = query.strip_prefix(':').unwrap_or(query);
        let port_match = port_query
            .parse::<u16>()
            .ok()
            .is_some_and(|p| self.listening_ports.contains(&p));
        let own = match &self.kind {
            RowKind::Process { info, .. } => {
                info.args.to_lowercase().contains(query) || info.pid.to_string() == query || port_match
            }
            _ => port_match,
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
        let (cpu, memory, gpu, vram, disk, listening_ports) = match &self.kind {
            RowKind::Process { info, .. } if open == Some(true) => (
                info.cpu,
                info.memory,
                info.gpu,
                info.vram,
                info.disk,
                info.listening_ports.clone(),
            ),
            _ => (
                self.cpu,
                self.memory,
                self.gpu,
                self.vram,
                self.disk,
                self.listening_ports,
            ),
        };
        rows.push(Row {
            kind: self.kind,
            key: self.key,
            depth,
            cpu,
            memory,
            gpu,
            vram,
            disk,
            listening_ports,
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
            SortColumn::Gpu => (b.gpu.round() as u32).cmp(&(a.gpu.round() as u32)),
            SortColumn::Vram => b.vram.cmp(&a.vram),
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
        let remote = !here && state.is_remote_resources();
        let available = here || remote;
        let remote_host = match &state.connection {
            ConnectionState::Connected(info) => Some(info.hostname.as_str()),
            _ => None,
        };
        let snapshot = &state.processes.snapshot;
        let subtitle = if here && snapshot.cores > 0 {
            count_text(&snapshot.processes, None)
        } else if remote && snapshot.cores > 0 {
            count_text(&snapshot.processes, remote_host)
        } else if remote {
            format!(
                "Reading live resources from {}…",
                remote_host.unwrap_or("remote host")
            )
        } else {
            "What your agents run on this computer, and what it takes.".to_owned()
        };
        page_header(ui, &p, "Resources", &subtitle, |ui| {
            if available {
                if snapshot.cores > 0 {
                    let win_label = view.fs.graph_window().label();
                    let (wrect, wresp) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), Sense::click());
                    let wresp = wresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect(
                        wrect,
                        CornerRadius::same(6),
                        if wresp.hovered() { hover_fill(&p) } else { neutral_fill(&p) },
                        Stroke::new(1.0, p.border),
                        egui::StrokeKind::Inside,
                    );
                    paint_cached_text(
                        ui.painter(),
                        wrect.center(),
                        Align2::CENTER_CENTER,
                        win_label,
                        ui_mono(11.0),
                        p.foreground_muted,
                    );
                    if wresp.clicked() {
                        view.fs.toggle_graph_window();
                        view.ui_rev = view.ui_rev.wrapping_add(1);
                    }
                    tooltip(wresp, &p, "Toggle performance graph history (2m / 15m)", None);
                    ui.add_space(6.0);
                }
                let width = ui.available_width().min(220.0);
                let hint = match view.view {
                    ProcessView::Running => "Filter processes or :port",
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
        if !available {
            let detail = match &state.connection {
                ConnectionState::Connected(info) if state.remote_resources.unsupported.is_some() => {
                    format!(
                        "{} is running an older daemon that does not expose remote resource snapshots yet.",
                        info.hostname
                    )
                }
                ConnectionState::Connected(info) if cfg!(target_os = "linux") => format!(
                    "{} is another computer, and only processes on this one can be read.",
                    info.hostname
                ),
                ConnectionState::Connected(_) => "Processes can be read on Linux only.".to_owned(),
                _ => "Connect to a daemon to see its resources.".to_owned(),
            };
            empty_state(ui, &p, Icon::Cpu, "Resources not available", &detail, None);
            return;
        }
        if remote
            && !matches!(
                view.view,
                ProcessView::Running | ProcessView::Filesystem | ProcessView::Suggestions
            )
        {
            view.view = ProcessView::Running;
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
        show_summary(ui, state, &p, view.fs.graph_window());
        ui.add_space(10.0);
        let mut looking = false;
        let tabs = ui.horizontal(|ui| {
            let wide = ui.available_width() >= ui_row(640.0);
            let picked = if remote {
                let views = [
                    (ProcessView::Running, "Running"),
                    (ProcessView::Filesystem, if wide { "Filesystem" } else { "FS" }),
                    (ProcessView::Suggestions, "Suggestions"),
                ];
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width() - SPINNER_ROOM);
                    segmented_control(ui, &p, &views, view.view)
                })
            } else {
                let views = [
                    (ProcessView::Running, "Running"),
                    (ProcessView::Folders, if wide { "Disk space" } else { "Disk" }),
                    (ProcessView::Filesystem, if wide { "Filesystem" } else { "FS" }),
                    (ProcessView::Units, if wide { "Systemd units" } else { "Units" }),
                    (ProcessView::Scratch, if wide { "Scratch files" } else { "Scratch" }),
                    (ProcessView::AgentData, if wide { "Agent data" } else { "Data" }),
                    (ProcessView::Suggestions, "Suggestions"),
                ];
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width() - SPINNER_ROOM);
                    segmented_control(ui, &p, &views, view.view)
                })
            };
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
                    if remote {
                        None
                    } else if state.units.list().is_none() {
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
        if !remote && view.view != ProcessView::Scratch && tabs.response.contains_pointer() {
            let ProcessPage { scratch, filter, toggled, .. } = &mut view;
            prepare_scratch(ui, state, &p, scratch, filter, toggled);
        }
        match view.view {
            ProcessView::Running => {}
            ProcessView::Folders => {
                action = show_folders(ui, state, &p, &view.filter, &mut view.cache_dir_hints);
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
        if let Some(port_action) = show_listening_ports_bar(ui, state, &p, &mut view) {
            action = Some(port_action);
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
        let show_gpu = has_gpu_telemetry(state);
        let list = ListContext {
            state,
            p: &p,
            confirming: view.confirming,
            full_bar: largest,
            show_gpu,
            can_end: here,
        };
        let mut still_asking = false;
        list_card(ui, &p, |ui| {
            show_column_titles(ui, &p, &mut view, show_gpu);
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

/// Well-known build and cache directories checked in O(1) without walking a workspace tree.
const KNOWN_WORKSPACE_CACHE_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".zig-cache",
    "zig-out",
    ".next",
    "dist",
    "build",
    ".venv",
    ".turbo",
    ".parcel-cache",
    ".pytest_cache",
    ".gradle",
];

/// Returns existing build/cache directories for `folder` using only direct `stat` probes (no walk).
pub fn detect_workspace_cache_dirs(folder: &str) -> Vec<String> {
    let root = Path::new(folder);
    let mut found = Vec::new();
    for &name in KNOWN_WORKSPACE_CACHE_DIRS {
        if root.join(name).is_dir() {
            found.push(name.to_owned());
        }
    }
    if let Some(base) = root.file_name().and_then(|s| s.to_str())
        && !base.is_empty()
        && let Ok(home) = std::env::var("HOME")
    {
        let user_cache = Path::new(&home).join(".cache").join(base);
        if user_cache.is_dir() {
            found.push(format!("~/.cache/{base}"));
        }
    }
    if let Ok(cargo_target) = std::env::var("CARGO_TARGET_DIR")
        && !cargo_target.is_empty()
    {
        let ct = Path::new(&cargo_target);
        if ct.is_dir() && !ct.starts_with(root) && root.join("Cargo.toml").is_file() {
            found.push(format!("CARGO_TARGET_DIR ({})", home_relative(ct)));
        }
    }
    found
}

struct FolderRow<'a> {
    size: FolderSize,
    folder: String,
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
            let path = home_relative(Path::new(&folder));
            (matches(&path) || matches(&agent.project_label)).then(|| FolderRow {
                size: state.folder_sizes.get(&folder),
                folder,
                path,
                agent,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.bytes().cmp(&a.bytes()).then_with(|| a.path.cmp(&b.path)));
    rows
}

fn show_folders(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    filter: &str,
    cache_hints: &mut HashMap<String, Vec<String>>,
) -> Option<Action> {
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
    if cache_hints.len() > 256 {
        cache_hints.clear();
    }
    let mut action = None;
    list_card(ui, p, |ui| {
        let count = folders.len();
        for (i, row) in folders.iter().enumerate() {
            let FolderRow { size, folder, path, agent } = row;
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
            let (top, bottom) = (if i == 0 { 7 } else { 0 }, if i + 1 == count { 7 } else { 0 });
            let radius = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
            paint_hover(ui, p, resp.id, rect, radius, hovered);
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
            let caches = cache_hints
                .entry(folder.clone())
                .or_insert_with(|| detect_workspace_cache_dirs(folder));
            let detail = if caches.is_empty() {
                path.clone()
            } else {
                let shown: Vec<&str> = caches.iter().take(2).map(String::as_str).collect();
                let extra = caches.len().saturating_sub(2);
                if extra > 0 {
                    format!("{path} · {} +{extra}", shown.join(", "))
                } else {
                    format!("{path} · {}", shown.join(", "))
                }
            };
            let left = rect.left() + 40.0;
            paint_name(ui, p, left, cy, names_end, (label, &detail), Weight::Medium);
            let title = agent.snapshot.display_title();
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{label}, {path}"))
            });
            if resp.clicked() {
                action = Some(Action::Open(agent.snapshot.id.clone()));
            }
            let tip = if caches.is_empty() {
                format!("Open {title}")
            } else {
                format!("Open {title}\nBuild/cache dirs: {}", caches.join(", "))
            };
            text_tooltip(resp, p, &tip, ui_font(Weight::Regular, 11.5));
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
}

/// One figure of the summary.
struct Tile {
    label: &'static str,
    value: String,
    detail: String,
    foot: Foot,
    graph: Option<TileGraph>,
    tooltip: Option<String>,
}

/// The last line of a tile.
enum Foot {
    /// A filled share of something.
    Meter(f32, Color32),
    Text(String),
}

fn has_gpu_telemetry(state: &AppState) -> bool {
    !state.processes.snapshot.gpus.is_empty()
        || state
            .processes
            .snapshot
            .processes
            .iter()
            .any(|p| p.gpu > 0.0 || p.vram > 0)
}

fn format_gpu_device_line(gpu: &GpuInfo) -> String {
    let mut parts = Vec::new();
    if let Some(util) = gpu.utilization {
        parts.push(format_cpu(util));
    }
    if let (Some(used), Some(total)) = (gpu.vram_used, gpu.vram_total) {
        parts.push(format!("{} / {}", format_memory(used), format_memory(total)));
    } else if let Some(used) = gpu.vram_used {
        parts.push(format_memory(used));
    }
    if parts.is_empty() {
        format!("{} ({})", gpu.name, gpu.id)
    } else {
        format!("{} ({}): {}", gpu.name, gpu.id, parts.join(", "))
    }
}

/// How many processes there are, over which agents.
fn count_text(processes: &[ProcessInfo], remote_host: Option<&str>) -> String {
    let agents: HashSet<&str> = processes
        .iter()
        .filter_map(|p| match &p.owner {
            Owner::Agent { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let noun = if processes.len() == 1 { "process" } else { "processes" };
    let agents = plural(agents.len(), "agent");
    match remote_host {
        Some(host) => format!("{} {noun} in {agents} on {host} (remote).", processes.len()),
        None => format!("{} {noun} in {agents} on this computer.", processes.len()),
    }
}

/// Totals over every process on the page, filtered out or not.
fn show_summary(ui: &mut Ui, state: &AppState, p: &Palette, window: GraphWindow) {
    const GAP: f32 = 12.0;
    let snapshot = &state.processes.snapshot;
    let cpu: f32 = snapshot.processes.iter().map(|p| p.cpu).sum();
    let memory: u64 = snapshot.processes.iter().map(|p| p.memory).sum();
    let disk: DiskUse = snapshot.processes.iter().map(|p| p.disk).sum();
    let proc_gpu: f32 = snapshot.processes.iter().map(|p| p.gpu).sum();
    let proc_vram: u64 = snapshot.processes.iter().map(|p| p.vram).sum();
    let gpu_util = summary_utilization(&snapshot.gpus)
        .or_else(|| (proc_gpu > 0.0).then_some(proc_gpu));
    let vram_pair = summary_vram(&snapshot.gpus)
        .or_else(|| (proc_vram > 0).then_some((proc_vram, 0)));
    let cores = snapshot.cores;
    let share_color = |share: f32| match share {
        0.95.. => Tone::Danger.fill(p),
        0.9.. => Tone::Warning.fill(p),
        _ => p.meter(),
    };
    let cpu_share = cpu / (cores as f32 * 100.0);
    let memory_share = share(memory, snapshot.total_memory);
    let (history, win_tag) = match window {
        GraphWindow::FifteenMin if state.processes.history_15m.len() >= 2 => {
            (&state.processes.history_15m, "15m")
        }
        _ => (&state.processes.history, "2m"),
    };
    let has_graph = history.len() >= 2;

    let mut cpu_vals = Vec::new();
    let mut mem_vals = Vec::new();
    let mut read_vals = Vec::new();
    let mut write_vals = Vec::new();
    let mut gpu_vals = Vec::new();
    let mut vram_vals = Vec::new();
    let (mut peak_cpu, mut peak_mem, mut peak_r, mut peak_w) = (0.0f32, 0u64, 0u64, 0u64);
    let (mut peak_gpu, mut peak_vram) = (0.0f32, 0u64);
    if has_graph {
        cpu_vals.reserve(history.len());
        mem_vals.reserve(history.len());
        read_vals.reserve(history.len());
        write_vals.reserve(history.len());
        gpu_vals.reserve(history.len());
        vram_vals.reserve(history.len());
        for s in history {
            cpu_vals.push(s.cpu);
            mem_vals.push(s.memory as f32);
            read_vals.push(s.disk_read as f32);
            write_vals.push(s.disk_write as f32);
            let g = s.gpu.unwrap_or(0.0);
            let v = s.vram.unwrap_or(0);
            gpu_vals.push(g);
            vram_vals.push(v as f32);
            peak_cpu = peak_cpu.max(s.cpu);
            peak_mem = peak_mem.max(s.memory);
            peak_r = peak_r.max(s.disk_read);
            peak_w = peak_w.max(s.disk_write);
            peak_gpu = peak_gpu.max(g);
            peak_vram = peak_vram.max(v);
        }
    }
    let n = history.len();

    let (cpu_graph, cpu_tip) = if has_graph {
        let cpu_y_max = (peak_cpu * 1.15).max(100.0);
        (
            Some(TileGraph {
                primary: cpu_vals,
                primary_color: share_color(cpu_share),
                secondary: None,
                y_max: cpu_y_max,
            }),
            Some(format!(
                "CPU history ({win_tag}, {n} samples)\nCurrent: {}\nPeak: {}",
                format_cpu(cpu),
                format_cpu(peak_cpu),
            )),
        )
    } else {
        (None, None)
    };

    let (mem_graph, mem_tip) = if has_graph {
        let mem_y_max = (peak_mem as f32 * 1.15).max(64.0 * 1_048_576.0);
        (
            Some(TileGraph {
                primary: mem_vals,
                primary_color: share_color(memory_share),
                secondary: None,
                y_max: mem_y_max,
            }),
            Some(format!(
                "Memory history ({win_tag}, {n} samples)\nCurrent: {}\nPeak: {}",
                format_memory(memory),
                format_memory(peak_mem),
            )),
        )
    } else {
        (None, None)
    };

    let (disk_graph, disk_tip) = if has_graph {
        let disk_y_max = (peak_r.max(peak_w) as f32 * 1.15).max(64.0 * 1024.0);
        (
            Some(TileGraph {
                primary: read_vals,
                primary_color: Tone::Info.fill(p),
                secondary: Some((write_vals, Tone::Warning.fill(p))),
                y_max: disk_y_max,
            }),
            Some(format!(
                "Disk I/O history ({win_tag}, {n} samples)\nCurrent: {}\nPeak: {} read, {} written",
                disk_text(disk),
                format_rate(peak_r),
                format_rate(peak_w),
            )),
        )
    } else {
        (None, None)
    };

    let mut tiles = vec![
        Tile {
            label: "CPU",
            value: format_cpu(cpu),
            detail: format!("{:.1} of {cores} cores", cpu / 100.0),
            foot: Foot::Meter(cpu_share, share_color(cpu_share)),
            graph: cpu_graph,
            tooltip: cpu_tip,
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
            tooltip: mem_tip,
        },
        Tile {
            label: "Disk activity",
            value: format_rate(disk.total()),
            detail: String::new(),
            foot: Foot::Text(disk_split(disk)),
            graph: disk_graph,
            tooltip: disk_tip,
        },
    ];

    if let Some(util) = gpu_util {
        let gpu_share = (util / 100.0).clamp(0.0, 1.0);
        let util_gpus: Vec<&GpuInfo> = snapshot
            .gpus
            .iter()
            .filter(|g| g.utilization.is_some())
            .collect();
        let detail = match util_gpus.as_slice() {
            [only] => only.name.clone(),
            many if many.len() > 1 => format!("{} GPUs", many.len()),
            _ => "tracked processes".to_owned(),
        };
        let mut tip_lines = if has_graph {
            vec![
                format!("GPU history ({n} samples)"),
                format!("Current: {}\nPeak: {}", format_cpu(util), format_cpu(peak_gpu)),
            ]
        } else {
            vec![format!("GPU: {}", format_cpu(util))]
        };
        for gpu in &snapshot.gpus {
            tip_lines.push(format_gpu_device_line(gpu));
        }
        if proc_gpu >= 0.5 {
            tip_lines.push(format!("Tracked processes: {}", format_cpu(proc_gpu)));
        }
        let gpu_graph = has_graph.then(|| TileGraph {
            primary: gpu_vals,
            primary_color: share_color(gpu_share),
            secondary: None,
            y_max: (peak_gpu * 1.15).max(100.0),
        });
        tiles.push(Tile {
            label: "GPU",
            value: format_cpu(util),
            detail,
            foot: Foot::Meter(gpu_share, share_color(gpu_share)),
            graph: gpu_graph,
            tooltip: Some(tip_lines.join("\n")),
        });
    }

    if let Some((vram_used, vram_total)) = vram_pair {
        let vram_share = share(vram_used, vram_total);
        let detail = if vram_total > 0 {
            format!("of {}", format_memory(vram_total))
        } else {
            "tracked".to_owned()
        };
        let mut tip_lines = if has_graph {
            let cur = if vram_total > 0 {
                format!("{} of {}", format_memory(vram_used), format_memory(vram_total))
            } else {
                format_memory(vram_used)
            };
            vec![
                format!("VRAM history ({n} samples)"),
                format!("Current: {cur}\nPeak: {}", format_memory(peak_vram)),
            ]
        } else {
            vec![format!("VRAM: {} {detail}", format_memory(vram_used))]
        };
        for gpu in &snapshot.gpus {
            if gpu.vram_used.is_some() || gpu.vram_total.is_some() {
                tip_lines.push(format_gpu_device_line(gpu));
            }
        }
        if proc_vram > 0 {
            tip_lines.push(format!("Tracked processes: {}", format_memory(proc_vram)));
        }
        let vram_graph = has_graph.then(|| TileGraph {
            primary: vram_vals,
            primary_color: share_color(vram_share),
            secondary: None,
            y_max: (peak_vram as f32 * 1.15).max(64.0 * 1_048_576.0),
        });
        let foot = if vram_total > 0 {
            Foot::Meter(vram_share, share_color(vram_share))
        } else {
            Foot::Text(String::new())
        };
        tiles.push(Tile {
            label: "VRAM",
            value: format_memory(vram_used),
            detail,
            foot,
            graph: vram_graph,
            tooltip: Some(tip_lines.join("\n")),
        });
    }

    if let Some(space) = snapshot.space {
        let used = space.total.saturating_sub(space.free);
        let used_share = share(used, space.total);
        tiles.push(Tile {
            label: "Disk used",
            value: format_memory(used),
            detail: format!("{} free", format_memory(space.free)),
            foot: Foot::Meter(used_share, share_color(used_share)),
            graph: None,
            tooltip: None,
        });
    }
    let in_row = if ui.available_width() >= ui_row(640.0) {
        if tiles.len() <= 4 { tiles.len() } else { 3 }
    } else {
        2
    };
    let height = ui_row(if has_graph { 110.0 } else { 84.0 });
    for (i, tiles) in tiles.chunks(in_row).enumerate() {
        if i > 0 {
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let width = ((row.width() + GAP) / tiles.len() as f32 - GAP).floor();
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
    let detail_x = x + value.size().x + 8.0;
    let detail_max = rect.right() - 16.0 - detail_x;
    if !tile.detail.is_empty() && detail_max > 0.0 {
        let full = painter.layout_no_wrap(tile.detail.clone(), regular.clone(), muted);
        let detail = if full.size().x <= detail_max {
            Some(full)
        } else if detail_max >= 72.0 {
            Some(truncated_galley(painter, &tile.detail, regular.clone(), muted, detail_max))
        } else {
            None
        };
        if let Some(detail) = detail {
            let detail_top = value_top + first_baseline(&value) - first_baseline(&detail);
            painter.galley(Pos2::new(detail_x, detail_top), detail, muted);
        }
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
        }
    }
    if let Some(tip) = &tile.tooltip {
        let resp = ui.interact(rect, ui.scope_id().with(("tile_graph", tile.label)), Sense::hover());
        if resp.hovered() {
            text_tooltip(resp, p, tip, ui_mono(11.0));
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
    gpu: Option<f32>,
    vram: Option<f32>,
    disk: Option<f32>,
    pid: Option<f32>,
    name: f32,
    bars: bool,
}

impl Columns {
    fn new(row: Rect, show_gpu: bool) -> Self {
        let at_least = |width: f32| row.width() >= ui_row(width);
        let mut right = row.right() - ACTION_W;
        if !show_gpu {
            let bars = at_least(640.0);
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
            return Self {
                cpu,
                memory,
                gpu: None,
                vram: None,
                disk,
                pid,
                name: cpu - cpu_w,
                bars,
            };
        }

        let bars = at_least(780.0);
        let pid = at_least(720.0).then_some(right);
        if pid.is_some() {
            right -= ui_row(PID_W);
        }
        let less = if at_least(540.0) { 0.0 } else { TIGHTER_BY };
        let figure_w = ui_row(FIGURE_W - less);
        let disk = at_least(620.0).then_some(right);
        if disk.is_some() {
            right -= figure_w;
        }
        let vram = at_least(520.0).then_some(right);
        if vram.is_some() {
            right -= ui_row(VRAM_W);
        }
        let gpu = at_least(460.0).then_some(right);
        if gpu.is_some() {
            right -= ui_row(GPU_W);
        }
        let memory = at_least(340.0).then_some(right);
        let cpu = if memory.is_some() { right - figure_w } else { right };
        let cpu_w = if bars { BAR_W + 12.0 } else { 0.0 } + ui_row(NARROW_CPU_W - less);
        Self {
            cpu,
            memory,
            gpu,
            vram,
            disk,
            pid,
            name: cpu - cpu_w,
            bars,
        }
    }
}

struct ListeningPortItem {
    port: u16,
    pid: u32,
    process: String,
    agent_id: Option<String>,
    owner_label: String,
}

fn show_listening_ports_bar(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    view: &mut ProcessPage,
) -> Option<Action> {
    let mut seen: HashSet<u16> = HashSet::new();
    let mut items: Vec<ListeningPortItem> = Vec::new();
    for proc in &state.processes.snapshot.processes {
        for &port in &proc.listening_ports {
            if !seen.insert(port) {
                continue;
            }
            let agent_id = state.agent_of(&proc.owner).map(|id| state.listed_agent(id).to_owned());
            let owner_label = match agent_id.as_deref().and_then(|id| state.agents.get(id)) {
                Some(entry) => entry.snapshot.display_title().to_owned(),
                None => match &proc.owner {
                    Owner::Paseo => "Paseo".to_owned(),
                    Owner::Terminal { .. } => "Terminal".to_owned(),
                    Owner::Script { name, .. } => name.clone(),
                    Owner::Agent { id, .. } => id.clone(),
                },
            };
            items.push(ListeningPortItem {
                port,
                pid: proc.pid,
                process: proc.name.clone(),
                agent_id,
                owner_label,
            });
        }
    }
    if items.is_empty() {
        return None;
    }
    items.sort_by_key(|i| i.port);

    let mut action = None;
    list_card(ui, p, |ui| {
        let (rect, slot) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), ui_row(34.0)), Sense::hover());
        let cy = rect.center().y;
        let mut x = rect.left() + 16.0;
        let label_w = paint_cached_text(
            ui.painter(),
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            "Listening",
            ui_font(Weight::Medium, 11.5),
            p.foreground_muted,
        )
        .width();
        x += label_w + 12.0;

        let right_limit = rect.right() - 16.0;
        let chip_font = ui_mono(11.0);
        let mut shown = 0usize;
        for item in &items {
            let chip_label = format!(":{} · {}", item.port, item.process);
            let galley = truncated_galley(ui.painter(), &chip_label, chip_font.clone(), p.foreground, 150.0);
            let cw = (galley.size().x + 12.0).ceil();
            if x + cw > right_limit - 36.0 && shown > 0 {
                let rem = items.len() - shown;
                paint_cached_text(
                    ui.painter(),
                    Pos2::new(x, cy),
                    Align2::LEFT_CENTER,
                    format!("+{rem}"),
                    ui_mono(10.5),
                    p.foreground_extra_muted,
                );
                break;
            }
            let crect = Rect::from_min_size(Pos2::new(x, (cy - 10.0).round()), Vec2::new(cw, 20.0));
            let resp = ui
                .interact(crect, slot.id.with(("port", item.port)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let active_filter = view.filter.trim() == format!(":{}", item.port);
            let fill = if active_filter {
                Tone::Info.fill(p).gamma_multiply(0.24)
            } else if resp.hovered() {
                hover_fill(p)
            } else {
                neutral_fill(p)
            };
            ui.painter().rect(
                crect,
                CornerRadius::same(5),
                fill,
                Stroke::new(1.0, if active_filter { Tone::Info.fill(p) } else { p.border }),
                egui::StrokeKind::Inside,
            );
            let text_col = if active_filter { Tone::Info.color(p) } else { p.foreground };
            ui.painter()
                .galley(crect.center() - galley.size() * 0.5, galley, text_col);
            if resp.clicked() {
                if let Some(aid) = &item.agent_id {
                    action = Some(Action::Open(aid.clone()));
                } else {
                    let next = format!(":{}", item.port);
                    if view.filter.trim() == next {
                        view.filter.clear();
                    } else {
                        view.filter = next;
                    }
                    view.built_from = None;
                    view.ui_rev = view.ui_rev.wrapping_add(1);
                }
            } else if resp.secondary_clicked() {
                write_clipboard_text(ui.ctx(), &format!("http://localhost:{}", item.port));
            }
            let tip = format!(
                "http://localhost:{}\n{} (PID {}) · {}\nClick to open · Right-click to copy URL",
                item.port, item.process, item.pid, item.owner_label
            );
            text_tooltip(resp, p, &tip, ui_font(Weight::Regular, 11.5));
            x += cw + 6.0;
            shown += 1;
        }
    });
    ui.add_space(10.0);
    action
}

fn show_column_titles(ui: &mut Ui, p: &Palette, view: &mut ProcessPage, show_gpu: bool) {
    let size = Vec2::new(ui.available_width(), ui_row(32.0));
    let (row, slot) = ui.allocate_exact_size(size, Sense::hover());
    let cy = row.center().y;
    let columns = Columns::new(row, show_gpu);
    let font = ui_font(Weight::Medium, 12.0);
    let titles = [
        (SortColumn::Name, "Name", Some(row.left() + 16.0)),
        (SortColumn::Cpu, "CPU", Some(columns.cpu)),
        (SortColumn::Memory, "Memory", columns.memory),
        (SortColumn::Gpu, "GPU", columns.gpu),
        (SortColumn::Vram, "VRAM", columns.vram),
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
    show_gpu: bool,
    can_end: bool,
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
    let bottom = if last { 7 } else { 0 };
    let radius = CornerRadius { nw: 0, ne: 0, sw: bottom, se: bottom };
    paint_hover(ui, p, resp.id, rect, radius, hovered);
    flow::opens(&resp);
    let columns = Columns::new(rect, list.show_gpu);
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
    let mut right = columns.name;
    if !row.listening_ports.is_empty() && right - left >= 150.0 {
        let port_text = match row.listening_ports.as_slice() {
            [a] => format!(":{a}"),
            [a, b] => format!(":{a} :{b}"),
            [a, rest @ ..] => format!(":{a} +{}", rest.len()),
            [] => String::new(),
        };
        let font = ui_mono(10.5);
        let tone = Tone::Info;
        let galley = truncated_galley(ui.painter(), &port_text, font, tone.color(p), 96.0);
        let pw = (galley.size().x + 10.0).ceil();
        if right - pw - 8.0 > left + 80.0 {
            let prect = Rect::from_min_size(
                Pos2::new(right - pw, (cy - 8.0).round()),
                Vec2::new(pw, 16.0),
            );
            ui.painter()
                .rect_filled(prect, CornerRadius::same(4), tone.fill(p).gamma_multiply(0.14));
            ui.painter()
                .galley(prect.center() - galley.size() * 0.5, galley, tone.color(p));
            right -= pw + 8.0;
        }
    }
    let icon_at = Pos2::new(left + 8.0, cy);
    let name_at = left + 24.0;
    let mut pid = None;
    let mut full_command = None;
    let name = match &row.kind {
        RowKind::Process { info, is_root } => {
            pid = Some(info.pid);
            if hovered && list.can_end && info.owner != Owner::Paseo {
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
    let disk_left = columns.vram.or(columns.gpu).or(columns.memory);
    let disk = disk_left.zip(columns.disk).filter(|_| row.disk.total() >= 512);
    let disk = disk.map(|(left, disk)| Rect::from_x_y_ranges(left + 12.0..=disk, rect.y_range()));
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
    if columns.bars {
        let left = columns.cpu - ui_row(NARROW_CPU_W) - BAR_W + 8.0;
        let owner_hist = list
            .state
            .processes
            .owner_cpu_history
            .get(&row.key)
            .filter(|h| h.len() >= 2);
        let spark_peak = owner_hist.map_or(0.0f32, |h| h.iter().copied().fold(0.0f32, f32::max));
        if let Some(hist) = owner_hist.filter(|_| spark_peak >= 0.5) {
            let spark_rect = Rect::from_min_size(
                Pos2::new(left, (cy - 6.0).round()),
                Vec2::new(BAR_W, 12.0),
            );
            let vals: Vec<f32> = hist.iter().copied().collect();
            let color = tone.map_or(p.meter(), |t| t.fill(p));
            let y_max = (spark_peak * 1.15).max(50.0);
            paint_area_graph(
                ui.painter(),
                p,
                spark_rect,
                ROW_SPARKLINE_LEN,
                y_max,
                &[GraphSeries {
                    values: &vals,
                    color,
                    fill_alpha: 0.20,
                }],
            );
        } else if !idle {
            let bar = Rect::from_min_size(
                Pos2::new(left, (cy - 2.0).round()),
                Vec2::new(BAR_W, 4.0),
            );
            let share = row.cpu / list.full_bar;
            let color = tone.map_or(p.meter(), |tone| tone.fill(p));
            paint_meter(ui, p, bar, share, color);
        }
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
    if let Some(x) = columns.gpu {
        if row.gpu < 0.5 {
            paint(x, "\u{2014}".to_owned(), p.foreground_extra_muted);
        } else {
            let gpu_color = match row.gpu {
                95.0.. => Tone::Danger.color(p),
                80.0.. => Tone::Warning.color(p),
                _ => p.foreground,
            };
            paint(x, format_cpu(row.gpu), gpu_color);
        }
    }
    if let Some(x) = columns.vram {
        if row.vram == 0 {
            paint(x, "\u{2014}".to_owned(), p.foreground_extra_muted);
        } else {
            let vram_color = if row.vram >= 1 << 30 {
                p.foreground
            } else {
                p.foreground_muted
            };
            paint(x, format_memory(row.vram), vram_color);
        }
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
            gpu: 0.0,
            vram: 0,
            live_cwd: None,
            listening_ports: Vec::new(),
            open_scratch_paths: Vec::new(),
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
            tooltip: None,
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

    #[test]
    fn gpu_and_vram_roll_up_and_sort() {
        let mut state = state();
        state.processes.snapshot.processes[0].gpu = 5.0;
        state.processes.snapshot.processes[0].vram = 128 << 20;
        state.processes.snapshot.processes[2].gpu = 40.0;
        state.processes.snapshot.processes[2].vram = 2 << 30;
        state.processes.snapshot.processes[3].gpu = 12.0;
        state.processes.snapshot.processes[3].vram = 512 << 20;

        let mut by_gpu = ProcessPage {
            column: SortColumn::Gpu,
            ..Default::default()
        };
        by_gpu.rebuild(&state);
        assert_eq!(by_gpu.rows[0].gpu, 45.0);
        assert_eq!(by_gpu.rows[0].vram, (2 << 30) + (128 << 20));
        assert_eq!(by_gpu.rows[2].gpu, 12.0);

        let mut by_vram = ProcessPage {
            column: SortColumn::Vram,
            ..Default::default()
        };
        by_vram.rebuild(&state);
        assert_eq!(by_vram.rows[0].vram, (2 << 30) + (128 << 20));
        assert_eq!(by_vram.rows[2].vram, 512 << 20);

        // Open process shows its own GPU and VRAM, not its children's.
        by_vram.filter = "cargo".into();
        by_vram.rebuild(&state);
        let claude = by_vram.rows.iter().find(|r| r.key == "10:1").unwrap();
        let cargo = by_vram.rows.iter().find(|r| r.key == "12:1").unwrap();
        assert_eq!((claude.gpu, claude.vram), (5.0, 128 << 20));
        assert_eq!((cargo.gpu, cargo.vram), (40.0, 2 << 30));
    }

    #[test]
    fn gpu_columns_only_appear_when_gpu_telemetry_is_present() {
        let row = Rect::from_min_size(Pos2::ZERO, Vec2::new(860.0, 30.0));
        let without = Columns::new(row, false);
        assert!(without.gpu.is_none() && without.vram.is_none());
        let with = Columns::new(row, true);
        assert!(with.gpu.is_some() && with.vram.is_some() && with.disk.is_some() && with.pid.is_some());
        assert!(with.name > 250.0);
    }
}
