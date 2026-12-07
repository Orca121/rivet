//! A byte cache with a fixed capacity.
//!
//! The cache keeps the most recently used entries and drops the least recently
//! used entry when a new value would exceed the capacity. A value larger than
//! the capacity is not stored. The cache never grows past the capacity.

use std::collections::HashMap;

/// One cached value and its use counter.
#[derive(Debug)]
struct Entry {
    value: Vec<u8>,
    last_used: u64,
}

/// A least-recently-used cache of byte values.
#[derive(Debug)]
pub struct ByteCache {
    capacity: usize,
    entries: HashMap<String, Entry>,
    bytes: usize,
    clock: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    rejected: u64,
}

impl ByteCache {
    /// Create a cache that holds at most `capacity` value bytes.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
            rejected: 0,
        }
    }

    /// Capacity in bytes.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Bytes that the cache holds now.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the cache holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Read one value and mark it as recently used.
    pub fn get(&mut self, key: &str) -> Option<&[u8]> {
        self.clock += 1;
        let clock = self.clock;
        match self.entries.get_mut(key) {
            Some(entry) => {
                entry.last_used = clock;
                self.hits += 1;
                Some(entry.value.as_slice())
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    /// Store one value.
    ///
    /// A value larger than the capacity is rejected and returns false. The
    /// method evicts the least recently used entries until the value fits.
    pub fn put(&mut self, key: &str, value: Vec<u8>) -> bool {
        if value.len() > self.capacity {
            self.rejected += 1;
            return false;
        }
        self.remove(key);
        while self.bytes + value.len() > self.capacity {
            let Some(victim) = self.least_recently_used() else {
                break;
            };
            self.remove(&victim);
            self.evictions += 1;
        }
        self.clock += 1;
        self.bytes += value.len();
        self.entries.insert(
            key.to_string(),
            Entry {
                value,
                last_used: self.clock,
            },
        );
        true
    }

    /// Remove one entry and return its value.
    pub fn remove(&mut self, key: &str) -> Option<Vec<u8>> {
        let entry = self.entries.remove(key)?;
        self.bytes -= entry.value.len();
        Some(entry.value)
    }

    /// Remove every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    /// Hit, miss, eviction and rejection counters.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            rejected: self.rejected,
            bytes: self.bytes,
            entries: self.entries.len(),
        }
    }

    fn least_recently_used(&self) -> Option<String> {
        self.entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone())
    }
}

/// Counters of one cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheStats {
    /// Reads that found a value.
    pub hits: u64,
    /// Reads that found no value.
    pub misses: u64,
    /// Entries dropped to make room.
    pub evictions: u64,
    /// Values larger than the capacity.
    pub rejected: u64,
    /// Bytes that the cache holds now.
    pub bytes: usize,
    /// Number of entries.
    pub entries: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_values_under_the_capacity() {
        let mut cache = ByteCache::new(10);
        assert!(cache.put("a", vec![1, 2, 3]));
        assert!(cache.put("b", vec![4, 5]));
        assert_eq!(cache.bytes(), 5);
        assert_eq!(cache.get("a"), Some(&[1u8, 2, 3][..]));
        assert_eq!(cache.stats().hits, 1);
        assert_eq!(cache.stats().misses, 0);
        assert_eq!(cache.get("c"), None);
        assert_eq!(cache.stats().misses, 1);
    }

    #[test]
    fn evicts_the_least_recently_used_value() {
        let mut cache = ByteCache::new(6);
        cache.put("a", vec![0; 2]);
        cache.put("b", vec![0; 2]);
        cache.put("c", vec![0; 2]);
        assert_eq!(cache.len(), 3);
        // "a" is the oldest, so a new value drops it.
        cache.put("d", vec![0; 2]);
        assert_eq!(cache.get("a"), None);
        assert!(cache.get("b").is_some());
        assert!(cache.get("c").is_some());
        assert!(cache.get("d").is_some());
        assert_eq!(cache.bytes(), 6);
        assert_eq!(cache.stats().evictions, 1);
    }

    #[test]
    fn a_read_makes_the_value_recent() {
        let mut cache = ByteCache::new(4);
        cache.put("a", vec![0; 2]);
        cache.put("b", vec![0; 2]);
        let _ = cache.get("a");
        cache.put("c", vec![0; 2]);
        assert!(cache.get("a").is_some(), "a was read, so it must stay");
        assert!(cache.get("b").is_none(), "b was the least recently used");
    }

    #[test]
    fn rejects_a_value_larger_than_the_capacity() {
        let mut cache = ByteCache::new(3);
        assert!(!cache.put("big", vec![0; 4]));
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.stats().rejected, 1);
    }

    #[test]
    fn a_replacement_does_not_leak_bytes() {
        let mut cache = ByteCache::new(5);
        cache.put("a", vec![0; 4]);
        cache.put("a", vec![0; 1]);
        assert_eq!(cache.bytes(), 1);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn clear_drops_every_value() {
        let mut cache = ByteCache::new(10);
        cache.put("a", vec![0; 3]);
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }
}
