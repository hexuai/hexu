//! Plays the [`Band`]: a small synthesizer, and a thread that hands its sound to the system's player.

use crate::band::{Band, Load, Mood, Note, Score, SoundStyle, Touch, hz};
use std::f32::consts::{FRAC_PI_4, TAU};
use std::io::Write as _;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const RATE: usize = 48_000;
const DT: f32 = 1.0 / RATE as f32;
/// Frames made at a time, 10 ms.
const BLOCK: usize = 480;
/// Seconds of sound the player gets in advance.
const AHEAD: f64 = 0.12;
/// Behind by more seconds than this, the music leaves out what it missed.
const MAX_LATE: f64 = 0.25;
const MAX_VOICES: usize = 96;
/// A player that ends sooner cannot play this, and the next one is tried.
const PLAYS: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------
// Synthesizer
// ---------------------------------------------------------------------------

/// `turns` is the phase from 0 to 1.
fn sine(turns: f32) -> f32 {
    ((turns - turns.floor()) * TAU).sin()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    Note(Touch),
    /// A note of the chord below everything.
    Pad(SoundStyle),
    Pedal,
    Felt,
    Pulse,
    Swell,
    Chank,
    Bass,
    Rim,
    Steelpan,
    Shaker,
}

struct Voice {
    tone: Tone,
    hz: f32,
    left: f32,
    right: f32,
    /// How much of it echoes.
    wet: f32,
    /// Frames until it starts.
    wait: usize,
    age: usize,
    release: Option<usize>,
    /// Frames it lasts.
    life: usize,
    phase: f32,
    second: f32,
    /// Two levels that fall with every frame, and by how much.
    slow: f32,
    fast: f32,
    slow_fall: f32,
    fast_fall: f32,
}

impl Voice {
    fn new(tone: Tone, hz: f32, gain: f32, pan: f32, wait: usize, seconds: f32) -> Self {
        // Seconds to fall to a third, for the body and for the attack of the sound.
        let (slow, fast, wet) = match tone {
            Tone::Note(Touch::Look) => (0.42, 0.10, 0.55),
            Tone::Note(Touch::Edit) => (0.34, 0.045, 0.35),
            Tone::Note(Touch::Run) => (0.16, 0.022, 0.12),
            Tone::Note(Touch::Write) => (0.30, 0.20, 0.45),
            Tone::Note(Touch::Think) => (1.0, 0.5, 0.7),
            Tone::Note(Touch::Start) => (0.40, 0.08, 0.45),
            Tone::Note(Touch::Ask) => (0.60, 0.25, 0.5),
            Tone::Note(Touch::Done) => (0.75, 0.10, 0.6),
            Tone::Note(Touch::Fail) => (0.28, 0.16, 0.3),
            Tone::Pad(_) => (1.0, 1.0, 0.4),
            Tone::Felt => (0.85, 0.08, 0.52),
            Tone::Pedal => (0.32, 0.022, 0.10),
            Tone::Pulse => (0.21, 0.06, 0.44),
            Tone::Swell => (1.25, 0.13, 0.48),
            Tone::Chank => (0.050, 0.016, 0.25),
            Tone::Bass => (0.48, 0.10, 0.09),
            Tone::Rim => (0.038, 0.008, 0.26),
            Tone::Steelpan => (0.38, 0.075, 0.32),
            Tone::Shaker => (0.025, 0.012, 0.06),
        };
        let angle = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        Self {
            tone,
            hz,
            left: gain * angle.cos(),
            right: gain * angle.sin(),
            wet,
            wait,
            age: 0,
            release: None,
            life: (seconds * RATE as f32) as usize,
            phase: 0.0,
            second: 0.0,
            slow: 1.0,
            fast: 1.0,
            slow_fall: (-DT / slow).exp(),
            fast_fall: (-DT / fast).exp(),
        }
    }

