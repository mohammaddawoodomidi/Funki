// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Looking after the Progress Tree by hand: the watering can, the sack of plant food, picking
//! fruit, the fruit basket, and the three cards of buttons under the picture. The pictures here
//! are drawn with shapes only, so they scale with the window and need no image files.

use super::i18n::{t, tf};
use super::theme::mix;
use super::tree::{rgb, rnd, smooth, sparkles, thousands};
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, RichText, Shape, Stroke, Ui, pos2, vec2};
use funki::core::garden::Fruit;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Water,
    Feed,
    Harvest,
}

/// How long each piece of care plays, in seconds.
pub fn duration(kind: Kind) -> f32 {
    match kind {
        Kind::Water => 5.2,
        Kind::Feed => 7.2,
        Kind::Harvest => 2.8,
    }
}

/// Care under way: what it is, when it began, and what it changes while it plays.
#[derive(Clone, Copy, Debug)]
pub struct Act {
    pub kind: Kind,
    pub start: f64,
    pub fed_from: u32,
    pub fed_to: u32,
    pub vigor_from: f32,
    pub vigor_to: f32,
}

impl Act {
    pub fn seconds(&self, now: f64) -> f32 {
        ((now - self.start) as f32).max(0.0)
    }
    pub fn finished(&self, now: f64) -> bool {
        self.seconds(now) >= duration(self.kind)
    }
}

/// Where things are in the picture.
pub struct Geo {
    pub rect: Rect,
    pub base: Pos2,
    pub ground_y: f32,
    pub mound_w: f32,
    pub crown: Pos2,
    pub crown_rx: f32,
    pub crown_ry: f32,
    pub night: f32,
    pub seed: u64,
    pub lite: bool,
}

impl Geo {
    fn h(&self) -> f32 {
        self.rect.height()
    }
}

// ----------------------------------------------------------------------------------- fruit

fn leaf_shape(painter: &Painter, base: Pos2, angle: f32, len: f32, color: Color32) {
    let dir = vec2(angle.cos(), angle.sin());
    let side = vec2(-dir.y, dir.x);
    let mid = base + dir * len * 0.5;
    painter.add(Shape::convex_polygon(vec![base, mid + side * len * 0.3, base + dir * len, mid - side * len * 0.3], color, Stroke::NONE));
}

