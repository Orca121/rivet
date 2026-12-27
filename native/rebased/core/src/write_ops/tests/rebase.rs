use super::*;

fn plan(review: &RebaseReview) -> Vec<RebaseStep> {
    review
        .commits()
        .iter()
        .map(|c| RebaseStep {
            action: RebaseAction::Pick,
            oid: c.oid.clone(),
        })
        .collect()
}

fn history() -> TempRepo {
    let tmp = TempRepo::new("review-rebase");
    commit_path(tmp.path(), "one", "one\n", "first");
    commit_path(tmp.path(), "two", "two\n", "second");
    commit_path(tmp.path(), "three", "three\n", "third");
    tmp
}

#[test]
fn m5_rebase_from_log_includes_the_selected_commit_beyond_twenty() {
    let tmp = history();
    let repo = tmp.path();
    let start = git_stdout(repo, &["rev-parse", "HEAD~1"]).unwrap();
    for n in 0..21 {
        raw_git(repo, &["commit", "--allow-empty", "-m", &format!("empty {n}")]);
    }
    let mut recent = RebaseReview::read(repo, None).unwrap();
    assert_eq!(recent.commits().len(), 20);
    assert_eq!(recent.prepend_earlier().unwrap(), 4);
    assert!(recent.base().is_none());
    assert!(recent.prepend_earlier().is_err());
    let review = RebaseReview::read(repo, Some(&start)).unwrap();
    assert_eq!(&recent.commits()[1..], review.commits());
    assert_eq!(review.commits().len(), 23);
    assert_eq!(review.commits()[0].oid, start);
    let mut steps = plan(&review);
    steps[0].action = RebaseAction::Drop;
    review.confirm(&steps).unwrap();
    assert_eq!(git_stdout(repo, &["rev-list", "--count", "HEAD"]).unwrap(), "23");
    assert!(!repo.join("two").exists());
    assert!(repo.join("three").exists());
}

#[test]
fn m5_rebase_supports_root_and_rejects_incomplete_and_invalid_plans() {
    let tmp = history();
    let repo = tmp.path();
    let review = RebaseReview::read(repo, None).unwrap();
    assert!(review.base().is_none());
    let mut steps = plan(&review);
    assert!(review.validate(&steps[1..]).is_err());
    steps[0].action = RebaseAction::Drop;
    steps[1].action = RebaseAction::Fixup;
    assert!(review.validate(&steps).is_err());
    steps[1].action = RebaseAction::Pick;
    steps[2].action = RebaseAction::Squash;
    let mut duplicate = steps.clone();
    duplicate[2] = steps[1].clone();
    assert!(review.validate(&duplicate).is_err());
    review.confirm(&steps).unwrap();
    assert_eq!(git_stdout(repo, &["rev-list", "--count", "HEAD"]).unwrap(), "1");
    assert!(!repo.join("one").exists());
    assert!(repo.join("two").exists() && repo.join("three").exists());
}

#[test]
fn m5_rebase_rechecks_tip_branch_index_and_local_edits() {
    let tmp = history();
    let repo = tmp.path();
    let branch = current_branch(repo);
    for case in ["branch", "tip", "file", "index"] {
        let review = RebaseReview::read(repo, None).unwrap();
        let mut steps = plan(&review);
        steps[1].action = RebaseAction::Drop;
        match case {
            "branch" => raw_git(repo, &["switch", "-c", "other"]),
            "tip" => raw_git(repo, &["commit", "--allow-empty", "-m", "later"]),
            "file" | "index" => {
                fs::write(repo.join("two"), case).unwrap();
                if case == "index" {
                    raw_git(repo, &["add", "two"]);
                }
            }
            _ => unreachable!(),
        }
        let tip = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
        let status = git_stdout(repo, &["status", "--porcelain"]).unwrap();
        assert!(review.confirm(&steps).is_err());
        assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), tip);
        assert_eq!(git_stdout(repo, &["status", "--porcelain"]).unwrap(), status);
        assert!(PendingOperation::read(repo).unwrap().is_none());
        raw_git(repo, &["switch", &branch]);
        raw_git(repo, &["restore", "--staged", "--worktree", "two"]);
    }
}

#[test]
fn m5_rebase_blocks_merges_foreign_commits_and_untracked_collisions() {
    let tmp = history();
    let repo = tmp.path();
    let branch = current_branch(repo);
    raw_git(repo, &["switch", "-c", "other", "HEAD~1"]);
    commit_path(repo, "topic", "topic\n", "topic");
    let topic = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    raw_git(repo, &["switch", &branch]);
    assert!(RebaseReview::read(repo, Some(&topic)).is_err());
    raw_git(repo, &["merge", "--no-edit", "other"]);
    assert!(RebaseReview::read(repo, Some(&topic)).is_err());
    assert!(RebaseReview::read(repo, None).is_err());
    raw_git(repo, &["rm", "two"]);
    raw_git(repo, &["commit", "-m", "delete"]);
    let review = RebaseReview::read(repo, None).unwrap();
    assert_eq!(review.commits().len(), 1);
    fs::write(repo.join("two"), "local").unwrap();
    let steps = plan(&review);
    assert!(review.confirm(&steps).unwrap_err().contains("untracked"));
    assert_eq!(fs::read(repo.join("two")).unwrap(), b"local");
}

#[test]
fn m5_rebase_conflict_leaves_a_recoverable_operation() {
    let tmp = history();
    let repo = tmp.path();
    commit_path(repo, "one", "replacement\n", "edit first");
    let head = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    let review = RebaseReview::read(repo, None).unwrap();
    let mut steps = plan(&review);
    steps[0].action = RebaseAction::Drop;
    assert!(review.confirm(&steps).is_err());
    assert_eq!(PendingOperation::read(repo).unwrap().unwrap().kind, OperationKind::Rebase);
    assert!(RebaseReview::read(repo, None).is_err());
    raw_git(repo, &["rebase", "--abort"]);
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), head);
    assert!(PendingOperation::read(repo).unwrap().is_none());
}
