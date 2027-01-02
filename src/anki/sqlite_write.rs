// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! A bulk-loading SQLite writer: creates a brand-new database (tables plus
//! indexes) from rows held in memory. It cannot modify existing files, which is
//! all that exporting an Anki deck requires.

use super::sqlite_read::{Error, Value};
use std::cmp::Ordering;

const PAGE: usize = 4096;
/// Above this, SQLite's reserved "lock byte page" would be needed.
const MAX_BYTES: usize = 1 << 30;

pub struct TableSpec {
    pub name: &'static str,
    pub sql: &'static str,
    /// Index of the `INTEGER PRIMARY KEY` column, whose value is the rowid.
    pub rowid_column: Option<usize>,
    pub rows: Vec<Vec<Value>>,
    pub indexes: Vec<IndexSpec>,
}

pub struct IndexSpec {
    pub name: &'static str,
    pub sql: &'static str,
    pub columns: &'static [usize],
}

fn put_varint(out: &mut Vec<u8>, v: u64) {
    if v >> 56 != 0 {
        for i in 0..8 {
            out.push(((v >> (57 - 7 * i)) as u8 & 0x7f) | 0x80);
        }
        out.push(v as u8);
        return;
    }
    let mut groups = [0u8; 9];
    let mut n = 0;
    let mut rest = v;
    loop {
        groups[n] = (rest & 0x7f) as u8;
        rest >>= 7;
        n += 1;
        if rest == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(groups[i] | if i > 0 { 0x80 } else { 0 });
    }
}

pub fn encode_record(values: &[Value]) -> Vec<u8> {
    let mut types = Vec::new();
    let mut body = Vec::new();
    for v in values {
        match v {
            Value::Null => put_varint(&mut types, 0),
            Value::Int(0) => put_varint(&mut types, 8),
            Value::Int(1) => put_varint(&mut types, 9),
            Value::Int(i) => {
                let (code, len) = match *i {
                    -128..=127 => (1, 1),
                    -32768..=32767 => (2, 2),
                    -8_388_608..=8_388_607 => (3, 3),
                    -2_147_483_648..=2_147_483_647 => (4, 4),
                    -140_737_488_355_328..=140_737_488_355_327 => (5, 6),
                    _ => (6, 8),
                };
                put_varint(&mut types, code);
                body.extend_from_slice(&i.to_be_bytes()[8 - len..]);
            }
            Value::Real(r) => {
                put_varint(&mut types, 7);
                body.extend_from_slice(&r.to_be_bytes());
            }
            Value::Text(s) => {
                put_varint(&mut types, 13 + 2 * s.len() as u64);
                body.extend_from_slice(s.as_bytes());
            }
            Value::Blob(b) => {
                put_varint(&mut types, 12 + 2 * b.len() as u64);
                body.extend_from_slice(b);
            }
        }
    }
    // The header length varint counts itself.
    let mut len = types.len() + 1;
    loop {
        let mut probe = Vec::new();
        put_varint(&mut probe, len as u64);
        if probe.len() + types.len() == len {
            probe.extend(types);
            probe.extend(body);
            return probe;
        }
        len = probe.len() + types.len();
    }
}

fn compare(a: &Value, b: &Value) -> Ordering {
    fn class(v: &Value) -> u8 {
        match v {
            Value::Null => 0,
            Value::Int(_) | Value::Real(_) => 1,
            Value::Text(_) => 2,
            Value::Blob(_) => 3,
        }
    }
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Text(x), Value::Text(y)) => x.as_bytes().cmp(y.as_bytes()),
        (Value::Blob(x), Value::Blob(y)) => x.cmp(y),
        (Value::Real(x), Value::Real(y)) => x.total_cmp(y),
        (Value::Int(x), Value::Real(y)) => (*x as f64).total_cmp(y),
        (Value::Real(x), Value::Int(y)) => x.total_cmp(&(*y as f64)),
        _ => class(a).cmp(&class(b)),
    }
}

struct Pager {
    pages: Vec<Vec<u8>>,
}

impl Pager {
    fn allocate(&mut self) -> u32 {
        self.pages.push(vec![0; PAGE]);
        self.pages.len() as u32
    }