/// One piece of fruit of the given kind, centred on `c`, about `r` pixels across half-way.
/// `spin` turns it (radians); `night` (0 to 1) darkens it a little.
pub fn fruit(painter: &Painter, kind: Fruit, c: Pos2, r: f32, spin: f32, night: f32) {
    let (s, co) = spin.sin_cos();
    let at = |x: f32, y: f32| c + vec2((x * co - y * s) * r, (x * s + y * co) * r);
    let tone = |col: Color32| mix(col, rgb(10, 16, 30), 0.3 * night);
    let ball = |x: f32, y: f32, rad: f32, col: Color32| painter.circle_filled(at(x, y), rad * r, tone(col));
    let shine = |x: f32, y: f32, rad: f32| painter.circle_filled(at(x, y), rad * r, Color32::from_white_alpha(140));
    let stem = |x0: f32, y0: f32, x1: f32, y1: f32| painter.line_segment([at(x0, y0), at(x1, y1)], Stroke::new((0.17 * r).max(1.0), tone(rgb(92, 64, 40))));
    let leaf = |x: f32, y: f32, a: f32| leaf_shape(painter, at(x, y), a + spin, r * 0.95, tone(rgb(84, 160, 78)));
    match kind {
        Fruit::Apple => {
            let red = rgb(208, 50, 58);
            ball(-0.3, 0.1, 0.74, red);
            ball(0.3, 0.1, 0.74, red);
            ball(0.0, 0.3, 0.8, mix(red, rgb(150, 24, 36), 0.35));
            stem(0.0, -0.55, 0.12, -1.15);
            leaf(0.1, -0.95, -0.5);
            shine(-0.38, -0.12, 0.2);
        }
        Fruit::Orange => {
            ball(0.0, 0.0, 1.0, rgb(240, 142, 36));
            ball(0.12, 0.15, 0.8, rgb(228, 120, 24));
            ball(0.0, -0.82, 0.14, rgb(80, 130, 50));
            for (x, y) in [(-0.3, -0.2), (0.35, -0.35), (0.1, 0.4), (-0.4, 0.35)] {
                ball(x, y, 0.06, rgb(206, 100, 20));
            }
            shine(-0.4, -0.3, 0.2);
        }
        Fruit::Lemon => {
            let mut pts = Vec::new();
            for k in 0..24 {
                let a = std::f32::consts::TAU * k as f32 / 24.0;
                let tip = 1.0 + 0.3 * (a.cos().abs().powi(12));
                pts.push(at(1.1 * a.cos() * tip, 0.82 * a.sin()));
            }
            painter.add(Shape::convex_polygon(pts, tone(rgb(244, 214, 64)), Stroke::NONE));
            ball(0.15, 0.2, 0.55, rgb(232, 196, 40));
            shine(-0.4, -0.3, 0.18);
        }
        Fruit::Cherry => {
            let red = rgb(172, 22, 50);
            stem(-0.5, 0.2, 0.0, -1.15);
            stem(0.6, 0.35, 0.0, -1.15);
            ball(-0.55, 0.6, 0.62, red);
            ball(0.62, 0.75, 0.62, red);
            leaf(0.0, -1.1, 0.2);
            shine(-0.75, 0.4, 0.15);
            shine(0.42, 0.55, 0.15);
        }
        Fruit::Banana => {
            let yellow = tone(rgb(246, 210, 66));
            for (shift, rad) in [(0.0, 1.3), (0.38, 1.05)] {
                let pts: Vec<Pos2> = (0..=12)
                    .map(|k| {
                        let a = (28.0 + 124.0 * k as f32 / 12.0).to_radians();
                        at(rad * a.cos(), -0.45 + shift + rad * a.sin())
                    })
                    .collect();
                painter.add(Shape::line(pts.clone(), Stroke::new(0.8 * r, yellow)));
                painter.circle_filled(pts[0], 0.2 * r, tone(rgb(96, 70, 40)));
                painter.circle_filled(pts[pts.len() - 1], 0.17 * r, tone(rgb(60, 44, 30)));
            }
        }
        Fruit::Pear => {
            let green = rgb(156, 184, 62);
            painter.add(Shape::convex_polygon(vec![at(-0.5, -0.35), at(0.5, -0.35), at(0.85, 0.5), at(-0.85, 0.5)], tone(green), Stroke::NONE));
            ball(0.0, 0.45, 0.88, green);
            ball(0.0, -0.4, 0.55, green);
            ball(0.1, 0.6, 0.55, rgb(138, 166, 48));
            stem(0.0, -0.9, 0.15, -1.35);
            leaf(0.12, -1.1, -0.4);
            shine(-0.3, 0.3, 0.17);
        }
        Fruit::Peach => {
            ball(0.0, 0.1, 1.0, rgb(250, 172, 122));
            ball(0.25, 0.2, 0.72, rgb(240, 112, 92).gamma_multiply(0.7));
            painter.line_segment([at(0.0, -0.85), at(0.1, 0.8)], Stroke::new((0.1 * r).max(1.0), tone(rgb(210, 110, 84))));
            leaf(0.05, -0.85, -0.6);
            shine(-0.4, -0.25, 0.2);
        }
        Fruit::Plum => {
            ball(0.0, 0.1, 0.95, rgb(108, 54, 140));
            ball(-0.3, -0.05, 0.5, Color32::from_rgba_unmultiplied(196, 196, 240, 80));
            stem(0.0, -0.8, 0.1, -1.2);
            shine(-0.38, -0.2, 0.16);
        }
    }
}

/// A rough colour for each fruit, for chips and tiles.
pub fn fruit_color(kind: Fruit) -> Color32 {
    match kind {
        Fruit::Apple => rgb(208, 50, 58),
        Fruit::Orange => rgb(240, 142, 36),
        Fruit::Banana => rgb(228, 186, 40),
        Fruit::Cherry => rgb(172, 22, 50),
        Fruit::Lemon => rgb(226, 196, 40),
        Fruit::Pear => rgb(138, 166, 48),
        Fruit::Peach => rgb(240, 130, 96),
        Fruit::Plum => rgb(108, 54, 140),
    }
}

// ----------------------------------------------------------------------------------- shapes

fn rot(p: Pos2, c: Pos2, a: f32) -> Pos2 {
    let d = p - c;
    let (s, co) = a.sin_cos();
    c + vec2(d.x * co - d.y * s, d.x * s + d.y * co)
}

/// A frame of reference: local units of `u` pixels, turned by `a`, placed at `c`.
fn place(c: Pos2, a: f32, u: f32) -> impl Fn(f32, f32) -> Pos2 {
    let (s, co) = a.sin_cos();
    move |x, y| c + vec2((x * co - y * s) * u, (x * s + y * co) * u)
}

fn poly(painter: &Painter, pts: Vec<Pos2>, fill: Color32) {
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    a + (b - a) * t
}

fn rotated_text(painter: &Painter, center: Pos2, angle: f32, text: &str, font: egui::FontId, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    // Text turns around its top-left corner, so move that corner to keep the text centred on `center`.
    let turned = rot(center - galley.size() / 2.0, center, angle);
    painter.add(egui::epaint::TextShape::new(turned, galley, color).with_angle(angle));
}

// ------------------------------------------------------------------------------ watering can

/// What the watering does to the picture at second `t`: how wet the soil is (0 to 1).
pub fn wet(t: f32) -> f32 {
    smooth(1.2, 2.6, t) * (1.0 - smooth(3.9, 5.2, t))
}

