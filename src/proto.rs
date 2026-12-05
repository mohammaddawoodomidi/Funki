//! A tiny, allocation-light protobuf *reader* — just enough for Anki's newer package format
//! (media list, notetype kind, template formats). No schema, no codegen, no dependencies.
//! Malformed input never panics: parsing simply stops at the first inconsistency.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// 32/64-bit fixed values (read but not interpreted by Funki).
    Fixed(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field<'a> {
    pub number: u32,
    pub value: Value<'a>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        result |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
    }
}

pub fn parse(buf: &[u8]) -> Vec<Field<'_>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let Some(key) = read_varint(buf, &mut pos) else { break };
        let number = (key >> 3) as u32;
        let wire = (key & 7) as u8;
        let value = match wire {
            0 => match read_varint(buf, &mut pos) {
                Some(v) => Value::Varint(v),
                None => break,
            },
            1 => {
                let Some(b) = buf.get(pos..pos + 8) else { break };
                pos += 8;
                Value::Fixed(u64::from_le_bytes(b.try_into().unwrap()))
            }
            2 => {
                let Some(len) = read_varint(buf, &mut pos) else { break };
                let Some(end) = pos.checked_add(len as usize) else { break };
                let Some(b) = buf.get(pos..end) else { break };
                pos = end;
                Value::Bytes(b)
            }
            5 => {
                let Some(b) = buf.get(pos..pos + 4) else { break };
                pos += 4;
                Value::Fixed(u64::from(u32::from_le_bytes(b.try_into().unwrap())))
            }
            _ => break, // groups / unknown wire types: stop safely
        };
        out.push(Field { number, value });
    }
    out
}

pub fn first_bytes<'a>(fields: &[Field<'a>], number: u32) -> Option<&'a [u8]> {
    fields.iter().find_map(|f| match (f.number == number, f.value) {
        (true, Value::Bytes(b)) => Some(b),
        _ => None,
    })
}

pub fn first_varint(fields: &[Field<'_>], number: u32) -> Option<u64> {
    fields.iter().find_map(|f| match (f.number == number, f.value) {
        (true, Value::Varint(v)) => Some(v),
        _ => None,
    })
}

pub fn first_string(fields: &[Field<'_>], number: u32) -> Option<String> {
    first_bytes(fields, number).map(|b| String::from_utf8_lossy(b).into_owned())
}

/// One entry of Anki's `MediaEntries` message (the `media` file of "latest"-format packages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEntry {
    pub name: String,
    /// Name of the ZIP member holding the data. Normally the entry's index ("0", "1", ...).
    pub zip_name: String,
}

pub fn parse_media_entries(buf: &[u8]) -> Vec<MediaEntry> {
    let mut entries = Vec::new();
    let mut index = 0u64;
    for f in parse(buf) {
        if f.number != 1 {
            continue;
        }
        let Value::Bytes(inner) = f.value else { continue };
        let fields = parse(inner);
        let name = first_string(&fields, 1).unwrap_or_default();
        // Field 255 (`legacy_zip_filename`) overrides the positional name when present.
        let zip_index = first_varint(&fields, 255).unwrap_or(index);
        entries.push(MediaEntry { name, zip_name: zip_index.to_string() });
        index += 1;
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len_field(number: u8, payload: &[u8]) -> Vec<u8> {
        let mut v = vec![(number << 3) | 2, payload.len() as u8];
        v.extend_from_slice(payload);
        v
    }

    #[test]
    fn parses_varints_and_bytes() {
        // field1 = 150 (varint 0x96 0x01), field2 = "hi"
        let buf = [0x08, 0x96, 0x01, 0x12, 0x02, b'h', b'i'];
        let f = parse(&buf);
        assert_eq!(first_varint(&f, 1), Some(150));
        assert_eq!(first_string(&f, 2).as_deref(), Some("hi"));
    }

    #[test]
    fn truncated_input_does_not_panic() {
        for cut in 0..8 {
            let buf = [0x08, 0x96, 0x01, 0x12, 0x02, b'h', b'i'];
            let _ = parse(&buf[..cut]);
        }
        assert!(parse(&[0x12, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]).is_empty());
    }

    #[test]
    fn media_entries_use_position_unless_overridden() {
        let e0 = len_field(1, b"a.jpg");
        let mut e1_inner = len_field(1, b"b.mp3");
        e1_inner.extend_from_slice(&[0xF8, 0x0F, 0x07]); // field 255, varint 7
        let mut buf = len_field(1, &e0);
        buf.extend(len_field(1, &e1_inner));
        let m = parse_media_entries(&buf);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].name.as_str(), m[0].zip_name.as_str()), ("a.jpg", "0"));
        assert_eq!((m[1].name.as_str(), m[1].zip_name.as_str()), ("b.mp3", "7"));
    }
}