    fn next(&mut self) -> f32 {
        let t = self.age as f32 * DT;
        let left = (self.life - self.age) as f32 * DT;
        self.age += 1;
        self.slow *= self.slow_fall;
        self.fast *= self.fast_fall;
        let rise = |seconds: f32| (t / seconds).min(1.0);
        // The ratio of the second oscillator, how far the pitch is off, and the sound.
        let (ratio, bend, out) = match self.tone {
            Tone::Note(Touch::Look) => {
                let body = sine(self.phase + 0.26 * self.fast * sine(self.second));
                (3.5, 1.0, body * self.slow * rise(0.004) * 0.8)
            }
            Tone::Note(Touch::Edit | Touch::Start) => {
                let body = sine(self.phase) * self.slow + 0.34 * sine(self.second) * self.fast;
                (5.4, 1.0, body * rise(0.003))
            }
            Tone::Note(Touch::Run) => {
                let body = sine(self.phase) + 0.35 * sine(self.second);
                (2.0, 1.0 + 0.9 * self.fast, body * self.slow * rise(0.003) * 1.1)
            }
            Tone::Note(Touch::Write) => {
                let vibrato = 1.0 + 0.004 * sine(5.1 * t) * rise(0.3);
                let body = sine(self.phase) + 0.15 * sine(self.second);
                (2.0, vibrato, body * self.slow * rise(0.05) * 0.6)
            }
            Tone::Note(Touch::Think) => {
                let swell = rise(0.5) * (left / 0.7).min(1.0);
                (1.005, 1.0, (sine(self.phase) + sine(self.second)) * swell * swell * 0.3)
            }
            Tone::Note(Touch::Ask) => {
                let body = sine(self.phase + 0.12 * self.fast * sine(self.second));
                (2.0, 1.0, body * self.slow * rise(0.012))
            }
            Tone::Note(Touch::Done) => {
                let body = sine(self.phase + 0.10 * self.fast * sine(self.second));
                (3.0, 1.0, body * self.slow * rise(0.005))
            }
            Tone::Note(Touch::Fail) => {
                let body = sine(self.phase + 0.30 * self.fast * sine(self.second));
                (1.41, 1.0, body * self.slow * rise(0.01) * 0.9)
            }
            Tone::Pad(SoundStyle::Orbit) => {
                let swell = rise(1.15) * (left / 2.6).min(1.0);
                let bow = 0.76 + 0.24 * sine(0.19 * t + self.hz * 0.013);
                let pipes = sine(self.phase) + 0.34 * sine(self.phase * 2.0) + 0.16 * sine(self.phase * 3.0);
                let strings = sine(self.second + 0.04 * sine(t * 4.6)) + 0.19 * sine(4.0 * self.second);
                (1.002, 1.0, (pipes * 0.61 + strings * 0.42 * bow) * swell)
            }
            Tone::Pad(SoundStyle::Focus) => {
                let swell = rise(2.5) * (left / 2.6).min(1.0);
                (1.0016, 1.0, (sine(self.phase) + sine(self.second)) * swell * 0.39)
            }
            Tone::Pad(SoundStyle::Classic | SoundStyle::Drive | SoundStyle::Reggae) => {
                let swell = rise(2.2) * (left / 3.0).min(1.0);
                let warm = |phase: f32| sine(phase) + 0.18 * sine(2.0 * phase) + 0.07 * sine(3.0 * phase);
                (1.0035, 1.0, (warm(self.phase) + warm(self.second)) * 0.5 * swell)
            }
            Tone::Felt => {
                let hammer = sine(self.second) * 0.18 * self.fast;
                (2.008, 1.0, (sine(self.phase) + hammer) * self.slow * rise(0.065))
            }
            Tone::Pulse => {
                let body = sine(self.phase + 0.17 * sine(self.second) * self.fast);
                (2.0, 1.0, body * self.slow * rise(0.009))
            }
            Tone::Pedal => {
                let bass = sine(self.phase) + 0.24 * sine(self.second);
                (2.0, 1.0 + 0.48 * self.fast, bass * self.slow * rise(0.006))
            }
            Tone::Swell => {
                let bloom = sine(self.phase) + 0.36 * sine(self.second) + 0.12 * sine(self.phase * 3.0);
                (2.003, 1.0 + 0.08 * self.fast, bloom * self.slow * rise(0.16))
            }
            Tone::Chank => {
                let string = sine(self.phase + 0.21 * self.fast * sine(self.second));
                (3.006, 1.0, (string + 0.42 * sine(self.phase * 2.0)) * rise(0.002) * self.slow)
            }
            Tone::Bass => {
                let body = sine(self.phase) + 0.38 * sine(self.second) + 0.13 * sine(self.phase * 3.0) * self.fast;
                (2.0, 1.0 + 0.018 * self.fast, body * rise(0.011) * self.slow)
            }
            Tone::Rim => {
                let click = sine(self.phase + 0.51 * self.fast * sine(self.second));
                (3.73, 1.0, click * rise(0.001) * self.slow)
            }
            Tone::Steelpan => {
                // A short, inharmonic mallet strike above the tuned octave and twelfth.
                let body = 0.80 * sine(self.phase) + 0.47 * sine(self.second) * self.slow;
                let ring = 0.32 * sine(3.01 * self.hz * t) + 0.19 * sine(4.47 * self.hz * t);
                let strike = ring + 0.14 * sine(6.22 * self.hz * t);
                (2.006, 1.0 + 0.012 * self.fast, rise(0.002) * (body * self.slow + strike * self.fast))
            }
            Tone::Shaker => {
                let grain = sine(self.phase + 2.2 * sine(self.second));
                (1.413, 1.0, grain * rise(0.004) * self.slow)
            }
        };
        let step = self.hz * bend * DT;
        self.phase = (self.phase + step).fract();
        self.second = (self.second + step * ratio).fract();
        let fade = self.release.map_or(1.0, |end| end.saturating_sub(self.age) as f32 * DT);
        out * (left / 0.03).min(1.0) * fade
    }
}

