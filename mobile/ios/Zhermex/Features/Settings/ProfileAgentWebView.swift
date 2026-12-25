import SwiftUI
import ZhermexCore

/// Profile-scoped summary of Agent Model, Notification Rules, and Web Tools (`profile.yaml`).
struct ProfileAgentWebView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var config: ConfigFullResponse?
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

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      Section {
        ProfileTargetBanner(
          profile: targetProfile,
          fallbackSlug: effectiveSlug,
          isActiveProfile: isActiveProfile,
          fileLabel: "profile.yaml"
        )
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }

      if isLoading && config == nil {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading profile configuration…")
              .foregroundStyle(palette.textMuted)
          }
        }
      } else if let config {
        Section("Agent & Model") {
          LabeledContent("Provider") {
            Text(config.profile.model.provider)
              .foregroundStyle(palette.text)
          }
          LabeledContent("Model") {
            Text(config.profile.model.name)
              .font(.subheadline.monospaced())
              .foregroundStyle(palette.text)
          }
          if let temperature = config.profile.model.temperature {
            LabeledContent("Temperature") {
              Text(String(format: "%.2f", temperature))
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(palette.textMuted)
            }
          }
          if let maxTokens = config.profile.model.maxTokens {
            LabeledContent("Max Tokens") {
              Text("\(maxTokens)")
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(palette.textMuted)
            }
          }
          if let vision = config.profile.visionModel {
            LabeledContent("Vision Override") {
              Text("\(vision.provider) / \(vision.name)")
                .font(.caption.monospaced())
                .foregroundStyle(palette.textMuted)
            }
          }
        }

        Section("Notification Rules") {
          LabeledContent("Default Notifier") {
            Text(config.profile.notifications.defaultNotifier ?? "None")
              .foregroundStyle(palette.text)
          }
          LabeledContent("Long Run Alert") {
            if let secs = config.profile.notifications.onLongRunSecs, secs > 0 {
              Text("\(secs)s")
                .foregroundStyle(palette.textMuted)
            } else {
              Text("Off")
                .foregroundStyle(palette.textMuted)
            }
          }
          LabeledContent("Cron Failure Alert") {
            Text(config.profile.notifications.onCronFailure ? "On" : "Off")
              .foregroundStyle(
                config.profile.notifications.onCronFailure ? palette.success : palette.textMuted
              )
          }
        }

        Section("Web Tools") {
          LabeledContent("web_fetch") {
            VStack(alignment: .trailing, spacing: 2) {
              Text(config.profile.tools.webFetch.provider)
                .foregroundStyle(palette.text)
              if !config.profile.tools.webFetch.command.isEmpty {
                Text(config.profile.tools.webFetch.command)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              }
            }
          }

          LabeledContent("web_search") {
            VStack(alignment: .trailing, spacing: 2) {
              Text(config.profile.tools.webSearch.provider)
                .foregroundStyle(palette.text)
              if !config.profile.tools.webSearch.url.isEmpty {
                Text(config.profile.tools.webSearch.url)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              } else if !config.profile.tools.webSearch.command.isEmpty {
                Text(config.profile.tools.webSearch.command)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              }
            }
          }
        }

        Section {
          NavigationLink(value: SettingsRoute.configYaml(scope: .profile, profileSlug: effectiveSlug)) {
            Label("Edit in profile.yaml", systemImage: "chevron.left.forwardslash.chevron.right")
          }
        } footer: {
          Text(
            "Global LLM providers and notification channels are configured under Global settings (config.yaml)."
          )
        }
      }
    }
    .navigationTitle("Agent, Alerts & Web")
    .navigationBarTitleDisplayMode(.inline)
    .refreshable {
      await loadConfig()
    }
    .task(id: "\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await loadConfig()
    }
  }

  private func loadConfig() async {
    isLoading = config == nil
    do {
      let res = try await ZhermexAPIClient.shared.getConfig(profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      config = res
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }
}
