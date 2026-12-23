import SwiftUI
import ZhermexCore

/// Forms for the global Code integrations (`integrations.*`) and the active profile's rules (`code.*`).
struct CodeSettingsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var form = CodeConfigForm()
  /// Verbatim documents from `GET /config`. `PUT /config` replaces the whole document, so they are
  /// resent with only the Code keys swapped; without them nothing is saved.
  @State private var globalObject: [String: JSONValue]?
  @State private var profileObject: [String: JSONValue]?
  @State private var isLoaded = false
  @State private var isLoading = true
  @State private var isSavingGlobal = false
  @State private var isSavingProfile = false
  @State private var isTesting = false
  @State private var testResult: CodeTestResult?
  @State private var flashMessage: String?
  @State private var errorMessage: String?
  @State private var globalFeedback: SaveFeedback?
  @State private var profileFeedback: SaveFeedback?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    Form {
      if let flashMessage {
        banner(flashMessage, color: palette.success)
      }

      if let errorMessage {
        banner(errorMessage, color: palette.error)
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
        globalSection
        connectionTestSection(palette: palette)
        reposSection
        rulesSection
        modelsSection
        cleanupSection

        Section {
          saveButton("Save Profile Rules", isLoading: isSavingProfile) {
            Task { await saveProfile() }
          }
          if let profileFeedback {
            feedbackRow(profileFeedback, palette: palette)
          }
        } footer: {
          Text(
            "The Code tab appears when both integrations are configured and this profile has at least one repository."
          )
        }
      }
    }
    .navigationTitle("Code & Integrations")
    .navigationBarTitleDisplayMode(.inline)
    .task(id: auth.profileVersion) {
      await loadConfig()
    }
  }

  // MARK: - Sections

  private var globalSection: some View {
    Section {
      field("T3 Code URL", text: $form.t3Url, prompt: "http://jupiter.zrx.sh:3773", keyboard: .URL)
      field("T3 Public URL", text: $form.t3PublicUrl, prompt: "https://app.t3.codes", keyboard: .URL)
      field(
        "Thread URL Template (optional)",
        text: $form.t3ThreadUrlTemplate,
        prompt: "{public_url}/threads/{environment_id}/{thread_id}"
      )
      field("T3 Code Token", text: $form.t3Token, prompt: "${T3CODE_TOKEN}", monospaced: true)
      field("GitHub Token", text: $form.githubToken, prompt: "${GITHUB_TOKEN}", monospaced: true)

      saveButton("Save Global Integrations", isLoading: isSavingGlobal) {
        Task { await saveGlobal() }
      }

      if let globalFeedback {
        feedbackRow(globalFeedback, palette: ZhermexPalette.forScheme(colorScheme))
      }
    } header: {
      Text("Global Integrations")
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

  private var reposSection: some View {
    Section {
      ForEach($form.repos) { $repo in
        VStack(alignment: .leading, spacing: 8) {
          field("Repository", text: $repo.repo, prompt: "owner/name")
          field("T3 Project", text: $repo.project, prompt: "zhermex")
          field("Base Ref (optional)", text: $repo.baseRef, prompt: "origin/main")
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
          Button(role: .destructive) {
            form.repos.removeAll { $0.id == repo.id }
          } label: {
            Label("Delete", systemImage: "trash")
          }
        }
      }

      Button {
        form.repos.append(RepoDraft())
      } label: {
        Label("Add Repository", systemImage: "plus")
      }
    } header: {
      Text("Repositories · \(auth.activeProfile?.displayName ?? "Profile")")
    } footer: {
      Text(
        "Only issues from these GitHub repositories are tracked. The T3 project is the workspace title opened in T3 Code; the base ref defaults to origin/<default branch>."
      )
    }
  }

  private var rulesSection: some View {
    Section("Issue Rules") {
      field("Max Issues Per Run", text: $form.maxPerRun, keyboard: .numberPad)
      field("Retry After (days)", text: $form.retryAfterDays, keyboard: .numberPad)
      field("Skip Labels", text: $form.skipLabels, prompt: "draft, renovate, wontfix")
      field("High Tier Label", text: $form.tierHighLabel)
      field("Low Tier Label", text: $form.tierLowLabel)
    }
  }

  private var modelsSection: some View {
    Section("Models") {
      field("High Tier Model", text: $form.modelHigh)
      field("Low Tier Model", text: $form.modelLow)
    }
  }

  private var cleanupSection: some View {
    Section {
      Picker("Cleanup Mode", selection: $form.cleanupMode) {
        ForEach(CodeCleanupMode.allCases) { mode in
          Text(mode.rawValue.replacingOccurrences(of: "_", with: " ")).tag(mode)
        }
      }

      field("Orphan After (days)", text: $form.orphanAfterDays, keyboard: .numberPad)
    } header: {
      Text("Branch Cleanup")
    } footer: {
      Text(
        "Only t3/* and screenshots/pr-<N> branches are ever deleted. Protected and default branches are never touched."
      )
    }
  }

  // MARK: - Shared Builders

  private func banner(_ text: String, color: Color) -> some View {
    Section {
      Text(text)
        .font(.caption)
        .foregroundStyle(color)
    }
  }

  private func feedbackRow(_ feedback: SaveFeedback, palette: ZhermexPalette) -> some View {
    Label(
      feedback.message,
      systemImage: feedback.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill"
    )
    .font(.caption)
    .foregroundStyle(feedback.isError ? palette.error : palette.success)
  }

  /// A captioned single-line input; the caption stays visible once a value is typed.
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

  private func saveButton(_ title: String, isLoading: Bool, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      HStack {
        Spacer()
        if isLoading {
          ProgressView()
            .controlSize(.small)
        } else {
          Label(title, systemImage: "tray.and.arrow.down")
            .font(.body.weight(.semibold))
        }
        Spacer()
      }
    }
    .disabled(isLoading)
  }

  // MARK: - Data

  private func loadConfig() async {
    isLoading = true
    isLoaded = false
    flashMessage = nil
    errorMessage = nil
    globalFeedback = nil
    profileFeedback = nil
    testResult = nil
    do {
      let config = try await ZhermexAPIClient.shared.getConfig()
      if Task.isCancelled { return }
      guard let global = config.globalObject?.objectValue, let profile = config.profileObject.objectValue
      else {
        errorMessage = "The server returned an unexpected configuration document."
        isLoading = false
        return
      }
      globalObject = global
      profileObject = profile
      form = CodeConfigForm(config: config)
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
    isSavingGlobal = true
    errorMessage = nil
    flashMessage = nil
    globalFeedback = nil
    do {
      object["integrations"] = try JSONValue(encoding: form.integrations)
      let updated = try await ZhermexAPIClient.shared.putConfig(scope: .global, object: .object(object))
      globalObject = updated.globalObject?.objectValue
      globalFeedback = SaveFeedback(message: "Global integrations saved.", isError: false)
      await auth.refreshCodeEnabled()
    } catch {
      globalFeedback = SaveFeedback(message: formatNetworkError(error), isError: true)
    }
    isSavingGlobal = false
  }

  private func saveProfile() async {
    guard var object = profileObject else { return }
    isSavingProfile = true
    errorMessage = nil
    flashMessage = nil
    profileFeedback = nil
    do {
      object["code"] = try JSONValue(encoding: form.code())
      let updated = try await ZhermexAPIClient.shared.putConfig(scope: .profile, object: .object(object))
      profileObject = updated.profileObject.objectValue
      profileFeedback = SaveFeedback(message: "Profile code rules saved.", isError: false)
      await auth.refreshCodeEnabled()
    } catch {
      profileFeedback = SaveFeedback(message: formatNetworkError(error), isError: true)
    }
    isSavingProfile = false
  }

  private func testConnections() async {
    isTesting = true
    errorMessage = nil
    testResult = nil
    do {
      let integrations = form.integrations
      testResult = try await ZhermexAPIClient.shared.testCodeConnections(
        CodeTestRequest(t3Code: integrations.t3Code, github: integrations.github)
      )
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isTesting = false
  }
}

// MARK: - Form State

private struct SaveFeedback {
  let message: String
  let isError: Bool
}

private struct RepoDraft: Identifiable {
  let id = UUID()
  var repo = ""
  var project = ""
  var baseRef = ""
}

/// Editable copy of the Code config; starts from the server-side defaults.
private struct CodeConfigForm {
  var t3Url = ""
  var t3PublicUrl = ""
  var t3ThreadUrlTemplate = ""
  var t3Token = ""
  var githubToken = ""
  var repos: [RepoDraft] = []
  var maxPerRun = "2"
  var retryAfterDays = "7"
  var skipLabels = ProfileCodeConfig().skipLabels.joined(separator: ", ")
  var tierHighLabel = "tier:high"
  var tierLowLabel = "tier:low"
  var modelHigh = ProfileCodeConfig().models.high
  var modelLow = ProfileCodeConfig().models.low
  var cleanupMode: CodeCleanupMode = .dryRun
  var orphanAfterDays = "7"
}

extension CodeConfigForm {
  init(config: ConfigFullResponse) {
    self.init()

    let t3Code = config.global?.integrations?.t3Code
    t3Url = t3Code?.url ?? ""
    t3PublicUrl = t3Code?.publicUrl ?? ""
    t3ThreadUrlTemplate = t3Code?.threadUrlTemplate ?? ""
    t3Token = t3Code?.token ?? ""
    githubToken = config.global?.integrations?.github.token ?? ""

    // Servers predating Code orchestration omit `code`; keep their document intact and edit defaults.
    let code = config.profile.code ?? ProfileCodeConfig()
    repos = code.repos.map {
      RepoDraft(repo: $0.repo, project: $0.t3Project, baseRef: $0.baseRef ?? "")
    }
    maxPerRun = String(code.maxPerRun)
    retryAfterDays = String(code.retryAfterDays)
    skipLabels = code.skipLabels.joined(separator: ", ")
    tierHighLabel = code.tierHighLabel
    tierLowLabel = code.tierLowLabel
    modelHigh = code.models.high
    modelLow = code.models.low
    cleanupMode = code.cleanup.mode
    orphanAfterDays = String(code.cleanup.orphanAfterDays)
  }

  var integrations: IntegrationsConfig {
    IntegrationsConfig(
      t3Code: T3CodeIntegrationConfig(
        url: t3Url.trimmed,
        publicUrl: t3PublicUrl.trimmed.isEmpty ? "https://app.t3.codes" : t3PublicUrl.trimmed,
        threadUrlTemplate: t3ThreadUrlTemplate.trimmed.isEmpty ? nil : t3ThreadUrlTemplate.trimmed,
        token: t3Token.trimmed
      ),
      github: GitHubIntegrationConfig(token: githubToken.trimmed)
    )
  }

  /// Throws an `APIClientError` describing the first invalid rule, so nothing is sent to the server.
  func code() throws -> ProfileCodeConfig {
    var entries: [CodeRepoConfig] = []
    for draft in repos {
      let repo = draft.repo.trimmed
      let project = draft.project.trimmed
      let baseRef = draft.baseRef.trimmed
      // A row left completely blank is dropped instead of rejected.
      if repo.isEmpty && project.isEmpty && baseRef.isEmpty { continue }
      guard !repo.isEmpty, !project.isEmpty else {
        throw APIClientError(
          status: 0,
          message: "Every repository needs both an owner/name and a T3 project."
        )
      }
      entries.append(CodeRepoConfig(repo: repo, t3Project: project, baseRef: baseRef.isEmpty ? nil : baseRef))
    }

    guard let maxPerRun = positiveInt(maxPerRun) else {
      throw APIClientError(status: 0, message: "Max issues per run must be a positive whole number.")
    }
    guard let retryAfterDays = nonNegativeInt(retryAfterDays) else {
      throw APIClientError(status: 0, message: "Retry after (days) must be a non-negative whole number.")
    }
    guard let orphanAfterDays = nonNegativeInt(orphanAfterDays) else {
      throw APIClientError(status: 0, message: "Orphan after (days) must be a non-negative whole number.")
    }
    guard !modelHigh.trimmed.isEmpty, !modelLow.trimmed.isEmpty else {
      throw APIClientError(status: 0, message: "Both tier models are required.")
    }

    return ProfileCodeConfig(
      repos: entries,
      maxPerRun: maxPerRun,
      retryAfterDays: retryAfterDays,
      skipLabels: splitList(skipLabels),
      tierHighLabel: tierHighLabel.trimmed,
      tierLowLabel: tierLowLabel.trimmed,
      models: CodeModelsConfig(high: modelHigh.trimmed, low: modelLow.trimmed),
      cleanup: CodeCleanupConfig(mode: cleanupMode, orphanAfterDays: orphanAfterDays)
    )
  }

  private func positiveInt(_ text: String) -> Int? {
    guard let value = Int(text.trimmed) else { return nil }
    return value > 0 ? value : nil
  }

  private func nonNegativeInt(_ text: String) -> Int? {
    guard let value = Int(text.trimmed) else { return nil }
    return value >= 0 ? value : nil
  }

  private func splitList(_ text: String) -> [String] {
    var seen = Set<String>()
    return text.split(separator: ",").map(\.trimmed).filter { !$0.isEmpty && seen.insert($0).inserted }
  }
}

extension StringProtocol {
  fileprivate var trimmed: String {
    trimmingCharacters(in: .whitespacesAndNewlines)
  }
}
