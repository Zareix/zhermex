import Foundation
import Testing

@testable import ZhermexCore

@Suite("CodeModels")
struct CodeModelsTests {
  private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try JSONDecoder().decode(T.self, from: Data(json.utf8))
  }

  private func encode(_ value: some Encodable) throws -> JSONValue {
    try JSONValue(encoding: value)
  }

  private let issueJson = """
    {
      "repo": "Zareix/zhermex", "t3_project": "zhermex", "base_ref": "origin/main", "number": 68,
      "title": "Integrate Code", "url": "https://github.com/Zareix/zhermex/issues/68", "author": "Zareix",
      "labels": ["tier:high"], "status": "relaunch_due", "status_reason": null, "tier": "high", "model": "m",
      "human_comments_count": 3, "last_human_comment_author": null, "last_human_comment_at": null,
      "open_pr_number": null, "open_pr_url": null, "blocked_by": [], "launched_at": "2026-12-20T08:00:00Z",
      "launch_count": 1, "environment_id": "env-1", "thread_id": "thr-1",
      "thread_url": "https://app.t3.codes/threads/env-1/thr-1", "last_error": null, "is_relaunch": true
    }
    """

  @Test("Decodes an evaluated issue and derives its identity, activity and PR state")
  func decodesEvaluatedIssue() throws {
    let issue = try decode(EvaluatedIssue.self, issueJson)
    #expect(issue.id == "Zareix/zhermex#68")
    #expect(issue.t3Project == "zhermex")
    #expect(issue.status == .relaunchDue)
    #expect(issue.tier == .high)
    #expect(issue.humanCommentsCount == 3)
    #expect(issue.isRelaunch)
    #expect(issue.hasOpenPr == false)

    // An explicit PR number forces confirmation even when the status itself is not `pr_open`.
    let prJson = issueJson.replacingOccurrences(of: "\"open_pr_number\": null", with: "\"open_pr_number\": 9")
    #expect(try decode(EvaluatedIssue.self, prJson).hasOpenPr)
  }

  @Test("Only skipped and blocked issues are inactive")
  func activeStatuses() {
    let inactive = CodeIssueStatus.allCases.filter { !$0.isActive }
    #expect(inactive == [.skipped, .blocked])
    #expect(CodeIssueStatus.allCases.filter(\.isActive).count == 5)
  }

  @Test("Issues response accepts a wrapped object or a bare array")
  func issuesResponseShapes() throws {
    let wrapped = try decode(
      CodeIssuesResponse.self,
      "{\"issues\": [\(issueJson)], \"repo_errors\": [\"a/c: 401\"]}"
    )
    #expect(wrapped.issues.count == 1)
    #expect(wrapped.repoErrors == ["a/c: 401"])

    let bare = try decode(CodeIssuesResponse.self, "[\(issueJson)]")
    #expect(bare.issues == wrapped.issues)
    #expect(bare.repoErrors.isEmpty)
  }

  @Test("Code cron payload decodes leniently and omits an unset max_per_run when encoded")
  func codeCronPayloadRoundTrips() throws {
    let lenient = try decode(CronPayload.self, #"{"kind": "code"}"#)
    #expect(lenient == .code(dryRun: false, maxPerRun: nil))

    let encoded = try encode(CronPayload.code(dryRun: true, maxPerRun: nil))
    #expect(
      encoded
        == .object([
          "kind": .string("code"),
          "dry_run": .bool(true)
        ])
    )

    let withMax = try encode(CronPayload.code(dryRun: false, maxPerRun: 3))
    #expect(withMax.objectValue?["max_per_run"] == .int(3))
    #expect(
      try decode(CronPayload.self, String(decoding: JSONEncoder().encode(withMax), as: UTF8.self))
        == .code(dryRun: false, maxPerRun: 3)
    )

    // Legacy server payloads with `no_cleanup` still decode cleanly.
    let legacy = try decode(CronPayload.self, #"{"kind": "code", "dry_run": true, "no_cleanup": true}"#)
    #expect(legacy == .code(dryRun: true, maxPerRun: nil))
  }

  @Test("Launch request omits an automatic tier and always sends force")
  func launchRequestEncoding() throws {
    let automatic = try encode(CodeLaunchRequest(repo: "a/b", issueNumber: 7))
    #expect(
      automatic
        == .object([
          "repo": .string("a/b"),
          "issue_number": .int(7),
          "force": .bool(false)
        ])
    )

    let forced = try encode(CodeLaunchRequest(repo: "a/b", issueNumber: 7, tier: .high, force: true))
    #expect(forced.objectValue?["tier"] == .string("high"))
    #expect(forced.objectValue?["force"] == .bool(true))
  }

  @Test("Decodes a cycle report with launched outcomes and ignores legacy cleanup fields")
  func decodesCycleReport() throws {
    let report = try decode(
      CodeCycleReport.self,
      """
      {
        "dry_run": false, "scanned_repos": 1,
        "launched": [{
          "repo": "a/b", "issue_number": 7, "issue_title": "T", "issue_url": "https://g/a/b/issues/7",
          "t3_project": "b", "tier": "high", "model": "m", "dry_run": false, "is_relaunch": false,
          "human_comments_count": 0, "status": "launched", "environment_id": "e", "thread_id": "t",
          "thread_url": "https://app.t3.codes/threads/e/t", "error": null
        }],
        "remaining_eligible": [], "repo_errors": ["a/c: 401"],
        "cleanup": {
          "mode": "apply", "dry_run": false, "deleted_count": 1, "would_delete_count": 0,
          "error_count": 0,
          "entries": [{"repo": "a/b", "branch": "t3/issue-1", "reason": "merged", "action": "deleted",
                       "error": null}]
        },
        "markdown": "# Code"
      }
      """
    )
    #expect(report.launched.count == 1)
    #expect(report.launched.first?.id == "a/b#7")
    #expect(report.launched.first?.threadUrl == "https://app.t3.codes/threads/e/t")
    #expect(report.repoErrors == ["a/c: 401"])
  }

  @Test("Config response exposes code_enabled, typed code sections and the raw config objects")
  func configResponse() throws {
    let res = try decode(
      ConfigFullResponse.self,
      """
      {
        "profile": {
          "model": {"provider": "openrouter", "name": "m", "temperature": null, "max_tokens": null},
          "notifications": {"on_cron_failure": true},
          "tools": {
            "web_fetch": {"provider": "builtin", "command": ""},
            "web_search": {"provider": "builtin", "url": "", "command": ""}
          },
          "code": {
            "repos": [{"repo": "a/b", "t3_project": "b", "base_ref": null}], "max_per_run": 2,
            "retry_after_days": 7, "skip_labels": [], "tier_high_label": "tier:high",
            "tier_low_label": "tier:low", "models": {"high": "h", "low": "l"},
            "cleanup": {"mode": "dry_run", "orphan_after_days": 7}
          },
          "future_field": "kept"
        },
        "global": {
          "integrations": {
            "t3_code": {"url": "http://t3:3773", "public_url": "https://app.t3.codes", "token": "${T3}"},
            "github": {"token": "${GH}"}
          },
          "unknown": {"nested": true}
        },
        "profile_yaml": "", "global_yaml": "", "providers": [], "notifiers": [], "code_enabled": true
      }
      """
    )
    #expect(res.codeEnabled == true)
    #expect(res.profile.code?.repos.first?.t3Project == "b")
    #expect(res.global?.integrations?.t3Code.token == "${T3}")
    #expect(res.global?.integrations?.github.token == "${GH}")
    #expect(res.profileObject.objectValue?["future_field"] == .string("kept"))
    #expect(res.globalObject?.objectValue?["unknown"] == .object(["nested": .bool(true)]))
  }

  @Test("code_enabled is optional for servers predating Code orchestration")
  func codeEnabledIsOptional() throws {
    let me = try decode(
      AuthMeResponse.self,
      """
      {
        "user": {"id": "u1", "username": "a", "role": "admin", "default_profile_id": "p", "created_at": "x"},
        "active_profile": {"id": "p", "owner_user_id": "u1", "slug": "default", "display_name": "Default",
                           "enabled": true, "created_at": "x"}
      }
      """
    )
    #expect(me.codeEnabled == nil)
    #expect(me.codeEnabled ?? false == false)
    #expect(me.codeEnabledByProfile == nil)

    let status = try decode(
      AuthStatusResponse.self,
      #"{"needs_setup": false, "authenticated": false, "user": null, "active_profile": null}"#
    )
    #expect(status.codeEnabled == nil)
    #expect(status.codeEnabledByProfile == nil)

    let enabled = try decode(
      AuthStatusResponse.self,
      """
      {
        "needs_setup": false, "authenticated": true, "user": null, "active_profile": null,
        "code_enabled": false, "code_enabled_by_profile": {"default": true, "personal": false}
      }
      """
    )
    #expect(enabled.codeEnabled == false)
    #expect(enabled.codeEnabledByProfile == ["default": true, "personal": false])

    let meWithMap = try decode(
      AuthMeResponse.self,
      """
      {
        "user": {"id": "u1", "username": "a", "role": "admin", "default_profile_id": "p", "created_at": "x"},
        "active_profile": {"id": "p", "owner_user_id": "u1", "slug": "personal", "display_name": "Personal",
                           "enabled": true, "created_at": "x"},
        "code_enabled": false,
        "code_enabled_by_profile": {"default": true, "personal": false}
      }
      """
    )
    #expect(meWithMap.codeEnabled == false)
    #expect(meWithMap.codeEnabledByProfile == ["default": true, "personal": false])
  }

  @Test("Typed code config encodes to the server snake_case keys")
  func codeConfigEncoding() throws {
    let defaults = try encode(ProfileCodeConfig(repos: [CodeRepoConfig(repo: "a/b", t3Project: "b")]))
    #expect(defaults.objectValue?["max_per_run"] == .int(2))
    #expect(defaults.objectValue?["retry_after_days"] == .int(7))
    #expect(defaults.objectValue?["tier_high_label"] == .string("tier:high"))
    // Synthesized encoding omits nil optionals, matching the server's `skip_serializing_if`.
    #expect(
      defaults.objectValue?["repos"]
        == .array([.object(["repo": .string("a/b"), "t3_project": .string("b")])])
    )

    let integrations = try encode(
      IntegrationsConfig(
        t3Code: T3CodeIntegrationConfig(url: "http://t3:3773", token: "${T3}"),
        github: GitHubIntegrationConfig(token: "${GH}")
      )
    )
    let t3Code = integrations.objectValue?["t3_code"]?.objectValue
    #expect(t3Code?["url"] == .string("http://t3:3773"))
    #expect(t3Code?["public_url"] == .string("https://app.t3.codes"))
    #expect(t3Code?["thread_url_template"] == nil)
    #expect(integrations.objectValue?["github"] == .object(["token": .string("${GH}")]))
  }

  @Test("Whole-object config PUT nests the document under its scope key")
  func putConfigObjectRequest() throws {
    let document: JSONValue = .object(["future_key": .bool(true)])
    let profile = try encode(PutConfigObjectRequest(scope: .profile, object: document))
    #expect(profile.objectValue?.keys.sorted() == ["profile", "scope"])
    #expect(profile.objectValue?["profile"] == document)

    let global = try encode(PutConfigObjectRequest(scope: .global, object: document))
    #expect(global.objectValue?.keys.sorted() == ["global", "scope"])
    #expect(global.objectValue?["global"] == document)
  }

  @Test("Free thread request encoding and outcome/list/skill decoding")
  func freeThreadModelsAndSkills() throws {
    let minimal = try encode(
      CodeThreadLaunchRequest(
        repo: "Zareix/zhermex",
        title: "Release 1.18.0",
        prompt: "$commit-release prépare la release 1.18.0"
      )
    )
    #expect(
      minimal
        == .object([
          "repo": .string("Zareix/zhermex"),
          "title": .string("Release 1.18.0"),
          "prompt": .string("$commit-release prépare la release 1.18.0"),
          "tier": .string("low"),
          "dry_run": .bool(false)
        ])
    )

    let withSkills = try encode(
      CodeThreadLaunchRequest(
        repo: "Zareix/zhermex",
        title: "Release",
        prompt: "go",
        tier: .high,
        baseRef: "origin/main",
        skills: ["commit-release"],
        dryRun: true
      )
    )
    #expect(withSkills.objectValue?["tier"] == .string("high"))
    #expect(withSkills.objectValue?["base_ref"] == .string("origin/main"))
    #expect(withSkills.objectValue?["skills"] == .array([.string("commit-release")]))
    #expect(withSkills.objectValue?["dry_run"] == .bool(true))

    let outcome = try decode(
      CodeThreadLaunchOutcome.self,
      """
      {
        "id": "th-1", "repo": "Zareix/zhermex", "t3_project": "zhermex", "title": "Release 1.18.0",
        "prompt": "$commit-release prépare la release 1.18.0", "tier": "low",
        "model": "opencode:opencode-go/deepseek-v4.1-flash", "base_ref": "origin/main",
        "dry_run": false, "status": "launched", "environment_id": "env-1", "thread_id": "thr-1",
        "thread_url": "https://app.t3.codes/threads/env-1/thr-1", "error": null,
        "launched_at": "2026-12-23T22:00:00Z"
      }
      """
    )
    #expect(outcome.status == "launched")
    #expect(outcome.threadUrl == "https://app.t3.codes/threads/env-1/thr-1")

    let thread = try decode(
      CodeThreadLaunch.self,
      """
      {
        "id": "th-1", "repo": "Zareix/zhermex", "t3_project": "zhermex", "title": "Release 1.18.0",
        "prompt": "$commit-release", "status": "launched", "tier": "high",
        "model": "antigravity:gemini-4-neon", "base_ref": "origin/main", "environment_id": "env-1",
        "thread_id": "thr-1", "thread_url": "https://app.t3.codes/threads/env-1/thr-1", "error": null,
        "launched_at": "2026-12-23T22:00:00Z", "updated_at": "2026-12-23T22:00:00Z"
      }
      """
    )
    #expect(thread.id == "th-1")
    #expect(thread.tier == .high)

    let skills = try decode(
      [WorkerSkillInfo].self,
      #"[{"name": "commit-release", "description": "Release workflow"}, {"name": "how-to"}]"#
    )
    #expect(skills.count == 2)
    #expect(skills[0].id == "commit-release")
    #expect(skills[1].description.isEmpty)
  }

  @Test("Skill mention detection and insertion preserves existing prompt text")
  func skillMentionHelper() {
    #expect(CodeSkillMention.findTrailingMention(in: "$co")?.query == "co")
    #expect(CodeSkillMention.findTrailingMention(in: "run $")?.query == "")
    #expect(CodeSkillMention.findTrailingMention(in: "foo$bar") == nil)
    #expect(CodeSkillMention.findTrailingMention(in: "hello") == nil)

    #expect(CodeSkillMention.apply(skillName: "commit-release", to: "$co") == "$commit-release ")
    #expect(
      CodeSkillMention.apply(skillName: "update-deps", to: "please run $up") == "please run $update-deps "
    )
    #expect(CodeSkillMention.apply(skillName: "commit-release", to: "") == "$commit-release ")
    #expect(
      CodeSkillMention.apply(skillName: "commit-release", to: "prepare release")
        == "prepare release $commit-release "
    )
  }
}
