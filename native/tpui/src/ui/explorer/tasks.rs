use super::{MARGIN, sub_bar, sub_bar_height, tab_scroll, view_id};
use crate::clipboard::write_clipboard_text;
use crate::diff_cache::{TasksFilter, with_explorer_state};
use crate::icons::Icon;
use crate::pane::Pane;
use crate::protocol::{AgentProgress, AgentStatus, TodoItem, ToolCallDetail};
use crate::state::{ActiveView, AppState, plural};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    ButtonKind, IconButton, TextButton, empty_state, hairline, muted, paint_cached_text,
    paint_hover, paint_icon, paint_meter, paint_status_indicator, paint_truncated_text,
    row_galley_top, segmented_control, tooltip,
};
use egui::{
    Align, Align2, Color32, CornerRadius, Key, Layout, Pos2, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, text::LayoutJob,
};
use fastframe_fonts::Weight;
use serde_json::Value;
use std::collections::HashMap;

/// Normalized status of a task item in the Explorer Tasks tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskStatus {
    InProgress,
    Pending,
    Completed,
    Failed,
    Skipped,
}

impl TaskStatus {
    pub(crate) fn from_todo(item: &TodoItem) -> Self {
        if let Some(raw) = item.status.as_deref() {
            match raw.trim().to_ascii_lowercase().as_str() {
                "completed" | "done" => return Self::Completed,
                "in_progress" | "in-progress" | "inprogress" | "running" | "active" | "working" => {
                    return Self::InProgress;
                }
                "failed" | "error" => return Self::Failed,
                "skipped" | "cancelled" | "canceled" | "dismissed" => return Self::Skipped,
                "pending" | "open" | "todo" | "queued" | "draft" => {
                    return if item.completed {
                        Self::Completed
                    } else {
                        Self::Pending
                    };
                }
                _ => {}
            }
        }
        if item.completed {
            Self::Completed
        } else {
            Self::Pending
        }
    }

    pub(crate) const fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::InProgress)
    }

    pub(crate) const fn matches_filter(self, filter: TasksFilter) -> bool {
        match filter {
            TasksFilter::All => true,
            TasksFilter::Open => matches!(self, Self::Pending | Self::InProgress | Self::Failed),
            TasksFilter::Done => matches!(self, Self::Completed | Self::Skipped),
        }
    }

    pub(crate) const fn icon(self) -> Icon {
        match self {
            Self::InProgress => Icon::CircleDot,
            Self::Pending => Icon::Circle,
            Self::Completed => Icon::CircleCheck,
            Self::Failed => Icon::CircleX,
            Self::Skipped => Icon::CirclePause,
        }
    }

    pub(crate) const fn tint(self, p: &Palette) -> Color32 {
        match self {
            Self::InProgress => p.dot_running,
            Self::Pending => p.foreground_extra_muted,
            Self::Completed => p.status_success,
            Self::Failed => p.dot_danger,
            Self::Skipped => p.foreground_extra_muted,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::InProgress => "In progress",
            Self::Pending => "Pending",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
        }
    }
}

/// Counts of tasks by normalized status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TaskCounts {
    pub total: usize,
    pub in_progress: usize,
    pub pending: usize,
    pub completed: usize,
    pub failed: usize,
    pub skipped: usize,
}

impl TaskCounts {
    pub(crate) fn from_items(items: &[TodoItem]) -> Self {
        let mut counts = Self::default();
        for item in items {
            counts.record(TaskStatus::from_todo(item));
        }
        counts
    }

    pub(crate) fn record(&mut self, status: TaskStatus) {
        self.total += 1;
        match status {
            TaskStatus::InProgress => self.in_progress += 1,
            TaskStatus::Pending => self.pending += 1,
            TaskStatus::Completed => self.completed += 1,
            TaskStatus::Failed => self.failed += 1,
            TaskStatus::Skipped => self.skipped += 1,
        }
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.total += other.total;
        self.in_progress += other.in_progress;
        self.pending += other.pending;
        self.completed += other.completed;
        self.failed += other.failed;
        self.skipped += other.skipped;
    }

    pub(crate) const fn open(self) -> usize {
        self.in_progress + self.pending
    }

    pub(crate) const fn done(self) -> usize {
        self.completed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskToolKind {
    TodoWrite,
    UpdateSteps,
    UpdatePlan,
    TaskCreate,
    TaskUpdate,
    TaskList,
}

fn classify_task_tool(name: &str) -> Option<TaskToolKind> {
    let trimmed = name.trim();
    if trimmed.len() < 8 {
        return None;
    }
    let first = trimmed.as_bytes()[0];
    if !matches!(first, b't' | b'T' | b'u' | b'U') {
        return None;
    }
    let mut normalized = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_lowercase());
        }
    }
    match normalized.as_str() {
        "todowrite" => Some(TaskToolKind::TodoWrite),
        "updatesteps" => Some(TaskToolKind::UpdateSteps),
        "updateplan" => Some(TaskToolKind::UpdatePlan),
        "taskcreate" => Some(TaskToolKind::TaskCreate),
        "taskupdate" => Some(TaskToolKind::TaskUpdate),
        "tasklist" => Some(TaskToolKind::TaskList),
        _ => None,
    }
}

/// Returns whether a timeline tool call name represents a task/checklist mutation.
pub(crate) fn is_task_tool_name(name: &str) -> bool {
    classify_task_tool(name).is_some()
}

/// Incrementally extracted task state from timeline tool calls (`TodoWrite`, `update_steps`,
/// `update_plan`, `TaskCreate`, `TaskUpdate`, `TaskList`).
#[derive(Clone, Debug, Default)]
pub(crate) struct ExtractedTaskState {
    latest_row: Option<usize>,
    items: Vec<TodoItem>,
    ids: Vec<Option<String>>,
    /// Maps `call_id` of a `TaskCreate` call to its task id so streaming result updates stay idempotent.
    created_by_call: HashMap<String, String>,
    next_auto_id: usize,
}

impl ExtractedTaskState {
    pub(crate) fn clear(&mut self) {
        self.latest_row = None;
        self.items.clear();
        self.ids.clear();
        self.created_by_call.clear();
        self.next_auto_id = 0;
    }

    pub(crate) fn latest(&self) -> Option<(usize, &[TodoItem])> {
        let row = self.latest_row?;
        (!self.items.is_empty()).then_some((row, self.items.as_slice()))
    }

    /// Updates extracted task state from a tool call at `row_idx`.
    /// Returns true if the extracted checklist changed.
    pub(crate) fn observe_tool_call(
        &mut self,
        row_idx: usize,
        call_id: &str,
        name: &str,
        detail: Option<&ToolCallDetail>,
    ) -> bool {
        let Some(kind) = classify_task_tool(name) else {
            return false;
        };
        let Some(detail) = detail else {
            return false;
        };
        let input_text = detail.input.as_ref().map(|i| i.text.as_str()).unwrap_or("");
        let output_text = detail.output.as_deref().unwrap_or("");
        match kind {
            TaskToolKind::TodoWrite => {
                let Some(parsed) = parse_snapshot_array(input_text, "todos", SnapshotSchema::Todo) else {
                    return false;
                };
                self.replace_snapshot(row_idx, parsed);
                true
            }
            TaskToolKind::UpdateSteps => {
                let Some(parsed) = parse_snapshot_array(input_text, "steps", SnapshotSchema::Steps) else {
                    return false;
                };
                self.replace_snapshot(row_idx, parsed);
                true
            }
            TaskToolKind::UpdatePlan => {
                let Some(parsed) = parse_snapshot_array(input_text, "plan", SnapshotSchema::Plan) else {
                    return false;
                };
                self.replace_snapshot(row_idx, parsed);
                true
            }
            TaskToolKind::TaskList => {
                let Some(parsed) = parse_snapshot_array(output_text, "tasks", SnapshotSchema::Todo)
                    .or_else(|| parse_snapshot_array(input_text, "tasks", SnapshotSchema::Todo))
                else {
                    return false;
                };
                self.replace_snapshot(row_idx, parsed);
                true
            }
            TaskToolKind::TaskCreate => self.apply_task_create(row_idx, call_id, input_text, output_text),
            TaskToolKind::TaskUpdate => self.apply_task_update(row_idx, input_text, output_text),
        }
    }

