//! How the deck list is ordered: automatic sorts, or an order the learner arranges by hand.
//!
//! Sub-decks always stay directly under their parent; a sort or a drag only reorders decks that
//! share a parent.

use std::cmp::Ordering;
use std::collections::HashMap;

/// What the ordering needs to know about a deck. `cards` and `passed` include sub-decks.
pub struct Item<'a> {
    pub id: u64,
    /// Full name, `::` separating sub-decks.
    pub name: &'a str,
    pub created: i64,
    pub cards: usize,
    pub passed: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Custom,
    Name,
    Recent,
    Progress,
    Size,
}

impl Sort {
    pub const ALL: [Sort; 5] = [Sort::Custom, Sort::Name, Sort::Recent, Sort::Progress, Sort::Size];

    pub fn key(self) -> &'static str {
        match self {
            Sort::Custom => "custom",
            Sort::Name => "name",
            Sort::Recent => "recent",
            Sort::Progress => "progress",
            Sort::Size => "size",
        }
    }

    /// Unknown or empty keys mean the learner's own order.
    pub fn from_key(key: &str) -> Sort {
        Sort::ALL.into_iter().find(|s| s.key() == key).unwrap_or(Sort::Custom)
    }
}

/// Compares names so that "Topic 2" comes before "Topic 10" and case is ignored.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(&c) = it.peek() {
                        if !c.is_ascii_digit() {
                            break;
                        }
                        digits.push(c);
                        it.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (dx, dy) = (take(&mut x), take(&mut y));
                let order = dx.len().cmp(&dy.len()).then_with(|| dx.cmp(&dy));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    return p.cmp(&q);
                }
                x.next();
                y.next();
            }
        }
    }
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
pub fn arrange(items: &[Item], sort: Sort, custom: &[u64]) -> Vec<u64> {
    let parent = parents(items);
    let position: HashMap<u64, usize> = custom.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let library_index: HashMap<u64, usize> = items.iter().enumerate().map(|(i, it)| (it.id, i)).collect();
    let by_id: HashMap<u64, &Item> = items.iter().map(|i| (i.id, i)).collect();

    let short = |i: &Item| i.name.rsplit("::").next().unwrap_or(i.name).to_owned();
    let fraction = |i: &Item| if i.cards == 0 { -1.0 } else { i.passed as f32 / i.cards as f32 };
    let compare = |a: &u64, b: &u64| -> Ordering {
        let (x, y) = (by_id[a], by_id[b]);
        let by_name = || natural_cmp(&short(x), &short(y));
        let by_library = || library_index[a].cmp(&library_index[b]);
        match sort {
            Sort::Custom => position
                .get(a)
                .unwrap_or(&usize::MAX)
                .cmp(position.get(b).unwrap_or(&usize::MAX))
                .then_with(by_library),
            Sort::Name => by_name().then_with(by_library),
            Sort::Recent => y.created.cmp(&x.created).then_with(by_library),
            Sort::Progress => fraction(y).total_cmp(&fraction(x)).then_with(by_name).then_with(by_library),
            Sort::Size => y.cards.cmp(&x.cards).then_with(by_name).then_with(by_library),
        }
    };

    let mut children: HashMap<Option<u64>, Vec<u64>> = HashMap::new();
    for item in items {
        children.entry(parent[&item.id]).or_default().push(item.id);
    }
    for list in children.values_mut() {
        list.sort_by(compare);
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

    fn item(id: u64, name: &str, created: i64, cards: usize, passed: usize) -> Item<'_> {
        Item { id, name, created, cards, passed }
    }

    fn sample() -> Vec<Item<'static>> {
        vec![
            item(1, "Topic 10", 10, 5, 5),
            item(2, "Topic 2", 30, 50, 10),
            item(3, "Topic 2::Sub b", 31, 4, 0),
            item(4, "Topic 2::Sub a", 32, 2, 2),
            item(5, "alpha", 20, 0, 0),
            item(6, "Orphan::Child", 5, 3, 1),
        ]
    }

    #[test]
    fn natural_order_reads_numbers_as_numbers() {
        assert_eq!(natural_cmp("Topic 2", "Topic 10"), Ordering::Less);
        assert_eq!(natural_cmp("b", "A"), Ordering::Greater);
        assert_eq!(natural_cmp("x007", "x7"), Ordering::Equal);
    }

    #[test]
    fn children_stay_under_their_parent_in_every_sort() {
        let items = sample();
        for sort in Sort::ALL {
            let order = arrange(&items, sort, &[]);
            assert_eq!(order.len(), items.len(), "{sort:?} keeps every deck");
            let at = |id: u64| order.iter().position(|x| *x == id).expect("present");
            assert_eq!(at(3).min(at(4)), at(2) + 1, "{sort:?}: sub-decks follow their parent");
            assert!(at(3).max(at(4)) <= at(2) + 2);
        }
    }

    #[test]
    fn each_sort_orders_siblings() {
        let items = sample();
        let root = |order: Vec<u64>| order.into_iter().filter(|id| matches!(id, 1 | 2 | 5 | 6)).collect::<Vec<_>>();
        assert_eq!(root(arrange(&items, Sort::Name, &[])), [5, 6, 2, 1]);
        assert_eq!(root(arrange(&items, Sort::Recent, &[])), [2, 5, 1, 6]);
        assert_eq!(root(arrange(&items, Sort::Size, &[])), [2, 1, 6, 5]);
        assert_eq!(root(arrange(&items, Sort::Progress, &[])), [1, 6, 2, 5], "an empty deck is last");
        let sub = |order: Vec<u64>| order.into_iter().filter(|id| matches!(id, 3 | 4)).collect::<Vec<_>>();
        assert_eq!(sub(arrange(&items, Sort::Name, &[])), [4, 3]);
    }

    #[test]
    fn a_hand_made_order_wins_and_new_decks_go_last() {
        let items = sample();
        let order = arrange(&items, Sort::Custom, &[5, 1, 2]);
        let root: Vec<u64> = order.into_iter().filter(|id| matches!(id, 1 | 2 | 5 | 6)).collect();
        assert_eq!(root, [5, 1, 2, 6]);
    }

    #[test]
    fn moving_a_deck_changes_only_its_own_group() {
        let items = sample();
        let arranged = arrange(&items, Sort::Name, &[]);
        let saved = move_to(&items, &arranged, 1, 0);
        let after = arrange(&items, Sort::Custom, &saved);
        assert_eq!(after.iter().position(|x| *x == 1), Some(0), "moved to the top");
        // The sub-decks of "Topic 2" did not change relative order or leave their parent.
        let at = |id: u64| after.iter().position(|x| *x == id).expect("present");
        assert_eq!(at(4) + 1, at(3));
        assert_eq!(at(4), at(2) + 1);
        let sub_saved = move_to(&items, &after, 3, 0);
        let again = arrange(&items, Sort::Custom, &sub_saved);
        let at = |id: u64| again.iter().position(|x| *x == id).expect("present");
        assert_eq!(at(3), at(2) + 1, "moved to the top of its parent's children");
        assert!(at(4) > at(3));
        let out_of_range = move_to(&items, &arranged, 1, 99);
        assert_eq!(arrange(&items, Sort::Custom, &out_of_range).len(), items.len());
    }

    #[test]
    fn unknown_ids_in_the_saved_order_are_ignored() {
        let items = sample();
        let order = arrange(&items, Sort::Custom, &[99, 5, 98]);
        assert_eq!(order.len(), items.len());
        assert_eq!(order[0], 5);
    }
}
