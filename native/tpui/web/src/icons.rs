//! Crisp Lucide-style geometric vector icons and status indicators painted directly via
//! `egui::Painter` with zero ASCII/emoji fallbacks or image texture allocations.

use crate::fonts::{Weight, ui_font};
use crate::protocol::AgentStatus;
use crate::theme::{Palette, identity_color};
use egui::{Align2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    PanelLeft,
    PanelRight,
    Sun,
    Moon,
    Plus,
    X,
    Search,
    SquarePen,
    Folder,
    FolderOpen,
    File,
    FileDiff,
    GitBranch,
    Terminal,
    Wrench,
    Brain,
    ChevronRight,
    ChevronDown,
    ArrowUp,
    Square,
    ShieldQuestion,
    Check,
    Copy,
    Plug,
    Sparkles,
    Sliders,
    RefreshCw,
    Info,
    Clock,
    AlertTriangle,
}

/// Paints a crisp 24x24 Lucide-geometry vector icon centered at `center` with logical size `size`.
pub fn paint_icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let s = size / 24.0;
    let o = center - Vec2::splat(size * 0.5);
    let p = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let stroke = Stroke::new((1.75 * s).clamp(1.15, 2.0), color);
    let thin = Stroke::new((1.5 * s).clamp(1.0, 1.75), color);

    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        painter.line_segment([p(x1, y1), p(x2, y2)], stroke);
    };
    let poly = |pts: &[(f32, f32)]| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(egui::Shape::line(mapped, stroke));
    };
    let rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_size(p(x, y), Vec2::new(w * s, h * s)),
            CornerRadius::same((r * s).round().max(1.0) as u8),
            stroke,
            StrokeKind::Middle,
        );
    };

    match icon {
        Icon::PanelLeft => {
            rect(3.0, 3.0, 18.0, 18.0, 2.5);
            line(9.0, 3.5, 9.0, 20.5);
        }
        Icon::PanelRight => {
            rect(3.0, 3.0, 18.0, 18.0, 2.5);
            line(15.0, 3.5, 15.0, 20.5);
        }
        Icon::Sun => {
            painter.circle_stroke(p(12.0, 12.0), 4.0 * s, stroke);
            line(12.0, 2.5, 12.0, 4.5);
            line(12.0, 19.5, 12.0, 21.5);
            line(2.5, 12.0, 4.5, 12.0);
            line(19.5, 12.0, 21.5, 12.0);
            line(5.2, 5.2, 6.7, 6.7);
            line(17.3, 17.3, 18.8, 18.8);
            line(18.8, 5.2, 17.3, 6.7);
            line(6.7, 17.3, 5.2, 18.8);
        }
        Icon::Moon => {
            // Clean closed Lucide-style crescent moon polygon
            poly(&[
                (14.5, 4.0),
                (10.0, 5.2),
                (6.4, 8.2),
                (5.0, 12.2),
                (5.8, 16.4),
                (8.6, 19.4),
                (12.8, 20.4),
                (16.8, 19.2),
                (19.6, 16.4),
                (15.6, 16.6),
                (12.2, 14.8),
                (10.6, 11.4),
                (11.4, 7.4),
                (14.5, 4.0),
            ]);
        }
        Icon::Plus => {
            line(12.0, 5.0, 12.0, 19.0);
            line(5.0, 12.0, 19.0, 12.0);
        }
        Icon::X => {
            line(6.0, 6.0, 18.0, 18.0);
            line(18.0, 6.0, 6.0, 18.0);
        }
        Icon::Search => {
            painter.circle_stroke(p(10.5, 10.5), 6.5 * s, stroke);
            line(15.5, 15.5, 20.5, 20.5);
        }
        Icon::SquarePen => {
            poly(&[(12.0, 4.0), (5.0, 4.0), (4.0, 5.0), (4.0, 19.0), (5.0, 20.0), (19.0, 20.0), (20.0, 19.0), (20.0, 12.0)]);
            poly(&[(18.5, 3.5), (20.5, 5.5), (12.0, 14.0), (9.5, 14.5), (10.0, 12.0), (18.5, 3.5)]);
        }
        Icon::Folder => {
            poly(&[
                (3.0, 6.0),
                (3.0, 19.0),
                (21.0, 19.0),
                (21.0, 8.0),
                (11.5, 8.0),
                (9.5, 5.5),
                (3.0, 5.5),
            ]);
        }
        Icon::FolderOpen => {
            poly(&[
                (3.0, 18.5),
                (3.0, 6.0),
                (9.5, 6.0),
                (11.5, 8.5),
                (19.5, 8.5),
                (19.5, 11.0),
            ]);
            poly(&[(3.0, 18.5), (5.8, 11.5), (21.5, 11.5), (18.8, 18.5), (3.0, 18.5)]);
        }
        Icon::File => {
            poly(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0), (6.0, 3.0)]);
            poly(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::FileDiff => {
            poly(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0), (6.0, 3.0)]);
            line(12.5, 10.0, 12.5, 14.5);
            line(10.2, 12.25, 14.8, 12.25);
            line(10.2, 17.2, 14.8, 17.2);
        }
        Icon::GitBranch => {
            painter.circle_stroke(p(7.0, 6.0), 2.3 * s, stroke);
            painter.circle_stroke(p(7.0, 18.0), 2.3 * s, stroke);
            painter.circle_stroke(p(17.5, 8.5), 2.3 * s, stroke);
            line(7.0, 8.5, 7.0, 15.5);
            poly(&[(17.5, 11.0), (17.5, 13.5), (14.5, 15.5), (9.5, 16.5)]);
        }
        Icon::Terminal => {
            rect(3.0, 4.0, 18.0, 16.0, 2.5);
            poly(&[(7.5, 9.5), (10.5, 12.0), (7.5, 14.5)]);
            line(12.5, 14.5, 16.5, 14.5);
        }
        Icon::Wrench => {
            poly(&[(14.5, 6.5), (17.5, 9.5), (8.0, 19.0), (5.0, 16.0), (14.5, 6.5)]);
            painter.circle_stroke(p(17.0, 7.0), 3.2 * s, thin);
        }
        Icon::Brain => {
            poly(&[(12.0, 5.0), (8.5, 5.0), (6.0, 7.5), (5.5, 11.5), (6.8, 15.5), (9.0, 18.5), (12.0, 18.5)]);
            poly(&[(12.0, 5.0), (15.5, 5.0), (18.0, 7.5), (18.5, 11.5), (17.2, 15.5), (15.0, 18.5), (12.0, 18.5)]);
            line(12.0, 5.5, 12.0, 18.5);
            line(7.5, 10.5, 10.5, 10.5);
            line(13.5, 13.0, 16.5, 13.0);
        }
        Icon::ChevronRight => {
            poly(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]);
        }
        Icon::ChevronDown => {
            poly(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]);
        }
        Icon::ArrowUp => {
            line(12.0, 18.5, 12.0, 5.5);
            poly(&[(6.5, 11.0), (12.0, 5.5), (17.5, 11.0)]);
        }
        Icon::Square => {
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::splat(size * 0.44)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::ShieldQuestion => {
            poly(&[
                (12.0, 3.0),
                (19.5, 6.0),
                (19.5, 12.0),
                (17.5, 16.5),
                (12.0, 21.0),
                (6.5, 16.5),
                (4.5, 12.0),
                (4.5, 6.0),
                (12.0, 3.0),
            ]);
            poly(&[(9.8, 9.5), (11.2, 8.2), (13.2, 8.2), (14.2, 9.5), (14.0, 11.0), (12.0, 12.4), (12.0, 13.5)]);
            painter.circle_filled(p(12.0, 16.3), 1.1 * s, color);
        }
        Icon::Check => {
            poly(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)]);
        }
        Icon::Copy => {
            rect(9.0, 9.0, 11.0, 11.0, 2.0);
            poly(&[(5.5, 15.0), (4.5, 14.0), (4.5, 5.5), (5.5, 4.5), (14.0, 4.5), (15.0, 5.5)]);
        }
        Icon::Plug => {
            line(12.0, 21.0, 12.0, 16.0);
            line(9.0, 4.0, 9.0, 8.0);
            line(15.0, 4.0, 15.0, 8.0);
            poly(&[(6.5, 8.0), (17.5, 8.0), (17.5, 11.5), (15.0, 15.5), (9.0, 15.5), (6.5, 11.5), (6.5, 8.0)]);
        }
        Icon::Sparkles => {
            poly(&[(12.0, 3.5), (13.8, 9.5), (19.5, 11.5), (13.8, 13.5), (12.0, 19.5), (10.2, 13.5), (4.5, 11.5), (10.2, 9.5), (12.0, 3.5)]);
        }
        Icon::Sliders => {
            line(4.0, 7.0, 20.0, 7.0);
            line(4.0, 12.0, 20.0, 12.0);
            line(4.0, 17.0, 20.0, 17.0);
            painter.circle_filled(p(9.0, 7.0), 2.1 * s, color);
            painter.circle_filled(p(15.0, 12.0), 2.1 * s, color);
            painter.circle_filled(p(10.5, 17.0), 2.1 * s, color);
        }
        Icon::RefreshCw => {
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let a = -0.35 * std::f32::consts::PI + t * 1.55 * std::f32::consts::PI;
                    p(12.0 + 7.2 * a.cos(), 12.0 + 7.2 * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
            poly(&[(15.5, 4.0), (19.0, 4.0), (19.0, 7.5)]);
        }
        Icon::Info => {
            painter.circle_stroke(p(12.0, 12.0), 8.5 * s, stroke);
            line(12.0, 11.2, 12.0, 16.2);
            painter.circle_filled(p(12.0, 8.2), 1.0 * s, color);
        }
        Icon::Clock => {
            painter.circle_stroke(p(12.0, 12.0), 8.5 * s, stroke);
            poly(&[(12.0, 7.5), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::AlertTriangle => {
            poly(&[(12.0, 3.5), (21.0, 19.5), (3.0, 19.5), (12.0, 3.5)]);
            line(12.0, 9.5, 12.0, 13.8);
            painter.circle_filled(p(12.0, 16.6), 1.0 * s, color);
        }
    }
}

/// Paints a smooth desktop-style circular spinner arc (10 segments) at `center`.
pub fn paint_spinner(painter: &Painter, center: Pos2, radius: f32, color: Color32, time_sec: f64) {
    // Faint track ring
    painter.circle_stroke(center, radius, Stroke::new(1.5, color.gamma_multiply(0.22)));
    // Rotating 210-degree arc
    let start = (time_sec * 4.8) as f32;
    let sweep = TAU * 0.55;
    let steps = 12;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = start + sweep * (i as f32 / steps as f32);
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
}

/// Paints desktop TPUI's amber double-ring indicator for `NeedsInput`.
pub fn paint_waiting_ring(painter: &Painter, center: Pos2, color: Color32) {
    painter.circle_stroke(center, 5.0, Stroke::new(1.3, color.gamma_multiply(0.55)));
    painter.circle_filled(center, 2.6, color);
}

/// Paints an agent status indicator matching desktop TPUI (`Running` spinner, `NeedsInput` ring,
/// `Unread` emerald dot, `Error` red dot, `Idle` muted dot).
pub fn paint_agent_status(
    painter: &Painter,
    palette: Palette,
    center: Pos2,
    status: AgentStatus,
    unread: bool,
    time_sec: f64,
) {
    match status {
        AgentStatus::Initializing | AgentStatus::Running => {
            paint_spinner(painter, center, 5.0, palette.dot_running, time_sec);
        }
        AgentStatus::NeedsInput => {
            paint_waiting_ring(painter, center, palette.dot_warning);
        }
        AgentStatus::Error => {
            painter.circle_filled(center, 3.6, palette.dot_danger);
        }
        AgentStatus::Idle | AgentStatus::Closed => {
            let color = if unread {
                palette.dot_success
            } else {
                palette.dot_idle
            };
            painter.circle_filled(center, if unread { 3.5 } else { 2.8 }, color);
        }
    }
}

/// Paints a deterministic colored rounded square workspace identity badge (like `A`, `C`, `S` in
/// desktop TPUI's sidebar header and workspace list).
pub fn paint_workspace_badge(painter: &Painter, center: Pos2, size: f32, name: &str) {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let fill = identity_color(name);
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('W', |c| c.to_ascii_uppercase());
    let mut buf = [0u8; 4];
    let text = initial.encode_utf8(&mut buf);
    painter.text(
        center + Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        text,
        ui_font(Weight::Bold, (size * 0.62).clamp(9.0, 13.0)),
        Color32::WHITE,
    );
}

/// Paints a compact 5-block git diffstat bar (green added + red removed blocks).
pub fn paint_diffstat_blocks(
    painter: &Painter,
    palette: Palette,
    left_center: Pos2,
    added: usize,
    removed: usize,
) -> f32 {
    let total = added + removed;
    if total == 0 {
        return 0.0;
    }
    let slots = 5usize;
    let add_slots = if added == 0 {
        0
    } else if removed == 0 {
        slots
    } else {
        ((added * slots + total / 2) / total).clamp(1, slots - 1)
    };
    let mut x = left_center.x;
    for idx in 0..slots {
        let color = if idx < add_slots {
            palette.diff_add_text
        } else {
            palette.diff_del_text
        };
        let rect = Rect::from_min_size(Pos2::new(x, left_center.y - 3.5), Vec2::new(3.5, 7.0));
        painter.rect_filled(rect, CornerRadius::same(1), color);
        x += 5.0;
    }
    x - left_center.x
}
