//! Non-blocking frame rate pacer for animated/continuous repaints.
//!
//! Adjusts `egui` repaint delays so continuous animations sleep in `winit`'s event loop
//! (`ControlFlow::WaitUntil`) until the next frame deadline without ever blocking the UI
//! thread, delaying user input events, or waking up when idle.

use crate::config::clamp_max_fps;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Deterministic frame-pacing state driven by an `f64` monotonic clock in seconds.
#[derive(Clone, Debug)]
pub struct FramePacer {
    /// Active cap in frames per second, or `None` when uncapped.
    max_fps: Option<u32>,
    /// Target timestamp of the next frame, in seconds since an arbitrary epoch.
    next_deadline: Option<f64>,
}

impl FramePacer {
    pub const fn new(max_fps: Option<u32>) -> Self {
        Self {
            max_fps: match max_fps {
                Some(fps) => Some(clamp_max_fps(fps)),
                None => None,
            },
            next_deadline: None,
        }
    }

    /// Current clamped cap, or `None` when uncapped.
    #[cfg(test)]
    pub const fn max_fps(&self) -> Option<u32> {
        self.max_fps
    }

    /// Frame interval in seconds for the current cap, or `None` when uncapped.
    pub fn frame_interval(&self) -> Option<f64> {
        self.max_fps.map(|fps| 1.0 / f64::from(fps))
    }

    /// Updates the manual cap. Resets any pending deadline when the cap changes.
    pub fn set_max_fps(&mut self, max_fps: Option<u32>) {
        let next = max_fps.map(clamp_max_fps);
        if self.max_fps != next {
            self.max_fps = next;
            self.next_deadline = None;
        }
    }

    /// Records the start of a frame at `now_secs` and computes the next frame deadline.
    ///
    /// Phase-locks to the previous deadline when waking within one interval to avoid drift,
    /// and re-anchors to `now_secs` after stalls, idle gaps, or early input-driven frames.
    pub fn begin_frame(&mut self, now_secs: f64) {
        let Some(interval) = self.frame_interval() else {
            self.next_deadline = None;
            return;
        };
        let next = match self.next_deadline {
            Some(prev) if now_secs >= prev && (now_secs - prev) < interval => prev + interval,
            _ => now_secs + interval,
        };
        self.next_deadline = Some(next);
    }

    /// Returns the paced repaint delay for a requested delay at `now_secs`.
    ///
    /// Never shortens a longer delay, never forces a repaint when idle (`Duration::MAX`),
    /// and imposes no cap when `max_fps` is `None` or after the deadline has passed.
    pub fn pace_delay(&self, requested: Duration, now_secs: f64) -> Duration {
        if self.max_fps.is_none() || requested == Duration::MAX {
            return requested;
        }
        let Some(deadline) = self.next_deadline else {
            return requested;
        };
        let remaining = deadline - now_secs;
        if remaining <= 0.0 || !remaining.is_finite() {
            return requested;
        }
        requested.max(Duration::from_secs_f64(remaining))
    }
}

/// Thread-safe [`FramePacer`] shared between the UI loop and `egui`'s repaint callback.
#[derive(Clone, Debug)]
pub struct SharedFramePacer {
    origin: Instant,
    inner: Arc<Mutex<FramePacer>>,
}

impl SharedFramePacer {
    pub fn new(max_fps: Option<u32>) -> Self {
        Self {
            origin: Instant::now(),
            inner: Arc::new(Mutex::new(FramePacer::new(max_fps))),
        }
    }

    fn now_secs(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }

