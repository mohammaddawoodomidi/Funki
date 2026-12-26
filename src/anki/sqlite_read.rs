// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! A small read-only SQLite file reader: enough to read every table in an Anki
//! collection (rowid and WITHOUT ROWID tables, overflow pages).
//! File format: https://www.sqlite.org/fileformat2.html
//!
//! The input is untrusted, so every access is bounds-checked and page cycles are
//! rejected. Malformed data yields an error, never a panic.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn as_i64(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            Value::Real(r) => *r as i64,
            Value::Text(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn as_text(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Int(i) => i.to_string(),
            Value::Real(r) => r.to_string(),
            Value::Text(s) => s.clone(),
            Value::Blob(b) => String::from_utf8_lossy(b).into_owned(),
        }
    }
    pub fn as_blob(&self) -> &[u8] {
        match self {
            Value::Blob(b) => b,
            Value::Text(s) => s.as_bytes(),
            _ => &[],
        }
    }
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "database error: {}", self.0)
    }
}
impl std::error::Error for Error {}

fn bad<T>(msg: &str) -> Result<T, Error> {
    Err(Error(msg.to_owned()))
}

struct TableDef {
    root: u32,
    columns: Vec<String>,
    without_rowid: bool,
    /// Column indices in the order they are stored on disk.
    stored_order: Vec<usize>,
    rowid_alias: Option<usize>,
}

pub struct Table {
    columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// The stored column order of Anki's classic tables.
fn canonical_columns(table: &str) -> Option<&'static [&'static str]> {
    Some(match table {
        "notes" => &["id", "guid", "mid", "mod", "usn", "tags", "flds", "sfld", "csum", "flags", "data"],
        "cards" => &[
            "id", "nid", "did", "ord", "mod", "usn", "type", "queue", "due", "ivl", "factor", "reps",
            "lapses", "left", "odue", "odid", "flags", "data",
        ],
        "col" => &["id", "crt", "mod", "scm", "ver", "dty", "usn", "ls", "conf", "models", "decks", "dconf", "tags"],
        _ => return None,
    })
}

impl Table {
    /// Like [`Table::col`], for columns a package may legitimately lack.
    pub fn col_opt(&self, name: &str) -> Option<usize> {
        self.col(name).ok()
    }

    pub fn col(&self, name: &str) -> Result<usize, Error> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
            .ok_or_else(|| Error(format!("missing column {name}")))
    }
}

pub struct Database {
    data: Vec<u8>,
    page_size: usize,
    usable: usize,
    tables: HashMap<String, TableDef>,
}

fn be16(b: &[u8], at: usize) -> Result<usize, Error> {
    match b.get(at..at + 2) {
        Some(s) => Ok(usize::from(u16::from_be_bytes([s[0], s[1]]))),
        None => bad("unexpected end of page"),
    }
}

fn be32(b: &[u8], at: usize) -> Result<u32, Error> {
    match b.get(at..at + 4) {
        Some(s) => Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]])),
        None => bad("unexpected end of page"),
    }
}

fn varint(b: &[u8], pos: &mut usize) -> Result<u64, Error> {
    let mut v = 0u64;
    for i in 0..9 {
        let Some(&byte) = b.get(*pos) else {
            return bad("truncated integer");
        };
        *pos += 1;
        if i == 8 {
            return Ok((v << 8) | u64::from(byte));
        }
        v = (v << 7) | u64::from(byte & 0x7f);
        if byte < 0x80 {
            break;
        }
    }
    Ok(v)
}

fn decode_record(payload: &[u8]) -> Result<Vec<Value>, Error> {
    let mut pos = 0;
    let header_len = varint(payload, &mut pos)? as usize;
    if header_len > payload.len() {
        return bad("bad record header");
    }
    let mut body = header_len;
    let mut out = Vec::new();
    while pos < header_len {
        let t = varint(payload, &mut pos)?;
        let len = match t {
            0 | 8 | 9 => 0,
            1..=4 => t as usize,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return bad("reserved value type"),
            _ => ((t - 12) / 2) as usize,
        };
        let end = body
            .checked_add(len)
            .ok_or_else(|| Error("bad length".into()))?;
        let Some(raw) = payload.get(body..end) else {
            return bad("record overruns payload");
        };
        body = end;
        out.push(match t {
            0 => Value::Null,
            1..=6 => {
                let mut v: i64 = if raw[0] & 0x80 != 0 { -1 } else { 0 };
                for &byte in raw {
                    v = (v << 8) | i64::from(byte);
                }
                Value::Int(v)
            }
            7 => {
                let mut a = [0u8; 8];
                a.copy_from_slice(raw);
                Value::Real(f64::from_be_bytes(a))
            }
            8 => Value::Int(0),
            9 => Value::Int(1),
            _ if t % 2 == 0 => Value::Blob(raw.to_vec()),
            _ => Value::Text(String::from_utf8_lossy(raw).into_owned()),
        });
    }
    Ok(out)
}

