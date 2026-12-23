import SwiftUI
import ZhermexCore

/// Live GitHub scan merged with the profile's launch history, for the active profile's Code repositories.
struct CodeIssuesView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var response: CodeIssuesResponse?
  @State private var isLoading = true
  @State private var isRunning = false
  @State private var showIgnored = false
  @State private var errorMessage: String?
  @State private var flashMessage: String?
  @State private var showRunConfirm = false
  @State private var cycleReport: CodeCycleReport?
  @State private var launchTarget: EvaluatedIssue?
  @State private var loadGeneration = 0

  private var visibleIssues: [EvaluatedIssue] {
    (response?.issues ?? []).filter { showIgnored || $0.status.isActive }
  }

  private var activeCount: Int {
    (response?.issues ?? []).filter(\.status.isActive).count
  }

  private var totalCount: Int {
    response?.issues.count ?? 0
  }

  private var groupedIssues: [(repo: String, issues: [EvaluatedIssue])] {
    var order: [String] = []
    var byRepo: [String: [EvaluatedIssue]] = [:]
    for issue in visibleIssues {
      if byRepo[issue.repo] == nil {
        order.append(issue.repo)
      }
      byRepo[issue.repo, default: []].append(issue)
    }
    return order.map { (repo: $0, issues: byRepo[$0] ?? []) }
  }

  private var emptyDescription: String {
    if totalCount == 0 {
      return "No open issues in the configured repositories."
    }
    return "Every open issue is skipped or blocked."
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      if let errorMessage {
        Section {
          VStack(alignment: .leading, spacing: 10) {
            Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
              .font(.subheadline)
              .foregroundStyle(palette.error)
            Button("Retry") {
              Task { await load() }
            }
            .buttonStyle(.glass)
            .controlSize(.small)
          }
          .padding(.vertical, 4)
        }
      }

      if let flashMessage {
        Section {
          Label(flashMessage, systemImage: "checkmark.circle.fill")
            .font(.subheadline)
            .foregroundStyle(palette.success)
        }
      }

      Section {
        Picker("Filter", selection: $showIgnored) {
          Text(response == nil ? "Active" : "Active (\(activeCount))").tag(false)
          Text(response == nil ? "All" : "All (\(totalCount))").tag(true)
        }
        .pickerStyle(.segmented)
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
      }

      if isLoading && response == nil {
        Section {
          HStack {
            Spacer()
            ProgressView("Scanning GitHub…")
              .padding(.vertical, 32)
            Spacer()
          }
        }
        .listRowBackground(Color.clear)
      } else if errorMessage == nil, visibleIssues.isEmpty {
        Section {
          ContentUnavailableView {
            Label("No Tracked Issues", systemImage: "checkmark.circle")
          } description: {
            Text(emptyDescription)
          } actions: {
            if !showIgnored && totalCount > 0 {
              Button("Show Ignored (\(totalCount))") {
                showIgnored = true
              }
              .buttonStyle(.glassProminent)
            }
          }
          .padding(.vertical, 24)
        }
        .listRowBackground(Color.clear)
      } else {
        ForEach(groupedIssues, id: \.repo) { group in
          Section(group.repo) {
            ForEach(group.issues) { issue in
              CodeIssueRow(issue: issue, palette: palette, isBusy: isRunning) {
                launchTarget = issue
              }
            }
          }
        }
      }

      if let repoErrors = response?.repoErrors, !repoErrors.isEmpty {
        Section("Repository Scan Errors") {
          ForEach(repoErrors, id: \.self) { message in
            Label(message, systemImage: "exclamationmark.triangle")
              .font(.caption)
              .foregroundStyle(palette.warning)
          }
        }
      }
    }
    .navigationTitle("Code")
    .toolbar {
      ToolbarItem(placement: .topBarTrailing) {
        Button {
          showRunConfirm = true
        } label: {
          if isRunning {
            ProgressView()
          } else {
            Image(systemName: "play.fill")
          }
        }
        .disabled(isLoading || isRunning)
        .accessibilityLabel("Run Auto")
      }

      ToolbarItem(placement: .topBarTrailing) {
        Button {
          Task { await load() }
        } label: {
          if isLoading {
            ProgressView()
          } else {
            Image(systemName: "arrow.clockwise")
          }
        }
        .disabled(isLoading || isRunning)
        .accessibilityLabel("Refresh")
      }
    }
    .refreshable {
      await load(silent: true)
    }
    .task(id: auth.profileVersion) {
      response = nil
      flashMessage = nil
      errorMessage = nil
      cycleReport = nil
      launchTarget = nil
      await load()
    }
    .confirmationDialog("Run an automatic cycle?", isPresented: $showRunConfirm, titleVisibility: .visible) {
      Button("Dry Run") {
        Task { await runCycle(dryRun: true) }
      }
      Button("Run & Launch") {
        Task { await runCycle(dryRun: false) }
      }
      Button("Cancel", role: .cancel) {}
    } message: {
      Text(
        "Scans every configured repository and launches up to max_per_run eligible issues on T3 Code. A dry run only previews the selection."
      )
    }
    .sheet(item: $launchTarget) { issue in
      CodeLaunchSheet(
        issue: issue,
        onLaunched: { outcome in
          flashMessage = "Launched \(outcome.repo)#\(outcome.issueNumber) · \(outcome.tier.rawValue) tier."
          Task { await load(silent: true) }
        },
        onRefreshNeeded: {
          Task { await load(silent: true) }
        }
      )
    }
    .sheet(isPresented: showReportBinding) {
      if let cycleReport {
        CodeCycleReportView(report: cycleReport)
      }
    }
  }

  private var showReportBinding: Binding<Bool> {
    Binding(
      get: { cycleReport != nil },
      set: { if !$0 { cycleReport = nil } }
    )
  }

  private func load(silent: Bool = false) async {
    loadGeneration += 1
    let generation = loadGeneration
    let expectedProfileVersion = auth.profileVersion

    if !silent {
      isLoading = true
    }
    do {
      let result = try await ZhermexAPIClient.shared.listCodeIssues()
      guard !Task.isCancelled, generation == loadGeneration, auth.profileVersion == expectedProfileVersion
      else { return }
      response = result
      errorMessage = nil
    } catch {
      guard !Task.isCancelled, generation == loadGeneration, auth.profileVersion == expectedProfileVersion
      else { return }
      errorMessage = formatNetworkError(error)
    }
    isLoading = false
  }

  private func runCycle(dryRun: Bool) async {
    isRunning = true
    errorMessage = nil
    flashMessage = nil
    do {
      cycleReport = try await ZhermexAPIClient.shared.runCodeCycle(CodeRunRequest(dryRun: dryRun))
      await load(silent: true)
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isRunning = false
  }
}