/// The can, tilting over the roots, with its stream, splashes and a ripple through the soil.
pub fn watering(painter: &Painter, g: &Geo, t: f32) {
    let h = g.h();
    let u = h * 0.052;
    let a_max = 0.62f32;
    let tilt = a_max * smooth(0.8, 1.6, t) * (1.0 - smooth(3.6, 4.3, t));
    // Where the rose of the spout is held, a little to the left of the trunk and above the soil.
    let tip_target = pos2(g.base.x - g.mound_w * 0.55 - u * 0.3, g.base.y - h * 0.17);
    let local_tip = vec2(2.25, -0.62);
    let spout_tilted = |a: f32| place(pos2(0.0, 0.0), a, u)(local_tip.x, local_tip.y).to_vec2();
    let held = tip_target - spout_tilted(a_max);
    let off = pos2(g.rect.left() - u * 3.5, held.y + h * 0.08);
    let came = smooth(0.0, 0.9, t) * (1.0 - smooth(4.2, 5.1, t));
    let bob = (t * 2.2).sin() * u * 0.05 * came;
    let c = lerp_pos(off, pos2(held.x, held.y + bob), came);
    let at = place(c, tilt, u);
    if came <= 0.001 {
        return;
    }
    let body = rgb(78, 160, 184);
    let dark = rgb(48, 112, 138);
    let light = rgb(150, 214, 228);
    let fade = came.min(1.0);
    let tint = |col: Color32| mix(col, rgb(10, 20, 40), 0.25 * g.night).gamma_multiply(fade.max(0.01));
    // Handle, spout, body, bands and a highlight.
    let handle: Vec<Pos2> = (0..=12)
        .map(|k| {
            let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * k as f32 / 12.0;
            at(-1.0 - 0.9 * th.cos(), 0.68 * th.sin())
        })
        .collect();
    painter.add(Shape::line(handle, Stroke::new(u * 0.2, tint(dark))));
    poly(painter, vec![at(0.9, 0.45), at(0.9, 0.05), at(2.25, -0.76), at(2.25, -0.48)], tint(dark));
    poly(painter, vec![at(-1.0, -0.55), at(-0.85, -0.7), at(0.85, -0.7), at(1.0, -0.55), at(1.0, 0.6), at(0.85, 0.75), at(-0.85, 0.75), at(-1.0, 0.6)], tint(body));
    poly(painter, vec![at(-1.0, 0.5), at(1.0, 0.5), at(1.0, 0.6), at(0.85, 0.75), at(-0.85, 0.75), at(-1.0, 0.6)], tint(dark));
    poly(painter, vec![at(-0.9, -0.64), at(0.85, -0.64), at(0.95, -0.5), at(-0.95, -0.5)], tint(light));
    painter.line_segment([at(-0.72, -0.2), at(-0.72, 0.3)], Stroke::new(u * 0.12, Color32::from_white_alpha((120.0 * fade) as u8)));
    // The rose: a short bar across the end of the spout.
    let rose_a = at(2.0 + 0.08, -0.62 - 0.36);
    let rose_b = at(2.25 + 0.2, -0.62 + 0.28);
    painter.line_segment([rose_a, rose_b], Stroke::new(u * 0.2, tint(rgb(60, 130, 156))));
    let tip = lerp_pos(rose_a, rose_b, 0.5);

    // The stream.
    let flow = smooth(1.2, 1.7, t) * (1.0 - smooth(3.5, 3.9, t)) * (tilt / a_max).min(1.0);
    let splash_y = g.base.y - 1.0;
    let drop = mix(rgb(70, 140, 226), rgb(150, 200, 255), g.night);
    if flow > 0.0 {
        let n = if g.lite { 22 } else { 40 };
        let speed = h * 0.45;
        let gravity = h * 2.4;
        let (ca, sa) = (tilt.cos(), tilt.sin());
        for i in 0..n as u64 {
            let phase = (t * 1.5 + i as f32 / n as f32).rem_euclid(1.0);
            let jitter = (rnd(g.seed, i + 8100) - 0.5) * 0.18;
            let dirv = vec2((ca + sa * jitter) * speed, (sa + 0.12 + jitter) * speed * 0.5);
            let start = tip + vec2((rnd(g.seed, i + 8200) - 0.5) * u * 0.5, 0.0);
            let tau = phase * 0.75;
            let p = start + dirv * tau + vec2(0.0, 0.5 * gravity * tau * tau);
            if p.y >= splash_y {
                continue;
            }
            let v = dirv + vec2(0.0, gravity * tau);
            let tail = p - v.normalized() * (h * 0.02);
            painter.line_segment([tail, p], Stroke::new(2.0, drop.gamma_multiply(0.9 * flow)));
        }
        // Splashes where the water lands: rings that open and fade.
        let rings = if g.lite { 4 } else { 8 };
        for i in 0..rings as u64 {
            let life = (t * 1.7 + i as f32 / rings as f32).rem_euclid(1.0);
            let x = g.base.x - g.mound_w * 0.4 + (rnd(g.seed, i + 8300) - 0.5) * g.mound_w * 0.8;
            let grow = life;
            painter.add(Shape::ellipse_stroke(pos2(x, splash_y), vec2(2.0 + 12.0 * grow, 1.0 + 4.0 * grow), Stroke::new(1.3, drop.gamma_multiply(flow * (1.0 - grow)))));
            if life < 0.35 {
                let k = life / 0.35;
                painter.circle_filled(pos2(x + (rnd(g.seed, i + 8400) - 0.5) * 14.0 * k, splash_y - 8.0 * (k * (1.0 - k)) * 4.0), 1.6, drop.gamma_multiply(flow * (1.0 - k)));
            }
        }
    }
    // The water sinks in: a ring spreads through the soil, then the crown glints.
    let seep = smooth(2.0, 4.4, t);
    if seep > 0.0 && seep < 1.0 {
        for k in 0..2 {
            let p = (seep + k as f32 * 0.5).rem_euclid(1.0);
            let r = g.mound_w * (0.4 + 2.2 * p);
            painter.add(Shape::ellipse_stroke(pos2(g.base.x, g.base.y + 3.0), vec2(r, r * 0.3), Stroke::new(1.6, rgb(110, 190, 240).gamma_multiply((1.0 - p) * 0.7))));
        }
    }
    let glint = smooth(2.4, 3.0, t) * (1.0 - smooth(4.4, 5.2, t));
    if glint > 0.0 {
        sparkles(painter, g.crown, g.crown_rx, g.crown_ry, t, if g.lite { 10 } else { 22 }, glint, g.seed ^ 0xA1, rgb(190, 230, 255));
    }
}

