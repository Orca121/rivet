use std::collections::{HashMap, HashSet};

use super::{px, CommitSummary, GitPanel, LogTable, Rows, COMMIT_LOG_PAGE};

#[cfg(test)]
fn select(previous: &[usize], anchor: usize, target: usize, range: bool, toggle: bool) -> Vec<usize> {
    previous
        .iter()
        .copied()
        .collect::<Rows>()
        .select(anchor, target, range, toggle)
        .iter()
        .collect()
}

#[derive(Default)]
pub(super) struct Selection {
    root: Option<std::path::PathBuf>,
    commits: Vec<String>,
    spanning: Option<(Rows, usize, Option<usize>, Option<usize>)>,
    active: Option<String>,
    anchor: Option<String>,
}

impl Selection {
    pub(super) fn capture(panel: &GitPanel) -> Self {
        let oid = |index: usize| panel.commits.get(index.checked_sub(panel.log_start)?).map(|c| c.oid.clone());
        Self {
            root: panel.selected_root().map(|root| root.repo.clone()),
            commits: panel
                .selected_commits
                .in_page(panel.log_start, panel.commits.len())
                .filter_map(oid)
                .collect(),
            spanning: (panel.selected_commits.first().is_some_and(|i| i < panel.log_start)
                || panel
                    .selected_commits
                    .last()
                    .is_some_and(|i| i >= panel.log_start + panel.commits.len()))
            .then(|| (panel.selected_commits.clone(), panel.log_total, panel.selected, panel.log_anchor)),
            active: panel.selected.and_then(oid),
            anchor: panel.log_anchor.and_then(oid),
        }
    }

    pub(super) fn restore(self, panel: &mut GitPanel) {
        let mut indices = Vec::new();
        let mut active = None;
        let mut anchor = None;
        if !self.commits.is_empty() {
            let rows: HashMap<_, _> = panel
                .commits
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    panel
                        .multi
                        .as_ref()
                        .is_none_or(|h| h.view.at(panel.log_start + *i).map(|r| &r.repo) == self.root.as_ref())
                })
                .map(|(i, c)| (c.oid.as_str(), panel.log_start + i))
                .collect();
            indices.extend(self.commits.iter().filter_map(|oid| rows.get(oid.as_str()).copied()));
            indices.sort_unstable();
            active = self.active.as_deref().and_then(|oid| rows.get(oid).copied());
            anchor = self.anchor.as_deref().and_then(|oid| rows.get(oid).copied());
        }
        if let Some((old, total, previous, previous_anchor)) = self.spanning.filter(|_| panel.multi.is_none()) {
            let delta = active
                .zip(previous)
                .map(|(now, before)| now as isize - before as isize)
                .unwrap_or(panel.log_total as isize - total as isize);
            let rows = old.shifted(delta, panel.log_total);
            if !rows.is_empty() {
                let reposition = |row: usize| row.saturating_add_signed(delta);
                panel.load_commit_set(&rows);
                panel.selected = active
                    .or_else(|| previous.map(reposition))
                    .filter(|i| rows.contains(*i))
                    .or_else(|| rows.first());
                panel.log_anchor = anchor
                    .or_else(|| previous_anchor.map(reposition))
                    .filter(|i| *i < panel.log_total)
                    .or(panel.selected);
                return;
            }
        }
        if indices.is_empty() && panel.multi.is_none() && !panel.commits.is_empty() {
            indices.push(panel.log_start);
        }
        panel.load_commit_set(&indices.iter().copied().collect());
        panel.selected = active.or_else(|| indices.last().copied());
        panel.log_anchor = anchor.or(panel.selected);
    }
}

pub(super) fn page_start(panel: &GitPanel, total: usize) -> usize {
    let shift = total as isize - panel.log_total as isize;
    let last = panel.selected_commits.last().or(panel.selected);
    if panel.log_start == 0 && last.is_none_or(|row| row.saturating_add_signed(shift) < COMMIT_LOG_PAGE) {
        return 0;
    }
    panel.log_start.saturating_add_signed(shift).min(total.saturating_sub(1))
}

pub(super) fn restore_scroll(table: &LogTable, panel: &GitPanel) {
    let scroll = table.vertical_scroll_handle.0.borrow();
    let old = &table.commits;
    let Some(size) = scroll.last_item_size.filter(|_| !old.is_empty()) else {
        return;
    };
    let height = size.contents.height / table.total.max(1) as f32;
    let mut offset = scroll.base_handle.offset();
    if height <= px(0.) || offset.y >= px(0.) {
        return;
    }
    let rows = panel
        .selected_commits
        .in_page(panel.log_start, panel.commits.len())
        .map(|index| index - panel.log_start);
    let start = table.log_start;
    let shift = if start == panel.log_start {
        scroll_shift(
            old,
            &panel.commits,
            table
                .roots
                .as_ref()
                .zip(panel.multi.as_ref())
                .map(|(a, b)| (&a.indices[start..], &b.view.indices[start..])),
            rows,
            -offset.y / height - start as f32,
            size.item.height / height,
        )
    } else if panel.multi.is_some() {
        0.0
    } else {
        panel.log_total as f32 - table.total as f32
    };
    offset.y = (offset.y - height * shift).min(px(0.));
    scroll.base_handle.set_offset(offset);
}

