//! Native microphone capture, real-time spectral analysis, and streaming dictation controller
//! backed by Paseo's `dictation_stream_*` WebSocket protocol.

use crate::client::UiCommand;
use crate::protocol::DICTATION_AUDIO_FORMAT;
use base64::Engine as _;
use crossbeam_channel::{Receiver, bounded};
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::process::Child;
#[cfg(not(any(target_os = "macos", windows)))]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// PCM capture sample rate required by Paseo dictation.
pub const SAMPLE_RATE: f32 = 16_000.0;
/// Samples per 40 ms analysis frame (16 kHz * 0.04 s).
const FRAME_SAMPLES: usize = 640;
/// Bytes per 40 ms frame (s16le mono).
const FRAME_BYTES: usize = FRAME_SAMPLES * 2;
/// Frames batched into one daemon WebSocket chunk (~160 ms).
const FRAMES_PER_CHUNK: usize = 4;
/// Number of spectral visualizer bands.
pub const BAND_COUNT: usize = 24;
/// Pre-roll frames buffered before speech onset (~400 ms) so initial syllables are preserved.
const PRE_ROLL_FRAMES: usize = 10;
/// Minimum consecutive speech frames (~160 ms) to treat an utterance as real speech.
const MIN_SPEECH_FRAMES: usize = 4;
/// Silence duration after speech before hands-free dictation auto-commits.
const HANDS_FREE_SILENCE_SECS: f32 = 1.45;
/// Maximum single utterance duration before automatic finalization.
const MAX_UTTERANCE_SECS: f32 = 45.0;
/// Fallback timeout if the daemon does not finalize a finished stream.
const FINALIZE_TIMEOUT_SECS: f32 = 15.0;

static NEXT_DICTATION_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_dictation_id() -> String {
    let n = NEXT_DICTATION_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = jiff::Timestamp::now().as_millisecond().unsigned_abs();
    format!("tpui-vibe-{ts}-{n}")
}

/// Center frequencies (Hz) for the 24-band vocal harmonic analyzer (90 Hz .. 5.4 kHz).
const BAND_FREQS_HZ: [f32; BAND_COUNT] = [
    95.0, 125.0, 160.0, 200.0, 250.0, 310.0, 385.0, 470.0, 575.0, 700.0, 850.0, 1030.0, 1250.0,
    1510.0, 1820.0, 2180.0, 2600.0, 3080.0, 3620.0, 4200.0, 4750.0, 5150.0, 5500.0, 5900.0,
];

/// One 40 ms slice of captured audio plus its real-time spectral metrics.
#[derive(Clone, Debug)]
pub struct AudioFrame {
    pub pcm: Vec<u8>,
    /// Perceptually scaled RMS energy in `0.0..=1.0`.
    pub rms: f32,
    /// Normalized Goertzel sub-band energies in `0.0..=1.0`.
    pub bands: [f32; BAND_COUNT],
}

#[derive(Clone, Debug)]
enum MicEvent {
    BackendReady(String),
    Frame(AudioFrame),
    Unavailable(String),
}

#[cfg(not(any(target_os = "macos", windows)))]
struct BackendSpec {
    label: &'static str,
    program: &'static str,
    args: &'static [&'static str],
}

#[cfg(not(any(target_os = "macos", windows)))]
fn candidate_backends() -> &'static [BackendSpec] {
    #[cfg(target_os = "linux")]
    {
        &[
            BackendSpec {
                label: "PipeWire",
                program: "pw-record",
                args: &["--raw", "--format=s16", "--rate=16000", "--channels=1", "-"],
            },
            BackendSpec {
                label: "PulseAudio",
                program: "parec",
                args: &[
                    "--raw",
                    "--format=s16le",
                    "--rate=16000",
                    "--channels=1",
                    "--latency-msec=40",
                ],
            },
            BackendSpec {
                label: "ALSA",
                program: "arecord",
                args: &["-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"],
            },
            BackendSpec {
                label: "FFmpeg",
                program: "ffmpeg",
                args: &[
                    "-loglevel",
                    "quiet",
                    "-f",
                    "pulse",
                    "-i",
                    "default",
                    "-ac",
                    "1",
                    "-ar",
                    "16000",
                    "-f",
                    "s16le",
                    "pipe:1",
                ],
            },
        ]
    }
    #[cfg(not(target_os = "linux"))]
    {
        &[]
    }
}

/// Measures three seconds of local input without opening a dictation stream.
pub fn test_microphone(ctx: egui::Context) -> Arc<std::sync::OnceLock<Result<f32, String>>> {
    let result = Arc::new(std::sync::OnceLock::new());
    if cfg!(test) {
        let _ = result.set(Err("Microphone capture is disabled in tests.".into()));
        return result;
    }
    let reply = result.clone();
    let worker = std::thread::Builder::new().name("mic-check".into()).spawn(move || {
        let mic = MicCapture::start(None);
        let end = Instant::now() + std::time::Duration::from_secs(3);
        let mut peak: Option<f32> = None;
        let measured = loop {
            match mic.rx.recv_deadline(end) {
                Ok(MicEvent::Frame(frame)) => peak = Some(peak.unwrap_or(0.0).max(frame.rms)),
                Ok(MicEvent::BackendReady(_)) => {}
                Ok(MicEvent::Unavailable(reason)) => break Err(reason),
                Err(_) => break peak.ok_or_else(|| "No audio received. Check the input device and permissions.".to_owned()),
            }
        };
        drop(mic);
        let _ = reply.set(measured);
        ctx.request_repaint();
    });
    if let Err(err) = worker {
        let _ = result.set(Err(err.to_string()));
    }
    result
}