// ------------------------------------------------------------------------------ plant food

/// The pellets, waiting on the soil until they sink in: nothing of them is left after `t` = 5.
pub fn feeding(painter: &Painter, g: &Geo, t: f32) {
    let h = g.h();
    let u = h * 0.056;
    let tilt = -2.0 * smooth(0.9, 1.8, t) * (1.0 - smooth(3.2, 4.1, t));
    // Held to the right of the trunk and above the soil, mouth pointing left once tilted.
    let held = pos2(g.base.x + g.mound_w * 0.9 + u * 2.6, g.base.y - h * 0.2);
    let off = pos2(g.rect.right() + u * 3.0, held.y - h * 0.06);
    let came = smooth(0.0, 0.9, t) * (1.0 - smooth(3.6, 4.5, t));
    let c = lerp_pos(off, held, came);
    let at = place(c, tilt, u);
    
    // Pellets: poured from the mouth, they drop onto the mound, rest there, then sink in.
    let n = if g.lite { 30 } else { 60 };
    let gravity = h * 2.2;
    for i in 0..n as u64 {
        let spawn = 1.2 + 1.7 * i as f32 / n as f32;
        if t < spawn {
            continue;
        }
        let x_land = g.base.x + (rnd(g.seed, i + 9100) - 0.5) * g.mound_w * 1.5;
        let y_land = g.base.y - rnd(g.seed, i + 9200) * g.mound_w * 0.18;
        // Where the mouth was when this pellet left it.
        let tilt_then = -2.0 * smooth(0.9, 1.8, spawn) * (1.0 - smooth(3.2, 4.1, spawn));
        let came_then = smooth(0.0, 0.9, spawn) * (1.0 - smooth(3.6, 4.5, spawn));
        let c_then = lerp_pos(off, held, came_then);
        let m = place(c_then, tilt_then, u)(0.0, -1.2);
        let drop_h = (y_land - m.y).max(h * 0.02);
        let fall = (2.0 * drop_h / gravity).sqrt();
        let age = t - spawn;
        let color = match i % 3 {
            0 => rgb(88, 62, 42),
            1 => rgb(116, 124, 62),
            _ => rgb(206, 164, 62),
        };
        let color = mix(color, rgb(10, 16, 30), 0.25 * g.night);
        let sink = smooth(3.6, 5.2, t);
        if age < fall {
            let k = age / fall;
            let p = pos2(m.x + (x_land - m.x) * k, m.y + drop_h * k * k);
            painter.circle_filled(p, h * 0.0075, color);
        } else if sink < 1.0 {
            let p = pos2(x_land, y_land + 3.0 * sink);
            painter.circle_filled(p, h * 0.0075 * (1.0 - 0.5 * sink), color.gamma_multiply(1.0 - sink));
        }
    }

    // The sack itself.
    if came > 0.001 {
        let fade = came.min(1.0);
        let tint = |col: Color32| mix(col, rgb(10, 20, 40), 0.25 * g.night).gamma_multiply(fade.max(0.01));
        let kraft = rgb(184, 140, 86);
        let shade = rgb(146, 106, 62);
        poly(painter, vec![at(-0.55, -1.0), at(0.55, -1.0), at(0.95, -0.7), at(-0.95, -0.7)], tint(shade));
        poly(painter, vec![at(-0.95, -0.7), at(0.95, -0.7), at(1.1, 0.0), at(1.0, 1.0), at(0.7, 1.22), at(-0.7, 1.22), at(-1.0, 1.0), at(-1.1, 0.0)], tint(kraft));
        poly(painter, vec![at(0.55, -0.7), at(0.95, -0.7), at(1.1, 0.0), at(1.0, 1.0), at(0.7, 1.22), at(0.45, 1.22), at(0.62, 0.0)], tint(shade).gamma_multiply(0.6));
        // The open top, with a dark inside and a ruffled edge.
        poly(painter, vec![at(-0.55, -1.0), at(-0.3, -1.22), at(0.3, -1.22), at(0.55, -1.0)], tint(rgb(60, 40, 26)));
        let ruffle: Vec<Pos2> = (0..=8).map(|k| at(-0.6 + 1.2 * k as f32 / 8.0, -1.0 + if k % 2 == 0 { 0.0 } else { -0.16 })).collect();
        painter.add(Shape::line(ruffle, Stroke::new(u * 0.1, tint(rgb(120, 86, 52)))));
        // The label: a cream patch with a green sprout.
        poly(painter, vec![at(-0.72, -0.25), at(0.72, -0.25), at(0.72, 0.95), at(-0.72, 0.95)], tint(rgb(244, 232, 198)));
        let badge = at(0.0, 0.42);
        painter.circle_filled(badge, u * 0.46, tint(rgb(86, 160, 84)));
        rotated_text(painter, badge, tilt, icons::SPROUT, egui::FontId::new(u * 0.62, super::theme::icons()), Color32::WHITE.gamma_multiply(fade));
        painter.line_segment([at(-0.55, 0.85), at(0.55, 0.85)], Stroke::new(u * 0.08, tint(rgb(86, 160, 84))));
        // Twine around the neck.
        painter.line_segment([at(-0.9, -0.68), at(0.9, -0.68)], Stroke::new(u * 0.1, tint(rgb(90, 64, 40))));
    }

    // Warmth spreading through the soil, and the roots lighting up.
    let glow = smooth(3.0, 3.8, t) * (1.0 - smooth(5.6, 6.8, t));
    if glow > 0.0 {
        for k in 0..3 {
            let p = ((t - 3.2 - 0.5 * k as f32) / 1.6).clamp(0.0, 1.0);
            if p <= 0.0 || p >= 1.0 {
                continue;
            }
            let r = g.mound_w * (0.5 + 2.2 * p);
            painter.add(Shape::ellipse_stroke(pos2(g.base.x, g.base.y + 3.0), vec2(r, r * 0.3), Stroke::new(2.0, rgb(255, 208, 90).gamma_multiply((1.0 - p) * 0.85))));
        }
        for k in 0..6u64 {
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let reach = g.mound_w * (0.5 + 1.0 * rnd(g.seed, 9300 + k));
            let depth = g.h() * (0.03 + 0.04 * rnd(g.seed, 9310 + k));
            let pts: Vec<Pos2> = (0..=6)
                .map(|j| {
                    let f = j as f32 / 6.0;
                    pos2(g.base.x + side * reach * f, g.base.y + 4.0 + depth * (f * 1.6).min(1.0) + (f * 5.0 + k as f32).sin() * 1.5)
                })
                .collect();
            painter.add(Shape::line(pts, Stroke::new(1.6, rgb(255, 214, 110).gamma_multiply(glow * 0.8))));
        }
    }
}

