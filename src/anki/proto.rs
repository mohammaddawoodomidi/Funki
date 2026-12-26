// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The tiny subset of protobuf decoding that Anki's package format needs.

#[derive(Debug, Clone, Copy)]
pub enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Other,
}

fn varint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*pos)?;
        *pos += 1;
        out |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(out);
        }
    }
    None
}

/// Returns `None` if the message is malformed.
pub fn fields(b: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < b.len() {
        let key = varint(b, &mut pos)?;
        let value = match key & 7 {
            0 => Field::Varint(varint(b, &mut pos)?),
            2 => {
                let len = usize::try_from(varint(b, &mut pos)?).ok()?;
                let end = pos.checked_add(len)?;
                let slice = b.get(pos..end)?;
                pos = end;
                Field::Bytes(slice)
            }
            wire @ (1 | 5) => {
                pos = pos.checked_add(if wire == 1 { 8 } else { 4 })?;
                if pos > b.len() {
                    return None;
                }
                Field::Other
            }
            _ => return None,
        };
        out.push((key >> 3, value));
    }
    Some(out)
}

pub fn get_str(b: &[u8], number: u64) -> Option<String> {
    fields(b)?.into_iter().find_map(|(n, f)| match f {
        Field::Bytes(s) if n == number => Some(String::from_utf8_lossy(s).into_owned()),
        _ => None,
    })
}

pub fn get_varint(b: &[u8], number: u64) -> Option<u64> {
    fields(b)?.into_iter().find_map(|(n, f)| match f {
        Field::Varint(v) if n == number => Some(v),
        _ => None,
    })
}
