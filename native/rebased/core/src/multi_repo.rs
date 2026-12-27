//! A combined log over several repositories.
//!
//! Each repository is read in small pages. The merge keeps one page per
//! repository and takes the newest commit each round, so memory does not grow
//! with the history length.

use std::collections::VecDeque;
use std::path::PathBuf;

use crate::cancel::CancelToken;
use crate::repo::{CommitSummary, LogQuery, LogReference, LogTarget, RepositorySession};

/// One commit with its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedCommit {
    /// Repository path.
    pub repo: PathBuf,
    /// Full object ID.
    pub oid: String,
    /// Abbreviated object ID.
    pub short_oid: String,
    /// Author name.
    pub author: String,
    /// Subject line.
    pub subject: String,
    /// Author time in seconds since the epoch.
    pub seconds: i64,
    /// Author time in the same format as the single repository log.
    pub local_time: String,
}

#[derive(Clone)]
pub struct LogRoot {
    pub repo: PathBuf,
    pub session: RepositorySession,
    pub head: Option<String>,
    pub refs: Vec<LogReference>,
    query: LogQuery,
}

impl LogRoot {
    /// Reconstruct a range in the merged order from each repository's frozen query.
    pub fn window(roots: &[Self], order: &[usize], start: usize, count: usize) -> Result<Vec<CommitSummary>, String> {
        if start >= order.len() || count == 0 {
            return Ok(Vec::new());
        }
        let rows = &order[start..order.len().min(start.saturating_add(count))];
        let mut skip = vec![0; roots.len()];
        let mut take = vec![0; roots.len()];
        for (slots, counts) in [(&order[..start], &mut skip), (rows, &mut take)] {
            for &slot in slots {
                *counts.get_mut(slot).ok_or("Invalid repository in combined log")? += 1;
            }
        }
        let mut pages = Vec::with_capacity(roots.len());
        for (i, root) in roots.iter().enumerate() {
            let page = root.session.log_query(skip[i], take[i], &root.query).map_err(|e| e.to_string())?;
            if page.len() != take[i] {
                return Err(format!("{}: incomplete log page", root.repo.display()));
            }
            pages.push(page.into_iter());
        }
        rows.iter()
            .map(|&slot| pages[slot].next().ok_or_else(|| "Missing combined log row".into()))
            .collect()
    }

    fn resolve(&self, target: &LogTarget) -> Result<Option<String>, String> {
        let name = match target {
            LogTarget::ChildOf(id) => return Ok(Some(id.clone())),
            LogTarget::Commit(name) => name.trim(),
        };
        if name == "HEAD" {
            return Ok(self.head.clone());
        }
        let mut matches = self.refs.iter().filter(|r| r.refname == name || r.name == name);
        if let Some(first) = matches.next() {
            return Ok(matches.all(|r| r.oid == first.oid).then(|| first.oid.clone()));
        }
        self.session
            .log_hash(&LogQuery {
                text: Some(name.into()),
                ..Default::default()
            })
            .map_err(|e| e.to_string())
    }
}

#[derive(Clone)]
struct RepoLog {
    root: LogRoot,
    buffer: VecDeque<(i64, CommitSummary)>,
    offset: usize,
    exhausted: bool,
}

impl RepoLog {
    fn refill(&mut self, page_size: usize) -> Result<(), String> {
        if self.exhausted {
            return Ok(());
        }
        let mut page: Vec<CommitSummary> = self
            .root
            .session
            .log_query(self.offset, page_size.saturating_add(1), &self.root.query)
            .map_err(|error| format!("{}: {error}", self.root.repo.display()))?;
        self.exhausted = page.len() <= page_size;
        page.truncate(page_size);
        self.offset += page.len();
        for commit in page {
            self.buffer.push_back((parse_iso_seconds(&commit.author_time).unwrap_or(0), commit));
        }
        Ok(())
    }
}

