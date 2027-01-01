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
    base_oid: Option<String>,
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
        let mut base_oid = None;
        for entry in stages.split_terminator('\0') {
            let (header, name) = entry.split_once('\t').ok_or("Invalid unmerged entry")?;
            let mut fields = header.split_ascii_whitespace();
            if name != path || !matches!(fields.next(), Some("100644" | "100755")) {
                return Err("Only regular file conflicts can use this editor".into());
            }
            let oid = fields.next().ok_or("Missing blob ID")?;
            let index = match fields.next() {
                Some("1") => {
                    base_oid = Some(oid.to_owned());
                    continue;
                }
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
            base_oid,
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

    /// Reconstruct a merge only if every input range agrees with the working file.
    pub fn merge_plan(&self, rebasing: bool) -> Option<crate::merge::MergePlan> {
        let oid = self.base_oid.as_deref()?;
        let base = read_git(&self.root, &["cat-file", "blob", oid]).ok()?;
        crate::merge::MergePlan::verified(&base, &self.sides, &self.original, rebasing)
    }

    pub fn has_markers(value: &str) -> bool {
        value.lines().any(|line| {
            ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        })
    }

    /// UTF-8 byte ranges in left, result and right order. Stop at malformed markers.
    pub fn conflicts(value: &str) -> impl Iterator<Item = [std::ops::Range<usize>; 3]> + '_ {
        let mut offset = 0;
        std::iter::from_fn(move || {
            let b = Self::first_block(&value[offset..])?;
            let start = offset;
            offset += b.end;
            Some([
                start + b.first..start + b.first_end,
                start + b.start..offset,
                start + b.second..start + b.second_end,
            ])
        })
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

    /// Replace the selected complete conflict without changing other edits.
    pub fn choose(value: &str, index: usize, right: bool) -> Option<String> {
        let [left, block, incoming] = Self::conflicts(value).nth(index)?;
        let lines = &value[if right { incoming } else { left }];
        Some([&value[..block.start], lines, &value[block.end..]].concat())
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
        let left = ConflictFile::choose(&preview, 0, false).unwrap();
        assert_eq!(ConflictFile::choose(&left, 0, false).unwrap(), "begin\r\nlocal\r\n");
        let right = ConflictFile::choose(&preview, 0, true).unwrap();
        assert_eq!(ConflictFile::choose(&right, 0, true).unwrap(), "begin\r\nbase\r\nremote\n");
    }

    #[test]
    fn m0_highlights_follow_the_next_resolution_in_utf8_and_diff3() {
        let block = "<<<<<<< ours\r\n本地\r\n||||||| base\r\nbase\r\n=======\r\nremote\r\n>>>>>>> topic\r\n";
        let text = format!("标题\r\n{block}unchanged\n{block}");
        let [left, whole, right] = ConflictFile::conflicts(&text).next().unwrap();
        assert_eq!(&text[left], "本地\r\n");
        assert_eq!(&text[right], "remote\r\n");
        assert_eq!(&text[whole], block);
        let next = ConflictFile::choose(&text, 0, false).unwrap();
        assert_eq!(&next[ConflictFile::conflicts(&next).next().unwrap()[1].clone()], block);
        assert!(ConflictFile::conflicts(&ConflictFile::choose(&next, 0, true).unwrap())
            .next()
            .is_none());
    }

    #[test]
    fn m0_resolve_second_conflict_before_first_and_preserve_manual_edits() {
        let first = "<<<<<<< HEAD\nlocal\n=======\nremote\n>>>>>>> topic\n";
        let second = "<<<<<<< HEAD\n||||||| ancestor\nold\n=======\n新值\n>>>>>>> topic";
        let text = format!("自定义\n{first}before\n{second}");
        let [left, block, right] = ConflictFile::conflicts(&text).nth(1).unwrap();
        assert!(left.is_empty());
        assert_eq!(&text[block], second);
        assert_eq!(&text[right], "新值\n");
        let partial = ConflictFile::choose(&text, 1, true).unwrap();
        assert_eq!(partial, format!("自定义\n{first}before\n新值\n"));
        assert_eq!(ConflictFile::choose(&partial, 0, false).unwrap(), "自定义\nlocal\nbefore\n新值\n");
        assert_eq!(ConflictFile::choose(&text, 1, false).unwrap(), format!("自定义\n{first}before\n"));
        assert!(ConflictFile::choose(&partial, 1, true).is_none());
    }

    #[test]
    fn m3_resolve_only_one_block_and_preserve_custom_text() {
        let block = "<<<<<<< HEAD\r\nleft\r\n||||||| base\r\nbase\r\n=======\r\nright\r\n>>>>>>> branch\r\n";
        let original = format!("edited\r\n{block}middle\r\n{block}end");
        let first = ConflictFile::choose(&original, 0, false).unwrap();
        assert!(ConflictFile::has_markers(&first));
        let last = ConflictFile::choose(&first, 0, true).unwrap();
        assert_eq!(last, "edited\r\nleft\r\nmiddle\r\nright\r\nend");
        assert!(!ConflictFile::has_markers(&last));
        assert!(ConflictFile::choose("<<<<<<< HEAD\n<<<<<<< nested\n=======\n>>>>>>> branch", 0, false).is_none());
    }
}
