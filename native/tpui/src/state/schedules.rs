use super::{AppState, ConnectionState, OnAgents};
use crate::client::UiCommand;
use crate::protocol::{ScheduleRun, ScheduleSummary, ScheduleTarget};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleDerivedState {
    Active,
    Paused,
    Expired,
    Finished,
    TargetGone,
}

impl ScheduleDerivedState {
    pub const fn is_runnable(self) -> bool {
        matches!(self, Self::Active | Self::Paused)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Paused => "Paused",
            Self::Expired => "Expired",
            Self::Finished => "Finished",
            Self::TargetGone => "Agent gone",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScheduleLogsState {
    pub runs: Vec<ScheduleRun>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SchedulesState {
    pub items: Vec<ScheduleSummary>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub last_fetched: Option<Instant>,
    pub logs: HashMap<String, ScheduleLogsState>,
    pub pending_actions: HashSet<String>,
    pub editor: Option<ScheduleDraft>,
    pub next_save_seq: u64,
    pub saving_seq: Option<u64>,
}

/// The schedule open in the editor.
#[derive(Clone, Debug, Default)]
pub struct ScheduleDraft {
    /// `None` for a new one.
    pub id: Option<String>,
    pub name: String,
    pub prompt: String,
    /// Cron expression or English (empty preserves interval cadence).
    pub when: String,
    /// Preset button choice (`when` unused unless custom).
    pub picked: crate::cron::Picked,
    /// Shows the cron expression and the time zone.
    pub details: bool,
    pub timezone: String,
    pub cwd: String,
    pub provider: String,
    pub saving: bool,
    pub save_seq: u64,
    pub error: Option<String>,
    /// Puts the cursor into the task once.
    pub wants_focus: bool,
}

impl AppState {
    pub(crate) fn refresh_schedules_if_due(&mut self) {
        const REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);
        if !self.schedules.loading
            && self.schedules.last_fetched.is_none_or(|t| t.elapsed() >= REFRESH_INTERVAL)
        {
            self.refresh_schedules();
        }
    }

    pub fn refresh_schedules(&mut self) {
        self.schedules.loading = true;
        // Timestamp before request so failures aren't retried immediately.
        self.schedules.last_fetched = Some(Instant::now());
        self.send_cmd(UiCommand::ListSchedules);
    }

    pub fn fetch_schedule_logs(&mut self, schedule_id: String) {
        let entry = self.schedules.logs.entry(schedule_id.clone()).or_default();
        entry.loading = true;
        entry.error = None;
        self.send_cmd(UiCommand::FetchScheduleLogs { schedule_id });
    }

    pub fn pause_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::PauseSchedule { schedule_id });
    }

    pub fn resume_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::ResumeSchedule { schedule_id });
    }

    pub fn run_schedule_once(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::RunScheduleOnce { schedule_id });
    }

    pub fn delete_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::DeleteSchedule { schedule_id });
    }

    fn has_runnable_heartbeat(&self, agent_id: &str) -> bool {
        self.schedules.items.iter().any(|s| {
            matches!(&s.target, ScheduleTarget::Agent { agent_id: id } if id == agent_id)
                && self.schedule_derived_state(s).is_runnable()
        })
    }

    pub(super) fn maybe_refresh_schedules_for_agent(
        &mut self,
        agent_id: &str,
        waiting_changed: bool,
        running_changed: bool,
    ) {
        if !matches!(self.connection, ConnectionState::Connected(_))
            || self.client.is_none()
            || self.schedules.loading
        {
            return;
        }
        let should_refresh =
            waiting_changed || (running_changed && self.has_runnable_heartbeat(agent_id));
        if should_refresh
            && self
                .schedules
                .last_fetched
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.refresh_schedules();
        }
    }

    /// Derives the displayed state of a schedule, matching Paseo's own precedence:
    /// expiry and missing agent target take precedence over stored status.
    pub fn schedule_derived_state(&self, schedule: &ScheduleSummary) -> ScheduleDerivedState {
        if let Some(expires_at) = schedule.expires_at.as_deref()
            && let Ok(ts) = expires_at.parse::<jiff::Timestamp>()
            && ts.as_second() <= self.frame_now_secs
        {
            return ScheduleDerivedState::Expired;
        }
        if let ScheduleTarget::Agent { agent_id } = &schedule.target
            && self.on_agents == OnAgents::Nothing
            && !self.agents.contains_key(agent_id)
        {
            return ScheduleDerivedState::TargetGone;
        }
        match schedule.status.as_str() {
            "completed" => ScheduleDerivedState::Finished,
            "paused" => ScheduleDerivedState::Paused,
            _ => ScheduleDerivedState::Active,
        }
    }

    /// Schedules and heartbeats that have not ended.
    pub fn active_schedule_count(&self) -> usize {
        self.schedules
            .items
            .iter()
            .filter(|s| self.schedule_derived_state(s).is_runnable())
            .count()
    }
}
