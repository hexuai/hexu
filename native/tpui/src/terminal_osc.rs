//! Streaming OSC 133 and OSC 633 shell integration parser and per-terminal command status tracker.
//!
//! Observes raw PTY bytes alongside the terminal emulator without modifying or breaking ANSI
//! rendering. Tracks prompt/command lifecycle (`A`, `B`, `C`, `D;<exit>`) across arbitrary chunk
//! splits so Terminal tabs and split terminal pane headers display live execution status and exit
//! codes, and long-running commands (>10s) in unfocused tabs can trigger notifications.

use std::time::{Duration, Instant};

/// Minimum execution time before a finished command in an unfocused terminal tab notifies.
pub const LONG_COMMAND_THRESHOLD: Duration = Duration::from_secs(10);

const MAX_OSC_PAYLOAD: usize = 256;

/// Parsed shell integration marker from OSC 133 or OSC 633.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Osc133Event {
    /// Prompt started (`A`).
    PromptStart,
    /// Prompt ended / command input started (`B`).
    CommandStart,
    /// Command execution started (`C`).
    CommandExecuted,
    /// Command finished (`D` or `D;<exit_code>`).
    CommandFinished { exit_code: Option<i32> },
}

/// Live command status shown on a Terminal tab and split terminal pane header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TerminalCommandStatus {
    #[default]
    Idle,
    Working,
    Done,
    Failed(i32),
}

impl TerminalCommandStatus {
    /// Short human-readable badge text for failed commands, or `None` for non-failed states.
    pub fn failed_badge_text(self) -> Option<String> {
        match self {
            Self::Failed(code) => Some(format!("exit {code}")),
            _ => None,
        }
    }

    /// Spoken accessibility description appended to the terminal tab or pane header label.
    pub fn spoken_label(self) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Working => Some("running command".to_owned()),
            Self::Done => Some("command finished, exit 0".to_owned()),
            Self::Failed(code) => Some(format!("command failed, exit {code}")),
        }
    }
}

/// Information about a live command completion emitted by [`TerminalCommandTracker::feed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompletedCommand {
    pub exit_code: Option<i32>,
    pub duration: Option<Duration>,
}

impl CompletedCommand {
    pub fn is_long_running(&self) -> bool {
        self.duration.is_some_and(|d| d >= LONG_COMMAND_THRESHOLD)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ScanState {
    #[default]
    Ground,
    Esc,
    OscPayload,
    OscEsc,
}

/// Zero-copy fast-path streaming byte scanner for OSC 133 and OSC 633 sequences.
#[derive(Clone, Debug, Default)]
pub struct Osc133Scanner {
    state: ScanState,
    buf: Vec<u8>,
    overflowed: bool,
}

impl Osc133Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.state = ScanState::Ground;
        self.buf.clear();
        self.overflowed = false;
    }

    /// Feeds raw PTY bytes and calls `on_event` for each parsed OSC 133/633 sequence.
    pub fn feed(&mut self, bytes: &[u8], mut on_event: impl FnMut(Osc133Event)) {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == ScanState::Ground {
                // Fast skip to next ESC (0x1B) using SIMD memchr.
                match memchr::memchr(0x1b, &bytes[i..]) {
                    Some(offset) => {
                        self.state = ScanState::Esc;
                        i += offset + 1;
                        continue;
                    }
                    None => return,
                }
            }

            let b = bytes[i];
            i += 1;
            match self.state {
                ScanState::Ground => unreachable!(),
                ScanState::Esc => {
                    if b == b']' {
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::OscPayload;
                    } else if b == 0x1b {
                        self.state = ScanState::Esc;
                    } else {
                        self.state = ScanState::Ground;
                    }
                }
                ScanState::OscPayload => match b {
                    0x07 => {
                        // BEL terminates the OSC sequence.
                        if !self.overflowed
                            && let Some(ev) = parse_osc_payload(&self.buf)
                        {
                            on_event(ev);
                        }
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::Ground;
                    }
                    0x1b => {
                        self.state = ScanState::OscEsc;
                    }
                    0x18 | 0x1a => {
                        // CAN / SUB aborts control sequences.
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::Ground;
                    }
                    _ => {
                        if !self.overflowed {
                            if self.buf.len() < MAX_OSC_PAYLOAD {
                                self.buf.push(b);
                            } else {
                                self.overflowed = true;
                                self.buf.clear();
                            }
                        }
                    }
                },
                ScanState::OscEsc => {
                    if b == b'\\' {
                        // ST (ESC \) terminates the OSC sequence.
                        if !self.overflowed
                            && let Some(ev) = parse_osc_payload(&self.buf)
                        {
                            on_event(ev);
                        }
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::Ground;
                    } else if b == b']' {
                        // Aborted previous OSC and started a new one immediately.
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::OscPayload;
                    } else if b == 0x1b {
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::Esc;
                    } else {
                        self.buf.clear();
                        self.overflowed = false;
                        self.state = ScanState::Ground;
                    }
                }
            }
        }
    }
}