// ----------------------------------------------------------------------------- the basket

/// Where the basket stands.
pub fn basket_center(g: &Geo) -> Pos2 {
    let h = g.h();
    pos2(g.rect.left() + (g.rect.width() * 0.13).max(h * 0.13), g.ground_y + h * 0.07)
}

/// The wicker basket in the corner, with the fruit picked so far heaped in it. `squash` (0 to 1)
/// is the little bounce when a piece lands.
pub fn basket(painter: &Painter, g: &Geo, kind: Fruit, count: u32, squash: f32, pulse: f32) {
    let h = g.h();
    let c = basket_center(g);
    let w = h * 0.19;
    let bh = h * 0.1 * (1.0 - 0.1 * squash);
    let night = g.night;
    let wick = mix(rgb(176, 128, 72), rgb(60, 52, 48), 0.5 * night);
    let wick_dark = mix(rgb(132, 92, 50), rgb(40, 34, 32), 0.5 * night);
    let top = c.y - bh * 0.5;
    let bottom = c.y + bh * 0.5;
    // The fruit sits behind the front of the basket.
    let shown = count.min(9);
    for i in 0..shown as u64 {
        let col = i % 5;
        let row = i / 5;
        let x = c.x + (col as f32 - 2.0) * w * 0.16 + (rnd(g.seed, i + 9500) - 0.5) * w * 0.05;
        let y = top - bh * 0.05 - row as f32 * w * 0.12 + (rnd(g.seed, i + 9510) - 0.5) * w * 0.04;
        fruit(painter, kind, pos2(x, y), w * 0.1, (rnd(g.seed, i + 9520) - 0.5) * 0.8, night);
    }
    poly(painter, vec![pos2(c.x - w / 2.0, top), pos2(c.x + w / 2.0, top), pos2(c.x + w * 0.38, bottom), pos2(c.x - w * 0.38, bottom)], wick);
    for k in 1..4 {
        let f = k as f32 / 4.0;
        let y = top + (bottom - top) * f;
        let half = w / 2.0 - (w * 0.12) * f;
        painter.line_segment([pos2(c.x - half, y), pos2(c.x + half, y)], Stroke::new(1.4, wick_dark));
    }
    for k in -3..=3 {
        let f = k as f32 / 3.0;
        painter.line_segment([pos2(c.x + f * w * 0.46, top), pos2(c.x + f * w * 0.34, bottom)], Stroke::new(1.0, wick_dark.gamma_multiply(0.7)));
    }
    painter.add(Shape::line(vec![pos2(c.x - w / 2.0 - 1.0, top), pos2(c.x + w / 2.0 + 1.0, top)], Stroke::new(h * 0.012, wick_dark)));
    if pulse > 0.0 {
        painter.add(Shape::ellipse_stroke(pos2(c.x, c.y), vec2(w * (0.6 + 0.5 * pulse), bh * (0.9 + 0.6 * pulse)), Stroke::new(2.0, fruit_color(kind).gamma_multiply(1.0 - pulse))));
    }
    // The count in a small badge.
    let badge = pos2(c.x + w * 0.5, bottom - bh * 0.1);
    let text = if count > 999 { "999+".to_owned() } else { count.to_string() };
    let galley = painter.layout_no_wrap(text, egui::FontId::new(h * 0.034, super::theme::bold()), Color32::WHITE);
    let pill = Rect::from_center_size(badge, galley.size() + vec2(h * 0.024, h * 0.012));
    painter.rect_filled(pill, pill.height() / 2.0, fruit_color(kind).gamma_multiply(0.95));
    painter.rect_stroke(pill, pill.height() / 2.0, Stroke::new(1.2, Color32::from_white_alpha(200)), egui::StrokeKind::Inside);
    painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

/// Picking one fruit: the tree shakes it loose, it flies in an arc to the basket and lands with a bounce.
pub fn harvesting(painter: &Painter, g: &Geo, kind: Fruit, t: f32) {
    let h = g.h();
    let r = h * 0.022;
    let from = pos2(
        g.crown.x + g.crown_rx * (0.15 + 0.5 * rnd(g.seed, 9600)),
        g.crown.y - g.crown_ry * (0.1 + 0.4 * rnd(g.seed, 9601)),
    );
    let to = basket_center(g) + vec2(0.0, -h * 0.07);
    let lift = smooth(0.0, 0.3, t);
    let fly = smooth(0.3, 1.5, t);
    if t < LANDS_AT + 0.05 {
        let wobble = if t < 0.3 { (t * 70.0).sin() * 2.0 * (t / 0.3) } else { 0.0 };
        let mut p = lerp_pos(from, to, fly);
        p.y -= (std::f32::consts::PI * fly).sin() * h * 0.14;
        p.x += wobble;
        // A glow around the fruit as it is plucked.
        painter.circle_filled(p, r * (1.6 + 0.8 * lift), Color32::from_rgba_unmultiplied(255, 244, 190, (70.0 * (1.0 - fly)) as u8));
        fruit(painter, kind, p, r * (1.0 + 0.2 * lift), t * 9.0 * fly, g.night);
    }
    // The "+1" rising from the basket.
    let since = t - LANDS_AT;
    if since > 0.0 {
        let fade = smooth(0.0, 0.2, since) * (1.0 - smooth(0.8, 1.3, since));
        let at = basket_center(g) + vec2(0.0, -h * 0.13 - since * h * 0.06);
        let galley = painter.layout_no_wrap("+1".to_owned(), egui::FontId::new(h * 0.05, super::theme::bold()), Color32::WHITE.gamma_multiply(fade));
        painter.galley(at - galley.size() / 2.0, galley, Color32::WHITE);
        if since < 0.9 {
            sparkles(painter, to, h * 0.09, h * 0.05, since + 0.3, if g.lite { 4 } else { 9 }, 1.0 - since / 0.9, g.seed ^ 0xB7, rgb(255, 238, 160));
        }
    }
}

/// When the fruit lands in the basket (seconds into the picking).
pub const LANDS_AT: f32 = 1.45;

/// How much the basket bounces (0 to 1) and how far its glow ring has opened (0 to 1) at second `t`.
pub fn harvest_bounce(t: f32) -> (f32, f32) {
    if t < LANDS_AT {
        return (0.0, 0.0);
    }
    let since = t - LANDS_AT;
    let bounce = smooth(0.0, 0.08, since) * (1.0 - smooth(0.08, 0.6, since)) * (since * 18.0).cos().abs();
    let ring = (since / 1.0).clamp(0.0, 1.0);
    (bounce, if ring > 0.0 && ring < 1.0 { ring } else { 0.0 })
}

// ------------------------------------------------------------------------------------ panel

/// What the buttons under the picture need to know.
pub struct Care {
    pub busy: bool,
    pub can_water: bool,
    pub watered_today: bool,
    pub water: funki::core::garden::WaterProgress,
    pub pending: u32,
    pub ripe: u32,
    pub basket: u32,
    pub fruit: Fruit,
    /// Cards the tree must have taken in before it bears fruit.
    pub fruit_from: u32,
    pub fed: u32,
}

/// Wrapped text that is not stretched to the width of the column (columns are justified).
fn plain(ui: &mut Ui, text: RichText) {
    ui.scope_builder(egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.add(egui::Label::new(text).wrap());
    });
}

