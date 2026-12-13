use super::*;
use rebased_core::write_ops::{amend_commit, amend_source, push_reviewed};

pub(super) fn label(key: &'static str) -> &'static str {
    include_str!("../assets/commit.properties")
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
        .unwrap_or(key)
}

pub(super) struct Amendment {
    oid: String,
    original: String,
    draft: String,
}

pub(super) struct PushReview {
    repo: PathBuf,
    oid: String,
    branch: String,
    targets: Vec<(String, Vec<String>)>,
    selected: usize,
}

fn targets(repo: &Path) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut remotes = BTreeMap::new();
    for remote in list_remotes(repo)?.into_iter().filter(|remote| remote.direction == "push") {
        remotes.entry(remote.name).or_insert_with(Vec::new).push(remote.url);
    }
    Ok(remotes.into_iter().collect())
}

impl PushReview {
    fn new(panel: &GitPanel, oid: String) -> Result<Self, String> {
        let branch = panel
            .branches
            .iter()
            .find(|branch| branch.current && branch.oid == oid)
            .ok_or_else(|| label("push.detached").to_string())?;
        let targets = targets(&panel.repo_path)?;
        if targets.is_empty() {
            return Err(label("push.none").into());
        }
        let selected = targets.iter().position(|(name, _)| name == "origin").unwrap_or(0);
        Ok(Self {
            repo: panel.repo_path.clone(),
            oid,
            branch: branch.name.clone(),
            targets,
            selected,
        })
    }

    fn confirm(self) -> String {
        let target = &self.targets[self.selected];
        if !targets(&self.repo).is_ok_and(|remotes| remotes.contains(target)) {
            return label("push.changed").into();
        }
        match push_reviewed(&self.repo, &target.0, &self.branch, &self.oid) {
            Ok(result) => format!("{} {}/{}", label("push.done"), result.remote, result.branch),
            Err(_) => label("push.failed").into(),
        }
    }
}

impl GitPanel {
    pub(super) fn toggle_amend(&mut self) {
        if let Some(amend) = self.amend.take() {
            if self.write_message == amend.original {
                self.write_message = amend.draft;
            }
            return;
        }
        match amend_source(&self.repo_path) {
            Ok((oid, original)) => {
                let draft = std::mem::replace(&mut self.write_message, original.clone());
                self.amend = Some(Amendment { oid, original, draft });
            }
            Err(error) => self.last_write_note = Some(error),
        }
    }

    pub(super) fn submit_index(&mut self, review_push: bool) {
        let Some(session) = self.session.clone() else { return };
        if self.push_review.is_some() || self.push_running {
            return;
        }
        self.snapshot_local("pre-commit");
        let result = match &self.amend {
            Some(amend) => amend_commit(&self.repo_path, &self.write_message, &amend.oid),
            None => session.create_commit(&self.write_message).map_err(|error| error.to_string()),
        };
        match result {
            Ok(result) => {
                self.write_message.clear();
                self.amend = None;
                self.load_branches();
                self.last_write_note = Some(format!("commit {}", result.short_oid));
                if review_push {
                    match PushReview::new(self, result.oid) {
                        Ok(review) => self.push_review = Some(review),
                        Err(note) => self.last_write_note = Some(note),
                    }
                }
            }
            Err(error) => self.last_write_note = Some(format!("commit: {error}")),
        }
        self.refresh();
    }
}

impl RootView {
    pub(super) fn push_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = div().flex().flex_col().px_2().pb_2().gap_1().text_xs();
        if let Some(review) = &self.git.push_review {
            let remote = &review.targets[review.selected].0;
            let target = format!("{} → {}/{}", &review.oid[..8], remote, review.branch);
            bar = bar
                .child(ui::button("push-target", target, false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(review) = &mut this.git.push_review {
                        review.selected = (review.selected + 1) % review.targets.len();
                        cx.notify();
                    }
                })))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            ui::button("push-confirm", label("push.action"), true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_push(cx))),
                        )
                        .child(
                            ui::button("push-cancel", label("push.cancel"), false).on_click(cx.listener(|this, _, _, cx| {
                                this.git.push_review = None;
                                cx.notify();
                            })),
                        ),
                );
        } else if self.git.push_running {
            bar = bar.child(label("push.working"));
        } else if let Some(note) = &self.git.last_write_note {
            bar = bar.child(div().truncate().child(note.lines().next().unwrap_or_default().to_string()));
        }
        bar
    }

    fn confirm_push(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.git.push_review.take() else { return };
        let path = review.repo.clone();
        self.git.push_running = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let note = cx.background_executor().spawn(async move { review.confirm() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.git.repo_path == path {
                    this.git.push_running = false;
                    this.git.last_write_note = Some(note);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> GitPanel {
        let dir = create_fixture().unwrap();
        fixture_git(&dir, &["config", "user.name", "Fixture"]).unwrap();
        fixture_git(&dir, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&dir).unwrap());
        panel.repo_path = dir;
        panel
    }

    #[test]
    fn m3_cancel_amend_restores_draft_and_failed_commit_never_prepares_push() {
        let mut panel = fixture();
        panel.write_message = "draft".into();
        panel.toggle_amend();
        assert_eq!(panel.write_message, "Add a third line");
        panel.toggle_amend();
        assert_eq!(panel.write_message, "draft");
        panel.submit_index(true);
        assert_eq!(panel.write_message, "draft");
        assert!(panel.push_review.is_none());
        assert_eq!(panel.session.as_ref().unwrap().commit_count().unwrap(), 3);
        std::fs::remove_dir_all(panel.repo_path).unwrap();
    }

    #[test]
    fn m3_commit_and_push_waits_for_review_and_rechecks_destination() {
        let mut panel = fixture();
        let dir = panel.repo_path.clone();
        let remote = dir.join("origin.git");
        fixture_git(&dir, &["init", "--bare", remote.to_str().unwrap()]).unwrap();
        fixture_git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
        fixture_git(&dir, &["add", "notes.txt"]).unwrap();
        panel.write_message = "fourth line".into();
        panel.submit_index(true);
        assert!(panel.write_message.is_empty(), "{:?}", panel.last_write_note);
        let review = panel.push_review.take().unwrap();
        let destination = RepositorySession::open(&remote).unwrap();
        assert!(destination.branches().unwrap().is_empty());
        fixture_git(&dir, &["remote", "set-url", "origin", "changed.git"]).unwrap();
        assert_eq!(review.confirm(), label("push.changed"));
        assert!(destination.branches().unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
