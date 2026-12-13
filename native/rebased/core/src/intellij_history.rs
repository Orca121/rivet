//! Read-only import of the IntelliJ Local VCS timeline.
//!
//! IntelliJ stores change sets in `changes.storageData` and an indirect record
//! table in `changes.storageRecordIndex`. Content bytes are VFS content IDs and
//! are not in this store. This reader never writes the original format.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const INDEX_MAGIC: u32 = 0x1f2f_3f4f + 5 + 4;
const RECORD_HEADER: usize = 8 + (4 * 4) + 8;
const RECORD_SIZE: usize = 8 + 4 + 4 + 4 + 4 + 8;
const DATA_HEADER: usize = 32;
const TIME_BASE: i64 = 33 * 365 * 24 * 3600 * 1000;

/// One imported change set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntelliJEntry {
    /// Milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
    /// Change set name, for example `External change`.
    pub label: String,
    /// Paths touched by the change set.
    pub paths: Vec<String>,
    /// File versions in the separate VFS content store.
    pub contents: Vec<StoredRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRevision {
    pub path: String,
    pub content_id: u32,
    pub timestamp_ms: u64,
}

/// An imported original local history store.
#[derive(Debug, Clone)]
pub struct IntelliJHistory {
    dir: PathBuf,
    entries: Vec<IntelliJEntry>,
}

impl IntelliJHistory {
    /// Open `dir`, which must hold `changes.storageRecordIndex` and
    /// `changes.storageData`.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let index = fs::read(dir.join("changes.storageRecordIndex")).map_err(|error| format!("read local history index: {error}"))?;
        let mut data = fs::File::open(dir.join("changes.storageData")).map_err(|error| format!("read local history data: {error}"))?;
        let data_len = data.metadata().map_err(|e| e.to_string())?.len();
        if index.len() < RECORD_HEADER {
            return Err("local history index is shorter than its header".to_string());
        }
        let magic = read_u32(&index, 0).ok_or_else(|| "local history index is truncated".to_string())?;
        if magic != INDEX_MAGIC {
            return Err(format!("unexpected local history magic: {magic:#x}"));
        }
        let first = read_i32(&index, 16).unwrap_or(0);
        let mut record = first;
        let mut entries = Vec::new();
        let mut visited = HashSet::new();
        let mut buffer = Vec::new();
        while record > 0 {
            if !visited.insert(record) || visited.len() > 100_000 {
                return Err("Invalid Local History record chain".into());
            }
            let offset = RECORD_HEADER + (record as usize - 1) * RECORD_SIZE;
            let address = read_u64(&index, offset).ok_or("Truncated Local History index")?;
            let size = read_i32(&index, offset + 8).unwrap_or(0);
            let next = read_i32(&index, offset + 20).unwrap_or(0);
            if !(1..=16 * 1024 * 1024).contains(&size) || address < DATA_HEADER as u64 || address.saturating_add(size as u64) > data_len {
                return Err(format!("Invalid Local History record {record}"));
            }
            buffer.resize(size as usize, 0);
            data.seek(SeekFrom::Start(address))
                .and_then(|_| data.read_exact(&mut buffer))
                .map_err(|e| e.to_string())?;
            entries.push(parse_change_set(&buffer).ok_or_else(|| format!("Unsupported or corrupt Local History record {record}"))?);
            record = next;
        }
        entries.sort_by_key(|entry| entry.timestamp_ms);
        Ok(Self {
            dir: dir.to_path_buf(),
            entries,
        })
    }

    /// The directory the history was read from.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Imported change sets, oldest first.
    pub fn entries(&self) -> &[IntelliJEntry] {
        &self.entries
    }
}

