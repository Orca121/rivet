//! Child processes for non-interactive operations.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::RwLock;
use std::time::{Duration, Instant};

static GIT_PROGRAM: RwLock<String> = RwLock::new(String::new());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitIdentity {
    pub program: String,
    pub version: String,
}

fn path_entry(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(program))
        .find(|p| p.is_file())
}

fn validate_git(program: &str) -> Result<(), String> {
    if program.is_empty() {
        return Ok(());
    }
    let path = Path::new(program);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    #[cfg(windows)]
    let valid = name.eq_ignore_ascii_case("git.exe");
    #[cfg(not(windows))]
    let valid = name == "git";
    if !valid || !path.is_absolute() || program.chars().any(char::is_control) || !path.is_file() {
        return Err("Choose an absolute path to the Git executable.".into());
    }
    Ok(())
}

pub fn set_git_executable(program: &str) -> Result<(), String> {
    validate_git(program)?;
    let mut current = GIT_PROGRAM.write().unwrap_or_else(|e| e.into_inner());
    current.clear();
    current.push_str(program);
    Ok(())
}

fn git_at(program: &str) -> Command {
    let mut command = background_command(if program.is_empty() { "git" } else { program });
    command.env("GIT_OPTIONAL_LOCKS", "0");
    command
}

/// Check a candidate without changing the Git executable used by active repositories.
pub fn inspect_git(program: &str) -> Result<GitIdentity, String> {
    validate_git(program)?;
    let mut child = git_at(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(8) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git did not respond to --version.".into());
            }
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Git version check failed.".into());
    }
    let reply = String::from_utf8_lossy(&out.stdout);
    crate::git_compat::GitVersion::parse(&reply)?;
    let version = reply.trim()["git version ".len()..].to_owned();
    if version.len() > 100 || version.chars().any(char::is_control) {
        return Err("Invalid Git version.".into());
    }
    let program = if program.is_empty() {
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        path_entry(name).map_or_else(|| "git".into(), |p| p.to_string_lossy().into_owned())
    } else {
        program.to_owned()
    };
    Ok(GitIdentity { program, version })
}

pub fn background_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.stdin(std::process::Stdio::null());
    command
}

pub fn git_command() -> Command {
    let program = GIT_PROGRAM.read().unwrap_or_else(|e| e.into_inner());
    git_at(&program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_git_candidate_check_uses_one_native_program_without_changing_the_active_one() {
        let original = git_command().get_program().to_owned();
        let auto = inspect_git("").unwrap();
        assert!(!auto.version.is_empty());
        if Path::new(&auto.program).is_absolute() {
            let explicit = inspect_git(&auto.program).unwrap();
            assert_eq!(explicit, auto);
            assert_eq!(git_at(&auto.program).get_program(), Path::new(&auto.program).as_os_str());
        }
        for invalid in ["git --version", "git", "../git", "/path/to/absent/git", "\n"] {
            assert!(inspect_git(invalid).is_err());
        }
        assert_eq!(git_command().get_program(), original);
    }

    #[test]
    fn background_git_is_read_safe_and_captures_output() {
        let mut git = git_command();
        assert!(git
            .get_envs()
            .any(|(key, value)| key == "GIT_OPTIONAL_LOCKS" && value == Some("0".as_ref())));
        let output = git.arg("--version").output().unwrap();
        assert!(output.status.success());
        assert!(output.stdout.starts_with(b"git version "));
    }
}