/// Merge the logs of `repos` from newest to oldest.
///
/// `page_size` is the number of commits read per repository per page. The
/// result holds at most `limit` commits.
pub fn combined_log(
    repos: &[PathBuf],
    page_size: usize,
    limit: usize,
    cancel: Option<&CancelToken>,
) -> Result<Vec<CombinedCommit>, String> {
    if limit == 0 || repos.is_empty() {
        return Ok(Vec::new());
    }
    CombinedLog::open(repos, page_size, cancel)?.read_page(limit, cancel)
}

/// Each page follows the revisions that were current when the reader opened.
#[derive(Clone)]
pub struct CombinedLog {
    logs: Vec<RepoLog>,
    page_size: usize,
}

fn check_cancel(cancel: Option<&CancelToken>) -> Result<(), String> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("the combined log read was cancelled".into());
    }
    Ok(())
}

impl CombinedLog {
    pub fn open(repos: &[PathBuf], page_size: usize, cancel: Option<&CancelToken>) -> Result<Self, String> {
        Self::open_filtered(repos, page_size, &LogQuery::default(), cancel)
    }

    pub fn open_filtered(repos: &[PathBuf], page_size: usize, filter: &LogQuery, cancel: Option<&CancelToken>) -> Result<Self, String> {
        let mut logs = Vec::with_capacity(repos.len());
        for repo in repos {
            check_cancel(cancel)?;
            let describe = |error| format!("{}: {error}", repo.display());
            let session = RepositorySession::open(repo).map_err(describe)?;
            check_cancel(cancel)?;
            let head = session.head_revision().map_err(describe)?;
            check_cancel(cancel)?;
            let refs = if filter.all_branches || !filter.branches.is_empty() {
                session.log_references().map_err(describe)?
            } else {
                Vec::new()
            };
            let mut query = filter.clone();
            query.branches.clear();
            if filter.branches.is_empty() {
                query.branches.extend(head.iter().cloned());
            }
            for r in &refs {
                if filter.branches.is_empty() || filter.branches.iter().any(|name| name == &r.refname || name == &r.name) {
                    query.branches.push(r.oid.clone());
                }
            }
            query.branches.sort_unstable();
            query.branches.dedup();
            let exhausted = query.branches.is_empty();
            logs.push(RepoLog {
                root: LogRoot {
                    repo: repo.clone(),
                    session,
                    head,
                    refs,
                    query,
                },
                exhausted,
                buffer: VecDeque::new(),
                offset: 0,
            });
        }
        Ok(Self {
            logs,
            page_size: page_size.max(1),
        })
    }

    pub fn has_more(&self) -> bool {
        self.logs.iter().any(|log| !log.exhausted || !log.buffer.is_empty())
    }

    /// Discard the reader on error. A cancelled read can have consumed part of the page.
    pub fn read_page(&mut self, limit: usize, cancel: Option<&CancelToken>) -> Result<Vec<CombinedCommit>, String> {
        Ok(self
            .read_rows(limit, cancel)?
            .into_iter()
            .map(|(root, commit)| CombinedCommit {
                repo: self.logs[root].root.repo.clone(),
                oid: commit.oid,
                short_oid: commit.short_oid,
                author: commit.author_name,
                subject: commit.subject,
                seconds: parse_iso_seconds(&commit.author_time).unwrap_or(0),
                local_time: commit.local_time,
            })
            .collect())
    }

    pub fn roots(&self) -> impl Iterator<Item = &LogRoot> {
        self.logs.iter().map(|log| &log.root)
    }