// MARK: - Issue Row

private struct CodeIssueRow: View {
  let issue: EvaluatedIssue
  let palette: ZhermexPalette
  let isBusy: Bool
  let onLaunch: () -> Void

  var body: some View {
    Button(action: onLaunch) {
      VStack(alignment: .leading, spacing: 5) {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
          Image(systemName: issue.status.systemImage)
            .font(.subheadline)
            .foregroundStyle(issue.status.color(palette: palette))

          Text(issue.title)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(issue.status.isActive ? palette.text : palette.textMuted)
            .lineLimit(2)

          Spacer(minLength: 6)

          CodeTierBadge(tier: issue.tier, palette: palette)

          Image(systemName: "chevron.right")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(.tertiary)
        }

        metadataLine

        if let lastError = issue.lastError, !lastError.isEmpty {
          Label(lastError, systemImage: "xmark.octagon")
            .font(.caption)
            .foregroundStyle(palette.error)
            .lineLimit(2)
        }
      }
      .padding(.vertical, 2)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(isBusy)
    .contextMenu {
      if let issueUrl = URL(string: issue.url) {
        Link(destination: issueUrl) {
          Label("Open GitHub Issue", systemImage: "arrow.up.right.square")
        }
      }
      if let prNumber = issue.openPrNumber, let rawPrUrl = issue.openPrUrl, let prUrl = URL(string: rawPrUrl)
      {
        Link(destination: prUrl) {
          Label("Open PR #\(prNumber)", systemImage: "arrow.triangle.pull")
        }
      }
      if let rawThreadUrl = issue.threadUrl, let threadUrl = URL(string: rawThreadUrl) {
        Link(destination: threadUrl) {
          Label("Open Thread", systemImage: "bubble.left.and.bubble.right")
        }
      }
      Button(action: onLaunch) {
        Label("Launch Issue", systemImage: "paperplane")
      }
      .disabled(isBusy)
    }
  }

  private var metadataLine: some View {
    HStack(spacing: 5) {
      Text("#\(issue.number)")
        .monospacedDigit()

      Text("·")
      Text(issue.status.label)

      if !issue.status.isActive, let reason = issue.statusReason, !reason.isEmpty {
        Text("·")
        Text(reason)
          .lineLimit(1)
      }

      if issue.humanCommentsCount > 0 {
        Text("·")
        Label(String(issue.humanCommentsCount), systemImage: "bubble.right")
      }

      if let prNumber = issue.openPrNumber {
        Text("·")
        Text("PR #\(prNumber)")
          .font(.caption2.weight(.medium))
          .padding(.horizontal, 5)
          .padding(.vertical, 1)
          .background(palette.surfaceMuted, in: Capsule())
      }

      if issue.threadUrl != nil {
        Text("·")
        Text("Thread")
          .font(.caption2.weight(.medium))
          .foregroundStyle(palette.link)
      }

      if issue.launchCount > 0 {
        Text("·")
        Text(CronFormatters.formatDate(issue.launchedAt))
          .lineLimit(1)
      }
    }
    .font(.caption)
    .foregroundStyle(palette.textMuted)
  }
}