    pub fn set_max_fps(&self, max_fps: Option<u32>) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_max_fps(max_fps);
    }

    pub fn begin_frame(&self) {
        let now = self.now_secs();
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_frame(now);
    }

    pub fn pace_delay(&self, requested: Duration) -> Duration {
        let now = self.now_secs();
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pace_delay(requested, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn uncapped_imposes_no_delay() {
        let mut pacer = FramePacer::new(None);
        assert_eq!(pacer.max_fps(), None);
        assert_eq!(pacer.frame_interval(), None);
        pacer.begin_frame(1.0);
        assert_eq!(pacer.pace_delay(Duration::ZERO, 1.0), Duration::ZERO);
        assert_eq!(
            pacer.pace_delay(Duration::from_millis(5), 1.0),
            Duration::from_millis(5)
        );
    }

    #[test]
    fn exact_intervals_for_lower_and_higher_caps() {
        for fps in [15u32, 30, 60, 120, 144, 240, 360, 1000] {
            let mut pacer = FramePacer::new(Some(fps));
            let expected = 1.0 / f64::from(fps);
            assert!(approx_eq(pacer.frame_interval().unwrap(), expected));
            pacer.begin_frame(10.0);
            let delay = pacer.pace_delay(Duration::ZERO, 10.0);
            assert!(
                approx_eq(delay.as_secs_f64(), expected),
                "fps={fps}: expected {expected}s, got {}s",
                delay.as_secs_f64()
            );
        }
    }

    #[test]
    fn phase_locks_under_small_jitter_and_clamps_after_stalls() {
        let mut pacer = FramePacer::new(Some(60));
        let interval = 1.0 / 60.0;

        // Frame 0 at t = 0.0 -> deadline = interval.
        pacer.begin_frame(0.0);
        assert!(approx_eq(
            pacer.pace_delay(Duration::ZERO, 0.002).as_secs_f64(),
            interval - 0.002
        ));

        // Frame 1 wakes 0.5ms late -> phase-locks to 2 * interval.
        pacer.begin_frame(interval + 0.0005);
        assert!(approx_eq(
            pacer.pace_delay(Duration::ZERO, interval + 0.0005).as_secs_f64(),
            interval - 0.0005
        ));

        // Frame 2 arrives after a 100ms stall -> re-anchors from now, no catch-up burst.
        let stall_now = interval * 2.0 + 0.100;
        pacer.begin_frame(stall_now);
        assert!(approx_eq(
            pacer.pace_delay(Duration::ZERO, stall_now).as_secs_f64(),
            interval
        ));
    }

    #[test]
    fn idle_frames_do_not_force_repaints_and_wake_immediately() {
        let mut pacer = FramePacer::new(Some(60));
        pacer.begin_frame(1.0);

        // Idle sentinel stays Duration::MAX.
        assert_eq!(pacer.pace_delay(Duration::MAX, 1.001), Duration::MAX);

        // Longer timer delays are never shortened.
        assert_eq!(
            pacer.pace_delay(Duration::from_secs(1), 1.001),
            Duration::from_secs(1)
        );

        // After sitting idle past the deadline, a new repaint wakes immediately.
        assert_eq!(pacer.pace_delay(Duration::ZERO, 2.0), Duration::ZERO);
    }

    #[test]
    fn early_input_frame_reanchors_without_double_waiting() {
        let mut pacer = FramePacer::new(Some(60));
        let interval = 1.0 / 60.0;

        pacer.begin_frame(0.0);
        // Input event triggers a frame 4ms later (before the 16.67ms deadline).
        pacer.begin_frame(0.004);
        let delay = pacer.pace_delay(Duration::ZERO, 0.004);
        assert!(approx_eq(delay.as_secs_f64(), interval));
    }

    #[test]
    fn set_max_fps_clamps_and_resets_deadline() {
        let mut pacer = FramePacer::new(Some(0));
        assert_eq!(pacer.max_fps(), Some(15));

        pacer.begin_frame(1.0);
        pacer.set_max_fps(Some(5000));
        assert_eq!(pacer.max_fps(), Some(1000));
        // Deadline cleared until next begin_frame, so no stale wait from old 15 FPS cap.
        assert_eq!(pacer.pace_delay(Duration::ZERO, 1.001), Duration::ZERO);

        pacer.set_max_fps(None);
        assert_eq!(pacer.max_fps(), None);
        pacer.begin_frame(2.0);
        assert_eq!(pacer.pace_delay(Duration::ZERO, 2.0), Duration::ZERO);
    }

    #[test]
    fn egui_map_request_repaint_callback_paces_immediate_repaints() {
        let ctx = egui::Context::default();
        let seen = Arc::new(Mutex::new(Vec::<Duration>::new()));
        {
            let seen = Arc::clone(&seen);
            ctx.set_request_repaint_callback(move |info| {
                seen.lock().unwrap().push(info.delay);
            });
        }
        let pacer = SharedFramePacer::new(Some(60));
        {
            let pacer = pacer.clone();
            ctx.map_request_repaint_callback(move |mut info| {
                info.delay = pacer.pace_delay(info.delay);
                info
            });
        }

        // Start a frame and request an immediate repaint: delay should be paced near 1/60s.
        pacer.begin_frame();
        ctx.request_repaint();
        let delays = seen.lock().unwrap().clone();
        assert_eq!(delays.len(), 1);
        assert!(
            delays[0] >= Duration::from_millis(10) && delays[0] <= Duration::from_millis(20),
            "expected ~16.67ms paced delay, got {:?}",
            delays[0]
        );
    }
}
