use super::{checked, invalid_path, kind, EntryKind, Preview, PREVIEW_LIMIT};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct Document {
    root: PathBuf,
    path: PathBuf,
    text: Arc<str>,
    bom: bool,
    crlf: bool,
}

#[derive(Debug)]
pub enum SaveError {
    Changed,
    InvalidText,
    TooLarge,
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl Document {
    /// Use the exact bytes shown to the user as the baseline for the next save.
    pub fn from_preview(root: &Path, path: &Path, preview: &Preview) -> Option<Self> {
        let Preview::Text { file, truncated: false } = preview else {
            return None;
        };
        if file.byte_len() > PREVIEW_LIMIT {
            return None;
        }
        let text = file.as_utf8()?;
        let bom = text.starts_with('\u{feff}');
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let crlf = text.contains("\r\n");
        let text = if crlf {
            if text.split("\r\n").any(|s| s.contains(['\r', '\n'])) {
                return None;
            }
            Arc::from(text.replace("\r\n", "\n"))
        } else {
            if text.contains('\r') {
                return None;
            }
            Arc::from(text)
        };
        let (_, meta) = writable(root, path).ok()?;
        if meta.len() != file.byte_len() as u64 {
            return None;
        }
        Some(Self {
            root: root.to_owned(),
            path: path.to_owned(),
            text,
            bom,
            crlf,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn crlf(&self) -> bool {
        self.crlf
    }

    pub fn bom(&self) -> bool {
        self.bom
    }

    fn encode(&self, text: &str) -> Result<Vec<u8>, SaveError> {
        if text.len() > PREVIEW_LIMIT {
            return Err(SaveError::TooLarge);
        }
        if text.contains(['\0', '\r']) {
            return Err(SaveError::InvalidText);
        }
        let mut output = Vec::with_capacity(text.len());
        if self.bom {
            output.extend_from_slice(b"\xef\xbb\xbf");
        }
        if self.crlf {
            for part in text.split_inclusive('\n') {
                if let Some(line) = part.strip_suffix('\n') {
                    output.extend_from_slice(line.as_bytes());
                    output.extend_from_slice(b"\r\n");
                } else {
                    output.extend_from_slice(part.as_bytes());
                }
            }
        } else {
            output.extend_from_slice(text.as_bytes());
        }
        if output.len() > PREVIEW_LIMIT {
            return Err(SaveError::TooLarge);
        }
        Ok(output)
    }

    /// Stage a complete file beside the original. Refuse to replace a different version.
    pub fn save(&self, text: &str) -> Result<Self, SaveError> {
        let output = self.encode(text)?;
        let original = self.encode(&self.text)?;
        let (path, meta) = writable(&self.root, &self.path)?;
        let parent = path.parent().ok_or_else(invalid_path)?;
        let (temporary, mut file) = create_temporary(parent)?;
        let result = (|| {
            file.write_all(&output)?;
            file.set_permissions(meta.permissions())?;
            file.sync_all()?;
            drop(file);
            let (_, current) = writable(&self.root, &self.path)?;
            if current.len() != original.len() as u64 || current.permissions() != meta.permissions() {
                return Err(SaveError::Changed);
            }
            let mut disk = Vec::with_capacity(original.len());
            fs::File::open(&path)?.take(original.len() as u64 + 1).read_to_end(&mut disk)?;
            if disk != original {
                return Err(SaveError::Changed);
            }
            fs::rename(&temporary, &path)?;
            Ok(Self {
                text: Arc::from(text),
                ..self.clone()
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn writable(root: &Path, path: &Path) -> io::Result<(PathBuf, fs::Metadata)> {
    if kind(&fs::symlink_metadata(root)?) != EntryKind::Directory {
        return Err(invalid_path());
    }
    let (full, meta) = checked(root, path)?;
    if kind(&meta) != EntryKind::File || meta.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok((full, meta))
}

fn create_temporary(parent: &Path) -> io::Result<(PathBuf, fs::File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for _ in 0..64 {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".rivet-{}-{id}.tmp", std::process::id()));
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
