use super::*;

fn fixture() -> (TempRepo, String, String) {
    let tmp = TempRepo::new("reset");
    let root = tmp.path();
    commit_path(root, "shared", "base\n", "shared");
    commit_path(root, "move", "one\n", "one");
    let one = git_stdout(root, &["rev-parse", "HEAD"]).unwrap();
    commit_path(root, "move", "two\n", "two");
    let two = git_stdout(root, &["rev-parse", "HEAD"]).unwrap();
    (tmp, one, two)
}

#[test]
fn m5_reset_modes_preserve_the_expected_index_and_worktree() {
    for mode in ResetMode::ALL {
        let (tmp, one, two) = fixture();
        let root = tmp.path();
        let branch = current_branch(root);
        fs::write(root.join("shared"), "staged\n").unwrap();
        raw_git(root, &["add", "shared"]);
        fs::write(root.join("shared"), "local\n").unwrap();
        fs::write(root.join("extra"), "outside\n").unwrap();
        let review = ResetReview::read(root, &one).unwrap();
        assert_eq!(review.source(), branch);
        assert_eq!(review.counts(), (1, 1));
        assert_eq!(git_stdout(root, &["rev-parse", "HEAD"]).unwrap(), two);
        review.confirm(mode).unwrap();
        assert_eq!(git_stdout(root, &["rev-parse", "HEAD"]).unwrap(), one);
        assert_eq!(git_stdout(root, &["rev-parse", "ORIG_HEAD"]).unwrap(), two);
        assert_eq!(current_branch(root), branch);
        let soft = mode == ResetMode::Soft;
        let updates = matches!(mode, ResetMode::Hard | ResetMode::Keep);
        assert_eq!(git_stdout(root, &["show", ":move"]).unwrap(), if soft { "two" } else { "one" });
        assert_eq!(
            git_stdout(root, &["show", ":shared"]).unwrap(),
            if soft { "staged" } else { "base" }
        );
        assert_eq!(
            fs::read_to_string(root.join("move")).unwrap(),
            if updates { "one\n" } else { "two\n" }
        );
        assert_eq!(
            fs::read_to_string(root.join("shared")).unwrap(),
            if mode == ResetMode::Hard { "base\n" } else { "local\n" }
        );
        assert_eq!(fs::read(root.join("extra")).unwrap(), b"outside\n");
    }
}

#[test]
fn m5_reset_rejects_stale_files_index_branch_and_active_operations() {
    let (tmp, one, two) = fixture();
    let root = tmp.path();
    let file = root.join("move");
    assert!(ResetReview::read(root, "HEAD~1").is_err());
    let review = ResetReview::read(root, &one).unwrap();
    fs::write(&file, "late edits\n").unwrap();
    assert!(review.confirm(ResetMode::Hard).is_err());
    let review = ResetReview::read(root, &one).unwrap();
    raw_git(root, &["add", "move"]);
    assert!(review.confirm(ResetMode::Mixed).is_err());
    let review = ResetReview::read(root, &one).unwrap();
    raw_git(root, &["switch", "-c", "other"]);
    assert!(review.confirm(ResetMode::Soft).is_err());
    let review = ResetReview::read(root, &one).unwrap();
    fs::write(root.join(".git/MERGE_HEAD"), &one).unwrap();
    assert!(review.confirm(ResetMode::Hard).is_err());
    assert_eq!(fs::read(file).unwrap(), b"late edits\n");
    assert_eq!(git_stdout(root, &["show", ":move"]).unwrap(), "late edits");
    assert_eq!(git_stdout(root, &["rev-parse", "HEAD"]).unwrap(), two);
}

#[test]
fn m5_reset_keep_blocks_overlapping_work_and_detached_reset_keeps_branch_tip() {
    let (tmp, one, two) = fixture();
    let root = tmp.path();
    let branch = current_branch(root);
    raw_git(root, &["switch", "--detach"]);
    fs::write(root.join("move"), "local\n").unwrap();
    let review = ResetReview::read(root, &one).unwrap();
    assert!(review.source().starts_with("HEAD ("));
    assert!(review.confirm(ResetMode::Keep).is_err());
    assert_eq!(git_stdout(root, &["rev-parse", "HEAD"]).unwrap(), two);
    ResetReview::read(root, &one).unwrap().confirm(ResetMode::Mixed).unwrap();
    assert_eq!(git_stdout(root, &["rev-parse", &branch]).unwrap(), two);
    assert_eq!(git_stdout(root, &["rev-parse", "HEAD"]).unwrap(), one);
    assert_eq!(fs::read(root.join("move")).unwrap(), b"local\n");
}

#[test]
fn m5_reset_hard_protects_ignored_files_and_directory_collisions() {
    let (tmp, target, _) = fixture();
    let root = tmp.path();
    raw_git(root, &["rm", "move"]);
    raw_git(root, &["commit", "-m", "remove"]);
    fs::write(root.join(".gitignore"), "move\n").unwrap();
    let review = ResetReview::read(root, &target).unwrap();
    fs::write(root.join("move"), "ignored\n").unwrap();
    assert!(review.confirm(ResetMode::Hard).unwrap_err().contains("untracked"));
    assert_eq!(fs::read(root.join("move")).unwrap(), b"ignored\n");
    fs::rename(root.join("move"), root.join("saved")).unwrap();
    fs::create_dir(root.join("move")).unwrap();
    fs::write(root.join("move/only"), "only\n").unwrap();
    assert!(ResetReview::read(root, &target)
        .unwrap()
        .confirm(ResetMode::Hard)
        .unwrap_err()
        .contains("untracked"));
    assert_eq!(fs::read(root.join("move/only")).unwrap(), b"only\n");
}
