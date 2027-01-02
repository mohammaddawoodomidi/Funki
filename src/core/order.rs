// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! How the deck list is ordered: the order the learner arranged by dragging; decks never moved
//! keep their library order, after the arranged ones.
//!
//! Sub-decks always stay directly under their parent; a drag only reorders decks that share a
//! parent.

use std::collections::HashMap;

/// What the ordering needs to know about a deck.
pub struct Item<'a> {
    pub id: u64,
    /// Full name, `::` separating sub-decks.
    pub name: &'a str,
}

/// The nearest deck above this one in the name hierarchy, if there is one.
pub fn parents(items: &[Item]) -> HashMap<u64, Option<u64>> {
    let by_name: HashMap<String, u64> = items.iter().map(|i| (i.name.to_lowercase(), i.id)).collect();
    items
        .iter()
        .map(|item| {
            let lower = item.name.to_lowercase();
            let mut path = lower.as_str();
            let mut parent = None;
            while let Some(cut) = path.rfind("::") {
                path = &path[..cut];
                if let Some(id) = by_name.get(path) {
                    parent = Some(*id);
                    break;
                }
            }
            (item.id, parent)
        })
        .collect()
}

/// Every deck id in the order it should appear, parents before their children.
pub fn arrange(items: &[Item], custom: &[u64]) -> Vec<u64> {
    let parent = parents(items);
    let position: HashMap<u64, usize> = custom.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let library_index: HashMap<u64, usize> = items.iter().enumerate().map(|(i, it)| (it.id, i)).collect();
    let mut children: HashMap<Option<u64>, Vec<u64>> = HashMap::new();
    for item in items {
        children.entry(parent[&item.id]).or_default().push(item.id);
    }
    for list in children.values_mut() {
        list.sort_by_key(|id| (position.get(id).copied().unwrap_or(usize::MAX), library_index[id]));
    }
    let mut out = Vec::with_capacity(items.len());
    let mut stack: Vec<u64> = children.remove(&None).unwrap_or_default().into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        out.push(id);
        if let Some(kids) = children.remove(&Some(id)) {
            stack.extend(kids.into_iter().rev());
        }
    }
    out
}

/// The decks that share a parent with `id`, in display order (including `id`).
pub fn siblings(items: &[Item], arranged: &[u64], id: u64) -> Vec<u64> {
    let parent = parents(items);
    let Some(mine) = parent.get(&id) else { return Vec::new() };
    arranged.iter().copied().filter(|other| parent.get(other) == Some(mine)).collect()
}

/// Moves `id` to `index` among its siblings and returns the full custom order to save.
pub fn move_to(items: &[Item], arranged: &[u64], id: u64, index: usize) -> Vec<u64> {
    let mut group = siblings(items, arranged, id);
    let Some(from) = group.iter().position(|x| *x == id) else { return arranged.to_vec() };
    group.remove(from);
    group.insert(index.min(group.len()), id);
    // Refill the slots the group occupied; every other deck keeps its place.
    let members: std::collections::HashSet<u64> = group.iter().copied().collect();
    let mut refill = group.into_iter();
    arranged
        .iter()
        .map(|x| if members.contains(x) { refill.next().unwrap_or(*x) } else { *x })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Item<'static>> {
        [(1, "Topic 10"), (2, "Topic 2"), (3, "Topic 2::Sub b"), (4, "Topic 2::Sub a"), (5, "alpha"), (6, "Orphan::Child")]
            .into_iter()
            .map(|(id, name)| Item { id, name })
            .collect()
    }

    #[test]
    fn without_a_saved_order_decks_keep_library_order_with_children_under_parents() {
        let items = sample();
        let order = arrange(&items, &[]);
        assert_eq!(order, [1, 2, 3, 4, 5, 6]);
        let items = vec![Item { id: 1, name: "A::x" }, Item { id: 2, name: "B" }, Item { id: 3, name: "A" }];
        assert_eq!(arrange(&items, &[]), [2, 3, 1], "the child follows its parent");
    }

    #[test]
    fn a_hand_made_order_wins_and_new_decks_go_last() {
        let items = sample();
        let order = arrange(&items, &[5, 1, 2]);
        let root: Vec<u64> = order.into_iter().filter(|id| matches!(id, 1 | 2 | 5 | 6)).collect();
        assert_eq!(root, [5, 1, 2, 6]);
    }

    #[test]
    fn moving_a_deck_changes_only_its_own_group() {
        let items = sample();
        let arranged = arrange(&items, &[]);
        let saved = move_to(&items, &arranged, 1, 99);
        let after = arrange(&items, &saved);
        let at = |order: &[u64], id: u64| order.iter().position(|x| *x == id).expect("present");
        assert!(at(&after, 1) > at(&after, 5), "moved after the others");
        assert_eq!(at(&after, 3), at(&after, 2) + 1, "sub-decks stay under their parent");
        let sub = move_to(&items, &after, 4, 0);
        let again = arrange(&items, &sub);
        assert_eq!(at(&again, 4), at(&again, 2) + 1, "moved to the top of its parent's children");
        assert!(at(&again, 3) > at(&again, 4));
    }

    #[test]
    fn unknown_ids_in_the_saved_order_are_ignored() {
        let items = sample();
        let order = arrange(&items, &[99, 5, 98]);
        assert_eq!(order.len(), items.len());
        assert_eq!(order[0], 5);
    }
}