/// The thread that reads the microphone.
struct MicCapture {
    stop: Arc<AtomicBool>,
    /// The program that records, where the thread does not open the device itself.
    child: Arc<Mutex<Option<Child>>>,
    rx: Receiver<MicEvent>,
}

impl MicCapture {
    fn start(ctx: Option<egui::Context>) -> Self {
        #[cfg(test)]
        if ctx.is_some() {
            return tests::open_mic().0;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let (tx, rx) = bounded(64);

        let stop_bg = Arc::clone(&stop);
        let child_bg = Arc::clone(&child_slot);
        let _ = std::thread::Builder::new()
            .name("tpui-vibe-mic".into())
            .spawn(move || {
                run_capture_loop(stop_bg, child_bg, tx, ctx);
            });

        Self {
            stop,
            child: child_slot,
            rx,
        }
    }

    fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for MicCapture {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_capture_loop(
    stop: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    tx: crossbeam_channel::Sender<MicEvent>,
    ctx: Option<egui::Context>,
) {
    if let Err(reason) = capture(&stop, &child_slot, &tx, ctx.as_ref())
        && !stop.load(Ordering::Acquire)
    {
        let _ = tx.try_send(MicEvent::Unavailable(reason));
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    }
}

/// Reads the microphone until `stop`. Fails when it gives no sound at all.
#[cfg(any(target_os = "macos", windows))]
fn capture(
    stop: &AtomicBool,
    _: &Mutex<Option<Child>>,
    tx: &crossbeam_channel::Sender<MicEvent>,
    ctx: Option<&egui::Context>,
) -> Result<(), String> {
    let mut microphone = crate::sound_device::Microphone::open().map_err(|err| err.to_string())?;
    if send_frames(&mut microphone, "System", stop, tx, ctx) {
        Ok(())
    } else {
        Err("no sound came from it".into())
    }
}

/// Reads the microphone until `stop`. Fails when no program here gives any sound.
#[cfg(not(any(target_os = "macos", windows)))]
fn capture(
    stop: &AtomicBool,
    child_slot: &Mutex<Option<Child>>,
    tx: &crossbeam_channel::Sender<MicEvent>,
    ctx: Option<&egui::Context>,
) -> Result<(), String> {
    let mut last_err = String::from("No supported microphone capture tool found");
    for spec in candidate_backends() {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let spawned = Command::new(spec.program)
            .args(spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(err) => {
                last_err = format!("{}: {err}", spec.program);
                continue;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        };
        if let Ok(mut guard) = child_slot.lock() {
            *guard = Some(child);
        }

        let got_any_frame = send_frames(&mut stdout, spec.label, stop, tx, ctx);

        if let Ok(mut guard) = child_slot.lock()
            && let Some(mut c) = guard.take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }

        if got_any_frame || stop.load(Ordering::Acquire) {
            return Ok(());
        }
        last_err = format!("{} exited without audio input", spec.label);
    }
    Err(last_err)
}

/// Sends what the microphone gives until `stop` or its end. Returns whether it gave anything.
fn send_frames(
    reader: &mut impl std::io::Read,
    label: &str,
    stop: &AtomicBool,
    tx: &crossbeam_channel::Sender<MicEvent>,
    ctx: Option<&egui::Context>,
) -> bool {
    let mut buf = vec![0u8; FRAME_BYTES];
    let mut got_any_frame = false;
    while !stop.load(Ordering::Acquire) {
        match read_exact_or_stop(reader, &mut buf, stop) {
            Ok(true) => {
                if !got_any_frame {
                    got_any_frame = true;
                    let _ = tx.try_send(MicEvent::BackendReady(label.to_owned()));
                }
                let _ = tx.try_send(MicEvent::Frame(analyze_pcm16_frame(&buf)));
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
            }
            Ok(false) | Err(_) => break,
        }
    }
    got_any_frame
}

fn read_exact_or_stop(
    reader: &mut impl std::io::Read,
    buf: &mut [u8],
    stop: &AtomicBool,
) -> std::io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        if stop.load(Ordering::Acquire) {
            return Ok(false);
        }
        let n = reader.read(&mut buf[filled..])?;
        if n == 0 {
            return Ok(false);
        }
        filled += n;
    }
    Ok(true)
}

/// Computes normalized RMS, peak, and 24-band Goertzel spectrum from one s16le mono frame.
pub fn analyze_pcm16_frame(pcm: &[u8]) -> AudioFrame {
    let sample_count = pcm.len() / 2;
    if sample_count == 0 {
        return AudioFrame {
            pcm: pcm.to_vec(),
            rms: 0.0,
            bands: [0.0; BAND_COUNT],
        };
    }

    let mut samples = [0.0f32; FRAME_SAMPLES];
    let n = sample_count.min(FRAME_SAMPLES);
    let mut sum_sq = 0.0f32;
    for (i, chunk) in pcm.chunks_exact(2).take(n).enumerate() {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
        // Hann-windowed sample stored for clean spectral bins
        let w = 0.5 * (1.0 - (TAU * i as f32 / (n as f32 - 1.0).max(1.0)).cos());
        samples[i] = s * w;
        sum_sq += s * s;
    }
    let raw_rms = (sum_sq / n as f32).sqrt();
    // Perceptual lift, so that soft speech moves the visualizer too
    let rms = (raw_rms * 5.2).powf(0.72).clamp(0.0, 1.0);

    let mut bands = [0.0f32; BAND_COUNT];
    let inv_n = 1.0 / (n as f32);
    for (b, &freq) in BAND_FREQS_HZ.iter().enumerate() {
        let omega = TAU * freq / SAMPLE_RATE;
        let coeff = 2.0 * omega.cos();
        let mut s1 = 0.0f32;
        let mut s2 = 0.0f32;
        for &x in &samples[..n] {
            let s0 = x + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        let mag = (power.sqrt() * inv_n * 18.0).powf(0.68);
        // Gentle high-frequency tilt compensation for speech formants
        let tilt = 1.0 + (b as f32 / BAND_COUNT as f32) * 0.55;
        bands[b] = (mag * tilt).clamp(0.0, 1.0);
    }

    AudioFrame {
        pcm: pcm.to_vec(),
        rms,
        bands,
    }
}

/// What starts and ends a message in Vibe Mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenMode {
    /// Mic stays armed; speech automatically opens dictation and a pause sends it.
    HandsFree,
    /// Space or a click starts, and the same ends and sends, as does letting go of a held Space.
    /// The microphone is closed in between.
    TapToTalk,
}

impl ListenMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::HandsFree => Self::TapToTalk,
            Self::TapToTalk => Self::HandsFree,
        }
    }
}

