//! GitLab merge requests over the public GitLab API.
//!
//! Reads use `curl` and `jq`. A token from `GITLAB_TOKEN` is sent when set;
//! public projects work without one. Writes need the token and use the same
//! API through `curl`: comment, create, approve and merge.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One merge request row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    /// Project-local number.
    pub iid: String,
    /// Title.
    pub title: String,
    /// Author username.
    pub author: String,
    /// `opened`, `closed`, `merged` or `locked`.
    pub state: String,
    /// Browser URL.
    pub url: String,
    /// Source branch.
    pub source: String,
    /// Target branch.
    pub target: String,
    /// Draft flag as `true` or `false`.
    pub draft: String,
}

/// Return the checked-out branch name.
pub fn current_branch(cwd: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("start git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`git rev-parse` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() || branch == "HEAD" {
        return Err("detached HEAD; check out a branch first".to_string());
    }
    Ok(branch)
}

/// Return the remote default branch, falling back to `main`.
pub fn default_branch(cwd: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Some(text.strip_prefix("origin/").unwrap_or(&text).to_string())
}

/// Return the project path for a gitlab.com remote URL, or `None`.
///
/// Nested groups such as `group/subgroup/project` are accepted. Self-managed
/// GitLab hosts are not parsed.
pub fn project_from_remote(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("git@gitlab.com:")
        .or_else(|| url.strip_prefix("https://gitlab.com/"))
        .or_else(|| url.strip_prefix("http://gitlab.com/"))
        .or_else(|| url.strip_prefix("ssh://git@gitlab.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    if parts.iter().any(|part| {
        part.is_empty()
            || !part
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    }) {
        return None;
    }
    Some(parts.join("/"))
}

/// Locate `jq`. On Windows the winget package does not update the PATH of an
/// already running shell, so search its package directory as a fallback.
fn jq_path() -> String {
    if Command::new("jq").arg("--version").output().is_ok() {
        return "jq".to_string();
    }
    if let Ok(configured) = std::env::var("JQ") {
        if !configured.is_empty() && Path::new(&configured).is_file() {
            return configured;
        }
    }
    let base = std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Microsoft").join("WinGet").join("Packages"));
    if let Some(base) = base {
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("jqlang.jq") {
                    let candidate = entry.path().join("jq.exe");
                    if candidate.is_file() {
                        return candidate.display().to_string();
                    }
                }
            }
        }
    }
    "jq".to_string()
}

fn json_filter(input: &[u8], filter: &str) -> Result<String, String> {
    let mut child = Command::new(jq_path())
        .args(["-r", filter])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("start jq: {error}"))?;
    child
        .stdin
        .as_mut()
        .ok_or_else(|| "jq stdin is unavailable".to_string())?
        .write_all(input)
        .map_err(|error| format!("write jq: {error}"))?;
    let output = child.wait_with_output().map_err(|error| format!("wait jq: {error}"))?;
    if !output.status.success() {
        return Err(format!("jq failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut command = Command::new("curl");
    command.args(["-fsSL", "--max-time", "20"]);
    if let Ok(token) = std::env::var("GITLAB_TOKEN") {
        if !token.is_empty() {
            command.args(["-H", &format!("PRIVATE-TOKEN: {token}")]);
        }
    }
    let output = command.arg(url).output().map_err(|error| format!("start curl: {error}"))?;
    if !output.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(output.stdout)
}

fn encoded(project: &str) -> String {
    project.replace('/', "%2F")
}

fn merge_request_rows(text: &str) -> Vec<MergeRequest> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(iid), Some(title), Some(author), Some(state), Some(url), Some(source), Some(target), Some(draft)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        rows.push(MergeRequest {
            iid: iid.to_string(),
            title: title.to_string(),
            author: author.to_string(),
            state: state.to_string(),
            url: url.to_string(),
            source: source.to_string(),
            target: target.to_string(),
            draft: draft.to_string(),
        });
    }
    rows
}

/// List up to 50 merge requests from the project, newest first.
pub fn list_merge_requests(project: &str) -> Result<Vec<MergeRequest>, String> {
    if project.split('/').count() < 2 {
        return Err(format!("invalid GitLab project: {project}"));
    }
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests?state=all&per_page=50&order_by=updated_at",
        encoded(project)
    );
    let body = get(&url)?;
    let text = json_filter(
        &body,
        ".[] | [.iid,.title,.author.username,.state,.web_url,.source_branch,.target_branch,.draft] | @tsv",
    )?;
    Ok(merge_request_rows(&text))
}

/// Read one merge request as plain text, limited to 300 lines.
pub fn merge_request_text(project: &str, iid: &str) -> Result<String, String> {
    let url = format!("https://gitlab.com/api/v4/projects/{}/merge_requests/{}", encoded(project), iid);
    let body = get(&url)?;
    let filter = r##""#\(.iid) \(.title)\nstate: \(.state) author: \(.author.username)\nsource: \(.source_branch) -> target: \(.target_branch)\nmerge: \(.detailed_merge_status) conflicts: \(.has_conflicts) draft: \(.draft)\npipeline: \(.pipeline.status // "-")\n\(.web_url)\n\n\(.description // "")\n\nnotes: \(.user_notes_count)""##;
    let text = json_filter(&body, filter)?;
    Ok(text.lines().take(300).collect::<Vec<_>>().join("\n"))
}

