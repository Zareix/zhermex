import SwiftUI
import ZhermexCore

struct CronsListView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(AppRouter.self) private var router
  @Environment(\.colorScheme) private var colorScheme

  @State private var crons: [CronRecord] = []
  @State private var isLoading = true
  @State private var errorMessage: String?
  @State private var showCreateSheet = false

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
              Task { await loadCrons() }
            }
            .buttonStyle(.glass)
            .controlSize(.small)
          }
          .padding(.vertical, 4)
        }
      }

      if isLoading && crons.isEmpty {
        Section {
          HStack {
            Spacer()
            ProgressView("Loading crons…")
              .padding(.vertical, 32)
            Spacer()
          }
        }
        .listRowBackground(Color.clear)
      } else if crons.isEmpty {
        Section {
          ContentUnavailableView {
            Label("No Scheduled Crons", systemImage: "clock.badge.questionmark")
          } description: {
            Text("Automate agent prompts or shell scripts on a recurring cron schedule.")
          } actions: {
            Button {
              showCreateSheet = true
            } label: {
              Label("New Cron", systemImage: "plus")
            }
            .buttonStyle(.glassProminent)
          }
          .padding(.vertical, 24)
        }
        .listRowBackground(Color.clear)
      } else {
        Section {
          ForEach(crons) { cron in
            NavigationLink(value: CronDetailRoute(cronId: cron.id)) {
              CronRowView(cron: cron, palette: palette)
            }
          }
        } header: {
          if let profile = auth.activeProfile {
            Text("Profile · \(profile.displayName)")
          }
        }
      }
    }
    .navigationTitle("Crons")
    .refreshable {
      await loadCrons(silent: true)
    }
    .toolbar {
      ToolbarItem(placement: .topBarTrailing) {
        Button {
          showCreateSheet = true
        } label: {
          Label("New Cron", systemImage: "plus")
        }
      }
    }
    .sheet(isPresented: $showCreateSheet) {
      CronEditorSheet(editing: nil) { _ in
        Task { await loadCrons(silent: true) }
      }
    }
    .task {
      await loadCrons()
    }
    .onChange(of: router.cronsRefreshToken) { _, _ in
      Task { await loadCrons(silent: true) }
    }
    .onChange(of: auth.profileVersion) { _, _ in
      Task { await loadCrons() }
    }
  }

  private func loadCrons(silent: Bool = false) async {
    if !silent {
      isLoading = true
    }
    do {
      let fetched = try await ZhermexAPIClient.shared.listCrons()
      crons = fetched
      errorMessage = nil
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isLoading = false
  }
}

private struct CronRowView: View {
  let cron: CronRecord
  let palette: ZhermexPalette

  var body: some View {
    let statusColor = CronFormatters.statusColor(
      for: cron.lastStatus,
      enabled: cron.enabled,
      palette: palette
    )

    VStack(alignment: .leading, spacing: 6) {
      HStack(spacing: 8) {
        Circle()
          .fill(statusColor)
          .frame(width: 8, height: 8)
          .accessibilityLabel(cron.enabled ? "Enabled" : "Paused")

        Text(cron.name)
          .font(.headline)
          .foregroundStyle(palette.text)
          .lineLimit(1)

        Spacer(minLength: 6)

        CronKindBadge(kind: cron.kind, palette: palette)
      }

      HStack(spacing: 6) {
        Text(cron.schedule)
          .font(.caption.monospaced())
        Text("·")
        Text(cron.timezone)
          .font(.caption)
          .lineLimit(1)
      }
      .foregroundStyle(palette.textMuted)

      HStack(spacing: 8) {
        CronStatusBadge(
          status: cron.lastStatus,
          enabled: cron.enabled,
          palette: palette
        )

        Spacer(minLength: 6)

        if let nextRunAt = cron.nextRunAt {
          Text("Next \(CronFormatters.formatDate(nextRunAt, timeZoneId: cron.timezone))")
            .font(.caption2)
            .foregroundStyle(palette.textMuted)
            .lineLimit(1)
        }
      }
    }
    .padding(.vertical, 3)
  }
}

// MARK: - Shared Cron UI Helpers

struct CronKindBadge: View {
  let kind: CronKind
  let palette: ZhermexPalette

  var body: some View {
    Text(kind.rawValue)
      .font(.caption2.weight(.semibold))
      .foregroundStyle(palette.textMuted)
      .padding(.horizontal, 8)
      .padding(.vertical, 3)
      .background(palette.surfaceMuted, in: Capsule())
      .overlay(
        Capsule()
          .strokeBorder(palette.border, lineWidth: 1)
      )
  }
}

struct CronStatusBadge: View {
  let status: String?
  var enabled: Bool = true
  let palette: ZhermexPalette

  var body: some View {
    let color = CronFormatters.statusColor(for: status, enabled: enabled, palette: palette)
    let label = CronFormatters.statusLabel(for: status, enabled: enabled)

    HStack(spacing: 5) {
      Circle()
        .fill(color)
        .frame(width: 6, height: 6)
      Text(label)
        .font(.caption2.weight(.medium))
        .foregroundStyle(color)
    }
    .padding(.horizontal, 8)
    .padding(.vertical, 3)
    .background(color.opacity(0.12), in: Capsule())
  }
}

enum CronFormatters {
  static func statusColor(
    for status: String?,
    enabled: Bool = true,
    palette: ZhermexPalette
  ) -> Color {
    if !enabled && status != "running" {
      return palette.textMuted
    }
    switch status?.lowercased() {
    case "failed", "error":
      return palette.error
    case "running":
      return palette.link
    case "skipped", "cancelled":
      return palette.warning
    case "completed", "ok", "succeeded":
      return palette.success
    default:
      return enabled ? palette.success : palette.textMuted
    }
  }

  static func statusLabel(for status: String?, enabled: Bool = true) -> String {
    if let status, !status.isEmpty {
      return status
    }
    return enabled ? "scheduled" : "paused"
  }

  static func notifyPolicyLabel(_ policy: CronNotifyPolicy) -> String {
    switch policy {
    case .never: return "Never"
    case .onError: return "On error only"
    case .onOutput: return "On non-empty output or error"
    case .always: return "Always"
    }
  }

  static func formatDate(_ iso: String?, timeZoneId: String? = nil) -> String {
    guard let iso, !iso.isEmpty else { return "—" }
    guard let date = parseISO(iso) else { return iso }
    let formatter = DateFormatter()
    formatter.dateStyle = .medium
    formatter.timeStyle = .short
    if let timeZoneId, let tz = TimeZone(identifier: timeZoneId) {
      formatter.timeZone = tz
    }
    return formatter.string(from: date)
  }

  private static func parseISO(_ iso: String) -> Date? {
    let withFractional = ISO8601DateFormatter()
    withFractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    if let date = withFractional.date(from: iso) {
      return date
    }
    let standard = ISO8601DateFormatter()
    standard.formatOptions = [.withInternetDateTime]
    return standard.date(from: iso)
  }
}