impl Database {
    pub fn open(data: Vec<u8>) -> Result<Self, Error> {
        if data.len() < 100 || &data[..16] != b"SQLite format 3\0" {
            return bad("not an SQLite database");
        }
        let page_size = match be16(&data, 16)? {
            1 => 65536,
            n if n >= 512 && n.is_power_of_two() => n,
            _ => return bad("invalid page size"),
        };
        let reserved = usize::from(data[20]);
        if page_size - reserved < 480 {
            return bad("invalid reserved size");
        }
        if be32(&data, 56)? > 1 {
            return bad("only UTF-8 databases are supported");
        }
        let mut db = Database {
            data,
            page_size,
            usable: page_size - reserved,
            tables: HashMap::new(),
        };
        let mut schema = Vec::new();
        db.walk(1, &mut HashSet::new(), 0, &mut |_, rec| schema.push(rec))?;
        for rec in schema {
            if rec.len() < 5 || rec[0].as_text() != "table" {
                continue;
            }
            let name = rec[1].as_text().to_ascii_lowercase();
            let root = u32::try_from(rec[3].as_i64()).unwrap_or(0);
            if let Some(def) = parse_create_table(&rec[4].as_text(), root) {
                db.tables.insert(name, def);
            }
        }
        Ok(db)
    }

    pub fn has_table(&self, name: &str) -> bool {
        self.tables.contains_key(name)
    }

    pub fn table(&self, name: &str) -> Result<Table, Error> {
        let name = name.to_ascii_lowercase();
        let name = name.as_str();
        let def = self
            .tables
            .get(name)
            .ok_or_else(|| Error(format!("missing table {name}")))?;
        let width = def.columns.len();
        let mut rows = Vec::new();
        self.walk(def.root, &mut HashSet::new(), 0, &mut |rowid, rec| {
            let mut row = vec![Value::Null; width];
            if def.without_rowid {
                for (value, &column) in rec.into_iter().zip(&def.stored_order) {
                    row[column] = value;
                }
            } else {
                for (i, value) in rec.into_iter().take(width).enumerate() {
                    row[i] = value;
                }
                if let (Some(i), Some(id)) = (def.rowid_alias, rowid) {
                    row[i] = Value::Int(id);
                }
            }
            rows.push(row);
        })?;
        let mut columns = def.columns.clone();
        // Some tools write the schema in a way we can't read the names from.
        // Anki's own tables have a fixed column order, so fall back to that.
        if let Some(canonical) = canonical_columns(name) {
            let missing = canonical.iter().any(|c| !columns.iter().any(|x| x.eq_ignore_ascii_case(c)));
            let widest = rows.iter().map(|r: &Vec<Value>| r.len()).max().unwrap_or(0);
            if missing && columns.len() >= canonical.len() {
                columns = canonical.iter().map(|c| (*c).to_owned()).chain(columns.into_iter().skip(canonical.len())).collect();
            } else if missing && columns.is_empty() && widest >= canonical.len() {
                columns = canonical.iter().map(|c| (*c).to_owned()).collect();
            }
        }
        Ok(Table { columns, rows })
    }

    fn page(&self, number: u32) -> Result<&[u8], Error> {
        let start = (number as usize)
            .checked_sub(1)
            .and_then(|n| n.checked_mul(self.page_size));
        start
            .and_then(|s| self.data.get(s..s + self.page_size))
            .ok_or_else(|| Error(format!("page {number} is out of range")))
    }

    /// Reassemble a cell payload, following the overflow chain if needed.
    fn payload(
        &self,
        page: &[u8],
        pos: usize,
        total: usize,
        index: bool,
        seen: &mut HashSet<u32>,
    ) -> Result<Vec<u8>, Error> {
        if total > self.data.len() {
            return bad("payload larger than the file");
        }
        let u = self.usable;
        let max_local = if index {
            (u - 12) * 64 / 255 - 23
        } else {
            u - 35
        };
        let local = if total <= max_local {
            total
        } else {
            let min_local = (u - 12) * 32 / 255 - 23;
            let k = min_local + (total - min_local) % (u - 4);
            if k <= max_local { k } else { min_local }
        };
        let Some(head) = page.get(pos..pos + local) else {
            return bad("cell overruns page");
        };
        let mut out = head.to_vec();
        if local < total {
            let mut next = be32(page, pos + local)?;
            while out.len() < total {
                if next == 0 || !seen.insert(next) {
                    return bad("broken overflow chain");
                }
                let p = self.page(next)?;
                let take = (total - out.len()).min(u - 4);
                out.extend_from_slice(&p[4..4 + take]);
                next = be32(p, 0)?;
            }
        }
        Ok(out)
    }

