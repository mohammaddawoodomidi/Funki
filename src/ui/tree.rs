// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Progress Tree tab: a painted tree that grows with the cards learned and wilts after a
//! long break from study. The size comes from `core::tree::growth`, the health from
//! `core::tree::health`; this file only draws them and explains them in words.

use super::i18n::{t, tf};
use super::theme::mix;
use super::widgets::{self, bold_text};
use super::tree_care::{self, Act, Care, Kind};
use super::{App, Screen, icons};
use funki::core::garden::Fruit;
use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use funki::core::milestones;
use funki::core::stats;
use funki::core::tree::{self, Condition, Growth, Health};
use std::time::Duration;

const STAGE_KEYS: [&str; 8] = [
    "tree.stage0",
    "tree.stage1",
    "tree.stage2",
    "tree.stage3",
    "tree.stage4",
    "tree.stage5",
    "tree.stage6",
    "tree.stage7",
];

/// The deepest generation of branches that is drawn.
const MAX_DEPTH: u32 = 6;
/// While the plant food is poured, the tree starts to grow after this many seconds and the
/// sparkles last this long.
const GROW_AFTER: f32 = 3.6;
const GROW_SECONDS: f32 = 3.2;
/// Smoothed frame time (seconds) above which the lighter scene is used, and below which the full one returns.
const LITE_ON: f32 = 0.026;
const LITE_OFF: f32 = 0.019;

/// What the tab remembers between frames. Nothing here is saved.
#[derive(Default)]
pub struct State {
    /// The card count the drawing has grown to so far (it eases toward the real count).
    shown: Option<f32>,
    /// Days with study, refreshed now and then rather than every frame.
    days: Vec<i32>,
    days_at: f64,
    /// The frame number of the last frame that drew the tree. Any frame that drew something else
    /// in between means the tab was left and has now been opened again.
    last_frame: Option<u64>,
    /// Smoothed time between frames (seconds), to notice a machine that cannot keep up.
    frame_time: f32,
    /// Leave out the extras (rays, petals, sparkles) until the machine catches up.
    lite: bool,
    /// The sun and moon, looked up on the clock now and then rather than every frame.
    sky: Option<(f64, Sky)>,
    /// The care being played: watering, feeding or picking fruit.
    pub(super) act: Option<Act>,
    /// What was just done, shown under the picture when motion is reduced and nothing plays.
    notice: Option<String>,
}

pub(super) fn rnd(seed: u64, a: u64) -> f32 {
    let mut x = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

pub(super) fn new_seed() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1).hash(&mut h);
    std::process::id().hash(&mut h);
    h.finish() | 1
}

pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Leaf colour from lush green down to dry brown.
fn leaf_color(vigor: f32, variation: f32, night: f32) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 5] = [(0.0, [122, 88, 56]), (0.2, [172, 112, 56]), (0.45, [204, 176, 66]), (0.7, [128, 176, 72]), (1.0, [72, 158, 84])];
    let v = vigor.clamp(0.0, 1.0);
    let i = STOPS.windows(2).position(|w| v <= w[1].0).unwrap_or(3);
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    let k = ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let base = mix(rgb(a.1[0], a.1[1], a.1[2]), rgb(b.1[0], b.1[1], b.1[2]), k);
    let base = mix(base, rgb(150, 210, 110), variation * 0.28 * vigor);
    mix(base, rgb(8, 18, 30), 0.2 * night)
}

struct Scene<'a> {
    painter: &'a Painter,
    growth: Growth,
    vigor: f32,
    /// How far branches and leaves hang down (radians).
    droop: f32,
    time: f32,
    wind: f32,
    seed: u64,
    height: f32,
    night: f32,
    bark: Color32,
    fruit: Fruit,
    /// How much of the fruit the tree bears is still on it (picked fruit is gone until tomorrow).
    ripe: f32,
    /// Every leaf goes into one mesh, drawn with a single call at the end. Thousands of separate
    /// shapes would each be tessellated and anti-aliased every frame; this costs a fraction.
    leaves: std::cell::RefCell<Mesh>,
}

