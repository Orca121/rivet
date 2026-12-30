use super::*;
use std::fs;

fn changes(view: &WorktreeView) -> Vec<usize> {
    (0..view.page.len()).filter(|&row| view.included(row).is_some()).collect()
}

#[test]
fn m3_diff_checkboxes_keep_adjacent_changes_and_the_index_in_sync() {
    let (dir, session) = init_with_commits("diff_selection");
    let path = "layout [one].ini";
    let other = "layout o.ini";
    let git = |args: &[&str]| raw_git(dir.path(), args);
    git(&["config", "core.autocrlf", "false"]);
    let old = "one\r\ntwo\r\nthree\r\nfour\r\nfive";
    let new = "ONE  \r\ntwo\r\nextra\r\nthree\r\nfive\n";
    fs::write(dir.path().join(path), old).unwrap();
    fs::write(dir.path().join(other), "before\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Record settings"]);
    let head = git(&["rev-parse", "HEAD"]);
    fs::write(dir.path().join(path), new).unwrap();
    fs::write(dir.path().join(other), "unrelated\n").unwrap();
    git(&["--literal-pathspecs", "add", "--", other]);
    let initial = git(&["ls-files", "--stage"]);
    let read = || session.worktree_view(path).unwrap();
    let index = || String::from_utf8(raw_git_bytes(dir.path(), &["show", &format!(":{path}")])).unwrap();
    let base = read();
    let starts = changes(&base);
    assert_eq!(starts.len(), 3);
    assert_eq!(base.included_count(), Some(0));
    assert!(session.toggle_inclusion(&base, 0).is_err());
    session.toggle_inclusion(&base, starts[1]).unwrap();
    assert_eq!(index(), "one\r\ntwo\r\nextra\r\nthree\r\nfour\r\nfive");
    assert!(session.toggle_inclusion(&base, starts[2]).is_err());
    let one = read();
    assert_eq!(one.included(starts[1]), Some(true));
    session.toggle_inclusion(&one, starts[2]).unwrap();
    assert_eq!(index(), "one\r\ntwo\r\nextra\r\nthree\r\nfive\n");
    session.toggle_inclusion(&read(), starts[0]).unwrap();
    assert_eq!(read().included_count(), Some(3));
    assert_eq!(index(), new);
    for &start in &starts {
        session.toggle_inclusion(&read(), start).unwrap();
    }
    assert_eq!(index(), old);
    assert_eq!(git(&["ls-files", "--stage"]), initial);
    assert_eq!(git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read_to_string(dir.path().join(path)).unwrap(), new);
}

#[test]
fn m3_diff_checkboxes_reject_overlapping_index_changes_and_stale_views() {
    let (dir, session) = init_with_commits("diff_overlap");
    let file = dir.path().join("one.txt");
    fs::write(&file, "work\n").unwrap();
    let view = session.worktree_view("one.txt").unwrap();
    let first = changes(&view)[0];
    let before = raw_git(dir.path(), &["ls-files", "--stage"]);
    fs::write(&file, "second edit\n").unwrap();
    assert!(session.toggle_inclusion(&view, first).is_err());
    assert_eq!(raw_git(dir.path(), &["ls-files", "--stage"]), before);
    raw_git(dir.path(), &["add", "one.txt"]);
    fs::write(&file, "work\n").unwrap();
    let conflict = session.worktree_view("one.txt").unwrap();
    assert_eq!(conflict.page, view.page);
    assert!(conflict.included_count().is_none());
    assert!(session.toggle_inclusion(&view, first).is_err());
    assert_eq!(raw_git_bytes(dir.path(), &["show", ":one.txt"]), b"second edit\n");
    assert_eq!(fs::read(&file).unwrap(), b"work\n");
    fs::write(&file, "third edit\n").unwrap();
    raw_git(dir.path(), &["add", "one.txt"]);
    fs::write(&file, "work\n").unwrap();
    assert!(session.set_view_included(&conflict, true).is_err());
    assert_eq!(raw_git_bytes(dir.path(), &["show", ":one.txt"]), b"third edit\n");
}

#[test]
fn m3_diff_checkboxes_allow_deletions_in_a_file_and_empty_lines() {
    let (dir, session) = init_with_commits("diff_deletion");
    let file = dir.path().join("one.txt");
    fs::write(&file, "header\n\nmiddle\n\nlast\n").unwrap();
    raw_git(dir.path(), &["add", "one.txt"]);
    raw_git(dir.path(), &["commit", "-qm", "Add blanks"]);
    fs::write(&file, "header\nmiddle\n\n").unwrap();
    let read = || session.worktree_view("one.txt").unwrap();
    let view = read();
    let starts = changes(&view);
    assert_eq!(starts.len(), 2);
    session.toggle_inclusion(&view, starts[1]).unwrap();
    assert_eq!(raw_git_bytes(dir.path(), &["show", ":one.txt"]), b"header\n\nmiddle\n\n");
    assert_eq!(read().included_count(), Some(1));
    session.toggle_inclusion(&read(), starts[0]).unwrap();
    assert_eq!(raw_git_bytes(dir.path(), &["show", ":one.txt"]), b"header\nmiddle\n\n");
    assert_eq!(read().included_count(), Some(2));
    session.set_view_included(&read(), false).unwrap();
    assert_eq!(read().included_count(), Some(0));
    session.toggle_inclusion(&read(), starts[1]).unwrap();
    assert!(session.set_view_included(&view, true).is_err());
    assert_eq!(read().included_count(), Some(1));
    session.set_view_included(&read(), true).unwrap();
    assert_eq!(read().included_count(), Some(2));
}