/// `icon` leads the title; `fruit_after` puts a painted fruit after it instead.
#[allow(clippy::too_many_arguments)]
fn tile(ui: &mut Ui, app: &App, accent: Color32, soft: Color32, icon: Option<&str>, fruit_after: Option<Fruit>, title: &str, body: impl FnOnce(&mut Ui)) {
    let pal = app.pal;
    egui::Frame::new()
        .fill(mix(soft, pal.surface, 0.55))
        .stroke(Stroke::new(1.0, mix(pal.border, accent, 0.35)))
        .corner_radius(16)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The three cards are as tall as the tallest one (measured on the frame before).
            let id = egui::Id::unique(("tree-care-height", 0));
            let tallest: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
            ui.set_min_height(tallest);
            let top = ui.cursor().top();
            ui.horizontal(|ui| {
                if let Some(icon) = icon {
                    ui.label(widgets::icon_text(icon, 20.0).color(accent));
                }
                ui.label(bold_text(title, 17.0));
                if let Some(kind) = fruit_after {
                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                    fruit(ui.painter(), kind, rect.center(), 9.5, 0.0, 0.0);
                }
            });
            ui.add_space(4.0);
            body(ui);
            let used = ui.cursor().top() - top;
            ui.ctx().data_mut(|d| {
                let now: f32 = d.get_temp(egui::Id::unique(("tree-care-seen", 0))).unwrap_or(0.0);
                d.insert_temp(egui::Id::unique(("tree-care-seen", 0)), now.max(used));
            });
        });
}