fn scroll_shift(
    old: &[CommitSummary],
    new: &[CommitSummary],
    roots: Option<(&[usize], &[usize])>,
    selected: impl Iterator<Item = usize>,
    top: f32,
    height: f32,
) -> f32 {
    if top < 1.0 || new.is_empty() {
        return 0.0;
    }
    let first = top.floor() as usize;
    let before = |row: usize| (roots.map(|(a, _)| a[row]), old[row].oid.as_str());
    let after = |row: usize| (roots.map(|(_, b)| b[row]), new[row].oid.as_str());
    let selected: HashSet<_> = selected.filter(|&row| row < new.len()).map(after).collect();
    let visible_selection = (first..old.len().min((top + height).ceil() as usize)).find(|&row| selected.contains(&before(row)));
    for row in visible_selection.into_iter().chain(std::iter::once(first)) {
        if row < old.len() {
            if let Some(next) = (0..new.len()).find(|&index| after(index) == before(row)) {
                return next as f32 - row as f32;
            }
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_fixture, fixture_commit, fixture_git, RepositorySession};
    use std::path::PathBuf;

    struct TempRepo(PathBuf);

    #[test]
    fn modifier_clicks_toggle_extend_and_add_ranges() {
        assert_eq!(select(&[1, 4], 4, 2, false, true), [1, 2, 4]);
        assert_eq!(select(&[1, 2, 4], 4, 2, false, true), [1, 4]);
        assert!(select(&[2], 2, 2, false, true).is_empty());
        assert_eq!(select(&[1, 4], 4, 2, true, false), [2, 3, 4]);
        assert_eq!(select(&[1, 4], 4, 2, true, true), [1, 2, 3, 4]);
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> (TempRepo, GitPanel) {
        let repo = TempRepo(create_fixture().unwrap());
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&repo.0).unwrap());
        panel.refresh();
        assert_eq!(panel.log_total, 3, "{:?}", panel.error);
        (repo, panel)
    }

    #[test]
    fn m1_unselected_editor_does_not_run_the_diff_driver_before_a_selection() {
        use crate::{LogLoad, Surface};
        let repo = TempRepo(create_fixture().unwrap());
        let driver = repo.0.join(".git/diff-requested");
        std::fs::write(repo.0.join(".gitattributes"), "notes.txt diff=rivet-test\n").unwrap();
        fixture_commit(&repo.0, "New head with a diff driver").unwrap();
        fixture_git(
            &repo.0,
            &["config", "diff.rivet-test.command", "printf invoked > .git/diff-requested"],
        )
        .unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&repo.0).unwrap());
        for surface in [Surface::Status, Surface::Settings, Surface::Project] {
            panel.refresh_log(LogLoad::on_open(true, surface));
            assert_eq!(panel.commits.len(), 4);
            assert!(panel.detail.is_none() && panel.selected.is_none() && panel.diff.is_empty());
            assert!(!driver.exists());
        }
        panel.refresh_log(LogLoad::on_open(true, Surface::CommitLog));
        assert_eq!(panel.selected, Some(0));
        assert!(panel.detail.is_some());
        assert!(driver.is_file(), "{:?}", panel.error);
        assert!(LogLoad::on_open(false, Surface::Status) == LogLoad::SelectFirst);
    }

    #[test]
    fn m1_editor_log_stays_blank_until_selection_then_tracks_the_commit() {
        let (repo, mut panel) = fixture();
        panel.clear_commit_selection();
        fixture_commit(&repo.0, "New head").unwrap();
        panel.refresh();
        assert_eq!(panel.log_total, 4);
        assert!(panel.selected.is_none() && panel.log_anchor.is_none());
        assert!(panel.selected_commits.is_empty());
        assert!(panel.detail.is_none() && panel.multi_detail.is_empty());
        assert!(panel.diff.is_empty() && panel.diff_page.is_none());
        panel.load_commit(1);
        let oid = panel.detail.as_ref().unwrap().summary.oid.clone();
        panel.refresh();
        assert_eq!(panel.selected, Some(1));
        assert_eq!(panel.detail.unwrap().summary.oid, oid);
    }

    #[test]
    fn refresh_preserves_selection_and_reverse_range_anchor_after_insert() {
        let (repo, mut panel) = fixture();
        panel.load_commit_set(&[0, 1].into_iter().collect());
        panel.selected = Some(0);
        panel.log_anchor = Some(1);
        let before = panel.commits.clone();
        fixture_commit(&repo.0, "New head").unwrap();
        panel.refresh();
        assert_eq!(panel.selected_commits.iter().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(panel.selected, Some(1));
        assert_eq!(panel.log_anchor, Some(2));
        assert_eq!(panel.multi_detail[0].summary.oid, before[0].oid);
        assert_eq!(panel.multi_detail[1].summary.oid, before[1].oid);
    }

    #[test]
    fn refresh_counts_only_matching_commits_and_clears_empty_results() {
        let (repo, mut panel) = fixture();
        panel.apply_log_filter("Extend notes");
        let selected = panel.selected_commit_oid().unwrap();
        fixture_commit(&repo.0, "Unrelated").unwrap();
        panel.refresh();
        assert_eq!(panel.log_total, 1);
        assert_eq!(panel.selected_commit_oid(), Some(selected));
        panel.apply_log_filter("no-such-subject");
        panel.refresh();
        assert_eq!(panel.log_total, 0);
        assert!(panel.selected_commits.is_empty());
        assert!(panel.selected.is_none() && panel.log_anchor.is_none());
        assert!(panel.detail.is_none() && panel.multi_detail.is_empty());
        assert!(panel.diff.is_empty() && panel.diff_page.is_none());
        panel.clear_log_filter();
        assert_eq!(panel.log_total, 4);
        assert_eq!(panel.selected, Some(0));
    }

    #[test]
    fn amend_invalidates_table_and_replaces_missing_selection() {
        let (repo, mut panel) = fixture();
        let old = panel.selected_commit_oid().unwrap();
        let revision = panel.log_revision;
        fixture_git(
            &repo.0,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--amend",
                "-m",
                "Changed",
            ],
        )
        .unwrap();
        panel.refresh();
        assert_eq!(panel.log_total, 3);
        assert_ne!(panel.log_revision, revision);
        assert_ne!(panel.selected_commit_oid(), Some(old));
        assert_eq!(panel.detail.unwrap().summary.subject, "Changed");
    }

    #[test]
    fn m2_spanning_selection_restores_after_prepend_with_an_off_page_anchor() {
        let (repo, mut panel) = fixture();
        let before = panel.commits.clone();
        panel.commits.truncate(1);
        panel.load_commit_set(&Rows::all(3));
        panel.selected = Some(0);
        panel.log_anchor = Some(2);
        assert_eq!(panel.multi_detail.len(), 3);
        fixture_commit(&repo.0, "New head").unwrap();
        panel.refresh();
        assert_eq!(panel.selected_commits.iter().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!((panel.selected, panel.log_anchor), (Some(1), Some(3)));
        assert_eq!(
            panel.multi_detail.iter().map(|d| &d.summary.oid).collect::<Vec<_>>(),
            before.iter().map(|row| &row.oid).collect::<Vec<_>>()
        );
    }

    #[test]
    fn refresh_follows_page_boundary_after_prepend() {
        let mut panel = GitPanel::empty();
        panel.log_total = COMMIT_LOG_PAGE * 2;
        panel.selected = Some(COMMIT_LOG_PAGE - 1);
        assert_eq!(page_start(&panel, panel.log_total + 1), 1);
        panel.selected_commits = [COMMIT_LOG_PAGE - 2, COMMIT_LOG_PAGE - 1].into_iter().collect();
        panel.selected = Some(COMMIT_LOG_PAGE - 2);
        assert_eq!(page_start(&panel, panel.log_total + 1), 1);
        panel.selected_commits.clear();
        panel.log_start = COMMIT_LOG_PAGE;
        panel.selected = Some(COMMIT_LOG_PAGE + 3);
        assert_eq!(page_start(&panel, panel.log_total + 1), COMMIT_LOG_PAGE + 1);
        assert_eq!(page_start(&panel, 0), 0);
    }

    #[test]
    fn viewport_follows_visible_selection_then_first_visible_commit() {
        let (_, panel) = fixture();
        let old = &panel.commits;
        let mut new = old.clone();
        new.swap(1, 2);
        assert_eq!(scroll_shift(old, &new, None, [1].into_iter(), 1.25, 2.0), -1.0);
        assert_eq!(scroll_shift(old, &new, None, [0].into_iter(), 1.25, 2.0), 1.0);
        assert_eq!(scroll_shift(old, &new, None, [1].into_iter(), 0.0, 3.0), 0.0);
        let same = vec![old[0].clone(); 3];
        let roots = Some(([0, 1, 2].as_slice(), [2, 0, 1].as_slice()));
        assert_eq!(scroll_shift(&same, &same, roots, [2].into_iter(), 1.25, 2.0), 1.0);
    }
}
