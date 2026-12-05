//! The study screen: a calm, distraction-free page (no sidebar, no banners).
//!
//! * Click the card to **flip** it: only one side is ever visible - the term, or its meaning.
//! * Two answers: **Pass** (finish the card) or **Repeat** (it returns after the next N cards,
//!   again and again, until you pass it). The queue logic lives in `scheduler::Session`.
//! * Rewards: every Pass drops a gem into the deck's bucket; every 5 passes in a row earns a
//!   sparkle. A full bucket (50 gems) is a level. Totals live in `stats.rs`.
//! * Anki media: images are drawn, `[sound:..]` clips play (automatically if enabled).
//! * Keys: Space/Enter flip - P pass - R repeat - Z undo - F fullscreen - Esc exit.

use super::widgets::{self, bar, button, button_ex, icon_button, paint_bucket, paint_gem, paint_sparkle, Icon, Kind};
use super::{FunkiApp, Screen, ToastKind};
use crate::htmltext::safe_media_name;
use crate::i18n::{tr, trf, trl};
use crate::media::{split_media, MediaCache, Seg};
use crate::model::{self, Schedule};
use crate::scheduler::{apply_pass, select_cards, Session, SessionSummary, StudyMode, StudyOptions};
use crate::stats::{bucket, BUCKET_SIZE, STREAK_FOR_STAR};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, RichText, Sense, Ui, UiBuilder};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// A reward flying from the card into the bucket.
pub(super) struct Fx {
    born: f64,
    from: Pos2,
    star: bool,
}

pub(super) struct PrevPass {
    card: Uuid,
    /// Schedule before the pass (`None` in practice mode, where the schedule is never touched).
    schedule: Option<Schedule>,
    first_try: bool,
    star: bool,
    secs: u32,
}

pub(super) enum LastAction {
    Pass(PrevPass),
    Repeat { secs: u32, streak_before: u32 },
}

pub(super) struct StudyState {
    pub(super) deck_id: Uuid,
    pub(super) session: Session,
    pub(super) flipped: bool,
    pub(super) last: Option<LastAction>,
    pub(super) return_to: Screen,
    pub(super) gems: u32,
    pub(super) stars: u32,
    pub(super) streak: u32,
    pub(super) fx: Vec<Fx>,
    pub(super) last_action_at: Instant,
    /// (card, side) whose audio has already been auto-played.
    pub(super) played: Option<(Uuid, bool)>,
    pub(super) bucket_pos: Option<Pos2>,
    pub(super) card_center: Pos2,
}

/// Owned copy of what the drawing code needs, so no borrow of `self` is held while drawing.
struct Snapshot {
    deck_name: String,
    media_dir: Option<PathBuf>,
    cram: bool,
    finished: bool,
    summary: SessionSummary,
    can_undo: bool,
    remaining: usize,
    flipped: bool,
    gap: usize,
    session_gems: u32,
    session_stars: u32,
    deck_gems: u64,
    autoplay: bool,
    played: Option<(Uuid, bool)>,
    card: Option<CardView>,
}

struct CardView {
    id: Uuid,
    front: String,
    back: String,
    repeats: u32,
    is_new: bool,
}

#[derive(Default)]
struct Act {
    exit: bool,
    undo: bool,
    pass: bool,
    repeat: bool,
    flip: bool,
    fullscreen: bool,
    practice_all: bool,
    skip_missing: bool,
    play: Option<String>,
    bucket_pos: Option<Pos2>,
    card_center: Option<Pos2>,
}

