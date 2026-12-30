//! Policy and write-ahead recovery run on the process sampler. Only report changes wake the UI.
mod native;

use super::{Owner, ProcessSnapshot};
use crate::display::error_text;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
const COOLDOWN: Duration = Duration::from_secs(10);
const LOG_LIMIT: usize = 32;
const JOURNAL: &str = "qos-restore-v1.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    High,
    #[default]
    Normal,
    Low,
    Background,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Normal => "Normal",
            Self::Low => "Low",
            Self::Background => "Background",
        }
    }
}

#[derive(Default, PartialEq, Eq)]
pub struct Policy {
    pub agents: BTreeMap<String, Priority>,
    pub focus: Option<String>,
}

#[derive(Default, Clone, Copy)]
struct Pressure {
    cpu: f32,
    memory: f32,
    disk: u64,
    free: Option<f32>,
}

impl Pressure {
    fn reason(self, recovering: bool) -> Option<&'static str> {
        let (cpu, memory, disk, free) = if recovering {
            (75., 82., 50 * MIB, 0.10)
        } else {
            (90., 90., 100 * MIB, 0.05)
        };
        if self.cpu >= cpu {
            Some("CPU saturation")
        } else if self.memory >= memory {
            Some("memory pressure")
        } else if self.disk >= disk {
            Some("heavy disk I/O")
        } else if self.free.is_some_and(|ratio| ratio <= free) {
            Some("low free disk space")
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Load {
    cpu: f32,
    memory: u64,
    disk: u64,
}

#[derive(Default)]
struct History {
    priority: Priority,
    busy: u8,
    quiet: u8,
    active: bool,
    changed: Option<Instant>,
    reason: &'static str,
}

impl History {
    fn decide(
        &mut self,
        now: Instant,
        priority: Priority,
        focused: bool,
        pressure: Pressure,
        load: &Load,
        total_memory: u64,
    ) -> bool {
        let raised =
            matches!(self.priority, Priority::Low | Priority::Background) && priority == Priority::Normal;
        self.priority = priority;
        if focused || raised || priority == Priority::High {
            self.busy = 0;
            self.quiet = 0;
            self.active = false;
            self.changed = Some(now);
            return false;
        }
        let runaway =
            load.cpu >= 90. || load.disk >= 32 * MIB || load.memory >= (total_memory / 8).max(512 * MIB);
        let reason = pressure
            .reason(self.active)
            .filter(|_| priority != Priority::Normal || runaway);
        if let Some(reason) = reason {
            self.busy = self.busy.saturating_add(1);
            self.quiet = 0;
            self.reason = reason;
        } else {
            self.quiet = self.quiet.saturating_add(1);
            self.busy = 0;
        }
        let cooled = self.changed.is_none_or(|t| now.duration_since(t) >= COOLDOWN);
        if cooled && ((!self.active && self.busy >= 2) || (self.active && self.quiet >= 3)) {
            self.active = !self.active;
            self.changed = Some(now);
        }
        self.active
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Identity {
    pid: u32,
    started: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Control {
    Nice(Identity),
    Io(Identity),
    Weight { group: String, inode: u64, cpu: bool },
    Background,
    Class,
}

impl Control {
    fn label(&self) -> &'static str {
        match self {
            Self::Nice(_) | Self::Class => "CPU priority",
            Self::Io(_) => "I/O priority",
            Self::Weight { cpu: true, .. } => "CPU weight",
            Self::Weight { cpu: false, .. } => "I/O weight",
            Self::Background => "scheduling",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Change {
    agent: String,
    process: Identity,
    control: Control,
    original: i32,
    applied: i32,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub throttled: BTreeSet<String>,
    pub recent: VecDeque<String>,
    pub error: Option<String>,
}

impl Report {
    fn log(&mut self, message: String) {
        if self.recent.front() != Some(&message) {
            self.recent.push_front(message);
            self.recent.truncate(LOG_LIMIT);
        }
    }

    fn fail(&mut self, message: String) {
        if !self.recent.contains(&message) {
            self.log(message.clone());
        }
        self.error = Some(message);
    }
}

struct Journal {
    dir: PathBuf,
    lock: File,
    boot: String,
    entries: Vec<Change>,
    denied: BTreeMap<(Identity, Control), (Instant, String)>,
}

impl Drop for Journal {
    fn drop(&mut self) {
        // Another thread can fork between close and exec and briefly retain the file lock.
        let _ = self.lock.unlock();
    }
}

impl Journal {
    fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let mut options = File::options();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let lock = options
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("qos.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("another TPUI window runs it"))?;
        #[cfg(target_os = "linux")]
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
        #[cfg(not(target_os = "linux"))]
        let boot = String::new();
        let entries = match fs::read(dir.join(JOURNAL)) {
            Ok(bytes) => {
                let (previous, entries): (String, Vec<Change>) = serde_json::from_slice(&bytes)?;
                if previous == boot {
                    entries
                } else {
                    fs::remove_file(dir.join(JOURNAL))?;
                    Vec::new()
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(err) => return Err(err),
        };
        Ok(Self {
            dir,
            lock,
            boot,
            entries,
            denied: BTreeMap::new(),
        })
    }

    fn save(&self) -> io::Result<()> {
        if self.entries.is_empty() {
            return match fs::remove_file(self.dir.join(JOURNAL)) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            };
        }
        let bytes = serde_json::to_vec(&(&self.boot, &self.entries))?;
        crate::session::write_private(&self.dir, JOURNAL, &bytes)
    }

    // A missing identity or a manual override relinquishes ownership. Keep failed restores for retry.
    fn restore(
        &mut self,
        keep: impl Fn(&Change) -> bool,
        report: &mut Report,
        reason: &str,
        mut apply: impl FnMut(&Change, bool) -> io::Result<bool>,
    ) {
        let before = self.entries.len();
        let mut restored = BTreeSet::new();
        self.entries.retain(|entry| {
            if keep(entry) {
                return true;
            }
            match apply(entry, false) {
                Ok(true) => {
                    restored.insert(entry.agent.clone());
                }
                Ok(false) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => {
                    let detail = if err.kind() == io::ErrorKind::PermissionDenied
                        && matches!(entry.control, Control::Nice(_))
                    {
                        "cannot raise nice without privilege, takes effect on next process start".to_owned()
                    } else {
                        error_text(&err)
                    };
                    report.fail(format!(
                        "Could not restore {} (PID {}): {detail}",
                        entry.agent, entry.process.pid
                    ));
                    return true;
                }
            }
            false
        });
        if before != self.entries.len() {
            if let Err(error) = self.save() {
                report.fail(format!("Auto-optimize could not update its record: {}", error_text(&error)));
            }
            for agent in restored {
                if !self.entries.iter().any(|c| c.agent == agent) {
                    report.log(format!("Restored {agent} · {reason}"));
                }
            }
        }
    }

    fn apply(&mut self, mut changes: Vec<Change>, report: &mut Report, history: &BTreeMap<String, History>) {
        self.denied.retain(|_, (at, _)| at.elapsed() < COOLDOWN);
        changes.retain(|entry| {
            if let Some((_, message)) = self.denied.get(&(entry.process, entry.control.clone())) {
                report.error = Some(message.clone());
                return false;
            }
            true
        });
        if changes.is_empty() {
            return;
        }
        let old = self.entries.len();
        self.entries.extend(changes);
        if let Err(error) = self.save() {
            self.entries.truncate(old);
            report.fail(format!("Auto-optimize changed nothing because it could not save its record: {}", error_text(&error)));
            return;
        }
        let mut applied = BTreeSet::new();
        let mut index = 0;
        let planned = self.entries.len();
        self.entries.retain(|entry| {
            index += 1;
            if index <= old {
                return true;
            }
            match native::apply(entry, true) {
                Ok(true) => {
                    applied.insert(entry.agent.clone());
                    true
                }
                Ok(false) => false,
                Err(err) => {
                    if err.kind() != io::ErrorKind::NotFound {
                        let message = format!(
                            "Could not lower the {} of PID {}: {}",
                            entry.control.label(),
                            entry.process.pid,
                            error_text(&err)
                        );
                        self.denied.insert(
                            (entry.process, entry.control.clone()),
                            (Instant::now(), message.clone()),
                        );
                        report.fail(message);
                    }
                    false
                }
            }
        });
        if planned != self.entries.len()
            && let Err(error) = self.save()
        {
            report.fail(format!("Auto-optimize could not update its record: {}", error_text(&error)));
        }
        for agent in applied {
            let h = &history[&agent];
            let controls: BTreeSet<_> = self
                .entries
                .iter()
                .filter(|c| c.agent == agent)
                .map(|c| match c.control {
                    Control::Nice(_) => format!("nice {}", c.applied),
                    Control::Io(_) if c.applied >> 13 == 3 => "idle I/O".to_owned(),
                    Control::Io(_) => "best-effort I/O 7".to_owned(),
                    Control::Weight { cpu, .. } => {
                        format!("{} weight {}", if cpu { "CPU" } else { "I/O" }, c.applied)
                    }
                    Control::Class => "lower CPU class".to_owned(),
                    Control::Background => "background scheduling".to_owned(),
                })
                .collect();
            report.log(format!(
                "Throttled {agent} · {} · {} · {}",
                h.priority.label(),
                h.reason,
                controls.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
    }
}

#[derive(Default)]
pub(super) struct Engine {
    journal: Option<Journal>,
    history: BTreeMap<String, History>,
    metrics: native::Metrics,
    pub report: Report,
    retry: Option<Instant>,
}

impl Engine {
    fn open(&mut self) -> bool {
        if self.journal.is_some() {
            return true;
        }
        if cfg!(test) || crate::host::is_flatpak() {
            return false;
        }
        if self.retry.is_some_and(|t| t.elapsed() < COOLDOWN) {
            return false;
        }
        let Some(dir) = crate::session::state_dir() else {
            self.report.fail("Auto-optimize needs a state folder".into());
            return false;
        };
        match Journal::open(dir) {
            Ok(journal) => {
                self.journal = Some(journal);
                self.retry = None;
                self.report.error = None;
                true
            }
            Err(error) => {
                self.report.fail(format!("Auto-optimize is unavailable: {}", error_text(&error)));
                self.retry = Some(Instant::now());
                false
            }
        }
    }

    pub(super) fn reset(&mut self, reason: &str) {
        self.history.clear();
        self.metrics = Default::default();
        self.retry = None;
        if self.journal.is_none()
            && (cfg!(test)
                || crate::host::is_flatpak()
                || !crate::session::state_dir().is_some_and(|dir| dir.join(JOURNAL).exists()))
        {
            return;
        }
        if self.open() {
            let mut journal = self.journal.take().unwrap();
            self.report.error = None;
            journal.restore(|_| false, &mut self.report, reason, native::apply);
            self.report.throttled = journal.entries.iter().map(|c| c.agent.clone()).collect();
        }
    }

    pub(super) fn sample(&mut self, snapshot: &ProcessSnapshot, policy: &Policy) {
        if !self.open() {
            return;
        }
        let now = Instant::now();
        let pressure = self.metrics.read(snapshot);
        self.report.error = None;
        let mut loads = BTreeMap::<&str, Load>::new();
        let mut processes = BTreeMap::new();
        for p in &snapshot.processes {
            let Owner::Agent { id, .. } = &p.owner else {
                continue;
            };
            if p.pid <= 1 || p.pid == std::process::id() || p.started == 0 || !policy.agents.contains_key(id)
            {
                continue;
            }
            let load = loads.entry(id).or_default();
            load.cpu += p.cpu;
            load.memory = load.memory.saturating_add(p.memory);
            load.disk = load.disk.saturating_add(p.disk.total());
            processes.insert(
                Identity {
                    pid: p.pid,
                    started: p.started,
                },
                id,
            );
        }
        self.history.retain(|id, _| loads.contains_key(id.as_str()));
        for (id, load) in loads {
            self.history.entry(id.to_owned()).or_default().decide(
                now,
                policy.agents[id],
                policy.focus.as_deref() == Some(id),
                pressure,
                &load,
                snapshot.total_memory,
            );
        }
        processes.retain(|_, id| self.history[*id].active);
        let journal = self.journal.as_mut().unwrap();
        let mut planned = Vec::new();
        native::plan(
            &processes,
            &self.history,
            &journal.entries,
            &mut planned,
            &mut self.report,
        );
        let wanted: BTreeSet<_> = planned.iter().map(|c| (c.process, &c.control)).collect();
        journal.restore(
            |c| wanted.contains(&(c.process, &c.control)),
            &mut self.report,
            "focus, priority or pressure changed",
            native::apply,
        );
        let already: BTreeSet<_> = journal.entries.iter().map(|c| (c.process, &c.control)).collect();
        planned.retain(|c| !already.contains(&(c.process, &c.control)));
        journal.apply(planned, &mut self.report, &self.history);
        self.report.throttled = journal.entries.iter().map(|c| c.agent.clone()).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_thresholds_and_recovery_band() {
        for (pressure, why) in [
            (
                Pressure {
                    cpu: 90.,
                    ..Default::default()
                },
                "CPU saturation",
            ),
            (
                Pressure {
                    memory: 90.,
                    ..Default::default()
                },
                "memory pressure",
            ),
            (
                Pressure {
                    disk: 100 * MIB,
                    ..Default::default()
                },
                "heavy disk I/O",
            ),
            (
                Pressure {
                    free: Some(0.05),
                    ..Default::default()
                },
                "low free disk space",
            ),
        ] {
            assert_eq!(pressure.reason(false), Some(why));
            assert_eq!(pressure.reason(true), Some(why));
        }
        let middle = Pressure {
            cpu: 80.,
            memory: 85.,
            disk: 55 * MIB,
            free: Some(0.08),
        };
        assert_eq!(middle.reason(false), None);
        assert!(middle.reason(true).is_some());
        assert!(Pressure::default().reason(true).is_none());
    }

    #[test]
    fn focus_and_high_override_pressure_normal_only_yields_for_runaways() {
        let now = Instant::now();
        for (priority, focused, cpu, expected) in [
            (Priority::High, false, 500., false),
            (Priority::Normal, false, 3., false),
            (Priority::Normal, false, 120., true),
            (Priority::Low, false, 3., true),
            (Priority::Background, false, 3., true),
            (Priority::Background, true, 500., false),
        ] {
            let mut h = History::default();
            let load = Load {
                cpu,
                ..Default::default()
            };
            let hot = Pressure {
                cpu: 99.,
                ..Default::default()
            };
            assert!(!h.decide(now, priority, focused, hot, &load, 0));
            assert_eq!(
                h.decide(now + Duration::from_secs(2), priority, focused, hot, &load, 0),
                expected
            );
        }
    }

    #[test]
    fn cooldown_needs_three_calm_samples_but_never_delays_protection() {
        let now = Instant::now();
        let mut h = History::default();
        let mut step = |secs, cpu, priority, focused| {
            h.decide(
                now + Duration::from_secs(secs),
                priority,
                focused,
                Pressure {
                    cpu,
                    ..Default::default()
                },
                &Load::default(),
                0,
            )
        };
        assert!(!step(0, 91., Priority::Low, false));
        assert!(step(2, 91., Priority::Low, false));
        for i in [4, 6, 8] {
            assert!(step(i, 10., Priority::Low, false));
        }
        assert!(step(10, 80., Priority::Low, false));
        assert!(step(12, 0., Priority::Low, false));
        assert!(step(14, 0., Priority::Low, false));
        assert!(!step(16, 0., Priority::Low, false));
        assert!(!step(18, 99., Priority::Low, false));
        assert!(!step(20, 99., Priority::Low, false));
        assert!(step(26, 99., Priority::Low, false));
        assert!(!step(27, 99., Priority::Normal, false));
        assert!(!step(38, 99., Priority::Background, false));
        assert!(step(40, 99., Priority::Background, false));
        assert!(!step(41, 99., Priority::Background, true));
        assert!(!step(55, 99., Priority::Low, false));
        assert!(step(57, 99., Priority::Low, false));
        assert!(!step(58, 99., Priority::High, false));
    }

    fn journal(test: &str) -> Journal {
        let dir = std::env::temp_dir().join(format!("tpui-qos-{test}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Journal::open(dir).unwrap()
    }

    #[test]
    fn crash_journal_retries_denied_nice_without_losing_the_original() {
        let mut log = journal("denied");
        let dir = log.dir.clone();
        assert!(Journal::open(dir.clone()).is_err());
        let id = Identity { pid: 53, started: 9 };
        let entry = Change {
            agent: "test".into(),
            process: id,
            control: Control::Nice(id),
            original: 2,
            applied: 10,
        };
        log.entries.push(entry.clone());
        log.save().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                dir.join(JOURNAL).metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(log);
        let mut log = Journal::open(dir.clone()).unwrap();
        let mut report = Report::default();
        log.restore(
            |_| false,
            &mut report,
            "startup",
            |change, lowering| {
                assert_eq!(*change, entry);
                assert!(!lowering);
                Err(io::ErrorKind::PermissionDenied.into())
            },
        );
        assert!(report.error.unwrap().contains("cannot raise nice"));
        drop(log);
        let mut log = Journal::open(dir.clone()).unwrap();
        assert_eq!(log.entries, [entry]);
        log.restore(|_| false, &mut Report::default(), "retry", |_, _| Ok(true));
        assert!(!dir.join(JOURNAL).exists());
        drop(log);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn startup_and_disable_restore_live_ionice_and_skip_reused_pids() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let id = Identity {
            pid,
            started: super::super::parse_stat(&stat).unwrap().started,
        };
        let ionice = || {
            // SAFETY: ioprio_get reads the priority of the test child.
            unsafe { libc::syscall(libc::SYS_ioprio_get, 1, pid) as i32 }
        };
        let original = ionice();
        assert!(original >= 0);
        let change = Change {
            agent: "test".into(),
            process: id,
            control: Control::Io(id),
            original,
            applied: 3 << 13,
        };
        let history = BTreeMap::from([("test".into(), History::default())]);
        let mut log = journal("live");
        let dir = log.dir.clone();
        let mut report = Report::default();
        log.apply(vec![change.clone()], &mut report, &history);
        assert_eq!(ionice(), change.applied);
        log.entries[0].process.started += 1;
        log.save().unwrap();
        drop(log);
        let mut engine = Engine {
            journal: Some(Journal::open(dir.clone()).unwrap()),
            ..Default::default()
        };
        engine.reset("reused PID");
        assert_eq!(ionice(), change.applied);
        assert!(!dir.join(JOURNAL).exists());
        let mut log = Journal::open(dir.clone()).unwrap();
        log.entries.push(change.clone());
        log.save().unwrap();
        drop(log);
        engine.journal = Some(Journal::open(dir.clone()).unwrap());
        engine.reset("startup");
        assert_eq!(ionice(), original);
        assert!(!dir.join(JOURNAL).exists());
        let mut log = Journal::open(dir.clone()).unwrap();
        log.apply(vec![change], &mut report, &history);
        engine.journal = Some(log);
        engine.reset("disabled");
        assert_eq!(ionice(), original);
        assert!(!dir.join(JOURNAL).exists());
        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn denied_controls_do_not_rewrite_the_journal_or_wake_a_settled_ui() {
        let mut log = journal("backoff");
        let dir = log.dir.clone();
        let id = Identity { pid: 0, started: 0 };
        let change = Change {
            process: id,
            agent: "test".into(),
            control: Control::Io(id),
            original: 0,
            applied: 3 << 13,
        };
        log.denied
            .insert((id, change.control.clone()), (Instant::now(), "denied".into()));
        let mut report = Report::default();
        report.fail("denied".into());
        let last = report.clone();
        report.error = None;
        log.apply(vec![change], &mut report, &BTreeMap::new());
        assert!(last == report);
        assert!(!dir.join(JOURNAL).exists());
        drop(log);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recent_log_is_bounded_and_newest_first() {
        let mut report = Report::default();
        for index in 0..100 {
            report.log(index.to_string());
        }
        assert_eq!(report.recent.len(), LOG_LIMIT);
        assert_eq!(report.recent.front().unwrap(), "99");
    }
}