/// Four delay lines that feed each other.
struct Hall {
    lines: [Vec<f32>; 4],
    at: [usize; 4],
    dull: [f32; 4],
}

impl Hall {
    fn new() -> Self {
        Self {
            lines: [1933, 2467, 3181, 3697].map(|len| vec![0.0; len]),
            at: [0; 4],
            dull: [0.0; 4],
        }
    }

    fn next(&mut self, left: f32, right: f32) -> (f32, f32) {
        const KEEP: f32 = 0.80;
        let mut out = [0.0; 4];
        for i in 0..4 {
            self.dull[i] += (self.lines[i][self.at[i]] - self.dull[i]) * 0.38;
            out[i] = self.dull[i];
        }
        let half = out.iter().sum::<f32>() * 0.5;
        for i in 0..4 {
            let dry = if i % 2 == 0 { left } else { right };
            self.lines[i][self.at[i]] = dry * 0.5 + (half - out[i]) * KEEP;
            self.at[i] = (self.at[i] + 1) % self.lines[i].len();
        }
        (out[0] + out[2] * 0.7, out[1] + out[3] * 0.7)
    }
}

/// An echo that goes from side to side.
struct Echo {
    left: Vec<f32>,
    right: Vec<f32>,
    at: usize,
}

impl Echo {
    fn new(seconds: f64) -> Self {
        let len = ((seconds * RATE as f64) as usize).max(1);
        Self { left: vec![0.0; len], right: vec![0.0; len], at: 0 }
    }

    fn next(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = (self.left[self.at], self.right[self.at]);
        self.left[self.at] = left + r * 0.36;
        self.right[self.at] = right + l * 0.36;
        self.at = (self.at + 1) % self.left.len();
        (l, r)
    }
}

/// Merge unisons on each grid step. Questions and failures get the first voices.
fn arrange(notes: &mut Vec<Note>, style: SoundStyle) {
    if notes.len() < 2 {
        return;
    }
    let priority = |n: &Note| match n.touch {
        Touch::Ask => 0,
        Touch::Fail => 1,
        Touch::Done => 2,
        _ => 3,
    };
    notes.sort_by(|a, b| a.at.total_cmp(&b.at).then_with(|| priority(a).cmp(&priority(b))));
    let limit = if style == SoundStyle::Focus { 2 } else { 4 };
    let mut used = 0;
    let mut first = 0;
    for i in 0..notes.len() {
        let note = notes[i];
        if note.at != notes[first].at {
            first = used;
        }
        if let Some(other) = notes[first..used].iter_mut().find(|n| n.touch == note.touch && n.hz == note.hz) {
            other.weight = other.weight.max(note.weight);
        } else if used - first < limit {
            notes[used] = note;
            used += 1;
        }
    }
    notes.truncate(used);
}

pub struct Synth {
    voices: Vec<Voice>,
    /// Notes that start after the current block.
    upcoming: Vec<Note>,
    hall: Hall,
    echo: Echo,
    /// The chord that plays.
    chord: Option<(Mood, SoundStyle, u64)>,
    last_swell: Option<f64>,
    load: Load,
    gain: f32,
    /// The level of the chord, which follows how many agents are at work.
    pads: f32,
    level: f32,
}

impl Synth {
    pub fn new() -> Self {
        Self {
            voices: Vec::new(),
            upcoming: Vec::new(),
            hall: Hall::new(),
            echo: Echo::new(Mood::default().key().step() * 3.0),
            chord: None,
            last_swell: None,
            load: Load::default(),
            gain: 0.0,
            pads: 0.0,
            level: 0.0,
        }
    }

    fn add(&mut self, voice: Voice) {
        if self.voices.len() < MAX_VOICES {
            self.voices.push(voice);
        }
    }