    fn replace_snapshot(&mut self, row_idx: usize, entries: Vec<(Option<String>, TodoItem)>) {
        self.items.clear();
        self.ids.clear();
        self.created_by_call.clear();
        for (id, item) in entries {
            self.ids.push(id);
            self.items.push(item);
        }
        self.latest_row = Some(row_idx);
    }

    fn apply_task_create(
        &mut self,
        row_idx: usize,
        call_id: &str,
        input_text: &str,
        output_text: &str,
    ) -> bool {
        let in_fields = extract_fields(input_text);
        let out_fields = extract_fields(output_text);
        let text = first_field(&out_fields, &["subject", "title", "text", "content"])
            .or_else(|| first_field(&in_fields, &["subject", "title", "text", "content"]));
        let Some(text) = text else {
            return false;
        };
        let status = first_field(&out_fields, &["status"])
            .or_else(|| first_field(&in_fields, &["status"]))
            .unwrap_or_else(|| "pending".to_owned());
        let completed = matches!(status.to_ascii_lowercase().as_str(), "completed" | "done");
        let explicit_id = first_field(&out_fields, &["id", "taskId", "task_id"])
            .or_else(|| first_field(&in_fields, &["id", "taskId", "task_id"]));
        let existing_id = (!call_id.is_empty())
            .then(|| self.created_by_call.get(call_id).cloned())
            .flatten();

        let id = if let Some(explicit) = explicit_id {
            if let Some(prev) = existing_id
                && let Some(pos) = self.find_id_index(&prev)
            {
                self.ids[pos] = Some(explicit.clone());
                self.items[pos] = TodoItem {
                    text,
                    completed,
                    status: Some(status),
                };
                if !call_id.is_empty() {
                    self.created_by_call.insert(call_id.to_owned(), explicit);
                }
                self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
                return true;
            }
            explicit
        } else if let Some(prev) = existing_id {
            if let Some(pos) = self.find_id_index(&prev) {
                self.items[pos] = TodoItem {
                    text,
                    completed,
                    status: Some(status),
                };
                self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
                return true;
            }
            prev
        } else {
            self.next_auto_id += 1;
            self.next_auto_id.to_string()
        };

        if let Some(pos) = self.find_id_index(&id) {
            self.items[pos] = TodoItem {
                text,
                completed,
                status: Some(status),
            };
        } else {
            self.ids.push(Some(id.clone()));
            self.items.push(TodoItem {
                text,
                completed,
                status: Some(status),
            });
        }
        if !call_id.is_empty() {
            self.created_by_call.insert(call_id.to_owned(), id);
        }
        self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
        true
    }

    fn apply_task_update(&mut self, row_idx: usize, input_text: &str, output_text: &str) -> bool {
        let in_fields = extract_fields(input_text);
        let out_fields = extract_fields(output_text);
        let target_id = first_field(&in_fields, &["taskId", "task_id", "id"])
            .or_else(|| first_field(&out_fields, &["taskId", "task_id", "id"]));
        let Some(target_id) = target_id else {
            return false;
        };
        let status = first_field(&in_fields, &["status"])
            .or_else(|| first_field(&out_fields, &["status"]));
        let text = first_field(&in_fields, &["subject", "title", "text", "content"])
            .or_else(|| first_field(&out_fields, &["subject", "title", "text", "content"]));
        let pos = self.find_id_index(&target_id).or_else(|| {
            let num = target_id.parse::<usize>().ok()?;
            num.checked_sub(1).filter(|&idx| idx < self.items.len())
        });
        let Some(pos) = pos else {
            // If an update arrives before create was observed in a truncated timeline tail,
            // record it when it carries a title and is not deleted.
            if let Some(text) = text
                && status.as_deref() != Some("deleted")
            {
                let st = status.unwrap_or_else(|| "pending".to_owned());
                let completed = matches!(st.to_ascii_lowercase().as_str(), "completed" | "done");
                self.ids.push(Some(target_id));
                self.items.push(TodoItem {
                    text,
                    completed,
                    status: Some(st),
                });
                self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
                return true;
            }
            return false;
        };
        if status.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("deleted")) {
            self.ids.remove(pos);
            self.items.remove(pos);
            self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
            return true;
        }
        if let Some(text) = text {
            self.items[pos].text = text;
        }
        if let Some(status) = status {
            self.items[pos].completed =
                matches!(status.to_ascii_lowercase().as_str(), "completed" | "done");
            self.items[pos].status = Some(status);
        }
        self.latest_row = Some(self.latest_row.map_or(row_idx, |prev| prev.max(row_idx)));
        true
    }

    fn find_id_index(&self, target: &str) -> Option<usize> {
        self.ids.iter().position(|id| id.as_deref() == Some(target))
    }
}

#[derive(Clone, Copy)]
enum SnapshotSchema {
    Todo,
    Steps,
    Plan,
}

fn parse_snapshot_array(
    text: &str,
    key: &str,
    schema: SnapshotSchema,
) -> Option<Vec<(Option<String>, TodoItem)>> {
    let array = extract_json_array_for_key(text, key)?;
    let mut out = Vec::with_capacity(array.len());
    for entry in array {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let status_raw = obj
            .get("status")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if status_raw
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("deleted"))
        {
            continue;
        }
        let completed_flag = obj.get("completed").and_then(Value::as_bool).unwrap_or(false);
        let status_done = status_raw
            .as_deref()
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "completed" | "done"));
        let status_active = status_raw
            .as_deref()
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "in_progress" | "in-progress" | "running"));

        let active_form = obj
            .get("activeForm")
            .or_else(|| obj.get("active_form"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let base_text = match schema {
            SnapshotSchema::Todo => obj
                .get("content")
                .or_else(|| obj.get("subject"))
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("title")),
            SnapshotSchema::Steps => obj
                .get("title")
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("step"))
                .or_else(|| obj.get("content")),
            SnapshotSchema::Plan => obj
                .get("step")
                .or_else(|| obj.get("title"))
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("content")),
        }
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

        let text = if status_active {
            active_form.or(base_text)
        } else {
            base_text.or(active_form)
        };
        let Some(text) = text else {
            continue;
        };
        let id = obj
            .get("id")
            .or_else(|| obj.get("taskId"))
            .or_else(|| obj.get("task_id"))
            .and_then(json_scalar_string);
        out.push((
            id,
            TodoItem {
                text: text.to_owned(),
                completed: completed_flag || status_done,
                status: status_raw,
            },
        ));
    }
    Some(out)
}

fn json_scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn extract_json_array_for_key(text: &str, key: &str) -> Option<Vec<Value>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(arr) = value.get(key).and_then(Value::as_array) {
            return Some(arr.clone());
        }
        if let Some(arr) = value.as_array() {
            return Some(arr.clone());
        }
    }
    let prefix = format!("{key}:");
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix(&prefix) {
            let start_in_rest = rest.find('[')?;
            let array_start = offset + prefix.len() + start_in_rest;
            let slice = extract_balanced_json_array(&text[array_start..])?;
            return serde_json::from_str::<Vec<Value>>(slice).ok();
        }
        offset += line.len();
    }
    None
}

fn extract_balanced_json_array(input: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in input.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&input[..=idx]);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_fields(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return map;
    }
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) {
        collect_json_object_fields(&obj, &mut map);
        return map;
    }
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.is_empty() || val.is_empty() {
                continue;
            }
            if val.starts_with('{')
                && let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(val)
            {
                collect_json_object_fields(&obj, &mut map);
                continue;
            }
            map.insert(key.to_owned(), val.to_owned());
        }
    }
    map
}

