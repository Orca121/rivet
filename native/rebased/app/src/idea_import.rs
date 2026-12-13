//! Read the original VFS content log into an independent Local History store.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use rebased_core::{IntelliJEntry, IntelliJHistory, LocalHistory};

const LIMIT: usize = 16 * 1024 * 1024;
const HEADER: u64 = 64;
const RECORD_HEADER: u64 = 28;

struct Contents {
    file: File,
    codec: u32,
    page: u64,
    end: u64,
}

fn digest(bytes: &[u8]) -> [u8; 20] {
    let mut sha = sha1_smol::Sha1::new();
    sha.update(bytes.len().to_string().as_bytes());
    sha.update(&[0]);
    sha.update(bytes);
    sha.digest().bytes()
}

impl Contents {
    fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut header = [0; HEADER as usize];
        file.read_exact(&mut header).map_err(|e| e.to_string())?;
        let word = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let format = word(8);
        let page = u64::from(word(12));
        let end = u64::from_le_bytes(header[24..32].try_into().unwrap());
        if word(0) != u32::from_be_bytes(*b"AOLM") || word(4) != 2 || !(0x01000001..=0x01000003).contains(&format) {
            return Err("Unsupported IntelliJ content.dat format".into());
        }
        if !page.is_power_of_two() || page < HEADER || end < HEADER || end > file.metadata().map_err(|e| e.to_string())?.len() {
            return Err("Invalid VFS page or commit boundary".into());
        }
        Ok(Self {
            file,
            codec: format & 0xff,
            page,
            end,
        })
    }

    fn read(&mut self, id: u32) -> Result<Vec<u8>, String> {
        let offset = HEADER + u64::from(id.checked_sub(1).ok_or("Invalid VFS content ID")?) * 4;
        if offset + RECORD_HEADER > self.end {
            return Err(format!("Missing VFS content {id}"));
        }
        let mut header = [0; RECORD_HEADER as usize];
        self.file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| self.file.read_exact(&mut header))
            .map_err(|e| e.to_string())?;
        let tag = u32::from_le_bytes(header[..4].try_into().unwrap());
        let length = u64::from(tag & 0x3fff_ffff);
        let signed = i32::from_le_bytes(header[24..].try_into().unwrap());
        let size = signed.unsigned_abs() as usize;
        if tag >> 30 != 1
            || length < RECORD_HEADER
            || offset + length > self.end
            || offset % self.page + length > self.page
            || length - RECORD_HEADER > LIMIT as u64
            || size > LIMIT
        {
            return Err(format!("Invalid or oversized VFS record {id}"));
        }
        let mut payload = vec![0; (length - RECORD_HEADER) as usize];
        self.file.read_exact(&mut payload).map_err(|e| e.to_string())?;
        let bytes = match (signed < 0, self.codec) {
            (false, _) => payload,
            (true, 1) => {
                let mut decoded = Vec::with_capacity(size);
                flate2::read::ZlibDecoder::new(&payload[..])
                    .take(size as u64 + 1)
                    .read_to_end(&mut decoded)
                    .map_err(|e| e.to_string())?;
                decoded
            }
            (true, 2) => {
                let mut decoded = vec![0; size];
                let count = lz4_flex::block::decompress_into(&payload, &mut decoded).map_err(|e| e.to_string())?;
                decoded.truncate(count);
                decoded
            }
            _ => return Err("Unexpected compression in VFS record".into()),
        };
        if bytes.len() != size || digest(&bytes) != header[4..24] {
            return Err(format!("Invalid VFS content checksum or size for {id}"));
        }
        Ok(bytes)
    }
}

pub(super) fn active(dir: &Path) -> Result<Option<LocalHistory>, String> {
    let path = dir.join("intellij");
    if !path.is_dir() || dir.join("intellij.disabled").exists() {
        return Ok(None);
    }
    LocalHistory::open(&path).map(Some)
}

