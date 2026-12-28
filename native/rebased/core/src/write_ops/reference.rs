use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateRef {
    Branch { checkout: bool },
    Tag,
}

#[derive(Clone)]
pub struct RefReview {
    repo: PathBuf,
    git_dir: PathBuf,
    target: String,
    head: Option<String>,
    branch: Option<String>,
    bare: bool,
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))
}

impl RefReview {
    pub fn read(repo: &Path, target: &str) -> Result<Self, String> {
        if !matches!(target.len(), 40 | 64) || !target.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Select a commit from this repository.".into());
        }
        let git_dir = canonical(Path::new(&git_stdout(repo, &["rev-parse", "--absolute-git-dir"])?))?;
        let bare = git_stdout(repo, &["rev-parse", "--is-bare-repository"])? == "true";
        let root = if bare {
            git_dir.clone()
        } else {
            canonical(Path::new(&git_stdout(repo, &["rev-parse", "--show-toplevel"])?))?
        };
        if canonical(repo)? != root {
            return Err("The selected repository root has changed.".into());
        }
        if git_stdout(repo, &["rev-parse", "--verify", &format!("{target}^{{commit}}")])? != target {
            return Err("The selected commit is unavailable.".into());
        }
        Ok(Self {
            repo: repo.into(),
            git_dir,
            target: target.into(),
            head: git_stdout_optional(repo, &["rev-parse", "--verify", "HEAD"])?,
            branch: git_stdout_optional(repo, &["symbolic-ref", "-q", "HEAD"])?,
            bare,
        })
    }

    pub fn confirm(&self, action: CreateRef, name: &str) -> Result<(), String> {
        let repo = &self.repo;
        let prefix = match action {
            CreateRef::Branch { .. } => {
                validate_branch_name(name)?;
                "heads"
            }
            CreateRef::Tag => {
                validate_tag_name(name)?;
                "tags"
            }
        };
        if name == "HEAD" || name.contains(char::is_control) {
            return Err("Invalid reference name.".into());
        }
        git_ok(repo, &["check-ref-format", &format!("refs/{prefix}/{name}")])?;
        let current = Self::read(repo, &self.target)?;
        if current.git_dir != self.git_dir || current.bare != self.bare {
            return Err("The selected repository has changed.".into());
        }
        match action {
            CreateRef::Tag => create_tag(repo, name, Some(&self.target)),
            CreateRef::Branch { checkout: false } => create_branch(repo, name, Some(&self.target)),
            CreateRef::Branch { checkout: true } => {
                if self.bare || current.head != self.head || current.branch != self.branch {
                    return Err("The checkout target has changed. Reopen the branch dialog.".into());
                }
                if PendingOperation::read(repo)?.is_some()
                    || ["rebase-apply", "sequencer", "BISECT_START", "index.lock"]
                        .iter()
                        .any(|file| self.git_dir.join(file).exists())
                {
                    return Err("Finish the active Git operation before switching branches.".into());
                }
                git_ok(repo, &["switch", "--no-overwrite-ignore", "--no-track", "-c", name, &self.target])
            }
        }
    }
}