fn collect_json_object_fields(
    obj: &serde_json::Map<String, Value>,
    out: &mut HashMap<String, String>,
) {
    for (k, v) in obj {
        if let Some(s) = json_scalar_string(v) {
            out.insert(k.clone(), s);
        } else if let Value::Object(inner) = v {
            for (ik, iv) in inner {
                if let Some(s) = json_scalar_string(iv) {
                    out.entry(ik.clone()).or_insert(s);
                }
            }
        }
    }
}

fn first_field(fields: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| fields.get(*k))
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// One agent's task checklist and progress summary for the Explorer Tasks tab.
#[derive(Clone, Debug)]
pub(crate) struct AgentTasksGroup {
    pub agent_id: String,
    pub provider_subagent: Option<(String, String)>,
    pub title: String,
    pub status: AgentStatus,
    pub items: Vec<TodoItem>,
    pub counts: TaskCounts,
    pub progress: Option<AgentProgress>,
    pub background_tasks: usize,
}

/// Snapshot of current agent tasks and sibling workspace agents' tasks.
#[derive(Clone, Debug, Default)]
pub(crate) struct WorkspaceTasksSnapshot {
    pub primary: Option<AgentTasksGroup>,
    pub workspace_groups: Vec<AgentTasksGroup>,
    pub totals: TaskCounts,
}

impl WorkspaceTasksSnapshot {
    pub(crate) fn is_empty(&self) -> bool {
        let primary_empty = self.primary.as_ref().is_none_or(|p| {
            p.items.is_empty() && p.progress.is_none() && p.background_tasks == 0
        });
        primary_empty && self.workspace_groups.is_empty()
    }
}

/// Aggregates the active agent's tasks and any other workspace agents with tasks or progress.
pub(crate) fn collect_workspace_tasks(state: &AppState) -> WorkspaceTasksSnapshot {
    let mut snapshot = WorkspaceTasksSnapshot::default();
    let mut excluded_agent_id: Option<&str> = None;

    if let Some((parent_id, sub_id)) = state.viewing_provider_subagent.as_ref() {
        let items = state
            .provider_subagent_timelines
            .get(&(parent_id.clone(), sub_id.clone()))
            .map_or(&[][..], crate::state::AgentTimeline::task_items);
        let counts = TaskCounts::from_items(items);
        let desc = state
            .provider_subagents_of(parent_id)
            .iter()
            .find(|d| d.id == *sub_id);
        let title = desc
            .map(|d| d.display_title().to_owned())
            .unwrap_or_else(|| sub_id.clone());
        let status = match desc.map(|d| d.state_label()) {
            Some("working" | "running") => AgentStatus::Running,
            Some("failed") => AgentStatus::Failed,
            _ => AgentStatus::Idle,
        };
        snapshot.totals.add(counts);
        snapshot.primary = Some(AgentTasksGroup {
            agent_id: parent_id.clone(),
            provider_subagent: Some((parent_id.clone(), sub_id.clone())),
            title,
            status,
            items: items.to_vec(),
            counts,
            progress: None,
            background_tasks: 0,
        });
    } else if let Some(agent_id) = state.selected_agent_id.as_deref()
        && let Some(entry) = state.agents.get(agent_id)
    {
        excluded_agent_id = Some(agent_id);
        let items = state
            .timelines
            .get(agent_id)
            .map_or(&[][..], crate::state::AgentTimeline::task_items);
        let counts = TaskCounts::from_items(items);
        let progress = entry.snapshot.progress();
        let background_tasks = entry.snapshot.background_tasks();
        snapshot.totals.add(counts);
        snapshot.primary = Some(AgentTasksGroup {
            agent_id: agent_id.to_owned(),
            provider_subagent: None,
            title: entry.snapshot.display_title().to_owned(),
            status: state.agent_status(agent_id),
            items: items.to_vec(),
            counts,
            progress,
            background_tasks,
        });
    }

    let workspace_id = state.explorer_workspace_id();
    if let Some(ws_id) = workspace_id {
        for (id, entry) in &state.agents {
            if excluded_agent_id == Some(id.as_str()) {
                continue;
            }
            if entry.snapshot.archived_at.is_some()
                || entry.snapshot.workspace_id.as_deref() != Some(ws_id)
            {
                continue;
            }
            let items = state
                .timelines
                .get(id)
                .map_or(&[][..], crate::state::AgentTimeline::task_items);
            let progress = entry.snapshot.progress();
            let background_tasks = entry.snapshot.background_tasks();
            if items.is_empty() && progress.is_none() && background_tasks == 0 {
                continue;
            }
            let counts = TaskCounts::from_items(items);
            snapshot.totals.add(counts);
            snapshot.workspace_groups.push(AgentTasksGroup {
                agent_id: id.clone(),
                provider_subagent: None,
                title: entry.snapshot.display_title().to_owned(),
                status: state.agent_status(id),
                items: items.to_vec(),
                counts,
                progress,
                background_tasks,
            });
        }
    }

    // Include loaded provider subagents of the selected agent when not currently inspecting one.
    if state.viewing_provider_subagent.is_none()
        && let Some(parent_id) = state.selected_agent_id.as_deref()
    {
        for desc in state.provider_subagents_of(parent_id) {
            let key = (parent_id.to_owned(), desc.id.clone());
            let items = state
                .provider_subagent_timelines
                .get(&key)
                .map_or(&[][..], crate::state::AgentTimeline::task_items);
            if items.is_empty() {
                continue;
            }
            let counts = TaskCounts::from_items(items);
            let status = match desc.state_label() {
                "working" | "running" => AgentStatus::Running,
                "failed" => AgentStatus::Failed,
                _ => AgentStatus::Idle,
            };
            snapshot.totals.add(counts);
            snapshot.workspace_groups.push(AgentTasksGroup {
                agent_id: parent_id.to_owned(),
                provider_subagent: Some(key),
                title: desc.display_title().to_owned(),
                status,
                items: items.to_vec(),
                counts,
                progress: None,
                background_tasks: 0,
            });
        }
    }

    snapshot.workspace_groups.sort_by(|a, b| {
        (b.counts.in_progress > 0)
            .cmp(&(a.counts.in_progress > 0))
            .then_with(|| (b.status == AgentStatus::Running).cmp(&(a.status == AgentStatus::Running)))
            .then_with(|| b.counts.open().cmp(&a.counts.open()))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.agent_id.cmp(&b.agent_id))
    });

    snapshot
}

/// Computes `(open, done, total)` across all task checklists shown in the Explorer Tasks tab.
/// O(agents in selected workspace), zero heap allocation.
pub(crate) fn explorer_task_totals(state: &AppState) -> (usize, usize, usize) {
    let mut totals = TaskCounts::default();
    let mut excluded_agent_id: Option<&str> = None;

    if let Some(key) = state.viewing_provider_subagent.as_ref() {
        if let Some(tl) = state.provider_subagent_timelines.get(key) {
            totals.add(TaskCounts::from_items(tl.task_items()));
        }
    } else if let Some(agent_id) = state.selected_agent_id.as_deref()
        && state.agents.contains_key(agent_id)
    {
        excluded_agent_id = Some(agent_id);
        if let Some(tl) = state.timelines.get(agent_id) {
            totals.add(TaskCounts::from_items(tl.task_items()));
        }
        for desc in state.provider_subagents_of(agent_id) {
            let key = (agent_id.to_owned(), desc.id.clone());
            if let Some(tl) = state.provider_subagent_timelines.get(&key) {
                totals.add(TaskCounts::from_items(tl.task_items()));
            }
        }
    }

    if let Some(ws_id) = state.explorer_workspace_id() {
        for (id, entry) in &state.agents {
            if excluded_agent_id == Some(id.as_str())
                || entry.snapshot.archived_at.is_some()
                || entry.snapshot.workspace_id.as_deref() != Some(ws_id)
            {
                continue;
            }
            if let Some(tl) = state.timelines.get(id) {
                totals.add(TaskCounts::from_items(tl.task_items()));
            }
        }
    }

    (totals.open(), totals.done(), totals.total)
}

enum TasksAction {
    SelectAgent(String),
    OpenProviderSubagent(String, String),
    OpenTasksBoard,
    ToggleInspect(String),
    CopyText(String),
    ClearFilter,
}

