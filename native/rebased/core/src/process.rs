//! Child processes for non-interactive operations.
use std::process::Command;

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
    let mut command = background_command("git");
    command.env("GIT_OPTIONAL_LOCKS", "0");
    command
}

#[cfg(test)]
mod tests {
    use super::*;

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
