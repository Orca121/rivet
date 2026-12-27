use super::*;
use std::ops::Range;

fn viewport_start(visible: Range<usize>, loaded: Range<usize>, total: usize) -> Option<usize> {
    let end = visible.end.min(total);
    if visible.start >= end || (visible.start >= loaded.start && end <= loaded.end) {
        return None;
    }
    let spare = COMMIT_LOG_PAGE.saturating_sub(end - visible.start);
    Some(visible.start.saturating_sub(spare / 2).min(total.saturating_sub(COMMIT_LOG_PAGE)))
}

pub(super) fn load_page(
    session: &RepositorySession,
    query: &LogQuery,
    start: usize,
) -> Result<(Vec<CommitSummary>, Vec<GraphRow>), rebased_core::RepoError> {
    let commits = if query.is_empty() {
        session.log(start, COMMIT_LOG_PAGE)
    } else {
        session.log_query(start, COMMIT_LOG_PAGE, query)
    }?;
    let input: Vec<_> = commits.iter().map(|c| (c.oid.as_str(), c.parents.as_slice())).collect();
    let graph = layout_graph_lanes(&input);
    Ok((commits, graph))
}

impl LogTable {
    pub(super) fn request_viewport(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        let loaded = self.log_start..self.log_start + self.commits.len();
        let target = viewport_start(rows, loaded, self.total);
        if target == self.requested {
            return;
        }
        self.requested = target;
        if target.is_none() || self.loading {
            return;
        }
        let Some(session) = self.session.clone() else { return };
        let revision = self.revision;
        let query = self.query.clone();
        let roots = self.roots.clone();
        self.loading = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
            let Ok(Some(start)) = this.update(cx, |state, _| {
                let table = state;
                if table.revision != revision {
                    return None;
                }
                table.loading = table.requested.is_some();
                table.requested
            }) else {
                break;
            };
            let session = session.clone();
            let query = query.clone();
            let roots = roots.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    match roots {
                        Some(view) => view.page(start),
                        None => load_page(&session, &query, start).map_err(|e| e.to_string()),
                    }
                })
                .await;
            let again = this.update(cx, |state, cx| {
                let table = state;
                if table.revision != revision {
                    return false;
                }
                if table.requested != Some(start) {
                    table.loading = table.requested.is_some();
                    return table.loading;
                }
                table.loading = false;
                table.requested = None;
                match result {
                    Ok((commits, graph)) => {
                        table.author_width = log_rows::author_width(&commits);
                        table.commits = commits;
                        table.graph_rows = graph;
                        table.log_start = start;
                        let _ = table.root.update(cx, |_, cx| cx.notify());
                    }
                    Err(error) => {
                        let _ = table.root.update(cx, |root, cx| {
                            root.git.error = Some(format!("log: {error}"));
                            cx.notify();
                        });
                    }
                }
                cx.notify();
                false
            });
            if !matches!(again, Ok(true)) {
                break;
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m1_scroll_across_page_boundary_in_either_direction() {
        assert_eq!(viewport_start(1980..2000, 0..2000, 5000), None);
        assert_eq!(viewport_start(1999..2001, 0..2000, 5000), Some(1000));
        assert_eq!(viewport_start(999..1001, 1000..3000, 5000), Some(0));
        assert_eq!(viewport_start(3000..3020, 1000..3000, 3020), Some(1020));
    }

    #[test]
    #[ignore = "requires the S2 million-commit fixture"]
    fn m2_s2_check_viewport_against_git() {
        let repo = PathBuf::from(std::env::var_os("REBASED_S2").unwrap());
        let session = RepositorySession::open(&repo).unwrap();
        let total = session.commit_count_fast().unwrap();
        assert_eq!(total, 1_000_000);
        let mut panel = GitPanel::empty();
        panel.session = Some(session.clone());
        panel.log_total = total;
        let query = panel.log_query();
        panel.commits = session.log_query(0, COMMIT_LOG_PAGE, &query).unwrap();
        let across = Rows::default().select(2002, 1998, true, false);
        panel.load_commit_set(&across);
        let expected = session.log_query(1998, 5, &query).unwrap();
        use rebased_core::repo::LogTarget;
        let position = |target| session.log_position(&query, target).unwrap().unwrap();
        assert_eq!(
            position(LogTarget::Commit(expected[4].oid.clone())),
            (2002, expected[4].oid.clone())
        );
        assert_eq!(
            position(LogTarget::ChildOf(expected[4].oid.clone())),
            (2001, expected[3].oid.clone())
        );
        assert_eq!(
            panel.multi_detail.iter().map(|d| &d.summary.oid).collect::<Vec<_>>(),
            expected.iter().map(|row| &row.oid).collect::<Vec<_>>()
        );
        panel.load_commit_set(&Rows::all(total));
        assert_eq!(panel.selected_commits.len(), total);
        assert_eq!(panel.multi_detail.len(), 50);
        assert_eq!(panel.commits.len(), COMMIT_LOG_PAGE);
        let mut loaded = 0..COMMIT_LOG_PAGE;
        for visible in [1998..2003, 999980..1000000, 0..20] {
            let start = viewport_start(visible.clone(), loaded, total).unwrap();
            let (rows, graph) = load_page(&session, &LogQuery::default(), start).unwrap();
            assert_eq!(rows.len(), COMMIT_LOG_PAGE);
            assert_eq!(graph.len(), rows.len());
            loaded = start..start + rows.len();
            let expected = session.log(visible.start, visible.len()).unwrap();
            assert_eq!(&rows[visible.start - start..visible.end - start], expected.as_slice());
        }
    }

    #[test]
    fn m2_scrollbar_jump_needs_one_bounded_window() {
        assert_eq!(viewport_start(999980..1000000, 0..2000, 1000000), Some(998000));
        assert_eq!(viewport_start(0..20, 998000..1000000, 1000000), Some(0));
        assert_eq!(viewport_start(1..1, 0..0, 0), None);
        assert_eq!(viewport_start(2000..2010, 0..2000, 2000), None);
    }
}
