//! GitHub pull requests through the `gh` CLI.
//!
//! The application does not store a token. `gh` reads its own credential store,
//! so the integration works only when the CLI is installed and signed in.

use std::process::Command;

/// One pull request row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    /// Repository-local number.
    pub number: String,
    /// Title.
    pub title: String,
    /// Author login.
    pub author: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    /// Browser URL.
    pub url: String,
    /// Draft flag as `true` or `false`.
    pub draft: String,
}

/// Return `owner/name` for a GitHub remote URL, or `None`.
pub fn repository_from_remote(url: &str) -> Option<String> {
    let rest = url.strip_prefix("git@github.com:").or_else(|| {
        url.strip_prefix("https://github.com/")
            .or_else(|| url.strip_prefix("http://github.com/"))
            .or_else(|| url.strip_prefix("ssh://git@github.com/"))
    })?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if owner.is_empty() || name.is_empty() || parts.next().is_some() {
        return None;
    }
    if !owner
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
    {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

/// List pull requests with `gh pr list`.
pub fn list_pull_requests(repository: &str) -> Result<Vec<PullRequest>, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "list",
            "--repo",
            repository,
            "--state",
            "all",
            "--limit",
            "50",
            "--json",
            "number,title,author,state,url,isDraft",
            "--jq",
            ".[] | [.number,.title,.author.login,.state,.url,.isDraft] | @tsv",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr list` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let mut requests = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.split('\t');
        let (Some(number), Some(title), Some(author), Some(state), Some(url), Some(draft)) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        requests.push(PullRequest {
            number: number.to_string(),
            title: title.to_string(),
            author: author.to_string(),
            state: state.to_string(),
            url: url.to_string(),
            draft: draft.to_string(),
        });
    }
    Ok(requests)
}

/// Read one pull request with its comments, as plain text.
pub fn pull_request_text(repository: &str, number: &str) -> Result<String, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            number,
            "--repo",
            repository,
            "--json",
            "number,title,state,body,author,url,comments",
            "--jq",
            r##""#\(.number) \(.title)\nstate: \(.state) author: \(.author.login)\n\(.url)\n\n\(.body)\n\ncomments: \(.comments | length)\n" + ([.comments[] | "--- \(.author.login):\n\(.body)"] | join("\n"))"##,
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr view` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(text.lines().take(400).collect::<Vec<_>>().join("\n"))
}

/// Post a comment on one pull request.
pub fn comment(repository: &str, number: &str, body: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("comment body is empty".to_string());
    }
    let output = Command::new("gh")
        .args(["pr", "comment", number, "--repo", repository, "--body", body])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`gh pr comment` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_remote_urls() {
        assert_eq!(
            repository_from_remote("git@github.com:Orca121/test.git"),
            Some("Orca121/test".to_string())
        );
        assert_eq!(
            repository_from_remote("https://github.com/Orca121/test"),
            Some("Orca121/test".to_string())
        );
        assert_eq!(
            repository_from_remote("ssh://git@github.com/Orca121/test.git/"),
            Some("Orca121/test".to_string())
        );
        assert_eq!(repository_from_remote("git@gitlab.com:Orca121/test.git"), None);
        assert_eq!(repository_from_remote("git@github.com:Orca121"), None);
        assert_eq!(repository_from_remote("https://github.com/Orca121/test/extra"), None);
    }
}