enum FlatTaskRow<'a> {
    SectionHeader {
        title: &'static str,
        count: usize,
    },
    AgentHeader {
        group: &'a AgentTasksGroup,
    },
    ProgressNote {
        text: String,
    },
    Task {
        key: String,
        text: &'a str,
        status: TaskStatus,
        expanded: bool,
    },
}

pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let can_open_board =
        state.use_builtin_better_paseo() && state.config.better_paseo.use_kanban_board();

    if state.selected_agent_id.is_none() && state.explorer_workspace_id().is_none() {
        let board_btn = can_open_board
            .then(|| TextButton::new(ButtonKind::Secondary, "Open Tasks board"));
        if empty_state(
            ui,
            p,
            Icon::ListChecks,
            "Tasks",
            "Select an agent or workspace to view live tasks and progress.",
            board_btn,
        ) {
            state.open_view(ActiveView::BetterPaseoTasks);
        }
        return;
    }

    let (mut filter, mut inspected) = with_explorer_state(view_id(), |view| {
        (view.tasks_filter, view.tasks_inspected.clone())
    });

    if inspected.is_some()
        && ui.memory(|m| m.focused().is_none())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        inspected = None;
        with_explorer_state(view_id(), |view| view.tasks_inspected = None);
        state.changes.pane(Pane::Explorer);
        ui.ctx().request_repaint();
    }

    let snapshot = collect_workspace_tasks(state);
    let mut action: Option<TasksAction> = None;

    sub_bar(ui, p, sub_bar_height(), |ui| {
        if let Some(next) = segmented_control(
            ui,
            p,
            &[
                (TasksFilter::All, "All"),
                (TasksFilter::Open, "Open"),
                (TasksFilter::Done, "Done"),
            ],
            filter,
        ) {
            filter = next;
            with_explorer_state(view_id(), |view| {
                view.tasks_filter = next;
                view.tasks_inspected = None;
            });
            inspected = None;
            state.changes.pane(Pane::Explorer);
            ui.ctx().request_repaint();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if can_open_board
                && IconButton::new(Icon::SquareKanban, "Open Tasks board")
                    .show(ui, p)
                    .clicked()
            {
                action = Some(TasksAction::OpenTasksBoard);
            }
            if snapshot.totals.total > 0 {
                let summary = format!("{}/{} done", snapshot.totals.done(), snapshot.totals.total);
                ui.label(muted(p, summary));
            }
        });
    });

    if snapshot.is_empty() {
        let board_btn = can_open_board
            .then(|| TextButton::new(ButtonKind::Secondary, "Open Tasks board"));
        if empty_state(
            ui,
            p,
            Icon::ListChecks,
            "No tasks yet",
            "Tasks and plan steps reported by agents in this workspace appear here.",
            board_btn,
        ) {
            action = Some(TasksAction::OpenTasksBoard);
        }
        apply_action(state, action, ui.ctx());
        return;
    }

    if let Some(primary) = snapshot.primary.as_ref()
        && (!primary.items.is_empty() || primary.progress.is_some() || primary.background_tasks > 0)
    {
        show_primary_summary(ui, p, primary);
        hairline(ui, p);
    }

    let mut rows: Vec<FlatTaskRow<'_>> = Vec::new();
    let mut visible_task_count = 0usize;

    if let Some(primary) = snapshot.primary.as_ref() {
        let primary_filtered: Vec<(usize, &TodoItem, TaskStatus)> = primary
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let status = TaskStatus::from_todo(item);
                status.matches_filter(filter).then_some((i, item, status))
            })
            .collect();
        if !primary_filtered.is_empty() {
            if !snapshot.workspace_groups.is_empty() {
                rows.push(FlatTaskRow::SectionHeader {
                    title: "Current agent",
                    count: primary_filtered.len(),
                });
            }
            for (idx, item, status) in primary_filtered {
                let key = format!("primary:{}:{idx}", primary.agent_id);
                let expanded = inspected.as_deref() == Some(key.as_str());
                rows.push(FlatTaskRow::Task {
                    key,
                    text: &item.text,
                    status,
                    expanded,
                });
                visible_task_count += 1;
            }
        }
    }

    if !snapshot.workspace_groups.is_empty() {
        let mut ws_rows: Vec<FlatTaskRow<'_>> = Vec::new();
        let mut ws_task_count = 0usize;
        for group in &snapshot.workspace_groups {
            let group_filtered: Vec<(usize, &TodoItem, TaskStatus)> = group
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let status = TaskStatus::from_todo(item);
                    status.matches_filter(filter).then_some((i, item, status))
                })
                .collect();
            let show_progress_only = group.items.is_empty()
                && filter != TasksFilter::Done
                && (group.progress.is_some() || group.background_tasks > 0);
            if group_filtered.is_empty() && !show_progress_only {
                continue;
            }
            ws_rows.push(FlatTaskRow::AgentHeader { group });
            if show_progress_only {
                if let Some(progress) = &group.progress {
                    let note = match progress.status.as_deref() {
                        Some(st) => format!("{}% · {st}", progress.percent),
                        None => format!("{}% complete", progress.percent),
                    };
                    ws_rows.push(FlatTaskRow::ProgressNote { text: note });
                } else if group.background_tasks > 0 {
                    ws_rows.push(FlatTaskRow::ProgressNote {
                        text: format!("{} running", plural(group.background_tasks, "background task")),
                    });
                }
            }
            for (idx, item, status) in group_filtered {
                let sub_tag = group
                    .provider_subagent
                    .as_ref()
                    .map(|(_, s)| s.as_str())
                    .unwrap_or("");
                let key = format!("ws:{}:{sub_tag}:{idx}", group.agent_id);
                let expanded = inspected.as_deref() == Some(key.as_str());
                ws_rows.push(FlatTaskRow::Task {
                    key,
                    text: &item.text,
                    status,
                    expanded,
                });
                ws_task_count += 1;
                visible_task_count += 1;
            }
        }
        if !ws_rows.is_empty() {
            rows.push(FlatTaskRow::SectionHeader {
                title: "Workspace tasks",
                count: ws_task_count,
            });
            rows.extend(ws_rows);
        }
    }

    if rows.is_empty() {
        let (title, detail) = match filter {
            TasksFilter::Open => (
                "No open tasks",
                "All recorded tasks are completed or skipped.",
            ),
            TasksFilter::Done => (
                "No completed tasks",
                "Completed and skipped tasks will appear here.",
            ),
            TasksFilter::All => (
                "No checklist items yet",
                "Reported progress is shown above. Checklist steps will appear here.",
            ),
        };
        let reset = (filter != TasksFilter::All)
            .then(|| TextButton::new(ButtonKind::Secondary, "Show all"));
        if empty_state(ui, p, Icon::ListChecks, title, detail, reset) {
            action = Some(TasksAction::ClearFilter);
        }
        apply_action(state, action, ui.ctx());
        return;
    }

    let _ = visible_task_count;
    let scroll_key = match state.selected_agent_id.as_deref() {
        Some(id) => format!("explorer_tasks/{id}"),
        None => "explorer_tasks/workspace".to_owned(),
    };
    let width = (ui.available_width() - 2.0 * MARGIN).max(120.0);

    // Precompute exact cumulative vertical positions so viewport culling is O(log N) and layout
    // only touches visible rows (at most one expanded row measures wrapped detail text).
    let row_gap = 2.0;
    let top_pad = 6.0;
    let section_h = ui_row(24.0).ceil();
    let agent_h = ui_row(28.0).ceil();
    let progress_h = ui_row(24.0).ceil();
    let task_h = ui_row(30.0).ceil();

    let mut tops = Vec::with_capacity(rows.len() + 1);
    let mut y = top_pad;
    let mut expanded_detail_galley: Option<std::sync::Arc<egui::Galley>> = None;
    for row in &rows {
        tops.push(y);
        let h = match row {
            FlatTaskRow::SectionHeader { .. } => section_h,
            FlatTaskRow::AgentHeader { .. } => agent_h,
            FlatTaskRow::ProgressNote { .. } => progress_h,
            FlatTaskRow::Task {
                text,
                expanded: true,
                ..
            } => {
                let detail_w = (width - 28.0).max(80.0);
                let mut job =
                    LayoutJob::simple((*text).to_owned(), ui_font(Weight::Regular, 12.5), p.foreground, detail_w);
                job.wrap.break_anywhere = true;
                let galley = ui.painter().layout_job(job);
                let detail_h = (galley.size().y + 38.0).ceil();
                expanded_detail_galley = Some(galley);
                task_h + detail_h
            }
            FlatTaskRow::Task { expanded: false, .. } => task_h,
        };
        y += h + row_gap;
    }
    let total_height = (y + top_pad).ceil();
    tops.push(total_height);

    let anim_time = state.anim_time();
    let area = ScrollArea::vertical().auto_shrink([false, false]);
    tab_scroll(ui, &scroll_key, area, |ui, area| {
        area.show_viewport(ui, |ui, viewport| {
            let (outer, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), total_height), Sense::hover());
            let first = tops
                .partition_point(|&top| top < viewport.min.y)
                .saturating_sub(1)
                .min(rows.len());
            let last = tops
                .partition_point(|&top| top <= viewport.max.y)
                .min(rows.len());
            for idx in first..last {
                let row_top = outer.top() + tops[idx];
                let row_h = (tops[idx + 1] - tops[idx] - row_gap).max(1.0);
                let rect = Rect::from_min_size(
                    Pos2::new(outer.left() + MARGIN, row_top),
                    Vec2::new(width, row_h),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                match &rows[idx] {
                    FlatTaskRow::SectionHeader { title, count } => {
                        paint_section_header(&mut child, p, rect, title, *count);
                    }
                    FlatTaskRow::AgentHeader { group } => {
                        if let Some(a) = paint_agent_header(&mut child, p, rect, group, anim_time) {
                            action = Some(a);
                        }
                    }
                    FlatTaskRow::ProgressNote { text } => {
                        paint_progress_note(&mut child, p, rect, text);
                    }
                    FlatTaskRow::Task {
                        key,
                        text,
                        status,
                        expanded,
                    } => {
                        let detail = if *expanded {
                            expanded_detail_galley.as_ref()
                        } else {
                            None
                        };
                        if let Some(a) = paint_task_row(
                            &mut child,
                            p,
                            rect,
                            task_h,
                            key,
                            text,
                            *status,
                            detail,
                        ) {
                            action = Some(a);
                        }
                    }
                }
            }
        })
    });

    apply_action(state, action, ui.ctx());
}