    /// Search a copy of the reader. Keep the existing cursor on a miss or cancellation.
    pub fn seek(
        &mut self,
        order: &mut Vec<usize>,
        target: &LogTarget,
        preferred: Option<usize>,
        related: bool,
        cancel: &CancelToken,
    ) -> Result<Option<(usize, String)>, String> {
        check_cancel(Some(cancel))?;
        let candidates = preferred
            .into_iter()
            .chain((0..self.logs.len()).filter(|&i| !related && Some(i) != preferred));
        for slot in candidates {
            check_cancel(Some(cancel))?;
            let Some(log) = self.logs.get(slot) else { continue };
            if log.root.query.branches.is_empty() {
                continue;
            }
            let Some(oid) = log.root.resolve(target)? else { continue };
            let position = log
                .root
                .session
                .log_position_by_id(&log.root.query, &oid, matches!(target, LogTarget::ChildOf(_)), Some(cancel))
                .map_err(|e| e.to_string())?;
            let Some((local, hash)) = position else { continue };
            let mut seen = 0;
            for (index, &id) in order.iter().enumerate() {
                if id == slot {
                    if seen == local {
                        return Ok(Some((index, hash)));
                    }
                    seen += 1;
                }
            }
            let page_size = self.page_size;
            self.page_size = page_size.max(1024);
            while self.has_more() {
                let rows = self.read_rows(100, Some(cancel))?;
                let mut hit = None;
                for (id, commit) in rows {
                    if id == slot {
                        if seen == local && commit.oid == hash {
                            hit = Some(order.len());
                        }
                        seen += 1;
                    }
                    order.push(id);
                }
                if let Some(index) = hit {
                    self.page_size = page_size;
                    return Ok(Some((index, hash)));
                }
            }
            self.page_size = page_size;
            return Ok(None);
        }
        Ok(None)
    }

    pub fn read_rows(&mut self, limit: usize, cancel: Option<&CancelToken>) -> Result<Vec<(usize, CommitSummary)>, String> {
        let logs = &mut self.logs;
        let mut result = Vec::with_capacity(limit.min(4096));
        while result.len() < limit {
            check_cancel(cancel)?;
            for log in logs.iter_mut() {
                if log.buffer.is_empty() && !log.exhausted {
                    check_cancel(cancel)?;
                    log.refill(self.page_size)?;
                }
            }
            let mut best: Option<usize> = None;
            for (index, log) in logs.iter().enumerate() {
                let Some(front) = log.buffer.front() else {
                    continue;
                };
                let newer = match best {
                    None => true,
                    Some(current) => logs[current].buffer.front().is_none_or(|other| front.0 > other.0),
                };
                if newer {
                    best = Some(index);
                }
            }
            let Some(index) = best else {
                break;
            };
            if let Some((_, commit)) = logs[index].buffer.pop_front() {
                result.push((index, commit));
            }
        }
        Ok(result)
    }
}

/// Parse the strict ISO 8601 author time that `git log` emits.
fn parse_iso_seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, rest) = text.split_once('T')?;
    let (time, zone) = if let Some(stripped) = rest.strip_suffix('Z') {
        (stripped, 0i64)
    } else {
        let sign = rest.rfind(['+', '-'])?;
        let (time, zone) = rest.split_at(sign);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let mut parts = zone[1..].split(':');
        let hours: i64 = parts.next()?.parse().ok()?;
        let minutes: i64 = parts.next().unwrap_or("0").parse().ok()?;
        (time, sign * (hours * 3600 + minutes * 60))
    };
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: u32 = date.next()?.parse().ok()?;
    let day: u32 = date.next()?.parse().ok()?;
    let mut time = time.split(':');
    let hour: i64 = time.next()?.parse().ok()?;
    let minute: i64 = time.next()?.parse().ok()?;
    let second: i64 = time.next().unwrap_or("0").parse().ok()?;
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - zone)
}