/// High-level state of the dictation pipeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DictationPhase {
    Muted,
    Listening,
    Recording,
    Transcribing,
    Error(String),
}

/// Side-effect returned by `DictationController` for `AppState` to execute.
#[derive(Clone, Debug)]
pub enum DictationAction {
    SendCommand(UiCommand),
    FinalTranscript(String),
}

struct ActiveStream {
    id: String,
    acked: bool,
    next_seq: u32,
    sent_any: bool,
    finish_when_acked: bool,
    pending_pcm: Vec<u8>,
    queued_chunks: VecDeque<(u32, String)>,
    speech_frames: usize,
    silence_secs: f32,
    elapsed_secs: f32,
    manual: bool,
    finalizing_since: Option<Instant>,
    finalize_timeout_secs: f32,
}

/// Manages microphone capture, voice activity detection, live visualizer levels, and the
/// Paseo `dictation_stream_*` lifecycle.
pub struct DictationController {
    capture: Option<MicCapture>,
    pub listen_mode: ListenMode,
    /// How loud this app plays right now, from 0 to 1. Speech has to be louder.
    pub playback: f32,
    pub phase: DictationPhase,
    pub backend_name: Option<String>,
    pub partial_text: String,
    /// How many messages were begun, which tells one from the next.
    pub messages: u64,
    /// Smoothed overall vocal energy in `0.0..=1.0`.
    pub energy: f32,
    /// Smoothed 24-band spectrum for radial/ribbon visualizers.
    pub bands: [f32; BAND_COUNT],
    /// Keeps microphone capture warm between utterances (true in Vibe Mode, false for one-shot dictation).
    keep_mic_warm: bool,
    /// Adaptive ambient noise floor estimate (RMS).
    noise_floor: f32,
    /// Rolling pre-roll PCM frames so hands-free speech never loses its first syllables.
    pre_roll: VecDeque<Vec<u8>>,
    stream: Option<ActiveStream>,
    last_poll: Option<Instant>,
}

impl Default for DictationController {
    fn default() -> Self {
        Self::new()
    }
}

impl DictationController {
    pub fn new() -> Self {
        Self {
            capture: None,
            listen_mode: ListenMode::TapToTalk,
            playback: 0.0,
            phase: DictationPhase::Muted,
            backend_name: None,
            partial_text: String::new(),
            messages: 0,
            energy: 0.0,
            bands: [0.0; BAND_COUNT],
            keep_mic_warm: false,
            noise_floor: 0.04,
            pre_roll: VecDeque::with_capacity(PRE_ROLL_FRAMES),
            stream: None,
            last_poll: None,
        }
    }

    /// Whether the microphone or a dictation stream is currently active.
    pub fn is_active(&self) -> bool {
        self.capture.is_some()
            || self.stream.is_some()
            || matches!(
                self.phase,
                DictationPhase::Listening
                    | DictationPhase::Recording
                    | DictationPhase::Transcribing
            )
    }

    pub fn stream_id(&self) -> Option<&str> {
        self.stream.as_ref().map(|stream| stream.id.as_str())
    }

    pub fn is_recording(&self) -> bool {
        self.phase == DictationPhase::Recording
    }