fn token() -> Result<String, String> {
    let token = std::env::var("GITLAB_TOKEN").map_err(|_| "GITLAB_TOKEN is not set".to_string())?;
    if token.trim().is_empty() {
        return Err("GITLAB_TOKEN is empty".to_string());
    }
    Ok(token)
}

fn write_request(method: &str, url: &str, fields: &[(&str, &str)]) -> Result<String, String> {
    let token = token()?;
    let mut command = Command::new("curl");
    command.args(["-fsSL", "--max-time", "30", "-X", method, "-H", &format!("PRIVATE-TOKEN: {token}")]);
    for (name, value) in fields {
        command.args(["--data-urlencode", &format!("{name}={value}")]);
    }
    let output = command.arg(url).output().map_err(|error| format!("start curl: {error}"))?;
    if !output.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn validate_iid(iid: &str) -> Result<(), String> {
    if iid.trim().is_empty() || !iid.chars().all(|character| character.is_ascii_digit()) {
        return Err(format!("invalid merge request iid: {iid}"));
    }
    Ok(())
}

/// Add a comment to one merge request. The token must have `api` scope.
pub fn comment_merge_request(project: &str, iid: &str, body: &str) -> Result<String, String> {
    validate_iid(iid)?;
    if body.trim().is_empty() {
        return Err("comment body is empty".to_string());
    }
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests/{}/notes",
        encoded(project),
        iid
    );
    let response = write_request("POST", &url, &[("body", body)])?;
    json_filter(response.as_bytes(), ".id")
}

/// Approve one merge request.
pub fn approve_merge_request(project: &str, iid: &str) -> Result<String, String> {
    validate_iid(iid)?;
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests/{}/approve",
        encoded(project),
        iid
    );
    let response = write_request("POST", &url, &[])?;
    json_filter(response.as_bytes(), "\"approved \\(.merge_request_iid)\"")
}

/// Merge one merge request immediately.
pub fn merge_merge_request(project: &str, iid: &str) -> Result<String, String> {
    validate_iid(iid)?;
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests/{}/merge",
        encoded(project),
        iid
    );
    let response = write_request("PUT", &url, &[("merge_when_pipeline_succeeds", "false")])?;
    json_filter(response.as_bytes(), "\"merged \\(.iid) \\(.state)\"")
}

/// Create a merge request from `source` into `target`.
pub fn create_merge_request(project: &str, source: &str, target: &str, title: &str, body: &str) -> Result<String, String> {
    if source.trim().is_empty() || target.trim().is_empty() {
        return Err("source or target branch is empty".to_string());
    }
    if title.trim().is_empty() {
        return Err("merge request title is empty".to_string());
    }
    let url = format!("https://gitlab.com/api/v4/projects/{}/merge_requests", encoded(project));
    let response = write_request(
        "POST",
        &url,
        &[
            ("source_branch", source),
            ("target_branch", target),
            ("title", title),
            ("description", body),
        ],
    )?;
    json_filter(response.as_bytes(), "\"!\\(.iid) \\(.web_url)\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gitlab_remote_urls() {
        assert_eq!(
            project_from_remote("git@gitlab.com:gitlab-org/gitlab.git"),
            Some("gitlab-org/gitlab".to_string())
        );
        assert_eq!(
            project_from_remote("https://gitlab.com/gitlab-org/gitlab"),
            Some("gitlab-org/gitlab".to_string())
        );
        assert_eq!(
            project_from_remote("ssh://git@gitlab.com/group/sub/project.git/"),
            Some("group/sub/project".to_string())
        );
        assert_eq!(project_from_remote("git@gitlab.com:onlyowner"), None);
        assert_eq!(project_from_remote("git@github.com:owner/name.git"), None);
        assert_eq!(project_from_remote("https://gitlab.com/owner/name/extra?x=1"), None);
    }

    #[test]
    fn rejects_write_calls_without_a_valid_target() {
        assert_eq!(validate_iid("7"), Ok(()));
        assert!(validate_iid("../7").is_err());
        assert!(validate_iid("").is_err());
    }

    #[test]
    fn parses_merge_request_rows_and_skips_short_rows() {
        let text = "7\tFix thing\talice\topened\thttps://gitlab/mr/7\tsource\ttarget\tfalse\n\
                    8\tDraft\tbob\topened\thttps://gitlab/mr/8\twip\tmain\ttrue\n\
                    short\trow\n";
        let rows = merge_request_rows(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].iid, "7");
        assert_eq!(rows[0].source, "source");
        assert_eq!(rows[1].draft, "true");
    }

    #[test]
    #[ignore = "network: reads a public GitLab project"]
    fn lists_public_merge_requests() {
        let rows = list_merge_requests("gitlab-org/gitlab").expect("list merge requests");
        assert!(!rows.is_empty());
    }
}
