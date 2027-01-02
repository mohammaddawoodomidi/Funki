// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Development aids, driven by environment variables. They exist so screens can
//! be photographed headlessly (Xvfb) and do nothing unless a variable is set.
//!
//! * `FUNKI_DEMO=1`        fill an empty library with demo decks, notes and history
//! * `FUNKI_SIZE=WxH`      initial window size
//! * `FUNKI_DEV_SCREEN`    decks | deck | notes | stats | settings | study | study-flip | new-deck | extract
//!                         | view | view-flip | edit | pictures | scripts
//! * `FUNKI_DEV_SHOT=path` save a screenshot after a few frames, then quit
//! * `FUNKI_DEV_LANG`      en | de | es | tr | fa
//! * `FUNKI_DEV_THEME`     light | dark
//! * `FUNKI_DEV_FED=n`     the tree has taken in n cards; `FUNKI_DEV_FRUIT=apple|orange|...` its fruit
//! * `FUNKI_DEV_TREE_ACT=water|feed|harvest` and `FUNKI_DEV_TREE_T=seconds` hold that care at that moment

use super::{App, Dialog, Screen};
use eframe::egui;
use funki::core::library::{Library, StudyScope};
use funki::core::model::{Accent, Language, ThemeChoice};
use funki::core::stats::{self, DayActivity};

