//! GitHub pull requests through the `gh` CLI.
//!
//! The application does not store a token. `gh` reads its own credential store,
//! so the integration works only when the CLI is installed and signed in.

use std::path::Path;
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
    /// Source branch.
    pub head_ref: String,
    /// Target branch.
    pub base_ref: String,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` or empty.
    pub review_decision: String,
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

fn pull_request_rows(text: &str) -> Vec<PullRequest> {
    let mut requests = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (
            Some(number),
            Some(title),
            Some(author),
            Some(state),
            Some(url),
            Some(draft),
            Some(head_ref),
            Some(base_ref),
            Some(review_decision),
        ) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        )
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
            head_ref: head_ref.to_string(),
            base_ref: base_ref.to_string(),
            review_decision: review_decision.to_string(),
        });
    }
    requests
}

/// List pull requests with `gh pr list`.
pub fn list_pull_requests(repository: &str, state: &str) -> Result<Vec<PullRequest>, String> {
    if !matches!(state, "open" | "closed" | "merged" | "all") {
        return Err(format!("invalid pull request state: {state}"));
    }
    let output = Command::new("gh")
        .args([
            "pr",
            "list",
            "--repo",
            repository,
            "--state",
            state,
            "--limit",
            "50",
            "--json",
            "number,title,author,state,url,isDraft,headRefName,baseRefName,reviewDecision",
            "--jq",
            ".[] | [.number,.title,.author.login,.state,.url,.isDraft,.headRefName,.baseRefName,(.reviewDecision // \"\")] | @tsv",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr list` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(pull_request_rows(&String::from_utf8_lossy(&output.stdout)))
}

/// Read one pull request with its reviews, checks and comments, as plain text.
pub fn pull_request_text(repository: &str, number: &str) -> Result<String, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            number,
            "--repo",
            repository,
            "--json",
            "number,title,state,body,author,url,comments,reviews,files,commits,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup,headRefName,baseRefName",
            "--jq",
            r##"("#\(.number) \(.title)\nstate: \(.state) author: \(.author.login)\nhead: \(.headRefName) -> base: \(.baseRefName)\nreview: \(.reviewDecision // "-") mergeable: \(.mergeable) merge state: \(.mergeStateStatus)\nchecks: \([.statusCheckRollup[]? | "\(.name):\(.conclusion // .state)"] | join(", "))\n\(.url)\n\n\(.body)\n\nreviews: \(.reviews | length)\n" + ([.reviews[] | "--- review \(.state) by \(.author.login):\n\(.body)"] | join("\n")) + "\n\ncomments: \(.comments | length)\n" + ([.comments[] | "--- \(.author.login):\n\(.body)"] | join("\n")) + "\n\nfiles: \(.files | length)\n" + ([.files[] | "\(.path) +\(.additions) -\(.deletions)"] | join("\n")) + "\n\ncommits: \(.commits | length)\n" + ([.commits[] | "\(.oid[0:7]) \(.messageHeadline)"] | join("\n")))"##,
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

/// Return the default branch of the remote repository.
pub fn default_branch(repository: &str) -> Result<String, String> {
    let output = Command::new("gh")
        .args([
            "repo",
            "view",
            repository,
            "--json",
            "defaultBranchRef",
            "--jq",
            ".defaultBranchRef.name",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh repo view` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() {
        return Err("`gh repo view` returned no default branch".to_string());
    }
    Ok(branch)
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

/// Create a pull request from the checked-out branch.
///
/// The branch must already exist on the remote. `gh` does not push it here.
pub fn create_pull_request(cwd: &Path, repository: &str, title: &str, body: &str, base: &str, head: &str) -> Result<String, String> {
    if title.trim().is_empty() {
        return Err("title is empty".to_string());
    }
    if base.trim().is_empty() || head.trim().is_empty() {
        return Err("base or head branch is empty".to_string());
    }
    let output = Command::new("gh")
        .args([
            "pr", "create", "--repo", repository, "--title", title, "--body", body, "--base", base, "--head", head,
        ])
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr create` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Ok(format!("created {head} -> {base}"))
    } else {
        Ok(text.lines().last().unwrap_or_default().to_string())
    }
}

/// Check out a pull request branch through `gh pr checkout`.
pub fn checkout_pull_request(cwd: &Path, number: &str) -> Result<String, String> {
    let output = Command::new("gh")
        .args(["pr", "checkout", number])
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`gh pr checkout` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Ok(if text.is_empty() { format!("checked out #{number}") } else { text })
}

/// Return the unified diff of one pull request, limited to 600 lines.
pub fn pull_request_diff(repository: &str, number: &str) -> Result<String, String> {
    let output = Command::new("gh")
        .args(["pr", "diff", number, "--repo", repository])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr diff` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let total = text.lines().count();
    let lines: Vec<&str> = text.lines().take(600).collect();
    let mut result = lines.join("\n");
    if total > 600 {
        result.push_str(&format!("\n... {total} lines total"));
    }
    Ok(result)
}

/// Post a review comment on one pull request.
pub fn review_comment(cwd: &Path, number: &str, body: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("review body is empty".to_string());
    }
    let output = Command::new("gh")
        .args(["pr", "review", number, "--comment", "--body", body])
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr review` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

/// Squash-merge one pull request and delete its branch.
pub fn merge_pull_request(cwd: &Path, number: &str) -> Result<(), String> {
    if number.trim().is_empty() {
        return Err("pull request number is empty".to_string());
    }
    let output = Command::new("gh")
        .args(["pr", "merge", number, "--squash", "--delete-branch"])
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|error| format!("start gh: {error}"))?;
    if !output.status.success() {
        return Err(format!("`gh pr merge` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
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

    #[test]
    fn rejects_an_empty_merge_number() {
        let error = merge_pull_request(Path::new("."), "").expect_err("empty number must fail");
        assert!(error.contains("number is empty"));
    }

    #[test]
    fn rejects_unknown_pull_request_states() {
        let error = list_pull_requests("Orca121/test", "draft").expect_err("unknown state must fail");
        assert!(error.contains("invalid pull request state"));
    }

    #[test]
    fn parses_pull_request_rows_and_skips_short_rows() {
        let text = "12\tFix thing\talice\tOPEN\thttps://example/12\tfalse\tfeature\tmain\tREVIEW_REQUIRED\n\
                    13\tDraft\tbob\tOPEN\thttps://example/13\ttrue\twip\tmain\t\n\
                    short\trow\n";
        let rows = pull_request_rows(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].head_ref, "feature");
        assert_eq!(rows[0].base_ref, "main");
        assert_eq!(rows[0].review_decision, "REVIEW_REQUIRED");
        assert_eq!(rows[1].draft, "true");
        assert!(rows[1].review_decision.is_empty());
    }

    #[test]
    fn rejects_empty_pull_request_titles() {
        let error = create_pull_request(Path::new("."), "Orca121/test", "  ", "", "main", "feature").expect_err("empty title must fail");
        assert!(error.contains("title is empty"));
    }
}
