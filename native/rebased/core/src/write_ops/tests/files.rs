use super::*;

fn review(repo: &Path, action: FileAction, names: &[&str]) -> FileReview {
    FileReview::read(repo, names.iter().map(|s| s.to_string()).collect(), action).unwrap()
}

#[test]
fn m5_file_actions_add_and_remove_match_git_and_keep_unrelated_paths() {
    let tmp = TempRepo::new("git-files");
    let root = tmp.path();
    commit_path(root, "keep", "committed\n", "first");
    for name in ["-file", "[a]", "a"] {
        fs::write(root.join(name), "test\n").unwrap();
    }
    let add = review(root, FileAction::Add, &["-file", "[a]"]);
    assert_eq!(git_stdout(root, &["ls-files"]).unwrap(), "keep");
    add.confirm(false, false).unwrap();
    assert_eq!(git_stdout(root, &["ls-files"]).unwrap(), "-file\n[a]\nkeep");
    raw_git(root, &["commit", "-m", "add files"]);
    review(root, FileAction::Remove, &["-file"]).confirm(false, false).unwrap();
    assert_eq!(fs::read(root.join("-file")).unwrap(), b"test\n");
    review(root, FileAction::Remove, &["[a]"]).confirm(true, false).unwrap();
    assert!(!root.join("[a]").exists());
    assert_eq!(fs::read(root.join("a")).unwrap(), b"test\n");
    assert_eq!(git_stdout(root, &["ls-files"]).unwrap(), "keep");
}

#[test]
fn m5_file_actions_ignore_exact_paths_and_keep_existing_format() {
    let tmp = TempRepo::new("git-ignore");
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    let file = root.join("src/.gitignore");
    fs::write(&file, b"\xef\xbb\xbf# comment\r\n*.o").unwrap();
    for name in ["src/[a] output", "src/a output", "src/你好", "local"] {
        fs::write(root.join(name), "test").unwrap();
    }
    let change = review(root, FileAction::Ignore, &["src/[a] output", "src/你好"]);
    assert_eq!(change.rules().unwrap().0, Path::new("src/.gitignore"));
    change.confirm(false, false).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "\u{feff}# comment\r\n*.o\r\n/\\[a\\]\\ output\r\n/你好\r\n"
    );
    let visible = git_stdout(root, &["ls-files", "--others", "--exclude-standard"]).unwrap();
    assert_eq!(visible, "local\nsrc/.gitignore\nsrc/a output");
    review(root, FileAction::Exclude, &["local"]).confirm(false, false).unwrap();
    assert!(git_stdout(root, &["check-ignore", "-v", "local"]).unwrap().contains("info/exclude"));
    assert!(!root.join(".gitignore").exists());
    assert!(review(root, FileAction::Add, &["local"]).confirm(false, false).is_err());
    review(root, FileAction::Add, &["local"]).confirm(false, true).unwrap();
    assert_eq!(git_stdout(root, &["ls-files"]).unwrap(), "local");
    assert!(FileReview::read(root, vec!["local".into()], FileAction::Ignore).is_err());
}

#[test]
fn m5_file_actions_reject_changed_files_index_and_rules() {
    let tmp = TempRepo::new("git-files-stale");
    let root = tmp.path();
    commit_path(root, "a", "base\n", "first");
    let remove = review(root, FileAction::Remove, &["a"]);
    fs::write(root.join("a"), "late\n").unwrap();
    assert!(remove.confirm(true, false).is_err());
    assert!(review(root, FileAction::Remove, &["a"]).confirm(true, false).is_err());
    let untrack = review(root, FileAction::Remove, &["a"]);
    raw_git(root, &["add", "a"]);
    assert!(untrack.confirm(false, false).is_err());
    assert_eq!(git_stdout(root, &["show", ":a"]).unwrap(), "late");
    let rules = root.join(".gitignore");
    fs::write(root.join("local"), "data").unwrap();
    let ignore = review(root, FileAction::Ignore, &["local"]);
    fs::write(&rules, "# late\n").unwrap();
    assert!(ignore.confirm(false, false).is_err());
    assert_eq!(fs::read_to_string(&rules).unwrap(), "# late\n");
    for path in ["../a", ".git/config", "./a", "/a"] {
        assert!(FileReview::read(root, vec![path.into()], FileAction::Remove).is_err());
    }
}