impl FunkiApp {
    pub(super) fn start_study(&mut self, deck_id: Uuid, mode: StudyMode) {
        let today = model::today();
        let opts = StudyOptions { mode, new_limit: self.settings.new_per_day as usize, shuffle: self.settings.shuffle };
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        let ids = match self.decks.iter().find(|d| d.id == deck_id) {
            Some(deck) => select_cards(deck, today, &opts, seed),
            None => return,
        };
        if ids.is_empty() {
            let msg = match mode {
                StudyMode::Due => trl("Nothing is due right now. Use \"Practice all cards\" to review anyway."),
                StudyMode::All => trl("This deck has no cards to practise yet."),
            };
            self.toast(ToastKind::Info, msg);
            return;
        }
        let return_to = if self.screen == Screen::Deck { Screen::Deck } else { Screen::Library };
        let session = Session::new(ids, self.settings.repeat_gap, mode == StudyMode::All);
        self.study = Some(StudyState {
            deck_id,
            session,
            flipped: false,
            last: None,
            return_to,
            gems: 0,
            stars: 0,
            streak: 0,
            fx: Vec::new(),
            last_action_at: Instant::now(),
            played: None,
            bucket_pos: None,
            card_center: Pos2::ZERO,
        });
        self.go(Screen::Study);
    }

    fn exit_study(&mut self) {
        let to = self.study.as_ref().map(|s| s.return_to).unwrap_or(Screen::Library);
        self.go(to);
    }

    fn study_pass(&mut self, now: f64) {
        let today = model::today();
        let Some(st) = self.study.as_mut() else { return };
        let Some(out) = st.session.pass() else { return };
        let secs = st.last_action_at.elapsed().as_secs().min(60) as u32;
        st.last_action_at = Instant::now();
        st.flipped = false;
        st.streak += 1;
        let star = st.streak % STREAK_FOR_STAR == 0;
        st.gems += 1;
        let first_try = out.repeats == 0;
        let deck_id = st.deck_id;
        let cram = st.session.cram;

        let mut schedule = None;
        if !cram {
            if let Some(card) = self.decks.iter_mut().find(|d| d.id == deck_id).and_then(|d| d.card_mut(out.card)) {
                schedule = Some(card.schedule.clone());
                apply_pass(&mut card.schedule, out.repeats, today);
                card.touch();
            }
        }
        let touched_deck = schedule.is_some();
        st.fx.push(Fx { born: now, from: st.card_center, star: false });
        if star {
            st.stars += 1;
            st.fx.push(Fx { born: now + 0.15, from: st.card_center, star: true });
        }
        st.last = Some(LastAction::Pass(PrevPass { card: out.card, schedule, first_try, star, secs }));

        self.stats.record_pass(deck_id, today, first_try, secs);
        if star {
            self.stats.record_star(deck_id);
        }
        self.mark_stats_dirty();
        if touched_deck {
            if let Some(d) = self.decks.iter_mut().find(|d| d.id == deck_id) {
                d.touch();
            }
            self.mark_dirty(deck_id);
        }
    }

    fn study_repeat(&mut self) {
        let today = model::today();
        let Some(st) = self.study.as_mut() else { return };
        if st.session.repeat().is_none() {
            return;
        }
        let secs = st.last_action_at.elapsed().as_secs().min(60) as u32;
        st.last_action_at = Instant::now();
        st.flipped = false;
        st.last = Some(LastAction::Repeat { secs, streak_before: st.streak });
        st.streak = 0;
        let deck_id = st.deck_id;
        self.stats.record_repeat(deck_id, today, secs);
        self.mark_stats_dirty();
    }

    fn study_undo(&mut self) {
        let today = model::today();
        let Some(st) = self.study.as_mut() else { return };
        let Some(undone) = st.session.undo() else { return };
        st.flipped = false;
        let deck_id = st.deck_id;
        let cram = st.session.cram;
        let mut restored = false;
        match st.last.take() {
            Some(LastAction::Pass(prev)) if undone.was_pass => {
                st.gems = st.gems.saturating_sub(1);
                st.streak = st.streak.saturating_sub(1);
                if prev.star {
                    st.stars = st.stars.saturating_sub(1);
                }
                if let (false, Some(schedule)) = (cram, prev.schedule.clone()) {
                    if let Some(card) = self.decks.iter_mut().find(|d| d.id == deck_id).and_then(|d| d.card_mut(prev.card)) {
                        card.schedule = schedule;
                        card.touch();
                        restored = true;
                    }
                }
                self.stats.undo_pass(deck_id, today, prev.first_try, prev.star, prev.secs);
            }
            Some(LastAction::Repeat { secs, streak_before }) if !undone.was_pass => {
                st.streak = streak_before;
                self.stats.undo_repeat(deck_id, today, secs);
            }
            _ => {}
        }
        self.mark_stats_dirty();
        if restored {
            self.mark_dirty(deck_id);
        }
    }