    fn change_chord(&mut self, mood: Mood, style: SoundStyle, clock: f64) {
        let key = mood.key_for(style);
        let now = (mood, style, key.chord_index(clock));
        if self.chord == Some(now) {
            return;
        }
        if self.chord.is_none_or(|(before, sound, _)| before.key_for(sound).bpm != key.bpm) {
            self.echo = Echo::new(key.step() * 3.0);
        }
        if self.chord.is_some_and(|(before, sound, _)| (before, sound) != (mood, style)) {
            for voice in &mut self.voices {
                voice.release.get_or_insert(voice.age + RATE);
            }
        }
        self.chord = Some(now);
        for (i, midi) in key.chord_at(clock).into_iter().enumerate() {
            let pan = [0.0, -0.5, 0.5, 0.15][i];
            let bed = match style {
                SoundStyle::Drive => 0.55,
                SoundStyle::Reggae => 0.20,
                _ => 1.0,
            };
            let gain = [0.10, 0.075, 0.065, 0.05][i] * bed;
            let seconds = key.chord_secs() as f32 + 2.6;
            let pitch = hz(f32::from(midi));
            self.add(Voice::new(Tone::Pad(style), pitch, gain, pan, 0, seconds));
            if i == 0 && style == SoundStyle::Orbit {
                self.add(Voice::new(Tone::Pad(style), pitch * 0.5, 0.11, 0.0, 0, seconds));
            }
        }
    }

    fn sequence(&mut self, clock: f64, end: f64, score: &Score) {
        if score.working == 0 || score.style == SoundStyle::Classic {
            return;
        }
        let key = score.mood.key_for(score.style);
        let step = key.step() * 2.0;
        for beat in (clock / step).ceil() as usize..(end / step).ceil() as usize {
            let at = beat as f64 * step;
            let wait = ((at - clock) * RATE as f64).round() as usize;
            let chord = key.chord_at(at);
            let n = beat % 16;
            let pitch = |i: usize| hz(f32::from(chord[i]));
            let pan = if (beat / 2).is_multiple_of(2) { -0.48 } else { 0.48 };
            // Extra accents fall on the same grid as the agents' notes.
            if matches!(n, 3 | 11) {
                let gain = if score.style == SoundStyle::Focus { 0.024 } else { 0.082 };
                if self.load.cpu > 0.02 {
                    self.add(Voice::new(Tone::Felt, pitch(3), gain * self.load.cpu, -pan, wait, 1.8));
                }
            }
            match score.style {
                SoundStyle::Reggae => {
                    let upbeat = n % 2 == 1;
                    let shake = if upbeat { 0.026 } else { 0.014 };
                    self.add(Voice::new(Tone::Shaker, 6730.0, shake, -pan, wait, 0.12));
                    let pickup = wait + (step * RATE as f64 * 0.55).round() as usize;
                    if matches!(n, 2 | 6 | 10 | 14) {
                        self.add(Voice::new(Tone::Shaker, 7610.0, 0.012, pan, pickup, 0.09));
                    }
                    // Leave gaps between the two steelpan phrases for the agents' replies.
                    let melody = match n {
                        0 | 9 => Some((1, 2.0)),
                        2 | 12 => Some((3, 2.0)),
                        3 | 10 | 15 => Some((2, 2.0)),
                        6 | 14 => Some((0, 4.0)),
                        _ => None,
                    };
                    if let Some((degree, octave)) = melody {
                        let hz = pitch(degree) * octave;
                        self.add(Voice::new(Tone::Steelpan, hz, 0.136, pan * 0.48, wait, 1.1));
                        if n == 3 || n == 12 {
                            self.add(Voice::new(Tone::Steelpan, hz, 0.069, -pan, pickup, 0.65));
                        }
                    }
                    if upbeat {
                        for i in 1..4 {
                            let pitch = pitch(i);
                            let hz = if pitch < 240.0 { pitch * 2.0 } else { pitch };
                            let delay = wait + RATE * (9 + 5 * i) / 1000;
                            self.add(Voice::new(Tone::Chank, hz, 0.094, pan, delay, 0.18));
                        }
                    }
                    // Kick and cross-stick share beat three. Leave the downbeat open.
                    if n % 8 == 4 {
                        self.add(Voice::new(Tone::Pedal, 55.0, 0.17, 0.0, wait, 0.54));
                        self.add(Voice::new(Tone::Rim, 510.0, 0.14, 0.2, wait, 0.20));
                    }
                    if matches!(n, 0 | 1 | 3 | 5 | 6 | 8 | 11 | 13 | 15) {
                        let ratio = match n {
                            3 | 13 => 1.5,
                            6 | 15 => 2.0,
                            _ => 1.0,
                        };
                        let length = if matches!(n, 0 | 5 | 15) { 0.24 } else { 0.53 };
                        self.add(Voice::new(Tone::Bass, pitch(0) * 0.5 * ratio, 0.19, 0.0, wait, length));
                    }
                }
                SoundStyle::Drive => {
                    if matches!(n, 0 | 3 | 6 | 8 | 11 | 14) {
                        self.add(Voice::new(Tone::Pedal, pitch(0) * 0.5, 0.17, 0.0, wait, 0.85));
                    }
                    let i = [1, 2, 3, 2, 0, 2, 1, 3][n % 8];
                    let gain = if n % 4 == 0 { 0.10 } else { 0.064 };
                    self.add(Voice::new(Tone::Pulse, pitch(i), gain, pan, wait, 0.9));
                }
                SoundStyle::Orbit if n.is_multiple_of(4) => {
                    self.add(Voice::new(Tone::Swell, pitch([0, 1, 2, 1][n / 4]), 0.086, pan, wait, 3.4));
                }
                SoundStyle::Focus if n.is_multiple_of(8) => {
                    self.add(Voice::new(Tone::Felt, pitch(1 + n / 8), 0.042, pan, wait, 3.2));
                }
                _ => {}
            }
        }
    }

