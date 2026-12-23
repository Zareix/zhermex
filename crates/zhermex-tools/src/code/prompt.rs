use zhermex_core::code::EvaluatedIssue;
use zhermex_storage::CodeIssueLaunchRecord;

/// Builds the worker prompt for a tracked issue.
///
/// Raw comment bodies are deliberately never embedded: the worker fetches them
/// itself via `gh issue view --comments`.
pub fn build_issue_prompt(
    issue: &EvaluatedIssue,
    previous_launch: Option<&CodeIssueLaunchRecord>,
) -> String {
    let mut out = String::new();

    out.push_str(&format!(
        "# Issue {}#{} — {}\n\n",
        issue.repo, issue.number, issue.title
    ));
    out.push_str(&format!("- URL: {}\n", issue.url));
    out.push_str(&format!("- Worker project: `{}`\n", issue.t3_project));
    out.push_str(&format!("- Base ref: `{}`\n", issue.base_ref));
    out.push_str(&format!("- Tier: `{}`\n\n", issue.tier.as_str()));

    out.push_str("## Issue & comments\n\n");
    if issue.human_comments_count == 0 {
        out.push_str("There are currently no comments on the issue.\n\n");
    } else {
        out.push_str(&format!(
            "This issue has {} recent human comment(s) (bot comments excluded). \
Comments take priority over the issue body when they conflict.\n\n",
            issue.human_comments_count
        ));
    }
    out.push_str(&format!(
        "Fetch the issue and read its comments with:\n\n```bash\ngh issue view {} -R {} --comments\n```\n\n",
        issue.number, issue.repo
    ));

    if issue.is_relaunch {
        out.push_str("## Relaunch context\n\n");
        let launched_at = previous_launch
            .map(|l| l.launched_at.as_str())
            .filter(|s| !s.trim().is_empty())
            .or(issue.launched_at.as_deref())
            .unwrap_or("unknown");
        let author = issue
            .last_human_comment_author
            .as_deref()
            .unwrap_or("unknown");
        let commented_at = issue.last_human_comment_at.as_deref().unwrap_or("unknown");
        out.push_str(&format!(
            "This issue was previously launched at `{launched_at}`. \
A new human comment was posted after that launch by `{author}` at `{commented_at}`.\n\n"
        ));
        if let Some(thread_id) = previous_launch
            .and_then(|l| l.thread_id.as_deref())
            .or(issue.thread_id.as_deref())
            .filter(|s| !s.is_empty())
        {
            out.push_str(&format!("Previous worker thread: `{thread_id}`.\n\n"));
        }
        out.push_str(
            "Before writing any code, inspect already-pushed work — existing pull requests, \
`t3/*` branches, and recent commits — and continue from it instead of duplicating or \
overwriting it.\n\n",
        );
    }

    out.push_str("## Expected workflow\n\n");
    out.push_str(&format!(
        "1. Read the issue body and all comments (`gh issue view {} -R {} --comments`); comments take priority over the body.\n",
        issue.number, issue.repo
    ));
    out.push_str(
        "2. Inspect the repository state and existing branches/PRs before changing anything.\n",
    );
    out.push_str("3. Implement the fix or feature described by the issue and its comments.\n");
    out.push_str(
        "4. Test the change: run unit tests, lint, and build. For UI or browser-visible changes, \
verify live in the browser with the `preview_*` tools and capture screenshots when visual.\n",
    );
    out.push_str(&format!(
        "5. Commit and push to a dedicated branch (prefer `t3/issue-{}-<slug>`).\n",
        issue.number
    ));
    out.push_str(&format!(
        "6. Open a pull request whose description references `Closes #{}` via `gh pr create` \
(attaching any screenshots natively with `--attach <file>` and referencing them inline in the body), \
then link the created PR to this T3 thread using `link_pull_request`.\n",
        issue.number
    ));
    out.push_str("7. Wait for CI checks to pass and fix any failures.\n");
    out.push_str(
        "8. Do NOT open a pull request if you are blocked or cannot complete and test the change; \
report the blocker clearly instead.\n",
    );

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zhermex_core::code::{CodeIssueStatus, CodeTier};

    fn issue_fixture() -> EvaluatedIssue {
        EvaluatedIssue {
            repo: "acme/app".to_string(),
            t3_project: "app".to_string(),
            base_ref: "origin/main".to_string(),
            number: 68,
            title: "Integrate Code".to_string(),
            url: "https://github.com/acme/app/issues/68".to_string(),
            author: "alice".to_string(),
            labels: vec![],
            status: CodeIssueStatus::Eligible,
            status_reason: None,
            tier: CodeTier::Low,
            model: "opencode:model".to_string(),
            human_comments_count: 0,
            last_human_comment_author: None,
            last_human_comment_at: None,
            open_pr_number: None,
            open_pr_url: None,
            blocked_by: vec![],
            launched_at: None,
            launch_count: 0,
            environment_id: None,
            thread_id: None,
            thread_url: None,
            last_error: None,
            is_relaunch: false,
        }
    }

    fn launch_fixture() -> CodeIssueLaunchRecord {
        CodeIssueLaunchRecord {
            id: "id-1".to_string(),
            repo: "acme/app".to_string(),
            issue_number: 68,
            issue_title: "Integrate Code".to_string(),
            issue_url: "https://github.com/acme/app/issues/68".to_string(),
            status: "launched".to_string(),
            tier: "low".to_string(),
            model: "opencode:model".to_string(),
            t3_project: "app".to_string(),
            environment_id: Some("env-1".to_string()),
            thread_id: Some("thr-old".to_string()),
            error: None,
            launched_at: "2026-12-20T08:00:00Z".to_string(),
            last_human_comment_at: Some("2026-12-19T10:00:00Z".to_string()),
            launch_count: 1,
            updated_at: "2026-12-20T08:00:00Z".to_string(),
        }
    }

    #[test]
    fn prompt_instructs_gh_comments_and_never_embeds_bodies() {
        let mut issue = issue_fixture();
        issue.human_comments_count = 3;
        let prompt = build_issue_prompt(&issue, None);
        assert!(prompt.contains("3 recent human comment(s)"));
        assert!(prompt.contains("gh issue view 68 -R acme/app --comments"));
        assert!(prompt.contains("Comments take priority over the issue body"));
        assert!(prompt.contains("Closes #68"));
        assert!(prompt.contains("gh pr create"));
        assert!(prompt.contains("--attach"));
        assert!(prompt.contains("link_pull_request"));
        assert!(!prompt.contains("screenshots/pr-68"));
        assert!(prompt.contains("preview_*"));
        assert!(prompt.contains("Do NOT open a pull request"));
        assert!(!prompt.contains("## Relaunch context"));
    }

    #[test]
    fn prompt_states_when_there_are_no_comments() {
        let issue = issue_fixture();
        let prompt = build_issue_prompt(&issue, None);
        assert!(prompt.contains("There are currently no comments on the issue."));
        assert!(prompt.contains("gh issue view 68 -R acme/app --comments"));
    }

    #[test]
    fn relaunch_prompt_mentions_previous_launch_and_comment_metadata() {
        let mut issue = issue_fixture();
        issue.human_comments_count = 2;
        issue.is_relaunch = true;
        issue.status = CodeIssueStatus::RelaunchDue;
        issue.launched_at = Some("2026-12-20T08:00:00Z".to_string());
        issue.last_human_comment_author = Some("bob".to_string());
        issue.last_human_comment_at = Some("2026-12-21T09:30:00Z".to_string());
        let launch = launch_fixture();

        let prompt = build_issue_prompt(&issue, Some(&launch));
        assert!(prompt.contains("## Relaunch context"));
        assert!(prompt.contains("2026-12-20T08:00:00Z"));
        assert!(prompt.contains("`bob`"));
        assert!(prompt.contains("2026-12-21T09:30:00Z"));
        assert!(prompt.contains("thr-old"));
        assert!(prompt.contains("t3/*"));
        assert!(prompt.contains("existing pull requests"));
    }
}