private struct CodeStatusBadge: View {
  let status: CodeIssueStatus
  let palette: ZhermexPalette

  var body: some View {
    let color = status.color(palette: palette)

    HStack(spacing: 5) {
      Image(systemName: status.systemImage)
        .font(.caption2)
      Text(status.label)
        .font(.caption2.weight(.semibold))
    }
    .foregroundStyle(color)
    .padding(.horizontal, 8)
    .padding(.vertical, 3)
    .background(color.opacity(0.12), in: Capsule())
  }
}

private struct CodeTierBadge: View {
  let tier: CodeTier
  let palette: ZhermexPalette

  var body: some View {
    if tier == .high {
      Text("High")
        .font(.caption2.weight(.semibold))
        .foregroundStyle(palette.warning)
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(palette.warning.opacity(0.14), in: Capsule())
    } else {
      Text("Low")
        .font(.caption2.weight(.medium))
        .foregroundStyle(palette.textMuted)
    }
  }
}

extension CodeIssueStatus {
  fileprivate var label: String {
    switch self {
    case .eligible: return "Eligible"
    case .relaunchDue: return "Relaunch due"
    case .launched: return "Launched"
    case .prOpen: return "PR open"
    case .failed: return "Failed"
    case .skipped: return "Skipped"
    case .blocked: return "Blocked"
    }
  }

  fileprivate var systemImage: String {
    switch self {
    case .eligible: return "checkmark.circle"
    case .relaunchDue: return "arrow.clockwise.circle"
    case .launched: return "paperplane"
    case .prOpen: return "arrow.triangle.pull"
    case .failed: return "xmark.octagon"
    case .skipped: return "minus.circle"
    case .blocked: return "lock"
    }
  }

  fileprivate func color(palette: ZhermexPalette) -> Color {
    switch self {
    case .eligible: return palette.success
    case .relaunchDue: return palette.warning
    case .launched: return palette.link
    case .prOpen: return palette.text
    case .failed: return palette.error
    case .skipped, .blocked: return palette.textMuted
    }
  }
}

// MARK: - Single Issue Launch

private struct CodeLaunchSheet: View {
  let issue: EvaluatedIssue
  /// Called once the worker thread exists (the server has recorded the launch).
  let onLaunched: (CodeLaunchOutcome) -> Void
  /// Called when the server recorded a launch failure so the parent list reflects the updated status.
  let onRefreshNeeded: () -> Void

  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  @State private var tier: CodeTierPreference = .auto
  @State private var isLaunching = false
  @State private var errorMessage: String?
  @State private var showForceConfirm = false

  private var prReference: String {
    if let prNumber = issue.openPrNumber {
      return "Pull request #\(prNumber)"
    }
    return "A pull request"
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Form {
        Section("Issue") {
          Text(issue.title)
            .font(.headline)
            .lineLimit(3)

          LabeledContent("Reference", value: "\(issue.repo)#\(issue.number)")

          LabeledContent("Status") {
            CodeStatusBadge(status: issue.status, palette: palette)
          }

          LabeledContent("Human Comments", value: String(issue.humanCommentsCount))

          if let lastError = issue.lastError {
            Label(lastError, systemImage: "xmark.octagon")
              .font(.footnote)
              .foregroundStyle(palette.error)
          }
        }

        Section("Links") {
          if let issueUrl = URL(string: issue.url) {
            Link(destination: issueUrl) {
              Label("GitHub Issue #\(issue.number)", systemImage: "arrow.up.right.square")
            }
          }
          if let prNumber = issue.openPrNumber, let rawPrUrl = issue.openPrUrl,
            let prUrl = URL(string: rawPrUrl)
          {
            Link(destination: prUrl) {
              Label("Pull Request #\(prNumber)", systemImage: "arrow.triangle.pull")
            }
          }
          if let rawThreadUrl = issue.threadUrl, let threadUrl = URL(string: rawThreadUrl) {
            Link(destination: threadUrl) {
              Label("Worker Thread", systemImage: "bubble.left.and.bubble.right")
            }
          }
        }

        Section {
          Picker("Tier", selection: $tier) {
            ForEach(CodeTierPreference.allCases) { preference in
              Text(preference.rawValue.capitalized).tag(preference)
            }
          }
          .pickerStyle(.segmented)
        } header: {
          Text("Model Tier")
        } footer: {
          Text(
            "Auto keeps the label-based tier (\(issue.tier.rawValue) for this issue). A manual launch bypasses the per-run cap, the cooldown and skip labels."
          )
        }

        if issue.hasOpenPr {
          Section {
            Label(
              "\(prReference) is already open for this issue.", systemImage: "exclamationmark.triangle.fill"
            )
            .foregroundStyle(palette.warning)
          } footer: {
            Text("Launching again starts a new worker thread on the same issue and must be confirmed.")
          }
        }

        if let errorMessage {
          Section {
            Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
              .font(.subheadline)
              .foregroundStyle(palette.error)
          }
        }
      }
      .navigationTitle("Launch Issue")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
          .disabled(isLaunching)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            if issue.hasOpenPr {
              showForceConfirm = true
            } else {
              Task { await launch(force: false) }
            }
          } label: {
            if isLaunching {
              ProgressView()
            } else {
              Text("Launch")
                .fontWeight(.semibold)
            }
          }
          .disabled(isLaunching)
        }
      }
      .confirmationDialog("Launch anyway?", isPresented: $showForceConfirm, titleVisibility: .visible) {
        Button("Launch Anyway", role: .destructive) {
          Task { await launch(force: true) }
        }
        Button("Cancel", role: .cancel) {}
      } message: {
        Text(
          "\(prReference) is already linked to \(issue.repo)#\(issue.number). A new worker thread will start on the same issue."
        )
      }
    }
  }

  private func launch(force: Bool) async {
    isLaunching = true
    errorMessage = nil
    do {
      let outcome = try await ZhermexAPIClient.shared.launchCodeIssue(
        CodeLaunchRequest(repo: issue.repo, issueNumber: issue.number, tier: tier, force: force)
      )
      // The server answers 200 with `error` set when the worker rejects the launch.
      if let launchError = outcome.error {
        errorMessage = launchError
        isLaunching = false
        onRefreshNeeded()
        return
      }
      onLaunched(outcome)
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isLaunching = false
    }
  }
}

