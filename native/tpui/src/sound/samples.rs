//! Mono 24 kHz recordings embedded in the player.

use super::{RATE, Voice};

pub(super) fn read(pcm: &[u8], cursor: &mut f64, pitch: f32) -> Option<f32> {
    let index = *cursor as usize * 2;
    let pair = pcm.get(index..index + 4)?;
    let a = i16::from_le_bytes([pair[0], pair[1]]) as f32;
    let b = i16::from_le_bytes([pair[2], pair[3]]) as f32;
    let value = a + (b - a) * cursor.fract() as f32;
    *cursor += f64::from(pitch) * 24_000.0 / RATE as f64;
    Some(value / 32768.0)
}

#[cfg(not(target_arch = "wasm32"))]
macro_rules! pcm_sample {
    ($path:expr) => {
        include_bytes!($path) as &[u8]
    };
}

#[cfg(target_arch = "wasm32")]
macro_rules! pcm_sample {
    ($path:expr) => {
        &[] as &[u8]
    };
}

impl Voice {
    pub(super) fn sample(&mut self, pcm: &[u8], root: f32, bend: f32) -> f32 {
        read(pcm, &mut self.cursor, self.hz * bend / root).unwrap_or(0.0)
    }

    pub(super) fn strings(&mut self) -> f32 {
        if self.hz < 244.0 {
            self.sample(pcm_sample!("../../assets/instruments/cello-d3.pcm"), 147.0, 1.0)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/violins-a4.pcm"), 440.0, 1.0)
        }
    }

    pub(super) fn piano(&mut self) -> f32 {
        if self.hz < 139.0 {
            self.sample(pcm_sample!("../../assets/instruments/piano-g2.pcm"), 97.9, 1.0)
        } else if self.hz < 277.0 {
            self.sample(pcm_sample!("../../assets/instruments/piano-g3.pcm"), 195.8, 1.0)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/piano-g4.pcm"), 392.4, 1.0)
        }
    }

    pub(super) fn trumpet(&mut self, bend: f32) -> f32 {
        if self.hz < 330.0 {
            self.sample(pcm_sample!("../../assets/instruments/harmon-c4.pcm"), 262.8, bend)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/harmon-gs4.pcm"), 415.5, bend)
        }
    }

    pub(super) fn upright(&mut self) -> f32 {
        if self.hz < 74.0 {
            self.sample(pcm_sample!("../../assets/instruments/bass-c2.pcm"), 65.3, 1.0)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/bass-e2.pcm"), 82.6, 1.0)
        }
    }

    pub(super) fn pan_drum(&mut self) -> f32 {
        if self.hz < 510.0 {
            self.sample(pcm_sample!("../../assets/instruments/pan-a4.pcm"), 444.0, 1.0)
        } else if self.hz < 680.0 {
            self.sample(pcm_sample!("../../assets/instruments/pan-d5.pcm"), 589.0, 1.0)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/pan-g5.pcm"), 790.0, 1.0)
        }
    }

    pub(super) fn marimba(&mut self) -> f32 {
        if self.hz < 160.0 {
            self.sample(pcm_sample!("../../assets/instruments/marimba-c3.pcm"), 130.6, 1.0)
        } else if self.hz < 262.0 {
            self.sample(pcm_sample!("../../assets/instruments/marimba-g3.pcm"), 195.8, 1.0)
        } else if self.hz < 428.0 {
            self.sample(pcm_sample!("../../assets/instruments/marimba-f4.pcm"), 349.0, 1.0)
        } else {
            self.sample(pcm_sample!("../../assets/instruments/marimba-c5.pcm"), 524.0, 1.0)
        }
    }
}
