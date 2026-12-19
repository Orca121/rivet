//! GitLab merge requests over the public GitLab API.
//!
//! GitLab tokens travel through a pipe to curl. Only public reads can omit authentication.

use rebased_core::settings::ReviewState;
use serde_json::Value;
use std::io::Write;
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

fn request_command(method: &str, url: &str, fields: &[(&str, &str)], authenticated: bool) -> Command {
    let mut cmd = rebased_core::process::background_command("curl");
    cmd.env_remove("GITLAB_TOKEN").args([
        "-q",
        "-sS",
        "--max-time",
        "30",
        "--proto",
        "=https",
        "--write-out",
        "\\n%{http_code}",
        "-X",
        method,
    ]);
    if authenticated {
        cmd.args(["--header", "@-"]).stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    for (name, value) in fields {
        cmd.args(["--data-urlencode", &format!("{name}={value}")]);
    }
    cmd.arg(url).stdout(Stdio::piped()).stderr(Stdio::null());
    cmd
}

fn response(bytes: &[u8]) -> Result<Value, String> {
    let end = bytes.iter().rposition(|b| *b == b'\n').ok_or("Missing GitLab response code")?;
    let status = std::str::from_utf8(&bytes[end + 1..])
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("Invalid GitLab status")?;
    if !(200..300).contains(&status) {
        return Err(format!("GitLab HTTP {status}"));
    }
    serde_json::from_slice(&bytes[..end]).map_err(|_| "Invalid GitLab JSON".into())
}

fn request(method: &str, url: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let token = std::env::var("GITLAB_TOKEN").unwrap_or_default();
    if token.trim().is_empty() && method != "GET" {
        return Err("GITLAB_TOKEN is not set".into());
    }
    if token.chars().any(char::is_control) || !url.starts_with("https://gitlab.com/api/v4/projects/") {
        return Err("Invalid GitLab request".into());
    }
    let mut child = request_command(method, url, fields, !token.is_empty())
        .spawn()
        .map_err(|e| format!("start curl: {e}"))?;
    if let Some(mut input) = child.stdin.take() {
        if writeln!(input, "PRIVATE-TOKEN: {token}").is_err() {
            drop(input);
            let _ = child.wait();
            return Err("Cannot send GitLab header".into());
        }
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!("GitLab request failed ({})", output.status));
    }
    response(&output.stdout)
}

fn encoded(project: &str) -> Result<String, String> {
    if project_from_remote(&format!("https://gitlab.com/{project}")).as_deref() != Some(project)
        || project.split('/').any(|part| matches!(part, "." | ".."))
    {
        return Err("Invalid GitLab project".into());
    }
    Ok(project.replace('/', "%2F"))
}

fn merge_request_row(item: &Value) -> Option<MergeRequest> {
    Some(MergeRequest {
        iid: item["iid"].as_u64()?.to_string(),
        title: item["title"].as_str()?.into(),
        author: item["author"]["username"].as_str().unwrap_or("-").into(),
        state: item["state"].as_str()?.into(),
        url: item["web_url"].as_str()?.into(),
        source: item["source_branch"].as_str()?.into(),
        target: item["target_branch"].as_str()?.into(),
        draft: item["draft"].as_bool().unwrap_or(false).to_string(),
    })
}

fn list_url(project: &str, filter: ReviewState, limit: u8) -> Result<String, String> {
    let state = if filter == ReviewState::Open { "opened" } else { filter.name() };
    let limit = limit.clamp(1, 100);
    Ok(format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests?state={state}&per_page={limit}&order_by=updated_at",
        encoded(project)?
    ))
}

pub fn list_merge_requests(project: &str, filter: ReviewState, limit: u8) -> Result<Vec<MergeRequest>, String> {
    let url = list_url(project, filter, limit)?;
    let json = request("GET", &url, &[])?;
    json.as_array()
        .ok_or("Invalid merge request list")?
        .iter()
        .map(|item| merge_request_row(item).ok_or_else(|| "Invalid merge request".into()))
        .collect()
}