    /// Returns the bytes stored inside the cell, spilling the rest to overflow pages.
    fn spill(&mut self, payload: &[u8], index: bool) -> Vec<u8> {
        let max_local = if index {
            (PAGE - 12) * 64 / 255 - 23
        } else {
            PAGE - 35
        };
        if payload.len() <= max_local {
            return payload.to_vec();
        }
        let min_local = (PAGE - 12) * 32 / 255 - 23;
        let k = min_local + (payload.len() - min_local) % (PAGE - 4);
        let local = if k <= max_local { k } else { min_local };
        let chunks: Vec<&[u8]> = payload[local..].chunks(PAGE - 4).collect();
        let numbers: Vec<u32> = chunks.iter().map(|_| self.allocate()).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            let next = numbers.get(i + 1).copied().unwrap_or(0);
            let page = &mut self.pages[numbers[i] as usize - 1];
            page[..4].copy_from_slice(&next.to_be_bytes());
            page[4..4 + chunk.len()].copy_from_slice(chunk);
        }
        let mut cell = payload[..local].to_vec();
        cell.extend_from_slice(&numbers[0].to_be_bytes());
        cell
    }

    fn write_btree_page(&mut self, number: u32, kind: u8, cells: &[Vec<u8>], right: Option<u32>) {
        let base = if number == 1 { 100 } else { 0 };
        let page = &mut self.pages[number as usize - 1];
        let header = if right.is_some() { 12 } else { 8 };
        let mut content = PAGE;
        for (i, cell) in cells.iter().enumerate() {
            content -= cell.len();
            page[content..content + cell.len()].copy_from_slice(cell);
            let at = base + header + i * 2;
            page[at..at + 2].copy_from_slice(&(content as u16).to_be_bytes());
        }
        page[base] = kind;
        page[base + 3..base + 5].copy_from_slice(&(cells.len() as u16).to_be_bytes());
        page[base + 5..base + 7].copy_from_slice(&(content as u16).to_be_bytes());
        if let Some(r) = right {
            page[base + 8..base + 12].copy_from_slice(&r.to_be_bytes());
        }
    }

    fn table_tree(&mut self, mut rows: Vec<(i64, Vec<u8>)>) -> Result<u32, Error> {
        rows.sort_by_key(|r| r.0);
        if rows.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(Error("duplicate row id".into()));
        }
        // Leaves: (page number, largest rowid).
        let mut level: Vec<(u32, i64)> = Vec::new();
        let mut cells: Vec<Vec<u8>> = Vec::new();
        let mut used = 8;
        let mut last = 0;
        for (rowid, record) in rows {
            let mut cell = Vec::new();
            put_varint(&mut cell, record.len() as u64);
            put_varint(&mut cell, rowid as u64);
            let body = self.spill(&record, false);
            cell.extend(body);
            if used + cell.len() + 2 > PAGE && !cells.is_empty() {
                let n = self.allocate();
                self.write_btree_page(n, 0x0d, &cells, None);
                level.push((n, last));
                cells.clear();
                used = 8;
            }
            used += cell.len() + 2;
            cells.push(cell);
            last = rowid;
        }
        let n = self.allocate();
        self.write_btree_page(n, 0x0d, &cells, None);
        level.push((n, last));

        // Interior cells are at most 13 bytes, so a fixed fan-out always fits.
        const FAN_OUT: usize = 250;
        while level.len() > 1 {
            let mut parents = Vec::new();
            let mut start = 0;
            while start < level.len() {
                let mut take = (level.len() - start).min(FAN_OUT);
                // Never leave a single child behind for the next page.
                if level.len() - start - take == 1 {
                    take -= 1;
                }
                let group = &level[start..start + take];
                let cells: Vec<Vec<u8>> = group[..take - 1]
                    .iter()
                    .map(|&(child, max)| {
                        let mut c = child.to_be_bytes().to_vec();
                        put_varint(&mut c, max as u64);
                        c
                    })
                    .collect();
                let (right, max) = group[take - 1];
                let n = self.allocate();
                self.write_btree_page(n, 0x05, &cells, Some(right));
                parents.push((n, max));
                start += take;
            }
            level = parents;
        }
        Ok(level[0].0)
    }

    fn index_tree(&mut self, entries: Vec<Vec<u8>>) -> u32 {
        // An entry becomes an in-page cell body once; overflow pages are shared
        // between whichever level ends up holding it.
        let bodies: Vec<Vec<u8>> = entries
            .iter()
            .map(|record| {
                let mut cell = Vec::new();
                put_varint(&mut cell, record.len() as u64);
                let body = self.spill(record, true);
                cell.extend(body);
                cell
            })
            .collect();

        // Leaf level. Between two neighbouring leaves one entry moves up.
        let mut leaves: Vec<Vec<Vec<u8>>> = vec![Vec::new()];
        let mut separators: Vec<Vec<u8>> = Vec::new();
        let mut used = 8;
        let mut iter = bodies.into_iter().peekable();
        while let Some(body) = iter.next() {
            let size = body.len() + 2;
            let current = leaves.len() - 1;
            if used + size > PAGE && !leaves[current].is_empty() {
                if iter.peek().is_some() {
                    separators.push(body);
                    leaves.push(Vec::new());
                    used = 8;
                } else if let Some(previous_last) = leaves[current].pop() {
                    separators.push(previous_last);
                    leaves.push(vec![body]);
                }
                continue;
            }
            used += size;
            leaves[current].push(body);
        }
        let mut children: Vec<u32> = leaves
            .iter()
            .map(|cells| {
                let n = self.allocate();
                self.write_btree_page(n, 0x0a, cells, None);
                n
            })
            .collect();

        while children.len() > 1 {
            // Each group is (child range, separator cells inside the page).
            let mut groups: Vec<(Vec<u32>, Vec<Vec<u8>>)> = vec![(vec![children[0]], Vec::new())];
            let mut promoted: Vec<Vec<u8>> = Vec::new();
            let mut used = 12;
            for (child, sep) in children[1..].iter().zip(separators) {
                let size = sep.len() + 4 + 2;
                let g = groups.len() - 1;
                if used + size > PAGE && !groups[g].1.is_empty() {
                    promoted.push(sep);
                    groups.push((vec![*child], Vec::new()));
                    used = 12;
                } else {
                    used += size;
                    groups[g].0.push(*child);
                    groups[g].1.push(sep);
                }
            }
            // An interior page needs at least one cell: rebalance the last one.
            let g = groups.len() - 1;
            if g > 0 && groups[g].1.is_empty() {
                let moved_child = groups[g - 1].0.pop();
                let new_separator = groups[g - 1].1.pop();
                if let (Some(c), Some(s), Some(old)) = (moved_child, new_separator, promoted.pop()) {
                    groups[g].0.insert(0, c);
                    groups[g].1.push(old);
                    promoted.push(s);
                }
            }
            children = groups
                .into_iter()
                .map(|(kids, seps)| {
                    let cells: Vec<Vec<u8>> = seps
                        .iter()
                        .zip(&kids)
                        .map(|(sep, child)| {
                            let mut c = child.to_be_bytes().to_vec();
                            c.extend_from_slice(sep);
                            c
                        })
                        .collect();
                    let n = self.allocate();
                    self.write_btree_page(n, 0x02, &cells, kids.last().copied());
                    n
                })
                .collect();
            separators = promoted;
        }
        children[0]
    }
}

