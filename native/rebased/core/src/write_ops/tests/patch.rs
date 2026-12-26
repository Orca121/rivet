use super::*;

#[test]
fn m5_patch_rejects_empty_invalid_and_oversized_input() {
    let tmp = TempRepo::new("patch-invalid");
    let repo = tmp.path();
    let patch = repo.join("input.patch");
    assert!(PatchReview::create(repo, &patch, Vec::new()).is_err());
    assert!(PatchReview::create(repo, &patch, vec!["../outside".into()]).is_err());
    fs::write(&patch, b"").unwrap();
    assert!(PatchReview::open(repo, &patch).is_err());
    fs::write(&patch, b"plain text").unwrap();
    assert!(PatchReview::open(repo, &patch).is_err());
    fs::File::create(&patch).unwrap().set_len(32 * 1024 * 1024 + 1).unwrap();
    assert!(PatchReview::open(repo, &patch).unwrap_err().contains("32 MiB"));
}

#[test]
fn m5_patch_round_trip_preserves_index_and_literal_selection() {
    let tmp = TempRepo::new("patch");
    let repo = tmp.path();
    let patch = repo.join("review.patch");
    let path = "中 [a].txt";
    for name in [path, "中 a.txt", "old", "data"] {
        fs::write(repo.join(name), "start\n").unwrap();
    }
    raw_git(repo, &["add", "."]);
    raw_git(repo, &["commit", "-m", "initial"]);
    fs::write(repo.join("中 a.txt"), "excluded\n").unwrap();
    fs::write(repo.join(path), "first\n").unwrap();
    raw_git(repo, &["add", "-u"]);
    fs::write(repo.join(path), "final\n").unwrap();
    fs::write(repo.join("data"), [0, 255, 0, 17]).unwrap();
    raw_git(repo, &["mv", "old", "new"]);
    let paths = [path, "data", "old", "new"].map(str::to_owned).to_vec();
    let index = git_stdout(repo, &["ls-files", "--stage"]).unwrap();
    let review = PatchReview::create(repo, &patch, paths).unwrap();
    assert!(!patch.exists());
    assert!(review.summary().contains(path));
    assert!(!review.summary().contains("中 a.txt"));
    review.confirm().unwrap();
    assert_eq!(git_stdout(repo, &["ls-files", "--stage"]).unwrap(), index);
    assert!(PatchReview::open(repo, &patch).is_err());
    raw_git(repo, &["restore", "--source=HEAD", "--staged", "--worktree", "--", "."]);
    fs::write(repo.join("中 a.txt"), "unrelated\n").unwrap();
    raw_git(repo, &["add", "-u"]);
    let index = git_stdout(repo, &["ls-files", "--stage"]).unwrap();
    let restore = PatchReview::open(repo, &patch).unwrap();
    assert_eq!(review.summary(), restore.summary());
    assert!(repo.join("old").exists());
    restore.confirm().unwrap();
    assert_eq!(fs::read(repo.join(path)).unwrap(), b"final\n");
    assert_eq!(fs::read(repo.join("data")).unwrap(), [0, 255, 0, 17]);
    assert_eq!(fs::read(repo.join("中 a.txt")).unwrap(), b"unrelated\n");
    assert!(!repo.join("old").exists());
    assert_eq!(fs::read(repo.join("new")).unwrap(), b"start\n");
    assert_eq!(git_stdout(repo, &["ls-files", "--stage"]).unwrap(), index);
}

#[test]
fn m5_patch_rejects_stale_reviews_and_never_overwrites_files() {
    let tmp = TempRepo::new("patch-stale");
    let repo = tmp.path();
    let patch = repo.join("change.patch");
    commit_path(repo, "a", "one\n", "first");
    commit_path(repo, "b", "one\n", "second");
    let a = repo.join("a");
    let b = repo.join("b");
    fs::write(&a, "two\n").unwrap();
    fs::write(&b, "two\n").unwrap();
    let review = PatchReview::create(repo, &patch, vec!["a".into(), "b".into()]).unwrap();
    fs::write(&a, "three\n").unwrap();
    assert!(review.confirm().is_err());
    assert!(!patch.exists());
    fs::write(&a, "two\n").unwrap();
    fs::write(&patch, "existing").unwrap();
    assert!(review.confirm().is_err());
    assert_eq!(fs::read(&patch).unwrap(), b"existing");
    fs::remove_file(&patch).unwrap();
    review.confirm().unwrap();
    raw_git(repo, &["restore", "."]);
    let restore = PatchReview::open(repo, &patch).unwrap();
    let saved = fs::read(&patch).unwrap();
    fs::write(&patch, b"invalid").unwrap();
    assert!(restore.confirm().is_err());
    assert_eq!(fs::read(&a).unwrap(), b"one\n");
    fs::write(&patch, saved).unwrap();
    fs::write(&b, "other edits\n").unwrap();
    assert!(restore.confirm().is_err());
    assert_eq!(fs::read(&a).unwrap(), b"one\n");
    assert_eq!(fs::read(&b).unwrap(), b"other edits\n");
}
