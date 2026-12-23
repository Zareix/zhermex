use std::collections::HashSet;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use zhermex_core::code::{
    CodeTracker, TrackedBranch, TrackedComment, TrackedIssue, TrackedOpenPr, TrackedPrState,
    TrackedPullRequestSummary, TrackedRepoSnapshot, TrackerConnectionStatus,
};
use zhermex_core::{Result, ZhermexError};

const GITHUB_API_BASE: &str = "https://api.github.com";
const REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_BRANCH_PAGES: u32 = 5;
const MAX_OPEN_PR_PAGES: u32 = 20;
const MAX_CLOSED_PR_PAGES: u32 = 2;
const MAX_GRAPHQL_PAGES: u32 = 10;

/// Native GitHub REST + GraphQL implementation of `CodeTracker` (no `gh` CLI dependency).
pub struct GitHubCodeTracker {
    token: String,
    client: reqwest::Client,
}

impl GitHubCodeTracker {
    pub fn new(token: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .expect("failed to build GitHub HTTP client");
        Self { token, client }
    }

    fn apply_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.bearer_auth(&self.token)
            .header("User-Agent", "zhermex")
            .header("Accept", "application/vnd.github+json")
    }

    async fn get_json(&self, url: &str) -> Result<Value> {
        let resp = self
            .apply_headers(self.client.get(url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!("GitHub request failed: {}", e.without_url()))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ZhermexError::Tool(format!(
                "GitHub API returned HTTP {}: {}",
                status.as_u16(),
                excerpt(&body)
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| ZhermexError::Tool(format!("invalid GitHub JSON response: {e}")))
    }

    async fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let resp = self
            .apply_headers(self.client.post(format!("{GITHUB_API_BASE}/graphql")))
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!(
                    "GitHub GraphQL request failed: {}",
                    e.without_url()
                ))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ZhermexError::Tool(format!(
                "GitHub GraphQL returned HTTP {}: {}",
                status.as_u16(),
                excerpt(&body)
            )));
        }
        serde_json::from_str::<Value>(&body)
            .map_err(|e| ZhermexError::Tool(format!("invalid GitHub GraphQL response: {e}")))
    }
}

fn excerpt(body: &str) -> String {
    body.trim().chars().take(300).collect()
}

fn valid_repo_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.contains("..")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn parse_repo(repo: &str) -> Result<(&str, &str)> {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return Err(ZhermexError::Validation(format!(
            "invalid repository '{repo}' (expected 'owner/name')"
        )));
    };
    if !valid_repo_part(owner) || !valid_repo_part(name) || name.contains('/') {
        return Err(ZhermexError::Validation(format!(
            "invalid repository '{repo}' (expected 'owner/name')"
        )));
    }
    Ok((owner, name))
}

