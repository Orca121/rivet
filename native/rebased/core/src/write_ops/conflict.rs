use super::{fs, git_ok, run_git, Path, PathBuf};
use std::io::Write;

struct Block {
    start: usize,
    first: usize,
    first_end: usize,
    second: usize,
    second_end: usize,
    end: usize,
}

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

    /// Byte ranges for the next resolution, in the order shown by the editor.
    pub fn next_ranges(value: &str) -> Option<[std::ops::Range<usize>; 3]> {
        let block = Self::first_block(value)?;
        Some([block.first..block.first_end, block.start..block.end, block.second..block.second_end])
    }

    fn first_block(value: &str) -> Option<Block> {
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
                return Some(Block {
                    start: begin,
                    first,
                    first_end: end,
                    second: other,
                    second_end: at,
                    end: offset,
                });
            }
        }
        None
    }

    /// Replace only the first complete conflict. Preserve edits outside its markers.
    pub fn choose_next(value: &str, right: bool) -> Option<String> {
        let b = Self::first_block(value)?;
        let lines = if right {
            &value[b.second..b.second_end]
        } else {
            &value[b.first..b.first_end]
        };
        Some([&value[..b.start], lines, &value[b.end..]].concat())
    }

    /// Show the replayed commit first and retain the original bytes for the write check.
    pub fn rebase_preview(&self) -> String {
        Self::reverse_blocks(&self.original)
    }

    fn reverse_blocks(mut value: &str) -> String {
        let mut result = String::with_capacity(value.len());
        while let Some(b) = Self::first_block(value) {
            let opening = &value[b.start + 7..b.first];
            let closing = &value[b.second_end + 7..b.end];
            let left = opening.trim_end_matches(['\r', '\n']);
            let right = closing.trim_end_matches(['\r', '\n']);
            result.push_str(&value[..b.start]);
            result.push_str("<<<<<<<");
            result.push_str(right);
            result.push_str(&opening[left.len()..]);
            result.push_str(&value[b.second..b.second_end]);
            result.push_str(&value[b.first_end..b.second]);
            result.push_str(&value[b.first..b.first_end]);
            result.push_str(">>>>>>>");
            result.push_str(left);
            result.push_str(&closing[right.len()..]);
            value = &value[b.end..];
        }
        result.push_str(value);
        result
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
    fn m5_rebase_conflicts_show_the_replayed_commit_on_the_left_even_in_diff3() {
        let input = "begin\r\n<<<<<<< HEAD\r\nbase\r\n||||||| old\r\ncommon\r\n=======\r\nlocal\r\n>>>>>>> topic\r\n<<<<<<< HEAD\nremote\n=======\n>>>>>>> local";
        let preview = ConflictFile::reverse_blocks(input);
        assert_eq!(ConflictFile::reverse_blocks(&preview), input);
        assert!(preview.contains("<<<<<<< topic\r\nlocal\r\n||||||| old\r\ncommon\r\n=======\r\nbase\r\n>>>>>>> HEAD"));
        let left = ConflictFile::choose_next(&preview, false).unwrap();
        assert_eq!(ConflictFile::choose_next(&left, false).unwrap(), "begin\r\nlocal\r\n");
        let right = ConflictFile::choose_next(&preview, true).unwrap();
        assert_eq!(ConflictFile::choose_next(&right, true).unwrap(), "begin\r\nbase\r\nremote\n");
    }

    #[test]
    fn m0_highlights_follow_the_next_resolution_in_utf8_and_diff3() {
        let block = "<<<<<<< ours\r\n本地\r\n||||||| base\r\nbase\r\n=======\r\nremote\r\n>>>>>>> topic\r\n";
        let text = format!("标题\r\n{block}unchanged\n{block}");
        let [left, whole, right] = ConflictFile::next_ranges(&text).unwrap();
        assert_eq!(&text[left], "本地\r\n");
        assert_eq!(&text[right], "remote\r\n");
        assert_eq!(&text[whole], block);
        let next = ConflictFile::choose_next(&text, false).unwrap();
        assert_eq!(&next[ConflictFile::next_ranges(&next).unwrap()[1].clone()], block);
        assert!(ConflictFile::next_ranges(&ConflictFile::choose_next(&next, true).unwrap()).is_none());
    }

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