    /// A queued card no longer exists in the deck: drop it from the queue without scoring it.
    fn study_skip_missing(&mut self) {
        if let Some(st) = self.study.as_mut() {
            st.session.pass();
            st.last = None;
            st.flipped = false;
        }
    }

    fn study_snapshot(&self) -> Option<Snapshot> {
        let st = self.study.as_ref()?;
        let deck = self.decks.iter().find(|d| d.id == st.deck_id)?;
        let media_dir = deck.media_dir.as_ref().filter(|d| safe_media_name(d) == **d).map(|d| self.store.media_dir().join(d));
        let card = st.session.current().and_then(|id| deck.card(id)).map(|c| CardView {
            id: c.id,
            front: c.front.clone(),
            back: c.back.clone(),
            repeats: st.session.repeats_of(c.id),
            is_new: c.schedule.is_new(),
        });
        Some(Snapshot {
            deck_name: deck.name.clone(),
            media_dir,
            cram: st.session.cram,
            finished: st.session.is_finished(),
            summary: st.session.summary(),
            can_undo: st.session.can_undo(),
            remaining: st.session.remaining(),
            flipped: st.flipped,
            gap: self.settings.repeat_gap,
            session_gems: st.gems,
            session_stars: st.stars,
            deck_gems: self.stats.gems(st.deck_id),
            autoplay: self.settings.autoplay_audio,
            played: st.played,
            card,
        })
    }

    pub(super) fn study_ui(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let Some(snap) = self.study_snapshot() else {
            self.go(Screen::Library);
            return;
        };

        let mut act = Act::default();
        let (space, pass_key, repeat_key, undo_key, fs_key, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Space) || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::P),
                i.consume_key(egui::Modifiers::NONE, egui::Key::R),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z),
                i.consume_key(egui::Modifiers::NONE, egui::Key::F),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        act.exit = esc;
        act.fullscreen = fs_key;
        act.undo = undo_key && snap.can_undo;
        if !snap.finished {
            act.flip = space;
            act.pass = pass_key;
            act.repeat = repeat_key;
        }

        top_bar(ui, &p, &ctx, &snap, &mut act);
        ui.add_space(10.0);

        if snap.finished {
            summary_ui(ui, &p, &snap, &mut act);
        } else if let Some(card) = &snap.card {
            card_ui(ui, &p, &mut self.media, &snap, card, &mut act);
            // auto-play the first clip of whichever side just appeared
            let key = (card.id, snap.flipped);
            if snap.played != Some(key) {
                if snap.autoplay {
                    let text = if snap.flipped { &card.back } else { &card.front };
                    act.play = split_media(text).into_iter().find_map(|s| if let Seg::Sound(n) = s { Some(n.to_string()) } else { None });
                }
                if let Some(st) = self.study.as_mut() {
                    st.played = Some(key);
                }
            }
        } else {
            act.skip_missing = true;
        }

        // ---- apply (one navigation/answer action per frame) ----
        if let Some(pos) = act.bucket_pos {
            if let Some(st) = self.study.as_mut() {
                st.bucket_pos = Some(pos);
            }
        }
        if let Some(pos) = act.card_center {
            if let Some(st) = self.study.as_mut() {
                st.card_center = pos;
            }
        }
        if let Some(name) = act.play.take() {
            if let Some(dir) = &snap.media_dir {
                if safe_media_name(&name) == name {
                    self.audio.play(dir.join(&name));
                }
            }
        }
        if act.fullscreen {
            self.fullscreen = !self.fullscreen;
            self.want_fullscreen = Some(self.fullscreen);
        }
        if act.exit {
            self.exit_study();
            return;
        } else if act.undo {
            self.study_undo();
        } else if act.pass {
            self.study_pass(now);
        } else if act.repeat {
            self.study_repeat();
        } else if act.flip {
            if let Some(st) = self.study.as_mut() {
                st.flipped = !st.flipped;
            }
        } else if act.practice_all {
            if let Some(id) = self.study.as_ref().map(|s| s.deck_id) {
                self.start_study(id, StudyMode::All);
            }
        } else if act.skip_missing {
            self.study_skip_missing();
        }

        // ---- rewards flying into the bucket ----
        if let Some(st) = self.study.as_mut() {
            st.fx.retain(|f| now - f.born < 0.9);
            if !st.fx.is_empty() {
                ctx.request_repaint();
                if let Some(to) = st.bucket_pos {
                    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("study_fx")));
                    for f in &st.fx {
                        let t = ((now - f.born) / 0.75).clamp(0.0, 1.0) as f32;
                        if now < f.born {
                            continue;
                        }
                        let ease = 1.0 - (1.0 - t).powi(3);
                        let arc = (std::f32::consts::PI * t).sin() * 46.0;
                        let pos = Pos2::new(f.from.x + (to.x - f.from.x) * ease, f.from.y + (to.y - f.from.y) * ease - arc);
                        let alpha = if t > 0.85 { (1.0 - t) / 0.15 } else { 1.0 };
                        let size = 15.0 * (1.0 - 0.35 * t);
                        if f.star {
                            paint_sparkle(&painter, pos, size * 1.1, p.sparkle, alpha);
                        } else {
                            paint_gem(&painter, pos, size, p.gem, alpha);
                        }
                    }
                }
            }
        }
    }
}

