import SwiftUI
import ZhermexCore

/// Global Code integrations (`integrations.*` in `config.yaml`) and connectivity test.
struct IntegrationsSettingsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var t3Url = ""
  @State private var t3PublicUrl = ""
  @State private var t3ThreadUrlTemplate = ""
  @State private var t3Token = ""
  @State private var githubToken = ""
  /// Verbatim `global` document from `GET /config`; resent with only `integrations` swapped.
  @State private var globalObject: [String: JSONValue]?
  @State private var isLoaded = false
  @State private var isLoading = true
  @State private var isSaving = false
  @State private var isTesting = false
  @State private var testResult: CodeTestResult?
  @State private var errorMessage: String?
  @State private var saveFeedback: SaveFeedback?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    Form {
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

      if !isLoaded {
        Section {
          HStack(spacing: 10) {
            if isLoading {
              ProgressView()
            }
            Text(isLoading ? "Loading configuration…" : "Configuration unavailable.")
              .foregroundStyle(palette.textMuted)
            Spacer(minLength: 8)
            if !isLoading {
              Button("Retry") {
                Task { await loadConfig() }
              }
            }
          }
        }
      } else {
        integrationsSection(palette: palette)
        connectionTestSection(palette: palette)
      }
    }
    .navigationTitle("Integrations")
    .navigationBarTitleDisplayMode(.inline)
    .task {
      await loadConfig()
    }
  }

  // MARK: - Sections

  private func integrationsSection(palette: ZhermexPalette) -> some View {
    Section {
      field("T3 Code URL", text: $t3Url, prompt: "http://jupiter.zrx.sh:3773", keyboard: .URL)
      field("T3 Public URL", text: $t3PublicUrl, prompt: "https://app.t3.codes", keyboard: .URL)
      field(
        "Thread URL Template (optional)",
        text: $t3ThreadUrlTemplate,
        prompt: "{public_url}/threads/{environment_id}/{thread_id}"
      )
      field("T3 Code Token", text: $t3Token, prompt: "${T3CODE_TOKEN}", monospaced: true)
      field("GitHub Token", text: $githubToken, prompt: "${GITHUB_TOKEN}", monospaced: true)

      Button {
        Task { await saveGlobal() }
      } label: {
        HStack {
          Spacer()
          if isSaving {
            ProgressView()
              .controlSize(.small)
          } else {
            Label("Save Global Integrations", systemImage: "tray.and.arrow.down")
              .font(.body.weight(.semibold))
          }
          Spacer()
        }
      }
      .disabled(isSaving)

      if let saveFeedback {
        Label(
          saveFeedback.message,
          systemImage: saveFeedback.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill"
        )
        .font(.caption)
        .foregroundStyle(saveFeedback.isError ? palette.error : palette.success)
      }
    } header: {
      Text("T3 Code & GitHub")
    } footer: {
      Text(
        "Shared by every profile (config.yaml). Tokens accept ${ENV_VAR} and ${SECRET:name} references. Saving requires an admin account."
      )
    }
  }

  private func connectionTestSection(palette: ZhermexPalette) -> some View {
    Section {
      Button {
        Task { await testConnections() }
      } label: {
        HStack {
          Spacer()
          if isTesting {
            ProgressView()
              .controlSize(.small)
          } else {
            Label("Test Connection", systemImage: "bolt")
              .font(.body.weight(.semibold))
          }
          Spacer()
        }
      }
      .disabled(isTesting)

      if let testResult {
        connectionRow("GitHub (tracker)", status: testResult.tracker, palette: palette)
        connectionRow("T3 Code (worker)", status: testResult.worker, palette: palette)
      }
    } header: {
      Text("Connection Test")
    } footer: {
      Text("Tests the current form values against GitHub and T3 Code without saving them first.")
    }
  }

  private func connectionRow(
    _ title: String,
    status: CodeConnectionStatus,
    palette: ZhermexPalette
  ) -> some View {
    let color = status.ok ? palette.success : palette.error

    return VStack(alignment: .leading, spacing: 4) {
      HStack(alignment: .top, spacing: 10) {
        Image(systemName: status.ok ? "checkmark.circle.fill" : "xmark.circle.fill")
          .foregroundStyle(color)
        VStack(alignment: .leading, spacing: 2) {
          Text(title)
            .font(.subheadline)
          Text(status.identity ?? status.kind)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        Spacer(minLength: 0)
      }

      if let detail = status.detail, !detail.isEmpty {
        Text(detail)
          .font(.caption)
          .foregroundStyle(palette.textMuted)
      }

      if let error = status.error, !error.isEmpty {
        Text(error)
          .font(.caption)
          .foregroundStyle(palette.error)
      }
    }
    .padding(.vertical, 2)
  }

  @ViewBuilder
  private func field(
    _ title: String,
    text: Binding<String>,
    prompt: String = "",
    monospaced: Bool = false,
    keyboard: UIKeyboardType = .default
  ) -> some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(alignment: .leading, spacing: 4) {
      Text(title)
        .font(.caption)
        .foregroundStyle(palette.textMuted)

      TextField(title, text: text, prompt: Text(prompt))
        .font(monospaced ? .body.monospaced() : .body)
    }
    .textInputAutocapitalization(.never)
    .autocorrectionDisabled()
    .keyboardType(keyboard)
  }

  // MARK: - Data

  private var integrationsPayload: IntegrationsConfig {
    let trimmedUrl = t3Url.trimmingCharacters(in: .whitespacesAndNewlines)
    let trimmedPublic = t3PublicUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    let trimmedTemplate = t3ThreadUrlTemplate.trimmingCharacters(in: .whitespacesAndNewlines)
    let trimmedT3Token = t3Token.trimmingCharacters(in: .whitespacesAndNewlines)
    let trimmedGithubToken = githubToken.trimmingCharacters(in: .whitespacesAndNewlines)

    return IntegrationsConfig(
      t3Code: T3CodeIntegrationConfig(
        url: trimmedUrl,
        publicUrl: trimmedPublic.isEmpty ? "https://app.t3.codes" : trimmedPublic,
        threadUrlTemplate: trimmedTemplate.isEmpty ? nil : trimmedTemplate,
        token: trimmedT3Token
      ),
      github: GitHubIntegrationConfig(token: trimmedGithubToken)
    )
  }

  private func loadConfig() async {
    isLoading = true
    isLoaded = false
    errorMessage = nil
    saveFeedback = nil
    testResult = nil
    do {
      let config = try await ZhermexAPIClient.shared.getConfig()
      if Task.isCancelled { return }
      guard let global = config.globalObject?.objectValue else {
        errorMessage = "The server returned an unexpected global configuration document."
        isLoading = false
        return
      }
      globalObject = global
      let t3Code = config.global?.integrations?.t3Code
      t3Url = t3Code?.url ?? ""
      t3PublicUrl = t3Code?.publicUrl ?? ""
      t3ThreadUrlTemplate = t3Code?.threadUrlTemplate ?? ""
      t3Token = t3Code?.token ?? ""
      githubToken = config.global?.integrations?.github.token ?? ""
      isLoaded = true
    } catch {
      if !Task.isCancelled {
        errorMessage = formatNetworkError(error)
      }
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func saveGlobal() async {
    guard var object = globalObject else { return }
    isSaving = true
    errorMessage = nil
    saveFeedback = nil
    do {
      object["integrations"] = try JSONValue(encoding: integrationsPayload)
      let updated = try await ZhermexAPIClient.shared.putConfig(scope: .global, object: .object(object))
      globalObject = updated.globalObject?.objectValue
      saveFeedback = SaveFeedback(message: "Global integrations saved.", isError: false)
      await auth.refreshCodeEnabled()
    } catch {
      saveFeedback = SaveFeedback(message: formatNetworkError(error), isError: true)
    }
    isSaving = false
  }

  private func testConnections() async {
    isTesting = true
    errorMessage = nil
    testResult = nil
    do {
      let integrations = integrationsPayload
      testResult = try await ZhermexAPIClient.shared.testCodeConnections(
        CodeTestRequest(t3Code: integrations.t3Code, github: integrations.github)
      )
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isTesting = false
  }
}

private struct SaveFeedback {
  let message: String
  let isError: Bool
}
