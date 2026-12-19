//! The in-memory library and every operation that changes it.

use super::dedupe;
use super::html;
use super::model::*;
use super::quiz::{self, TestResult};
use super::session::Session;
use super::stats::{self, DayActivity};
use super::store::{self, LoadError};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub cards: HashMap<u64, CardProgress>,
    /// Daily answer counts and study time, keyed by [`stats::today`].
    pub activity: stats::Activity,
    /// Gems earned per deck (the deck the passed card lives in).
    pub gems: HashMap<u64, u64>,
    /// Unfinished study sessions, keyed by the deck being studied.
    pub sessions: HashMap<u64, Session>,
    /// Time spent practising, per deck the practice was started from.
    pub time: HashMap<u64, DeckTime>,
}

/// How long a deck has taken. Study and tests both add to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckTime {
    pub seconds: u64,
    /// The total at the moment every card was first passed.
    pub completed_after: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StudyScope {
    All,
    /// Cards that have never been passed, or whose latest answer was "repeat".
    NotPassed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetOptions {
    /// Passed/repeat marks and any unfinished study session.
    pub progress: bool,
    /// The deck's gems and level.
    pub gems: bool,
    /// Finished tests of the deck.
    pub tests: bool,
    /// Changes the learner made to card text, back to the original.
    pub edits: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetCounts {
    pub cards: usize,
    pub session: bool,
    pub gems: u64,
    pub tests: usize,
    /// Seconds of practice time that go with the progress.
    pub seconds: u64,
    pub edits: usize,
}

impl ResetCounts {
    pub fn is_empty(&self) -> bool {
        self.cards == 0 && !self.session && self.gems == 0 && self.tests == 0 && self.seconds == 0 && self.edits == 0
    }
}

/// What a clean-up would change: card ids.
#[derive(Debug, Default, Clone)]
pub struct CleanPlan {
    pub twins: Vec<u64>,
    pub duplicates: Vec<u64>,
    pub repairs: Vec<u64>,
}

impl CleanPlan {
    pub fn is_empty(&self) -> bool {
        self.twins.is_empty() && self.duplicates.is_empty() && self.repairs.is_empty()
    }
}

/// Cards and texts a clean-up changed, so it can be undone.
#[derive(Default)]
pub struct CleanBackup {
    removed: Vec<(u64, Card)>,
    texts: Vec<(u64, String, String)>,
}

/// Everything a reset removed, so it can be undone.
#[derive(Default)]
pub struct ResetBackup {
    progress: HashMap<u64, CardProgress>,
    sessions: HashMap<u64, Session>,
    gems: HashMap<u64, u64>,
    tests: Vec<TestResult>,
    time: HashMap<u64, DeckTime>,
    /// Cards as they were before their edits were undone: (id, front, back, original).
    edits: Vec<(u64, String, String, Original)>,
}

/// Everything removed by a deck deletion, so it can be undone.
pub struct DeletedDecks {
    decks: Vec<Deck>,
    progress: HashMap<u64, CardProgress>,
    sessions: HashMap<u64, Session>,
    gems: HashMap<u64, u64>,
}

/// A card arriving from an import.
#[derive(Debug, Clone, Default)]
pub struct IncomingCard {
    pub deck: String,
    /// Empty for formats without identities (CSV).
    pub guid: String,
    pub ord: u32,
    pub front: String,
    pub back: String,
    pub tags: Vec<String>,
    pub modified: i64,
}

#[derive(Debug, Default, PartialEq)]
pub struct MergeSummary {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Cards edited here more recently than in the imported file.
    pub kept: usize,
    /// Top-most deck that received cards.
    pub first_deck: Option<u64>,
}

pub struct DeckStats {
    pub cards: usize,
    pub passed: usize,
}

pub struct Library {
    root: PathBuf,
    pub decks: Vec<Deck>,
    pub notes: Vec<Note>,
    /// Finished tests, oldest first.
    pub tests: Vec<TestResult>,
    pub progress: Progress,
    pub settings: Settings,
    pub warnings: Vec<String>,
    last_id: u64,
    dirty_decks: HashSet<u64>,
    removed_decks: HashSet<u64>,
    dirty_notes: HashSet<u64>,
    removed_notes: HashSet<u64>,
    dirty_tests: HashSet<u64>,
    removed_tests: HashSet<u64>,
    dirty_progress: bool,
    dirty_settings: bool,
    /// Bumped on every change; lets the UI refresh cached lists.
    pub revision: u64,
    /// Bumped when decks, cards or notes change (not for study progress).
    pub content_revision: u64,
}

/// Normalise `Parent :: Child` names.
pub fn clean_deck_name(name: &str) -> String {
    name.split("::")
        .map(|part| {
            part.chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("::")
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn is_within(name: &str, parent: &str) -> bool {
    let name = name.to_lowercase();
    let parent = parent.to_lowercase();
    name == parent || name.starts_with(&format!("{parent}::"))
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, LoadError> {
        for sub in ["decks", "notes", "tests", "media"] {
            std::fs::create_dir_all(root.join(sub))?;
        }
        let mut warnings = Vec::new();
        let mut decks: Vec<Deck> = Vec::new();
        for path in store::record_files(&root.join("decks"))? {
            if let Some(d) = store::load_json::<Deck>(&path, &mut warnings)? {
                decks.push(d);
            }
        }
        let mut notes: Vec<Note> = Vec::new();
        for path in store::record_files(&root.join("notes"))? {
            if let Some(n) = store::load_json::<Note>(&path, &mut warnings)? {
                notes.push(n);
            }
        }
        let mut tests: Vec<TestResult> = Vec::new();
        for path in store::record_files(&root.join("tests"))? {
            if let Some(t) = store::load_json::<TestResult>(&path, &mut warnings)? {
                tests.push(t);
            }
        }
        tests.sort_by_key(|t| (t.finished_ms, t.id));
        let progress = store::load_json(&root.join("progress.json"), &mut warnings)?
            .unwrap_or_default();
        let mut settings: Settings =
            store::load_json(&root.join("settings.json"), &mut warnings)?.unwrap_or_default();
        settings.zoom = if settings.zoom.is_finite() {
            settings.zoom.clamp(0.7, 2.0)
        } else {
            1.0
        };
        settings.window = settings.window.map(|w| w.sanitized());
        if !matches!(settings.test_size, 20 | 50 | 100) {
            settings.test_size = 20;
        }
        let last_id = decks
            .iter()
            .flat_map(|d| d.cards.iter().map(|c| c.id).chain([d.id]))
            .chain(notes.iter().map(|n| n.id))
            .chain(tests.iter().map(|t| t.id))
            .max()
            .unwrap_or(0);
        let mut library = Library {
            root: root.to_owned(),
            decks,
            notes,
            tests,
            progress,
            settings,
            warnings,
            last_id,
            dirty_decks: HashSet::new(),
            removed_decks: HashSet::new(),
            dirty_notes: HashSet::new(),
            removed_notes: HashSet::new(),
            dirty_tests: HashSet::new(),
            removed_tests: HashSet::new(),
            dirty_progress: false,
            dirty_settings: false,
            revision: 0,
            content_revision: 0,
        };
        library.sort_decks();
        Ok(library)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }

    /// Millisecond-timestamp ids, as Anki uses, guaranteed unique.
    pub fn new_id(&mut self) -> u64 {
        self.last_id = (now_ms().max(0) as u64).max(self.last_id + 1);
        self.last_id
    }

    pub fn new_guid(&mut self) -> String {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(self.new_id());
        let a = h.finish();
        h.write_u64(a);
        format!("{a:016x}{:04x}", h.finish() & 0xffff)
    }

    fn touch(&mut self) {
        self.revision += 1;
        self.content_revision += 1;
    }
    fn mark_deck(&mut self, id: u64) {
        self.dirty_decks.insert(id);
        self.removed_decks.remove(&id);
        self.touch();
    }
    pub fn mark_note(&mut self, id: u64) {
        self.dirty_notes.insert(id);
        self.removed_notes.remove(&id);
        self.touch();
    }
    pub fn mark_progress(&mut self) {
        self.dirty_progress = true;
        self.revision += 1;
    }
    pub fn mark_settings(&mut self) {
        self.dirty_settings = true;
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty_progress
            || self.dirty_settings
            || !self.dirty_decks.is_empty()
            || !self.dirty_notes.is_empty()
            || !self.removed_decks.is_empty()
            || !self.removed_notes.is_empty()
            || !self.dirty_tests.is_empty()
            || !self.removed_tests.is_empty()
    }

    /// Write pending changes. Whatever fails stays pending for the next try.
    pub fn flush(&mut self) -> io::Result<()> {
        let decks = self.root.join("decks");
        for id in self.dirty_decks.clone() {
            if let Some(d) = self.decks.iter().find(|d| d.id == id) {
                store::save_json(&decks.join(format!("{id}.json")), d)?;
            }
            self.dirty_decks.remove(&id);
        }
        for id in self.removed_decks.clone() {
            store::remove_with_backup(&decks.join(format!("{id}.json")))?;
            self.removed_decks.remove(&id);
        }
        let notes = self.root.join("notes");
        for id in self.dirty_notes.clone() {
            if let Some(n) = self.notes.iter().find(|n| n.id == id) {
                store::save_json(&notes.join(format!("{id}.json")), n)?;
            }
            self.dirty_notes.remove(&id);
        }
        for id in self.removed_notes.clone() {
            store::remove_with_backup(&notes.join(format!("{id}.json")))?;
            self.removed_notes.remove(&id);
        }
        let tests = self.root.join("tests");
        for id in self.dirty_tests.clone() {
            if let Some(t) = self.tests.iter().find(|t| t.id == id) {
                store::save_json(&tests.join(format!("{id}.json")), t)?;
            }
            self.dirty_tests.remove(&id);
        }
        for id in self.removed_tests.clone() {
            store::remove_with_backup(&tests.join(format!("{id}.json")))?;
            self.removed_tests.remove(&id);
        }
        if self.dirty_progress {
            store::save_json(&self.root.join("progress.json"), &self.progress)?;
            self.dirty_progress = false;
        }
        if self.dirty_settings {
            store::save_json(&self.root.join("settings.json"), &self.settings)?;
            self.dirty_settings = false;
        }
        Ok(())
    }

    // ----- decks -----

    fn sort_decks(&mut self) {
        // Sorting by path segments keeps children directly under their parent.
        self.decks
            .sort_by_cached_key(|d| d.name.to_lowercase().replace("::", "\u{1}"));
    }

    pub fn deck(&self, id: u64) -> Option<&Deck> {
        self.decks.iter().find(|d| d.id == id)
    }

    pub fn deck_by_name(&self, name: &str) -> Option<u64> {
        self.decks
            .iter()
            .find(|d| same_name(&d.name, name))
            .map(|d| d.id)
    }

    /// Get a deck by name, creating it and any missing parents.
    pub fn ensure_deck(&mut self, name: &str) -> u64 {
        let mut name = clean_deck_name(name);
        if name.is_empty() {
            name = "Default".into();
        }
        let mut path = String::new();
        let mut id = 0;
        for part in name.split("::") {
            if !path.is_empty() {
                path.push_str("::");
            }
            path.push_str(part);
            id = match self.deck_by_name(&path) {
                Some(existing) => {
                    // Reuse the existing spelling for the children.
                    if let Some(d) = self.deck(existing) {
                        path = d.name.clone();
                    }
                    existing
                }
                None => {
                    let new = self.new_id();
                    self.decks.push(Deck {
                        id: new,
                        name: path.clone(),
                        created: now_ms(),
                        ..Deck::default()
                    });
                    self.mark_deck(new);
                    new
                }
            };
        }
        self.sort_decks();
        id
    }

    pub fn create_deck(&mut self, name: &str) -> Result<u64, String> {
        let name = clean_deck_name(name);
        if name.is_empty() {
            return Err("Give the deck a name.".into());
        }
        if self.deck_by_name(&name).is_some() {
            return Err(format!("A deck called “{name}” already exists."));
        }
        Ok(self.ensure_deck(&name))
    }

    /// The deck itself followed by all of its sub-decks.
    pub fn tree_ids(&self, id: u64) -> Vec<u64> {
        let Some(root) = self.deck(id) else {
            return Vec::new();
        };
        self.decks
            .iter()
            .filter(|d| is_within(&d.name, &root.name))
            .map(|d| d.id)
            .collect()
    }

    pub fn rename_deck(&mut self, id: u64, new_name: &str) -> Result<(), String> {
        let new_name = clean_deck_name(new_name);
        if new_name.is_empty() {
            return Err("Give the deck a name.".into());
        }
        let old = self.deck(id).ok_or("That deck no longer exists.")?.name.clone();
        if !same_name(&old, &new_name) {
            if is_within(&new_name, &old) {
                return Err("A deck can't be moved inside itself.".into());
            }
            if self.deck_by_name(&new_name).is_some() {
                return Err(format!("A deck called “{new_name}” already exists."));
            }
        }
        let tree = self.tree_ids(id);
        let old_depth = old.split("::").count();
        for d in &mut self.decks {
            if tree.contains(&d.id) {
                let tail: Vec<&str> = d.name.split("::").skip(old_depth).collect();
                d.name = std::iter::once(new_name.as_str())
                    .chain(tail)
                    .collect::<Vec<_>>()
                    .join("::");
            }
        }
        for d in tree {
            self.mark_deck(d);
        }
        if let Some((parent, _)) = new_name.rsplit_once("::") {
            self.ensure_deck(parent);
        }
        self.sort_decks();
        Ok(())
    }

    pub fn delete_deck(&mut self, id: u64) -> DeletedDecks {
        let tree: HashSet<u64> = self.tree_ids(id).into_iter().collect();
        self.delete_set(&tree)
    }

    /// Removes every deck (and its cards and progress) at once; undoable like a single delete.
    pub fn delete_all_decks(&mut self) -> DeletedDecks {
        let all: HashSet<u64> = self.decks.iter().map(|d| d.id).collect();
        self.delete_set(&all)
    }

    fn delete_set(&mut self, tree: &HashSet<u64>) -> DeletedDecks {
        let (gone, kept): (Vec<Deck>, Vec<Deck>) = std::mem::take(&mut self.decks)
            .into_iter()
            .partition(|d| tree.contains(&d.id));
        self.decks = kept;
        let mut removed = DeletedDecks {
            progress: HashMap::new(),
            sessions: HashMap::new(),
            gems: HashMap::new(),
            decks: Vec::new(),
        };
        for d in &gone {
            for c in &d.cards {
                if let Some(p) = self.progress.cards.remove(&c.id) {
                    removed.progress.insert(c.id, p);
                }
            }
            if let Some(s) = self.progress.sessions.remove(&d.id) {
                removed.sessions.insert(d.id, s);
            }
            if let Some(g) = self.progress.gems.remove(&d.id) {
                removed.gems.insert(d.id, g);
            }
            self.removed_decks.insert(d.id);
            self.dirty_decks.remove(&d.id);
        }
        removed.decks = gone;
        self.prune_sessions();
        self.mark_progress();
        removed
    }

    pub fn restore_decks(&mut self, mut bundle: DeletedDecks) {
        for deck in &mut bundle.decks {
            // A deck with the same name may have been created in the meantime.
            let base = deck.name.clone();
            let mut n = 2;
            while self.deck_by_name(&deck.name).is_some() {
                deck.name = format!("{base} ({n})");
                n += 1;
            }
        }
        for deck in bundle.decks {
            let id = deck.id;
            self.decks.push(deck);
            self.mark_deck(id);
        }
        self.progress.cards.extend(bundle.progress);
        self.progress.sessions.extend(bundle.sessions);
        self.progress.gems.extend(bundle.gems);
        self.sort_decks();
        self.mark_progress();
    }

    // ----- tests -----

    /// Cards of a deck (and its sub-decks) in the form a test needs.
    pub fn test_candidates(&self, deck: u64) -> Vec<quiz::Candidate> {
        self.tree_cards(deck)
            .map(|(_, c)| quiz::Candidate { id: c.id, front: c.front.clone(), back: c.back.clone() })
            .collect()
    }

    pub fn record_test(&mut self, mut result: TestResult) -> u64 {
        result.id = self.new_id();
        let id = result.id;
        self.tests.push(result);
        self.dirty_tests.insert(id);
        while self.tests.len() > quiz::HISTORY_LIMIT {
            let old = self.tests.remove(0);
            self.dirty_tests.remove(&old.id);
            self.removed_tests.insert(old.id);
        }
        self.revision += 1;
        id
    }

    /// Forgets every finished test (the progress history). Returns them so it can be undone.
    pub fn clear_tests(&mut self) -> Vec<TestResult> {
        let gone = std::mem::take(&mut self.tests);
        for t in &gone {
            self.dirty_tests.remove(&t.id);
            self.removed_tests.insert(t.id);
        }
        self.revision += 1;
        gone
    }

    pub fn restore_tests(&mut self, tests: Vec<TestResult>) {
        for t in tests {
            if self.tests.iter().any(|x| x.id == t.id) {
                continue;
            }
            self.removed_tests.remove(&t.id);
            self.dirty_tests.insert(t.id);
            self.tests.push(t);
        }
        self.tests.sort_by_key(|t| (t.finished_ms, t.id));
        self.revision += 1;
    }

    pub fn delete_test(&mut self, id: u64) -> Option<TestResult> {
        let at = self.tests.iter().position(|t| t.id == id)?;
        let gone = self.tests.remove(at);
        self.dirty_tests.remove(&id);
        self.removed_tests.insert(id);
        self.revision += 1;
        Some(gone)
    }

    // ----- reset -----

    /// What a reset would clear, for the confirmation.
    pub fn reset_preview(&self, deck: u64, options: ResetOptions) -> ResetCounts {
        let tree: HashSet<u64> = self.tree_ids(deck).into_iter().collect();
        let mut counts = ResetCounts::default();
        for (_, c) in self.tree_cards(deck) {
            if options.progress && self.progress.cards.contains_key(&c.id) {
                counts.cards += 1;
            }
        }
        if options.progress {
            counts.session = tree.iter().any(|d| self.progress.sessions.contains_key(d));
        }
        if options.gems {
            counts.gems = tree.iter().map(|d| self.progress.gems.get(d).copied().unwrap_or(0)).sum();
        }
        if options.progress {
            counts.seconds = tree.iter().filter_map(|d| self.progress.time.get(d)).map(|t| t.seconds).sum();
        }
        if options.tests {
            counts.tests = self.tests.iter().filter(|t| tree.contains(&t.deck)).count();
        }
        if options.edits {
            counts.edits = self.tree_cards(deck).filter(|(_, c)| c.original.is_some()).count();
        }
        counts
    }

    /// Clears study progress, gems and/or test history for a deck and its
    /// sub-decks. The cards themselves are never touched. Returns what was
    /// removed so it can be put back.
    pub fn reset_deck(&mut self, deck: u64, options: ResetOptions) -> ResetBackup {
        let tree: HashSet<u64> = self.tree_ids(deck).into_iter().collect();
        let mut backup = ResetBackup::default();
        if options.progress {
            let ids: Vec<u64> = self.tree_cards(deck).map(|(_, c)| c.id).collect();
            for id in ids {
                if let Some(p) = self.progress.cards.remove(&id) {
                    backup.progress.insert(id, p);
                }
            }
            for d in &tree {
                if let Some(s) = self.progress.sessions.remove(d) {
                    backup.sessions.insert(*d, s);
                }
                if let Some(t) = self.progress.time.remove(d) {
                    backup.time.insert(*d, t);
                }
            }
        }
        if options.gems {
            for d in &tree {
                if let Some(g) = self.progress.gems.remove(d) {
                    backup.gems.insert(*d, g);
                }
            }
        }
        if options.tests {
            let (gone, kept): (Vec<TestResult>, Vec<TestResult>) =
                std::mem::take(&mut self.tests).into_iter().partition(|t| tree.contains(&t.deck));
            self.tests = kept;
            for t in &gone {
                self.dirty_tests.remove(&t.id);
                self.removed_tests.insert(t.id);
            }
            backup.tests = gone;
        }
        if options.edits {
            let mut touched = HashSet::new();
            for d in &mut self.decks {
                if !tree.contains(&d.id) {
                    continue;
                }
                for c in &mut d.cards {
                    if let Some(original) = c.original.take() {
                        backup.edits.push((c.id, std::mem::replace(&mut c.front, original.front.clone()), std::mem::replace(&mut c.back, original.back.clone()), original));
                        c.modified = now_ms().max(c.modified + 1000);
                        touched.insert(d.id);
                    }
                }
            }
            for d in touched {
                self.mark_deck(d);
            }
        }
        self.mark_progress();
        backup
    }

    pub fn restore_reset(&mut self, backup: ResetBackup) {
        self.progress.cards.extend(backup.progress);
        self.progress.sessions.extend(backup.sessions);
        self.progress.gems.extend(backup.gems);
        self.progress.time.extend(backup.time);
        let mut touched = HashSet::new();
        for (id, front, back, original) in backup.edits {
            for d in &mut self.decks {
                if let Some(c) = d.cards.iter_mut().find(|c| c.id == id) {
                    c.front = front;
                    c.back = back;
                    c.original = Some(original);
                    c.modified = now_ms().max(c.modified + 1000);
                    touched.insert(d.id);
                    break;
                }
            }
        }
        for d in touched {
            self.mark_deck(d);
        }
        for t in backup.tests {
            self.removed_tests.remove(&t.id);
            self.dirty_tests.insert(t.id);
            self.tests.push(t);
        }
        self.tests.sort_by_key(|t| (t.finished_ms, t.id));
        self.mark_progress();
    }

    pub fn set_description(&mut self, id: u64, text: &str) {
        if let Some(d) = self.decks.iter_mut().find(|d| d.id == id) {
            d.description = text.trim().to_owned();
            self.mark_deck(id);
        }
    }

    pub fn tree_cards(&self, id: u64) -> impl Iterator<Item = (&Deck, &Card)> {
        let tree: HashSet<u64> = self.tree_ids(id).into_iter().collect();
        self.decks
            .iter()
            .filter(move |d| tree.contains(&d.id))
            .flat_map(|d| d.cards.iter().map(move |c| (d, c)))
    }

    pub fn deck_stats(&self, id: u64) -> DeckStats {
        let mut stats = DeckStats {
            cards: 0,
            passed: 0,
        };
        for (_, c) in self.tree_cards(id) {
            stats.cards += 1;
            if self.progress.cards.get(&c.id).is_some_and(|p| p.passed) {
                stats.passed += 1;
            }
        }
        stats
    }

    // ----- cards -----

    pub fn find_card(&self, id: u64) -> Option<(&Deck, &Card)> {
        self.decks
            .iter()
            .find_map(|d| d.cards.iter().find(|c| c.id == id).map(|c| (d, c)))
    }

    /// Whether a card with the same term already exists in the deck.
    pub fn has_duplicate(&self, deck: u64, front: &str, ignore: Option<u64>) -> bool {
        let key = html::plain_text(front).to_lowercase();
        !key.is_empty()
            && self.deck(deck).is_some_and(|d| {
                d.cards.iter().any(|c| {
                    Some(c.id) != ignore && html::plain_text(&c.front).to_lowercase() == key
                })
            })
    }

    pub fn add_card(
        &mut self,
        deck: u64,
        front: String,
        back: String,
        tags: Vec<String>,
        source_note: Option<u64>,
    ) -> Result<u64, String> {
        if html::is_blank(&front) {
            return Err("The term can't be empty.".into());
        }
        if html::is_blank(&back) {
            return Err("The meaning can't be empty.".into());
        }
        let guid = self.new_guid();
        let id = self.new_id();
        let now = now_ms();
        let target = self
            .decks
            .iter_mut()
            .find(|d| d.id == deck)
            .ok_or("That deck no longer exists.")?;
        target.cards.push(Card {
            id,
            guid,
            ord: 0,
            front,
            back,
            tags,
            created: now,
            modified: now,
            source_note,
            original: None,
            mine: true,
        });
        self.mark_deck(deck);
        Ok(id)
    }

    pub fn update_card(
        &mut self,
        id: u64,
        front: String,
        back: String,
        tags: Vec<String>,
    ) -> Result<(), String> {
        if html::is_blank(&front) || html::is_blank(&back) {
            return Err("Both the term and the meaning are needed.".into());
        }
        for d in &mut self.decks {
            if let Some(c) = d.cards.iter_mut().find(|c| c.id == id) {
                if !c.mine && (c.front != front || c.back != back) {
                    let original = c.original.take().unwrap_or_else(|| Original { front: c.front.clone(), back: c.back.clone() });
                    // Editing back to the original wording leaves nothing to restore.
                    c.original = (original.front != front || original.back != back).then_some(original);
                }
                c.front = front;
                c.back = back;
                c.tags = tags;
                // Anki only applies an update if this moves forward.
                c.modified = now_ms().max(c.modified + 1000);
                let deck = d.id;
                self.mark_deck(deck);
                return Ok(());
            }
        }
        Err("That card no longer exists.".into())
    }

    /// What a clean-up would do, without doing it. `deck` of `None` means every deck.
    pub fn clean_plan(&self, deck: Option<u64>) -> CleanPlan {
        let ids: HashSet<u64> = match deck {
            Some(d) => self.tree_ids(d).into_iter().collect(),
            None => self.decks.iter().map(|d| d.id).collect(),
        };
        let mut owners: Vec<(u64, &Card)> = Vec::new();
        for d in self.decks.iter().filter(|d| ids.contains(&d.id)) {
            owners.extend(d.cards.iter().map(|c| (d.id, c)));
        }
        let items: Vec<dedupe::Item> = owners
            .iter()
            .map(|(deck, c)| dedupe::Item { deck: *deck, guid: &c.guid, ord: c.ord, front: &c.front, back: &c.back })
            .collect();
        let found = dedupe::find(&items);
        let repairs = owners
            .iter()
            .filter(|(_, c)| html::repair_mojibake(&c.front).is_some() || html::repair_mojibake(&c.back).is_some())
            .map(|(_, c)| c.id)
            .collect();
        CleanPlan {
            twins: found.twins.iter().map(|&i| owners[i].1.id).collect(),
            duplicates: found.duplicates.iter().map(|&i| owners[i].1.id).collect(),
            repairs,
        }
    }

    /// Does what `clean_plan` listed. The returned backup restores everything.
    pub fn apply_clean(&mut self, plan: &CleanPlan) -> CleanBackup {
        let mut backup = CleanBackup::default();
        let mut touched = HashSet::new();
        for d in &mut self.decks {
            for c in &mut d.cards {
                if plan.repairs.contains(&c.id) {
                    backup.texts.push((c.id, c.front.clone(), c.back.clone()));
                    if let Some(better) = html::repair_mojibake(&c.front) {
                        c.front = better;
                    }
                    if let Some(better) = html::repair_mojibake(&c.back) {
                        c.back = better;
                    }
                    c.modified = now_ms().max(c.modified + 1000);
                    touched.insert(d.id);
                }
            }
        }
        for id in touched {
            self.mark_deck(id);
        }
        let gone: HashSet<u64> = plan.twins.iter().chain(&plan.duplicates).copied().collect();
        backup.removed = self.delete_cards(&gone);
        backup
    }

    pub fn restore_clean(&mut self, backup: CleanBackup) {
        let mut touched = HashSet::new();
        for (id, front, back) in backup.texts {
            for d in &mut self.decks {
                if let Some(c) = d.cards.iter_mut().find(|c| c.id == id) {
                    c.front = front.clone();
                    c.back = back.clone();
                    touched.insert(d.id);
                }
            }
        }
        for id in touched {
            self.mark_deck(id);
        }
        self.restore_cards(backup.removed);
    }

    pub fn delete_cards(&mut self, ids: &HashSet<u64>) -> Vec<(u64, Card)> {
        let mut removed = Vec::new();
        let mut changed = Vec::new();
        for d in &mut self.decks {
            let before = d.cards.len();
            d.cards.retain(|c| {
                let gone = ids.contains(&c.id);
                if gone {
                    removed.push((d.id, c.clone()));
                }
                !gone
            });
            if d.cards.len() != before {
                changed.push(d.id);
            }
        }
        for id in changed {
            self.mark_deck(id);
        }
        // Progress is kept so that "undo" restores it; it is tiny.
        self.prune_sessions();
        removed
    }

    pub fn restore_cards(&mut self, cards: Vec<(u64, Card)>) {
        for (deck, card) in cards {
            if let Some(d) = self.decks.iter_mut().find(|d| d.id == deck) {
                d.cards.push(card);
                d.cards.sort_by_key(|c| c.id);
                self.mark_deck(deck);
            }
        }
    }

    pub fn move_cards(&mut self, ids: &HashSet<u64>, to: u64) {
        if self.deck(to).is_none() {
            return;
        }
        let mut moving = Vec::new();
        let mut changed = vec![to];
        for d in &mut self.decks {
            if d.id == to {
                continue;
            }
            let before = d.cards.len();
            let (go, stay): (Vec<Card>, Vec<Card>) = std::mem::take(&mut d.cards)
                .into_iter()
                .partition(|c| ids.contains(&c.id));
            d.cards = stay;
            if d.cards.len() != before {
                changed.push(d.id);
            }
            moving.extend(go);
        }
        if let Some(d) = self.decks.iter_mut().find(|d| d.id == to) {
            d.cards.extend(moving);
        }
        for id in changed {
            self.mark_deck(id);
        }
        self.prune_sessions();
    }

    /// Add imported cards. A card already in the library (same guid and
    /// template) is updated only if the incoming version is newer.
    pub fn merge_cards(&mut self, incoming: Vec<IncomingCard>) -> MergeSummary {
        let mut summary = MergeSummary::default();
        let mut deck_ids: HashMap<String, u64> = HashMap::new();
        for card in &incoming {
            if !deck_ids.contains_key(&card.deck) {
                let id = self.ensure_deck(&card.deck);
                deck_ids.insert(card.deck.clone(), id);
            }
        }
        // Built after all decks exist, so positions stay valid.
        let mut by_identity: HashMap<(String, u32), (usize, usize)> = HashMap::new();
        let mut by_content: HashSet<(u64, String, String)> = HashSet::new();
        for (d, deck) in self.decks.iter().enumerate() {
            for (c, card) in deck.cards.iter().enumerate() {
                by_identity.insert((card.guid.clone(), card.ord), (d, c));
                by_content.insert((deck.id, card.front.clone(), card.back.clone()));
                if let Some(o) = &card.original {
                    by_content.insert((deck.id, o.front.clone(), o.back.clone()));
                }
            }
        }
        let positions: HashMap<u64, usize> =
            self.decks.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
        for new in incoming {
            let deck_id = deck_ids[&new.deck];
            if summary.first_deck.is_none() {
                summary.first_deck = Some(deck_id);
            }
            if new.guid.is_empty() {
                if !by_content.insert((deck_id, new.front.clone(), new.back.clone())) {
                    summary.unchanged += 1;
                    continue;
                }
            } else if let Some(&(d, c)) = by_identity.get(&(new.guid.clone(), new.ord)) {
                let old = &mut self.decks[d].cards[c];
                if old.front == new.front && old.back == new.back && old.tags == new.tags {
                    summary.unchanged += 1;
                } else if let Some(original) = &mut old.original {
                    // The learner changed this card; keep their wording. A reset
                    // goes back to the newest imported text.
                    *original = Original { front: new.front, back: new.back };
                    summary.kept += 1;
                    let id = self.decks[d].id;
                    self.mark_deck(id);
                } else if new.modified > old.modified {
                    old.front = new.front;
                    old.back = new.back;
                    old.tags = new.tags;
                    old.modified = new.modified;
                    summary.updated += 1;
                    let id = self.decks[d].id;
                    self.mark_deck(id);
                } else {
                    summary.kept += 1;
                }
                continue;
            }
            // The same text already in this deck under another identity (for example the same deck
            // imported from two different files) is not added a second time.
            if !new.guid.is_empty() && !by_content.insert((deck_id, new.front.clone(), new.back.clone())) {
                summary.unchanged += 1;
                continue;
            }
            let guid = if new.guid.is_empty() {
                self.new_guid()
            } else {
                new.guid
            };
            let id = self.new_id();
            let now = now_ms();
            let d = positions[&deck_id];
            by_identity.insert((guid.clone(), new.ord), (d, self.decks[d].cards.len()));
            self.decks[d].cards.push(Card {
                id,
                guid,
                ord: new.ord,
                front: new.front,
                back: new.back,
                tags: new.tags,
                created: now,
                modified: if new.modified > 0 { new.modified } else { now },
                source_note: None,
                original: None,
                mine: false,
            });
            self.dirty_decks.insert(deck_id);
            summary.added += 1;
        }
        self.touch();
        summary
    }

    // ----- study -----

    /// Remove cards that left a deck from that deck's saved session.
    fn prune_sessions(&mut self) {
        let keys: Vec<u64> = self.progress.sessions.keys().copied().collect();
        for key in keys {
            let alive: HashSet<u64> = self.tree_cards(key).map(|(_, c)| c.id).collect();
            if let Some(s) = self.progress.sessions.get_mut(&key) {
                let before = (s.total(), s.remaining());
                s.retain(&alive);
                if before != (s.total(), s.remaining()) {
                    self.dirty_progress = true;
                }
            }
        }
        self.progress.sessions.retain(|_, s| !s.is_finished());
    }

    pub fn study_candidates(&self, deck: u64, scope: StudyScope) -> Vec<u64> {
        self.tree_cards(deck)
            .filter(|(_, c)| {
                scope == StudyScope::All
                    || !self.progress.cards.get(&c.id).is_some_and(|p| p.passed)
            })
            .map(|(_, c)| c.id)
            .collect()
    }

    pub fn start_session(&self, deck: u64, scope: StudyScope, shuffle: bool) -> Session {
        let mut cards = self.study_candidates(deck, scope);
        if shuffle {
            shuffle_in_place(&mut cards, now_ms() as u64);
        }
        Session::with_gap(cards, usize::from(self.settings.repeat_gap))
    }

    /// A session of at most `goal` cards (0 = no limit), skipping `exclude`.
    pub fn start_round(&self, deck: u64, scope: StudyScope, shuffle: bool, goal: usize, exclude: &HashSet<u64>) -> Session {
        let mut cards = self.study_candidates(deck, scope);
        cards.retain(|c| !exclude.contains(c));
        if shuffle {
            shuffle_in_place(&mut cards, now_ms() as u64);
        }
        if goal > 0 {
            cards.truncate(goal);
        }
        Session::with_gap(cards, usize::from(self.settings.repeat_gap))
    }

    fn deck_of_card(&self, card: u64) -> Option<u64> {
        self.find_card(card).map(|(d, _)| d.id)
    }

    /// Record an answer for the current card of `session`. A pass earns one gem
    /// for the deck the card lives in. Returns the new gem total of that deck.
    pub fn answer(&mut self, session: &mut Session, pass: bool, day: i32) -> Option<u64> {
        let card = session.current()?;
        let previous = self.progress.cards.get(&card).copied();
        // A change made in Settings applies to the next repeat, even mid-session.
        session.set_gap(usize::from(self.settings.repeat_gap));
        session.answer(pass, previous);
        let p = self.progress.cards.entry(card).or_default();
        if pass {
            p.passes = p.passes.saturating_add(1);
        } else {
            p.repeats = p.repeats.saturating_add(1);
        }
        p.passed = pass;
        p.last_seen = now_ms();
        let today = self.progress.activity.entry(day).or_default();
        let gems = if pass {
            today.passes = today.passes.saturating_add(1);
            let deck = self.deck_of_card(card)?;
            let total = self.progress.gems.entry(deck).or_default();
            *total = total.saturating_add(1);
            Some(*total)
        } else {
            today.repeats = today.repeats.saturating_add(1);
            None
        };
        self.mark_progress();
        gems
    }

    pub fn undo_answer(&mut self, session: &mut Session, day: i32) -> bool {
        let Some(entry) = session.undo() else {
            return false;
        };
        match entry.previous {
            Some(p) => self.progress.cards.insert(entry.card, p),
            None => self.progress.cards.remove(&entry.card),
        };
        let today = self.progress.activity.entry(day).or_default();
        if entry.passed {
            today.passes = today.passes.saturating_sub(1);
            if let Some(deck) = self.deck_of_card(entry.card)
                && let Some(g) = self.progress.gems.get_mut(&deck)
            {
                *g = g.saturating_sub(1);
            }
        } else {
            today.repeats = today.repeats.saturating_sub(1);
        }
        self.mark_progress();
        true
    }

    /// Add time spent studying to a day's record.
    pub fn add_study_seconds(&mut self, day: i32, seconds: u32) {
        let entry: &mut DayActivity = self.progress.activity.entry(day).or_default();
        entry.seconds = entry.seconds.saturating_add(seconds);
        self.dirty_progress = true;
    }

    /// Add practice time to a deck (study and tests both count).
    pub fn add_deck_seconds(&mut self, deck: u64, seconds: u64) {
        if seconds == 0 || self.deck(deck).is_none() {
            return;
        }
        let entry = self.progress.time.entry(deck).or_default();
        entry.seconds = entry.seconds.saturating_add(seconds);
        self.dirty_progress = true;
        self.note_completion(deck);
    }

    /// Practice time of a deck and its sub-decks, and how long it took to pass every card.
    pub fn deck_time(&self, deck: u64) -> (u64, Option<u64>) {
        let tree = self.tree_ids(deck);
        let total = tree.iter().filter_map(|d| self.progress.time.get(d)).map(|t| t.seconds).sum();
        let done = self.progress.time.get(&deck).and_then(|t| t.completed_after);
        let stats = self.deck_stats(deck);
        // A card added or reset since then means the deck is no longer complete.
        (total, done.filter(|_| stats.cards > 0 && stats.passed == stats.cards))
    }

    /// Remember how long the deck took the first time every card is passed.
    pub fn note_completion(&mut self, deck: u64) {
        let stats = self.deck_stats(deck);
        if stats.cards == 0 || stats.passed < stats.cards {
            // An undo, a new card or a reset: the deck is not complete any more.
            if let Some(entry) = self.progress.time.get_mut(&deck)
                && entry.completed_after.take().is_some()
            {
                self.dirty_progress = true;
            }
            return;
        }
        let total = self.deck_time(deck).0;
        let entry = self.progress.time.entry(deck).or_default();
        if entry.completed_after.is_none() {
            entry.completed_after = Some(total);
            self.dirty_progress = true;
        }
    }

    /// Gems earned in a deck and all of its sub-decks.
    pub fn deck_gems(&self, id: u64) -> u64 {
        self.tree_ids(id)
            .iter()
            .map(|d| self.progress.gems.get(d).copied().unwrap_or(0))
            .sum()
    }

    pub fn total_gems(&self) -> u64 {
        self.progress.gems.values().sum()
    }

    pub fn today_answers(&self, day: i32) -> DayActivity {
        self.progress.activity.get(&day).copied().unwrap_or_default()
    }

    /// Keep an unfinished session so it can be resumed later.
    pub fn keep_session(&mut self, deck: u64, session: &Session) {
        if session.is_finished() {
            self.progress.sessions.remove(&deck);
        } else {
            self.progress.sessions.insert(deck, session.clone());
        }
        self.mark_progress();
    }

    // ----- notes -----

    pub fn create_note(&mut self, folder: &str, title: &str, body: &str) -> u64 {
        let id = self.new_id();
        let now = now_ms();
        self.notes.push(Note {
            id,
            title: title.to_owned(),
            body: body.to_owned(),
            folder: folder.to_owned(),
            created: now,
            modified: now,
            ..Note::default()
        });
        self.mark_note(id);
        id
    }

    pub fn note(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn note_mut(&mut self, id: u64) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    pub fn trash_note(&mut self, id: u64, trash: bool) {
        if let Some(n) = self.note_mut(id) {
            n.trashed = trash.then(now_ms);
            self.mark_note(id);
        }
    }

    pub fn delete_note_forever(&mut self, id: u64) {
        self.notes.retain(|n| n.id != id);
        self.dirty_notes.remove(&id);
        self.removed_notes.insert(id);
        self.touch();
    }

    pub fn folders(&self) -> Vec<String> {
        let set: std::collections::BTreeSet<&str> = self
            .notes
            .iter()
            .filter(|n| n.trashed.is_none() && !n.folder.is_empty())
            .map(|n| n.folder.as_str())
            .collect();
        set.into_iter().map(str::to_owned).collect()
    }
}

pub fn shuffle_in_place<T>(items: &mut [T], seed: u64) {
    let mut x = seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1;
    for i in (1..items.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        items.swap(i, (x % (i as u64 + 1)) as usize);
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().expect("tempdir");
        let lib = Library::open(dir.path()).expect("open");
        (dir, lib)
    }

    #[test]
    fn pass_earns_gems_and_undo_takes_them_back() {
        let (_dir, mut lib) = library();
        let deck = lib.ensure_deck("A::B");
        let parent = lib.deck_by_name("A").expect("parent");
        for i in 0..3 {
            lib.add_card(deck, format!("q{i}"), format!("a{i}"), vec![], None).expect("add");
        }
        let mut s = lib.start_session(parent, StudyScope::All, false);
        assert_eq!(lib.answer(&mut s, true, 500), Some(1));
        assert_eq!(lib.answer(&mut s, false, 500), None);
        assert_eq!(lib.answer(&mut s, true, 500), Some(2));
        assert_eq!(lib.deck_gems(parent), 2, "a parent deck counts its sub-decks");
        let day = lib.today_answers(500);
        assert_eq!((day.passes, day.repeats), (2, 1));
        assert!(lib.undo_answer(&mut s, 500));
        assert_eq!(lib.deck_gems(deck), 1);
        assert!(lib.undo_answer(&mut s, 500) && lib.undo_answer(&mut s, 500));
        assert_eq!((lib.deck_gems(deck), lib.today_answers(500).answers()), (0, 0));
        assert!(!lib.undo_answer(&mut s, 500));
    }

    #[test]
    fn gems_survive_restart_and_deck_undelete() {
        let (dir, mut lib) = library();
        let deck = lib.create_deck("Words").expect("deck");
        lib.add_card(deck, "a".into(), "b".into(), vec![], None).expect("add");
        let mut s = lib.start_session(deck, StudyScope::All, false);
        lib.answer(&mut s, true, 1);
        lib.flush().expect("flush");
        let mut again = Library::open(dir.path()).expect("reopen");
        assert_eq!(again.deck_gems(deck), 1);
        let removed = again.delete_deck(deck);
        assert_eq!(again.total_gems(), 0);
        again.restore_decks(removed);
        assert_eq!(again.deck_gems(deck), 1);
    }

    #[test]
    fn merge_updates_only_newer_cards() {
        let (_dir, mut lib) = library();
        let card = |back: &str, modified| IncomingCard {
            deck: "D".into(), guid: "g".into(), front: "f".into(), back: back.into(), modified, ..Default::default()
        };
        assert_eq!(lib.merge_cards(vec![card("one", 10)]).added, 1);
        assert_eq!(lib.merge_cards(vec![card("two", 5)]).kept, 1);
        assert_eq!(lib.merge_cards(vec![card("three", 20)]).updated, 1);
        assert_eq!(lib.decks[0].cards[0].back, "three");
    }

    #[test]
    fn reset_clears_only_what_was_asked_and_can_be_undone() {
        let (dir, mut lib) = library();
        let parent = lib.ensure_deck("Lang");
        let child = lib.ensure_deck("Lang::verbs");
        let other = lib.ensure_deck("Other");
        let mut ids = Vec::new();
        for deck in [parent, child, other] {
            let id = lib.add_card(deck, "f".into(), "b".into(), vec![], None).expect("card");
            lib.progress.cards.insert(id, CardProgress { passes: 2, repeats: 1, passed: true, last_seen: 5 });
            lib.progress.gems.insert(deck, 7);
            ids.push(id);
        }
        let test = |deck, card| TestResult {
            id: 0, deck, deck_name: "x".into(), finished_ms: 1, seconds: 1, requested: 1,
            items: vec![quiz::TestItem { card, direction: quiz::Direction::FrontToBack, prompt: "p".into(), answer: "a".into(), chosen: None, correct: false }],
        };
        lib.record_test(test(parent, ids[0]));
        lib.record_test(test(other, ids[2]));
        let everything = ResetOptions { progress: true, gems: true, tests: true, edits: false };
        let counts = lib.reset_preview(parent, everything);
        assert_eq!((counts.cards, counts.gems, counts.tests), (2, 14, 1));
        let backup = lib.reset_deck(parent, ResetOptions { progress: true, gems: false, tests: false, edits: false });
        assert!(!lib.progress.cards.contains_key(&ids[0]) && !lib.progress.cards.contains_key(&ids[1]), "sub-deck included");
        assert!(lib.progress.cards.contains_key(&ids[2]), "other deck untouched");
        assert_eq!(lib.progress.gems.get(&parent), Some(&7), "gems kept when not asked");
        assert_eq!(lib.decks.iter().map(|d| d.cards.len()).sum::<usize>(), 3, "cards are never removed");
        lib.restore_reset(backup);
        assert!(lib.progress.cards.contains_key(&ids[0]));
        let backup = lib.reset_deck(parent, everything);
        assert_eq!((lib.tests.len(), lib.progress.gems.get(&child)), (1, None));
        lib.flush().expect("flush");
        assert_eq!(std::fs::read_dir(dir.path().join("tests")).expect("dir").count(), 1);
        lib.restore_reset(backup);
        lib.flush().expect("flush");
        assert_eq!(lib.tests.len(), 2);
        assert_eq!(std::fs::read_dir(dir.path().join("tests")).expect("dir").filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "json"))).count(), 2);
        assert!(lib.reset_preview(parent, everything).cards == 2);
        let reopened = Library::open(dir.path()).expect("reopen");
        assert_eq!(reopened.tests.len(), 2);
    }

    fn incoming(guid: &str, front: &str, back: &str, modified: i64) -> IncomingCard {
        IncomingCard { deck: "D".into(), guid: guid.into(), ord: 0, front: front.into(), back: back.into(), tags: vec![], modified }
    }

    #[test]
    fn user_edits_are_kept_across_reimports_and_can_be_reset() {
        let (_dir, mut lib) = library();
        lib.merge_cards(vec![incoming("g1", "cat", "Katze", 10), incoming("g2", "dog", "Hund", 10)]);
        let deck = lib.deck_by_name("D").expect("deck");
        let id = lib.decks[0].cards[0].id;
        // First edit remembers the imported wording; further edits do not replace it.
        lib.update_card(id, "cat".into(), "Katze (f.)".into(), vec![]).expect("edit");
        lib.update_card(id, "cat".into(), "Katze (die)".into(), vec![]).expect("edit");
        let original = lib.decks[0].cards[0].original.clone().expect("remembered");
        assert_eq!((original.front.as_str(), original.back.as_str()), ("cat", "Katze"));
        // A re-import must neither overwrite the edit nor add the old text again.
        let summary = lib.merge_cards(vec![incoming("g1", "cat", "Katze", 10), incoming("g2", "dog", "Hund", 10)]);
        assert_eq!((summary.added, summary.updated), (0, 0));
        assert_eq!(lib.decks[0].cards[0].back, "Katze (die)");
        // Even a newer imported version keeps the learner's wording; a reset then goes to the newest import.
        lib.merge_cards(vec![incoming("g1", "cat", "Katze, Kater", i64::MAX / 2)]);
        assert_eq!(lib.decks[0].cards[0].back, "Katze (die)");
        let only_edits = ResetOptions { progress: false, gems: false, tests: false, edits: true };
        assert_eq!(lib.reset_preview(deck, only_edits).edits, 1);
        let backup = lib.reset_deck(deck, only_edits);
        assert_eq!(lib.decks[0].cards[0].back, "Katze, Kater");
        assert!(lib.decks[0].cards[0].original.is_none());
        lib.restore_reset(backup);
        assert_eq!(lib.decks[0].cards[0].back, "Katze (die)");
        assert!(lib.decks[0].cards[0].original.is_some());
        // Typing the original text back leaves nothing to restore.
        lib.update_card(id, "cat".into(), "Katze, Kater".into(), vec![]).expect("edit");
        assert!(lib.decks[0].cards[0].original.is_none());
        // Cards made here have no earlier text.
        let mine = lib.add_card(deck, "a".into(), "b".into(), vec![], None).expect("card");
        lib.update_card(mine, "a".into(), "c".into(), vec![]).expect("edit");
        assert_eq!(lib.reset_preview(deck, only_edits).edits, 0);
    }

    #[test]
    fn deck_time_adds_up_and_records_completion() {
        let (_dir, mut lib) = library();
        let parent = lib.ensure_deck("P");
        let child = lib.ensure_deck("P::c");
        let a = lib.add_card(parent, "a".into(), "1".into(), vec![], None).expect("card");
        let b = lib.add_card(child, "b".into(), "2".into(), vec![], None).expect("card");
        lib.add_deck_seconds(parent, 3600);
        lib.add_deck_seconds(parent, 7200);
        lib.add_deck_seconds(child, 60);
        lib.add_deck_seconds(9999, 500); // unknown deck: ignored
        assert_eq!(lib.deck_time(parent), (10860, None));
        assert_eq!(lib.deck_time(child).0, 60);
        let pass = |lib: &mut Library, id| {
            lib.progress.cards.insert(id, CardProgress { passes: 1, repeats: 0, passed: true, last_seen: 1 });
        };
        pass(&mut lib, a);
        lib.note_completion(parent);
        assert_eq!(lib.deck_time(parent).1, None, "one card is still open");
        pass(&mut lib, b);
        lib.note_completion(parent);
        assert_eq!(lib.deck_time(parent).1, Some(10860));
        lib.add_deck_seconds(parent, 600);
        assert_eq!(lib.deck_time(parent), (11460, Some(10860)), "later practice does not move the milestone");
        lib.progress.cards.remove(&b);
        lib.note_completion(parent);
        assert_eq!(lib.deck_time(parent).1, None, "no longer complete");
        // A reset of progress clears the time too, and can be undone.
        let reset = ResetOptions { progress: true, gems: false, tests: false, edits: false };
        let backup = lib.reset_deck(parent, reset);
        assert_eq!(lib.deck_time(parent).0, 0);
        lib.restore_reset(backup);
        assert_eq!(lib.deck_time(parent).0, 11460);
    }

    #[test]
    fn deck_names_and_rename_keep_children() {
        let (_dir, mut lib) = library();
        let child = lib.ensure_deck("Lang::fr::verbs");
        let top = lib.deck_by_name("lang").expect("case-insensitive");
        assert!(lib.rename_deck(top, "Languages").is_ok());
        assert_eq!(lib.deck(child).expect("child").name, "Languages::fr::verbs");
        assert!(lib.rename_deck(top, "Languages::fr").is_err(), "can't move inside itself");
        assert!(lib.create_deck("languages").is_err(), "duplicate names are refused");
    }

    #[test]
    fn clean_up_repairs_text_merges_twins_and_undoes() {
        let (_dir, mut lib) = library();
        let deck = lib.ensure_deck("Old");
        lib.add_card(deck, "Stra\u{c3}\u{178}e".into(), "street \u{e2}\u{20ac}\u{201c} road".into(), vec![], None).expect("add");
        lib.add_card(deck, "Stra\u{df}e".into(), "fine \u{e9}".into(), vec![], None).expect("add");
        let plan = lib.clean_plan(Some(deck));
        assert_eq!(plan.repairs.len(), 1);
        assert!(plan.twins.is_empty() && plan.duplicates.is_empty());
        let backup = lib.apply_clean(&plan);
        let cards = &lib.deck(deck).expect("deck").cards;
        assert_eq!((cards[0].front.as_str(), cards[0].back.as_str()), ("Stra\u{df}e", "street \u{2013} road"));
        assert_eq!(cards[1].back, "fine \u{e9}", "healthy text is untouched");
        assert!(lib.clean_plan(Some(deck)).repairs.is_empty(), "a second run changes nothing");
        lib.restore_clean(backup);
        assert_eq!(lib.deck(deck).expect("deck").cards[0].front, "Stra\u{c3}\u{178}e", "undo brings the old text back");
    }

    #[test]
    fn clean_up_removes_exact_duplicates_and_undoes() {
        let (_dir, mut lib) = library();
        let deck = lib.ensure_deck("Words");
        lib.add_card(deck, "dog".into(), "Hund".into(), vec![], None).expect("add");
        lib.add_card(deck, "cat".into(), "Katze".into(), vec![], None).expect("add");
        lib.add_card(deck, "cat".into(), "Katze".into(), vec![], None).expect("add");
        let plan = lib.clean_plan(None);
        assert_eq!(plan.duplicates.len(), 1, "the repeated cat card is a duplicate");
        let backup = lib.apply_clean(&plan);
        assert_eq!(lib.deck(deck).expect("deck").cards.len(), 2);
        lib.restore_clean(backup);
        assert_eq!(lib.deck(deck).expect("deck").cards.len(), 3, "undo puts the card back");
    }

    #[test]
    fn delete_all_decks_and_clear_tests_both_undo_and_survive_a_reload() {
        let (dir, mut lib) = library();
        let a = lib.ensure_deck("A");
        let b = lib.ensure_deck("A::Sub");
        let c = lib.ensure_deck("B");
        for d in [a, b, c] {
            lib.add_card(d, "x".into(), "y".into(), vec![], None).expect("add");
        }
        let removed = lib.delete_all_decks();
        assert!(lib.decks.is_empty());
        lib.restore_decks(removed);
        assert_eq!(lib.decks.len(), 3, "sub-decks come back too");

        let cards: Vec<_> = lib.test_candidates(a);
        let paper = quiz::build_paper(&cards, 0, 1, None, &mut quiz::Rng::new(1));
        // A one-card deck cannot make a paper; record a hand-made result instead.
        assert!(paper.is_err());
        let result = quiz::TestResult { id: 0, deck: a, deck_name: "A".into(), finished_ms: 5, seconds: 3, items: vec![], requested: 0 };
        lib.record_test(result.clone());
        lib.record_test(quiz::TestResult { finished_ms: 9, ..result });
        let gone = lib.clear_tests();
        assert_eq!(gone.len(), 2);
        assert!(lib.tests.is_empty());
        lib.flush().expect("flush");
        assert!(Library::open(dir.path()).expect("reopen").tests.is_empty(), "cleared on disk");
        lib.restore_tests(gone);
        assert_eq!(lib.tests.len(), 2);
        lib.flush().expect("flush");
        assert_eq!(Library::open(dir.path()).expect("reopen").tests.len(), 2, "restored on disk");
    }

    /// Timing check on a big library:
    /// `cargo test --release --lib big_library -- --ignored --nocapture`
    #[test]
    #[ignore = "timing only"]
    fn big_library_stays_quick() {
        use std::time::Instant;
        let (_dir, mut lib) = library();
        let deck = lib.ensure_deck("Big");
        let t = Instant::now();
        for i in 0..50_000 {
            lib.add_card(deck, format!("term {i}"), format!("meaning {i}"), vec![], None).expect("add");
        }
        println!("add 50k cards: {:?}", t.elapsed());
        let last = lib.decks[0].cards.last().expect("card").id;
        let t = Instant::now();
        for _ in 0..1000 {
            assert!(lib.find_card(last).is_some());
        }
        println!("find_card (last of 50k) x1000: {:?}", t.elapsed());
        let t = Instant::now();
        assert!(lib.has_duplicate(deck, "term 49999", None));
        println!("has_duplicate once: {:?}", t.elapsed());
        let t = Instant::now();
        let _ = lib.deck_stats(deck);
        println!("deck_stats once: {:?}", t.elapsed());
        let t = Instant::now();
        let s = lib.start_round(deck, StudyScope::All, true, 20, &HashSet::new());
        println!("start_round: {:?} ({} cards)", t.elapsed(), s.initial().len());
        let t = Instant::now();
        lib.flush().expect("flush");
        println!("flush: {:?}", t.elapsed());
    }
}