fn parse_rfc3339(value: Option<&str>) -> Option<DateTime<Utc>> {
    value
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn encode_branch_path(branch: &str) -> String {
    branch
        .split('/')
        .map(percent_encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

/// True when a GitHub login/author typename denotes a bot account.
pub fn is_bot_author(login: &str, typename: Option<&str>) -> bool {
    if typename.is_some_and(|t| t.eq_ignore_ascii_case("Bot")) {
        return true;
    }
    let lower = login.trim().to_ascii_lowercase();
    lower.ends_with("[bot]") || matches!(lower.as_str(), "app/renovate" | "renovate" | "dependabot")
}

fn parse_open_pr_node(node: &Value, fallback_closing: Option<u64>) -> Option<TrackedOpenPr> {
    let number = node.get("number").and_then(Value::as_u64)?;
    let mut closing_issue_numbers: Vec<u64> = node
        .pointer("/closingIssuesReferences/nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|n| n.get("number").and_then(Value::as_u64))
                .collect()
        })
        .unwrap_or_default();
    if let Some(issue_number) = fallback_closing
        && !closing_issue_numbers.contains(&issue_number)
    {
        closing_issue_numbers.push(issue_number);
    }
    Some(TrackedOpenPr {
        number,
        title: node
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        url: node
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        head_ref: node
            .get("headRefName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        body: node
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        closing_issue_numbers,
    })
}

fn parse_issue_node(node: &Value) -> Option<TrackedIssue> {
    let number = node.get("number").and_then(Value::as_u64)?;
    let author_node = node.get("author");
    let author_login = author_node
        .and_then(|a| a.get("login"))
        .and_then(Value::as_str)
        .unwrap_or("ghost")
        .to_string();
    let author_typename = author_node
        .and_then(|a| a.get("__typename"))
        .and_then(Value::as_str);
    let author_is_bot = is_bot_author(&author_login, author_typename);
    let labels = node
        .pointer("/labels/nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|n| n.get("name").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let blocked_by_open = node
        .pointer("/blockedBy/nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter(|n| {
                    n.get("state")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("OPEN"))
                })
                .filter_map(|n| n.get("number").and_then(Value::as_u64))
                .collect()
        })
        .unwrap_or_default();
    let linked_open_prs = node
        .pointer("/closedByPullRequestsReferences/nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|n| parse_open_pr_node(n, Some(number)))
                .collect()
        })
        .unwrap_or_default();

    let mut human_comments_count = 0usize;
    let mut last_human_comment: Option<TrackedComment> = None;
    if let Some(nodes) = node.pointer("/comments/nodes").and_then(Value::as_array) {
        for comment in nodes {
            let author_node = comment.get("author");
            let login = author_node
                .and_then(|a| a.get("login"))
                .and_then(Value::as_str)
                .unwrap_or("ghost");
            let typename = author_node
                .and_then(|a| a.get("__typename"))
                .and_then(Value::as_str);
            if is_bot_author(login, typename) {
                continue;
            }
            let Some(created_at) = parse_rfc3339(comment.get("createdAt").and_then(Value::as_str))
            else {
                continue;
            };
            human_comments_count += 1;
            let candidate = TrackedComment {
                author: login.to_string(),
                is_bot: false,
                created_at,
            };
            if last_human_comment
                .as_ref()
                .is_none_or(|current| candidate.created_at > current.created_at)
            {
                last_human_comment = Some(candidate);
            }
        }
    }

    Some(TrackedIssue {
        number,
        title: node
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        url: node
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        author: author_login,
        author_is_bot,
        labels,
        blocked_by_open,
        linked_open_prs,
        human_comments_count,
        last_human_comment,
    })
}

fn graphql_query(include_blocked_by: bool) -> String {
    let blocked_by = if include_blocked_by {
        "blockedBy(first: 20) { nodes { number state } }"
    } else {
        ""
    };
    format!(
        r#"query($owner: String!, $name: String!, $issuesCursor: String, $prsCursor: String) {{
  repository(owner: $owner, name: $name) {{
    defaultBranchRef {{ name }}
    issues(states: OPEN, first: 100, after: $issuesCursor, orderBy: {{field: CREATED_AT, direction: ASC}}) {{
      pageInfo {{ hasNextPage endCursor }}
      nodes {{
        number
        title
        url
        author {{ login __typename }}
        labels(first: 50) {{ nodes {{ name }} }}
        {blocked_by}
        closedByPullRequestsReferences(first: 20, includeClosedPrs: false) {{
          nodes {{ number title url headRefName body }}
        }}
        comments(last: 20) {{
          nodes {{ author {{ login __typename }} createdAt }}
        }}
      }}
    }}
    pullRequests(states: OPEN, first: 100, after: $prsCursor) {{
      pageInfo {{ hasNextPage endCursor }}
      nodes {{
        number
        title
        url
        headRefName
        body
        closingIssuesReferences(first: 20) {{ nodes {{ number }} }}
      }}
    }}
  }}
}}"#
    )
}