pub fn merge_request_text(project: &str, iid: &str) -> Result<String, String> {
    validate_iid(iid)?;
    let url = format!("https://gitlab.com/api/v4/projects/{}/merge_requests/{}", encoded(project)?, iid);
    let json = request("GET", &url, &[])?;
    let row = merge_request_row(&json).ok_or("Invalid merge request")?;
    let text = format!(
        "!{} {}\nstate: {} author: {}\nsource: {} -> target: {}\nmerge: {} conflicts: {} draft: {}\npipeline: {}\n{}\n\n{}\n\nnotes: {}",
        row.iid,
        row.title,
        row.state,
        row.author,
        row.source,
        row.target,
        json["detailed_merge_status"].as_str().unwrap_or("-"),
        json["has_conflicts"],
        row.draft,
        json["pipeline"]["status"].as_str().unwrap_or("-"),
        row.url,
        json["description"].as_str().unwrap_or_default(),
        json["user_notes_count"]
    );
    Ok(text.lines().take(300).collect::<Vec<_>>().join("\n"))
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
        encoded(project)?,
        iid
    );
    let response = request("POST", &url, &[("body", body)])?;
    response["id"]
        .as_u64()
        .map(|id| id.to_string())
        .ok_or_else(|| "Missing note ID".into())
}

/// Approve one merge request.
pub fn approve_merge_request(project: &str, iid: &str) -> Result<String, String> {
    validate_iid(iid)?;
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests/{}/approve",
        encoded(project)?,
        iid
    );
    request("POST", &url, &[])?;
    Ok(format!("approved !{iid}"))
}

/// Merge one merge request immediately.
pub fn merge_merge_request(project: &str, iid: &str) -> Result<String, String> {
    validate_iid(iid)?;
    let url = format!(
        "https://gitlab.com/api/v4/projects/{}/merge_requests/{}/merge",
        encoded(project)?,
        iid
    );
    let response = request("PUT", &url, &[("merge_when_pipeline_succeeds", "false")])?;
    Ok(format!("!{iid} {}", response["state"].as_str().ok_or("Missing merge state")?))
}

/// Create a merge request from `source` into `target`.
pub fn create_merge_request(project: &str, source: &str, target: &str, title: &str, body: &str) -> Result<String, String> {
    if source.trim().is_empty() || target.trim().is_empty() {
        return Err("source or target branch is empty".to_string());
    }
    if title.trim().is_empty() {
        return Err("merge request title is empty".to_string());
    }
    let url = format!("https://gitlab.com/api/v4/projects/{}/merge_requests", encoded(project)?);
    let response = request(
        "POST",
        &url,
        &[
            ("source_branch", source),
            ("target_branch", target),
            ("title", title),
            ("description", body),
        ],
    )?;
    Ok(format!(
        "!{} {}",
        response["iid"].as_u64().ok_or("Missing IID")?,
        response["web_url"].as_str().ok_or("Missing URL")?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_gitlab_filters_use_the_service_state_and_a_bounded_limit() {
        for (filter, state) in [
            (ReviewState::Open, "opened"),
            (ReviewState::Closed, "closed"),
            (ReviewState::All, "all"),
            (ReviewState::Merged, "merged"),
        ] {
            let url = list_url("org/repo", filter, 20).unwrap();
            assert!(url.contains(&format!("?state={state}&per_page=20&")));
        }
        assert!(list_url("org/repo", ReviewState::All, 255).unwrap().contains("&per_page=100&"));
    }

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
    fn m5_gitlab_json_preserves_tabs_and_unicode() {
        let data = serde_json::json!({"iid":7,"title":"Fix\t中文","state":"opened","web_url":"example","source_branch":"topic","target_branch":"main","draft":true});
        let row = merge_request_row(&data).unwrap();
        assert_eq!(row.title, "Fix\t中文");
        assert_eq!(row.draft, "true");
        assert!(merge_request_row(&Value::Null).is_none());
    }

    #[test]
    fn m5_gitlab_rejects_redirects_and_keeps_credentials_off_argv() {
        let cmd = request_command("GET", "https://gitlab.com/api/v4/projects/group%2Frepo", &[], true);
        let args = cmd.get_args().map(|s| s.to_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(args[0], "-q");
        assert!(args.windows(2).any(|pair| pair == ["--header", "@-"]));
        assert!(!args
            .iter()
            .any(|arg| arg.contains("TOKEN") || arg.contains("-L") || arg.contains("location")));
        assert!(response(b"{}\n302").is_err());
        assert!(response(b"{}\n401").is_err());
        assert!(response(b"{}\n201").is_ok());
        assert!(encoded("group/../project").is_err());
    }

    #[test]
    #[ignore = "network: reads a public GitLab project"]
    fn lists_public_merge_requests() {
        let rows = list_merge_requests("gitlab-org/gitlab", ReviewState::All, 50).expect("list merge requests");
        assert!(!rows.is_empty());
    }
}
