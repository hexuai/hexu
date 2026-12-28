//! Project rotating four-dimensional frames through two perspective cameras.

use super::{Scene, chance};
use egui::{Color32, Pos2, Vec2, vec2};
use std::f32::consts::{PI, TAU};

fn rotate(a: f32, b: f32, angle: f32) -> (f32, f32) {
    let (s, c) = angle.sin_cos();
    (a * c - b * s, b * c + a * s)
}

fn project(i: usize, t: f32) -> Vec2 {
    let axis = |bit: usize| if i & (1usize << bit) == 0 { -1.0 } else { 1.0 };
    let (x, w) = rotate(axis(0), axis(3), t);
    let (y, z) = rotate(axis(1), axis(2), 0.32 * (t * 0.93).sin());
    let (z, w) = rotate(z, w, 0.68 + t * 0.53);
    let (x, y) = rotate(x, y, -0.18 + 0.24 * (t * 0.76).sin());
    // The 4D camera sits outside the radius-two hypersphere.
    let scale = 2.85 / (2.85 - w);
    vec2(x, y * 0.68) * scale * 3.8 / (3.8 - z * scale)
}

impl Scene {
    fn rail(&mut self, a: Pos2, b: Pos2, tint: Color32, power: f32, width: f32) {
        let side = (b - a).normalized().rot90();
        for (size, strength) in [(width * 6.0, 0.18), (width, 1.0)] {
            let color = self.ink(tint, power * strength);
            self.strip(true, a, side * size, 0.0, color);
            self.strip(false, b, side * size, 74.0, color);
        }
    }

    pub(super) fn chamber(&mut self) {
        let r = self.record.radius;
        let center = self.record.center;
        let time = self.time * 0.078 + self.travel * 0.14;
        let gold = Color32::from_rgb(255, 179, 94);
        let arc = self.near.lerp_to_gamma(Color32::WHITE, 0.4);
        let travel = 0.17 * self.travel + 0.021 * self.time;
        for layer in 0..5 {
            let u = (travel + layer as f32 / 5.0).fract();
            let fade = (u * PI).sin().powi(2);
            let depth = 0.64 * 4.7f32.powf(u);
            let nodes: [_; 16] = std::array::from_fn(|i| center + project(i, time + 0.19 * u) * r * depth);
            for (i, &a) in nodes.iter().enumerate() {
                for bit in [1, 2, 4, 8] {
                    if i & bit != 0 {
                        continue;
                    }
                    let b = nodes[i | bit];
                    let seed = (i * 16 + bit) as u32;
                    let bright = chance(seed);
                    let tint = if bit == 8 || bit == 4 { gold } else { arc };
                    let power = fade * (0.15 + 0.49 * bright + 0.22 * self.energy);
                    self.rail(a, b, tint, power, 1.45 + bright * 1.65);
                    // A pulse runs along the rail and dies away at its joints.
                    let k = (0.12 * self.time + 0.34 * self.travel + chance(seed + 8192)).fract();
                    let pos = a.lerp(b, k);
                    let power = power * (PI * k).sin();
                    self.glow(pos, Vec2::splat(9.0 + 14.0 * self.energy), self.ink(tint, power));
                    self.glow(pos, Vec2::splat(4.0), self.ink(Color32::WHITE, power));
                }
            }
        }
    }

    pub(super) fn debris(&mut self) {
        let r = self.record.radius;
        let tilt = -0.29 + 0.18 * (self.time * 0.23).sin();
        let axis = Vec2::angled(tilt);
        let gold = Color32::from_rgb(255, 177, 86);
        for i in 0..460 {
            let seed = i * 5;
            let radius = 1.42 + chance(seed) * 1.66;
            let speed = (0.36 * self.time + self.travel * 1.6) / radius.powf(1.5);
            let angle = chance(seed + 1) * TAU + speed;
            let height = 0.21 * angle.sin() + (chance(seed + 2) - 0.5) * 0.17;
            let near = 3.8 / (3.8 - radius * 0.74 * angle.sin());
            let offset = (axis * angle.cos() + axis.rot90() * height) * radius * near;
            if !(0.95..3.6).contains(&offset.length()) {
                continue;
            }
            let at = self.record.center + offset * r;
            let velocity = axis * (-angle.sin()) + axis.rot90() * (angle.cos() * 0.21);
            let weight = chance(seed + 3).powi(4);
            let tint = gold.lerp_to_gamma(Color32::WHITE, chance(seed + 4));
            let power = (0.45 + 0.55 * weight) * near * 0.75;
            let width = (1.1 + weight * 2.5) * near;
            let tail = velocity * (0.016 + self.warp * 0.22 + 0.04 * self.energy) * near * r;
            let side = velocity.normalized().rot90() * width;
            self.strip(true, at - tail, side, 0.0, Color32::TRANSPARENT);
            self.strip(false, at, side, 0.0, self.ink(tint, power));
            self.glow(at, Vec2::splat(width * 1.4), self.ink(tint, power));
            if weight > 0.68 {
                self.glow(at, Vec2::splat(width * 5.0), self.ink(gold, power * 0.37));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn projection_stays_in_front_of_both_cameras() {
        for frame in 0..1000 {
            for vertex in 0..16 {
                let p = super::project(vertex, frame as f32 * 0.08);
                assert!(p.is_finite() && p.length() < 6.0);
            }
        }
    }
}