    /// Makes the sound from `clock` on, for as long as `out` is.
    pub fn render(&mut self, clock: f64, score: Score, out: &mut [[f32; 2]]) {
        self.change_chord(score.mood, score.style, clock);
        let target = if score.style == SoundStyle::Classic { Load::default() } else { score.load };
        let follow = 1.0 - (-(out.len() as f32) * DT / 0.8).exp();
        self.load.cpu += (target.cpu - self.load.cpu) * follow;
        self.load.memory += (target.memory - self.load.memory) * follow;
        self.load.disk += (target.disk - self.load.disk) * follow;
        let end = clock + out.len() as f64 / RATE as f64;
        self.sequence(clock, end, &score);
        // Notes from before the sound was on are too old to play.
        self.upcoming.extend(score.notes.into_iter().filter(|note| note.at > clock - MAX_LATE));
        let crowd = 1.0 / (score.working.clamp(1, 10) as f32).powf(0.3);
        let (due, later) = std::mem::take(&mut self.upcoming).into_iter().partition(|note| note.at < end);
        self.upcoming = later;
        let mut due: Vec<Note> = due;
        arrange(&mut due, score.style);
        for note in due {
            let wait = ((note.at - clock).max(0.0) * RATE as f64) as usize;
            let (gain, seconds) = match note.touch {
                Touch::Look => (0.13, 2.0),
                Touch::Edit => (0.13 + 0.12 * note.weight, 1.8),
                Touch::Run => (0.22, 1.0),
                Touch::Write => (0.10, 1.4),
                Touch::Think => (0.09, 1.6),
                Touch::Start => (0.16, 1.8),
                Touch::Ask => (0.20, 2.6),
                Touch::Done => (0.18 * note.weight.max(0.4), 3.2),
                Touch::Fail => (0.17 * note.weight.max(0.4), 1.4),
            };
            let is_signal = matches!(note.touch, Touch::Ask | Touch::Done | Touch::Fail);
            let gain = if is_signal { gain } else { gain * crowd };
            if score.style == SoundStyle::Orbit
                && note.touch == Touch::Done
                && self.last_swell.is_none_or(|last| note.at - last > 1.75)
            {
                self.last_swell = Some(note.at);
                let root = score.mood.key_for(score.style).chord_at(note.at)[0];
                self.add(Voice::new(Tone::Swell, hz(f32::from(root)) * 0.5, 0.18, 0.0, wait, 3.5));
            }
            let (tone, pitch, level) = match score.style {
                SoundStyle::Focus if !matches!(note.touch, Touch::Ask | Touch::Fail) => {
                    (Tone::Felt, if note.hz > 390.0 { note.hz * 0.5 } else { note.hz }, 0.37)
                }
                SoundStyle::Focus => (Tone::Note(note.touch), note.hz, 0.55),
                SoundStyle::Drive if !is_signal => (Tone::Pulse, note.hz, 0.77),
                SoundStyle::Reggae if matches!(note.touch, Touch::Edit | Touch::Look) => {
                    (Tone::Steelpan, if note.hz < 350.0 { note.hz * 2.0 } else { note.hz }, 0.60)
                }
                SoundStyle::Reggae if !is_signal => (Tone::Chank, note.hz, 0.66),
                SoundStyle::Orbit => (Tone::Note(note.touch), note.hz, 0.84),
                _ => (Tone::Note(note.touch), note.hz, 1.0),
            };
            self.add(Voice::new(tone, pitch, gain * level, note.pan, wait, seconds));
        }

        let pads = match (score.working, score.waiting) {
            (0, 0) => 0.0,
            (0, _) => 0.3,
            (working, _) => 0.56 + 0.44 * (1.0 - (-(working as f32) / 7.0).exp()),
        };
        let mut loudest = 0.0f32;
        for frame in out {
            self.pads += (pads - self.pads) * DT / 1.6;
            let hurry = if score.gain < self.gain { 0.05 } else { 0.7 };
            self.gain += (score.gain - self.gain) * DT / hurry;
            let (mut left, mut right, mut wet_left, mut wet_right) = (0.0, 0.0, 0.0, 0.0);
            for voice in &mut self.voices {
                if voice.wait > 0 {
                    voice.wait -= 1;
                    continue;
                }
                if voice.age >= voice.life {
                    continue;
                }
                let mut sound = voice.next();
                if matches!(voice.tone, Tone::Pad(_)) {
                    sound *= self.pads;
                }
                let (l, r) = (sound * voice.left, sound * voice.right);
                left += l;
                right += r;
                wet_left += l * voice.wet;
                wet_right += r * voice.wet;
            }
            let (echo_left, echo_right) = self.echo.next(wet_left, wet_right);
            let (hall_left, hall_right) = self.hall.next(wet_left + echo_left * 0.5, wet_right + echo_right * 0.5);
            let side = (left - right) * 0.24 * self.load.memory;
            let echoes = 0.45 + 0.35 * self.load.disk;
            let mix = |dry: f32, echo: f32, hall: f32| (dry + echo * echoes + hall * 0.55) * 1.5;
            *frame = [
                (mix(left + side, echo_left, hall_left) * self.gain).tanh(),
                (mix(right - side, echo_right, hall_right) * self.gain).tanh(),
            ];
            loudest = loudest.max(frame[0].abs()).max(frame[1].abs());
        }
        self.voices.retain(|voice| voice.age < voice.life && voice.release.is_none_or(|end| voice.age < end));
        self.level += (loudest - self.level) * if loudest > self.level { 0.5 } else { 0.06 };
    }
}