impl Scene<'_> {
    fn leaf(&self, base: Pos2, angle: f32, len: f32, color: Color32) {
        let dir = vec2(angle.sin(), -angle.cos());
        let side = vec2(-dir.y, dir.x);
        let w = len * 0.38;
        let mut mesh = self.leaves.borrow_mut();
        let first = mesh.vertices.len() as u32;
        let tip = color;
        // A slightly lighter edge on the far side gives the leaf a soft, rounded look.
        let rim = mix(color, Color32::WHITE, 0.10);
        for (p, c) in [
            (base, color),
            (base + dir * len * 0.3 + side * w * 0.9, rim),
            (base + dir * len * 0.7 + side * w, rim),
            (base + dir * len, tip),
            (base + dir * len * 0.7 - side * w, color),
            (base + dir * len * 0.3 - side * w * 0.9, color),
        ] {
            mesh.colored_vertex(p, c);
        }
        for i in 1..5 {
            mesh.add_triangle(first, first + i, first + i + 1);
        }
    }

    /// Draws all the leaves collected so far.
    fn flush(&self) {
        let mesh = std::mem::take(&mut *self.leaves.borrow_mut());
        if !mesh.is_empty() {
            self.painter.add(Shape::mesh(mesh));
        }
    }

    fn limb(&self, from: Pos2, to: Pos2, w0: f32, w1: f32, color: Color32) {
        let dir = (to - from).normalized();
        let side = vec2(-dir.y, dir.x);
        let points = vec![from + side * w0 / 2.0, to + side * w1 / 2.0, to - side * w1 / 2.0, from - side * w0 / 2.0];
        self.painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        if w0 > 3.0 {
            self.painter.circle_filled(to, w1 / 2.0, color);
        }
    }

    /// A narrow band along a limb, `off` and `wd` giving its offset and width at each end.
    fn strip(&self, from: Pos2, to: Pos2, n: Vec2, off: [f32; 2], wd: [f32; 2], color: Color32) {
        let points = vec![from + n * (off[0] - wd[0] / 2.0), to + n * (off[1] - wd[1] / 2.0), to + n * (off[1] + wd[1] / 2.0), from + n * (off[0] + wd[0] / 2.0)];
        self.painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    /// How many leaves survive: all while healthy, none when withered.
    fn keep(&self) -> f32 {
        ((self.vigor - 0.05) / 0.6).clamp(0.0, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn branch(&self, id: u64, origin: Pos2, angle: f32, depth: u32, len: f32, width: f32, scale: f32) {
        let g = &self.growth;
        let sway = (self.time * 1.1 + id as f32 * 0.7).sin() * 0.022 * self.wind * (1.0 + depth as f32 * 0.35);
        let theta = (angle + sway).clamp(-2.7, 2.7);
        let dir = vec2(theta.sin(), -theta.cos());
        let l = len * scale;
        let end = origin + dir * l;
        let fat = 0.35 + 0.65 * scale;
        let (w0, w1) = ((width * fat).max(1.4), (width * fat * 0.72).max(1.1));
        let young = depth == 0 && g.trunk < 0.55;
        let color = if young { mix(rgb(96, 168, 88), self.bark, smooth(0.2, 0.55, g.trunk)) } else if depth >= 4 { mix(self.bark, rgb(120, 96, 70), 0.3) } else { self.bark };
        self.limb(origin, end, w0, w1, color);
        if depth <= 1 && w0 > 5.0 {
            // Light from the upper left: a shaded side, a lit side and a few cracks in the bark.
            let n = vec2(-dir.y, dir.x);
            self.strip(origin, end, n, [0.3 * w0, 0.3 * w1], [0.3 * w0, 0.3 * w1], mix(color, rgb(28, 18, 12), 0.28));
            self.strip(origin, end, n, [-0.3 * w0, -0.3 * w1], [0.2 * w0, 0.2 * w1], mix(color, Color32::WHITE, 0.17 * self.vigor.max(0.3)));
            if depth == 0 && w0 > 8.0 {
                let crack = mix(color, rgb(24, 16, 10), 0.5).gamma_multiply(0.8);
                for k in 0..6u64 {
                    let at = 0.12 + 0.8 * rnd(self.seed, 800 + k);
                    let p = origin + dir * l * at;
                    let half = w0 * (0.12 + 0.2 * rnd(self.seed, 820 + k));
                    let off = (rnd(self.seed, 840 + k) - 0.5) * w0 * 0.3;
                    self.painter.line_segment([p + n * (off - half), p + n * (off + half) + dir * w0 * 0.25], Stroke::new(1.2, crack));
                }
            }
        }

        let child_scale = (g.levels - (depth + 1) as f32).clamp(0.0, 1.0);
        if depth < MAX_DEPTH && child_scale > 0.0 {
            let droop = self.droop * (0.2 + 0.12 * depth as f32);
            let specs: &[(f32, f32)] = if depth == 0 { &[(1.0, 0.04), (0.62, -0.66), (0.80, 0.66)] } else { &[(1.0, 0.46), (0.68, -0.52)] };
            for (k, &(at, offset)) in specs.iter().enumerate() {
                let r = rnd(self.seed, id * 7 + k as u64 + 1);
                // Branches reach back toward the light, so a healthy crown stays round.
                let mut a = theta * (0.84 + 0.14 * (1.0 - self.vigor)) + offset * (0.85 + 0.3 * r) + (r - 0.5) * 0.18;
                a += droop * if a >= 0.0 { 1.0 } else { -1.0 };
                let start = origin + dir * l * at;
                self.branch(id * 4 + k as u64 + 1, start, a, depth + 1, len * 0.76 * (0.88 + 0.24 * r), width * 0.64, child_scale);
            }
        }

        if depth >= 1 && g.leaves > 0.0 {
            let tip_extra = if depth >= MAX_DEPTH { 2.0 } else { 2.0 * (1.0 - child_scale) };
            let base = 1.0 + if depth >= 3 { 1.0 } else { 0.0 };
            let count = ((base + tip_extra) * (0.35 + 0.65 * g.leaves)).round().max(1.0) as u64;
            let size = self.height * 0.043 * (0.7 + 0.3 * g.leaves) * scale.sqrt();
            for i in 0..count {
                let h = rnd(self.seed, id * 31 + i + 11);
                if h > self.keep() {
                    continue;
                }
                let tip = i == count - 1 && tip_extra > 0.0;
                let along = if tip { 1.0 } else { 0.45 + 0.55 * rnd(self.seed, id * 31 + i + 101) };
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let spread = 0.5 + 0.55 * rnd(self.seed, id * 31 + i + 201);
                let mut a = if tip { theta } else { theta + side * spread };
                a += self.droop * 0.9 * if a >= 0.0 { 1.0 } else { -1.0 };
                let color = leaf_color(self.vigor, rnd(self.seed, id * 31 + i + 301), self.night);
                self.leaf(origin + dir * l * along, a, size * (0.75 + 0.5 * h), color);
            }
        }
        if depth >= 4 && g.fruit > 0.0 {
            let h = rnd(self.seed, id * 13 + 5);
            let keep = ((self.vigor - 0.4) / 0.3).clamp(0.0, 1.0);
            // Fruit that has been picked is gone from the tree until tomorrow: the ones that go are
            // always the same, so what is left does not shuffle.
            if h < g.fruit * 0.85 * self.ripe && rnd(self.seed, id * 13 + 6) < keep {
                let r = self.height * 0.0145 * (0.8 + 0.4 * g.fruit);
                let c = end + vec2(0.0, r * 1.3);
                tree_care::fruit(self.painter, self.fruit, c, r, (rnd(self.seed, id * 13 + 7) - 0.5) * 0.7, self.night);
            }
        }
    }
}

/// Paints a gradient inside the rounded canvas: a fan of triangles whose corner colours follow
/// the height, which blends exactly like a vertical gradient.
fn gradient_card(painter: &Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let at = |y: f32| mix(top, bottom, ((y - rect.top()) / rect.height()).clamp(0.0, 1.0));
    let mut outline = Vec::new();
    for (corner, start) in [(rect.right_top() + vec2(-radius, radius), -90.0f32), (rect.right_bottom() + vec2(-radius, -radius), 0.0), (rect.left_bottom() + vec2(radius, -radius), 90.0), (rect.left_top() + vec2(radius, radius), 180.0)] {
        for step in 0..=6 {
            let a = (start + 15.0 * step as f32).to_radians();
            outline.push(corner + vec2(a.cos(), a.sin()) * radius);
        }
    }
    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.colored_vertex(center, at(center.y));
    for p in &outline {
        mesh.colored_vertex(*p, at(p.y));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

/// How far the rounded bottom corners cut into a column at `x`.
fn corner_cut(rect: Rect, radius: f32, x: f32) -> f32 {
    let from_edge = (x - rect.left()).min(rect.right() - x);
    if from_edge >= radius {
        0.0
    } else {
        let dx = radius - from_edge.max(0.0);
        radius - (radius * radius - dx * dx).max(0.0).sqrt()
    }
}

/// A hill: a strip from a wavy top down to the (rounded) bottom of the canvas.
fn hill(painter: &Painter, rect: Rect, radius: f32, top_y: f32, wave: f32, phase: f32, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let steps = ((rect.width() / 8.0).ceil() as usize).max(2);
    let low = |y: f32| mix(top, bottom, ((y - top_y) / (rect.bottom() - top_y + 1.0)).clamp(0.0, 1.0));
    for i in 0..=steps {
        let x = rect.left() + rect.width() * i as f32 / steps as f32;
        let y = top_y + wave * ((x - rect.left()) / rect.width() * 5.5 + phase).sin();
        let floor = rect.bottom() - corner_cut(rect, radius, x);
        mesh.colored_vertex(pos2(x, y), low(y));
        mesh.colored_vertex(pos2(x, floor), low(floor));
        if i > 0 {
            let k = 2 * i as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// What the scenery needs to know about the picture and the tree's condition.
struct Env {
    rect: Rect,
    time: f32,
    animate: bool,
    seed: u64,
    dark: bool,
    /// 0.0 in full daylight to 1.0 at night, passing smoothly through dawn and dusk.
    night: f32,
    /// Draw fewer extras: the machine cannot keep up with the full scene.
    lite: bool,
    vigor: f32,
    learned: f32,
    ground_y: f32,
    /// Where the trunk stands, and how much ground around it is kept clear.
    base: Pos2,
    clear: f32,
}

impl Env {
    fn h(&self) -> f32 {
        self.rect.height()
    }
    fn w(&self) -> f32 {
        self.rect.width()
    }
    fn sad(&self) -> f32 {
        1.0 - self.vigor
    }
    /// A random place on the ground, away from the trunk.
    fn spot(&self, k: u64, depth: f32) -> Pos2 {
        let mut x = self.rect.left() + 0.04 * self.w() + rnd(self.seed, k) * 0.92 * self.w();
        if (x - self.base.x).abs() < self.clear {
            x += if x >= self.base.x { self.clear } else { -self.clear };
        }
        pos2(x.clamp(self.rect.left() + 8.0, self.rect.right() - 8.0), self.ground_y + (rnd(self.seed, k + 5000) * depth - 0.012) * self.h())
    }
}

/// Mountains far away: pale, so they sit behind everything else.
fn mountains(painter: &Painter, e: &Env, radius: f32, sky_bottom: Color32, dull: f32) {
    let (h, rect) = (e.h(), e.rect);
    let tone = mix(rgb(150, 184, 216), rgb(40, 52, 92), e.night);
    let tone = mix(tone, mix(rgb(176, 180, 188), rgb(44, 46, 58), e.night), dull);
    for (up, wave, phase, haze) in [(0.23, 0.07, 0.4, 0.62), (0.185, 0.05, 2.3, 0.42)] {
        let top = mix(tone, sky_bottom, haze);
        let bottom = mix(top, sky_bottom, 0.5);
        hill(painter, rect, radius, e.ground_y - h * up, h * wave, phase, top, bottom);
    }
}

/// Soft shafts of light from the sun while the tree is doing well.
fn sun_rays(painter: &Painter, e: &Env, orb: Pos2) {
    let strength = ((e.vigor - 0.45) / 0.4).clamp(0.0, 1.0) * (1.0 - e.night).powi(2);
    if e.lite || strength <= 0.01 {
        return;
    }
    let drift = if e.animate { (e.time * 0.12).sin() * 0.06 } else { 0.0 };
    for i in 0..5u64 {
        let a = 1.75 + i as f32 * 0.17 + drift;
        let len = e.h() * (0.7 + 0.25 * rnd(e.seed, i + 60));
        let spread = 0.045 + 0.03 * rnd(e.seed, i + 70);
        let dir = |t: f32| vec2(t.cos(), t.sin());
        let alpha = (22.0 * strength) as u8;
        let mut mesh = Mesh::default();
        mesh.colored_vertex(orb, Color32::from_rgba_unmultiplied(255, 240, 190, alpha));
        mesh.colored_vertex(orb + dir(a - spread) * len, Color32::from_rgba_unmultiplied(255, 240, 190, 0));
        mesh.colored_vertex(orb + dir(a + spread) * len, Color32::from_rgba_unmultiplied(255, 240, 190, 0));
        mesh.add_triangle(0, 1, 2);
        painter.add(Shape::mesh(mesh));
    }
}

/// A few birds crossing the sky; they appear once there is something growing to visit.
fn birds(painter: &Painter, e: &Env) {
    if e.dark || e.vigor < 0.45 || e.learned < 150.0 {
        return;
    }
    let count = (1.0 + e.learned / 900.0).min(4.0) as u64;
    for i in 0..count {
        let span = e.w() + 80.0;
        let speed = 14.0 + 8.0 * rnd(e.seed, i + 80);
        let t = if e.animate { e.time } else { 0.0 };
        let x = e.rect.left() - 40.0 + (rnd(e.seed, i + 81) * span + t * speed).rem_euclid(span);
        let y = e.rect.top() + e.h() * (0.12 + 0.2 * rnd(e.seed, i + 82)) + (t * 0.8 + i as f32).sin() * 5.0;
        let flap = if e.animate { (t * 6.0 + i as f32 * 1.7).sin() } else { 0.3 };
        let s = e.h() * 0.016 * (0.8 + 0.5 * rnd(e.seed, i + 83));
        let c = Color32::from_rgb(54, 62, 84).gamma_multiply(0.85);
        let tip = vec2(s * 1.5, -s * (0.2 + 0.7 * flap));
        painter.line_segment([pos2(x, y), pos2(x, y) + tip], Stroke::new(1.5, c));
        painter.line_segment([pos2(x, y), pos2(x, y) + vec2(-tip.x, tip.y)], Stroke::new(1.5, c));
    }
}

/// Blades of grass along the ground, sway in the wind and turn dry when the tree is unwell.
fn grass_blades(painter: &Painter, e: &Env, front: bool) {
    let (h, w) = (e.h(), e.w());
    let count = ((w / if front { 16.0 } else { 9.0 }) as u64).clamp(10, 90) / if e.lite { 2 } else { 1 };
    let fresh = mix(rgb(96, 172, 84), rgb(52, 130, 84), e.night);
    let dry = mix(rgb(176, 150, 86), rgb(110, 100, 66), e.night);
    let color = mix(fresh, dry, e.sad() * 0.85);
    let shade = mix(color, mix(rgb(40, 100, 60), rgb(10, 30, 24), e.night), 0.35);
    for i in 0..count {
        let k = i + if front { 6000 } else { 6500 };
        let p = e.spot(k, if front { 0.14 } else { 0.06 });
        if front && (p.x - e.base.x).abs() < e.clear * 0.6 {
            continue;
        }
        let tall = h * (0.016 + 0.024 * rnd(e.seed, k + 1)) * (1.0 - 0.35 * e.sad());
        let sway = if e.animate { (e.time * 1.3 + p.x * 0.05).sin() * 0.25 * (0.3 + 0.7 * e.vigor) } else { 0.0 };
        let lean = (rnd(e.seed, k + 2) - 0.5) * 0.5 + sway + e.sad() * 0.3;
        let tip = p + vec2(lean * tall, -tall);
        painter.line_segment([p, tip], Stroke::new(if front { 2.0 } else { 1.6 }, if i % 3 == 0 { shade } else { color }));
    }
}

/// Wild flowers that open as the learner's count grows, and close up when the tree suffers.
fn flowers(painter: &Painter, e: &Env) {
    let open = ((e.vigor - 0.35) / 0.35).clamp(0.0, 1.0);
    let count = (e.learned / 260.0).min(14.0) as u64;
    if open <= 0.0 || count == 0 {
        return;
    }
    let palette = [rgb(246, 138, 170), rgb(250, 250, 244), rgb(252, 206, 84), rgb(176, 148, 238), rgb(255, 160, 96)];
    for i in 0..count {
        let k = 7000 + i * 3;
        let p = e.spot(k, 0.11);
        let sway = if e.animate { (e.time * 1.2 + i as f32).sin() * 1.6 } else { 0.0 };
        let tall = e.h() * (0.03 + 0.025 * rnd(e.seed, k + 1)) * open;
        let head = p + vec2(sway, -tall);
        painter.line_segment([p, head], Stroke::new(1.6, if e.dark { rgb(52, 120, 84) } else { rgb(84, 156, 80) }));
        let petal = palette[(rnd(e.seed, k + 2) * palette.len() as f32) as usize % palette.len()];
        let petal = if e.dark { mix(petal, rgb(40, 50, 90), 0.22) } else { petal };
        let r = e.h() * 0.0085 * open;
        for a in 0..5 {
            let ang = a as f32 * std::f32::consts::TAU / 5.0 + rnd(e.seed, k + 3) * 3.0;
            painter.circle_filled(head + vec2(ang.cos(), ang.sin()) * r * 1.2, r, petal);
        }
        painter.circle_filled(head, r * 0.8, rgb(250, 196, 70));
    }
}

/// A couple of toadstools at the foot of the tree once it has grown a little.
fn mushrooms(painter: &Painter, e: &Env) {
    if e.learned < 120.0 || e.vigor < 0.3 {
        return;
    }
    let scale = e.h() * 0.012 * (0.8 + 0.6 * smooth(120.0, 2000.0, e.learned));
    for (i, (dx, size)) in [(-1.0f32, 1.0f32), (1.25, 0.7), (-1.6, 0.55)].into_iter().enumerate() {
        if i == 2 && e.learned < 900.0 {
            continue;
        }
        let foot = pos2(e.base.x + dx * e.clear * 0.95, e.ground_y + e.h() * (0.034 + 0.012 * i as f32));
        let r = scale * size;
        painter.rect_filled(Rect::from_center_size(foot + vec2(0.0, -r * 0.7), vec2(r * 0.8, r * 1.5)), r * 0.3, if e.dark { rgb(190, 184, 170) } else { rgb(238, 230, 214) });
        let cap = (0..=12)
            .map(|j| {
                let a = std::f32::consts::PI * j as f32 / 12.0;
                foot + vec2(-a.cos() * r * 1.5, -r * 1.4 - a.sin() * r * 1.1)
            })
            .collect();
        painter.add(Shape::convex_polygon(cap, if e.dark { rgb(186, 70, 76) } else { rgb(214, 70, 74) }, Stroke::NONE));
        for (ox, oy) in [(-0.6f32, -1.9f32), (0.5, -2.1), (0.0, -1.6)] {
            painter.circle_filled(foot + vec2(ox * r, oy * r), r * 0.2, Color32::from_white_alpha(220));
        }
    }
}

/// Butterflies in the daytime, once there are flowers for them.
fn butterflies(painter: &Painter, e: &Env) {
    if e.dark || e.vigor < 0.55 || e.learned < 500.0 {
        return;
    }
    let count = (e.learned / 1500.0).min(2.0).ceil() as u64;
    for i in 0..count {
        let t = if e.animate { e.time } else { 0.0 };
        let cx = e.rect.left() + e.w() * (0.2 + 0.6 * rnd(e.seed, 8100 + i));
        let x = cx + (t * 0.35 + i as f32 * 2.0).sin() * e.w() * 0.12;
        let y = e.ground_y - e.h() * (0.1 + 0.08 * rnd(e.seed, 8200 + i)) + (t * 0.9 + i as f32).cos() * e.h() * 0.03;
        let flap = if e.animate { (t * 11.0 + i as f32).sin().abs() } else { 0.7 };
        let wing = e.h() * 0.012;
        let color = if i == 0 { rgb(250, 160, 76) } else { rgb(120, 170, 248) };
        for side in [-1.0f32, 1.0] {
            painter.add(Shape::ellipse_filled(pos2(x + side * wing * 0.8 * (0.35 + 0.65 * flap), y - wing * 0.3), vec2(wing * (0.25 + 0.75 * flap), wing), color));
        }
        painter.line_segment([pos2(x, y - wing * 0.7), pos2(x, y + wing * 0.8)], Stroke::new(1.6, rgb(60, 44, 40)));
    }
}

/// Fireflies drifting about at night while the tree is well.
fn fireflies(painter: &Painter, e: &Env) {
    if e.night < 0.5 || e.vigor < 0.3 {
        return;
    }
    let fade = smooth(0.5, 0.9, e.night);
    let count = ((6.0 + 12.0 * e.vigor) * if e.lite { 0.5 } else { 1.0 }) as u64;
    for i in 0..count {
        let t = if e.animate { e.time } else { 0.0 };
        let home = pos2(e.rect.left() + e.w() * (0.08 + 0.84 * rnd(e.seed, 8300 + i)), e.ground_y - e.h() * (0.02 + 0.3 * rnd(e.seed, 8400 + i)));
        let p = home + vec2((t * 0.5 + i as f32 * 1.9).sin() * 14.0, (t * 0.7 + i as f32 * 2.7).cos() * 9.0);
        let glow = if e.animate { 0.5 + 0.5 * (t * 2.1 + i as f32 * 3.1).sin() } else { 0.8 };
        painter.circle_filled(p, 6.0, Color32::from_rgba_unmultiplied(200, 255, 120, (26.0 * glow * fade) as u8));
        painter.circle_filled(p, 2.0, Color32::from_rgba_unmultiplied(236, 255, 170, (230.0 * glow * fade) as u8));
    }
}

/// A band of colour that fades in from nothing at `top` to full strength at `bottom`.
fn glow_band(painter: &Painter, rect: Rect, top: f32, bottom: f32, color: Color32) {
    let clear = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(pos2(rect.left(), top), clear);
    mesh.colored_vertex(pos2(rect.right(), top), clear);
    mesh.colored_vertex(pos2(rect.right(), bottom), color);
    mesh.colored_vertex(pos2(rect.left(), bottom), color);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Gusts of wind: 0.0 most of the time, swelling to 1.0 now and then.
fn gust(time: f32) -> f32 {
    ((time * 0.21).sin() * (time * 0.53 + 1.0).sin()).max(0.0)
}

/// Petals drifting across on the wind by day while the tree is well.
fn petals(painter: &Painter, e: &Env) {
    if e.night > 0.5 || e.vigor < 0.55 || e.learned < 100.0 || e.lite || !e.animate {
        return;
    }
    let count = (2.0 + e.learned / 150.0).min(12.0) as u64;
    let gust = gust(e.time);
    let palette = [rgb(250, 190, 206), rgb(255, 244, 232), rgb(252, 226, 150)];
    for i in 0..count {
        let span = e.w() + 60.0;
        let speed = 9.0 + 7.0 * rnd(e.seed, i + 8500);
        let x = e.rect.left() - 30.0 + (rnd(e.seed, i + 8510) * span + e.time * speed).rem_euclid(span) + gust * 26.0;
        let fall = (e.time * (0.025 + 0.02 * rnd(e.seed, i + 8520)) + rnd(e.seed, i + 8530)).rem_euclid(1.0);
        let top = e.rect.top() + e.h() * 0.2;
        let y = top + (e.ground_y - top) * fall + (e.time * 1.4 + i as f32 * 2.3).sin() * 7.0;
        let tilt = e.time * 1.7 + i as f32;
        let size = e.h() * 0.0075 * (0.8 + 0.5 * rnd(e.seed, i + 8540));
        let color = palette[(rnd(e.seed, i + 8550) * 3.0) as usize % 3];
        let edge = (fall * (1.0 - fall) * 5.0).min(1.0);
        painter.add(Shape::ellipse_filled(pos2(x, y), vec2(size * (0.5 + 0.5 * tilt.cos().abs()), size * 0.6), color.gamma_multiply(0.85 * edge)));
    }
}

/// Four-pointed stars that appear, twinkle and fade inside an ellipse.
#[allow(clippy::too_many_arguments)]
pub(super) fn sparkles(painter: &Painter, center: Pos2, rx: f32, ry: f32, t: f32, count: u64, strength: f32, seed: u64, color: Color32) {
    for i in 0..count {
        let period = 1.3 + 1.5 * rnd(seed, i + 1);
        let local = (t + rnd(seed, i + 2) * period).rem_euclid(period) / period;
        let cycle = (t / period + rnd(seed, i + 2)).floor() as u64;
        let (a, d) = (rnd(seed, i * 17 + cycle + 3) * std::f32::consts::TAU, rnd(seed, i * 17 + cycle + 4).sqrt());
        let alpha = (std::f32::consts::PI * local).sin().powi(2) * strength;
        if alpha < 0.03 {
            continue;
        }
        let at = center + vec2(a.cos() * rx * d, a.sin() * ry * d - local * 10.0);
        let size = 3.0 + 5.0 * rnd(seed, i + 5) * alpha;
        let c = color.gamma_multiply(alpha);
        painter.line_segment([at - vec2(size, 0.0), at + vec2(size, 0.0)], Stroke::new(1.4, c));
        painter.line_segment([at - vec2(0.0, size), at + vec2(0.0, size)], Stroke::new(1.4, c));
        painter.circle_filled(at, size * 0.35, c);
    }
}

/// "+12 cards" rising above the crown, shown when the tree has grown since the last visit.
fn gain_label(painter: &Painter, at: Pos2, text: &str, since: f32) {
    let fade = smooth(0.0, 0.4, since) * (1.0 - smooth(3.2, 4.4, since));
    if fade <= 0.0 {
        return;
    }
    let at = at - vec2(0.0, 26.0 * smooth(0.0, 4.4, since));
    let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(19.0), Color32::WHITE.gamma_multiply(fade));
    let pill = Rect::from_center_size(at, galley.size() + vec2(26.0, 14.0));
    painter.rect_filled(pill, pill.height() / 2.0, rgb(214, 150, 30).gamma_multiply(0.92 * fade));
    painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

/// Where the sun and moon are, from the computer's clock.
#[derive(Clone, Copy)]
struct Sky {
    /// 0.0 at night to 1.0 by day, changing smoothly through dawn and dusk.
    day: f32,
    /// How far the sun (by day) or moon (by night) has crossed the sky.
    progress: f32,
}

impl Sky {
    fn at(minutes: u32) -> Self {
        Self { day: tree::daylight(minutes), progress: tree::sky_progress(minutes) }
    }
}

struct Frame {
    rect: Rect,
    time: f32,
    animate: bool,
    /// The care being played (watering, feeding, picking) and the seconds it has been going.
    act: Option<(Kind, f32)>,
    fruit: Fruit,
    /// 0 to 1: how much of the fruit load is still on the tree.
    ripe: f32,
    /// Fruit in the basket.
    basket: u32,
    sky: Sky,
    /// The machine is slow: leave out the extras.
    lite: bool,
    /// Seconds since the tree started growing on this visit (sparkles).
    growing: Option<f32>,
    /// The "+N" label and how long ago it appeared.
    gained: Option<(String, f32)>,
}

#[allow(clippy::too_many_lines)]
/// Minutes after midnight on the computer's clock.
fn local_minutes() -> u32 {
    #[cfg(feature = "dev")]
    if let Some(hour) = std::env::var("FUNKI_DEV_HOUR").ok().and_then(|v| v.parse::<u32>().ok()) {
        return hour * 60;
    }
    use chrono::Timelike;
    let now = chrono::Local::now();
    now.hour() * 60 + now.minute()
}

fn paint(painter: &Painter, frame: &Frame, growth: Growth, health: Health, seed: u64, learned: f32) {
    let rect = frame.rect;
    let (w, h) = (rect.width(), rect.height());
    let vigor = health.vigor;
    let sad = 1.0 - vigor;
    let radius = 18.0;
    let time = frame.time;
    let day = frame.sky.day;
    let night = 1.0 - day;
    let dark = night > 0.5;
    // 0.0 in full day or night, 1.0 in the middle of dawn or dusk.
    let twilight = 4.0 * day * night;

    // Sky: bright when the tree is well, dull and grey when it is not, warm at dawn and dusk.
    let (day_top, day_bottom, night_top, night_bottom) = (rgb(112, 178, 236), rgb(214, 238, 250), rgb(14, 20, 46), rgb(40, 54, 92));
    let warm = twilight * (1.0 - sad * 0.8);
    let top = mix(mix(day_top, night_top, night), rgb(150, 110, 170), 0.30 * warm);
    let bottom = mix(mix(day_bottom, night_bottom, night), rgb(255, 172, 108), 0.62 * warm);
    let grey = (mix(rgb(160, 166, 176), rgb(26, 28, 38), night), mix(rgb(210, 208, 204), rgb(52, 54, 64), night));
    let dull = (sad * 0.8).clamp(0.0, 0.8);
    let (sky_top, sky_bottom) = (mix(top, grey.0, dull), mix(bottom, grey.1, dull));
    gradient_card(painter, rect, radius, sky_top, sky_bottom);
    let painter = &painter.with_clip_rect(rect);
    let sky_at = |y: f32| mix(sky_top, sky_bottom, ((y - rect.top()) / h).clamp(0.0, 1.0));

    if night > 0.12 {
        let stars = if frame.lite { 12 } else { 22 };
        let visible = night * night * (1.0 - dull * 0.6);
        for i in 0..stars as u64 {
            let (x, y) = (rnd(seed, i + 900), rnd(seed, i + 950) * 0.55);
            let twinkle = if frame.animate { 0.55 + 0.45 * (time * 1.3 + i as f32).sin() } else { 0.8 };
            painter.circle_filled(pos2(rect.left() + x * w, rect.top() + y * h), 1.0 + rnd(seed, i + 990), Color32::from_white_alpha((150.0 * twinkle * visible) as u8));
        }
        // Now and then a shooting star.
        if frame.animate && !frame.lite && night > 0.8 {
            let period = 23.0;
            let local = (time + rnd(seed, 77) * period).rem_euclid(period) / 1.1;
            if local < 1.0 {
                let from = pos2(rect.left() + w * (0.15 + 0.5 * rnd(seed, 78)), rect.top() + h * (0.04 + 0.12 * rnd(seed, 79)));
                let head = from + vec2(1.0, 0.45) * w * 0.28 * local;
                let tail = head - vec2(1.0, 0.45) * w * 0.07 * local.min(1.0);
                let fade = (1.0 - local) * visible;
                painter.line_segment([tail, head], Stroke::new(2.0, Color32::from_white_alpha((200.0 * fade) as u8)));
                painter.circle_filled(head, 2.2, Color32::from_white_alpha((255.0 * fade) as u8));
            }
        }
    }
    // The sun by day and the moon by night cross the sky and rise and set behind the mountains.
    let p = frame.sky.progress;
    let orb = pos2(rect.left() + w * (0.10 + 0.80 * p), rect.top() + h * (0.58 - 0.46 * (std::f32::consts::PI * p).sin()));
    let r = h * 0.045;
    let shown = smooth(0.0, 0.06, p) * (1.0 - smooth(0.94, 1.0, p));
    if dark {
        let a = shown * (1.0 - dull * 0.4);
        painter.circle_filled(orb, r * 2.0, Color32::from_white_alpha((14.0 * a) as u8));
        painter.circle_filled(orb, r, mix(rgb(236, 236, 216), grey.1, dull).gamma_multiply(a));
        painter.circle_filled(orb + vec2(r * 0.45, -r * 0.2), r * 0.86, sky_at(orb.y).gamma_multiply(a.max(0.001)));
    } else {
        let low = 1.0 - (std::f32::consts::PI * p).sin();
        let sun = mix(mix(rgb(255, 214, 98), rgb(255, 150, 72), low * 0.85), rgb(236, 232, 220), dull);
        for (k, a) in [(3.2, 18u8), (2.3, 30), (1.6, 46)] {
            painter.circle_filled(orb, r * k, Color32::from_rgba_unmultiplied(sun.r(), sun.g(), sun.b(), (a as f32 * shown) as u8));
        }
        painter.circle_filled(orb, r, sun.gamma_multiply(shown));
    }
    let ground_y = rect.bottom() - h * 0.15;
    let base = pos2(rect.center().x, ground_y + h * 0.01);
    let view = 1.0 + 0.9 * (1.0 - smooth(0.0, 2500.0, learned));
    let env = Env { rect, time, animate: frame.animate, seed, dark, night, lite: frame.lite, vigor, learned, ground_y, base, clear: (h * 0.1).max(26.0) * (0.7 + 0.3 * view) };
    // Warm light low in the sky at dawn and dusk.
    if warm > 0.02 {
        glow_band(painter, rect, ground_y - h * 0.5, ground_y, Color32::from_rgba_unmultiplied(255, 150, 80, (70.0 * warm) as u8));
    }
    sun_rays(painter, &env, orb);
    // Clouds drift slowly; a sick tree gets a greyer, heavier sky.
    for i in 0..4u64 {
        let speed = 5.0 + 4.0 * rnd(seed, i + 40);
        let span = w + 220.0;
        let x = rect.left() - 110.0 + (rnd(seed, i + 30) * span + time * speed).rem_euclid(span);
        let y = rect.top() + h * (0.1 + 0.2 * rnd(seed, i + 50));
        let size = h * (0.045 + 0.03 * rnd(seed, i + 60));
        let tone = mix(mix(Color32::WHITE, rgb(255, 220, 190), warm * 0.7), rgb(70, 80, 110), night);
        let tone = mix(tone, mix(rgb(150, 156, 166), grey.1, night), dull);
        let under = mix(tone, mix(rgb(120, 140, 176), rgb(20, 24, 44), night), 0.22);
        if !frame.lite {
            for (dx, dy, k) in [(-1.3, 0.3, 0.8), (0.0, 0.0, 1.1), (1.3, 0.25, 0.85), (0.5, 0.5, 0.9), (-0.5, 0.5, 0.8)] {
                painter.circle_filled(pos2(x + dx * size, y + dy * size + size * 0.18), size * k, under.gamma_multiply(0.9));
            }
        }
        for (dx, dy, k) in [(-1.3, 0.3, 0.8), (0.0, 0.0, 1.1), (1.3, 0.25, 0.85), (0.5, 0.5, 0.9), (-0.5, 0.5, 0.8)] {
            painter.circle_filled(pos2(x + dx * size, y + dy * size - size * 0.04), size * k * 0.96, tone.gamma_multiply(0.95));
        }
    }

    birds(painter, &env);

    // Ground.
    let grass = (
        mix(rgb(124, 192, 108), rgb(38, 96, 66), night),
        mix(rgb(72, 150, 88), rgb(20, 56, 44), night),
        mix(rgb(190, 168, 100), rgb(80, 74, 52), night),
        mix(rgb(142, 120, 74), rgb(46, 42, 34), night),
    );
    mountains(painter, &env, radius, bottom, dull);
    hill(painter, rect, radius, ground_y - h * 0.045, h * 0.018, 1.2, mix(grass.0, grass.2, sad * 0.8), mix(grass.1, grass.3, sad * 0.8));
    hill(painter, rect, radius, ground_y, h * 0.012, 3.0, mix(grass.1, grass.3, sad * 0.7), mix(grass.1, rgb(20, 40, 30), 0.35));

    grass_blades(painter, &env, false);
    flowers(painter, &env);
    mushrooms(painter, &env);

    // The tree.
    // A young plant is drawn larger so it is easy to see, and settles to true scale as it grows.
    // Beyond full growth the tree keeps getting bigger, but never taller than the picture.
    let size = (1.0 + (growth.size - 1.0) * 0.4) * view;
    let unit = h * 0.195 * size;
    let trunk_len = unit * growth.trunk;
    let wet = match frame.act {
        Some((Kind::Water, s)) => tree_care::wet(s),
        _ => 0.0,
    };
    let soil = mix(mix(rgb(126, 92, 64), rgb(70, 52, 40), night), rgb(46, 34, 26), 0.45 * wet);
    let mound_w = (h * 0.075).max(trunk_len * 0.45);
    painter.add(Shape::convex_polygon(
        (0..=16).map(|i| {
            let a = std::f32::consts::PI * i as f32 / 16.0;
            pos2(base.x - a.cos() * mound_w, base.y + 2.0 - a.sin() * mound_w * 0.38)
        }).collect(),
        soil,
        Stroke::NONE,
    ));

    // Leaves that have already fallen, then the ones still falling.
    let crown_h = trunk_len * (1.0 + 2.0 * (growth.levels / 7.0));
    let crown_w = (crown_h * 0.85).max(h * 0.12);
    if growth.leaves > 0.02 || growth.stage > tree::Stage::Seed {
        let resting = (sad * 46.0 * (0.3 + 0.7 * growth.leaves)) as u64;
        let scene = Scene { painter, growth, vigor, droop: 0.0, time, wind: 0.0, seed, height: h, night, bark: soil, fruit: frame.fruit, ripe: frame.ripe, leaves: Default::default() };
        for i in 0..resting {
            let x = base.x + (rnd(seed, i + 3000) - 0.5) * (crown_w * 1.4 + 40.0);
            let y = ground_y + h * 0.015 + rnd(seed, i + 3100) * h * 0.07;
            let a = (rnd(seed, i + 3200) - 0.5) * 2.6 + std::f32::consts::FRAC_PI_2 * if i % 2 == 0 { 1.0 } else { -1.0 };
            scene.leaf(pos2(x, y), a, h * 0.03, leaf_color(vigor * 0.5, rnd(seed, i + 3300), night));
        }
        if frame.animate && vigor < 0.85 && growth.leaves > 0.05 {
            let falling = (sad * if frame.lite { 5.0 } else { 10.0 }).ceil() as u64;
            for i in 0..falling {
                let phase = (time * 0.12 + rnd(seed, i + 4000)).rem_euclid(1.0);
                let x = base.x + (rnd(seed, i + 4100) - 0.5) * crown_w + (time * 1.4 + i as f32 * 2.1).sin() * 16.0;
                let top_y = base.y - crown_h * 0.9;
                let y = top_y + (ground_y + h * 0.03 - top_y) * phase;
                scene.leaf(pos2(x, y), time * 1.1 + i as f32 * 1.7, h * 0.03, leaf_color(vigor * 0.6, rnd(seed, i + 4200), night));
            }
        }
        scene.flush();
    }

    let bark = {
        let healthy = mix(rgb(108, 78, 54), rgb(110, 82, 60), night);
        mix(healthy, rgb(130, 118, 108), sad * 0.7)
    };
    let side = if rnd(seed, 1) < 0.5 { -1.0 } else { 1.0 };
    let wind = if frame.animate { (0.3 + 0.7 * vigor) * (1.0 + 0.9 * gust(time)) } else { 0.0 };
    // A sick seedling bends over; a big trunk hardly bends at all.
    let lean = side * (0.04 + 0.5 * sad * (1.0 - growth.trunk).max(0.12));
    let scene = Scene { painter, growth, vigor, droop: sad * 1.15, time, wind, seed, height: h * view.sqrt(), night, bark, fruit: frame.fruit, ripe: frame.ripe, leaves: Default::default() };
    let width = h * 0.05 * size * growth.trunk.powf(1.2);
    scene.branch(1, base, lean, 0, trunk_len, width.max(2.2), 1.0);
    // Roots flare out at the foot of a trunk that has some width.
    let tw = width.max(2.2);
    if growth.trunk > 0.4 && tw > 4.0 {
        for k in 0..4u64 {
            let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
            let reach = tw * (1.5 + 1.1 * rnd(seed, 900 + k));
            scene.limb(base + vec2(sign * tw * 0.2, -tw * 0.5), base + vec2(sign * reach, tw * (0.05 + 0.2 * rnd(seed, 910 + k))), tw * 0.5, tw * 0.12, bark);
        }
    }

    // The seedling's first leaves sit on the bare stem.
    let stem_dir = {
        let theta = lean;
        vec2(theta.sin(), -theta.cos())
    };
    let tl = scene.height * 0.043 * 1.5;
    let first = 1.0 - growth.levels.clamp(0.0, 1.0);
    if first > 0.0 && scene.keep() > 0.0 {
        let grow = 0.55 + 0.45 * (learned / 25.0).min(1.0);
        scene.leaf(base + stem_dir * trunk_len, lean, tl * grow * first.sqrt(), leaf_color(vigor, 0.3, night));
    }
    for k in 0..3u64 {
        let s = (growth.leaf_pairs - k as f32).clamp(0.0, 1.0) * (1.0 - smooth(1.0, 2.5, growth.levels));
        if s <= 0.0 || scene.keep() <= 0.0 {
            continue;
        }
        let at = base + stem_dir * trunk_len * (0.32 + 0.22 * k as f32);
        for sign in [-1.0f32, 1.0] {
            let a = lean + sign * (1.0 - 0.45 * sad) * 1.0 + sign * scene.droop * 0.8;
            scene.leaf(at, a, tl * 0.9 * s, leaf_color(vigor, rnd(seed, 500 + k * 2 + (sign > 0.0) as u64), night));
        }
    }

    scene.flush();
    butterflies(painter, &env);
    petals(painter, &env);
    grass_blades(painter, &env, true);
    fireflies(painter, &env);

    // Sparkles: a few glints on a healthy crown, and a burst while the tree grows.
    let crown = pos2(base.x, base.y - crown_h * 0.55);
    let (crown_rx, crown_ry) = (crown_w * 0.55, crown_h * 0.45);
    if frame.animate && !frame.lite && vigor > 0.7 && night < 0.5 && growth.leaves > 0.3 {
        sparkles(painter, crown, crown_rx, crown_ry, time, 4, 0.7, seed ^ 0x51, rgb(255, 250, 220));
    }
    if let Some(since) = frame.growing {
        let strength = 1.0 - smooth(2.5, 5.0, since);
        if strength > 0.0 {
            sparkles(painter, crown, crown_rx, crown_ry, since, if frame.lite { 12 } else { 28 }, strength, seed ^ 0x77, rgb(255, 226, 120));
        }
    }
    if let Some((text, since)) = &frame.gained {
        gain_label(painter, pos2(base.x, (crown.y - crown_ry * 0.9).max(rect.top() + h * 0.12)), text, *since);
    }

    // Care by hand: the can, the sack and the basket.
    let geo = tree_care::Geo { rect, base, ground_y, mound_w, crown, crown_rx, crown_ry, night, seed, lite: frame.lite };
    let landed = |t: f32| t >= tree_care::LANDS_AT;
    let (mut squash, mut pulse, mut count) = (0.0, 0.0, frame.basket);
    if let Some((Kind::Harvest, t)) = frame.act {
        (squash, pulse) = tree_care::harvest_bounce(t);
        // The number goes up when the fruit lands, not before.
        if !landed(t) {
            count = count.saturating_sub(1);
        }
    }
    if growth.fruit > 0.0 || frame.basket > 0 {
        tree_care::basket(painter, &geo, frame.fruit, count, squash, pulse);
    }
    match frame.act {
        Some((Kind::Water, t)) => tree_care::watering(painter, &geo, t),
        Some((Kind::Feed, t)) => tree_care::feeding(painter, &geo, t),
        Some((Kind::Harvest, t)) => tree_care::harvesting(painter, &geo, frame.fruit, t),
        None => {}
    }
}

/// The eight stages as a row of dots: the ones reached are filled, the current one is ringed.
fn roadmap(ui: &mut Ui, pal: &super::theme::Palette, learned: u32, current: usize) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let n = tree::STAGES.len();
    let inset = 12.0;
    let step = (width - inset * 2.0) / (n - 1) as f32;
    let y = rect.center().y;
    let x_at = |i: usize| rect.left() + inset + step * i as f32;
    let painter = ui.painter_at(rect.expand2(vec2(0.0, 4.0)));
    let off = mix(pal.raised, pal.edge, 0.6);
    painter.line_segment([pos2(x_at(0), y), pos2(x_at(n - 1), y)], Stroke::new(3.0, off));
    painter.line_segment([pos2(x_at(0), y), pos2(x_at(current), y)], Stroke::new(3.0, pal.accent));
    for (i, &(from, _)) in tree::STAGES.iter().enumerate() {
        let at = pos2(x_at(i), y);
        if i == current {
            painter.circle_filled(at, 11.0, pal.accent_soft);
            painter.circle_stroke(at, 11.0, Stroke::new(2.0, pal.accent));
            painter.circle_filled(at, 5.0, pal.accent);
        } else if i < current {
            painter.circle_filled(at, 6.0, pal.accent);
        } else {
            painter.circle_filled(at, 6.0, pal.surface);
            painter.circle_stroke(at, 6.0, Stroke::new(2.0, off));
        }
        let hit = Rect::from_center_size(at, vec2(24.0, 24.0));
        let tip = if i <= current && learned >= from {
            tf("tree.stage_reached", &[&t(STAGE_KEYS[i])])
        } else {
            tf("tree.stage_at", &[&t(STAGE_KEYS[i]), &thousands(from)])
        };
        ui.interact(hit, ui.scope_id().with(("stage", i)), Sense::hover()).on_hover_text(tip);
    }
}

fn condition_color(app: &App, c: Condition) -> Color32 {
    let pal = &app.pal;
    match c {
        Condition::Thriving => pal.pass,
        Condition::Thirsty => pal.accent_text,
        _ => pal.repeat,
    }
}

fn message(health: &Health, learned: u32) -> String {
    if health.recovering {
        return tf("tree.msg_recovering", &[&health.streak]);
    }
    match health.condition {
        Condition::Thriving if health.watered_today => t("tree.msg_watered").to_owned(),
        Condition::Thriving if learned == 0 => t("tree.first").to_owned(),
        Condition::Thriving => t("tree.msg_fine").to_owned(),
        Condition::Thirsty => tf("tree.msg_thirsty", &[&health.dry_days]),
        Condition::Drooping => tf("tree.msg_drooping", &[&health.dry_days]),
        Condition::Wilted => t("tree.msg_wilted").to_owned(),
        Condition::Withered => t("tree.msg_withered").to_owned(),
    }
}

pub(super) fn thousands(n: u32) -> String {
    if n >= 1000 { format!("{},{:03}", n / 1000, n % 1000) } else { n.to_string() }
}

/// Starts a piece of care the learner asked for: the rules are applied at once and saved, and the
/// picture plays it out. With reduced motion nothing plays; a line says what happened instead.
fn begin_care(app: &mut App, kind: Kind, now: f64, today: i32, studied_today: bool, vigor_now: f32, reduce: bool) {
    if app.tree.act.is_some() {
        return;
    }
    let learned = app.lib.milestones.count();
    let garden = &mut app.lib.progress.garden;
    let mut act = Act { kind, start: now, fed_from: garden.fed, fed_to: garden.fed, vigor_from: vigor_now, vigor_to: vigor_now };
    let note = match kind {
        Kind::Water => {
            if !garden.water(studied_today, today) {
                return;
            }
            act.vigor_to = tree::health(&garden.watered, today).vigor;
            t("tree.label_watered").to_owned()
        }
        Kind::Feed => {
            let n = garden.feed(learned, today);
            if n == 0 {
                return;
            }
            act.fed_to = garden.fed;
            if n == 1 { t("tree.gained_one").to_owned() } else { tf("tree.gained", &[&thousands(n)]) }
        }
        Kind::Harvest => {
            let load = tree::growth(garden.fed).fruit;
            if !garden.harvest(load, today) {
                return;
            }
            t("tree.label_picked").to_owned()
        }
    };
    app.lib.mark_progress();
    if reduce {
        app.tree.notice = Some(note);
        app.tree.act = None;
        app.tree.shown = None;
    } else {
        app.tree.notice = None;
        app.tree.act = Some(act);
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let today = stats::today();
    let reduce = app.lib.settings.reduce_motion;

    if app.lib.settings.tree_seed == 0 {
        app.lib.settings.tree_seed = new_seed();
        app.lib.mark_settings();
    }
    let seed = app.lib.settings.tree_seed;

    // Any frame since the last one that drew the tree went to another screen, so this is a new visit.
    let frame_nr = ctx.cumulative_frame_nr();
    let reopened = app.tree.last_frame.is_none_or(|last| frame_nr > last + 1);
    app.tree.last_frame = Some(frame_nr);
    if reopened || now - app.tree.days_at > 2.0 {
        app.tree.days = app.lib.active_days();
        app.tree.days_at = now;
    }
    if reopened {
        app.tree.frame_time = 0.016;
        app.tree.lite = false;
        app.tree.notice = None;
    }
    // A finished piece of care is over; so is one the tab was left during for longer than it plays.
    if app.tree.act.is_some_and(|a| a.finished(now)) {
        app.tree.act = None;
    }

    let learned = app.lib.milestones.count();
    app.sync_garden();
    let water_progress = app.lib.water_progress(today);
    let studied_today = water_progress.earned();
    let garden = &app.lib.progress.garden;
    let fed = garden.fed;
    let fruit = garden.fruit;
    let mut health = tree::health(&garden.watered, today);

    // The care being played changes what is drawn for a few seconds: the tree gets greener while
    // it is watered, and grows while it is fed.
    let act = app.tree.act;
    let act_seconds = act.map(|a| a.seconds(now));
    if let (Some(a), Some(t)) = (act, act_seconds)
        && a.kind == Kind::Water
    {
        let k = smooth(2.0, 4.2, t);
        health.vigor = a.vigor_from + (a.vigor_to - a.vigor_from) * k;
    }
    let mut growing_for = None;
    let mut gained = None;
    let shown = match (act, act_seconds) {
        (Some(a), Some(secs)) if a.kind == Kind::Feed => {
            let k = smooth(GROW_AFTER, GROW_AFTER + 2.4, secs);
            if (GROW_AFTER..GROW_AFTER + GROW_SECONDS + 1.6).contains(&secs) {
                let since = secs - GROW_AFTER;
                growing_for = Some(since);
                let n = a.fed_to.saturating_sub(a.fed_from);
                gained = Some((if n == 1 { t("tree.gained_one").to_owned() } else { tf("tree.gained", &[&thousands(n)]) }, since));
            }
            a.fed_from as f32 + (a.fed_to as f32 - a.fed_from as f32) * k
        }
        _ => {
            // Anything else that changes the size (an undo, a reset) eases to it.
            let target = fed as f32;
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            match app.tree.shown {
                Some(s) if !reduce && (s - target).abs() >= 0.5 => s + (target - s) * (1.0 - (-dt * 2.2).exp()),
                _ => target,
            }
        }
    };
    app.tree.shown = Some(shown);
    let drawn = shown.round().max(0.0) as u32;
    let growth = tree::growth(drawn);
    // Fruit still on the tree: its load, less what was picked today.
    let load = tree::growth(fed).fruit;
    let ripe_now = garden.ripe(load, today);
    let total = (load * funki::core::garden::MAX_RIPE as f32).round().max(1.0);
    let mut ripe_shown = ripe_now as f32;
    if let (Some(a), Some(t)) = (act, act_seconds)
        && a.kind == Kind::Harvest
        && t < 0.4
    {
        // The fruit that was just picked hangs on until it is shaken loose.
        ripe_shown += 1.0;
    }
    let ripe_fraction = if load > 0.0 { (ripe_shown / total).clamp(0.0, 1.0) } else { 1.0 };

    // A slow machine gets a lighter scene instead of a stuttering one. It takes a while to switch
    // on and a longer while to switch off, so the scene does not flicker between the two.
    let raw = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.25);
    app.tree.frame_time += (raw - app.tree.frame_time) * 0.08;
    if !app.tree.lite && app.tree.frame_time > LITE_ON {
        app.tree.lite = true;
    } else if app.tree.lite && app.tree.frame_time < LITE_OFF {
        app.tree.lite = false;
    }
    let lite = app.tree.lite;

    let pal = app.pal;
    let rtl = app.rtl;
    // Day or night comes from the computer's clock, whatever the colour theme is. The clock is
    // looked at again every few seconds, so the sun and moon keep travelling while it is open.
    let sky = match app.tree.sky {
        Some((at, sky)) if now - at < 5.0 => sky,
        _ => {
            let sky = Sky::at(local_minutes());
            app.tree.sky = Some((now, sky));
            sky
        }
    };
    let mut pressed: Option<Kind> = None;
    ScrollArea::vertical().id_salt("tree-page").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 900.0, |ui| {
            App::flow(rtl, ui, |ui| {
                ui.label(bold_text(t("nav.tree"), 30.0));
                ui.add_space(8.0);
                let width = ui.available_width();
                let height = (width * 0.66).clamp(280.0, 560.0);
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let stage_name = t(STAGE_KEYS[growth.stage.index()]);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tf("tree.alt", &[&stage_name, &thousands(fed)])));
                if ui.is_rect_visible(rect) {
                    let play = act.zip(act_seconds).map(|(a, t)| (a.kind, t));
                    let frame = Frame { rect, time: if reduce { 0.0 } else { now as f32 }, animate: !reduce, act: play, fruit, ripe: ripe_fraction, basket: app.lib.progress.garden.harvested, sky, lite, growing: growing_for, gained };
                    #[cfg(feature = "dev")]
                    let started = std::time::Instant::now();
                    paint(&ui.painter_at(rect), &frame, growth, health, seed, shown);
                    #[cfg(feature = "dev")]
                    super::dev::note_paint_time(started.elapsed());
                    ui.painter().rect_stroke(rect, 18, Stroke::new(1.5, mix(pal.border, pal.edge, 0.6)), StrokeKind::Inside);
                }
                ui.add_space(12.0);

                // The three kinds of care, done by hand.
                let care = Care {
                    busy: act.is_some(),
                    can_water: app.lib.progress.garden.can_water(studied_today, today),
                    watered_today: app.lib.progress.garden.watered_on(today),
                    water: water_progress,
                    pending: app.lib.progress.garden.pending(learned),
                    ripe: ripe_now,
                    basket: app.lib.progress.garden.harvested,
                    fruit,
                    fruit_from: tree::STAGES[tree::Stage::Fruiting.index()].0,
                    fed,
                };
                let fruit_card_shown = tree_care::fruit_tile_shown(&care);
                if let Some(kind) = tree_care::panel(app, ui, &care) {
                    pressed = Some(kind);
                }
                if let Some(text) = &app.tree.notice {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(text).color(pal.pass).size(14.0)).wrap());
                }
                ui.add_space(12.0);

                egui::Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(18).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    App::flow(rtl, ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            widgets::chip_with_icon(ui, icons::SPROUT, stage_name, pal.accent_text, pal.accent_soft);
                            // The fruit card above already names the fruit once it is on screen.
                            if !fruit_card_shown {
                                tree_care::fruit_chip(ui, fruit, &tf("tree.fruit", &[&tree_care::fruit_name(fruit)]), pal.accent_text, pal.accent_soft);
                            }
                            ui.label(bold_text(tf("tree.learned", &[&thousands(learned)]), 17.0));
                            if let Some(i) = milestones::label_for(learned) {
                                widgets::chip_with_icon(ui, icons::AWARD, super::milestones::name(i), pal.accent_text, pal.accent_soft);
                            }
                        });
                        ui.add_space(4.0);
                        match tree::next_stage(fed) {
                            Some((next, left)) => {
                                let from = tree::STAGES[growth.stage.index()].0;
                                let fraction = (fed.saturating_sub(from)) as f32 / (fed + left - from) as f32;
                                widgets::progress_bar(ui, fraction.clamp(0.0, 1.0), 10.0, pal.accent, pal.raised);
                                let text = tf("tree.next", &[&thousands(left), &t(STAGE_KEYS[next.index()])]);
                                ui.add(egui::Label::new(RichText::new(text).color(pal.muted).size(13.5)).wrap());
                            }
                            None => {
                                ui.add(egui::Label::new(RichText::new(t("tree.grown")).color(pal.pass).size(14.0)).wrap());
                            }
                        }
                        ui.add_space(10.0);
                        roadmap(ui, &pal, fed, growth.stage.index());
                        ui.add_space(8.0);
                        let color = condition_color(app, health.condition);
                        ui.add(egui::Label::new(widgets::icon_label(icons::DROPLETS, &message(&health, learned), 15.0, color)).wrap());
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t("tree.week")).color(pal.muted).size(13.0));
                            if health.streak > 0 {
                                ui.label(bold_text(tf("tree.streak", &[&health.streak]), 14.0).color(pal.repeat));
                            }
                        });
                        ui.horizontal(|ui| {
                            // Seven equal cells that always fit the card, however narrow.
                            let gap = 4.0;
                            let cell = ((ui.available_width() - gap * 6.0) / 7.0).clamp(20.0, 34.0);
                            ui.spacing_mut().item_spacing.x = gap;
                            for back in (0..7).rev() {
                                let day = today - back;
                                let on = app.lib.progress.garden.watered_on(day);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.set_width(cell);
                                    ui.vertical_centered(|ui| {
                                        ui.label(widgets::icon_text(icons::DROPLETS, 18.0).color(if on { pal.accent } else { mix(pal.raised, pal.edge, 0.5) }));
                                        ui.label(RichText::new(stats::day_label(day).0.to_string()).color(pal.muted).size(11.0));
                                    });
                                });
                            }
                        });
                        if !studied_today && !health.watered_today {
                            ui.add_space(8.0);
                            use funki::core::garden::{WATER_ANSWERS, WATER_SECONDS};
                            let (done, secs) = (water_progress.answers.min(WATER_ANSWERS), water_progress.seconds.min(WATER_SECONDS));
                            ui.horizontal_wrapped(|ui| {
                                if widgets::primary(ui, &pal, icons::DROPLETS, t("tree.cta")).clicked() {
                                    app.screen = Screen::Decks;
                                }
                                ui.label(RichText::new(tf("tree.cta_progress", &[&done, &WATER_ANSWERS, &secs, &WATER_SECONDS])).color(pal.muted).size(13.0));
                            });
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(t("tree.note")).color(pal.muted).size(12.5)).wrap());
                    });
                });
                ui.add_space(24.0);
            });
        });
    });

    if let Some(kind) = pressed {
        begin_care(app, kind, now, today, studied_today, health.vigor, reduce);
    }

    // Animate only while this tab is on screen and the window is in front. Frames follow the
    // screen's refresh: asking for the next frame at once makes the graphics card's own vsync wait
    // set the pace. (A fixed timer shorter than the refresh interval drifts against vsync and now
    // and then misses a refresh, which looks like a stutter on 120 and 144 Hz screens.) Only a
    // screen faster than about 250 Hz is held back, to spare the processor.
    if ctx.input(|i| i.focused) || cfg!(feature = "dev") {
        if !reduce {
            if ctx.input(|i| i.unstable_dt) < 0.0035 {
                ctx.request_repaint_after(Duration::from_millis(3));
            } else {
                ctx.request_repaint();
            }
        } else if app.tree.act.is_some() || (shown - fed as f32).abs() >= 0.5 {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// Time to build and tessellate one frame of the tree at several sizes of tree.
    /// `cargo test --release bench_tree_frame -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn bench_tree_frame() {
        let ctx = egui::Context::default();
        let today = 20_000;
        let days: Vec<i32> = (today - 6..=today).collect();
        let health = tree::health(&days, today);
        for learned in [40.0f32, 300.0, 1500.0, 5000.0, 12000.0] {
            let growth = tree::growth(learned as u32);
            let (mut build, mut tess) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
            let (mut shapes, mut vertices) = (0, 0);
            let runs = 20;
            for i in 0..runs {
                let started = std::time::Instant::now();
                let mut input = egui::RawInput::default();
                input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0)));
                let out = ctx.run_ui(input, |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(860.0, 560.0));
                    let frame = Frame { rect, time: i as f32 * 0.033, animate: true, act: None, fruit: Fruit::Apple, ripe: 1.0, basket: 3, sky: Sky::at(12 * 60), lite: false, growing: None, gained: None };
                    paint(&ui.painter_at(rect), &frame, growth, health, 12345, learned);
                });
                build += started.elapsed();
                shapes = out.shapes.len();
                let started = std::time::Instant::now();
                let prims = ctx.tessellate(out.shapes, 1.0);
                tess += started.elapsed();
                vertices = prims.iter().map(|p| match &p.primitive { egui::epaint::Primitive::Mesh(m) => m.vertices.len(), _ => 0 }).sum::<usize>();
            }
            println!("learned {learned:>6}: build {:>8.2?}  tessellate {:>8.2?}  shapes {shapes}  vertices {vertices}", build / runs, tess / runs);
        }
    }
}
