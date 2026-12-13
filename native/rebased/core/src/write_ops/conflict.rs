use super::{fs, git_ok, run_git, Path, PathBuf};
use std::io::Write;

pub struct ConflictFile {
    root: PathBuf,
    path: String,
    stages: String,
    original: String,
    sides: [String; 2],
}

fn read_git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let result = run_git(repo, args)?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    String::from_utf8(result.stdout).map_err(|e| e.to_string())
}

fn file_path(repo: &Path, path: &str) -> Result<PathBuf, String> {
    if path.trim() != path || path.split('/').any(|s| s.eq_ignore_ascii_case(".git")) {
        return Err("Unsupported conflict path".into());
    }
    let file = crate::resolve_inside(repo, path)?;
    let metadata = fs::symlink_metadata(&file).map_err(|e| e.to_string())?;
    if !metadata.is_file() || !file.canonicalize().map_err(|e| e.to_string())?.starts_with(repo) {
        return Err("Expected a regular file inside this work tree".into());
    }
    Ok(file)
}

fn stages(repo: &Path, path: &str) -> Result<String, String> {
    read_git(repo, &["--literal-pathspecs", "ls-files", "--unmerged", "-z", "--", path])
}

impl ConflictFile {
    pub fn open(repo: &Path, path: &str) -> Result<Self, String> {
        let root = repo.canonicalize().map_err(|e| e.to_string())?;
        let file = file_path(&root, path)?;
        let stages = stages(&root, path)?;
        let mut sides = [None, None];
        for entry in stages.split_terminator('\0') {
            let (header, name) = entry.split_once('\t').ok_or("Invalid unmerged entry")?;
            let mut fields = header.split_ascii_whitespace();
            if name != path || !matches!(fields.next(), Some("100644" | "100755")) {
                return Err("Only regular file conflicts can use this editor".into());
            }
            let oid = fields.next().ok_or("Missing blob ID")?;
            let index = match fields.next() {
                Some("1") => continue,
                Some("2") => 0,
                Some("3") => 1,
                _ => return Err("Invalid conflict stage".into()),
            };
            sides[index] = Some(read_git(&root, &["cat-file", "blob", oid])?);
        }
        let [Some(ours), Some(theirs)] = sides else {
            return Err("Expected both sides of an unmerged file".into());
        };
        let original = fs::read_to_string(file).map_err(|e| e.to_string())?;
        if [&original, &ours, &theirs].iter().any(|s| s.contains('\0')) {
            return Err("Cannot edit a binary conflict as text".into());
        }
        Ok(Self {
            root,
            path: path.into(),
            stages,
            original,
            sides: [ours, theirs],
        })
    }

    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn original(&self) -> &str {
        &self.original
    }
    pub fn sides(&self) -> &[String; 2] {
        &self.sides
    }

    pub fn has_markers(value: &str) -> bool {
        value.lines().any(|line| {
            ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        })
    }

    /// Replace only the first complete conflict. Preserve edits outside its markers.
    pub fn choose_next(value: &str, right: bool) -> Option<String> {
        let mut offset = 0;
        let mut start = None;
        let mut left_end = None;
        let mut second = None;
        for line in value.split_inclusive('\n') {
            let at = offset;
            offset += line.len();
            if line.starts_with("<<<<<<<") {
                if start.is_some() {
                    return None;
                }
                start = Some((at, offset));
            } else if line.starts_with("|||||||") {
                if start.is_none() || second.is_some() || left_end.is_some() {
                    return None;
                }
                left_end = Some(at);
            } else if line.trim_end() == "=======" {
                if start.is_none() || second.is_some() {
                    return None;
                }
                left_end.get_or_insert(at);
                second = Some(offset);
            } else if line.starts_with(">>>>>>>") {
                let (begin, first) = start?;
                let (end, other) = (left_end?, second?);
                let lines = if right { &value[other..at] } else { &value[first..end] };
                return Some([&value[..begin], lines, &value[offset..]].concat());
            }
        }
        None
    }

    fn validate(&self, file: &Path) -> Result<(), String> {
        if stages(&self.root, &self.path)? != self.stages || fs::read(file).map_err(|e| e.to_string())? != self.original.as_bytes() {
            return Err("Conflict changed. Reopen the file before applying a resolution.".into());
        }
        Ok(())
    }

    pub fn apply(&self, value: &str) -> Result<(), String> {
        if value.contains('\0') || Self::has_markers(value) {
            return Err("Remove all conflict markers before staging".into());
        }
        let file = file_path(&self.root, &self.path)?;
        self.validate(&file)?;
        let value = if self.original.contains("\r\n") && !self.original.replace("\r\n", "").contains('\n') {
            value.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            value.to_owned()
        };
        let tmp = file.with_file_name(format!(".rebased-resolution-{}.tmp", std::process::id()));
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            let permissions = fs::metadata(&file).map_err(|e| e.to_string())?.permissions();
            output.set_permissions(permissions).map_err(|e| e.to_string())?;
            output
                .write_all(value.as_bytes())
                .and_then(|_| output.sync_all())
                .map_err(|e| e.to_string())?;
            drop(output);
            self.validate(&file)?;
            fs::rename(&tmp, &file).map_err(|e| e.to_string())
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(tmp);
            return Err(error);
        }
        git_ok(&self.root, &["--literal-pathspecs", "add", "--", &self.path])
            .map_err(|e| format!("Saved the result but could not stage it: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3_resolve_only_one_block_and_preserve_custom_text() {
        let block = "<<<<<<< HEAD\r\nleft\r\n||||||| base\r\nbase\r\n=======\r\nright\r\n>>>>>>> branch\r\n";
        let original = format!("edited\r\n{block}middle\r\n{block}end");
        let first = ConflictFile::choose_next(&original, false).unwrap();
        assert!(ConflictFile::has_markers(&first));
        let last = ConflictFile::choose_next(&first, true).unwrap();
        assert_eq!(last, "edited\r\nleft\r\nmiddle\r\nright\r\nend");
        assert!(!ConflictFile::has_markers(&last));
        assert!(ConflictFile::choose_next("<<<<<<< HEAD\n<<<<<<< nested\n=======\n>>>>>>> branch", false).is_none());
    }
}