// ---------------------------------------------------------------------------
// Player
// ---------------------------------------------------------------------------

struct PlayerSpec {
    program: &'static str,
    args: &'static [&'static str],
}

/// Programs that play 48 kHz stereo `s16le` from their input.
const PLAYERS: &[PlayerSpec] = &[
    #[cfg(target_os = "linux")]
    PlayerSpec {
        program: "pw-cat",
        args: &["--playback", "--raw", "--format=s16", "--rate=48000", "--channels=2", "--latency=60ms", "-"],
    },
    #[cfg(target_os = "linux")]
    PlayerSpec {
        program: "pacat",
        args: &["--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=60"],
    },
    #[cfg(target_os = "linux")]
    PlayerSpec {
        program: "aplay",
        args: &["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2"],
    },
    PlayerSpec {
        program: "ffplay",
        args: &[
            "-nodisp", "-loglevel", "quiet", "-fflags", "nobuffer", "-f", "s16le", "-ar", "48000", "-ch_layout",
            "stereo", "-i", "pipe:0",
        ],
    },
    #[cfg(unix)]
    PlayerSpec {
        program: "play",
        args: &["-q", "-t", "raw", "-e", "signed-integer", "-b", "16", "-r", "48000", "-c", "2", "-"],
    },
];

/// The music while it is on. Dropping this fades it out.
pub struct Player {
    stop: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl Player {
    pub fn start(band: Arc<Band>) -> Self {
        let (stop, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (stopped, has_failed) = (Arc::clone(&stop), Arc::clone(&failed));
        let spawned = std::thread::Builder::new().name("tpui-band".into()).spawn(move || {
            if !play(&band, &stopped) {
                has_failed.store(true, Ordering::Relaxed);
            }
            band.set_level(0.0);
        });
        if let Err(err) = spawned {
            log::warn!("could not start the music: {err}");
            failed.store(true, Ordering::Relaxed);
        }
        Self { stop, failed }
    }

    /// Whether no program on this machine could play it.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Plays until `stop`. Returns `false` when nothing here can play.
fn play(band: &Band, stop: &AtomicBool) -> bool {
    let mut next = 0;
    while let Some(spec) = PLAYERS.get(next) {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        next += 1;
        let spawned = Command::new(spec.program)
            .args(spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(err) => {
                log::debug!("{}: {err}", spec.program);
                continue;
            }
        };
        let began = Instant::now();
        let result = child.stdin.take().map(|pipe| stream(band, stop, pipe));
        end(&mut child);
        match result {
            Some(Ok(())) => return true,
            Some(Err(err)) => log::warn!("{} stopped: {err}", spec.program),
            None => {}
        }
        // One that did play lost its device, so all of them get another try.
        if began.elapsed() > PLAYS {
            next = 0;
        }
    }
    false
}

/// Waits for a player to play what it has, but not for long.
fn end(child: &mut Child) {
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn stream(band: &Band, stop: &AtomicBool, mut pipe: ChildStdin) -> std::io::Result<()> {
    let mut synth = Synth::new();
    let mut clock = band.now();
    let mut frames = [[0.0f32; 2]; BLOCK];
    let mut bytes = Vec::with_capacity(BLOCK * 4);
    loop {
        let now = band.now();
        if now - clock > MAX_LATE {
            clock = now;
        }
        if clock - now > AHEAD {
            std::thread::sleep(Duration::from_secs_f64(clock - now - AHEAD));
        }
        let mut score = band.score();
        let is_ending = stop.load(Ordering::Relaxed);
        if is_ending {
            score.gain = 0.0;
        }
        synth.render(clock, score, &mut frames);
        clock += BLOCK as f64 / RATE as f64;
        band.set_level(synth.level);
        bytes.clear();
        for sample in frames.iter().flatten() {
            bytes.extend_from_slice(&((sample * f32::from(i16::MAX)) as i16).to_le_bytes());
        }
        pipe.write_all(&bytes)?;
        if is_ending && synth.gain < 1e-3 {
            return pipe.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::AgentStatus;

    const SECOND: usize = RATE / BLOCK;

    fn score(working: usize, gain: f32, notes: Vec<Note>) -> Score {
        Score { mood: Mood::Aurora, style: SoundStyle::default(), load: Load::default(), notes, working, waiting: 0, gain }
    }

    /// The loudest sample of each second.
    fn peaks(synth: &mut Synth, from: f64, seconds: usize, mut next: impl FnMut(f64) -> Score) -> Vec<f32> {
        let mut frames = [[0.0; 2]; BLOCK];
        let mut clock = from;
        (0..seconds)
            .map(|_| {
                let mut peak = 0.0f32;
                for _ in 0..SECOND {
                    synth.render(clock, next(clock), &mut frames);
                    clock += BLOCK as f64 / RATE as f64;
                    peak = frames.iter().flatten().fold(peak, |peak, sample| peak.max(sample.abs()));
                }
                peak
            })
            .collect()
    }

    #[test]
    fn resources_modulate_each_new_style_only_while_working() {
        let full = Load { cpu: 1.0, memory: 1.0, disk: 1.0 };
        let play = |style, load, working| {
            let mut synth = Synth::new();
            let mut out = vec![[0.0; 2]; RATE * 2];
            for (i, block) in out.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate() {
                let score = Score { style, load, ..score(working, 1.0, Vec::new()) };
                synth.render((i * BLOCK) as f64 / RATE as f64, score, block);
            }
            assert!(out.iter().flatten().all(|s| s.abs() < 1.0), "{style:?}");
            out
        };
        for style in SoundStyle::ALL {
            let plain = play(style, Load::default(), 1);
            let busy = play(style, full, 1);
            assert_eq!(plain == busy, style == SoundStyle::Classic, "{style:?}");
            assert!(busy.iter().flatten().any(|s| s.abs() > 0.01), "{style:?}");
            assert!(play(style, full, 0).iter().flatten().all(|s| s.abs() < 1e-4), "{style:?}");
        }
    }

    #[test]
    fn nobody_at_work_is_silence() {
        let mut synth = Synth::new();
        let quiet = peaks(&mut synth, 0.0, 4, |_| score(0, 1.0, Vec::new()));
        assert!(quiet.iter().all(|peak| *peak < 1e-4), "{quiet:?}");
        let working = peaks(&mut synth, 4.0, 6, |_| score(1, 1.0, Vec::new()));
        assert!(working[5] > 0.05, "{working:?}");
    }

    #[test]
    fn the_music_is_gone_while_the_user_speaks() {
        let mut synth = Synth::new();
        peaks(&mut synth, 0.0, 5, |_| score(3, 1.0, Vec::new()));
        let hushed = peaks(&mut synth, 5.0, 2, |_| score(3, 0.0, Vec::new()));
        assert!(hushed[1] < 1e-3, "{hushed:?}");
    }

    #[test]
    fn reggae_uses_a_faster_grid_and_answers_edits_with_steelpan() {
        let style = SoundStyle::Reggae;
        let key = Mood::Aurora.key_for(style);
        assert_eq!(key.bpm, 96.0);
        assert_eq!(Mood::Aurora.key_for(SoundStyle::Focus).bpm, 72.0);
        let mut synth = Synth::new();
        let mut block = [[0.0; 2]; BLOCK];
        synth.render(0.0, Score { style, ..score(32, 1.0, Vec::new()) }, &mut block);
        for tone in [Tone::Steelpan, Tone::Shaker, Tone::Bass] {
            assert!(synth.voices.iter().any(|v| v.tone == tone));
        }
        let at = key.step();
        let edit = Note { at, touch: Touch::Edit, weight: 0.8, hz: 220.0, pan: 0.0 };
        synth.render(at, Score { style, ..score(32, 1.0, vec![edit]) }, &mut block);
        assert!(synth.voices.iter().any(|v| v.tone == Tone::Steelpan && v.hz == 440.0 && v.age == BLOCK));
        assert!(block.iter().flatten().all(|s| s.is_finite() && s.abs() < 1.0));
    }

    #[test]
    fn fifty_simultaneous_edits_leave_room_for_a_question() {
        let edit = Note { at: 1.0, touch: Touch::Edit, weight: 0.25, hz: 220.0, pan: 0.0 };
        let mut burst = vec![edit; 50];
        burst[49].weight = 1.0;
        burst.push(Note { touch: Touch::Ask, hz: 440.0, ..edit });
        burst.push(Note { at: 1.25, ..edit });
        arrange(&mut burst, SoundStyle::Focus);
        assert_eq!(burst.len(), 3);
        assert_eq!(burst[0].touch, Touch::Ask);
        assert_eq!(burst[1].weight, 1.0);
        assert_eq!(burst[2].at, 1.25);
        let notes = (0..50).map(|i| Note { hz: 220.0 + i as f32, ..edit });
        for style in SoundStyle::ALL {
            let mut chord = notes.clone().collect();
            arrange(&mut chord, style);
            assert_eq!(chord.len(), if style == SoundStyle::Focus { 2 } else { 4 });
        }
    }

    #[test]
    fn fifty_agents_finishing_together_play_one_resolving_chord() {
        let band = Band::default();
        for i in 0..50 {
            band.seat(&i.to_string(), AgentStatus::Running);
        }
        for i in 0..50 {
            band.set_status(&i.to_string(), AgentStatus::Idle);
        }
        let mut notes = band.score().notes;
        assert_eq!(notes.len(), 200);
        // Replay a simultaneous finish even if the test crossed a beat boundary.
        for chord in notes.chunks_exact_mut(4) {
            for (i, note) in chord.iter_mut().enumerate() {
                note.at = i as f64 * 0.25;
            }
        }
        arrange(&mut notes, SoundStyle::Orbit);
        assert_eq!(notes.len(), 4);
        assert_eq!(band.tally().finished, 50);
    }

    #[test]
    fn a_full_band_does_not_clip() {
        let touches = [
            Touch::Look, Touch::Edit, Touch::Run, Touch::Write, Touch::Think, Touch::Start, Touch::Ask, Touch::Done,
            Touch::Fail,
        ];
        let mut synth = Synth::new();
        let mut count = 0;
        let loud = peaks(&mut synth, 0.0, 8, |clock| {
            count += 1;
            let notes = (count % 5 == 0).then(|| Note {
                at: clock,
                touch: touches[count / 5 % touches.len()],
                weight: 1.0,
                hz: 330.0,
                pan: 0.3,
            });
            score(12, 1.0, notes.into_iter().collect())
        });
        assert!(loud.iter().all(|peak| *peak < 0.97), "{loud:?}");
        assert!(synth.voices.len() <= MAX_VOICES);
    }

    #[test]
    fn the_band_reaches_the_sound() {
        let band = Band::default();
        band.set_status("a", AgentStatus::Running);
        let score = band.score();
        assert_eq!((score.working, score.notes.len()), (1, 2));
        assert!(band.score().notes.is_empty(), "each note comes once");
    }
}
