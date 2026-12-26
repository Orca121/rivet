use super::*;
use std::collections::BTreeMap;

#[test]
fn m5_rollback_lines_in_multiple_hunks_keeps_other_changes_and_index() {
    let tmp = TempRepo::new("rollback-lines");
    let repo = tmp.path();
    let name = "a [1] 示例.txt";
    let path = repo.join(name);
    commit_path(repo, name, &numbered_lines(40), "start");
    let staged = numbered_lines(40).replace("line15\n", "staged\n");
    fs::write(&path, &staged).unwrap();
    raw_git(repo, &["add", "-u"]);
    let index = git_stdout(repo, &["ls-files", "--stage"]).unwrap();
    let work = staged
        .replace("line2\n", "line2\nremove\nkeep\n")
        .replace("line30\n", "")
        .replace("line31\n", "keep too\n");
    fs::write(&path, &work).unwrap();
    let review = RollbackReview::read(repo, vec![name.into()]).unwrap();
    assert_eq!(review.hunks().len(), 2);
    let mut selected = BTreeMap::new();
    for (i, hunk) in review.hunks().iter().enumerate() {
        let line = hunk
            .lines
            .iter()
            .position(|l| matches!(l,DiffLine::Added(text) if text=="remove") || matches!(l,DiffLine::Removed(text) if text=="line30"))
            .unwrap();
        selected.insert(i, vec![line]);
    }
    review.confirm(Some(selected)).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        staged.replace("line2\n", "line2\nkeep\n").replace("line31\n", "keep too\n")
    );
    assert_eq!(git_stdout(repo, &["ls-files", "--stage"]).unwrap(), index);
}

#[test]
fn m5_rollback_files_restores_binary_deleted_and_partial_files_from_index() {
    let tmp = TempRepo::new("rollback-files");
    let repo = tmp.path();
    for name in ["a", "b", "c", "outside"] {
        commit_path(repo, name, "first\n", name);
    }
    fs::write(repo.join("a"), [0, 1, 255]).unwrap();
    fs::write(repo.join("c"), "staged\n").unwrap();
    raw_git(repo, &["add", "-u"]);
    let index = git_stdout(repo, &["ls-files", "--stage"]).unwrap();
    fs::write(repo.join("a"), [0, 3, 4, 5]).unwrap();
    fs::remove_file(repo.join("b")).unwrap();
    fs::write(repo.join("c"), "local\n").unwrap();
    fs::write(repo.join("outside"), "stay\n").unwrap();
    let review = RollbackReview::read(repo, ["a", "b", "c"].map(str::to_owned).to_vec()).unwrap();
    assert!(review.hunks().is_empty());
    assert!(!repo.join("b").exists());
    review.confirm(None).unwrap();
    assert_eq!(fs::read(repo.join("a")).unwrap(), [0, 1, 255]);
    assert_eq!(fs::read(repo.join("b")).unwrap(), b"first\n");
    assert_eq!(fs::read(repo.join("c")).unwrap(), b"staged\n");
    assert_eq!(fs::read(repo.join("outside")).unwrap(), b"stay\n");
    assert_eq!(git_stdout(repo, &["ls-files", "--stage"]).unwrap(), index);
}

#[test]
fn m5_rollback_blocks_stale_files_empty_selection_and_untracked_additions() {
    let tmp = TempRepo::new("rollback-stale");
    let repo = tmp.path();
    commit_path(repo, "a", "one\n", "one");
    let path = repo.join("a");
    fs::write(&path, "edit\n").unwrap();
    let review = || RollbackReview::read(repo, vec!["a".into()]).unwrap();
    assert!(review().confirm(Some(BTreeMap::new())).is_err());
    let old = review();
    fs::write(&path, "later\n").unwrap();
    assert!(old.confirm(None).is_err());
    let old = review();
    raw_git(repo, &["add", "a"]);
    assert!(old.confirm(None).is_err());
    fs::write(repo.join("new"), "untracked\n").unwrap();
    assert!(RollbackReview::read(repo, vec!["new".into()]).is_err());
    raw_git(repo, &["add", "-N", "new"]);
    assert!(RollbackReview::read(repo, vec!["new".into()]).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"later\n");
    assert_eq!(fs::read(repo.join("new")).unwrap(), b"untracked\n");
}