// MARK: - Cycle Report

private struct CodeCycleReportView: View {
  let report: CodeCycleReport

  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  private var hasReportMarkdown: Bool {
    !report.markdown.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      List {
        Section {
          LabeledContent("Mode", value: report.dryRun ? "Dry run" : "Live")
          LabeledContent("Repositories Scanned", value: String(report.scannedRepos))
          LabeledContent("Issues Launched", value: String(report.launched.count))
          LabeledContent("Still Eligible", value: String(report.remainingEligible.count))
        } header: {
          Text("Summary")
        } footer: {
          if !hasReportMarkdown {
            Text("No actions taken in this cycle.")
          }
        }

        if !report.launched.isEmpty {
          Section("Launched") {
            ForEach(report.launched) { outcome in
              VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                  Text("\(outcome.repo)#\(outcome.issueNumber)")
                    .font(.caption.monospaced())
                    .foregroundStyle(palette.textMuted)
                  CodeTierBadge(tier: outcome.tier, palette: palette)

                  Spacer(minLength: 8)

                  if let threadUrl = outcome.threadUrl, let destination = URL(string: threadUrl) {
                    Link("Thread", destination: destination)
                  }
                }

                Text(outcome.issueTitle)
                  .font(.subheadline)
                  .lineLimit(2)

                if let error = outcome.error {
                  Text(error)
                    .font(.caption)
                    .foregroundStyle(palette.error)
                }
              }
              .padding(.vertical, 2)
            }
          }
        }

        if let cleanup = report.cleanup {
          Section("Branch Cleanup") {
            LabeledContent("Mode", value: cleanup.dryRun ? "Dry run" : "Apply")
            LabeledContent("Deleted", value: String(cleanup.deletedCount))
            LabeledContent("Would Delete", value: String(cleanup.wouldDeleteCount))
            LabeledContent("Errors", value: String(cleanup.errorCount))

            ForEach(cleanup.entries, id: \.self) { entry in
              VStack(alignment: .leading, spacing: 2) {
                Text("\(entry.repo) · \(entry.branch)")
                  .font(.caption.monospaced())
                Text(entry.reason)
                  .font(.caption)
                  .foregroundStyle(palette.textMuted)
                if let error = entry.error {
                  Text(error)
                    .font(.caption)
                    .foregroundStyle(palette.error)
                }
              }
            }
          }
        }

        if !report.repoErrors.isEmpty {
          Section("Repository Errors") {
            ForEach(report.repoErrors, id: \.self) { message in
              Text(message)
                .font(.caption)
                .foregroundStyle(palette.error)
            }
          }
        }

        if hasReportMarkdown {
          Section("Report") {
            MarkdownContentView(markdown: report.markdown)
              .padding(.vertical, 4)
          }
        }
      }
      .navigationTitle("Cycle Report")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Done") {
            dismiss()
          }
        }
      }
    }
    .presentationDetents([.medium, .large])
  }
}
