//! Reader for the Git commit-graph file.
//!
//! The commit-graph stores the commit object ID, the tree object ID, the
//! parent IDs, the generation number and the commit time for every commit.
//! Git writes it with `git commit-graph write`, `git gc`, or `git
//! maintenance`. The file does not store the message, so it cannot produce a
//! log row. It does give a fast count, a parent lookup and a commit time
//! without an object read.
//!
//! The reader uses the standard library only. It reads one graph file. A split
//! graph chain (`objects/info/commit-graphs/commit-graph-chain`) is not
//! supported; `open` returns `None` for that layout.

use std::path::Path;

const SIGNATURE: &[u8; 4] = b"CGPH";
const OIDF: u32 = 0x4f49_4446;
const OIDL: u32 = 0x4f49_444c;
const CDAT: u32 = 0x4344_4154;
const EDGE: u32 = 0x4544_4745;
const GDA2: u32 = 0x4744_4132;

/// Marker in the commit data for "no parent in this position".
const NO_PARENT: u32 = 0x7000_0000;

/// A parsed commit-graph file.
#[derive(Debug, Clone)]
pub struct CommitGraph {
    bytes: Vec<u8>,
    hash_len: usize,
    count: usize,
    fanout_at: usize,
    oid_at: usize,
    cdat_at: Option<usize>,
    edge_at: Option<usize>,
    corrected_dates_at: Option<usize>,
}