    fn walk(
        &self,
        number: u32,
        seen: &mut HashSet<u32>,
        depth: usize,
        emit: &mut dyn FnMut(Option<i64>, Vec<Value>),
    ) -> Result<(), Error> {
        if depth > 40 || !seen.insert(number) {
            return bad("page loop detected");
        }
        let page = self.page(number)?;
        let base = if number == 1 { 100 } else { 0 };
        let kind = page[base];
        let interior = match kind {
            0x02 | 0x05 => true,
            0x0a | 0x0d => false,
            _ => return bad("unknown page type"),
        };
        let cells = be16(page, base + 3)?;
        let pointers = base + if interior { 12 } else { 8 };
        for i in 0..cells {
            let mut pos = be16(page, pointers + i * 2)?;
            match kind {
                0x05 => self.walk(be32(page, pos)?, seen, depth + 1, emit)?,
                0x0d => {
                    let len = varint(page, &mut pos)? as usize;
                    let rowid = varint(page, &mut pos)? as i64;
                    let p = self.payload(page, pos, len, false, seen)?;
                    emit(Some(rowid), decode_record(&p)?);
                }
                _ => {
                    if kind == 0x02 {
                        self.walk(be32(page, pos)?, seen, depth + 1, emit)?;
                        pos += 4;
                    }
                    let len = varint(page, &mut pos)? as usize;
                    let p = self.payload(page, pos, len, true, seen)?;
                    emit(None, decode_record(&p)?);
                }
            }
        }
        if interior {
            self.walk(be32(page, base + 8)?, seen, depth + 1, emit)?;
        }
        Ok(())
    }
}

/// Split SQL on top-level commas, dropping comments.
fn split_definitions(body: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut depth = 0;
    let mut quote: Option<char> = None;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if quote.is_none() && c == '-' && chars.peek() == Some(&'-') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if quote.is_none() && c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = ' ';
            for c in chars.by_ref() {
                if previous == '*' && c == '/' {
                    break;
                }
                previous = c;
            }
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '\'' | '"' | '`' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(String::new());
                    continue;
                }
                _ => {}
            },
        }
        if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts
}

fn unquote(s: &str) -> String {
    s.trim_matches(|c| matches!(c, '"' | '`' | '\'' | '[' | ']'))
        .to_owned()
}

fn parse_create_table(sql: &str, root: u32) -> Option<TableDef> {
    let open = sql.find('(')?;
    let close = sql.rfind(')')?;
    let tail = sql.get(close + 1..)?.to_ascii_lowercase();
    let without_rowid = tail.contains("without") && tail.contains("rowid");
    let mut columns = Vec::new();
    let mut primary: Vec<String> = Vec::new();
    let mut types: Vec<String> = Vec::new();
    let mut rowid_alias = None;
    for def in split_definitions(sql.get(open + 1..close)?) {
        let def = def.trim();
        let lower = def.to_ascii_lowercase();
        let first = lower.split([' ', '\t', '\n', '(']).next().unwrap_or("");
        if first == "primary" {
            if let (Some(a), Some(b)) = (def.find('('), def.rfind(')')) {
                primary = def[a + 1..b]
                    .split(',')
                    .filter_map(|p| p.split_whitespace().next().map(unquote))
                    .collect();
            }
        } else if !matches!(first, "unique" | "check" | "foreign" | "constraint" | "") {
            let mut words = def.split_whitespace();
            let name = unquote(words.next()?);
            let kind = words.next().unwrap_or("").to_ascii_lowercase();
            if lower.contains("primary key") {
                primary = vec![name.clone()];
                if kind == "integer" {
                    rowid_alias = Some(columns.len());
                }
            }
            types.push(kind);
            columns.push(name);
        }
    }
    // `PRIMARY KEY (id)` as a table constraint on an INTEGER column is a rowid alias too.
    if rowid_alias.is_none() && primary.len() == 1 {
        if let Some(i) = columns.iter().position(|c| c.eq_ignore_ascii_case(&primary[0])) {
            if types.get(i).is_some_and(|t| t == "integer") {
                rowid_alias = Some(i);
            }
        }
    }
    let mut stored_order: Vec<usize> = primary
        .iter()
        .filter_map(|p| columns.iter().position(|c| c.eq_ignore_ascii_case(p)))
        .collect();
    for i in 0..columns.len() {
        if !stored_order.contains(&i) {
            stored_order.push(i);
        }
    }
    Some(TableDef {
        root,
        columns,
        without_rowid,
        stored_order,
        rowid_alias: if without_rowid { None } else { rowid_alias },
    })
}