fn apply_action(state: &mut AppState, action: Option<TasksAction>, ctx: &egui::Context) {
    match action {
        Some(TasksAction::SelectAgent(id)) => {
            state.select_agent(id);
            state.changes.pane(Pane::Explorer);
        }
        Some(TasksAction::OpenProviderSubagent(parent_id, sub_id)) => {
            state.open_provider_subagent(parent_id, sub_id);
            state.changes.pane(Pane::Explorer);
        }
        Some(TasksAction::OpenTasksBoard) => {
            state.open_view(ActiveView::BetterPaseoTasks);
        }
        Some(TasksAction::ToggleInspect(key)) => {
            with_explorer_state(view_id(), |view| {
                if view.tasks_inspected.as_deref() == Some(key.as_str()) {
                    view.tasks_inspected = None;
                } else {
                    view.tasks_inspected = Some(key);
                }
            });
            state.changes.pane(Pane::Explorer);
            ctx.request_repaint();
        }
        Some(TasksAction::CopyText(text)) => {
            write_clipboard_text(ctx, &text);
            state.show_toast("Copied task");
        }
        Some(TasksAction::ClearFilter) => {
            with_explorer_state(view_id(), |view| {
                view.tasks_filter = TasksFilter::All;
                view.tasks_inspected = None;
            });
            state.changes.pane(Pane::Explorer);
            ctx.request_repaint();
        }
        None => {}
    }
}

fn show_primary_summary(ui: &mut Ui, p: &Palette, group: &AgentTasksGroup) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;

            if group.counts.total > 0 {
                let done = group.counts.done();
                let total = group.counts.total;
                let pct = ((done as f32 / total as f32) * 100.0).round() as u32;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&group.title)
                            .font(ui_font(Weight::Medium, 12.5))
                            .color(p.foreground),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(muted(p, format!("{done}/{total} · {pct}%")));
                    });
                });

                let share = done as f32 / total as f32;
                let bar_color = if done == total {
                    p.status_success
                } else if group.counts.failed > 0 && group.counts.in_progress == 0 {
                    p.dot_danger
                } else {
                    p.meter()
                };
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
                paint_meter(ui, p, bar_rect, share, bar_color);

                let breakdown = format_status_breakdown(group.counts);
                if !breakdown.is_empty() {
                    ui.label(muted(p, breakdown));
                }
            } else if let Some(progress) = &group.progress {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&group.title)
                            .font(ui_font(Weight::Medium, 12.5))
                            .color(p.foreground),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(muted(p, format!("{}%", progress.percent)));
                    });
                });
                let bar_color = if progress.percent >= 100 {
                    p.status_success
                } else {
                    p.meter()
                };
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
                paint_meter(ui, p, bar_rect, f32::from(progress.percent) / 100.0, bar_color);
            }

            if let Some(progress) = &group.progress {
                let text = match progress.status.as_deref() {
                    Some(st) if group.counts.total > 0 => format!("Progress: {}% · {st}", progress.percent),
                    Some(st) => st.to_owned(),
                    None if group.counts.total > 0 => format!("Progress: {}%", progress.percent),
                    None => String::new(),
                };
                if !text.is_empty() {
                    ui.label(muted(p, text));
                }
            }

            if group.background_tasks > 0 {
                ui.label(muted(
                    p,
                    format!("{} running", plural(group.background_tasks, "background task")),
                ));
            }
        });
}

pub(crate) fn format_status_breakdown(counts: TaskCounts) -> String {
    let mut parts = Vec::new();
    if counts.in_progress > 0 {
        parts.push(format!("{} in progress", counts.in_progress));
    }
    if counts.pending > 0 {
        parts.push(format!("{} pending", counts.pending));
    }
    if counts.completed > 0 {
        parts.push(format!("{} completed", counts.completed));
    }
    if counts.failed > 0 {
        parts.push(format!("{} failed", counts.failed));
    }
    if counts.skipped > 0 {
        parts.push(format!("{} skipped", counts.skipped));
    }
    parts.join(" · ")
}

fn paint_section_header(ui: &mut Ui, p: &Palette, rect: Rect, title: &str, count: usize) {
    let cy = rect.center().y;
    paint_truncated_text(
        ui.painter(),
        rect.left() + 6.0,
        cy,
        (rect.width() - 42.0).max(0.0),
        title,
        ui_font(Weight::Medium, 11.5),
        p.foreground_muted,
    );
    if count > 0 {
        paint_cached_text(
            ui.painter(),
            Pos2::new(rect.right() - 6.0, cy),
            Align2::RIGHT_CENTER,
            &count.to_string(),
            ui_font(Weight::Regular, 11.5),
            p.foreground_extra_muted,
        );
    }
}

