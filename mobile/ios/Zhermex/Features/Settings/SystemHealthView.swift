import SwiftUI
import ZhermexCore

/// Global instance overview: server health, global DB, OTLP telemetry, LLM providers, and upload limits.
struct SystemHealthView: View {
  @Environment(\.colorScheme) private var colorScheme

  @State private var health: HealthDetailsResponse?
  @State private var config: ConfigFullResponse?
  @State private var isLoading = true
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      Section {
        GlobalScopeBanner(fileLabel: "config.yaml")
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }

      if isLoading && health == nil && config == nil {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading instance status…")
              .foregroundStyle(palette.textMuted)
          }
        }
      }

      if let health {
        Section("Instance Health") {
          LabeledContent("Server") {
            Text("Zhermex v\(health.version) (\(health.status))")
              .foregroundStyle(palette.text)
          }
          LabeledContent("Uptime") {
            Text(formatUptime(health.uptimeSecs))
              .foregroundStyle(palette.textMuted)
          }
          LabeledContent("Active Runs (Instance)") {
            Text("\(health.activeRuns.totalCount)")
              .font(.subheadline.monospacedDigit())
              .foregroundStyle(palette.textMuted)
          }
          LabeledContent("Global DB") {
            Text("\(formatBytes(health.storage.globalDbBytes)) global.db")
              .font(.caption.monospacedDigit())
              .foregroundStyle(palette.textMuted)
          }
        }

        Section("Observability & OTLP") {
          LabeledContent("Log Format") {
            Text(health.observability.logFormat)
              .font(.subheadline.monospaced())
              .foregroundStyle(palette.text)
          }
          LabeledContent("OTLP Export") {
            Text(health.observability.otlpEnabled ? health.observability.otlpProtocol : "Off")
              .foregroundStyle(health.observability.otlpEnabled ? palette.success : palette.textMuted)
          }
        }
      }

      if let config {
        Section("LLM Providers") {
          if config.providers.isEmpty {
            Text("No LLM providers configured.")
              .font(.subheadline)
              .foregroundStyle(palette.textMuted)
          } else {
            ForEach(config.providers.sorted(), id: \.self) { provider in
              Label(provider, systemImage: "cpu")
                .font(.subheadline.monospaced())
                .foregroundStyle(palette.text)
            }
          }
        }

        if let uploads = config.global?.uploads {
          Section("Upload Limits") {
            LabeledContent("Max File Size") {
              Text(formatBytes(uploads.maxFileBytes))
                .foregroundStyle(palette.textMuted)
            }
            LabeledContent("Max Files / Message") {
              Text("\(uploads.maxFilesPerMessage)")
                .foregroundStyle(palette.textMuted)
            }
            LabeledContent("Max Message Total") {
              Text(formatBytes(uploads.maxMessageTotalBytes))
                .foregroundStyle(palette.textMuted)
            }
          }
        }
      }

      Section {
        NavigationLink(value: SettingsRoute.configYaml(scope: .global, profileSlug: nil)) {
          Label("Edit in config.yaml", systemImage: "chevron.left.forwardslash.chevron.right")
        }
      } footer: {
        Text("Per-profile token usage, charts, and state.db storage live under Profile → Usage & Storage.")
      }
    }
    .navigationTitle("Server & OTLP")
    .navigationBarTitleDisplayMode(.inline)
    .refreshable {
      await loadData(showLoader: false)
    }
    .task {
      await loadData(showLoader: health == nil && config == nil)
    }
  }

  private func loadData(showLoader: Bool) async {
    if showLoader {
      isLoading = true
    }
    do {
      async let healthTask = ZhermexAPIClient.shared.healthDetails()
      async let configTask = ZhermexAPIClient.shared.getConfig()
      let (healthRes, configRes) = try await (healthTask, configTask)
      if Task.isCancelled { return }
      health = healthRes
      config = configRes
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func formatUptime(_ secs: Int) -> String {
    let d = secs / 86_400
    let h = (secs % 86_400) / 3_600
    let m = (secs % 3_600) / 60
    if d > 0 { return "\(d)d \(h)h" }
    if h > 0 { return "\(h)h \(m)m" }
    if m > 0 { return "\(m)m \(secs % 60)s" }
    return "\(secs)s"
  }
}
