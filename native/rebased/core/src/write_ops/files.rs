use super::*;
use crate::project::{self, Document};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Add,
    Ignore,
    Exclude,
    Remove,
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    index: Vec<u8>,
    contents: Vec<u8>,
    ignored: Vec<String>,
}

#[derive(PartialEq, Eq)]
struct Rules {
    root: PathBuf,
    file: PathBuf,
    original: Option<Vec<u8>>,
    lines: Vec<String>,
}

pub struct FileReview {
    repo: PathBuf,
    paths: Vec<String>,
    action: FileAction,
    snapshot: Snapshot,
    rules: Option<Rules>,
}

fn output(repo: &Path, args: &[&str], paths: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = args.to_vec();
    command.push("--");
    command.extend(paths);
    let out = run_git(repo, &command)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}

impl FileReview {
    pub fn read(repo: &Path, mut paths: Vec<String>, action: FileAction) -> Result<Self, String> {
        paths.sort();
        paths.dedup();
        let selected = paths.iter().map(String::as_str).collect::<Vec<_>>();
        validate_paths(&selected)?;
        for path in &paths {
            if path.contains(['\n', '\r']) || path.split('/').any(|p| p == "." || p.is_empty()) || cfg!(windows) && path.contains('\\') {
                return Err("Expected a repository-relative Git file name.".into());
            }
            project::regular_file(repo, Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
        }
        if PendingOperation::read(repo)?.is_some() {
            return Err("Finish the current Git operation first.".into());
        }
        let index = output(repo, &["--literal-pathspecs", "ls-files", "--stage", "-z"], &selected)?;
        let mut tracked = BTreeSet::new();
        for record in index.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let tab = record.iter().position(|&b| b == b'\t').ok_or("Invalid index entry")?;
            if !record[..tab].ends_with(b" 0") || !record.starts_with(b"100") {
                return Err("Select regular files without conflicts.".into());
            }
            tracked.insert(&record[tab + 1..]);
        }
        let mut ignored = Vec::new();
        if tracked.len() != paths.len() {
            let other = output(
                repo,
                &["--literal-pathspecs", "ls-files", "--others", "--exclude-standard", "-z"],
                &selected,
            )?;
            let other = other.split(|&b| b == 0).collect::<BTreeSet<_>>();
            for path in &paths {
                if !tracked.contains(path.as_bytes()) && !other.contains(path.as_bytes()) {
                    ignored.push(path.clone());
                }
            }
        }
        match action {
            FileAction::Ignore | FileAction::Exclude if !tracked.is_empty() || !ignored.is_empty() => {
                return Err("Only unversioned files can be ignored.".into())
            }
            FileAction::Remove if !paths.iter().all(|p| tracked.contains(p.as_bytes())) => {
                return Err("Only tracked files can be removed from Git.".into())
            }
            _ => {}
        }
        if !ignored.is_empty() {
            let excluded = output(
                repo,
                &[
                    "--literal-pathspecs",
                    "ls-files",
                    "--others",
                    "--ignored",
                    "--exclude-standard",
                    "-z",
                ],
                &selected,
            )?;
            let excluded = excluded.split(|&b| b == 0).collect::<BTreeSet<_>>();
            if ignored.iter().any(|name| !excluded.contains(name.as_bytes())) {
                return Err("Cannot confirm the selected paths in this repository.".into());
            }
        }
        let rules = match action {
            FileAction::Ignore | FileAction::Exclude => Some(Rules::read(repo, &paths, action)?),
            _ => None,
        };
        let contents = output(repo, &["hash-object", "--no-filters"], &selected)?;
        Ok(Self {
            repo: repo.into(),
            paths,
            action,
            snapshot: Snapshot { index, contents, ignored },
            rules,
        })
    }

    pub fn paths(&self) -> &[String] {
        &self.paths
    }
    pub fn ignored(&self) -> &[String] {
        &self.snapshot.ignored
    }
    pub fn rules(&self) -> Option<(&Path, &[String])> {
        self.rules.as_ref().map(|r| (r.file.as_path(), r.lines.as_slice()))
    }