/// Lets the launcher's fallback be tested: `FUNKI_DEV_CRASH=wgpu` makes the window process die
/// hard (like a graphics driver crash) and `FUNKI_DEV_HANG=wgpu` makes it hang, but only for
/// that renderer.
pub fn simulate_failure(renderer: &str) {
    if std::env::var("FUNKI_DEV_CRASH").is_ok_and(|r| r == renderer || r == "all") {
        std::process::abort();
    }
    if std::env::var("FUNKI_DEV_HANG").is_ok_and(|r| r == renderer || r == "all") {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
}

pub fn window_size() -> Option<[f32; 2]> {
    let v = std::env::var("FUNKI_SIZE").ok()?;
    let (w, h) = v.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

const GERMAN: &[(&str, &str)] = &[
    ("der Apfel", "the apple"), ("die Straße", "the street"), ("das Fahrrad", "the bicycle"),
    ("die Bücherei", "the library"), ("schön", "beautiful"), ("Entschuldigung", "excuse me"),
    ("der Flughafen", "the airport"), ("gemütlich", "cosy"), ("die Schildkröte", "the turtle"),
    ("Spaß haben", "to have fun"), ("heute", "today"), ("das Gewitter", "thunderstorm"),
];
const SPANISH: &[(&str, &str)] = &[
    ("la manzana", "the apple"), ("¿Dónde está la estación?", "Where is the station?"),
    ("el niño", "the boy"), ("mañana", "tomorrow"), ("el corazón", "the heart"),
    ("la biblioteca", "the library"), ("sobremesa", "time spent chatting after a meal"),
    ("el pingüino", "the penguin"), ("gracias", "thank you"), ("cumpleaños", "birthday"),
];
const TURKISH: &[(&str, &str)] = &[
    ("elma", "apple"), ("İstanbul", "Istanbul"), ("ışık", "light"), ("şeftali", "peach"),
    ("öğretmen", "teacher"), ("ağaç", "tree"), ("güneş", "sun"), ("çiçek", "flower"),
    ("kütüphane", "library"), ("Iğdır", "a city in eastern Türkiye"),
];
const PERSIAN: &[(&str, &str)] = &[
    ("سلام", "hello"), ("کتاب", "book"), ("دوست", "friend"), ("خانه", "house"),
    ("آب", "water"), ("می‌خواهم یاد بگیرم", "I want to learn"), ("مدرسه", "school"),
    ("گل", "flower"), ("شب بخیر", "good night"), ("کتابخانه", "library"),
];

pub fn seed_if_requested(lib: &mut Library) {
    if std::env::var_os("FUNKI_DEMO").is_none() || !lib.decks.is_empty() {
        return;
    }
    let sets: [(&str, &[(&str, &str)]); 4] = [
        ("Languages::German", GERMAN),
        ("Languages::Spanish", SPANISH),
        ("Languages::Turkish", TURKISH),
        ("فارسی", PERSIAN),
    ];
    let learned = std::env::var("FUNKI_DEV_LEARNED").ok().and_then(|v| v.parse().ok()).unwrap_or(1240);
    let fed: Option<u32> = std::env::var("FUNKI_DEV_FED").ok().and_then(|v| v.parse().ok());
    lib.milestones.dev_fill(learned.max(fed.unwrap_or(0)), stats::today());
    if let Some(fed) = fed {
        let garden = &mut lib.progress.garden;
        garden.planted = true;
        garden.fed = fed;
        garden.fruit = std::env::var("FUNKI_DEV_FRUIT")
            .ok()
            .and_then(|name| funki::core::garden::Fruit::ALL.into_iter().find(|f| format!("{f:?}").eq_ignore_ascii_case(&name)))
            .unwrap_or(funki::core::garden::Fruit::Apple);
        garden.harvested = 7;
        lib.mark_progress();
    }
    let mut ids = Vec::new();
    for (name, cards) in sets {
        let id = lib.ensure_deck(name);
        for (front, back) in cards {
            let _ = lib.add_card(id, (*front).into(), (*back).into(), vec!["demo".into()], None);
        }
        ids.push(id);
    }
    // Pictures, sound, an occlusion card and scripts that need system fonts.
    {
        use funki::core::html::{self, Shape, ShapeKind};
        let id = lib.ensure_deck("Demo::Pictures and sound");
        let dir = lib.media_dir();
        let png = demo_png();
        let wav = demo_wav();
        let (img, snd) = (
            funki::core::media::store(&dir, "demo-map.png", &png).unwrap_or_default(),
            funki::core::media::store(&dir, "demo-tone.wav", &wav).unwrap_or_default(),
        );
        let _ = lib.add_card(id, format!("What is shown?<br><img src=\"{img}\">"), format!("A colourful map<br>[sound:{snd}]"), vec![], None);
        let _ = lib.add_card(id, format!("[sound:{snd}]Which sound is this?"), format!("A short tone<br><img src=\"{img}\">"), vec![], None);
        let shapes = vec![
            Shape { kind: ShapeKind::Rect { left: 0.12, top: 0.18, width: 0.3, height: 0.25 }, group: 1, hide_always: true },
            Shape { kind: ShapeKind::Ellipse { left: 0.55, top: 0.5, rx: 0.14, ry: 0.2 }, group: 2, hide_always: true },
        ];
        let _ = lib.add_card(id, html::occlusion_html(&img, 1, false, &shapes), format!("{}<hr><div>Extra notes</div>", html::occlusion_html(&img, 1, true, &shapes)), vec![], None);
        let scripts = lib.ensure_deck("Demo::Scripts");
        for (f, b) in [
            ("日本語の勉強", "Studying Japanese"), ("中文 汉字", "Chinese characters"), ("한국어", "Korean"),
            ("العربية", "Arabic"), ("עברית", "Hebrew"), ("ไทย", "Thai"), ("हिन्दी", "Hindi"), ("Ελληνικά", "Greek"),
            ("Русский язык", "Russian"), ("E = mc\\^2 and \\(\\frac{a}{b}\\)", "maths"),
        ] {
            let _ = lib.add_card(scripts, f.into(), b.into(), vec![], None);
        }
        // A dictionary-style deck whose back repeats the front, and a very wordy card.
        let dict = lib.ensure_deck("Demo::Dictionary");
        let _ = lib.add_card(dict, "ephemeral /i'femərəl/".into(), "ephemeral /i'femərəl/<br><i>adjective</i><br>&bull; lasting a very short time<br>&bull; an ephemeral joy<br>&bull; ephemeral fashions".into(), vec![], None);
        let _ = lib.add_card(
            dict,
            "Explain what a photosynthesis light reaction does and where it takes place in the cell".into(),
            "The light-dependent reactions take place in the thylakoid membranes of the chloroplasts. Light energy absorbed by chlorophyll drives the splitting of water, which releases oxygen, and the energy is stored temporarily as ATP and NADPH. Those two molecules then power the Calvin cycle in the stroma, where carbon dioxide is fixed into sugar. Without the light reactions the Calvin cycle would have no energy supply, which is why the process stops in the dark after the stored ATP and NADPH are used up.".into(),
            vec![],
            None,
        );
        // A card with a hidden hint behind a link, the way many shared decks do it.
        let _ = lib.add_card(
            dict,
            "Which layer of the OSI model routes packets?<br><a href=\"#\" onclick=\"document.getElementById('h1').style.display='block'; return false;\">Show hint</a><div id=\"h1\" style=\"display:none\">It is the layer where IP addresses live.</div>".into(),
            "Layer 3, the network layer".into(),
            vec![],
            None,
        );
    }
    // Many more decks, to see how a long list behaves.
    for n in 1..=14 {
        let id = lib.ensure_deck(&format!("Science::Topic {n:02} with a rather long descriptive name"));
        for k in 0..(n * 3) {
            let _ = lib.add_card(id, format!("Term {k}"), format!("Meaning of term {k}"), vec![], None);
        }
        ids.push(id);
    }
    // Progress: some cards passed, some repeated, plus a month of history.
    let today = stats::today();
    for (i, id) in ids.iter().enumerate() {
        let cards: Vec<u64> = lib.deck(*id).map(|d| d.cards.iter().map(|c| c.id).collect()).unwrap_or_default();
        for (k, card) in cards.iter().enumerate() {
            if k * 5 < cards.len() * (i % 5 + 1) {
                let p = lib.progress.cards.entry(*card).or_default();
                p.passes = 1 + (k % 3) as u32;
                p.repeats = (k % 4) as u32;
                p.passed = k % 7 != 0;
            }
        }
        let gems = lib.progress.gems.entry(*id).or_default();
        *gems += (i as u64 * 7) % 40 + 3;
    }
    // Practice time: minutes for most decks, a very long stretch for one, and one finished deck.
    for (i, id) in ids.iter().enumerate() {
        let secs = match i {
            3 => 1008 * 3600,
            7 => 3 * 3600 + 25 * 60,
            _ => 300 + (i as u64 * 937) % 4000,
        };
        lib.add_deck_seconds(*id, secs);
    }
    if let Some(id) = ids.get(5).copied() {
        let cards: Vec<u64> = lib.deck(id).map(|d| d.cards.iter().map(|c| c.id).collect()).unwrap_or_default();
        for card in cards {
            lib.progress.cards.entry(card).or_default().passed = true;
        }
        lib.note_completion(id);
    }
    // A few weeks of finished tests, getting gradually better, with some cards that are always missed.
    {
        use funki::core::quiz::{self, Rng};
        let now = chrono::Local::now().timestamp_millis();
        let mut rng = Rng::new(99);
        let decks: Vec<(u64, String)> = lib.decks.iter().filter(|d| d.cards.len() >= 8).map(|d| (d.id, d.name.clone())).take(5).collect();
        for round in 0..14i64 {
            let (deck, name) = decks[(round as usize * 3) % decks.len()].clone();
            let (cards, excluded) = quiz::eligible(lib.test_candidates(deck));
            if let Ok(paper) = quiz::build_paper(&cards, excluded, 20, None, &mut rng) {
                let skill = 55 + (round * 3) as usize + (deck % 7) as usize * 2;
                let answers: Vec<Option<usize>> = paper
                    .questions
                    .iter()
                    .enumerate()
                    .map(|(i, q)| {
                        if i % 9 == 4 && round % 3 == 0 {
                            return None;
                        }
                        let hard = q.card % 5 == 0;
                        Some(if rng.below(100) < if hard { 25 } else { skill.min(97) } { q.correct } else { (q.correct + 1) % q.choices.len() })
                    })
                    .collect();
                let when = now - (14 - round) * 86_400_000 + round * 1_000_003;
                let result = quiz::grade(&paper, &answers, deck, &name, 0, when, 120 + (round as u32 * 37) % 200);
                lib.record_test(result);
            }
        }
    }
    // Retention: a spread of memory levels over the learned cards, a best run, and some past checks.
    {
        use funki::core::quiz::{self, Rng};
        use funki::core::retention::{Memory, RETENTION_DECK};
        let now = chrono::Local::now().timestamp_millis();
        let learned: Vec<u64> = lib.learned_ids().into_iter().collect();
        for (k, id) in learned.iter().enumerate() {
            match k % 5 {
                0 | 1 => {}
                2 => {
                    lib.progress.retention.insert(*id, Memory { level: 4, checks: 5, hits: 5, last_ms: now - 2 * 86_400_000, last_hit: true });
                }
                3 => {
                    lib.progress.retention.insert(*id, Memory { level: 1, checks: 3, hits: 1, last_ms: now - 9 * 86_400_000, last_hit: false });
                }
                _ => {
                    lib.progress.retention.insert(*id, Memory { level: 2, checks: 2, hits: 2, last_ms: now - 6 * 86_400_000, last_hit: true });
                }
            }
        }
        lib.progress.best_run = 17;
        let mut rng = Rng::new(7);
        if let Some((deck, _)) = lib.decks.iter().find(|d| d.cards.len() >= 8).map(|d| (d.id, 0)) {
            let (cards, excluded) = quiz::eligible(lib.test_candidates(deck));
            for round in 0..6i64 {
                if let Ok(paper) = quiz::build_paper(&cards, excluded, 10, None, &mut rng) {
                    let answers: Vec<Option<usize>> = paper.questions.iter().map(|q| Some(if rng.below(100) < 60 + round as usize * 6 { q.correct } else { (q.correct + 1) % q.choices.len() })).collect();
                    let when = now - (6 - round) * 3 * 86_400_000;
                    let result = quiz::grade(&paper, &answers, RETENTION_DECK, "Retention", 0, when, 60 + round as u32 * 9);
                    lib.record_test(result);
                }
            }
        }
    }
    for back in 0..45 {
        if back % 6 == 5 {
            continue;
        }
        let a = DayActivity {
            passes: 8 + (back * 7 % 25) as u32,
            repeats: 2 + (back * 5 % 9) as u32,
            seconds: 300 + (back * 97 % 1500) as u32,
            real: Some(10),
            ..Default::default()
        };
        lib.progress.activity.insert(today - back, a);
    }
    // FUNKI_DEV_DRY=N: the last study day was N days ago (FUNKI_DEV_STREAK days in a row).
    if let Some(dry) = std::env::var("FUNKI_DEV_DRY").ok().and_then(|v| v.parse::<i32>().ok()) {
        let streak = std::env::var("FUNKI_DEV_STREAK").ok().and_then(|v| v.parse::<i32>().ok()).unwrap_or(5);
        lib.progress.activity.clear();
        lib.tests.clear();
        for k in 0..streak {
            lib.progress.activity.insert(today - dry - k, DayActivity { passes: 12, repeats: 3, seconds: 600, real: Some(15), ..Default::default() });
        }
    }
    if let Some(n) = std::env::var("FUNKI_DEV_BIG").ok().and_then(|v| v.parse::<usize>().ok()) {
        seed_big(lib, n);
    }
    lib.create_note("Biology", "Cell organelles", "# Cell organelles\n\nmitochondria :: powerhouse of the cell\nnucleus :: stores DNA\n\n- **ribosome**: builds proteins\n- the ==Golgi apparatus== packages proteins\n");
    lib.create_note("", "Reading list", "- [ ] Finish chapter 3\n- [x] Summarise chapter 2\n\n> Repetition is the mother of learning.\n");
    lib.mark_progress();
    let _ = lib.flush();
}

/// `FUNKI_DEV_BIG=N`: one deck of N cards, 120 small decks with sub-decks and a full history of
/// finished tests, to see how the screens cope with a large library.
fn seed_big(lib: &mut Library, n: usize) {
    use funki::core::quiz::{self, Rng};
    let huge = lib.ensure_deck("Huge deck");
    for k in 0..n {
        let _ = lib.add_card(huge, format!("<b>Term {k}</b>"), format!("Meaning of term {k}, a sentence of ordinary length."), vec![], None);
    }
    let mut small = Vec::new();
    for i in 0..120 {
        for part in ["", "::Part A", "::Part B"] {
            let id = lib.ensure_deck(&format!("Pile::Deck {i:03}{part}"));
            for k in 0..15 {
                let _ = lib.add_card(id, format!("Item {i}-{k}"), format!("Answer {i}-{k}"), vec![], None);
            }
            small.push(id);
        }
    }
    let mut rng = Rng::new(5);
    let now = chrono::Local::now().timestamp_millis();
    for t in 0..quiz::HISTORY_LIMIT.min(400) {
        let deck = small[t % small.len()];
        let name = lib.deck(deck).map(|d| d.name.clone()).unwrap_or_default();
        let (cards, excluded) = quiz::eligible(lib.test_candidates(deck));
        if let Ok(paper) = quiz::build_paper(&cards, excluded, 20, None, &mut rng) {
            let answers: Vec<Option<usize>> = paper.questions.iter().map(|q| Some(if rng.below(100) < 70 { q.correct } else { (q.correct + 1) % q.choices.len() })).collect();
            lib.record_test(quiz::grade(&paper, &answers, deck, &name, 0, now - (400 - t as i64) * 3_600_000, 150));
        }
    }
}

fn demo_png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(320, 200, |x, y| {
        let (r, g, b) = if (40..130).contains(&x) && (36..86).contains(&y) {
            (255, 180, 120)
        } else if (176..260).contains(&x) && (100..180).contains(&y) {
            (120, 200, 150)
        } else {
            (190 + (x / 12) as u8 % 40, 215, 255 - (y / 8) as u8)
        };
        image::Rgba([r, g, b, 255])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = img.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

fn demo_wav() -> Vec<u8> {
    let rate = 8000u32;
    let samples: Vec<i16> = (0..rate / 2).map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 8000.0) as i16).collect();
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[derive(Default)]
struct Hook {
    frames: u32,
    started: bool,
    shot_requested: bool,
}

static SHOT: std::sync::OnceLock<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>> = std::sync::OnceLock::new();

thread_local! {
    static HOOK: std::cell::RefCell<Hook> = std::cell::RefCell::new(Hook::default());
}

fn first_deck(app: &App) -> Option<u64> {
    app.lib.decks.iter().find(|d| d.name.starts_with("Languages::German")).or(app.lib.decks.first()).map(|d| d.id)
}

/// `FUNKI_DEV_SWEEP=1`: resizes the window through a grid of sizes. At each size it takes a few
/// screenshots of consecutive frames and reports whether they are identical, which finds layouts
/// that never settle (content that jumps back and forth from one frame to the next). Prints one
/// line per size to stderr, then quits.
fn drag(ctx: &egui::Context) {
    // `FUNKI_DEV_DRAG=1`: changes the window size a few points every frame for a while, the way
    // dragging an edge does, and reports how long the frames took.
    // `FUNKI_DEV_DRAG=2`: the same, but every frame of the drag is also photographed and compared
    // with the picture of the same size once the window has settled there. A difference means the
    // frame was drawn from out-of-date layout data (something that lags a frame behind the size).
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<(usize, usize, u64)>> = Mutex::new(Vec::new());
    static SETTLED: Mutex<Vec<(usize, usize, u64)>> = Mutex::new(Vec::new());
    thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    let mode = std::env::var("FUNKI_DEV_DRAG").ok();
    let Some(mode) = mode else { return };
    let n = N.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    ctx.request_repaint();
    if n < 30 {
        return;
    }
    let step = n - 30;
    let hash = |image: &egui::ColorImage| {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for px in image.pixels() {
            px.to_array().hash(&mut hasher);
        }
        hasher.finish()
    };
    let height: f32 = std::env::var("FUNKI_DEV_DRAG_H").ok().and_then(|v| v.parse().ok()).unwrap_or(700.0);
    let snap = |into: &'static Mutex<Vec<(usize, usize, u64)>>| {
        let repaint = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            let [w, h] = image.resolution();
            let value = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                for px in image.pixels() {
                    px.to_array().hash(&mut hasher);
                }
                hasher.finish()
            };
            if let Ok(mut g) = into.lock() {
                g.push((w, h, value));
            }
            repaint.request_repaint();
        })));
    };
    let _ = hash;
    const STEPS: u32 = 240;
    if step < STEPS {
        // Width sweeps 420..1100 and back, 6 points a frame.
        let phase = (step % 120) as f32 / 120.0;
        let tri = if phase < 0.5 { phase * 2.0 } else { 2.0 - phase * 2.0 };
        let w = (420.0 + 680.0 * tri).round();
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, height)));
        if mode == "2" {
            snap(&SEEN);
        }
        return;
    }
    if mode != "2" {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }
    // Settle phase: every width met in the drag, one at a time.
    let mut widths: Vec<usize> = SEEN.lock().map(|g| g.iter().map(|x| x.0).collect()).unwrap_or_default();
    widths.sort_unstable();
    widths.dedup();
    let after = step - STEPS;
    let slot = (after / 30) as usize;
    let within = after % 30;
    let Some(&w) = widths.get(slot) else {
        let seen = SEEN.lock().map(|g| g.clone()).unwrap_or_default();
        let settled = SETTLED.lock().map(|g| g.clone()).unwrap_or_default();
        let (mut compared, mut differ) = (0, 0);
        let mut examples = Vec::new();
        for (w, h, value) in &seen {
            if let Some((_, _, good)) = settled.iter().find(|x| x.0 == *w && x.1 == *h) {
                compared += 1;
                if good != value {
                    differ += 1;
                    if examples.len() < 12 && !examples.contains(w) {
                        examples.push(*w);
                    }
                }
            }
        }
        eprintln!("DRAG frames photographed: {}, with a settled picture of the same size: {compared}, different from it: {differ}; widths (px) of some: {examples:?}", seen.len());
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    };
    if within == 0 {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w as f32, height)));
    }
    if within == 25 {
        snap(&SETTLED);
    }
}