pub fn build(tables: Vec<TableSpec>) -> Result<Vec<u8>, Error> {
    let mut pager = Pager { pages: Vec::new() };
    pager.allocate(); // page 1: the schema table
    let mut schema: Vec<[Value; 5]> = Vec::new();
    let entry = |kind: &str, name: &str, table: &str, root: u32, sql: &str| {
        [
            Value::Text(kind.into()),
            Value::Text(name.into()),
            Value::Text(table.into()),
            Value::Int(i64::from(root)),
            Value::Text(sql.into()),
        ]
    };
    for table in tables {
        let mut indexes = Vec::new();
        for index in &table.indexes {
            let mut keys: Vec<Vec<Value>> = table
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let rowid = table.rowid_column.map_or(i as i64 + 1, |c| row[c].as_i64());
                    let mut key: Vec<Value> =
                        index.columns.iter().map(|&c| row[c].clone()).collect();
                    key.push(Value::Int(rowid));
                    key
                })
                .collect();
            keys.sort_by(|a, b| {
                a.iter()
                    .zip(b)
                    .map(|(x, y)| compare(x, y))
                    .find(|o| o.is_ne())
                    .unwrap_or(Ordering::Equal)
            });
            let root = pager.index_tree(keys.iter().map(|k| encode_record(k)).collect());
            indexes.push((index.name, index.sql, root));
        }
        let rows = table
            .rows
            .into_iter()
            .enumerate()
            .map(|(i, mut row)| {
                let rowid = match table.rowid_column {
                    Some(c) => {
                        let id = row[c].as_i64();
                        row[c] = Value::Null;
                        id
                    }
                    None => i as i64 + 1,
                };
                (rowid, encode_record(&row))
            })
            .collect();
        let root = pager.table_tree(rows)?;
        schema.push(entry("table", table.name, table.name, root, table.sql));
        for (name, sql, root) in indexes {
            schema.push(entry("index", name, table.name, root, sql));
        }
        if pager.pages.len() * PAGE >= MAX_BYTES {
            return Err(Error("export is too large (over 1 GB of text)".into()));
        }
    }

    let cells: Vec<Vec<u8>> = schema
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let record = encode_record(row);
            let mut cell = Vec::new();
            put_varint(&mut cell, record.len() as u64);
            put_varint(&mut cell, i as u64 + 1);
            cell.extend(record);
            cell
        })
        .collect();
    if cells.iter().map(|c| c.len() + 2).sum::<usize>() > PAGE - 108 {
        return Err(Error("schema does not fit on one page".into()));
    }
    pager.write_btree_page(1, 0x0d, &cells, None);

    let count = pager.pages.len() as u32;
    let header = &mut pager.pages[0];
    header[..16].copy_from_slice(b"SQLite format 3\0");
    header[16..18].copy_from_slice(&(PAGE as u16).to_be_bytes());
    header[18..24].copy_from_slice(&[1, 1, 0, 64, 32, 32]);
    for (offset, value) in [
        (24, 1u32),  // change counter
        (28, count), // size in pages
        (40, 1),     // schema cookie
        (44, 4),     // schema format
        (56, 1),     // UTF-8
        (92, 1),     // version-valid-for
        (96, 3_045_000),
    ] {
        header[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }
    Ok(pager.pages.concat())
}