impl CommitGraph {
    /// Open the commit graph of a repository.
    ///
    /// `git_dir` is the value of `git rev-parse --git-dir`. A repository
    /// without a graph, or with a split graph chain, returns `Ok(None)`.
    pub fn open(git_dir: &Path) -> Result<Option<Self>, String> {
        let path = git_dir.join("objects").join("info").join("commit-graph");
        match std::fs::read(&path) {
            Ok(bytes) => Self::parse(bytes).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("cannot read {}: {error}", path.display())),
        }
    }

    /// Parse an in-memory graph file.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() < 8 || &bytes[..4] != SIGNATURE {
            return Err("commit-graph has no CGPH signature".to_string());
        }
        let version = bytes[4];
        if version != 1 && version != 2 {
            return Err(format!("unsupported commit-graph version {version}"));
        }
        let hash_version = bytes[5];
        let hash_len = match hash_version {
            1 => 20,
            _ => return Err(format!("unsupported commit-graph hash version {hash_version}")),
        };
        let chunks = bytes[6] as usize;
        let base_graphs = bytes[7] as usize;
        if base_graphs != 0 {
            return Err("a commit-graph with base graphs is not supported; use the merged graph".to_string());
        }

        let table_start = 8;
        let table_end = table_start + (chunks + 1) * 12;
        if bytes.len() < table_end {
            return Err("commit-graph chunk table is short".to_string());
        }
        let mut offsets: Vec<(u32, usize)> = Vec::with_capacity(chunks);
        for index in 0..chunks {
            let entry = table_start + index * 12;
            let id = read_u32(&bytes, entry);
            let offset = read_u64(&bytes, entry + 4);
            let at = usize::try_from(offset).map_err(|_| "commit-graph chunk offset overflows".to_string())?;
            if at >= bytes.len() {
                return Err(format!("commit-graph chunk {id:08x} starts past the end of the file"));
            }
            offsets.push((id, at));
        }
        let end = usize::try_from(read_u64(&bytes, table_start + chunks * 12 + 4))
            .map_err(|_| "commit-graph chunk table end overflows".to_string())?;
        if end > bytes.len() || end < table_end {
            return Err("commit-graph chunk table end is out of range".to_string());
        }

        let mut fanout_at = None;
        let mut oid_at = None;
        let mut cdat_at = None;
        let mut edge_at = None;
        let mut corrected_dates_at = None;
        for (index, (id, at)) in offsets.iter().copied().enumerate() {
            let next = offsets.get(index + 1).map(|entry| entry.1).unwrap_or(end);
            if next < at || next > bytes.len() {
                return Err(format!("commit-graph chunk {id:08x} has an invalid length"));
            }
            match id {
                OIDF => fanout_at = Some(at),
                OIDL => oid_at = Some(at),
                CDAT => cdat_at = Some(at),
                EDGE => edge_at = Some(at),
                GDA2 => corrected_dates_at = Some(at),
                _ => {}
            }
        }
        let fanout_at = fanout_at.ok_or_else(|| "commit-graph has no OIDF chunk".to_string())?;
        let oid_at = oid_at.ok_or_else(|| "commit-graph has no OIDL chunk".to_string())?;
        if bytes.len() < fanout_at + 256 * 4 {
            return Err("commit-graph OIDF chunk is short".to_string());
        }
        let count = read_u32(&bytes, fanout_at + 255 * 4) as usize;
        let oid_bytes = count
            .checked_mul(hash_len)
            .ok_or_else(|| "commit-graph commit count overflows".to_string())?;
        if bytes.len() < oid_at + oid_bytes {
            return Err("commit-graph OIDL chunk is short".to_string());
        }
        Ok(Self {
            bytes,
            hash_len,
            count,
            fanout_at,
            oid_at,
            cdat_at,
            edge_at,
            corrected_dates_at,
        })
    }

    /// Number of commits in the graph.
    pub fn len(&self) -> usize {
        self.count
    }

    /// True when the graph holds no commit.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Hex object ID of the commit at `index`.
    ///
    /// The index is a position in the object-ID order of the graph.
    pub fn oid(&self, index: usize) -> Option<String> {
        if index >= self.count {
            return None;
        }
        let at = self.oid_at + index * self.hash_len;
        Some(hex(&self.bytes[at..at + self.hash_len]))
    }

    /// Graph position of a hex object ID.
    pub fn lookup(&self, oid: &str) -> Option<usize> {
        if oid.len() != self.hash_len * 2 {
            return None;
        }
        let mut raw = vec![0u8; self.hash_len];
        for (index, byte) in raw.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&oid[index * 2..index * 2 + 2], 16).ok()?;
        }
        let mut low = 0usize;
        let mut high = self.count;
        while low < high {
            let middle = (low + high) / 2;
            let at = self.oid_at + middle * self.hash_len;
            match self.bytes[at..at + self.hash_len].cmp(&raw[..]) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => return Some(middle),
            }
        }
        None
    }

    /// Byte length of one commit-data record.
    fn record_len(&self) -> usize {
        self.hash_len + 16
    }

    /// Tree object ID of the commit at `index`.
    pub fn tree_oid(&self, index: usize) -> Option<String> {
        if index >= self.count {
            return None;
        }
        let at = self.cdat_at? + index * self.record_len();
        let end = at + self.hash_len;
        if end > self.bytes.len() {
            return None;
        }
        Some(hex(&self.bytes[at..end]))
    }

    /// The two parent slots of the commit at `index`.
    ///
    /// The second slot holds the extra edge position when the commit has more
    /// than two parents.
    fn parent_slots(&self, index: usize) -> Option<(u32, u32)> {
        if index >= self.count {
            return None;
        }
        let at = self.cdat_at? + index * self.record_len() + self.hash_len;
        if at + 8 > self.bytes.len() {
            return None;
        }
        Some((read_u32(&self.bytes, at) & 0x7fff_ffff, read_u32(&self.bytes, at + 4)))
    }

    /// Parent object IDs of the commit at `index`.
    pub fn parents(&self, index: usize) -> Option<Vec<String>> {
        let mut parents = Vec::new();
        self.visit_parents(index, |parent| {
            parents.push(self.oid(parent)?);
            Some(())
        })?;
        Some(parents)
    }

    pub(crate) fn reachable_count(&self, head: &str) -> Option<usize> {
        let root = self.lookup(head)?;
        let mut seen = vec![false; self.count];
        seen[root] = true;
        let mut stack = vec![root];
        let mut count = 0;
        while let Some(index) = stack.pop() {
            count += 1;
            self.visit_parents(index, |parent| {
                let marked = seen.get_mut(parent)?;
                if !*marked {
                    *marked = true;
                    stack.push(parent);
                }
                Some(())
            })?;
        }
        Some(count)
    }

    fn visit_parents(&self, index: usize, mut visit: impl FnMut(usize) -> Option<()>) -> Option<()> {
        let (first, second) = self.parent_slots(index)?;
        if first != NO_PARENT {
            visit(first as usize)?;
        }
        if second & 0x8000_0000 != 0 {
            // The remaining parents live in the extra edge list.
            let edge_at = self.edge_at?;
            let mut cursor = edge_at + (second & 0x7fff_ffff) as usize * 4;
            loop {
                if cursor + 4 > self.bytes.len() {
                    return None;
                }
                let encoded = read_u32(&self.bytes, cursor);
                let parent = (encoded & 0x7fff_ffff) as usize;
                visit(parent)?;
                if encoded & 0x8000_0000 != 0 {
                    break;
                }
                cursor += 4;
            }
        } else if second != NO_PARENT {
            visit(second as usize)?;
        }
        Some(())
    }

    /// Generation number (topological level) of the commit at `index`.
    ///
    /// Version 2 graphs also store this value in the commit data. The
    /// corrected commit date chunk is separate and does not change it.
    pub fn generation(&self, index: usize) -> Option<u32> {
        if index >= self.count {
            return None;
        }
        let at = self.cdat_at? + index * self.record_len() + self.hash_len + 8;
        if at + 4 > self.bytes.len() {
            return None;
        }
        Some(read_u32(&self.bytes, at) >> 2)
    }

    /// Commit time in seconds since the epoch, from the commit data.
    ///
    /// The low two bits of the generation word hold bits 32 and 33 of the
    /// commit time.
    pub fn commit_time(&self, index: usize) -> Option<u64> {
        if index >= self.count {
            return None;
        }
        let at = self.cdat_at? + index * self.record_len() + self.hash_len + 8;
        if at + 8 > self.bytes.len() {
            return None;
        }
        let generation_word = read_u32(&self.bytes, at);
        let low = read_u32(&self.bytes, at + 4);
        Some(u64::from(low) | (u64::from(generation_word & 0x3) << 32))
    }

    /// Corrected commit date offset of the commit at `index`.
    ///
    /// The value is present only when the graph has a generation data chunk.
    pub fn corrected_date_offset(&self, index: usize) -> Option<u32> {
        if index >= self.count {
            return None;
        }
        let at = self.corrected_dates_at? + index * 4;
        if at + 4 > self.bytes.len() {
            return None;
        }
        Some(read_u32(&self.bytes, at) & 0x7fff_ffff)
    }

    /// Number of commits whose first object-ID byte is at most `first`.
    ///
    /// This is the count that the fanout table reports. A caller can use it to
    /// bound a lookup by the first byte.
    pub fn fanout_prefix(&self, first: u8) -> u32 {
        read_u32(&self.bytes, self.fanout_at + usize::from(first) * 4)
    }
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_be_bytes([
        bytes[at],
        bytes[at + 1],
        bytes[at + 2],
        bytes[at + 3],
        bytes[at + 4],
        bytes[at + 5],
        bytes[at + 6],
        bytes[at + 7],
    ])
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is after 1970")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased-graph-{label}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create the fixture");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(args)
            .output()
            .expect("git starts");
        assert!(
            output.status.success(),
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Create a linear history of `commits` commits and return the directory.
    fn linear_fixture(label: &str, commits: usize) -> TempDir {
        let dir = TempDir::new(label);
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.name", "Graph Fixture"]);
        git(dir.path(), &["config", "user.email", "graph@example.invalid"]);
        git(dir.path(), &["config", "commit.gpgsign", "false"]);
        for index in 0..commits {
            std::fs::write(dir.path().join("file.txt"), format!("line {index}\n")).expect("write the fixture file");
            git(dir.path(), &["add", "file.txt"]);
            git(
                dir.path(),
                &["-c", "commit.gpgsign=false", "commit", "-q", "-m", &format!("commit {index}")],
            );
        }
        dir
    }

    fn write_graph(dir: &Path) {
        git(dir, &["commit-graph", "write", "--reachable"]);
    }

    fn open_graph(dir: &Path) -> CommitGraph {
        CommitGraph::open(&dir.join(".git"))
            .expect("open the git dir")
            .expect("the fixture has a commit graph")
    }

    #[test]
    fn missing_graph_returns_none() {
        let dir = linear_fixture("missing", 2);
        assert!(CommitGraph::open(&dir.path().join(".git")).expect("open the git dir").is_none());
    }

    #[test]
    fn graph_count_matches_rev_list() {
        let dir = linear_fixture("count", 12);
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let expected: usize = git(dir.path(), &["rev-list", "--count", "HEAD"]).parse().expect("a count");
        assert_eq!(graph.len(), expected);
        assert!(!graph.is_empty());
    }

    #[test]
    fn every_oid_is_present_and_unique() {
        let dir = linear_fixture("oids", 9);
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let listed = git(dir.path(), &["log", "--format=%H"]);
        let expected: Vec<&str> = listed.lines().collect();
        assert_eq!(graph.len(), expected.len());
        for oid in &expected {
            assert!(graph.lookup(oid).is_some(), "graph lacks {oid}");
        }
        let mut seen: Vec<String> = (0..graph.len()).map(|index| graph.oid(index).expect("an oid")).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), expected.len());
        assert!(graph.oid(graph.len()).is_none());
        assert!(graph.lookup("00").is_none());
    }

    #[test]
    fn trees_parents_times_and_generations_match_git() {
        let dir = linear_fixture("fields", 4);
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        let index = graph.lookup(&head).expect("HEAD is in the graph");
        assert_eq!(
            graph.tree_oid(index).expect("a tree"),
            git(dir.path(), &["rev-parse", "HEAD^{tree}"])
        );
        let expected: Vec<String> = git(dir.path(), &["log", "-1", "--format=%P", "HEAD"])
            .split_whitespace()
            .map(str::to_string)
            .collect();
        assert_eq!(graph.parents(index).expect("parents"), expected);
        let time: u64 = git(dir.path(), &["log", "-1", "--format=%ct", "HEAD"]).parse().expect("a time");
        assert_eq!(graph.commit_time(index).expect("a commit time"), time);
        assert!(graph.generation(index).expect("a generation") >= 1);
        let root = graph
            .lookup(&git(dir.path(), &["rev-list", "--max-parents=0", "HEAD"]))
            .expect("the root commit");
        assert!(graph.parents(root).expect("root parents").is_empty());
        assert!(graph.commit_time(root).expect("a root time") <= graph.commit_time(index).expect("a head time"));
    }

    #[test]
    fn merge_parents_match_git() {
        let dir = linear_fixture("merge", 2);
        git(dir.path(), &["checkout", "-q", "-b", "side"]);
        std::fs::write(dir.path().join("side.txt"), "side\n").expect("write the side file");
        git(dir.path(), &["add", "side.txt"]);
        git(dir.path(), &["commit", "-q", "-m", "side commit"]);
        git(dir.path(), &["checkout", "-q", "-"]);
        std::fs::write(dir.path().join("main.txt"), "main\n").expect("write the main file");
        git(dir.path(), &["add", "main.txt"]);
        git(dir.path(), &["commit", "-q", "-m", "main commit"]);
        git(dir.path(), &["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        let index = graph.lookup(&head).expect("the merge commit");
        let expected: Vec<String> = git(dir.path(), &["log", "-1", "--format=%P", "HEAD"])
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let parents = graph.parents(index).expect("the merge parents");
        assert_eq!(parents, expected);
        assert!(graph.parents(index).expect("parents").len() >= 2);
    }

    #[test]
    fn octopus_merge_uses_the_extra_edge_list() {
        let dir = linear_fixture("octopus", 1);
        let base = git(dir.path(), &["rev-parse", "HEAD"]);
        let base_branch = git(dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]);
        let mut heads = Vec::new();
        for name in ["one", "two", "three"] {
            git(dir.path(), &["checkout", "-q", "-b", name, &base]);
            std::fs::write(dir.path().join(format!("{name}.txt")), format!("{name}\n")).expect("write a branch file");
            git(dir.path(), &["add", "."]);
            git(dir.path(), &["commit", "-q", "-m", name]);
            heads.push(git(dir.path(), &["rev-parse", "HEAD"]));
        }
        git(dir.path(), &["checkout", "-q", &base_branch]);
        git(
            dir.path(),
            &["merge", "-q", "--no-ff", "-m", "octopus", &heads[0], &heads[1], &heads[2]],
        );
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        let index = graph.lookup(&head).expect("the octopus commit");
        let expected: Vec<String> = git(dir.path(), &["log", "-1", "--format=%P", "HEAD"])
            .split_whitespace()
            .map(str::to_string)
            .collect();
        assert!(expected.len() >= 3, "the fixture must be an octopus merge");
        assert_eq!(graph.parents(index).expect("the octopus parents"), expected);
    }

    #[test]
    fn fanout_prefix_bounds_the_lookup() {
        let dir = linear_fixture("fanout", 5);
        write_graph(dir.path());
        let graph = open_graph(dir.path());
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        let index = graph.lookup(&head).expect("an index");
        let first = u8::from_str_radix(&head[..2], 16).expect("a first byte");
        assert!(graph.fanout_prefix(first) as usize > index);
        assert_eq!(graph.fanout_prefix(255) as usize, graph.len());
    }

    #[test]
    fn corrupt_header_is_rejected() {
        assert!(CommitGraph::parse(b"nope".to_vec()).is_err());
        assert!(CommitGraph::parse(b"CGPH\x09\x01\x00\x00".to_vec()).is_err());
    }
}