/// Whether the fruit card is on screen (it carries the fruit's name, so nothing else repeats it).
pub fn fruit_tile_shown(care: &Care) -> bool {
    care.fed >= care.fruit_from || care.basket > 0
}

/// The three cards of buttons: water, plant food, fruit. Returns what the learner pressed.
pub fn panel(app: &App, ui: &mut Ui, care: &Care) -> Option<Kind> {
    let pal = app.pal;
    let mut pressed = None;
    let wide_now = ui.available_width() >= 640.0;
    ui.ctx().data_mut(|d| {
        let seen: f32 = d.get_temp(egui::Id::unique(("tree-care-seen", 0))).unwrap_or(0.0);
        d.insert_temp(egui::Id::unique(("tree-care-height", 0)), if wide_now { seen } else { 0.0 });
        d.insert_temp(egui::Id::unique(("tree-care-seen", 0)), 0.0f32);
    });
    let accent_water = if pal.dark { rgb(110, 190, 250) } else { rgb(40, 120, 210) };
    let soft_water = if pal.dark { rgb(30, 52, 80) } else { rgb(222, 238, 252) };
    let accent_food = if pal.dark { rgb(230, 190, 90) } else { rgb(160, 112, 20) };
    let soft_food = if pal.dark { rgb(66, 52, 26) } else { rgb(250, 240, 214) };
    let accent_fruit = {
        let c = fruit_color(care.fruit);
        if pal.dark { mix(c, Color32::WHITE, 0.25) } else { mix(c, Color32::BLACK, 0.1) }
    };
    let soft_fruit = mix(fruit_color(care.fruit), if pal.dark { rgb(30, 30, 36) } else { Color32::WHITE }, 0.85);
    let wide = ui.available_width() >= 640.0;
    let show_fruit = fruit_tile_shown(care);
    let columns = if show_fruit { 3 } else { 2 };
    let mut tiles: Vec<Box<dyn FnOnce(&mut Ui, &mut Option<Kind>) + '_>> = Vec::new();
    let c = care;
    tiles.push(Box::new(move |ui, pressed| {
        tile(ui, app, accent_water, soft_water, Some(icons::DROPLETS), None, t("tree.water"), |ui| {
            let (text, color) = if c.watered_today {
                (t("tree.water_done").to_owned(), pal.pass)
            } else if c.can_water {
                (t("tree.water_ready").to_owned(), pal.text)
            } else {
                use funki::core::garden::{WATER_ANSWERS, WATER_SECONDS};
                (tf("tree.water_locked", &[&c.water.answers.min(WATER_ANSWERS), &WATER_ANSWERS, &c.water.seconds.min(WATER_SECONDS), &WATER_SECONDS]), pal.muted)
            };
            plain(ui, RichText::new(text).color(color).size(13.5));
            if !c.watered_today && !c.can_water {
                use funki::core::garden::{WATER_TEST_PERCENT, WATER_TEST_QUESTIONS};
                plain(ui, RichText::new(tf("tree.water_alt", &[&WATER_TEST_QUESTIONS, &WATER_TEST_PERCENT])).color(pal.muted).size(12.0));
            }
            ui.add_space(8.0);
            ui.add_enabled_ui(c.can_water && !c.busy, |ui| {
                if widgets::primary(ui, &pal, icons::DROPLETS, t("tree.water_btn")).clicked() {
                    *pressed = Some(Kind::Water);
                }
            });
        });
    }));
    tiles.push(Box::new(move |ui, pressed| {
        tile(ui, app, accent_food, soft_food, Some(icons::SPROUT), None, t("tree.feed"), |ui| {
            let text = if c.pending > 0 { tf("tree.feed_ready", &[&c.pending]) } else { t("tree.feed_none").to_owned() };
            plain(ui, RichText::new(text).color(if c.pending > 0 { pal.text } else { pal.muted }).size(13.5));
            if c.pending > 0 && !c.watered_today {
                plain(ui, RichText::new(t("tree.feed_dry")).color(pal.muted).size(12.0));
            }
            ui.add_space(8.0);
            ui.add_enabled_ui(c.pending > 0 && c.watered_today && !c.busy, |ui| {
                if widgets::primary(ui, &pal, icons::SPROUT, t("tree.feed_btn")).clicked() {
                    *pressed = Some(Kind::Feed);
                }
            });
        });
    }));
    if show_fruit {
        tiles.push(Box::new(move |ui, pressed| {
            let name = fruit_name(c.fruit);
            tile(ui, app, accent_fruit, soft_fruit, None, Some(c.fruit), &tf("tree.fruit", &[&name]), |ui| {
                let text = if c.fed >= c.fruit_from { tf("tree.fruit_count", &[&c.ripe]) } else { tf("tree.fruit_later", &[&thousands(c.fruit_from)]) };
                plain(ui, RichText::new(text).color(pal.text).size(13.5));
                plain(ui, RichText::new(tf("tree.fruit_basket", &[&c.basket])).color(pal.muted).size(13.0));
                ui.add_space(6.0);
                ui.add_enabled_ui(c.ripe > 0 && !c.busy, |ui| {
                    if widgets::primary(ui, &pal, icons::HEART, t("tree.fruit_btn")).clicked() {
                        *pressed = Some(Kind::Harvest);
                    }
                });
            });
        }));
    }
    if wide {
        let mut sink = None;
        ui.columns(columns, |cols| {
            for (col, tile) in cols.iter_mut().zip(tiles) {
                tile(col, &mut sink);
            }
        });
        pressed = sink;
    } else {
        for tile in tiles {
            tile(ui, &mut pressed);
            ui.add_space(8.0);
        }
    }
    pressed
}

