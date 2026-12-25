import Charts
import SwiftUI
import ZhermexCore

/// Profile-scoped usage analytics (`/stats`) and profile storage/health (`state.db`, MCP, crons).
/// Global instance health, `global.db`, and OTLP settings live in `SystemHealthView`.
struct ObservabilityView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var days: Int = 30
  @State private var stats: UsageStatsResponse?
  @State private var health: HealthDetailsResponse?
  @State private var isLoading = true
  @State private var errorMessage: String?

  private var targetProfile: ProfileRecord? {
    resolvedSettingsProfile(for: profileSlug, auth: auth)
  }

  private var effectiveSlug: String? {
    targetProfile?.slug ?? profileSlug
  }

  private var isActiveProfile: Bool {
    guard let effectiveSlug else { return true }
    return effectiveSlug == auth.activeProfile?.slug
  }

  private let dayOptions: [(label: String, days: Int)] = [
    ("7d", 7),
    ("30d", 30),
    ("90d", 90)
  ]

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      Section {
        ProfileTargetBanner(
          profile: targetProfile,
          fallbackSlug: effectiveSlug,
          isActiveProfile: isActiveProfile,
          fileLabel: "state.db"
        )
      }

      Section {
        Picker("Window", selection: $days) {
          ForEach(dayOptions, id: \.days) { opt in
            Text(opt.label).tag(opt.days)
          }
        }
        .pickerStyle(.segmented)
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }

      if isLoading && stats == nil && health == nil {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading usage & system health…")
              .foregroundStyle(palette.textMuted)
          }
        }
      }

      if let stats {
        usageSummarySection(stats: stats, palette: palette)
        sourceSplitSection(stats: stats, palette: palette)
        dailyBreakdownSection(stats: stats, palette: palette)
        modelsSection(stats: stats, palette: palette)
        toolsSection(stats: stats, palette: palette)

        if !stats.mcpServers.isEmpty {
          mcpUsageSection(stats: stats, palette: palette)
        }
      }

      if let health {
        profileHealthSection(health: health, palette: palette)
      }
    }
    .navigationTitle("Usage & Storage")
    .navigationBarTitleDisplayMode(.inline)
    .refreshable {
      await loadData(showLoader: false)
    }
    .task(id: "\(days)-\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await loadData(showLoader: stats == nil && health == nil)
    }
  }

  // MARK: - Sections

  @ViewBuilder
  private func usageSummarySection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("Usage Summary") {
      VStack(alignment: .leading, spacing: 8) {
        HStack(alignment: .firstTextBaseline) {
          Text("\(formatTokens(stats.totals.totalTokens)) tokens")
            .font(.title2.bold())
            .foregroundStyle(palette.text)
          Spacer()
          if let cost = stats.totals.estimatedCostUsd {
            Text(formatUsd(cost))
              .font(.headline.monospacedDigit())
              .foregroundStyle(palette.text)
          }
        }

        Text(
          "\(formatTokens(stats.totals.promptTokens)) prompt · \(formatTokens(stats.totals.completionTokens)) completion"
        )
        .font(.caption)
        .foregroundStyle(palette.textMuted)

        if let cacheRead = stats.totals.cacheReadTokens, cacheRead > 0 {
          let hit = stats.totals.cacheHitRate.map { String(format: "%.1f%% hit", $0 * 100) }
          let created = stats.totals.cacheCreationInputTokens ?? 0
          Text(
            "Cache: \(formatTokens(cacheRead)) read · \(formatTokens(created)) created"
              + (hit.map { " · \($0)" } ?? "")
          )
          .font(.caption)
          .foregroundStyle(palette.textMuted)
        }

        Divider()
          .overlay(palette.border)

        HStack {
          kpiItem(title: "Runs", value: "\(stats.totals.runsTotal)", palette: palette)
          Spacer()
          kpiItem(title: "Completed", value: "\(stats.totals.runsCompleted)", palette: palette)
          Spacer()
          kpiItem(
            title: "Failed",
            value: "\(stats.totals.runsFailed)",
            valueColor: stats.totals.runsFailed > 0 ? palette.error : palette.text,
            palette: palette
          )
          Spacer()
          kpiItem(title: "Turns", value: "\(stats.totals.turnsTotal)", palette: palette)
        }

        HStack(spacing: 16) {
          Label("Avg TTFT: \(formatMs(stats.totals.avgTtftMs))", systemImage: "bolt")
          Label("Avg Run: \(formatMs(stats.totals.avgDurationMs))", systemImage: "timer")
        }
        .font(.caption)
        .foregroundStyle(palette.textMuted)
      }
      .padding(.vertical, 4)
    }
  }

  @ViewBuilder
  private func sourceSplitSection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("Chat vs. Crons") {
      sourceRow(label: "Chat", bucket: stats.bySource.chat, palette: palette)
      sourceRow(label: "Crons", bucket: stats.bySource.cron, palette: palette)
    }
  }

  @ViewBuilder
  private func sourceRow(label: String, bucket: SourceBucket, palette: ZhermexPalette) -> some View {
    HStack {
      Text(label)
        .font(.body.weight(.medium))
        .foregroundStyle(palette.text)
      Spacer()
      VStack(alignment: .trailing, spacing: 2) {
        Text("\(bucket.runs) runs · \(formatTokens(bucket.totalTokens)) tokens")
          .font(.subheadline)
          .foregroundStyle(palette.text)
        if let cost = bucket.estimatedCostUsd {
          Text(formatUsd(cost))
            .font(.caption.monospacedDigit())
            .foregroundStyle(palette.textMuted)
        }
      }
    }
  }

  @ViewBuilder
  private func dailyBreakdownSection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("Daily Activity") {
      if stats.daily.isEmpty {
        Text("No daily activity recorded in this window.")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
      } else {
        let datedPoints = stats.daily.compactMap { point -> (date: Date, chatRuns: Int, cronRuns: Int)? in
          guard let date = parseDayDate(point.date) else { return nil }
          return (date, point.chatRuns, point.cronRuns)
        }
        if datedPoints.count == stats.daily.count {
          Chart(datedPoints, id: \.date) { point in
            BarMark(
              x: .value("Date", point.date, unit: .day),
              y: .value("Runs", point.chatRuns)
            )
            .foregroundStyle(by: .value("Source", "Chat"))

            BarMark(
              x: .value("Date", point.date, unit: .day),
              y: .value("Runs", point.cronRuns)
            )
            .foregroundStyle(by: .value("Source", "Cron"))
          }
          .chartForegroundStyleScale([
            "Chat": palette.accent,
            "Cron": palette.textMuted
          ])
          .frame(height: 180)
          .padding(.vertical, 6)
        } else {
          Chart(stats.daily) { point in
            BarMark(
              x: .value("Date", point.date),
              y: .value("Runs", point.chatRuns)
            )
            .foregroundStyle(by: .value("Source", "Chat"))

            BarMark(
              x: .value("Date", point.date),
              y: .value("Runs", point.cronRuns)
            )
            .foregroundStyle(by: .value("Source", "Cron"))
          }
          .chartForegroundStyleScale([
            "Chat": palette.accent,
            "Cron": palette.textMuted
          ])
          .frame(height: 180)
          .padding(.vertical, 6)
        }
      }
    }
  }

  @ViewBuilder
  private func modelsSection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("By Model") {
      if stats.byModel.isEmpty {
        Text("No model runs recorded in this window.")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
      } else {
        ForEach(stats.byModel) { model in
          VStack(alignment: .leading, spacing: 4) {
            HStack {
              Text(model.model)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(palette.text)
                .lineLimit(1)
              Spacer()
              if let cost = model.estimatedCostUsd {
                Text(formatUsd(cost))
                  .font(.caption.weight(.semibold).monospacedDigit())
                  .foregroundStyle(palette.text)
              }
            }
            Text(
              "\(model.runs) runs · \(formatTokens(model.totalTokens)) tokens · TTFT \(formatMs(model.avgTtftMs)) · Avg \(formatMs(model.avgDurationMs))"
            )
            .font(.caption)
            .foregroundStyle(palette.textMuted)
            if let cacheRead = model.cacheReadTokens, cacheRead > 0 {
              let hit = model.cacheHitRate.map { String(format: " (%.1f%%)", $0 * 100) } ?? ""
              Text("Cache: \(formatTokens(cacheRead)) read\(hit)")
                .font(.caption)
                .foregroundStyle(palette.textMuted)
            }
          }
          .padding(.vertical, 2)
        }
      }
    }
  }

  @ViewBuilder
  private func toolsSection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("Tools") {
      if stats.tools.isEmpty {
        Text("No tool calls recorded in this window.")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
      } else {
        ForEach(stats.tools.prefix(15)) { tool in
          VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
              Text(tool.toolName)
                .font(.subheadline.weight(.medium).monospaced())
                .foregroundStyle(palette.text)
                .lineLimit(1)
              if let mcpServer = tool.mcpServer {
                Text(mcpServer)
                  .font(.caption2.weight(.semibold))
                  .foregroundStyle(palette.textMuted)
                  .padding(.horizontal, 6)
                  .padding(.vertical, 2)
                  .background(palette.surfaceMuted, in: Capsule())
              }
            }
            Text(
              "\(tool.calls) calls · \(tool.errors) err · avg \(formatMs(tool.avgDurationMs)) · max \(formatMs(tool.maxDurationMs))"
            )
            .font(.caption)
            .foregroundStyle(tool.errors > 0 ? palette.error : palette.textMuted)
          }
          .padding(.vertical, 2)
        }
      }
    }
  }

  @ViewBuilder
  private func mcpUsageSection(stats: UsageStatsResponse, palette: ZhermexPalette) -> some View {
    Section("MCP Server Stats") {
      ForEach(stats.mcpServers) { server in
        HStack {
          Text(server.server)
            .font(.subheadline.weight(.medium))
            .foregroundStyle(palette.text)
          Spacer()
          Text("\(server.calls) calls · \(server.errors) err · \(formatMs(server.avgDurationMs))")
            .font(.caption)
            .foregroundStyle(server.errors > 0 ? palette.error : palette.textMuted)
        }
      }
    }
  }

  @ViewBuilder
  private func profileHealthSection(health: HealthDetailsResponse, palette: ZhermexPalette) -> some View {
    Section {
      LabeledContent("Active Runs") {
        Text("\(health.activeRuns.profileCount)")
          .font(.subheadline.monospacedDigit())
          .foregroundStyle(palette.textMuted)
      }
      LabeledContent("Profile DB") {
        Text("\(formatBytes(health.storage.profileDbBytes)) state.db")
          .font(.caption.monospacedDigit())
          .foregroundStyle(palette.textMuted)
      }
      LabeledContent("Profile Data") {
        Text(
          "\(health.storage.profileSessionsCount) sessions · \(health.storage.profileMessagesCount) msgs · \(health.storage.profileRunsCount) runs"
        )
        .font(.caption)
        .foregroundStyle(palette.textMuted)
      }
      LabeledContent("MCP") {
        Text("\(health.mcp.connected)/\(health.mcp.enabled) connected (\(health.mcp.failed) failed)")
          .foregroundStyle(health.mcp.failed > 0 ? palette.warning : palette.textMuted)
      }
      LabeledContent("Crons") {
        Text("\(health.crons.enabled)/\(health.crons.total) enabled · \(health.crons.running) running")
          .foregroundStyle(palette.textMuted)
      }
    } header: {
      Text("Profile Health & Storage")
    } footer: {
      Text("Server uptime, global.db, LLM providers, and OTLP telemetry live under Global → Server & OTLP.")
    }
  }

  @ViewBuilder
  private func kpiItem(
    title: String,
    value: String,
    valueColor: Color? = nil,
    palette: ZhermexPalette
  ) -> some View {
    VStack(alignment: .leading, spacing: 2) {
      Text(title)
        .font(.caption2)
        .foregroundStyle(palette.textMuted)
      Text(value)
        .font(.subheadline.weight(.semibold).monospacedDigit())
        .foregroundStyle(valueColor ?? palette.text)
    }
  }

  // MARK: - Data Loading

  private func loadData(showLoader: Bool) async {
    if showLoader {
      isLoading = true
    }
    let selectedDays = days
    let slug = effectiveSlug
    do {
      async let statsTask = ZhermexAPIClient.shared.usageStats(days: selectedDays, profileSlug: slug)
      async let healthTask = ZhermexAPIClient.shared.healthDetails(profileSlug: slug)
      let (statsRes, healthRes) = try await (statsTask, healthTask)
      if Task.isCancelled { return }
      stats = statsRes
      health = healthRes
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  // MARK: - Formatters

  private func formatTokens(_ n: Int) -> String {
    if n >= 1_000_000 {
      return String(format: "%.2fM", Double(n) / 1_000_000.0)
    }
    if n >= 10_000 {
      return String(format: "%.1fk", Double(n) / 1_000.0)
    }
    return "\(n)"
  }

  private func formatMs(_ ms: Double?) -> String {
    guard let ms else { return "—" }
    if ms >= 60_000 {
      return String(format: "%.1fm", ms / 60_000.0)
    }
    if ms >= 1_000 {
      return String(format: "%.2fs", ms / 1_000.0)
    }
    return "\(Int(ms.rounded()))ms"
  }

  private func formatUsd(_ cost: Double) -> String {
    if cost == 0 { return "$0.00" }
    if cost < 0.01 { return String(format: "$%.4f", cost) }
    return String(format: "$%.2f", cost)
  }

  private func parseDayDate(_ raw: String) -> Date? {
    Self.dayFormatter.date(from: raw)
  }

  private static let dayFormatter: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.dateFormat = "yyyy-MM-dd"
    return formatter
  }()
}
