//! A read-only view over a large text file.
//!
//! The model builds a line-start index once. A surface renders only the lines
//! in the visible window.

/// A text file held in memory with a line-start index.
pub struct LargeFile {
    bytes: Vec<u8>,
    line_starts: Vec<usize>,
    widest_line: usize,
}

impl LargeFile {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_file_lines() {
        let f = LargeFile::from_bytes(b"a\nb\nc\n".to_vec());
        assert_eq!(f.line_count(), 3);
        assert_eq!(f.line(0), "a");
        assert_eq!(f.line(2), "c");
        assert_eq!(f.line(1), "b");
    }

    #[test]
    fn crlf_is_trimmed() {
        let f = LargeFile::from_bytes(b"a\r\nb\r\n".to_vec());
        assert_eq!(f.line(0), "a");
        assert_eq!(f.line(1), "b");
    }
}