fn paint_agent_header(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    group: &AgentTasksGroup,
    anim_time: f64,
) -> Option<TasksAction> {
    let id = ui.scope_id().with(("tasks_agent", &group.agent_id, &group.provider_subagent));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hovered);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.border_focus),
            StrokeKind::Inside,
        );
    }
    let cy = rect.center().y;
    paint_status_indicator(ui.painter(), Pos2::new(rect.left() + 12.0, cy), group.status, p, anim_time);

    let right_label = if group.counts.total > 0 {
        format!("{}/{}", group.counts.done(), group.counts.total)
    } else if let Some(progress) = &group.progress {
        format!("{}%", progress.percent)
    } else {
        String::new()
    };
    let right_w = if right_label.is_empty() {
        0.0
    } else {
        let g = ui.painter().layout_no_wrap(
            right_label.clone(),
            ui_font(Weight::Regular, 11.5),
            p.foreground_extra_muted,
        );
        let w = g.size().x;
        let at = Pos2::new(rect.right() - 8.0 - w, row_galley_top(ui.painter(), cy, &g));
        ui.painter().galley(at, g, p.foreground_extra_muted);
        w + 12.0
    };
    let title_x = rect.left() + 24.0;
    paint_truncated_text(
        ui.painter(),
        title_x,
        cy,
        (rect.right() - 8.0 - right_w - title_x).max(0.0),
        &group.title,
        ui_font(Weight::Medium, 12.5),
        if hovered { p.foreground } else { p.foreground_muted },
    );

    let spoken = if group.counts.total > 0 {
        format!(
            "Open agent {}, {} of {} tasks done",
            group.title,
            group.counts.done(),
            group.counts.total
        )
    } else {
        format!("Open agent {}", group.title)
    };
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), spoken.clone()));
    if tooltip(resp, p, &format!("Switch to {}", group.title), None)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        return Some(match &group.provider_subagent {
            Some((parent, sub)) => TasksAction::OpenProviderSubagent(parent.clone(), sub.clone()),
            None => TasksAction::SelectAgent(group.agent_id.clone()),
        });
    }
    None
}

