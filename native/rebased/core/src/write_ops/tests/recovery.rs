use super::*;

fn commit(repo: &Path, text: &str) {
    fs::write(repo.join("note.txt"), format!("{text}\n")).unwrap();
    raw_git(repo, &["add", "note.txt"]);
    raw_git(repo, &["commit", "-m", text]);
}

fn conflict(label: &str, args: &[&str]) -> TempRepo {
    let fixture = TempRepo::new(label);
    let repo = fixture.path();
    raw_git(repo, &["config", "commit.gpgSign", "false"]);
    raw_git(repo, &["config", "rerere.enabled", "false"]);
    raw_git(repo, &["switch", "-c", "topic"]);
    commit(repo, "root");
    commit(repo, "base");
    raw_git(repo, &["switch", "-c", "incoming"]);
    commit(repo, "upstream");
    raw_git(repo, &["switch", "topic"]);
    commit(repo, "local");
    assert!(PendingOperation::read(repo).unwrap().is_none());
    let output = run_git(repo, args).unwrap();
    assert!(!output.status.success());
    assert_eq!(
        conflicted_paths(repo).unwrap(),
        ["note.txt"],
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture
}

#[test]
fn m5_recovery_continues_rebase_merge_cherry_pick_and_revert_only_after_staging() {
    use OperationKind::*;
    for (kind, args) in [
        (Rebase, vec!["rebase", "incoming"]),
        (Rebase, vec!["rebase", "--apply", "incoming"]),
        (Merge, vec!["merge", "--no-edit", "incoming"]),
        (CherryPick, vec!["cherry-pick", "incoming"]),
        (Revert, vec!["revert", "--no-edit", "HEAD^"]),
    ] {
        let fixture = conflict("m5_resume", &args);
        let repo = fixture.path();
        let pending = PendingOperation::read(repo).unwrap().expect("missing operation");
        assert_eq!(pending.kind, kind);
        assert_eq!(pending.branch.as_deref(), Some("topic"));
        if kind == Rebase {
            assert_eq!(pending.progress, Some((1, 1)));
        }
        assert!(pending.resume().is_err());
        fs::write(repo.join("note.txt"), "combined\n").unwrap();
        assert!(pending.resume().is_err());
        raw_git(repo, &["add", "note.txt"]);
        pending.resume().unwrap();
        assert!(PendingOperation::read(repo).unwrap().is_none());
        assert_eq!(git_stdout(repo, &["branch", "--show-current"]).unwrap(), "topic");
        assert_eq!(git_stdout(repo, &["show", "HEAD:note.txt"]).unwrap(), "combined");
        assert_eq!(git_stdout(repo, &["status", "--porcelain"]).unwrap(), "");
        let parents = git_stdout(repo, &["show", "-s", "--format=%P"]).unwrap();
        assert_eq!(parents.split_whitespace().count(), if kind == Merge { 2 } else { 1 });
        assert!(pending.resume().is_err());
    }
}

#[test]
fn m5_recovery_abort_preserves_untracked_files_and_rejects_late_edits_and_staging() {
    let fixture = conflict("m5_abort", &["rebase", "incoming"]);
    let repo = fixture.path();
    let before = git_stdout(repo, &["rev-parse", "topic"]).unwrap();
    let op = PendingOperation::read(repo).unwrap().unwrap();
    let review = op.review_abort().unwrap();
    fs::write(repo.join("note.txt"), "new work\n").unwrap();
    assert!(review.confirm().is_err());
    assert_eq!(fs::read_to_string(repo.join("note.txt")).unwrap(), "new work\n");
    let review = op.review_abort().unwrap();
    raw_git(repo, &["add", "note.txt"]);
    assert!(review.confirm().is_err());
    let review = op.review_abort().unwrap();
    fs::write(repo.join("untracked"), "keep").unwrap();
    review.confirm().unwrap();
    assert!(PendingOperation::read(repo).unwrap().is_none());
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_eq!(git_stdout(repo, &["branch", "--show-current"]).unwrap(), "topic");
    assert_eq!(fs::read_to_string(repo.join("note.txt")).unwrap(), "local\n");
    assert_eq!(fs::read_to_string(repo.join("untracked")).unwrap(), "keep");
    assert!(op.review_abort().is_err());
}

#[test]
fn m5_recovery_stale_operation_cannot_abort_a_different_conflict_or_git_am() {
    let fixture = conflict("m5_abort_stale", &["merge", "--no-edit", "incoming"]);
    let repo = fixture.path();
    let pending = PendingOperation::read(repo).unwrap().unwrap();
    let review = pending.review_abort().unwrap();
    git_ok(repo, &["merge", "--abort"]).unwrap();
    assert!(!run_git(repo, &["cherry-pick", "incoming"]).unwrap().status.success());
    assert!(review.confirm().is_err());
    let next = PendingOperation::read(repo).unwrap().unwrap();
    assert_eq!(next.kind, OperationKind::CherryPick);
    next.review_abort().unwrap().confirm().unwrap();
    let dir = repo.join(".git/rebase-apply");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("applying"), "").unwrap();
    assert!(PendingOperation::read(repo).unwrap().is_none());
}
