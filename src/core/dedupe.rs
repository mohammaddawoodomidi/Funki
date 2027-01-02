// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Finds cards that only repeat another card.
//!
//! * **Reversed twins.** Anki's "Basic (and reversed card)" and similar note types make two cards
//!   from one note: term to meaning and meaning to term. A Funki card flips on a click and the
//!   tests ask both ways, so the second card only shows the meaning as if it were a term and
//!   doubles the deck. A card is a twin when it comes from the same note as an earlier card, its
//!   front is something that earlier card shows on its other side, and the other way round.
//! * **Exact duplicates.** The same front and back twice in one deck.
//!
//! Cloze cards (several holes in one text) and image-occlusion cards (several masks on one
//! picture) look alike on purpose; they are never touched.

use super::html;
use std::collections::{HashMap, HashSet};

pub struct Item<'a> {
    pub deck: u64,
    pub guid: &'a str,
    pub ord: u32,
    pub front: &'a str,
    pub back: &'a str,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Redundant {
    /// Positions of cards that are reversed twins of an earlier card.
    pub twins: Vec<usize>,
    /// Positions of cards that repeat an earlier card of the same deck exactly.
    pub duplicates: Vec<usize>,
}

impl Redundant {
    pub fn count(&self) -> usize {
        self.twins.len() + self.duplicates.len()
    }
    pub fn all(&self) -> HashSet<usize> {
        self.twins.iter().chain(&self.duplicates).copied().collect()
    }
}

/// What a card shows, as words and media, with the repeat of the front left out of the back.
struct Shape {
    front: Vec<String>,
    all: HashSet<String>,
    exact: Option<(Vec<String>, Vec<String>)>,
}

fn shape(item: &Item) -> Option<Shape> {
    let special = |s: &str| s.contains("class=\"cloze\"") || s.contains("image-occlusion") || s.contains("data-funki-io");
    if special(item.front) || special(item.back) {
        return None;
    }
    let front = html::signature(item.front)?;
    let back_text = html::without_front_echo(item.front, item.back);
    let back = html::signature(back_text)?;
    if front.is_empty() {
        return None;
    }
    let all = front.iter().chain(&back).map(|w| w.to_lowercase()).collect();
    let lower = |v: &[String]| v.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>();
    Some(Shape { exact: Some((lower(&front), lower(&back))), front: lower(&front), all })
}

fn twins(a: &Shape, b: &Shape) -> bool {
    a.front != b.front && a.front.iter().all(|w| b.all.contains(w)) && b.front.iter().all(|w| a.all.contains(w))
}

pub fn find(items: &[Item]) -> Redundant {
    let shapes: Vec<Option<Shape>> = items.iter().map(shape).collect();
    let mut out = Redundant::default();
    let mut gone: HashSet<usize> = HashSet::new();

    // Twins: only inside one note (same guid), earlier template wins.
    let mut notes: HashMap<(&str, u64), Vec<usize>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        if !item.guid.is_empty() {
            notes.entry((item.guid, item.deck)).or_default().push(i);
        }
    }
    let mut groups: Vec<Vec<usize>> = notes.into_values().filter(|g| g.len() > 1).collect();
    groups.sort_by_key(|g| g[0]);
    for mut group in groups {
        group.sort_by_key(|&i| (items[i].ord, i));
        let mut kept: Vec<usize> = Vec::new();
        for &j in &group {
            let Some(sj) = &shapes[j] else {
                kept.push(j);
                continue;
            };
            let is_twin = kept
                .iter()
                .any(|&i| shapes[i].as_ref().is_some_and(|si| items[i].ord != items[j].ord && twins(si, sj)));
            if is_twin {
                out.twins.push(j);
                gone.insert(j);
            } else {
                kept.push(j);
            }
        }
    }

    // Exact duplicates in one deck.
    let mut seen: HashSet<(u64, &Vec<String>, &Vec<String>)> = HashSet::new();
    for (i, s) in shapes.iter().enumerate() {
        let Some(Shape { exact: Some((f, b)), .. }) = s else { continue };
        if gone.contains(&i) {
            continue;
        }
        if !seen.insert((items[i].deck, f, b)) {
            out.duplicates.push(i);
        }
    }
    out.twins.sort_unstable();
    out.duplicates.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'a>(guid: &'a str, ord: u32, front: &'a str, back: &'a str) -> Item<'a> {
        Item { deck: 1, guid, ord, front, back }
    }

    #[test]
    fn a_reversed_card_is_a_twin() {
        let cards = [item("a", 0, "Hund", "dog"), item("a", 1, "dog", "Hund"), item("b", 0, "Katze", "cat")];
        assert_eq!(find(&cards), Redundant { twins: vec![1], duplicates: vec![] });
    }

    #[test]
    fn a_reversed_card_with_a_shorter_back_is_still_a_twin() {
        // Forward shows the example as well; the reverse card does not.
        let cards = [
            item("a", 0, "Hund", "dog<br>Der Hund bellt."),
            item("a", 1, "dog", "Hund"),
        ];
        assert_eq!(find(&cards).twins, vec![1]);
    }

    #[test]
    fn different_cards_of_one_note_are_kept() {
        let cards = [item("a", 0, "Hund", "dog"), item("a", 1, "Der Hund bellt.", "The dog barks.")];
        assert!(find(&cards).twins.is_empty());
    }

    #[test]
    fn the_front_echo_does_not_hide_a_twin() {
        let cards = [item("a", 0, "Hund", "Hund<hr>dog"), item("a", 1, "dog", "dog<hr>Hund")];
        assert_eq!(find(&cards).twins, vec![1]);
    }

    #[test]
    fn cloze_cards_are_never_twins() {
        let f1 = "<span class=\"cloze\">[...]</span> is the capital of France";
        let f2 = "Paris is the capital of <span class=\"cloze\">[...]</span>";
        let b1 = "<span class=\"cloze\">Paris</span> is the capital of France";
        let b2 = "Paris is the capital of <span class=\"cloze\">France</span>";
        let cards = [item("a", 0, f1, b1), item("a", 1, f2, b2)];
        assert_eq!(find(&cards).count(), 0);
    }

    #[test]
    fn exact_duplicates_are_found_per_deck() {
        let mut cards = vec![item("a", 0, "Hund", "dog"), item("b", 0, "Hund", "dog"), item("c", 0, "Hund", "dog")];
        cards[2].deck = 2;
        assert_eq!(find(&cards), Redundant { twins: vec![], duplicates: vec![1] });
    }

    #[test]
    fn twins_work_for_pictures_and_other_scripts() {
        let cards = [
            item("a", 0, "<img src=\"x.png\">", "كلب"),
            item("a", 1, "كلب", "<img src=\"x.png\">"),
        ];
        assert_eq!(find(&cards).twins, vec![1]);
    }
}