fn graphql_errors(response: &Value) -> Vec<String> {
    response
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|e| e.get("message").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[async_trait]
impl CodeTracker for GitHubCodeTracker {
    fn kind(&self) -> &'static str {
        "github"
    }

    async fn test_connection(&self) -> Result<TrackerConnectionStatus> {
        let resp = match self
            .apply_headers(self.client.get(format!("{GITHUB_API_BASE}/user")))
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) => {
                return Ok(TrackerConnectionStatus {
                    ok: false,
                    kind: "github".to_string(),
                    identity: None,
                    detail: None,
                    error: Some(format!("GitHub request failed: {}", e.without_url())),
                });
            }
        };
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Ok(TrackerConnectionStatus {
                ok: false,
                kind: "github".to_string(),
                identity: None,
                detail: None,
                error: Some(format!(
                    "GitHub API returned HTTP {}: {}",
                    status.as_u16(),
                    excerpt(&body)
                )),
            });
        }
        let parsed: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(e) => {
                return Ok(TrackerConnectionStatus {
                    ok: false,
                    kind: "github".to_string(),
                    identity: None,
                    detail: None,
                    error: Some(format!("invalid GitHub user response: {e}")),
                });
            }
        };
        Ok(TrackerConnectionStatus {
            ok: true,
            kind: "github".to_string(),
            identity: parsed
                .get("login")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            detail: Some("GitHub API reachable".to_string()),
            error: None,
        })
    }

    async fn scan_repo(&self, repo: &str) -> Result<TrackedRepoSnapshot> {
        let (owner, name) = parse_repo(repo)?;
        let mut include_blocked_by = true;
        let mut default_branch: Option<String> = None;
        let mut issues: Vec<TrackedIssue> = Vec::new();
        let mut open_prs: Vec<TrackedOpenPr> = Vec::new();
        let mut issues_done = false;
        let mut prs_done = false;
        let mut issues_cursor: Option<String> = None;
        let mut prs_cursor: Option<String> = None;

        for _ in 0..MAX_GRAPHQL_PAGES {
            if issues_done && prs_done {
                break;
            }
            let variables = json!({
                "owner": owner,
                "name": name,
                "issuesCursor": if issues_done { Value::Null } else { issues_cursor.clone().map_or(Value::Null, Value::String) },
                "prsCursor": if prs_done { Value::Null } else { prs_cursor.clone().map_or(Value::Null, Value::String) },
            });
            let mut response = self
                .graphql(&graphql_query(include_blocked_by), variables.clone())
                .await?;
            let mut errors = graphql_errors(&response);
            if include_blocked_by
                && errors
                    .iter()
                    .any(|e| e.to_ascii_lowercase().contains("blockedby"))
            {
                include_blocked_by = false;
                response = self.graphql(&graphql_query(false), variables).await?;
                errors = graphql_errors(&response);
            }
            if !errors.is_empty() {
                return Err(ZhermexError::Tool(format!(
                    "GitHub GraphQL errors: {}",
                    errors.join("; ")
                )));
            }
            let repository = response
                .pointer("/data/repository")
                .filter(|v| !v.is_null())
                .ok_or_else(|| ZhermexError::NotFound(format!("repository '{repo}' not found")))?;
            if default_branch.is_none() {
                default_branch = Some(
                    repository
                        .pointer("/defaultBranchRef/name")
                        .and_then(Value::as_str)
                        .unwrap_or("main")
                        .to_string(),
                );
            }
            if !issues_done {
                if let Some(nodes) = repository
                    .pointer("/issues/nodes")
                    .and_then(Value::as_array)
                {
                    issues.extend(nodes.iter().filter_map(parse_issue_node));
                }
                let page_info = repository.pointer("/issues/pageInfo");
                let has_next = page_info
                    .and_then(|p| p.get("hasNextPage"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let next_cursor = page_info
                    .and_then(|p| p.get("endCursor"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                match next_cursor {
                    Some(cursor) if has_next => issues_cursor = Some(cursor),
                    _ => issues_done = true,
                }
            }
            if !prs_done {
                if let Some(nodes) = repository
                    .pointer("/pullRequests/nodes")
                    .and_then(Value::as_array)
                {
                    open_prs.extend(nodes.iter().filter_map(|n| parse_open_pr_node(n, None)));
                }
                let page_info = repository.pointer("/pullRequests/pageInfo");
                let has_next = page_info
                    .and_then(|p| p.get("hasNextPage"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let next_cursor = page_info
                    .and_then(|p| p.get("endCursor"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                match next_cursor {
                    Some(cursor) if has_next => prs_cursor = Some(cursor),
                    _ => prs_done = true,
                }
            }
        }

        Ok(TrackedRepoSnapshot {
            repo: repo.trim().to_string(),
            default_branch: default_branch.unwrap_or_else(|| "main".to_string()),
            issues,
            open_prs,
        })
    }

    async fn list_branches(&self, repo: &str) -> Result<Vec<TrackedBranch>> {
        let (owner, name) = parse_repo(repo)?;
        let mut out = Vec::new();
        for page in 1..=MAX_BRANCH_PAGES {
            let url =
                format!("{GITHUB_API_BASE}/repos/{owner}/{name}/branches?per_page=100&page={page}");
            let body = self.get_json(&url).await?;
            let Some(items) = body.as_array() else {
                break;
            };
            if items.is_empty() {
                break;
            }
            for item in items {
                let Some(branch_name) = item.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let protected = item
                    .get("protected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let managed = is_managed_branch_name(branch_name);
                let mut committed_at = None;
                if managed
                    && let Some(sha) = item
                        .pointer("/commit/sha")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    let commit_url =
                        format!("{GITHUB_API_BASE}/repos/{owner}/{name}/commits/{sha}");
                    if let Ok(commit) = self.get_json(&commit_url).await {
                        committed_at = parse_rfc3339(
                            commit
                                .pointer("/commit/committer/date")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    commit
                                        .pointer("/commit/author/date")
                                        .and_then(Value::as_str)
                                }),
                        );
                    }
                }
                out.push(TrackedBranch {
                    name: branch_name.to_string(),
                    protected,
                    committed_at,
                });
            }
            if items.len() < 100 {
                break;
            }
        }
        Ok(out)
    }

    async fn list_pull_requests(&self, repo: &str) -> Result<Vec<TrackedPullRequestSummary>> {
        let (owner, name) = parse_repo(repo)?;
        let mut out: Vec<TrackedPullRequestSummary> = Vec::new();
        let mut seen: HashSet<u64> = HashSet::new();
        let mut push_page = |body: Value| {
            for item in body.as_array().into_iter().flatten() {
                if let Some(pr) = parse_pr_summary(item)
                    && seen.insert(pr.number)
                {
                    out.push(pr);
                }
            }
        };

        for page in 1..=MAX_OPEN_PR_PAGES {
            let url = format!(
                "{GITHUB_API_BASE}/repos/{owner}/{name}/pulls?state=open&per_page=100&page={page}"
            );
            let body = self.get_json(&url).await?;
            let count = body.as_array().map_or(0, Vec::len);
            push_page(body);
            if count < 100 {
                break;
            }
        }
        for page in 1..=MAX_CLOSED_PR_PAGES {
            let url = format!(
                "{GITHUB_API_BASE}/repos/{owner}/{name}/pulls?state=closed&per_page=100&sort=updated&direction=desc&page={page}"
            );
            let body = self.get_json(&url).await?;
            let count = body.as_array().map_or(0, Vec::len);
            push_page(body);
            if count < 100 {
                break;
            }
        }
        Ok(out)
    }

    async fn delete_branch(&self, repo: &str, branch: &str) -> Result<()> {
        let (owner, name) = parse_repo(repo)?;
        let trimmed = branch.trim();
        if !is_managed_branch_name(trimmed) {
            return Err(ZhermexError::Validation(format!(
                "refusing to delete unmanaged branch '{branch}'"
            )));
        }
        let encoded = encode_branch_path(trimmed);
        let url = format!("{GITHUB_API_BASE}/repos/{owner}/{name}/git/refs/heads/{encoded}");
        let resp = self
            .apply_headers(self.client.delete(&url))
            .send()
            .await
            .map_err(|e| {
                ZhermexError::Tool(format!(
                    "GitHub delete branch request failed: {}",
                    e.without_url()
                ))
            })?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ZhermexError::Tool(format!(
                "GitHub branch delete returned HTTP {}: {}",
                status.as_u16(),
                excerpt(&body)
            )));
        }
        Ok(())
    }
}

fn parse_pr_summary(item: &Value) -> Option<TrackedPullRequestSummary> {
    let number = item.get("number").and_then(Value::as_u64)?;
    let head_ref = item
        .pointer("/head/ref")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let raw_state = item.get("state").and_then(Value::as_str).unwrap_or("open");
    let state = if raw_state.eq_ignore_ascii_case("open") {
        TrackedPrState::Open
    } else if item.get("merged_at").is_some_and(|v| !v.is_null()) {
        TrackedPrState::Merged
    } else {
        TrackedPrState::Closed
    };
    Some(TrackedPullRequestSummary {
        number,
        head_ref,
        state,
        updated_at: parse_rfc3339(item.get("updated_at").and_then(Value::as_str)),
    })
}

fn is_managed_branch_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains("..")
        || name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#'))
    {
        return false;
    }
    if let Some(rest) = name.strip_prefix("t3/") {
        return !rest.is_empty()
            && rest
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
    }
    let Some(rest) = name.strip_prefix("screenshots/pr-") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_bot_authors() {
        assert!(is_bot_author("renovate[bot]", None));
        assert!(is_bot_author("some-app", Some("Bot")));
        assert!(is_bot_author("app/renovate", None));
        assert!(is_bot_author("dependabot", None));
        assert!(!is_bot_author("raphaelgc", Some("User")));
    }

    #[test]
    fn identifies_managed_branches() {
        assert!(is_managed_branch_name("t3/issue-1"));
        assert!(is_managed_branch_name("t3/issue-1-add-thing"));
        assert!(is_managed_branch_name("screenshots/pr-42"));
        assert!(!is_managed_branch_name("screenshots/pr-abc"));
        assert!(!is_managed_branch_name("feature/foo"));
        assert!(!is_managed_branch_name(""));
        assert!(!is_managed_branch_name("t3/"));
        assert!(!is_managed_branch_name("t3/../main"));
        assert!(!is_managed_branch_name("t3/./x"));
        assert!(!is_managed_branch_name("t3//x"));
        assert!(!is_managed_branch_name("/t3/x"));
        assert!(!is_managed_branch_name("t3/x/"));
        assert!(!is_managed_branch_name("t3/x y"));
        assert!(!is_managed_branch_name("t3/x?y"));
        assert!(!is_managed_branch_name("t3/x#y"));
        assert!(!is_managed_branch_name("main"));
    }

    #[test]
    fn parses_repo_slug() {
        assert_eq!(parse_repo("acme/app").unwrap(), ("acme", "app"));
        assert_eq!(
            parse_repo("acme.name/app_repo-1").unwrap(),
            ("acme.name", "app_repo-1")
        );
        assert!(parse_repo("acme").is_err());
        assert!(parse_repo("acme/app/extra").is_err());
        assert!(parse_repo("acme/app?x").is_err());
        assert!(parse_repo("acme/app#x").is_err());
        assert!(parse_repo("acme/..").is_err());
        assert!(parse_repo("../app").is_err());
        assert!(parse_repo(".").is_err());
        assert!(parse_repo("/app").is_err());
        assert!(parse_repo("acme/").is_err());
        assert!(parse_repo("ac me/app").is_err());
    }

    #[test]
    fn encodes_branch_paths_segment_by_segment() {
        assert_eq!(encode_branch_path("t3/issue-1"), "t3/issue-1");
        assert_eq!(encode_branch_path("screenshots/pr-42"), "screenshots/pr-42");
        assert_eq!(encode_branch_path("t3/a b/c?d"), "t3/a%20b/c%3Fd");
    }
}