fn top_bar(ui: &mut Ui, p: &Palette, ctx: &egui::Context, snap: &Snapshot, act: &mut Act) {
    ui.horizontal(|ui| {
        if icon_button(ui, p, Icon::Close, &tr("Exit (Esc)")).clicked() {
            act.exit = true;
        }
        let done = snap.summary.passed as f32 / snap.summary.total.max(1) as f32;
        let bar_w = (ui.available_width() - 250.0).max(60.0);
        bar(ui, p, bar_w, 6.0, &[(done, p.accent)]);
        ui.label(RichText::new(format!("{}/{}", snap.summary.passed, snap.summary.total)).size(12.5).color(p.text_dim));

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, p, Icon::Fullscreen, &tr("Fullscreen (F)")).clicked() {
                act.fullscreen = true;
            }
            if snap.can_undo && icon_button(ui, p, Icon::Undo, &tr("Undo the last answer (Z)")).clicked() {
                act.undo = true;
            }
            // reward bucket: fills with this deck's gems
            let (level, fill, inside) = bucket(snap.deck_gems);
            let label = if level > 0 { format!("{inside}/{BUCKET_SIZE} · x{level}") } else { format!("{inside}/{BUCKET_SIZE}") };
            ui.label(RichText::new(label).size(12.5).color(p.text_dim));
            let (brect, resp) = ui.allocate_exact_size(vec2(28.0, 34.0), Sense::hover());
            let shown = ctx.animate_value_with_time(Id::new("study_bucket_fill"), fill, 0.5);
            paint_bucket(ui.painter(), brect, shown, p);
            act.bucket_pos = Some(brect.center());
            resp.on_hover_text(trf("{gems} gems in this bucket · {session} earned this session", &[("gems", inside.to_string()), ("session", snap.session_gems.to_string())]));
        });
    });
}

fn est_height(text: &str, size: f32, width: f32) -> f32 {
    let mut h = 0.0;
    for seg in split_media(text) {
        h += match seg {
            Seg::Text(t) => {
                let chars_per_line = (width / (size * 0.55)).max(8.0);
                t.split('\n').filter(|l| !l.trim().is_empty()).map(|l| (l.chars().count() as f32 / chars_per_line).ceil().max(1.0)).sum::<f32>() * size * 1.4
            }
            Seg::Image(_) => 250.0,
            Seg::Sound(_) => 44.0,
        };
    }
    h
}

fn size_for(text: &str, big: f32, small: f32) -> f32 {
    let n = text.chars().count();
    if n > 240 {
        small
    } else if n > 90 {
        (big + small) / 2.0
    } else {
        big
    }
}