fn parse_osc_payload(bytes: &[u8]) -> Option<Osc133Event> {
    let text = std::str::from_utf8(bytes).ok()?;
    let rest = text
        .strip_prefix("133;")
        .or_else(|| text.strip_prefix("633;"))?;
    let mut parts = rest.split(';');
    let kind = parts.next()?;
    match kind {
        "A" => Some(Osc133Event::PromptStart),
        "B" => Some(Osc133Event::CommandStart),
        "C" => Some(Osc133Event::CommandExecuted),
        "D" => {
            let exit_code = match parts.next() {
                None | Some("") => None,
                Some(raw) => raw.parse::<i32>().ok(),
            };
            Some(Osc133Event::CommandFinished { exit_code })
        }
        _ => None,
    }
}

/// Per-terminal command status tracker combining [`Osc133Scanner`] with timing and auto-clear logic.
#[derive(Clone, Debug, Default)]
pub struct TerminalCommandTracker {
    scanner: Osc133Scanner,
    pub status: TerminalCommandStatus,
    pub started_at: Option<Instant>,
    pub last_duration: Option<Duration>,
}

impl TerminalCommandTracker {
    pub fn reset_for_replay(&mut self) {
        self.scanner.reset();
        self.status = TerminalCommandStatus::Idle;
        self.started_at = None;
        self.last_duration = None;
    }

    /// Feeds terminal output bytes. Returns `(status_changed, completed_commands)`.
    ///
    /// Pass `live = false` for initial replay/restore snapshots so historical completions do not
    /// fire notifications.
    pub fn feed(
        &mut self,
        bytes: &[u8],
        live: bool,
        now: Instant,
    ) -> (bool, Vec<CompletedCommand>) {
        let before = self.status;
        let mut completed = Vec::new();
        let status = &mut self.status;
        let started_at = &mut self.started_at;
        let last_duration = &mut self.last_duration;

        self.scanner.feed(bytes, |event| match event {
            Osc133Event::CommandExecuted => {
                *status = TerminalCommandStatus::Working;
                *started_at = live.then_some(now);
            }
            Osc133Event::CommandFinished { exit_code } => {
                let duration = if live {
                    started_at.take().map(|t| now.saturating_duration_since(t))
                } else {
                    *started_at = None;
                    None
                };
                *last_duration = duration;
                *status = match exit_code {
                    Some(0) => TerminalCommandStatus::Done,
                    Some(code) => TerminalCommandStatus::Failed(code),
                    None => TerminalCommandStatus::Idle,
                };
                if live {
                    completed.push(CompletedCommand { exit_code, duration });
                }
            }
            Osc133Event::PromptStart | Osc133Event::CommandStart => {
                // Shells emit `D;<code>` immediately followed by `A` (and often `B` after PS1),
                // so preserve `Done` / `Failed` across `A`/`B`. Only clear a stuck `Working` state.
                if *status == TerminalCommandStatus::Working {
                    *status = TerminalCommandStatus::Idle;
                    *started_at = None;
                }
            }
        });

        (self.status != before, completed)
    }

