//! A virtual log of one million lines.
//!
//! Lines come from the index. The model never stores all lines, so a scroll to
//! any offset uses constant memory.

/// The default number of lines in the virtual log.
pub const DEFAULT_LOG_LINES: usize = 1_000_000;

/// A deterministic virtual log.
pub struct VirtualLog {
    lines: usize,
    seed: u64,
}

impl VirtualLog {
    /// Create a log with `lines` entries.
    pub fn new(lines: usize) -> Self {
        Self {
            lines,
            seed: 0x5eed_1234_9abc_def0,
        }
    }

    /// Number of addressable lines.
    pub fn len(&self) -> usize {
        self.lines
    }

    /// True when the log has no lines.
    pub fn is_empty(&self) -> bool {
        self.lines == 0
    }

    /// Generate line `index` on demand.
    pub fn line(&self, index: usize) -> Option<String> {
        if index >= self.lines {
            return None;
        }
        Some(self.render(index))
    }

    /// Return the visible window `[start, start + count)`.
    pub fn window(&self, start: usize, count: usize) -> Vec<String> {
        if start >= self.lines {
            return Vec::new();
        }
        let end = start.saturating_add(count).min(self.lines);
        (start..end).map(|i| self.render(i)).collect()
    }

    fn render(&self, index: usize) -> String {
        let level = match (index ^ self.seed as usize) % 8 {
            0 => "ERROR",
            1 | 2 => "WARN",
            _ => "INFO",
        };
        let thread = (index ^ (self.seed >> 8) as usize) % 16;
        let payload = mix(index as u64 ^ self.seed);
        format!(
            "{seq:08} {level:5} [thread-{thread:02}] task finished checksum={payload:08x} line={index}",
            seq = index as u64,
        )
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

    #[test]
    fn default_is_one_million() {
        assert_eq!(VirtualLog::new(DEFAULT_LOG_LINES).len(), 1_000_000);
    }

    #[test]
    fn lines_are_deterministic() {
        let log = VirtualLog::new(DEFAULT_LOG_LINES);
        assert_eq!(log.line(0), log.line(0));
        assert_eq!(log.line(999_999), log.line(999_999));
        assert_ne!(log.line(0), log.line(1));
        assert!(log.line(999_999).unwrap().contains("line=999999"));
    }

    #[test]
    fn out_of_range_is_none() {
        let log = VirtualLog::new(10);
        assert!(log.line(10).is_none());
        assert!(log.window(10, 5).is_empty());
    }

    #[test]
    fn window_clamps_to_end() {
        let log = VirtualLog::new(10);
        assert_eq!(log.window(7, 10).len(), 3);
        assert_eq!(log.window(0, 0).len(), 0);
    }
}
