//! A read-only view over a large text file.
//!
//! The model builds a line-start index once. A surface renders only the lines
//! in the visible window. `SampleFile` writes a deterministic 10 MiB file for
//! evidence and smoke tests.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// A text file held in memory with a line-start index.
pub struct LargeFile {
    bytes: Vec<u8>,
    line_starts: Vec<usize>,
    widest_line: usize,
}

impl LargeFile {
    /// Read `path` into the view.
    pub fn open(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        Ok(Self::from_bytes(bytes))
    }

    /// Build a view from bytes without touching the file system.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        let widest_line = bytes
            .split(|b| *b == b'\n')
            .enumerate()
            .max_by_key(|(_, line)| line.len())
            .map_or(0, |(i, _)| i);
        Self {
            bytes,
            line_starts,
            widest_line,
        }
    }

    /// Estimate the horizontal extent with the longest line in bytes.
    pub fn widest_line(&self) -> usize {
        self.widest_line.min(self.line_count().saturating_sub(1))
    }

    /// File size in bytes.
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn as_utf8(&self) -> Option<&str> {
        std::str::from_utf8(&self.bytes).ok()
    }

    /// Number of addressable lines.
    pub fn line_count(&self) -> usize {
        let trailing_empty = self.line_starts.last() == Some(&self.bytes.len()) && !self.bytes.is_empty();
        self.line_starts.len() - usize::from(trailing_empty)
    }

    /// Return up to `count` lines starting at `start`.
    pub fn lines(&self, start: usize, count: usize) -> Vec<String> {
        let total = self.line_count();
        if start >= total {
            return Vec::new();
        }
        let end = start.saturating_add(count).min(total);
        (start..end).map(|i| self.line(i)).collect()
    }

    /// Return one line, trimmed of its line ending.
    pub fn line(&self, index: usize) -> String {
        let begin = self.line_starts[index];
        let end = if index + 1 < self.line_starts.len() {
            self.line_starts[index + 1].saturating_sub(1)
        } else {
            self.bytes.len()
        };
        let slice = &self.bytes[begin..end];
        String::from_utf8_lossy(slice).trim_end_matches('\r').to_string()
    }
}

/// Writes a deterministic text file of about 10 MiB.
pub struct SampleFile;

impl SampleFile {
    /// Write a sample file and return its exact byte length.
    pub fn write_10mb(path: &Path) -> io::Result<usize> {
        const TARGET: usize = 10 * 1024 * 1024;
        let mut f = fs::File::create(path)?;
        let mut written = 0usize;
        let mut line = 0usize;
        while written < TARGET {
            let s = format!(
                "{line:08} sample log line for the 10 MB editor, checksum={:08x}\n",
                mix(line as u64)
            );
            f.write_all(s.as_bytes())?;
            written += s.len();
            line += 1;
        }
        Ok(written)
    }
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    x.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("m0_{}_{}.txt", name, std::process::id()));
        p
    }

    #[test]
    fn small_file_lines() {
        let f = LargeFile::from_bytes(b"a\nb\nc\n".to_vec());
        assert_eq!(f.line_count(), 3);
        assert_eq!(f.line(0), "a");
        assert_eq!(f.line(2), "c");
        assert_eq!(f.lines(1, 5), vec!["b".to_string(), "c".to_string()]);
    }

    #[test]
    fn crlf_is_trimmed() {
        let f = LargeFile::from_bytes(b"a\r\nb\r\n".to_vec());
        assert_eq!(f.line(0), "a");
        assert_eq!(f.line(1), "b");
    }

    #[test]
    fn opens_real_10mb_file() {
        let p = temp_path("10mb");
        let n = SampleFile::write_10mb(&p).unwrap();
        assert!(n >= 10 * 1024 * 1024);
        let f = LargeFile::open(&p).unwrap();
        assert_eq!(f.byte_len(), n);
        assert!(f.line_count() > 1000);
        assert_eq!(f.lines(0, 3).len(), 3);
        let _ = fs::remove_file(&p);
    }
}
