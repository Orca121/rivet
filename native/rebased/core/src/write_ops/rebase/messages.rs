use super::*;
use std::process::Output;

const SEQUENCE_EDITOR: &str = r#"cp -R "$RIVET_PLAN/messages" "$RIVET_STATE/rivet-messages" && cp "$RIVET_PLAN/todo""#;

const MESSAGE_EDITOR: &str = r#"rivet_edit() {
    tail -n 1 "$RIVET_STATE/done" | {
        read -r action oid rest || exit 1
        case "$action" in
            reword|r)
                case "$oid" in ''|*[!0-9a-f]*) exit 1 ;; esac
                file="$RIVET_STATE/rivet-messages/$oid"
                test -f "$file" && test ! -L "$file" && cp "$file" "$1"
                ;;
            *) exit 0 ;;
        esac
    }
}
rivet_edit"#;

const MARKERS: &str = "#;@!$%^&|:~+=?";

fn marker_for(messages: &[(&str, &str)]) -> Result<char, String> {
    MARKERS
        .chars()
        .find(|c| !messages.iter().any(|(_, text)| text.lines().any(|line| line.starts_with(*c))))
        .ok_or_else(|| "Cannot select a Git comment character for these messages.".into())
}

fn git_path(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("Git editor paths must be valid UTF-8.")?;
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    Ok(path.to_owned())
}

pub(in crate::write_ops) fn run(
    repo: &Path,
    base: &str,
    todo: &str,
    steps: &[RebaseStep],
    messages: &HashMap<String, String>,
) -> Result<Output, String> {
    let edits = steps
        .iter()
        .filter(|s| s.action == RebaseAction::Reword)
        .map(|s| {
            messages
                .get(&s.oid)
                .map(|m| (s.oid.as_str(), m.as_str()))
                .ok_or("Missing Reword message.")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let marker = marker_for(&edits)?;
    let config = format!("core.commentChar={marker}");
    let state = git_path(&recovery::worktree_git_dir(repo)?.join("rebase-merge"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rivet-rebase-{}-{nanos}", std::process::id()));
    let plan = git_path(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let folder = dir.join("messages");
    let write = || -> std::io::Result<()> {
        fs::write(dir.join("todo"), todo)?;
        if !edits.is_empty() {
            fs::create_dir(&folder)?;
            fs::write(folder.join("comment"), marker.to_string())?;
            for (id, text) in &edits {
                fs::write(folder.join(id), text)?;
            }
        }
        Ok(())
    };
    let result = write().map_err(|e| e.to_string()).and_then(|()| {
        let mut args = Vec::new();
        let (sequence, editor) = if edits.is_empty() {
            (r#"cp "$RIVET_PLAN/todo""#, "true")
        } else {
            args.extend(["-c", &config]);
            (SEQUENCE_EDITOR, MESSAGE_EDITOR)
        };
        args.extend([
            "rebase",
            "-i",
            "--no-autostash",
            "--no-autosquash",
            "--no-update-refs",
            "--no-rebase-merges",
            base,
        ]);
        run_git_with_env(
            repo,
            &args,
            &[
                ("GIT_SEQUENCE_EDITOR", sequence),
                ("RIVET_PLAN", &plan),
                ("RIVET_STATE", &state),
                ("GIT_EDITOR", editor),
                ("GIT_TERMINAL_PROMPT", "0"),
            ],
        )
    });
    let _ = fs::remove_file(dir.join("todo"));
    if !edits.is_empty() {
        for (id, _) in edits {
            let _ = fs::remove_file(folder.join(id));
        }
        let _ = fs::remove_file(folder.join("comment"));
        let _ = fs::remove_dir(folder);
    }
    let _ = fs::remove_dir(dir);
    result
}

pub(in crate::write_ops) fn resume(repo: &Path, git_dir: &Path) -> Result<Output, String> {
    let state = git_dir.join("rebase-merge");
    let folder = state.join("rivet-messages");
    let args = ["rebase", "--continue"];
    if !folder.try_exists().map_err(|e| e.to_string())? {
        return run_git_with_env(repo, &args, &[("GIT_EDITOR", "true"), ("GIT_TERMINAL_PROMPT", "0")]);
    }
    if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
        return Err("Invalid Rivet rebase message folder.".into());
    }
    let marker = fs::read_to_string(folder.join("comment")).map_err(|e| e.to_string())?;
    if marker.len() != 1 || !MARKERS.contains(&marker) {
        return Err("Invalid Git comment character.".into());
    }
    let config = format!("core.commentChar={marker}");
    run_git_with_env(
        repo,
        &["-c", &config, "rebase", "--continue"],
        &[
            ("GIT_EDITOR", MESSAGE_EDITOR),
            ("RIVET_STATE", &git_path(&state)?),
            ("GIT_TERMINAL_PROMPT", "0"),
        ],
    )
}
