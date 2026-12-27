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
fn m5_reword_uses_the_reviewed_message_after_reordering_and_preserves_files() {
    let tmp = history();
    let repo = tmp.path();
    let original = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    let mut review = RebaseReview::read(repo, None).unwrap();
    let mut steps = plan(&review);
    let oid = &steps[1].oid;
    assert_eq!(review.message(oid).unwrap(), "second");
    assert!(review.reword(oid, " \t\n").is_err());
    assert!(review.reword(oid, "bad\0text").is_err());
    assert!(review.reword("outside", "new subject").is_err());
    let text = "修正说明\n\n#123 'quoted' $HOME `echo ignored`\nSigned-off-by: Example <a@example.invalid>";
    review.reword(oid, text).unwrap();
    assert_eq!(review.message(oid).unwrap(), text);
    steps[1].action = RebaseAction::Reword;
    steps[0].action = RebaseAction::Reword;
    assert!(review.validate(&steps).is_err());
    review.reword(&steps[0].oid, "New root").unwrap();
    steps.swap(1, 2);
    review.confirm(&steps).unwrap();
    assert_eq!(git_stdout(repo, &["log", "-1", "--format=%B"]).unwrap(), text);
    assert_eq!(
        git_stdout(repo, &["log", "--reverse", "--format=%s"]).unwrap(),
        "New root\nthird\n修正说明"
    );
    assert!(git_stdout(repo, &["diff", &original, "HEAD"]).unwrap().is_empty());
    assert!(!repo.join(".git/rebase-merge").exists());
}

#[test]
fn m5_reword_survives_conflict_and_continue_for_current_and_later_commits() {
    let tmp = history();
    let repo = tmp.path();
    commit_path(repo, "one", "changed\n", "depends on first");
    commit_path(repo, "last", "last\n", "last");
    let mut review = RebaseReview::read(repo, None).unwrap();
    let mut steps = plan(&review);
    steps[0].action = RebaseAction::Drop;
    for (i, message) in [(3, "Current #1"), (4, "Later\n\n#2")] {
        review.reword(&steps[i].oid, message).unwrap();
        steps[i].action = RebaseAction::Reword;
    }
    assert!(review.confirm(&steps).is_err());
    assert!(repo.join(".git/rebase-merge/rivet-messages").is_dir());
    raw_git(repo, &["add", "one"]);
    PendingOperation::read(repo).unwrap().unwrap().resume().unwrap();
    assert_eq!(git_stdout(repo, &["log", "-1", "--format=%B", "HEAD~1"]).unwrap(), "Current #1");
    assert_eq!(git_stdout(repo, &["log", "-1", "--format=%B"]).unwrap(), "Later\n\n#2");
    assert!(!repo.join(".git/rebase-merge").exists());
}

#[test]
fn m5_reword_abort_restores_tip_and_clears_pending_messages() {
    let tmp = history();
    let repo = tmp.path();
    commit_path(repo, "one", "changed\n", "depends on first");
    let original = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    let mut review = RebaseReview::read(repo, None).unwrap();
    let mut steps = plan(&review);
    steps[0].action = RebaseAction::Drop;
    review.reword(&steps[3].oid, "Proposed subject").unwrap();
    steps[3].action = RebaseAction::Reword;
    assert!(review.confirm(&steps).is_err());
    let op = PendingOperation::read(repo).unwrap().unwrap();
    op.review_abort().unwrap().confirm().unwrap();
    assert!(!repo.join(".git/rebase-merge").exists());
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), original);
    assert!(git_stdout(repo, &["status", "--porcelain"]).unwrap().is_empty());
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
