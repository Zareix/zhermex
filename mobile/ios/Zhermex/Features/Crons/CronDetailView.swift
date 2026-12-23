import SwiftUI
import ZhermexCore

struct CronDetailView: View {
  let cronId: String

  @Environment(AppRouter.self) private var router
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  @State private var detail: CronDetailResponse?
  @State private var isLoading = true
  @State private var isBusy = false
  @State private var errorMessage: String?
  @State private var flashMessage: String?
  @State private var showEditSheet = false
  @State private var showDeleteConfirm = false
  @State private var delayedReloadTask: Task<Void, Never>?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      if let errorMessage {
        Section {
          HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
              .foregroundStyle(palette.error)
            Text(errorMessage)
              .font(.subheadline)
              .foregroundStyle(palette.error)
          }
        }
      }

      if let flashMessage {
        Section {
          HStack(spacing: 8) {
            Image(systemName: "checkmark.circle.fill")
              .foregroundStyle(palette.success)
            Text(flashMessage)
              .font(.subheadline)
              .foregroundStyle(palette.success)
          }
        }
      }

      if isLoading && detail == nil {
        Section {
          HStack {
            Spacer()
            ProgressView("Loading job details…")
              .padding(.vertical, 32)
            Spacer()
          }
        }
        .listRowBackground(Color.clear)
      } else if let detail {
        let cron = detail.cron

        Section("Schedule & Status") {
          Toggle(
            "Enabled",
            isOn: Binding(
              get: { cron.enabled },
              set: { nextValue in
                Task { await updateEnabled(nextValue) }
              }
            )
          )
          .disabled(isBusy)

          LabeledContent("Kind") {
            CronKindBadge(kind: cron.kind, palette: palette)
          }

          LabeledContent("Schedule") {
            Text(cron.schedule)
              .font(.subheadline.monospaced())
          }

          LabeledContent("Timezone", value: cron.timezone)

          LabeledContent("Sessions", value: cron.hideFromSessions ? "Hidden" : "Visible")

          LabeledContent("Status") {
            CronStatusBadge(
              status: detail.isRunning ? "running" : cron.lastStatus,
              enabled: cron.enabled,
              palette: palette
            )
          }

          LabeledContent(
            "Next Run", value: CronFormatters.formatDate(cron.nextRunAt, timeZoneId: cron.timezone))

          if let lastRunAt = cron.lastRunAt {
            LabeledContent("Last Run", value: CronFormatters.formatDate(lastRunAt, timeZoneId: cron.timezone))
          }
        }

        Section("Payload") {
          switch cron.payload {
          case .prompt(let prompt, let skills, let preflight, let modelOverride):
            VStack(alignment: .leading, spacing: 6) {
              Text("Prompt")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
              Text(prompt)
                .font(.body)
                .foregroundStyle(palette.text)
                .textSelection(.enabled)
            }
            .padding(.vertical, 2)

            if !skills.isEmpty {
              LabeledContent("Skills", value: skills.joined(separator: ", "))
            }

            if let preflight, !preflight.isEmpty {
              VStack(alignment: .leading, spacing: 4) {
                Text("Preflight Command")
                  .font(.caption.weight(.semibold))
                  .foregroundStyle(palette.textMuted)
                Text(preflight)
                  .font(.footnote.monospaced())
                  .foregroundStyle(palette.text)
                  .textSelection(.enabled)
              }
              .padding(.vertical, 2)
            }

            if let modelOverride, !modelOverride.isEmpty {
              LabeledContent("Model Override") {
                Text(modelOverride)
                  .font(.subheadline.monospaced())
              }
            }

          case .script(let command, let cwd):
            VStack(alignment: .leading, spacing: 6) {
              Text("Shell Command")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
              Text(command)
                .font(.footnote.monospaced())
                .foregroundStyle(palette.text)
                .textSelection(.enabled)
            }
            .padding(.vertical, 2)

            if let cwd, !cwd.isEmpty {
              LabeledContent("Working Directory") {
                Text(cwd)
                  .font(.subheadline.monospaced())
              }
            }

          case .code(let dryRun, let noCleanup, let maxPerRun):
            LabeledContent("Dry Run", value: dryRun ? "On" : "Off")
            LabeledContent("Branch Cleanup", value: noCleanup ? "Skipped" : "Enabled")
            LabeledContent("Max Issues Per Run") {
              Text(maxPerRun.map(String.init) ?? "Profile default")
            }
          }
        }

        Section("Notifications") {
          LabeledContent("Policy", value: CronFormatters.notifyPolicyLabel(cron.notifyPolicy))
          if let notifierName = cron.notifierName, !notifierName.isEmpty {
            LabeledContent("Notifier", value: notifierName)
          }
          if let notifyGroup = cron.notifyGroup, !notifyGroup.isEmpty {
            LabeledContent("Group", value: notifyGroup)
          }
        }

        Section("Actions") {
          HStack(spacing: 12) {
            Button {
              Task { await runNow() }
            } label: {
              HStack(spacing: 6) {
                if detail.isRunning {
                  ProgressView()
                    .controlSize(.small)
                } else {
                  Image(systemName: "play.fill")
                }
                Text(detail.isRunning ? "Running…" : "Run Now")
                  .fontWeight(.semibold)
              }
              .frame(maxWidth: .infinity)
              .padding(.vertical, 6)
            }
            .buttonStyle(.glassProminent)
            .disabled(isBusy || detail.isRunning)

            Button {
              showEditSheet = true
            } label: {
              Label("Edit", systemImage: "pencil")
                .fontWeight(.semibold)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
            }
            .buttonStyle(.glass)
            .disabled(isBusy)
          }
          .listRowInsets(EdgeInsets(top: 8, leading: 16, bottom: 8, trailing: 16))
          .listRowBackground(Color.clear)

          Button(role: .destructive) {
            showDeleteConfirm = true
          } label: {
            Label("Delete Cron", systemImage: "trash")
              .frame(maxWidth: .infinity)
              .padding(.vertical, 6)
          }
          .buttonStyle(.glass)
          .disabled(isBusy)
          .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 8, trailing: 16))
          .listRowBackground(Color.clear)
        }

        Section("Recent Runs (\(detail.runs.count))") {
          if detail.runs.isEmpty {
            Text("No runs recorded yet.")
              .foregroundStyle(palette.textMuted)
          } else {
            ForEach(detail.runs) { run in
              let openSessionAction: (() -> Void)? =
                if let sessionId = run.sessionId, !sessionId.isEmpty {
                  { router.openSession(id: sessionId, title: cron.name) }
                } else {
                  nil
                }
              CronRunRowView(
                run: run,
                timeZoneId: cron.timezone,
                palette: palette,
                onOpenSession: openSessionAction
              )
            }
          }
        }
      }
    }
    .navigationTitle(detail?.cron.name ?? "Cron")
    .navigationBarTitleDisplayMode(.inline)
    .refreshable {
      await loadDetail(silent: true)
    }
    .sheet(isPresented: $showEditSheet) {
      if let cron = detail?.cron {
        CronEditorSheet(editing: cron) { _ in
          Task { await loadDetail(silent: true) }
        }
      }
    }
    .confirmationDialog(
      "Delete this cron job?",
      isPresented: $showDeleteConfirm,
      titleVisibility: .visible
    ) {
      Button("Delete Cron", role: .destructive) {
        Task { await deleteCron() }
      }
      Button("Cancel", role: .cancel) {}
    } message: {
      Text("This removes the scheduled job and its run history.")
    }
    .task {
      await loadDetail()
    }
    .onChange(of: router.cronsRefreshToken) { _, _ in
      Task { await loadDetail(silent: true) }
    }
    .onDisappear {
      delayedReloadTask?.cancel()
      delayedReloadTask = nil
    }
  }

  private func loadDetail(silent: Bool = false) async {
    if !silent {
      isLoading = true
    }
    do {
      detail = try await ZhermexAPIClient.shared.getCron(id: cronId)
      errorMessage = nil
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isLoading = false
  }

  private func updateEnabled(_ nextValue: Bool) async {
    isBusy = true
    flashMessage = nil
    errorMessage = nil
    do {
      _ = try await ZhermexAPIClient.shared.updateCron(
        id: cronId,
        UpdateCronRequest(enabled: nextValue)
      )
      flashMessage = nextValue ? "Cron resumed." : "Cron paused."
      router.notifyCronsChanged()
      await loadDetail(silent: true)
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isBusy = false
  }

  private func runNow() async {
    isBusy = true
    flashMessage = nil
    errorMessage = nil
    do {
      _ = try await ZhermexAPIClient.shared.runCronNow(id: cronId)
      flashMessage = "Run triggered."
      router.notifyCronsChanged()
      await loadDetail(silent: true)
      delayedReloadTask?.cancel()
      delayedReloadTask = Task {
        try? await Task.sleep(for: .milliseconds(900))
        guard !Task.isCancelled else { return }
        await loadDetail(silent: true)
      }
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isBusy = false
  }

  private func deleteCron() async {
    isBusy = true
    errorMessage = nil
    do {
      try await ZhermexAPIClient.shared.deleteCron(id: cronId)
      router.notifyCronsChanged()
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isBusy = false
    }
  }
}

private struct CronRunRowView: View {
  let run: CronRunRecord
  let timeZoneId: String
  let palette: ZhermexPalette
  let onOpenSession: (() -> Void)?

  var body: some View {
    if let onOpenSession {
      Button(action: onOpenSession) {
        rowContent(hasSession: true)
      }
      .buttonStyle(.plain)
    } else {
      rowContent(hasSession: false)
    }
  }

  private func rowContent(hasSession: Bool) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      HStack(spacing: 8) {
        CronStatusBadge(status: run.status, palette: palette)

        if let exitCode = run.exitCode {
          Text("exit \(exitCode)")
            .font(.caption.monospaced())
            .foregroundStyle(exitCode == 0 ? palette.textMuted : palette.error)
        }

        Spacer(minLength: 6)

        if hasSession {
          HStack(spacing: 4) {
            Text("Session")
              .font(.caption.weight(.medium))
            Image(systemName: "chevron.right")
              .font(.caption2.weight(.semibold))
          }
          .foregroundStyle(palette.link)
        }
      }

      HStack(spacing: 6) {
        Text(CronFormatters.formatDate(run.startedAt, timeZoneId: timeZoneId))
        if let finishedAt = run.finishedAt {
          Text("→")
          Text(CronFormatters.formatDate(finishedAt, timeZoneId: timeZoneId))
        }
      }
      .font(.caption)
      .foregroundStyle(palette.textMuted)

      if let excerpt = run.outputExcerpt, !excerpt.isEmpty {
        Text(excerpt)
          .font(.caption.monospaced())
          .foregroundStyle(palette.textMuted)
          .lineLimit(5)
          .textSelection(.enabled)
          .padding(.top, 2)
      }
    }
    .padding(.vertical, 3)
    .contentShape(Rectangle())
  }
}