    pub fn is_transcribing(&self) -> bool {
        self.phase == DictationPhase::Transcribing
    }

    /// Starts continuous microphone capture (used by Vibe Mode).
    pub fn start_mic(&mut self, ctx: Option<egui::Context>) {
        self.keep_mic_warm = true;
        if self.capture.is_some() {
            if matches!(self.phase, DictationPhase::Muted | DictationPhase::Error(_)) {
                self.phase = DictationPhase::Listening;
            }
            return;
        }
        self.pre_roll.clear();
        self.partial_text.clear();
        self.phase = DictationPhase::Listening;
        self.last_poll = Some(Instant::now());
        self.capture = Some(MicCapture::start(ctx));
    }

    /// Starts one-shot manual dictation for regular composer input.
    /// Releases the microphone automatically once transcription finishes or cancels.
    pub fn start_one_shot(&mut self, ctx: Option<egui::Context>, connected: bool) -> Vec<DictationAction> {
        if !connected {
            return Vec::new();
        }
        self.keep_mic_warm = false;
        self.pre_roll.clear();
        self.partial_text.clear();
        self.last_poll = Some(Instant::now());
        if self.capture.is_none() {
            self.capture = Some(MicCapture::start(ctx));
        }
        if self.stream.is_some() {
            return Vec::new();
        }
        self.begin_recording(true)
    }

    /// Stops microphone capture and cancels any active dictation stream.
    pub fn stop_all(&mut self) -> Vec<DictationAction> {
        self.keep_mic_warm = false;
        let mut actions = Vec::new();
        if let Some(stream) = self.stream.take() {
            actions.push(DictationAction::SendCommand(
                UiCommand::DictationStreamCancel {
                    dictation_id: stream.id,
                },
            ));
        }
        if let Some(cap) = self.capture.take() {
            cap.shutdown();
        }
        self.pre_roll.clear();
        self.partial_text.clear();
        self.energy = 0.0;
        self.bands = [0.0; BAND_COUNT];
        self.last_poll = None;
        self.phase = DictationPhase::Muted;
        actions
    }

    /// Releases mic unless `keep_mic_warm`.
    fn finish_session_state(&mut self) {
        if self.keep_mic_warm && self.capture.is_some() {
            self.phase = DictationPhase::Listening;
        } else {
            if let Some(cap) = self.capture.take() {
                cap.shutdown();
            }
            self.pre_roll.clear();
            self.energy = 0.0;
            self.bands = [0.0; BAND_COUNT];
            self.last_poll = None;
            self.phase = DictationPhase::Muted;
        }
    }

    /// Toggles the message or microphone according to mode.
    pub fn toggle_primary_action(&mut self, ctx: Option<egui::Context>, connected: bool) -> Vec<DictationAction> {
        match self.phase {
            DictationPhase::Recording => self.finish_recording(),
            DictationPhase::Transcribing => Vec::new(),
            DictationPhase::Muted | DictationPhase::Error(_) => {
                if self.listen_mode == ListenMode::TapToTalk {
                    self.start_one_shot(ctx, connected)
                } else {
                    self.start_mic(ctx);
                    Vec::new()
                }
            }
            DictationPhase::Listening => match self.listen_mode {
                ListenMode::TapToTalk => {
                    if connected {
                        self.begin_recording(true)
                    } else {
                        Vec::new()
                    }
                }
                ListenMode::HandsFree => {
                    // Space toggles mute while hands-free is armed.
                    self.mute()
                }
            },
        }
    }

    pub fn mute(&mut self) -> Vec<DictationAction> {
        let mut actions = self.cancel_current();
        if let Some(cap) = self.capture.take() {
            cap.shutdown();
        }
        self.pre_roll.clear();
        self.phase = DictationPhase::Muted;
        actions.shrink_to_fit();
        actions
    }

    pub fn cancel_current(&mut self) -> Vec<DictationAction> {
        let mut actions = Vec::new();
        if let Some(stream) = self.stream.take() {
            actions.push(DictationAction::SendCommand(
                UiCommand::DictationStreamCancel {
                    dictation_id: stream.id,
                },
            ));
        }
        self.partial_text.clear();
        if !matches!(self.phase, DictationPhase::Error(_)) {
            self.finish_session_state();
        }
        actions
    }

    pub fn finish_recording(&mut self) -> Vec<DictationAction> {
        let mut actions = Vec::new();
        let Some(stream) = self.stream.as_mut() else {
            return actions;
        };
        if self.phase != DictationPhase::Recording {
            return actions;
        }
        // Flush remaining PCM as the final chunk before finishing.
        if !stream.pending_pcm.is_empty() {
            let chunk_bytes = std::mem::take(&mut stream.pending_pcm);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&chunk_bytes);
            let seq = stream.next_seq;
            stream.next_seq += 1;
            if stream.acked {
                stream.sent_any = true;
                actions.push(DictationAction::SendCommand(
                    UiCommand::DictationStreamChunk {
                        dictation_id: stream.id.clone(),
                        seq,
                        audio_base64: encoded,
                        format: DICTATION_AUDIO_FORMAT.to_owned(),
                    },
                ));
            } else {
                stream.queued_chunks.push_back((seq, encoded));
            }
        }