fn paint_progress_note(ui: &mut Ui, p: &Palette, rect: Rect, text: &str) {
    paint_truncated_text(
        ui.painter(),
        rect.left() + 24.0,
        rect.center().y,
        (rect.width() - 32.0).max(0.0),
        text,
        ui_font(Weight::Regular, 12.0),
        p.foreground_muted,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_task_row(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    header_h: f32,
    key: &str,
    text: &str,
    status: TaskStatus,
    expanded_galley: Option<&std::sync::Arc<egui::Galley>>,
) -> Option<TasksAction> {
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    let id = ui.scope_id().with(("task_row", key));
    let resp = ui.interact(header_rect, id, Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let expanded = expanded_galley.is_some();

    if expanded {
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            p.surface1,
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );
    }
    paint_hover(ui, p, resp.id, header_rect, CornerRadius::same(6), hovered);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            header_rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.border_focus),
            StrokeKind::Inside,
        );
    }

    let cy = header_rect.center().y;
    let icon_x = header_rect.left() + 14.0;
    paint_icon(ui, status.icon(), Pos2::new(icon_x, cy), 14.0, status.tint(p));

    let badge = match status {
        TaskStatus::InProgress | TaskStatus::Failed | TaskStatus::Skipped => Some(status.label()),
        TaskStatus::Pending | TaskStatus::Completed => None,
    };
    let badge_w = if let Some(badge_text) = badge {
        let color = match status {
            TaskStatus::InProgress => p.dot_running,
            TaskStatus::Failed => p.dot_danger,
            _ => p.foreground_extra_muted,
        };
        let g = ui.painter().layout_no_wrap(
            badge_text.to_owned(),
            ui_font(Weight::Medium, 11.0),
            color,
        );
        let w = g.size().x;
        let at = Pos2::new(header_rect.right() - 8.0 - w, row_galley_top(ui.painter(), cy, &g));
        ui.painter().galley(at, g, color);
        w + 10.0
    } else {
        0.0
    };

    let text_x = header_rect.left() + 28.0;
    let max_text_w = (header_rect.right() - 8.0 - badge_w - text_x).max(0.0);
    let text_color = match status {
        TaskStatus::Completed | TaskStatus::Skipped => p.foreground_muted,
        TaskStatus::InProgress | TaskStatus::Pending | TaskStatus::Failed => p.foreground,
    };
    let font = ui_font(
        if status == TaskStatus::InProgress {
            Weight::Medium
        } else {
            Weight::Regular
        },
        13.0,
    );
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, text_color);
    if status == TaskStatus::Completed {
        if let Some(sec) = job.sections.first_mut() {
            sec.format.strikethrough = Stroke::new(1.0, p.foreground_extra_muted);
        }
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_text_w);
    let galley = ui.painter().layout_job(job);
    let at = Pos2::new(text_x, row_galley_top(ui.painter(), cy, &galley));
    ui.painter().galley(at, galley, text_color);

    let spoken = format!("{text}, {}", status.label());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), expanded, spoken.clone()));
    let tip = format!("{} ({})", text, status.label());
    if tooltip(resp, p, &tip, None)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        return Some(TasksAction::ToggleInspect(key.to_owned()));
    }

    if let Some(detail_galley) = expanded_galley {
        let detail_top = header_rect.bottom() + 4.0;
        ui.painter().galley(
            Pos2::new(rect.left() + 14.0, detail_top),
            detail_galley.clone(),
            p.foreground,
        );
        let footer_y = detail_top + detail_galley.size().y + 14.0;
        paint_cached_text(
            ui.painter(),
            Pos2::new(rect.left() + 14.0, footer_y),
            Align2::LEFT_CENTER,
            &format!("Status: {}", status.label()),
            ui_font(Weight::Regular, 11.5),
            p.foreground_muted,
        );
        let copy_pos = Pos2::new(rect.right() - 16.0, footer_y);
        if IconButton::new(Icon::Copy, "Copy task")
            .small()
            .show_at(ui, p, copy_pos, id.with("copy"))
            .clicked()
        {
            return Some(TasksAction::CopyText(text.to_owned()));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AgentSnapshot, TimelineItem, ToolInput};
    use crate::state::{AgentEntry, AgentTimeline, ConnectionState, ExplorerTab};
    use crate::ui::explorer::show_right_explorer;

    fn todo(text: &str, status: Option<&str>, completed: bool) -> TodoItem {
        TodoItem {
            text: text.to_owned(),
            completed,
            status: status.map(str::to_owned),
        }
    }

    fn tool_call_detail(input: Value, output: Option<&str>) -> ToolCallDetail {
        ToolCallDetail {
            kind: "unknown".to_owned(),
            input: Some(ToolInput::from(input)),
            output: output.map(str::to_owned),
            ..Default::default()
        }
    }

    fn test_state() -> (egui::Context, AppState) {
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            "ws://127.0.0.1:1/ws".into(),
            None,
            crate::theme::ThemeKind::Light,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(
            serde_json::from_value(serde_json::json!({ "hostname": "test-host" })).unwrap(),
        );
        state.show_right_explorer = true;
        state.right_explorer_width = 380.0;
        state.explorer.active_tab = ExplorerTab::Tasks;
        (ctx, state)
    }

    fn add_agent(state: &mut AppState, id: &str, ws_id: &str, title: &str) {
        let snap: AgentSnapshot = serde_json::from_value(serde_json::json!({
            "id": id,
            "workspaceId": ws_id,
            "cwd": "/repo",
            "title": title,
            "status": "running",
        }))
        .unwrap();
        state
            .agents
            .insert(id.to_owned(), AgentEntry::from_snapshot(snap, None));
    }

    fn render_texts(ctx: &egui::Context, state: &mut AppState, width: f32) -> Vec<String> {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 520.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn task_status_maps_all_five_states_and_filters() {
        assert_eq!(TaskStatus::from_todo(&todo("a", Some("pending"), false)), TaskStatus::Pending);
        assert_eq!(TaskStatus::from_todo(&todo("b", Some("in_progress"), false)), TaskStatus::InProgress);
        assert_eq!(TaskStatus::from_todo(&todo("c", Some("completed"), false)), TaskStatus::Completed);
        assert_eq!(TaskStatus::from_todo(&todo("d", Some("done"), false)), TaskStatus::Completed);
        assert_eq!(TaskStatus::from_todo(&todo("e", None, true)), TaskStatus::Completed);
        assert_eq!(TaskStatus::from_todo(&todo("f", Some("failed"), false)), TaskStatus::Failed);
        assert_eq!(TaskStatus::from_todo(&todo("g", Some("skipped"), false)), TaskStatus::Skipped);
        assert_eq!(TaskStatus::from_todo(&todo("h", Some("cancelled"), false)), TaskStatus::Skipped);

        assert!(TaskStatus::InProgress.is_open());
        assert!(TaskStatus::Pending.is_open());
        assert!(!TaskStatus::Completed.is_open());
        assert!(!TaskStatus::Failed.is_open());
        assert!(!TaskStatus::Skipped.is_open());

        assert!(TaskStatus::Pending.matches_filter(TasksFilter::Open));
        assert!(TaskStatus::InProgress.matches_filter(TasksFilter::Open));
        assert!(TaskStatus::Failed.matches_filter(TasksFilter::Open));
        assert!(!TaskStatus::Completed.matches_filter(TasksFilter::Open));
        assert!(TaskStatus::Completed.matches_filter(TasksFilter::Done));
        assert!(TaskStatus::Skipped.matches_filter(TasksFilter::Done));
    }

    #[test]
    fn extracts_tasks_from_todowrite_update_steps_and_update_plan() {
        let mut extracted = ExtractedTaskState::default();

        // TodoWrite (formatted via ToolInput::from -> readable())
        let todo_detail = tool_call_detail(
            serde_json::json!({
                "todos": [
                    { "content": "Read files", "status": "completed" },
                    { "content": "Edit explorer", "activeForm": "Editing explorer", "status": "in_progress" },
                    { "content": "Run tests", "status": "pending" }
                ]
            }),
            None,
        );
        assert!(extracted.observe_tool_call(1, "c1", "Todo write", Some(&todo_detail)));
        let (row, items) = extracted.latest().expect("TodoWrite extracted");
        assert_eq!(row, 1);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "Read files");
        assert!(items[0].is_done());
        assert_eq!(items[1].text, "Editing explorer");
        assert_eq!(TaskStatus::from_todo(&items[1]), TaskStatus::InProgress);
        assert_eq!(items[2].text, "Run tests");

        // Antigravity update_steps
        let steps_detail = tool_call_detail(
            serde_json::json!({
                "steps": [
                    { "title": "Clone repo", "status": "done" },
                    { "title": "Add Tasks tab", "status": "in_progress" },
                    { "title": "Skip old step", "status": "skipped" },
                    { "title": "Broken check", "status": "failed" }
                ]
            }),
            None,
        );
        assert!(extracted.observe_tool_call(3, "c2", "Update steps", Some(&steps_detail)));
        let (row, items) = extracted.latest().expect("update_steps extracted");
        assert_eq!(row, 3);
        assert_eq!(items.len(), 4);
        assert_eq!(TaskStatus::from_todo(&items[0]), TaskStatus::Completed);
        assert_eq!(TaskStatus::from_todo(&items[1]), TaskStatus::InProgress);
        assert_eq!(TaskStatus::from_todo(&items[2]), TaskStatus::Skipped);
        assert_eq!(TaskStatus::from_todo(&items[3]), TaskStatus::Failed);

        // Codex update_plan
        let plan_detail = tool_call_detail(
            serde_json::json!({
                "plan": [
                    { "step": "Step one", "status": "completed" },
                    { "step": "Step two", "status": "pending" }
                ]
            }),
            None,
        );
        assert!(extracted.observe_tool_call(5, "c3", "Update plan", Some(&plan_detail)));
        let (row, items) = extracted.latest().expect("update_plan extracted");
        assert_eq!(row, 5);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "Step one");
        assert_eq!(items[1].text, "Step two");
    }

    #[test]
    fn extracts_incremental_task_create_and_task_update_calls() {
        let mut extracted = ExtractedTaskState::default();

        let create_1 = tool_call_detail(
            serde_json::json!({ "subject": "Build parser" }),
            Some(r#"{"task":{"id":"10","subject":"Build parser"}}"#),
        );
        assert!(extracted.observe_tool_call(1, "call-1", "Task create", Some(&create_1)));
        // Idempotent re-observation of the same call_id updates rather than duplicates.
        assert!(extracted.observe_tool_call(1, "call-1", "Task create", Some(&create_1)));
        assert_eq!(extracted.latest().unwrap().1.len(), 1);

        let create_2 = tool_call_detail(
            serde_json::json!({ "subject": "Write tests" }),
            Some(r#"{"task":{"id":"11","subject":"Write tests"}}"#),
        );
        assert!(extracted.observe_tool_call(2, "call-2", "Task create", Some(&create_2)));
        assert_eq!(extracted.latest().unwrap().1.len(), 2);

        let update_1 = tool_call_detail(
            serde_json::json!({ "taskId": "10", "status": "completed" }),
            None,
        );
        assert!(extracted.observe_tool_call(3, "call-3", "Task update", Some(&update_1)));
        let items = extracted.latest().unwrap().1;
        assert_eq!(TaskStatus::from_todo(&items[0]), TaskStatus::Completed);
        assert_eq!(TaskStatus::from_todo(&items[1]), TaskStatus::Pending);

        let delete_2 = tool_call_detail(
            serde_json::json!({ "taskId": "11", "status": "deleted" }),
            None,
        );
        assert!(extracted.observe_tool_call(4, "call-4", "Task update", Some(&delete_2)));
        let items = extracted.latest().unwrap().1;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Build parser");
    }

    #[test]
    fn timeline_prefers_newer_between_todo_item_and_task_tool_call() {
        let mut tl = AgentTimeline::new("a1");
        tl.push_item(
            TimelineItem::Todo {
                items: vec![todo("Initial todo", Some("pending"), false)],
            },
            "2026-12-30T00:00:00Z",
            Some(1),
        );
        assert_eq!(tl.task_items().len(), 1);
        assert_eq!(tl.task_items()[0].text, "Initial todo");

        tl.push_item(
            TimelineItem::ToolCall {
                call_id: "call-steps".into(),
                name: "update_steps".into(),
                mcp: None,
                status: "completed".into(),
                error: None,
                detail: Some(tool_call_detail(
                    serde_json::json!({
                        "steps": [
                            { "title": "Step A", "status": "done" },
                            { "title": "Step B", "status": "in_progress" }
                        ]
                    }),
                    None,
                )),
                metadata: None,
            },
            "2026-12-30T00:01:00Z",
            Some(2),
        );
        assert_eq!(tl.task_items().len(), 2);
        assert_eq!(tl.task_items()[1].text, "Step B");

        tl.push_item(
            TimelineItem::Todo {
                items: vec![todo("Canonical todo wins", Some("completed"), true)],
            },
            "2026-12-30T00:02:00Z",
            Some(3),
        );
        assert_eq!(tl.task_items().len(), 1);
        assert_eq!(tl.task_items()[0].text, "Canonical todo wins");
    }

    #[test]
    fn tasks_tab_renders_empty_populated_filtered_and_workspace_states() {
        let (ctx, mut state) = test_state();
        with_explorer_state(view_id(), |view| {
            view.tasks_filter = TasksFilter::All;
            view.tasks_inspected = None;
        });

        // 1. No agent or workspace selected -> clear empty state.
        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "Tasks"), "{texts:?}");
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Select an agent or workspace")),
            "{texts:?}"
        );

        // 2. Workspace and agent selected, no tasks yet -> helpful empty state.
        let ws = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        state
            .workspaces
            .insert("ws-1".into(), serde_json::from_value(ws).unwrap());
        add_agent(&mut state, "a1", "ws-1", "Builder");
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());

        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "No tasks yet"), "{texts:?}");

        // 3. Populate tasks for active agent + sibling agent in same workspace.
        let mut tl1 = AgentTimeline::new("a1");
        tl1.push_item(
            TimelineItem::Todo {
                items: vec![
                    todo("Inspect explorer", Some("completed"), true),
                    todo("Implement Tasks tab", Some("in_progress"), false),
                    todo("Run cargo test", Some("pending"), false),
                ],
            },
            "2026-12-30T00:00:00Z",
            Some(1),
        );
        state.timelines.insert("a1".into(), tl1);

        add_agent(&mut state, "a2", "ws-1", "Reviewer");
        let mut tl2 = AgentTimeline::new("a2");
        tl2.push_item(
            TimelineItem::Todo {
                items: vec![todo("Review PR diff", Some("pending"), false)],
            },
            "2026-12-30T00:00:00Z",
            Some(1),
        );
        state.timelines.insert("a2".into(), tl2);

        // Count badge totals: 3 open (2 in a1 + 1 in a2), 1 done, 4 total.
        assert_eq!(explorer_task_totals(&state), (3, 1, 4));

        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "3"), "tab count badge should show 3 open: {texts:?}");
        assert!(texts.iter().any(|t| t == "Implement Tasks tab"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Run cargo test"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Workspace tasks"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Reviewer"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Review PR diff"), "{texts:?}");

        // 4. Filter to Done -> hides pending/in-progress items, keeps completed item.
        with_explorer_state(view_id(), |view| view.tasks_filter = TasksFilter::Done);
        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "Inspect explorer"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Run cargo test"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Review PR diff"), "{texts:?}");

        // 5. Reset filter to All for clean shared state.
        with_explorer_state(view_id(), |view| view.tasks_filter = TasksFilter::All);
    }

    #[test]
    fn tasks_tab_shows_agent_progress_background_work_and_inspected_detail() {
        let (ctx, mut state) = test_state();
        with_explorer_state(view_id(), |view| {
            view.tasks_filter = TasksFilter::All;
            view.tasks_inspected = None;
        });

        let ws = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        state
            .workspaces
            .insert("ws-1".into(), serde_json::from_value(ws).unwrap());
        let snap: AgentSnapshot = serde_json::from_value(serde_json::json!({
            "id": "a1",
            "workspaceId": "ws-1",
            "cwd": "/repo",
            "title": "Worker",
            "status": "running",
            "metadata": {
                "paseo.progress": {
                    "percent": 65,
                    "status": "Running integration checks"
                }
            },
            "backgroundWork": { "count": 2 }
        }))
        .unwrap();
        state
            .agents
            .insert("a1".into(), AgentEntry::from_snapshot(snap, None));
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());

        // Even before any todo items exist, progress and background work appear (not empty).
        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "65%"), "{texts:?}");
        assert!(
            texts.iter().any(|t| t == "Running integration checks"),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "2 background tasks running"),
            "{texts:?}"
        );

        // Add a task and inspect it -> expanded detail shows explicit Status label.
        let mut tl = AgentTimeline::new("a1");
        tl.push_item(
            TimelineItem::Todo {
                items: vec![todo("Verify Explorer Tasks detail drawer", Some("failed"), false)],
            },
            "2026-12-30T00:00:00Z",
            Some(1),
        );
        state.timelines.insert("a1".into(), tl);
        with_explorer_state(view_id(), |view| {
            view.tasks_inspected = Some("primary:a1:0".into());
        });

        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "Status: Failed"), "{texts:?}");

        with_explorer_state(view_id(), |view| view.tasks_inspected = None);
    }

    #[test]
    fn tasks_tab_virtualizes_large_task_list_to_visible_rows() {
        let (ctx, mut state) = test_state();
        with_explorer_state(view_id(), |view| {
            view.tasks_filter = TasksFilter::All;
            view.tasks_inspected = None;
        });

        let ws = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        state
            .workspaces
            .insert("ws-1".into(), serde_json::from_value(ws).unwrap());
        add_agent(&mut state, "a1", "ws-1", "ScaleAgent");
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());

        let items: Vec<TodoItem> = (0..1000)
            .map(|i| todo(&format!("Task item #{i:04}"), Some("pending"), false))
            .collect();
        let mut tl = AgentTimeline::new("a1");
        tl.push_item(
            TimelineItem::Todo { items },
            "2026-12-30T00:00:00Z",
            Some(1),
        );
        state.timelines.insert("a1".into(), tl);

        let texts = render_texts(&ctx, &mut state, 460.0);
        let painted_tasks = texts
            .iter()
            .filter(|t| t.starts_with("Task item #"))
            .count();
        assert!(
            painted_tasks > 0 && painted_tasks < 40,
            "expected viewport culling to paint only visible rows, got {painted_tasks}"
        );
        assert_eq!(explorer_task_totals(&state), (1000, 0, 1000));
    }

    #[test]
    fn workspace_aggregation_excludes_archived_and_other_workspaces_and_sorts_active_first() {
        let (_ctx, mut state) = test_state();
        let ws1 = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        let ws2 = serde_json::json!({ "id": "ws-2", "workspaceDirectory": "/other" });
        state
            .workspaces
            .insert("ws-1".into(), serde_json::from_value(ws1).unwrap());
        state
            .workspaces
            .insert("ws-2".into(), serde_json::from_value(ws2).unwrap());

        add_agent(&mut state, "primary", "ws-1", "Coordinator");
        add_agent(&mut state, "idle-sib", "ws-1", "Alpha Idle");
        add_agent(&mut state, "active-sib", "ws-1", "Zeta Active");
        add_agent(&mut state, "other-ws", "ws-2", "Other Workspace");

        // Mark archived agent in ws-1.
        let archived_snap: AgentSnapshot = serde_json::from_value(serde_json::json!({
            "id": "archived-sib",
            "workspaceId": "ws-1",
            "cwd": "/repo",
            "title": "Archived Worker",
            "status": "idle",
            "archivedAt": "2026-12-29T00:00:00Z"
        }))
        .unwrap();
        state.agents.insert(
            "archived-sib".into(),
            AgentEntry::from_snapshot(archived_snap, None),
        );
        state.agents.get_mut("idle-sib").unwrap().snapshot.status = "idle".into();

        for (id, items) in [
            ("idle-sib", vec![todo("Idle task", Some("pending"), false)]),
            ("active-sib", vec![todo("Active task", Some("in_progress"), false)]),
            ("other-ws", vec![todo("Other ws task", Some("pending"), false)]),
            ("archived-sib", vec![todo("Archived task", Some("pending"), false)]),
        ] {
            let mut tl = AgentTimeline::new(id);
            tl.push_item(TimelineItem::Todo { items }, "2026-12-30T00:00:00Z", Some(1));
            state.timelines.insert(id.into(), tl);
        }

        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("primary".into());

        let snapshot = collect_workspace_tasks(&state);
        assert_eq!(snapshot.workspace_groups.len(), 2);
        assert_eq!(snapshot.workspace_groups[0].agent_id, "active-sib");
        assert_eq!(snapshot.workspace_groups[1].agent_id, "idle-sib");
        assert_eq!(explorer_task_totals(&state), (2, 0, 2));
    }

    #[test]
    fn tasks_tab_is_visible_and_refresh_dirties_explorer_pane() {
        let (ctx, mut state) = test_state();
        let ws = serde_json::json!({ "id": "ws-1", "workspaceDirectory": "/repo" });
        state
            .workspaces
            .insert("ws-1".into(), serde_json::from_value(ws).unwrap());
        add_agent(&mut state, "a1", "ws-1", "Builder");
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("a1".into());
        state.explorer.active_tab = ExplorerTab::Files;

        // Tasks tab is visible even when another tab is active and there are 0 tasks.
        let texts = render_texts(&ctx, &mut state, 460.0);
        assert!(texts.iter().any(|t| t == "Tasks"), "{texts:?}");

        // Narrow width with extra tabs gracefully collapses to icon mode without panicking.
        state.connection = ConnectionState::Connected(
            serde_json::from_value(serde_json::json!({
                "hostname": "test-host",
                "features": { "workspaceBoard": true }
            }))
            .unwrap(),
        );
        state.right_explorer_width = 310.0;
        let narrow_texts = render_texts(&ctx, &mut state, 310.0);
        assert!(!narrow_texts.iter().any(|t| t == "Tasks"), "{narrow_texts:?}");

        // Switching to Tasks and refreshing marks Pane::Explorer dirty and fetches timeline.
        state.explorer.active_tab = ExplorerTab::Tasks;
        let _ = std::mem::take(&mut state.changes);
        state.refresh_explorer_for_selected();
        let mut expected = crate::pane::Changes::default();
        expected.pane(Pane::Explorer);
        expected.rows("a1", 0);
        assert_eq!(state.changes, expected);
    }
}