    pub fn confirm(self, delete_local: bool, include_ignored: bool) -> Result<(), String> {
        if self.action == FileAction::Add && !self.ignored().is_empty() && !include_ignored {
            return Err("Confirm adding the ignored files first.".into());
        }
        let current = Self::read(&self.repo, self.paths.clone(), self.action)?;
        if self.snapshot != current.snapshot || self.rules != current.rules {
            return Err("The files, ignore rules or index changed. Review the action again.".into());
        }
        let selected = self.paths.iter().map(String::as_str).collect::<Vec<_>>();
        match self.action {
            FileAction::Add if !self.ignored().is_empty() => {
                output(&self.repo, &["--literal-pathspecs", "add", "--force"], &selected).map(|_| ())
            }
            FileAction::Add => set_paths_staged(&self.repo, &selected, true),
            FileAction::Ignore | FileAction::Exclude => self.rules.ok_or("Missing ignore file")?.write(),
            FileAction::Remove => {
                let mut args = vec!["--literal-pathspecs", "rm"];
                if !delete_local {
                    args.push("--cached");
                }
                output(&self.repo, &args, &selected).map(|_| ())
            }
        }
    }
}

impl Rules {
    fn read(repo: &Path, paths: &[String], action: FileAction) -> Result<Self, String> {
        let (root, file, prefix) = if action == FileAction::Exclude {
            let git_dir = git_stdout(repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
            (PathBuf::from(git_dir), PathBuf::from("info/exclude"), PathBuf::new())
        } else {
            let prefix = Path::new(&paths[0])
                .ancestors()
                .skip(1)
                .find(|dir| {
                    !dir.as_os_str().is_empty()
                        && paths.iter().all(|p| Path::new(p).starts_with(dir))
                        && repo.join(dir).join(".gitignore").is_file()
                })
                .unwrap_or(Path::new(""))
                .to_owned();
            let file = prefix.join(".gitignore");
            if paths.iter().any(|p| Path::new(p) == file) {
                return Err("An ignore file cannot ignore itself.".into());
            }
            (repo.to_owned(), file, prefix)
        };
        let original = match fs::symlink_metadata(root.join(&file)) {
            Ok(meta) => {
                if meta.len() > project::PREVIEW_LIMIT as u64 {
                    return Err("Ignore file is too large.".into());
                }
                let path = project::regular_file(&root, &file).map_err(|e| e.to_string())?;
                Some(fs::read(path).map_err(|e| e.to_string())?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        let mut lines = Vec::new();
        for path in paths {
            let relative = Path::new(path).strip_prefix(&prefix).map_err(|e| e.to_string())?;
            let mut line = String::new();
            for part in relative.iter() {
                line.push('/');
                for ch in part.to_string_lossy().chars() {
                    if matches!(ch, '*' | '?' | '[' | ']' | '\\' | ' ') {
                        line.push('\\');
                    }
                    line.push(ch);
                }
            }
            lines.push(line);
        }
        Ok(Self {
            root,
            file,
            original,
            lines,
        })
    }

    fn write(self) -> Result<(), String> {
        let mut addition = self.lines.join("\n");
        addition.push('\n');
        if let Some(original) = self.original {
            let view = project::preview(&self.root, &self.file).map_err(|e| e.to_string())?;
            let doc = Document::from_preview(&self.root, &self.file, &view).ok_or("Expected a writable UTF-8 ignore file.")?;
            if fs::read(self.root.join(&self.file)).map_err(|e| e.to_string())? != original {
                return Err("The ignore file changed. Review the action again.".into());
            }
            let mut text = doc.text().to_owned();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&addition);
            doc.save(&text).map_err(|e| format!("Cannot save ignore rules: {e:?}"))?;
        } else {
            let parent = self.file.parent().ok_or("Missing ignore folder")?;
            if parent == Path::new("info") && !self.root.join(parent).exists() {
                project::create_entry(&self.root, Path::new(""), "info", true).map_err(|e| e.to_string())?;
            }
            let name = self.file.file_name().and_then(|s| s.to_str()).ok_or("Invalid ignore file")?;
            project::create_with_content(&self.root, parent, name, false, addition.as_bytes()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