        if stream.next_seq == 0 {
            // Cancel empty captures without finishing the stream.
            let id = stream.id.clone();
            self.stream = None;
            self.partial_text.clear();
            self.finish_session_state();
            actions.push(DictationAction::SendCommand(
                UiCommand::DictationStreamCancel { dictation_id: id },
            ));
            return actions;
        }

        self.phase = DictationPhase::Transcribing;
        stream.finalizing_since = Some(Instant::now());
        if stream.acked {
            let final_seq = stream.next_seq - 1;
            actions.push(DictationAction::SendCommand(
                UiCommand::DictationStreamFinish {
                    dictation_id: stream.id.clone(),
                    final_seq,
                },
            ));
        } else {
            stream.finish_when_acked = true;
        }
        actions
    }

    fn begin_recording(&mut self, manual: bool) -> Vec<DictationAction> {
        let id = next_dictation_id();
        let mut pending_pcm = Vec::with_capacity(FRAME_BYTES * (PRE_ROLL_FRAMES + 2));
        if !manual {
            for frame in self.pre_roll.drain(..) {
                pending_pcm.extend_from_slice(&frame);
            }
        } else {
            self.pre_roll.clear();
        }
        self.partial_text.clear();
        self.messages += 1;
        self.phase = DictationPhase::Recording;
        self.stream = Some(ActiveStream {
            id: id.clone(),
            acked: false,
            next_seq: 0,
            sent_any: false,
            finish_when_acked: false,
            pending_pcm,
            queued_chunks: VecDeque::new(),
            speech_frames: usize::from(!manual),
            silence_secs: 0.0,
            elapsed_secs: 0.0,
            manual,
            finalizing_since: None,
            finalize_timeout_secs: FINALIZE_TIMEOUT_SECS,
        });
        vec![DictationAction::SendCommand(
            UiCommand::DictationStreamStart {
                dictation_id: id,
                format: DICTATION_AUDIO_FORMAT.to_owned(),
            },
        )]
    }

    /// Polls mic frames using internal elapsed time, advancing smoothing/VAD.
    pub fn poll_now(&mut self, connected: bool) -> Vec<DictationAction> {
        if !self.is_active() {
            return Vec::new();
        }
        let now = Instant::now();
        let dt = self
            .last_poll
            .map_or(1.0 / 60.0, |prev| now.saturating_duration_since(prev).as_secs_f32())
            .clamp(0.001, 0.1);
        self.last_poll = Some(now);
        self.poll(dt, connected)
    }

    /// Polls mic frames, advances smoothing/VAD, and emits daemon commands.
    pub fn poll(&mut self, dt: f32, connected: bool) -> Vec<DictationAction> {
        let mut actions = Vec::new();
        let mut events = Vec::new();
        if let Some(ref cap) = self.capture {
            while let Ok(ev) = cap.rx.try_recv() {
                events.push(ev);
            }
        }

        let mut received_frame = false;
        for ev in events {
            match ev {
                MicEvent::BackendReady(name) => {
                    self.backend_name = Some(name);
                }
                MicEvent::Unavailable(reason) => {
                    if let Some(cap) = self.capture.take() {
                        cap.shutdown();
                    }
                    actions.extend(self.cancel_current());
                    self.phase = DictationPhase::Error(format!("Microphone unavailable ({reason})"));
                }
                MicEvent::Frame(frame) => {
                    received_frame = true;
                    actions.extend(self.ingest_frame(frame, connected));
                }
            }
        }

        // Smooth decay between mic frames so visuals glide at 60/120 fps.
        if !received_frame {
            let decay = (-dt * 7.5).exp();
            self.energy *= decay;
            for band in &mut self.bands {
                *band *= decay;
            }
        }

        // Safety timeout if daemon never replies to finish.
        if self.phase == DictationPhase::Transcribing
            && let Some(ref stream) = self.stream
            && let Some(since) = stream.finalizing_since
            && since.elapsed().as_secs_f32() > stream.finalize_timeout_secs
        {
            let fallback = self.partial_text.trim().to_owned();
            let id = stream.id.clone();
            self.stream = None;
            self.partial_text.clear();
            self.finish_session_state();
            actions.push(DictationAction::SendCommand(
                UiCommand::DictationStreamCancel { dictation_id: id },
            ));
            if !fallback.is_empty() {
                actions.push(DictationAction::FinalTranscript(fallback));
            }
        }

        actions
    }

    /// Feeds one analyzed audio frame into the visualizer and VAD state machine.
    pub fn ingest_frame(&mut self, frame: AudioFrame, connected: bool) -> Vec<DictationAction> {
        let mut actions = Vec::new();

        // Fast attack, smooth release.
        let alpha = if frame.rms > self.energy { 0.55 } else { 0.24 };
        self.energy += (frame.rms - self.energy) * alpha;
        for (dst, &src) in self.bands.iter_mut().zip(frame.bands.iter()) {
            let a = if src > *dst { 0.62 } else { 0.26 };
            *dst += (src - *dst) * a;
        }

        let frame_dt = FRAME_SAMPLES as f32 / SAMPLE_RATE;
        // The speech threshold follows the noise floor of the room.
        // The music goes on meanwhile, and must not pass for speech either way.
        let music = self.playback * 0.5;
        let speech_start_thresh = (self.noise_floor * 2.5 + 0.095).clamp(0.11, 0.38) + music;
        let speech_keep_thresh = (self.noise_floor * 1.9 + 0.065).clamp(0.08, 0.28) + music;

        match self.phase {
            DictationPhase::Listening => {
                // Track ambient noise floor slowly when quiet.
                if frame.rms < speech_start_thresh {
                    self.noise_floor = self.noise_floor * 0.96 + frame.rms * 0.04;
                }
                if self.pre_roll.len() >= PRE_ROLL_FRAMES {
                    self.pre_roll.pop_front();
                }
                self.pre_roll.push_back(frame.pcm);

                if connected
                    && self.listen_mode == ListenMode::HandsFree
                    && frame.rms >= speech_start_thresh
                {
                    actions.extend(self.begin_recording(false));
                }
            }
            DictationPhase::Recording => {
                let mut should_finish = false;
                let mut should_cancel = false;
                if let Some(stream) = self.stream.as_mut() {
                    stream.elapsed_secs += frame_dt;
                    stream.pending_pcm.extend_from_slice(&frame.pcm);

                    let is_speech = frame.rms >= speech_keep_thresh;
                    if is_speech {
                        stream.speech_frames += 1;
                        stream.silence_secs = 0.0;
                    } else {
                        stream.silence_secs += frame_dt;
                    }

                    // Emit a chunk per ~160 ms of buffered PCM.
                    let chunk_target = FRAME_BYTES * FRAMES_PER_CHUNK;
                    while stream.pending_pcm.len() >= chunk_target {
                        let chunk: Vec<u8> = stream.pending_pcm.drain(..chunk_target).collect();
                        let encoded = base64::engine::general_purpose::STANDARD.encode(&chunk);
                        let seq = stream.next_seq;
                        stream.next_seq += 1;
                        if stream.acked {
                            stream.sent_any = true;
                            actions.push(DictationAction::SendCommand(
                                UiCommand::DictationStreamChunk {
                                    dictation_id: stream.id.clone(),
                                    seq,
                                    audio_base64: encoded,
                                    format: DICTATION_AUDIO_FORMAT.to_owned(),
                                },
                            ));
                        } else {
                            stream.queued_chunks.push_back((seq, encoded));
                        }
                    }

                    if !stream.manual {
                        if stream.silence_secs >= HANDS_FREE_SILENCE_SECS {
                            if stream.speech_frames >= MIN_SPEECH_FRAMES
                                || !self.partial_text.trim().is_empty()
                            {
                                should_finish = true;
                            } else {
                                should_cancel = true;
                            }
                        } else if stream.elapsed_secs >= MAX_UTTERANCE_SECS {
                            should_finish = true;
                        }
                    } else if stream.elapsed_secs >= MAX_UTTERANCE_SECS {
                        should_finish = true;
                    }
                }
                if should_cancel {
                    actions.extend(self.cancel_current());
                } else if should_finish {
                    actions.extend(self.finish_recording());
                }
            }
            DictationPhase::Muted | DictationPhase::Transcribing | DictationPhase::Error(_) => {}
        }

        actions
    }

    pub fn on_ack(&mut self, dictation_id: &str, _ack_seq: i64) -> Vec<DictationAction> {
        let mut actions = Vec::new();
        let Some(stream) = self.stream.as_mut() else {
            return actions;
        };
        if stream.id != dictation_id {
            return actions;
        }
        if !stream.acked {
            stream.acked = true;
            while let Some((seq, encoded)) = stream.queued_chunks.pop_front() {
                stream.sent_any = true;
                actions.push(DictationAction::SendCommand(
                    UiCommand::DictationStreamChunk {
                        dictation_id: stream.id.clone(),
                        seq,
                        audio_base64: encoded,
                        format: DICTATION_AUDIO_FORMAT.to_owned(),
                    },
                ));
            }
            if stream.finish_when_acked && stream.next_seq > 0 {
                stream.finish_when_acked = false;
                let final_seq = stream.next_seq - 1;
                actions.push(DictationAction::SendCommand(
                    UiCommand::DictationStreamFinish {
                        dictation_id: stream.id.clone(),
                        final_seq,
                    },
                ));
            }
        }
        actions
    }

    pub fn on_finish_accepted(&mut self, dictation_id: &str, timeout_ms: u64) {
        if let Some(stream) = self.stream.as_mut()
            && stream.id == dictation_id
        {
            stream.finalize_timeout_secs = ((timeout_ms as f32) / 1000.0 + 3.0).clamp(5.0, 300.0);
        }
    }

    pub fn on_partial(&mut self, dictation_id: &str, text: String) {
        if self.stream.as_ref().is_some_and(|s| s.id == dictation_id) {
            self.partial_text = text;
        }
    }

    pub fn on_final(&mut self, dictation_id: &str, text: String) -> Option<DictationAction> {
        let matches = self.stream.as_ref().is_some_and(|s| s.id == dictation_id);
        if !matches {
            return None;
        }
        self.stream = None;
        self.partial_text.clear();
        self.finish_session_state();
        let trimmed = text.trim().to_owned();
        (!trimmed.is_empty()).then_some(DictationAction::FinalTranscript(trimmed))
    }

    pub fn on_error(&mut self, dictation_id: &str, error: String, retryable: bool) {
        let matches = self.stream.as_ref().is_some_and(|s| s.id == dictation_id);
        if !matches {
            return;
        }
        self.stream = None;
        self.partial_text.clear();
        if retryable && self.keep_mic_warm && self.capture.is_some() && self.listen_mode == ListenMode::HandsFree {
            // Brief retryable glitch (e.g., empty audio segment): return to listening quietly.
            self.phase = DictationPhase::Listening;
        } else {
            // Close mic until user retries.
            self.keep_mic_warm = false;
            self.finish_session_state();
            self.phase = DictationPhase::Error(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_frame(amplitude: f32, freq_hz: f32) -> AudioFrame {
        let mut pcm = Vec::with_capacity(FRAME_BYTES);
        for i in 0..FRAME_SAMPLES {
            let t = i as f32 / SAMPLE_RATE;
            let s = ((t * freq_hz * TAU).sin() * amplitude * 32767.0)
                .clamp(-32768.0, 32767.0) as i16;
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        analyze_pcm16_frame(&pcm)
    }

    #[test]
    fn spectral_analyzer_detects_energy_and_frequency_band() {
        let silent = synthetic_frame(0.0, 440.0);
        assert!(silent.rms < 0.001);
        assert!(silent.bands.iter().all(|&b| b < 0.001));

        let tone = synthetic_frame(0.35, 1000.0);
        assert!(tone.rms > 0.3);
        let peak_band = tone
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(idx, _)| idx)
            .unwrap();
        // Band 11 is 1030 Hz.
        assert!((peak_band as isize - 11).abs() <= 1, "peak band was {peak_band}");
    }

    #[test]
    fn hands_free_vad_starts_streams_and_finalizes_after_silence() {
        let mut ctrl = DictationController::new();
        ctrl.listen_mode = ListenMode::HandsFree;
        ctrl.phase = DictationPhase::Listening;

        // Ambient quiet frames build pre-roll without triggering recording.
        for _ in 0..5 {
            let acts = ctrl.ingest_frame(synthetic_frame(0.002, 200.0), true);
            assert!(acts.is_empty());
            assert_eq!(ctrl.phase, DictationPhase::Listening);
        }

        // Loud speech frame triggers DictationStreamStart.
        let acts = ctrl.ingest_frame(synthetic_frame(0.35, 440.0), true);
        assert_eq!(ctrl.phase, DictationPhase::Recording);
        let dict_id = match acts.first() {
            Some(DictationAction::SendCommand(UiCommand::DictationStreamStart {
                dictation_id,
                ..
            })) => dictation_id.clone(),
            other => panic!("expected DictationStreamStart, got {other:?}"),
        };

        // Feed more speech before ack. Chunks should queue until acked.
        for _ in 0..6 {
            let acts = ctrl.ingest_frame(synthetic_frame(0.35, 440.0), true);
            assert!(acts.is_empty());
        }

        // Ack flushes queued chunks in sequence order.
        let flushed = ctrl.on_ack(&dict_id, -1);
        assert!(!flushed.is_empty());
        assert!(matches!(
            flushed.first(),
            Some(DictationAction::SendCommand(UiCommand::DictationStreamChunk { seq: 0, .. }))
        ));

        ctrl.on_partial(&dict_id, "refactor the renderer".to_owned());
        assert_eq!(ctrl.partial_text, "refactor the renderer");

        // Feed silence past HANDS_FREE_SILENCE_SECS (~40 frames = 1.6s).
        let mut saw_finish = false;
        for _ in 0..42 {
            let acts = ctrl.ingest_frame(synthetic_frame(0.001, 200.0), true);
            if acts.iter().any(|a| {
                matches!(
                    a,
                    DictationAction::SendCommand(UiCommand::DictationStreamFinish { .. })
                )
            }) {
                saw_finish = true;
                break;
            }
        }
        assert!(saw_finish);
        assert_eq!(ctrl.phase, DictationPhase::Transcribing);

        // Final transcript clears stream and emits FinalTranscript.
        let final_act = ctrl.on_final(&dict_id, "  refactor the renderer  ".to_owned());
        assert!(matches!(
            final_act,
            Some(DictationAction::FinalTranscript(ref s)) if s == "refactor the renderer"
        ));
    }

    #[test]
    fn music_from_the_loudspeakers_does_not_start_a_message() {
        let mut ctrl = DictationController::new();
        ctrl.listen_mode = ListenMode::HandsFree;
        ctrl.phase = DictationPhase::Listening;
        let heard = synthetic_frame(0.05, 440.0);
        assert!(heard.rms > 0.11 && heard.rms < 0.5, "{}", heard.rms);
        ctrl.playback = 0.8;
        assert!(ctrl.ingest_frame(heard.clone(), true).is_empty());
        ctrl.playback = 0.0;
        assert!(!ctrl.ingest_frame(heard, true).is_empty());
    }

    #[test]
    fn music_from_the_loudspeakers_does_not_keep_a_message_open() {
        let heard = synthetic_frame(0.05, 440.0);
        let is_open = |playback| {
            let mut ctrl = DictationController::new();
            ctrl.listen_mode = ListenMode::HandsFree;
            ctrl.phase = DictationPhase::Listening;
            ctrl.playback = playback;
            for _ in 0..8 {
                let _ = ctrl.ingest_frame(synthetic_frame(0.6, 440.0), true);
            }
            assert!(ctrl.is_recording());
            for _ in 0..42 {
                let _ = ctrl.ingest_frame(heard.clone(), true);
            }
            ctrl.is_recording()
        };
        assert!(is_open(0.0), "a voice as loud as that keeps it open");
        assert!(!is_open(0.6));
    }

    /// An open microphone without a recorder behind it, and what tells it to stop.
    pub(super) fn open_mic() -> (MicCapture, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        (MicCapture { stop: Arc::clone(&stop), child: Arc::default(), rx: bounded(1).1 }, stop)
    }

    #[test]
    fn a_lasting_error_closes_the_microphone_in_hands_free_mode_too() {
        let mut ctrl = DictationController::new();
        ctrl.listen_mode = ListenMode::HandsFree;
        for (retryable, closes) in [(true, false), (false, true)] {
            let (mic, stopped) = open_mic();
            (ctrl.capture, ctrl.keep_mic_warm) = (Some(mic), true);
            let _ = ctrl.begin_recording(false);
            let id = ctrl.stream.as_ref().unwrap().id.clone();
            ctrl.on_error(&id, "no".to_owned(), retryable);
            assert_eq!(stopped.load(Ordering::Acquire), closes);
            assert_eq!(ctrl.capture.is_none(), closes);
        }
        assert_eq!(ctrl.phase, DictationPhase::Error("no".to_owned()));
    }

    #[test]
    fn entering_or_leaving_vibe_mode_while_recording_closes_the_microphone_and_delivers_nothing() {
        use crate::client::{DaemonClientHandle, DaemonEvent};
        for leaves in [false, true] {
            let ctx = egui::Context::default();
            let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
            let (events, event_rx) = crossbeam_channel::unbounded();
            let mut state = crate::state::AppState::new(
                "ws://127.0.0.1:1/ws".to_owned(),
                None,
                crate::theme::ThemeKind::PaseoDark,
                fastframe_text::detect(),
                Some(DaemonClientHandle { cmd_tx, event_rx }),
                crate::config::AppConfig::default(),
            );
            state.selected_agent_id = Some("a".to_owned());
            if leaves {
                state.enter_vibe_mode(&ctx);
            }
            let (mic, stopped) = open_mic();
            state.dictation.capture = Some(mic);
            state.dictation.keep_mic_warm = leaves;
            let _ = state.dictation.begin_recording(true);
            let id = state.dictation.stream.as_ref().unwrap().id.clone();
            while sent.try_recv().is_ok() {}

            state.toggle_vibe_mode(&ctx);
            assert!(stopped.load(Ordering::Acquire) && !state.dictation.is_active());
            // The daemon had already finished it.
            events.send(DaemonEvent::DictationFinal { dictation_id: id.clone(), text: "late".to_owned() }).unwrap();
            state.drain_daemon_events(&ctx);
            assert_eq!(state.composer_text, "");
            let sent: Vec<UiCommand> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
            let canceled = |c: &&UiCommand| matches!(c, UiCommand::DictationStreamCancel { dictation_id } if *dictation_id == id);
            assert_eq!(sent.iter().filter(canceled).count(), 1);
            assert!(!sent.iter().any(|c| matches!(c, UiCommand::SendMessage { .. })));
        }
    }

    #[test]
    fn one_shot_dictation_mutes_after_final_or_cancel() {
        let mut ctrl = DictationController::new();
        // Simulate one-shot manual recording without an OS capture process.
        ctrl.keep_mic_warm = false;
        let start = ctrl.begin_recording(true);
        let dict_id = match start.first() {
            Some(DictationAction::SendCommand(UiCommand::DictationStreamStart {
                dictation_id,
                ..
            })) => dictation_id.clone(),
            other => panic!("expected start, got {other:?}"),
        };
        assert!(ctrl.is_active());
        assert!(ctrl.is_recording());

        let _ = ctrl.on_ack(&dict_id, -1);
        for _ in 0..4 {
            let _ = ctrl.ingest_frame(synthetic_frame(0.3, 440.0), true);
        }
        let finish = ctrl.finish_recording();
        assert!(finish.iter().any(|a| matches!(
            a,
            DictationAction::SendCommand(UiCommand::DictationStreamFinish { .. })
        )));
        assert!(ctrl.is_transcribing());

        let out = ctrl.on_final(&dict_id, "add tests".to_owned());
        assert!(matches!(
            out,
            Some(DictationAction::FinalTranscript(ref s)) if s == "add tests"
        ));
        assert!(!ctrl.is_active());
        assert_eq!(ctrl.phase, DictationPhase::Muted);
    }
}