fn render_face(ui: &mut Ui, p: &Palette, cache: &mut MediaCache, dir: Option<&Path>, text: &str, size: f32, color: Color32, act: &mut Act) {
    let avail_w = ui.available_width();
    for seg in split_media(text) {
        match seg {
            Seg::Text(t) => {
                let t = t.trim_matches('\n');
                if !t.trim().is_empty() {
                    widgets::block(ui, t, size, color, true);
                }
            }
            Seg::Image(name) => {
                let tex = match dir {
                    Some(d) => cache.texture(ui.ctx(), d, name),
                    None => None,
                };
                match tex {
                    Some(t) => {
                        ui.add(egui::Image::new(t).max_size(vec2(avail_w, 320.0)).corner_radius(CornerRadius::same(12)));
                    }
                    None => {
                        ui.label(RichText::new(trf("[image not found: {name}]", &[("name", name.to_string())])).size(13.0).color(p.text_dim));
                    }
                }
            }
            Seg::Sound(name) => {
                // a play button that does not flip the card
                let label = tr("Play sound");
                let galley = ui.painter().layout_no_wrap(label, FontId::proportional(14.0), p.text);
                let size = vec2(galley.size().x + 56.0, 34.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                ui.painter().rect_filled(rect, CornerRadius::same(17), p.accent_soft.gamma_multiply(1.0 + t));
                widgets::paint_icon(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(16.0, 16.0)), Icon::Play, p.accent);
                ui.painter().galley(rect.left_center() + vec2(38.0, -galley.size().y / 2.0), galley, p.text);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    act.play = Some(name.to_string());
                }
            }
        }
    }
}

fn card_ui(ui: &mut Ui, p: &Palette, cache: &mut MediaCache, snap: &Snapshot, card: &CardView, act: &mut Act) {
    let avail = ui.available_size();
    let card_w = avail.x.min(920.0);
    let card_h = (avail.y - 130.0).clamp(220.0, 660.0);
    let dir = snap.media_dir.as_deref();

    ui.allocate_ui_with_layout(vec2(avail.x, card_h), Layout::top_down(Align::Center), |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
        act.card_center = Some(rect.center());
        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
        let radius = CornerRadius::same(28);
        ui.painter().rect_filled(rect.expand(1.0), radius, p.border.lerp_to_gamma(p.accent, 0.5 * hover));
        ui.painter().rect_filled(rect, radius, p.surface);

        let side_label = if snap.flipped { tr("MEANING") } else { tr("TERM") };
        ui.painter().text(rect.left_top() + vec2(26.0, 20.0), Align2::LEFT_TOP, side_label, FontId::proportional(11.5), p.text_dim);
        let mut tags = String::new();
        if card.is_new {
            tags.push_str(&tr("New"));
        }
        if card.repeats > 0 {
            if !tags.is_empty() {
                tags.push_str("  ·  ");
            }
            tags.push_str(&trf("Repeat x{n}", &[("n", card.repeats.to_string())]));
        }
        if !tags.is_empty() {
            ui.painter().text(rect.right_top() + vec2(-26.0, 20.0), Align2::RIGHT_TOP, tags, FontId::proportional(12.0), p.warn);
        }

        let inner = rect.shrink2(vec2(40.0, 48.0));
        let (face, big, small) = if snap.flipped { (&card.back, 26.0, 18.0) } else { (&card.front, 38.0, 22.0) };
        let size = size_for(face, big, small);
        let pad = ((inner.height() - est_height(face, size, inner.width())) / 2.0).clamp(0.0, inner.height() * 0.35);
        let fade = ui.ctx().animate_bool_with_time(Id::new(("study_face", card.id, snap.flipped)), true, 0.18);

        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Center)));
        child.set_opacity(fade);
        egui::ScrollArea::vertical().id_salt(("study_scroll", card.id, snap.flipped)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.add_space(pad);
            render_face(ui, p, cache, dir, face, size, p.text, act);
        });

        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            act.flip = true;
        }
    });

    ui.add_space(14.0);
    let btn_w = 170.0;
    let (repeat_label, pass_label) = (format!("{}  ·  R", tr("Repeat")), format!("{}  ·  P", tr("Pass")));
    let repeat_tip = trf("Comes back after {n} other cards, until you pass it", &[("n", snap.gap.to_string())]);
    if avail.x >= btn_w * 2.0 + 16.0 {
        let total = btn_w * 2.0 + 16.0;
        ui.horizontal(|ui| {
            ui.add_space(((avail.x - total) / 2.0).max(0.0));
            ui.spacing_mut().item_spacing.x = 16.0;
            if button_ex(ui, p, Kind::Secondary, &repeat_label, true, btn_w).on_hover_text(&repeat_tip).clicked() {
                act.repeat = true;
            }
            if button_ex(ui, p, Kind::Primary, &pass_label, true, btn_w).on_hover_text(tr("Done with this card for now")).clicked() {
                act.pass = true;
            }
        });
    } else {
        ui.vertical_centered(|ui| {
            if button_ex(ui, p, Kind::Secondary, &repeat_label, true, btn_w).clicked() {
                act.repeat = true;
            }
            if button_ex(ui, p, Kind::Primary, &pass_label, true, btn_w).clicked() {
                act.pass = true;
            }
        });
    }
    ui.add_space(6.0);
    ui.vertical_centered(|ui| {
        widgets::block(ui, &trf("Click the card to flip it · Repeat returns after {n} cards · F fullscreen", &[("n", snap.gap.to_string())]), 12.5, p.text_dim, true);
    });
}

