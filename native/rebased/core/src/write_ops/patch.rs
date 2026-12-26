use super::*;
use std::io::{Read, Write};

const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub struct PatchReview {
    repo: PathBuf,
    file: PathBuf,
    bytes: Vec<u8>,
    summary: String,
    export: Option<Vec<String>>,
}

impl PatchReview {
    /// Export the net changes from HEAD in the selected tracked files.
    pub fn create(repo: &Path, file: &Path, paths: Vec<String>) -> Result<Self, String> {
        if file.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("File already exists: {}", file.display()));
        }
        let bytes = diff(repo, &paths)?;
        Self::review(repo, file, bytes, Some(paths))
    }

    pub fn open(repo: &Path, file: &Path) -> Result<Self, String> {
        let bytes = read_patch(file)?;
        Self::review(repo, file, bytes, None)
    }

    fn review(repo: &Path, file: &Path, bytes: Vec<u8>, export: Option<Vec<String>>) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("No changes to review".into());
        }
        let mut options = vec!["--numstat", "--summary"];
        if export.is_none() {
            options.push("--check");
        }
        let stats = apply(repo, &bytes, &options)?;
        let summary = String::from_utf8_lossy(&stats).trim_end().to_owned();
        if summary.is_empty() {
            return Err("No files to review".into());
        }
        Ok(Self {
            repo: repo.into(),
            file: file.into(),
            bytes,
            summary,
            export,
        })
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn preview(&self, limit: usize) -> (String, bool) {
        let end = self.bytes.len().min(limit);
        (String::from_utf8_lossy(&self.bytes[..end]).into_owned(), end < self.bytes.len())
    }

    pub fn confirm(&self) -> Result<(), String> {
        if let Some(paths) = &self.export {
            if diff(&self.repo, paths)? != self.bytes {
                return Err("The selected files changed. Review the patch again.".into());
            }
            let mut target = fs::File::create_new(&self.file).map_err(|e| format!("{}: {e}", self.file.display()))?;
            target
                .write_all(&self.bytes)
                .and_then(|_| target.sync_all())
                .map_err(|e| e.to_string())
        } else {
            if read_patch(&self.file)? != self.bytes {
                return Err("Patch file changed. Review it again.".into());
            }
            apply(&self.repo, &self.bytes, &[]).map(|_| ())
        }
    }
}

fn read_patch(file: &Path) -> Result<Vec<u8>, String> {
    if !file.is_file() {
        return Err(format!("Expected a patch file: {}", file.display()));
    }
    read_bytes(fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?)
}

fn read_bytes(input: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("Patch exceeds 32 MiB".into());
    }
    Ok(bytes)
}

fn diff(repo: &Path, paths: &[String]) -> Result<Vec<u8>, String> {
    selected_diff(repo, paths, true)
}

pub(super) fn selected_diff(repo: &Path, paths: &[String], from_head: bool) -> Result<Vec<u8>, String> {
    let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
    validate_paths(&paths)?;
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--binary",
        "--full-index",
        "--no-textconv",
        "--no-ext-diff",
        "--no-color",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if from_head {
        args.push("HEAD");
    } else {
        args.extend(["--ignore-submodules=all", "--unified=3"]);
    }
    args.push("--");
    args.extend(paths);
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("Git has no output pipe")?;
    let (bytes, output) = std::thread::scope(|scope| {
        let reader = scope.spawn(move || read_bytes(stdout));
        let output = child.wait_with_output();
        (reader.join(), output)
    });
    let bytes = bytes.map_err(|_| "Git output reader failed")??;
    let output = output.map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(bytes)
}

pub(super) fn apply(repo: &Path, bytes: &[u8], options: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = crate::process::git_command();
    command
        .arg("-C")
        .arg(repo)
        .args(["-c", "core.quotePath=false", "apply", "--whitespace=nowarn"])
        .args(options)
        .arg("-");
    git_input(command, |input| input.write_all(bytes))
}