/// Days since the Unix epoch for one calendar date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 } as i64;
    let day_of_year = (153 * month_index + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_compat::init_repo;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let root = std::env::temp_dir().join(format!("rebased_multi_{label}_{}_{count}_{nanos}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn repo(&self, name: &str) -> PathBuf {
            let path = self.root.join(name);
            fs::create_dir_all(&path).unwrap();
            init_repo(&path, None, None).unwrap();
            for args in [
                ["config", "user.name", "Multi Fixture"].as_slice(),
                ["config", "user.email", "fixture@example.invalid"].as_slice(),
            ] {
                assert!(Command::new("git").arg("-C").arg(&path).args(args).status().unwrap().success());
            }
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn commit(repo: &Path, name: &str, date: &str) {
        let file = repo.join(name);
        fs::write(&file, format!("{name}\n")).unwrap();
        assert!(Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["add", name])
            .status()
            .unwrap()
            .success());
        let status = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["commit", "-m", name])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn merge_orders_three_repositories_by_time() {
        let fixture = Fixture::new("order");
        let alpha = fixture.repo("alpha");
        let beta = fixture.repo("beta");
        let gamma = fixture.repo("gamma");
        commit(&alpha, "a1", "2026-01-01T10:00:00+00:00");
        commit(&alpha, "a2", "2026-01-01T10:03:00+00:00");
        commit(&beta, "b1", "2026-01-01T10:01:00+00:00");
        commit(&beta, "b2", "2026-01-01T10:04:00+00:00");
        commit(&gamma, "c1", "2026-01-01T10:02:00+00:00");

        let merged = combined_log(&[alpha.clone(), beta.clone(), gamma.clone()], 1, 10, None).unwrap();
        let subjects: Vec<&str> = merged.iter().map(|commit| commit.subject.as_str()).collect();
        assert_eq!(subjects, vec!["b2", "a2", "c1", "b1", "a1"]);
        assert_eq!(merged[0].repo, beta);
        assert_eq!(merged[2].repo, gamma);
        assert_eq!(merged[0].seconds, parse_iso_seconds("2026-01-01T10:04:00+00:00").unwrap());

        let limited = combined_log(&[alpha, beta, gamma], 2, 2, None).unwrap();
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].subject, "b2");
        assert_eq!(limited[1].subject, "a2");
    }

    #[test]
    fn m5_four_roots_keep_their_original_tips_across_pages() {
        let fixture = Fixture::new("pages");
        let repos = ["one", "two", "three", "four"].map(|name| fixture.repo(name));
        for (i, repo) in repos.iter().enumerate() {
            commit(repo, &format!("old{i}"), &format!("2026-01-01T10:0{i}:00Z"));
            commit(repo, &format!("new{i}"), &format!("2026-01-01T11:0{i}:00Z"));
        }
        let mut log = CombinedLog::open(&repos, 1, None).unwrap();
        let mut rows = log.read_page(2, None).unwrap();
        assert!(log.has_more());
        commit(&repos[0], "late", "2026-01-02T00:00:00Z");
        rows.extend(log.read_page(6, None).unwrap());
        assert!(!log.has_more());
        assert_eq!(
            rows.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["new3", "new2", "new1", "new0", "old3", "old2", "old1", "old0"]
        );
        assert_eq!(combined_log(&repos, 1, 1, None).unwrap()[0].subject, "late");
    }

    #[test]
    fn m5_jump_uses_frozen_refs_and_reopens_the_merged_window() {
        let fixture = Fixture::new("jump");
        let repos = [fixture.repo("first"), fixture.repo("second")];
        for repo in &repos {
            commit(repo, "shared", "2026-01-01T10:00:00Z");
        }
        let first = RepositorySession::open(&repos[0]).unwrap();
        let shared = first.head_revision().unwrap().unwrap();
        first.create_branch("old", Some("HEAD")).unwrap();
        commit(&repos[1], "second", "2026-01-02T11:00:00Z");
        commit(&repos[0], "first", "2026-01-02T12:00:00Z");
        let query = LogQuery {
            all_branches: true,
            ..Default::default()
        };
        let mut log = CombinedLog::open_filtered(&repos, 1, &query, None).unwrap();
        let mut order: Vec<_> = log.read_rows(1, None).unwrap().into_iter().map(|(i, _)| i).collect();
        let token = CancelToken::new();
        let name = |s: &str| LogTarget::Commit(s.into());
        assert!(log.seek(&mut order, &name("old"), Some(1), true, &token).unwrap().is_none());
        assert_eq!(order, [0]);
        commit(&repos[0], "late", "2026-01-02T13:00:00Z");
        assert_eq!(
            log.seek(&mut order, &name("old"), Some(1), false, &token).unwrap(),
            Some((2, shared.clone()))
        );
        assert_eq!(order, [0, 1, 0, 1]);
        let prefix = shared[..8].to_uppercase();
        assert_eq!(
            log.seek(&mut order, &name(&prefix), Some(1), false, &token).unwrap(),
            Some((3, shared.clone()))
        );
        assert_eq!(
            log.seek(&mut order, &LogTarget::ChildOf(shared), Some(1), true, &token)
                .unwrap()
                .unwrap()
                .0,
            1
        );
        assert_eq!(log.seek(&mut order, &name("HEAD"), Some(0), false, &token).unwrap().unwrap().0, 0);
        let roots: Vec<_> = log.roots().cloned().collect();
        let page = LogRoot::window(&roots, &order, 1, 2).unwrap();
        assert_eq!([page[0].subject.as_str(), page[1].subject.as_str()], ["second", "shared"]);
        assert_eq!(LogRoot::window(&roots, &order, 0, 1).unwrap()[0].subject, "first");
        assert!(LogRoot::window(&roots, &[9], 0, 1).is_err());
        token.cancel();
        assert!(log.seek(&mut order, &name("HEAD"), None, false, &token).is_err());
    }

    #[test]
    fn m5_combined_filters_keep_equal_commits_in_separate_roots() {
        let fixture = Fixture::new("roots");
        let repos = [fixture.repo("a"), fixture.repo("b")];
        for repo in &repos {
            commit(repo, "same", "2026-01-01T10:00:00Z");
        }
        let mut query = LogQuery {
            all_branches: true,
            text: Some("sam".into()),
            ..Default::default()
        };
        let mut log = CombinedLog::open_filtered(&repos, 1, &query, None).unwrap();
        let rows = log.read_rows(10, None).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1.oid, rows[1].1.oid);
        assert_ne!(rows[0].0, rows[1].0);
        log.roots()
            .next()
            .unwrap()
            .session
            .create_branch("only-first", Some("HEAD"))
            .unwrap();
        query.branches = vec!["refs/heads/only-first".into()];
        let mut log = CombinedLog::open_filtered(&repos, 1, &query, None).unwrap();
        let rows = log.read_rows(10, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, 0);
        query.paths = vec!["absent".into()];
        assert!(CombinedLog::open_filtered(&repos, 1, &query, None)
            .unwrap()
            .read_rows(1, None)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn empty_and_invalid_inputs() {
        let fixture = Fixture::new("empty");
        let repo = fixture.repo("only");
        commit(&repo, "one", "2026-01-01T10:00:00+00:00");
        assert!(combined_log(&[], 10, 10, None).unwrap().is_empty());
        assert!(combined_log(&[repo.clone()], 10, 0, None).unwrap().is_empty());
        let missing = fixture.root.join("missing");
        assert!(combined_log(&[missing.clone()], 10, 10, None).is_err());
        let token = CancelToken::new();
        token.cancel();
        assert!(combined_log(&[missing], 10, 10, Some(&token)).unwrap_err().contains("cancelled"));
        assert!(combined_log(&[repo], 10, 10, Some(&token)).is_err());
    }

    #[test]
    fn iso_timezones_are_normalized() {
        assert_eq!(
            parse_iso_seconds("2026-01-01T10:00:00+08:00"),
            parse_iso_seconds("2026-01-01T02:00:00Z")
        );
        assert_eq!(
            parse_iso_seconds("2026-12-31T23:00:00-01:00"),
            parse_iso_seconds("2027-01-01T00:00:00Z")
        );
        assert_eq!(parse_iso_seconds("not a date"), None);
    }
}