fn summary_ui(ui: &mut Ui, p: &Palette, snap: &Snapshot, act: &mut Act) {
    let s = snap.summary;
    let rate = if s.total > 0 { s.first_try * 100 / s.total } else { 0 };
    let avail = ui.available_width();
    let card_w = avail.min(660.0);
    let (level, fill, inside) = bucket(snap.deck_gems);
    ui.vertical_centered(|ui| {
        ui.allocate_ui(vec2(card_w, 10.0), |ui| {
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(card_w - 38.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("Session complete")).size(28.0).strong().color(p.text));
                    let sub = if snap.cram { trl("Practice mode: your schedule was not changed.") } else { trl("Your progress has been saved.") };
                    widgets::block(ui, &sub, 14.0, p.text_dim, true);
                    ui.add_space(16.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(28.0, 10.0);
                        stat(ui, p, s.passed.to_string(), &tr("cards passed"));
                        stat(ui, p, format!("{rate}%"), &tr("passed first try"));
                        stat(ui, p, s.repeat_presses.to_string(), &tr("repeats"));
                    });
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let (grect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                        paint_gem(ui.painter(), grect.center(), 10.0, p.gem, 1.0);
                        ui.label(RichText::new(trf("+{n} gems", &[("n", snap.session_gems.to_string())])).size(16.0).strong().color(p.text));
                        if snap.session_stars > 0 {
                            let (srect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                            paint_sparkle(ui.painter(), srect.center(), 10.0, p.sparkle, 1.0);
                            ui.label(RichText::new(trf("+{n} sparkles", &[("n", snap.session_stars.to_string())])).size(16.0).strong().color(p.text));
                        }
                    });
                    ui.add_space(6.0);
                    bar(ui, p, (card_w - 80.0).max(80.0), 10.0, &[(fill, p.gem)]);
                    let bucket_text = if level > 0 { trf("Bucket {inside}/{size} · level {level}", &[("inside", inside.to_string()), ("size", BUCKET_SIZE.to_string()), ("level", level.to_string())]) } else { trf("Bucket {inside}/{size}", &[("inside", inside.to_string()), ("size", BUCKET_SIZE.to_string())]) };
                    ui.label(RichText::new(bucket_text).size(12.5).color(p.text_dim));
                    ui.add_space(18.0);
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, p, Kind::Primary, &tr("Back to decks")).clicked() {
                            act.exit = true;
                        }
                        if button(ui, p, Kind::Secondary, &tr("Practice all cards")).clicked() {
                            act.practice_all = true;
                        }
                        if snap.can_undo && button(ui, p, Kind::Ghost, &tr("Undo last answer")).clicked() {
                            act.undo = true;
                        }
                    });
                });
            });
        });
    });
}

fn stat(ui: &mut Ui, p: &Palette, value: String, label: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).size(30.0).strong().color(p.accent));
        ui.label(RichText::new(label).size(12.5).color(p.text_dim));
    });
}