fn parse_change_set(bytes: &[u8]) -> Option<IntelliJEntry> {
    let mut cursor = Cursor::new(bytes);
    let version = cursor.int()?;
    if !matches!(version, 0 | 1) {
        return None;
    }
    let _id = cursor.long()?;
    let label = cursor.nullable_string()?.unwrap_or_default();
    let timestamp_ms = cursor.time()?;
    if version == 1 {
        cursor.nullable_string()?;
        cursor.nullable_string()?;
    }
    let count = cursor.int()?;
    if !(0..=100_000).contains(&count) {
        return None;
    }
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    let mut contents = Vec::new();
    for _ in 0..count {
        let change_type = cursor.int()?;
        let _change_id = cursor.long()?;
        let path = match change_type {
            1 | 2 => cursor.string()?,
            3 => {
                let path = cursor.string()?;
                let id = cursor.int()?;
                let time = cursor.time()?;
                if id > 0 {
                    contents.push(StoredRevision {
                        path: path.clone()?,
                        content_id: id as u32,
                        timestamp_ms: time.max(0) as u64,
                    });
                }
                path
            }
            4 | 6 => {
                let path = cursor.string()?;
                let _old = cursor.string()?;
                path
            }
            5 => {
                let path = cursor.string()?;
                cursor.byte()?;
                path
            }
            7 => {
                let path = cursor.string()??;
                cursor.deleted_entry(&path, 0, &mut contents)?;
                Some(path)
            }
            8 | 9 => {
                let _label = cursor.string()?;
                let _project = cursor.string()?;
                if change_type == 9 {
                    cursor.long()?;
                }
                None
            }
            _ => return None,
        };
        if let Some(path) = path {
            if !path.is_empty() && seen.insert(path.clone()) {
                paths.push(path);
            }
        }
    }
    Some(IntelliJEntry {
        timestamp_ms: timestamp_ms.max(0) as u64,
        label,
        paths,
        contents,
    })
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn byte(&mut self) -> Option<u8> {
        let value = self.bytes.get(self.at).copied()?;
        self.at += 1;
        Some(value)
    }

    fn deleted_entry(&mut self, parent: &str, depth: usize, contents: &mut Vec<StoredRevision>) -> Option<()> {
        if depth > 64 || parent.len() > 32_768 {
            return None;
        }
        let kind = self.int()?;
        let name = self.string()??;
        let unresolved = name == "<FILE_ID_AND_HASH>";
        if unresolved {
            self.at += 8;
        }
        let path = if depth == 0 {
            parent.to_owned()
        } else if unresolved || parent.is_empty() {
            String::new()
        } else {
            format!("{parent}/{name}")
        };
        match kind {
            0 => {
                let timestamp_ms = read_u64(self.bytes, self.at)?;
                self.at += 8;
                self.byte()?;
                let id = self.int()?;
                if id > 0 && !path.is_empty() {
                    contents.push(StoredRevision {
                        path,
                        content_id: id as u32,
                        timestamp_ms,
                    });
                }
            }
            1 => {
                let count = self.int()?;
                if !(0..=100_000).contains(&count) {
                    return None;
                }
                for _ in 0..count {
                    self.deleted_entry(&path, depth + 1, contents)?;
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn int(&mut self) -> Option<i32> {
        let value = self.long()?;
        i32::try_from(value).ok()
    }

    fn long(&mut self) -> Option<i64> {
        let first = u64::from(self.byte()?);
        if first < 192 {
            return Some(first as i64);
        }
        let mut value = first - 192;
        let mut shift = 6;
        loop {
            let next = u64::from(self.byte()?);
            if shift >= 64 || (shift == 62 && next > 3) {
                return None;
            }
            value |= (next & 0x7f) << shift;
            if next & 0x80 == 0 {
                return Some(value as i64);
            }
            shift += 7;
        }
    }

    fn time(&mut self) -> Option<i64> {
        let first = self.byte()?;
        if first == 255 {
            let mut raw = [0u8; 8];
            for byte in &mut raw {
                *byte = self.byte()?;
            }
            return Some(i64::from_be_bytes(raw));
        }
        let second = self.byte()?;
        let third = u32::from(self.byte()?) << 16;
        let fourth = u32::from(self.byte()?) << 8;
        let fifth = u32::from(self.byte()?);
        Some(((i64::from(u16::from_be_bytes([first, second])) << 24) | i64::from(third | fourth | fifth)) + TIME_BASE)
    }

    fn nullable_string(&mut self) -> Option<Option<String>> {
        let present = self.byte()?;
        if present == 0 {
            return Some(None);
        }
        self.string()
    }

    fn string(&mut self) -> Option<Option<String>> {
        let length = self.byte()?;
        if length == 0xff {
            let high = self.byte()?;
            let low = self.byte()?;
            let length = usize::from(u16::from_be_bytes([high, low]));
            let bytes = self.bytes.get(self.at..self.at + length)?;
            self.at += length;
            return Some(Some(String::from_utf8_lossy(bytes).to_string()));
        }
        if length == 0 {
            return Some(Some(String::new()));
        }
        let bytes = self.bytes.get(self.at..self.at + usize::from(length))?;
        self.at += usize::from(length);
        Some(Some(String::from_utf8_lossy(bytes).to_string()))
    }
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_i32(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_long(out: &mut Vec<u8>, value: u64) {
        if value >= 192 || value == 0 {
            if value >= 192 {
                out.push(192 + (value & 0x3f) as u8);
                let mut rest = value >> 6;
                while rest >= 128 {
                    out.push((rest & 0x7f) as u8 | 0x80);
                    rest >>= 7;
                }
                out.push(rest as u8);
            } else {
                out.push(value as u8);
            }
        } else {
            out.push(value as u8);
        }
    }

    fn write_int(out: &mut Vec<u8>, value: u64) {
        write_long(out, value);
    }

    fn write_string(out: &mut Vec<u8>, text: &str) {
        let bytes = text.as_bytes();
        if bytes.len() < 255 {
            out.push(bytes.len() as u8);
            out.extend_from_slice(bytes);
        } else {
            out.push(0xff);
            out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
            out.extend_from_slice(bytes);
        }
    }

    fn write_time(out: &mut Vec<u8>, timestamp: i64) {
        let relative = timestamp - TIME_BASE;
        if relative < 0 || relative >= 0xFF_0000_0000 {
            out.push(255);
            out.extend_from_slice(&timestamp.to_be_bytes());
        } else {
            out.extend_from_slice(&[
                (relative >> 32) as u8,
                (relative >> 24) as u8,
                (relative >> 16) as u8,
                (relative >> 8) as u8,
                relative as u8,
            ]);
        }
    }

    fn fixture(dir: &Path, timestamp: i64, name: &str, path: &str) {
        let mut body = Vec::new();
        write_int(&mut body, 1);
        write_long(&mut body, 2);
        body.push(1);
        write_string(&mut body, name);
        write_time(&mut body, timestamp);
        body.push(1);
        write_string(&mut body, "ExternalChange");
        body.push(1);
        write_string(&mut body, "Common");
        write_int(&mut body, 1);
        write_int(&mut body, 3);
        write_long(&mut body, 3);
        write_string(&mut body, path);
        write_int(&mut body, 27);
        write_time(&mut body, timestamp);

        let mut data = vec![0u8; DATA_HEADER];
        data.extend_from_slice(&body);
        let mut index = vec![0u8; RECORD_HEADER];
        index[0..4].copy_from_slice(&INDEX_MAGIC.to_be_bytes());
        index[4..8].copy_from_slice(&7u32.to_be_bytes());
        index[8..16].copy_from_slice(&4u64.to_be_bytes());
        index[16..20].copy_from_slice(&1i32.to_be_bytes());
        index[20..24].copy_from_slice(&1i32.to_be_bytes());
        let offset = index.len();
        index.extend_from_slice(&(DATA_HEADER as u64).to_be_bytes());
        index.extend_from_slice(&(body.len() as i32).to_be_bytes());
        index.extend_from_slice(&(body.len() as i32).to_be_bytes());
        index.extend_from_slice(&0i32.to_be_bytes());
        index.extend_from_slice(&0i32.to_be_bytes());
        index.extend_from_slice(&timestamp.to_be_bytes());
        assert_eq!(index.len(), offset + RECORD_SIZE);
        fs::write(dir.join("changes.storageRecordIndex"), index).unwrap();
        fs::write(dir.join("changes.storageData"), data).unwrap();
    }

    #[test]
    fn reads_an_original_timeline() {
        let dir = std::env::temp_dir().join(format!("rebased_ij_lh_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let timestamp = 1_784_000_000_000;
        fixture(&dir, timestamp, "External change", "C:/project/src/main.rs");
        let history = IntelliJHistory::open(&dir).unwrap();
        assert_eq!(history.entries()[0].contents[0].content_id, 27);
        assert_eq!(history.entries()[0].contents[0].timestamp_ms, timestamp as u64);
        assert_eq!(history.entries().len(), 1);
        assert_eq!(history.entries()[0].label, "External change");
        assert_eq!(history.entries()[0].paths, vec!["C:/project/src/main.rs"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "set REBASED_TEST_INTELLIJ_HISTORY to a LocalHistory directory"]
    fn reads_a_host_store_when_requested() {
        let Some(dir) = std::env::var_os("REBASED_TEST_INTELLIJ_HISTORY") else {
            return;
        };
        let history = IntelliJHistory::open(Path::new(&dir)).expect("open host store");
        assert!(!history.entries().is_empty());
    }

    #[test]
    fn rejects_a_foreign_store() {
        let dir = std::env::temp_dir().join(format!("rebased_ij_lh_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("changes.storageRecordIndex"), b"not a store").unwrap();
        fs::write(dir.join("changes.storageData"), b"not a store").unwrap();
        assert!(IntelliJHistory::open(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