fn sweep(ctx: &egui::Context) -> bool {
    use std::sync::Mutex;
    static IMAGE: Mutex<Option<std::sync::Arc<egui::ColorImage>>> = Mutex::new(None);
    #[derive(Default)]
    struct State {
        sizes: Vec<[f32; 2]>,
        at: usize,
        frames: u32,
        waiting: bool,
        hashes: Vec<u64>,
        started: bool,
    }
    thread_local! { static STATE: std::cell::RefCell<State> = std::cell::RefCell::new(State::default()); }
    if std::env::var_os("FUNKI_DEV_SWEEP").is_none() {
        return false;
    }
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        if !st.started {
            st.started = true;
            let (w0, w1, wstep) = (340u32, 1300u32, 37u32);
            let heights: Vec<u32> = std::env::var("FUNKI_DEV_SWEEP_H").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_else(|| vec![520, 700]);
            for h in heights {
                let mut w = w0;
                while w <= w1 {
                    st.sizes.push([w as f32, h as f32]);
                    w += wstep;
                }
            }
        }
        let Some(&[w, h]) = st.sizes.get(st.at) else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return true;
        };
        let zoom = ctx.zoom_factor();
        let now = ctx.input(|i| i.viewport().inner_rect).map(|r| (r.width() * zoom, r.height() * zoom));
        ctx.request_repaint();
        st.frames += 1;
        let right_size = now.is_some_and(|(nw, nh)| (nw - w).abs() < 1.5 && (nh - h).abs() < 1.5);
        if st.frames == 1 || (!right_size && st.frames % 20 == 0) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w / zoom, h / zoom)));
        }
        if !right_size {
            if st.frames > 400 {
                eprintln!("SWEEP {w}x{h}: window never reached this size (now {now:?})");
                st.at += 1;
                st.frames = 0;
            }
            return true;
        }
        // Settled at the right size: let a few frames pass, then look at four frames in a row.
        if st.frames < 8 + 20 {
            return true;
        }
        if st.waiting {
            if let Some(image) = IMAGE.lock().ok().and_then(|mut g| g.take()) {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                for px in image.pixels() {
                    px.to_array().hash(&mut hasher);
                }
                st.hashes.push(hasher.finish());
                st.waiting = false;
            }
        } else if st.hashes.len() < 4 {
            st.waiting = true;
            let repaint = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                if let Ok(mut g) = IMAGE.lock() {
                    *g = Some(image);
                }
                repaint.request_repaint();
            })));
        } else {
            let mut unique = st.hashes.clone();
            unique.sort_unstable();
            unique.dedup();
            eprintln!("SWEEP {w}x{h}: {}", if unique.len() == 1 { "stable".to_owned() } else { format!("UNSTABLE ({} different pictures in 4 frames)", unique.len()) });
            st.at += 1;
            st.frames = 0;
            st.hashes.clear();
        }
        true
    })
}

