// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! The embedded media format v1, written by the Tauri runtime.

use std::collections::HashMap;

pub const HEADER_LEN: usize = 32;
const MAGIC: &[u8; 8] = b"TAURIMED";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub offset: u64,
    pub len: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Header {
    pub count: u32,
    pub index_offset: u64,
    pub index_len: u64,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn take<'a, const N: usize>(buf: &mut &'a [u8]) -> Option<&'a [u8; N]> {
    let (head, tail) = (*buf).split_first_chunk::<N>()?;
    *buf = tail;
    Some(head)
}

fn read_u32(buf: &mut &[u8]) -> Option<u32> {
    take(buf).map(|b| u32::from_le_bytes(*b))
}

fn read_u64(buf: &mut &[u8]) -> Option<u64> {
    take(buf).map(|b| u64::from_le_bytes(*b))
}

fn in_bounds(offset: u64, len: u64, file_len: u64) -> bool {
    offset >= HEADER_LEN as u64 && offset.checked_add(len).is_some_and(|end| end <= file_len)
}

pub fn parse_header(bytes: &[u8; HEADER_LEN], file_len: u64) -> Result<Header, String> {
    if &bytes[..8] != MAGIC {
        return Err("bad magic, not a Tauri embedded media file".into());
    }
    let version = u32_at(bytes, 8);
    if version != VERSION {
        return Err(format!("unsupported embedded media version {version}"));
    }
    let header = Header {
        count: u32_at(bytes, 12),
        index_offset: u64_at(bytes, 16),
        index_len: u64_at(bytes, 24),
    };
    if !in_bounds(header.index_offset, header.index_len, file_len) {
        return Err(format!(
            "index_offset {} / index_len {} out of bounds of a {file_len} bytes file",
            header.index_offset, header.index_len
        ));
    }
    Ok(header)
}

pub fn parse_entries(
    mut index: &[u8],
    count: u32,
    file_len: u64,
) -> Result<HashMap<String, Entry>, String> {
    let mut entries = HashMap::new();
    for i in 0..count {
        let truncated = || format!("entry {i}: index is truncated");
        let offset = read_u64(&mut index).ok_or_else(truncated)?;
        let len = read_u64(&mut index).ok_or_else(truncated)?;
        let key_len = read_u32(&mut index).ok_or_else(truncated)? as usize;

        let (key, rest) = index
            .split_at_checked(key_len)
            .ok_or_else(|| format!("entry {i}: key is truncated"))?;
        index = rest;

        let key = std::str::from_utf8(key).map_err(|_| format!("entry {i}: key is not UTF-8"))?;
        if !key.starts_with('/') {
            return Err(format!("entry {i}: key {key:?} does not start with '/'"));
        }
        if !in_bounds(offset, len, file_len) {
            return Err(format!("entry {key}: data out of bounds"));
        }
        if entries
            .insert(key.to_owned(), Entry { offset, len })
            .is_some()
        {
            return Err(format!("entry {key}: duplicate key"));
        }
    }
    if !index.is_empty() {
        return Err(format!("{} trailing bytes after the index", index.len()));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_ENTRY_HEADER: &[u8] = &[
        b'T', b'A', b'U', b'R', b'I', b'M', b'E', b'D', // magic
        1, 0, 0, 0, // version
        1, 0, 0, 0, // count
        35, 0, 0, 0, 0, 0, 0, 0, // index_offset
        26, 0, 0, 0, 0, 0, 0, 0, // index_len
        b'a', b'b', b'c', // content of /a.mp3
        32, 0, 0, 0, 0, 0, 0, 0, // data_offset
        3, 0, 0, 0, 0, 0, 0, 0, // data_len
        6, 0, 0, 0, // key_len
        b'/', b'a', b'.', b'm', b'p', b'3', // key
    ];

    const FILE_LEN: u64 = EXAMPLE_ENTRY_HEADER.len() as u64;

    fn header_bytes() -> [u8; HEADER_LEN] {
        EXAMPLE_ENTRY_HEADER[..HEADER_LEN].try_into().unwrap()
    }

    fn index() -> Vec<u8> {
        EXAMPLE_ENTRY_HEADER[35..].to_vec()
    }

    #[test]
    fn parses_header() {
        let header = parse_header(&header_bytes(), FILE_LEN).unwrap();
        assert_eq!(
            header,
            Header {
                count: 1,
                index_offset: 35,
                index_len: 26
            }
        );
    }

    #[test]
    fn parses_entries() {
        let entries = parse_entries(&index(), 1, FILE_LEN).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries["/a.mp3"], Entry { offset: 32, len: 3 });
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = header_bytes();
        bytes[0] = b'X';
        assert!(parse_header(&bytes, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_other_versions() {
        let mut bytes = header_bytes();
        bytes[8] = 2;
        assert!(parse_header(&bytes, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_index_past_the_end() {
        assert!(parse_header(&header_bytes(), FILE_LEN - 1).is_err());
    }

    #[test]
    fn rejects_index_overlapping_the_header() {
        let mut bytes = header_bytes();
        bytes[16] = 8; // index_offset
        assert!(parse_header(&bytes, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_index_length_overflow() {
        let mut bytes = header_bytes();
        bytes[24..32].copy_from_slice(&u64::MAX.to_le_bytes()); // index_len
        assert!(parse_header(&bytes, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_data_past_the_end() {
        assert!(parse_entries(&index(), 1, 34).is_err());
    }

    #[test]
    fn rejects_truncated_index() {
        assert!(parse_entries(&index(), 2, FILE_LEN).is_err());
        assert!(parse_entries(&index()[..10], 1, FILE_LEN).is_err());
        assert!(parse_entries(&index()[..23], 1, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut index = index();
        index.push(0);
        assert!(parse_entries(&index, 1, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_relative_key() {
        let mut index = index();
        index[20] = b'a';
        assert!(parse_entries(&index, 1, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_non_utf8_key() {
        let mut index = index();
        index[21] = 0xFF;
        assert!(parse_entries(&index, 1, FILE_LEN).is_err());
    }

    #[test]
    fn rejects_duplicate_keys() {
        let twice = [index(), index()].concat();
        assert!(parse_entries(&twice, 2, FILE_LEN).is_err());
    }
}