/// A small painted piece of fruit as a chip beside text.
pub fn fruit_chip(ui: &mut Ui, kind: Fruit, text: &str, fg: Color32, bg: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), fg);
    // Room for the fruit after the name: a gap, the widest fruit (the banana), and the chip's rounded end.
    let size = vec2(galley.size().x + 52.0, 26.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 255, bg);
    let (text_x, fruit_x) = if ui.layout().prefer_right_to_left() {
        // Right to left: the name starts at the right and the fruit follows it on the left.
        (rect.right() - 13.0 - galley.size().x, rect.right() - 13.0 - galley.size().x - 21.0)
    } else {
        (rect.left() + 13.0, rect.left() + 13.0 + galley.size().x + 21.0)
    };
    ui.painter().galley(pos2(text_x, rect.center().y - galley.size().y / 2.0), galley, fg);
    fruit(ui.painter(), kind, pos2(fruit_x, rect.center().y + 1.0), 7.0, 0.0, 0.0);
}

/// The fruit's name in the chosen language.
pub fn fruit_name(kind: Fruit) -> &'static str {
    match kind {
        Fruit::Apple => t("fruit.apple"),
        Fruit::Orange => t("fruit.orange"),
        Fruit::Banana => t("fruit.banana"),
        Fruit::Cherry => t("fruit.cherry"),
        Fruit::Lemon => t("fruit.lemon"),
        Fruit::Pear => t("fruit.pear"),
        Fruit::Peach => t("fruit.peach"),
        Fruit::Plum => t("fruit.plum"),
    }
}