pub(super) fn toggle(dir: &Path, repo: &Path) -> Result<Option<LocalHistory>, String> {
    let disabled = dir.join("intellij.disabled");
    if dir.join("intellij").exists() {
        if disabled.exists() {
            fs::remove_file(&disabled).map_err(|e| e.to_string())?;
        } else {
            File::create_new(&disabled).map_err(|e| e.to_string())?;
        }
    } else {
        let source = std::env::var_os("REBASED_INTELLIJ_HISTORY").ok_or("Set REBASED_INTELLIJ_HISTORY to a copy of LocalHistory")?;
        let history = IntelliJHistory::open(Path::new(&source))?;
        let path = std::env::var_os("REBASED_INTELLIJ_VFS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| history.dir().with_file_name("caches").join("content.dat"));
        import(dir, repo, history.entries(), &path)?;
    }
    active(dir)
}

fn import(dir: &Path, repo: &Path, entries: &[IntelliJEntry], source: &Path) -> Result<(), String> {
    let mut store = Contents::open(source)?;
    let stage = dir.join(format!("import-{}", std::process::id()));
    fs::create_dir(&stage).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut target = LocalHistory::open(&stage)?;
        for entry in entries {
            for revision in &entry.contents {
                let Ok(relative) = Path::new(&revision.path).strip_prefix(repo) else {
                    continue;
                };
                let path = relative.to_str().ok_or("Invalid history path")?.replace('\\', "/");
                if path.trim() != path || path.contains(':') || path.split('/').any(|s| s.eq_ignore_ascii_case(".git")) {
                    return Err("Invalid path in Local History".into());
                }
                let bytes = store.read(revision.content_id)?;
                target.import_revision(&path, &bytes, &format!("IntelliJ · {}", entry.label), revision.timestamp_ms)?;
            }
        }
        if target.snapshots().is_empty() {
            return Err("No stored file revisions matched this repository".into());
        }
        if LocalHistory::open(&stage)?.snapshots() != target.snapshots() {
            return Err("Imported timeline failed verification".into());
        }
        fs::rename(&stage, dir.join("intellij")).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use rebased_core::intellij_history::StoredRevision;
    use std::io::Write;

    struct Fixture(std::path::PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("rebased-vfs-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Fixture(dir)
    }

    fn record(codec: u32, text: &[u8]) -> Vec<u8> {
        let payload = match codec {
            1 => {
                let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(text).unwrap();
                encoder.finish().unwrap()
            }
            2 => lz4_flex::block::compress(text),
            _ => text.to_vec(),
        };
        let mut data = vec![0u8; 72];
        data[..4].copy_from_slice(b"MLOA");
        data[4..8].copy_from_slice(&2u32.to_le_bytes());
        data[8..12].copy_from_slice(&(0x01000000 | codec).to_le_bytes());
        data[12..16].copy_from_slice(&65536u32.to_le_bytes());
        data.extend_from_slice(&(0x40000000 | (28 + payload.len() as u32)).to_le_bytes());
        data.extend_from_slice(&digest(text));
        let length = if codec == 3 { text.len() as i32 } else { -(text.len() as i32) };
        data.extend_from_slice(&length.to_le_bytes());
        data.extend_from_slice(&payload);
        let end = data.len() as u64;
        data[24..32].copy_from_slice(&end.to_le_bytes());
        data
    }

    #[test]
    #[ignore = "requires paired IntelliJ LocalHistory and content.dat stores"]
    fn m5_validate_paired_store() {
        let history = IntelliJHistory::open(Path::new(&std::env::var_os("REBASED_INTELLIJ_HISTORY").unwrap())).unwrap();
        let source = std::path::PathBuf::from(std::env::var_os("REBASED_INTELLIJ_VFS").unwrap());
        let mut contents = Contents::open(&source).unwrap();
        let dir = fixture("paired");
        let repo = dir.0.join("work");
        fs::create_dir(&repo).unwrap();
        let mut ids = std::collections::BTreeSet::new();
        let mut expected = Vec::new();
        let mut entries = history.entries().to_vec();
        for entry in &mut entries {
            entry.label = "change".into();
            entry.paths.clear();
            for revision in &mut entry.contents {
                let name = format!("revision-{}", expected.len());
                revision.path = repo.join(&name).to_string_lossy().into_owned();
                ids.insert(revision.content_id);
                expected.push((name, revision.timestamp_ms, revision.content_id));
            }
        }
        let revisions = expected.len();
        import(&dir.0, &repo, &entries, &source).unwrap();
        let original = active(&dir.0).unwrap().unwrap();
        assert_eq!(original.snapshots().len(), revisions);
        assert!(toggle(&dir.0, &repo).unwrap().is_none());
        assert!(active(&dir.0).unwrap().is_none());
        let restored = toggle(&dir.0, &repo).unwrap().unwrap();
        assert_eq!(original.snapshots(), restored.snapshots());
        for (name, timestamp, id) in expected {
            let versions = restored.file_revisions(&name);
            assert_eq!(versions.len(), 1);
            assert_eq!(versions[0].timestamp_ms, timestamp);
            let bytes = restored.read_content(versions[0].blob.as_deref().unwrap()).unwrap();
            assert!(bytes == contents.read(id).unwrap(), "Content mismatch after restore");
        }
        assert_eq!(fs::read_dir(&repo).unwrap().count(), 0);
        println!(
            "Change sets {}, revisions {revisions}, verified IDs {}",
            history.entries().len(),
            ids.len()
        );
        assert!(revisions > 0);
    }

    #[test]
    fn reads_plain_zip_and_lz4_records_with_nontrivial_content_ids() {
        let dir = fixture("codecs");
        let file = dir.0.join("content.dat");
        let text = "历史内容\n".repeat(1500);
        for codec in 1..=3 {
            fs::write(&file, record(codec, text.as_bytes())).unwrap();
            let mut store = Contents::open(&file).unwrap();
            assert_eq!(store.read(3).unwrap(), text.as_bytes());
            assert!(store.read(0).is_err());
            assert!(store.read(u32::MAX).is_err());
        }
    }

    #[test]
    fn failed_import_stays_invisible_and_rollback_preserves_both_stores() {
        let dir = fixture("rollback");
        let file = dir.0.join("content.dat");
        let repo = dir.0.join("work");
        fs::create_dir(&repo).unwrap();
        fs::write(repo.join("file.txt"), "current").unwrap();
        let entries = [IntelliJEntry {
            timestamp_ms: 100,
            label: "edit".into(),
            paths: vec![],
            contents: vec![StoredRevision {
                path: repo.join("file.txt").to_str().unwrap().to_owned(),
                content_id: 3,
                timestamp_ms: 90,
            }],
        }];
        let mut bytes = record(2, b"old text");
        bytes[76] ^= 1;
        fs::write(&file, &bytes).unwrap();
        assert!(import(&dir.0, &repo, &entries, &file).is_err());
        assert!(active(&dir.0).unwrap().is_none());
        bytes[76] ^= 1;
        fs::write(&file, &bytes).unwrap();
        import(&dir.0, &repo, &entries, &file).unwrap();
        assert!(toggle(&dir.0, &repo).unwrap().is_none());
        assert!(active(&dir.0).unwrap().is_none());
        let imported = toggle(&dir.0, &repo).unwrap().unwrap();
        let revisions = imported.file_revisions("file.txt");
        assert_eq!(revisions[0].timestamp_ms, 90);
        assert_eq!(imported.read_content(revisions[0].blob.as_ref().unwrap()).unwrap(), b"old text");
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert_eq!(fs::read(repo.join("file.txt")).unwrap(), b"current");
    }
}
