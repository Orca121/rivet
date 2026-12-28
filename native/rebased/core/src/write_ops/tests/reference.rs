use super::*;

#[test]
fn m5_log_reference_creation_keeps_the_selected_commit_and_repository() {
    let repos = [TempRepo::new("reference-a"), TempRepo::new("reference-b")];
    let repo = repos[1].path();
    for tmp in &repos {
        commit_path(tmp.path(), "file", "one\n", "first");
    }
    let oid = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    commit_path(repo, "file", "two\n", "second");
    let tip = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    let review = RefReview::read(repo, &oid).unwrap();
    let branch = CreateRef::Branch { checkout: false };
    for (action, name, path) in [
        (branch, "topic/early", "refs/heads/topic/early"),
        (CreateRef::Tag, "early", "refs/tags/early"),
    ] {
        review.confirm(action, name).unwrap();
        assert_eq!(git_stdout(repo, &["rev-parse", path]).unwrap(), oid);
        assert!(git_stdout_optional(repos[0].path(), &["rev-parse", "--verify", path])
            .unwrap()
            .is_none());
        assert!(RefReview::read(repo, &tip).unwrap().confirm(action, name).is_err());
        assert_eq!(git_stdout(repo, &["rev-parse", path]).unwrap(), oid);
    }
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), tip);
    assert_eq!(fs::read(repo.join("file")).unwrap(), b"two\n");
    assert!(git_stdout(repo, &["status", "--porcelain"]).unwrap().is_empty());
    review.confirm(CreateRef::Branch { checkout: true }, "from-log").unwrap();
    assert_eq!(current_branch(repo), "from-log");
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), oid);
    assert_eq!(fs::read(repo.join("file")).unwrap(), b"one\n");
}

#[test]
fn m5_log_checkout_rejects_stale_targets_invalid_names_and_conflicting_edits() {
    let tmp = TempRepo::new("reference-checkout");
    let repo = tmp.path();
    commit_path(repo, "file", "one\n", "first");
    let oid = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
    let switch = CreateRef::Branch { checkout: true };
    assert!(RefReview::read(repo, "HEAD").is_err());
    fs::create_dir(repo.join("nested")).unwrap();
    assert!(RefReview::read(&repo.join("nested"), &oid).is_err());
    let old = RefReview::read(repo, &oid).unwrap();
    raw_git(repo, &["switch", "-c", "moved"]);
    assert!(old.confirm(switch, "stale").is_err());
    commit_path(repo, "file", "two\n", "second");
    let review = RefReview::read(repo, &oid).unwrap();
    for bad in ["--force", "@{-1}", "bad..name", "HEAD", "broken.lock"] {
        assert!(review.confirm(switch, bad).is_err());
        assert!(review.confirm(CreateRef::Tag, bad).is_err());
    }
    fs::write(repo.join("file"), "local\n").unwrap();
    assert!(review.confirm(switch, "blocked").is_err());
    assert_eq!(current_branch(repo), "moved");
    assert_eq!(fs::read(repo.join("file")).unwrap(), b"local\n");
    for name in ["stale", "blocked"] {
        assert!(git_stdout_optional(repo, &["rev-parse", "--verify", &format!("refs/heads/{name}")])
            .unwrap()
            .is_none());
    }
}