pub fn frame(app: &mut App, ctx: &egui::Context) {
    drag(ctx);
    if sweep(ctx) {
        // Keep the sweep's own screen choice working.
    }
    let screen = std::env::var("FUNKI_DEV_SCREEN").ok();
    let shot = std::env::var("FUNKI_DEV_SHOT").ok();
    if screen.is_none() && shot.is_none() {
        return;
    }
    if let Ok(kind) = std::env::var("FUNKI_DEV_TREE_ACT") {
        use super::tree_care::{Act, Kind};
        let at: f64 = std::env::var("FUNKI_DEV_TREE_T").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
        let fed = app.lib.progress.garden.fed;
        let kind = match kind.as_str() {
            "feed" => Kind::Feed,
            "harvest" => Kind::Harvest,
            _ => Kind::Water,
        };
        let now = ctx.input(|i| i.time);
        app.tree.act = Some(Act { kind, start: now - at, fed_from: fed.saturating_sub(250), fed_to: fed, vigor_from: 0.55, vigor_to: 1.0 });
        ctx.request_repaint();
    }
    HOOK.with(|h| {
        let mut h = h.borrow_mut();
        h.frames += 1;
        if !h.started {
            h.started = true;
            if let Ok(lang) = std::env::var("FUNKI_DEV_LANG") {
                app.lib.settings.language = match lang.as_str() {
                    "de" => Language::German,
                    "es" => Language::Spanish,
                    "tr" => Language::Turkish,
                    _ => Language::English,
                };
            }
            if let Ok(theme) = std::env::var("FUNKI_DEV_THEME") {
                app.lib.settings.theme = if theme == "dark" { ThemeChoice::Dark } else { ThemeChoice::Light };
            }
            if let Some(zoom) = std::env::var("FUNKI_DEV_ZOOM").ok().and_then(|v| v.parse::<f32>().ok()) {
                app.lib.settings.zoom = zoom;
            }
            if std::env::var("FUNKI_DEV_SIDEBAR").is_ok_and(|v| v == "closed") {
                app.lib.settings.ui.sidebar_open = false;
            }
            if let Ok(method) = std::env::var("FUNKI_DEV_ALGO") {
                app.lib.settings.algorithm = match method.as_str() {
                    "sm2" => funki::core::model::Algorithm::Sm2,
                    "fsrs" => funki::core::model::Algorithm::Fsrs,
                    _ => funki::core::model::Algorithm::Funki,
                };
            }
            if let Ok(accent) = std::env::var("FUNKI_DEV_ACCENT") {
                app.lib.settings.accent = match accent.as_str() {
                    "sky" => Accent::Sky,
                    "mint" => Accent::Mint,
                    "peach" => Accent::Peach,
                    "rose" => Accent::Rose,
                    "periwinkle" => Accent::Periwinkle,
                    "aqua" => Accent::Aqua,
                    "sage" => Accent::Sage,
                    "lemon" => Accent::Lemon,
                    "coral" => Accent::Coral,
                    "orchid" => Accent::Orchid,
                    _ => Accent::Lavender,
                };
            }
            if let Ok(size) = std::env::var("FUNKI_DEV_CARDTEXT") {
                app.lib.settings.card_text = match size.as_str() {
                    "smaller" => funki::core::model::CardText::Smaller,
                    "larger" => funki::core::model::CardText::Larger,
                    _ => funki::core::model::CardText::Normal,
                };
            }
            let deck = first_deck(app);
            match screen.as_deref() {
                Some("deck") => {
                    if let Some(d) = deck {
                        app.screen = Screen::Deck(d);
                    }
                }
                Some(name @ ("decks-list" | "decks-grid" | "decks-name" | "decks-moved" | "decks-folded")) => {
                    app.lib.settings.ui.deck_view = match name {
                        "decks-list" => "list",
                        "decks-grid" => "grid",
                        _ => "cards",
                    }
                    .to_owned();
                    if name == "decks-folded" {
                        let parents: Vec<u64> = app
                            .lib
                            .decks
                            .iter()
                            .filter(|d| app.lib.decks.iter().any(|o| o.name.starts_with(&format!("{}::", d.name))))
                            .map(|d| d.id)
                            .collect();
                        app.lib.settings.ui.deck_collapsed = parents;
                    }
                    if name == "decks-moved" {
                        let ids: Vec<u64> = app.lib.decks.iter().rev().map(|d| d.id).collect();
                        app.lib.settings.ui.deck_order = ids;
                    }
                    app.screen = Screen::Decks;
                }
                Some("notes") => app.screen = Screen::Notes,
                Some("notes-list") => {
                    app.screen = Screen::Notes;
                    super::notes::dev_list_view(app);
                }
                Some("note") => {
                    app.screen = Screen::Notes;
                    super::notes::dev_open_first(app);
                }
                Some("create-cards") => {
                    app.screen = Screen::Notes;
                    super::create::dev_open(app);
                }
                Some("stats") => app.screen = Screen::Stats,
                Some("tree") => app.screen = Screen::Tree,
                Some("first-run") => app.dialog = Some(Dialog::FirstRun),
                Some("erase") => app.dialog = Some(Dialog::EraseAll { first_run: false }),
                Some("restore-confirm") => {
                    let summary = funki::core::backup::Summary { app: "funki".into(), format: 1, created_ms: funki::core::model::now_ms(), decks: 12, notes: 4, tests: 9, media: 30, includes_media: false };
                    app.dialog = Some(Dialog::ConfirmRestore { path: std::path::PathBuf::from("x"), summary, first_run: false });
                }
                Some("snapshots") => app.dialog = Some(Dialog::Snapshots(vec![std::path::PathBuf::from("auto-2026-12-20.funkibackup"), std::path::PathBuf::from("auto-2026-12-19.funkibackup")])),
                Some("settings") => app.screen = Screen::Settings,
                Some(name @ ("round-done" | "round-result")) => {
                    app.lib.settings.study_goal = Some(6);
                    if let Some(d) = deck {
                        app.start_study(d, StudyScope::All, false, ctx);
                        super::study::dev_round(app, name == "round-result", ctx);
                        if name == "round-result" {
                            super::exam::dev_finish(app, ctx);
                        }
                    }
                }
                Some(name @ ("study" | "study-flip" | "study-edit" | "study-dict" | "study-dict-flip" | "study-wordy" | "study-wordy-flip" | "study-reveal")) => {
                    let deck = if name.contains("dict") || name.contains("wordy") || name.contains("reveal") {
                        app.lib.decks.iter().find(|d| d.name == "Demo::Dictionary").map(|d| d.id)
                    } else {
                        deck
                    };
                    if let Some(d) = deck {
                        app.lib.settings.study_goal = Some(0);
                        let scope = if app.lib.settings.algorithm.is_scheduled() { StudyScope::Due } else { StudyScope::All };
                        app.start_study(d, scope, false, ctx);
                        if name.contains("wordy") && let Some(s) = app.study.as_mut() {
                            s.dev_skip(1);
                        }
                        if name == "study-reveal" && let Some(s) = app.study.as_mut() {
                            s.dev_skip(2);
                        }
                        if name.ends_with("flip") && let Some(s) = app.study.as_mut() {
                            s.dev_flip();
                        }
                        if name == "study-edit" {
                            super::study::dev_edit(app);
                        }
                    }
                }
                Some(name @ ("view" | "view-flip" | "edit" | "pictures" | "scripts" | "persian")) => {
                    let wanted = if name == "persian" { "فارسی" } else if name == "scripts" { "Demo::Scripts" } else if name == "pictures" || name == "view" && false { "Demo::Pictures" } else { "Demo::Pictures" };
                    let id = app.lib.decks.iter().find(|d| d.name.starts_with(wanted)).map(|d| d.id);
                    if let Some(id) = id {
                        app.screen = Screen::Deck(id);
                        let order: Vec<u64> = app.lib.deck(id).map(|d| d.cards.iter().map(|c| c.id).collect()).unwrap_or_default();
                        match name {
                            "view" | "view-flip" => {
                                let mut v = super::dialogs::Viewer::new(order, 0);
                                if name == "view-flip" {
                                    v.flipped = true;
                                }
                                app.dialog = Some(Dialog::ViewCard(Box::new(v)));
                            }
                            "edit" => {
                                if let Some((d, c)) = app.lib.deck(id).and_then(|d| d.cards.first().map(|c| (d, c))) {
                                    app.dialog = Some(Dialog::EditCard(Box::new(super::dialogs::CardEditor::edit(d.id, c))));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Some("retention") => app.screen = Screen::Retention,
                Some("retention-take") => {
                    app.screen = Screen::Retention;
                    super::exam::dev_retention(app, ctx);
                }
                Some(name @ ("exam-setup" | "exam-take" | "exam-submit" | "exam-result")) => {
                    let deck = app.lib.decks.iter().find(|d| d.name.starts_with("Languages::German")).map(|d| d.id);
                    if let Some(deck) = deck {
                        app.screen = Screen::Retention;
                        if name == "exam-setup" {
                            app.quiz.select(deck);
                            app.quiz.dev_exam_on();
                        } else {
                            super::exam::dev_exam(app, deck, &name[5..], ctx);
                        }
                    }
                }
                Some(name @ ("test-setup" | "test-take" | "test-take-feedback" | "test-result" | "reset")) => {
                    let wanted = if std::env::var_os("FUNKI_DEV_TESTDECK").is_some() { "Huge deck" } else { "Languages::German" };
                    let deck = app.lib.decks.iter().find(|d| d.name.starts_with(wanted)).map(|d| d.id);
                    if let Some(deck) = deck {
                        app.screen = Screen::Retention;
                        match name {
                            "test-take" => super::exam::dev_start(app, deck, 0.4, false, ctx),
                            "test-take-feedback" => {
                                app.quiz.feedback = true;
                                super::exam::dev_start(app, deck, 0.4, false, ctx);
                                super::exam::dev_goto(app, 3);
                            }
                            "test-result" => super::exam::dev_start(app, deck, 1.0, true, ctx),
                            "reset" => app.dialog = Some(Dialog::ResetDeck(super::dialogs::ResetDialog::new(deck))),
                            _ => app.quiz.select(deck),
                        }
                    }
                }
                Some("message") => {
                    app.dialog = Some(Dialog::Message {
                        title: "Imported".to_owned(),
                        text: "Added 3 decks with 120 cards.".to_owned(),
                        warnings: vec!["2 media files couldn't be read.".to_owned(), "1 card had no front side and was skipped.".to_owned()],
                    });
                }
                Some("messages") => {
                    for m in ["Finish one deck before dinner.", "Ask for help early; it saves hours.", "My exam is on the 14th. One calm session a day."] {
                        let _ = app.lib.settings.daily.add(m);
                    }
                    app.dialog = Some(Dialog::Messages(Box::new(super::daily::Editor::new())));
                }
                Some("new-deck") => app.dialog = Some(Dialog::NewDeck(super::dialogs::NameEditor::new(String::new(), None))),
                _ => {}
            }
        }
        ctx.request_repaint();
        if let Some(path) = &shot {
            if h.frames == 30 && !h.shot_requested {
                h.shot_requested = true;
                let slot = SHOT.get_or_init(Default::default);
                let _ = slot;
                let repaint = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                    if let Some(m) = SHOT.get() && let Ok(mut g) = m.lock() {
                        *g = Some(image);
                    }
                    repaint.request_repaint();
                })));
            }
            let image = SHOT.get().and_then(|m| m.lock().ok()?.take());
            if let Some(image) = image {
                let [w, hgt] = image.resolution();
                let mut raw = Vec::with_capacity(w * hgt * 4);
                for px in image.pixels() {
                    raw.extend_from_slice(&px.to_array());
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, hgt as u32, raw) {
                    let _ = buf.save(path);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    });
}

/// Prints the first frames and then the average and worst time of each screen's frame, every
/// 100 frames (`FUNKI_DEV_TIMING=1`).
pub fn note_frame_time(what: &str, took: std::time::Duration) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;
    static STATE: Mutex<Option<HashMap<String, (u32, Duration, Duration)>>> = Mutex::new(None);
    if std::env::var_os("FUNKI_DEV_TIMING").is_none() {
        return;
    }
    if let Ok(mut guard) = STATE.lock() {
        let s = guard.get_or_insert_with(HashMap::new).entry(what.to_owned()).or_default();
        s.0 += 1;
        s.1 += took;
        s.2 = s.2.max(took);
        if s.0 <= 3 {
            eprintln!("{what}: frame {} took {:?}", s.0, took);
        }
        if s.0 == 100 {
            eprintln!("{what}: average {:?}, worst {:?} over 100 frames", s.1 / 100, s.2);
            *s = (0, Duration::ZERO, Duration::ZERO);
        }
    }
}

/// Prints the average time spent drawing the tree, every 100 frames (`FUNKI_DEV_TIMING=1`).
pub fn note_paint_time(took: std::time::Duration) {
    use std::sync::Mutex;
    static STATE: Mutex<(u32, std::time::Duration, std::time::Duration)> = Mutex::new((0, std::time::Duration::ZERO, std::time::Duration::ZERO));
    if std::env::var_os("FUNKI_DEV_TIMING").is_none() {
        return;
    }
    if let Ok(mut s) = STATE.lock() {
        s.0 += 1;
        s.1 += took;
        s.2 = s.2.max(took);
        if s.0 == 100 {
            eprintln!("tree paint: average {:?}, worst {:?} over 100 frames", s.1 / 100, s.2);
            *s = (0, std::time::Duration::ZERO, std::time::Duration::ZERO);
        }
    }
}

/// Prints how evenly frames arrive: the mean, 95th percentile and worst gap between two frames,
/// every 150 frames (`FUNKI_DEV_TIMING=1`).
pub fn note_interval() {
    use std::sync::Mutex;
    use std::time::Instant;
    static STATE: Mutex<Option<(Instant, Vec<f64>)>> = Mutex::new(None);
    if std::env::var_os("FUNKI_DEV_TIMING").is_none() {
        return;
    }
    let Ok(mut guard) = STATE.lock() else { return };
    let (last, gaps) = guard.get_or_insert_with(|| (Instant::now(), Vec::new()));
    let now = Instant::now();
    gaps.push(now.duration_since(*last).as_secs_f64() * 1000.0);
    *last = now;
    if gaps.len() == 150 {
        // The first frames include start-up work, so only the later ones count.
        let mut v: Vec<f64> = gaps.drain(..).skip(30).collect();
        v.sort_by(f64::total_cmp);
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        eprintln!("frame gaps: mean {mean:.1} ms, sd {sd:.1}, p95 {:.1}, worst {:.1} ms", v[v.len() * 95 / 100], v[v.len() - 1]);
    }
}

/// `FUNKI_DEV_SCROLL=1`: after start-up, feeds mouse-wheel events to the page under the pointer
/// every frame, down for a while and then up again, so scrolling can be timed
/// (`FUNKI_DEV_TIMING=1` prints frame times and gaps).
pub fn scroll_input(raw: &mut egui::RawInput) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    if std::env::var_os("FUNKI_DEV_SCROLL").is_none() {
        return;
    }
    let n = N.fetch_add(1, Ordering::Relaxed);
    let from: u32 = std::env::var("FUNKI_DEV_SCROLL_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    if n < from {
        return;
    }
    let step: f32 = std::env::var("FUNKI_DEV_SCROLL_STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(24.0);
    let x: f32 = std::env::var("FUNKI_DEV_SCROLL_X").ok().and_then(|v| v.parse().ok()).unwrap_or(700.0);
    let down = (n / 90).is_multiple_of(2);
    raw.events.push(egui::Event::PointerMoved(egui::pos2(x, 400.0)));
    raw.events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, if down { -step } else { step }),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
}