    /// Auto-clears `Done` when the user focuses this terminal tab. Leaves `Working` and `Failed`
    /// intact so running spinners and error exit codes stay visible until the next command.
    pub fn clear_done_on_focus(&mut self) -> bool {
        if self.status == TerminalCommandStatus::Done {
            self.status = TerminalCommandStatus::Idle;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osc_133_and_633_with_bel_and_st_terminators() {
        let mut events = Vec::new();
        let mut scanner = Osc133Scanner::new();
        let stream = concat!(
            "\x1b]133;A\x07",
            "user@host:~$ ",
            "\x1b]133;B\x1b\\",
            "make test\r\n",
            "\x1b]133;C\x07",
            "\x1b[32mPASS\x1b[0m\r\n",
            "\x1b]133;D;0;aid=123\x1b\\",
            "\x1b]633;A\x07",
            "\x1b]633;B\x07",
            "\x1b]633;C\x07",
            "\x1b]633;D;127\x07",
            "\x1b]133;D\x07",
        );
        scanner.feed(stream.as_bytes(), |e| events.push(e));
        assert_eq!(
            events,
            vec![
                Osc133Event::PromptStart,
                Osc133Event::CommandStart,
                Osc133Event::CommandExecuted,
                Osc133Event::CommandFinished { exit_code: Some(0) },
                Osc133Event::PromptStart,
                Osc133Event::CommandStart,
                Osc133Event::CommandExecuted,
                Osc133Event::CommandFinished { exit_code: Some(127) },
                Osc133Event::CommandFinished { exit_code: None },
            ]
        );
    }

    #[test]
    fn handles_arbitrarily_split_byte_chunks_and_oversized_osc() {
        let mut events = Vec::new();
        let mut scanner = Osc133Scanner::new();
        let huge_title = format!("\x1b]2;{}\x07", "x".repeat(600));
        let payload = format!("{huge_title}\x1b]133;C\x1b\\\x1b]133;D;2\x1b\\");
        for byte in payload.as_bytes() {
            scanner.feed(std::slice::from_ref(byte), |e| events.push(e));
        }
        assert_eq!(
            events,
            vec![
                Osc133Event::CommandExecuted,
                Osc133Event::CommandFinished { exit_code: Some(2) },
            ]
        );
    }

    #[test]
    fn tracker_preserves_done_and_failed_across_prompt_markers_and_clears_done_on_focus() {
        let mut tracker = TerminalCommandTracker::default();
        let t0 = Instant::now();

        let (changed, completed) = tracker.feed(b"\x1b]133;C\x07", true, t0);
        assert!(changed);
        assert!(completed.is_empty());
        assert_eq!(tracker.status, TerminalCommandStatus::Working);

        // Command finishes with exit 0 after 12s, immediately followed by next prompt A + B.
        let t1 = t0 + Duration::from_secs(12);
        let (changed, completed) = tracker.feed(b"\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07", true, t1);
        assert!(changed);
        assert_eq!(tracker.status, TerminalCommandStatus::Done);
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].exit_code, Some(0));
        assert!(completed[0].is_long_running());

        // Focusing the tab clears Done.
        assert!(tracker.clear_done_on_focus());
        assert_eq!(tracker.status, TerminalCommandStatus::Idle);

        // Failed command keeps Failed(1) across prompt and focus until next C.
        tracker.feed(b"\x1b]133;C\x07", true, t1);
        let (_, completed) = tracker.feed(b"\x1b]133;D;1\x07\x1b]133;A\x07$ \x1b]133;B\x07", true, t1 + Duration::from_secs(3));
        assert_eq!(tracker.status, TerminalCommandStatus::Failed(1));
        assert!(!completed[0].is_long_running());
        assert!(!tracker.clear_done_on_focus());
        assert_eq!(tracker.status, TerminalCommandStatus::Failed(1));

        // Next command C replaces Failed(1) with Working.
        let (changed, _) = tracker.feed(b"\x1b]133;C\x07", true, t1 + Duration::from_secs(5));
        assert!(changed);
        assert_eq!(tracker.status, TerminalCommandStatus::Working);
    }

    #[test]
    fn replay_updates_status_without_emitting_live_completion_notifications() {
        let mut tracker = TerminalCommandTracker::default();
        let now = Instant::now();
        let (_, completed) = tracker.feed(b"\x1b]133;C\x07\x1b]133;D;42\x07", false, now);
        assert_eq!(tracker.status, TerminalCommandStatus::Failed(42));
        assert!(completed.is_empty());
    }
}
