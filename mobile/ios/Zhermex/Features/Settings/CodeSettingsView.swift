import SwiftUI
import ZhermexCore

/// Profile-scoped Code orchestration rules (`code.*` in `profile.yaml`).
/// Global T3 Code and GitHub credentials live under Global → Integrations (`IntegrationsSettingsView`).
struct CodeSettingsView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var form = ProfileCodeForm()
  /// Verbatim `profile` document from `GET /config`; resent with only `code` swapped.
  @State private var profileObject: [String: JSONValue]?
  @State private var isLoaded = false
  @State private var isLoading = true
  @State private var isSaving = false
  @State private var errorMessage: String?
  @State private var saveFeedback: CodeSaveFeedback?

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

    Form {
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
        reposSection
        rulesSection
        modelsSection

        Section {
          Button {
            Task { await saveProfile() }
          } label: {
            HStack {
              Spacer()
              if isSaving {
                ProgressView()
                  .controlSize(.small)
              } else {
                Label("Save Profile Rules", systemImage: "tray.and.arrow.down")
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
        } footer: {
          Text(
            "Global T3 Code & GitHub credentials are configured under Global → Integrations. The Code tab appears when integrations are configured and at least one profile has a repository."
          )
        }
      }
    }
    .navigationTitle("Code")
    .navigationBarTitleDisplayMode(.inline)
    .task(id: "\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await loadConfig()
    }
  }

  // MARK: - Sections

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
      Text("Repositories")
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

  // MARK: - Shared Builders

  @ViewBuilder
  private func field(
    _ title: String,
    text: Binding<String>,
    prompt: String = "",
    keyboard: UIKeyboardType = .default
  ) -> some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(alignment: .leading, spacing: 4) {
      Text(title)
        .font(.caption)
        .foregroundStyle(palette.textMuted)

      TextField(title, text: text, prompt: Text(prompt))
        .font(.body)
    }
    .textInputAutocapitalization(.never)
    .autocorrectionDisabled()
    .keyboardType(keyboard)
  }

  // MARK: - Data

  private func loadConfig() async {
    isLoading = true
    isLoaded = false
    errorMessage = nil
    saveFeedback = nil
    do {
      let config = try await ZhermexAPIClient.shared.getConfig(profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      guard let profile = config.profileObject.objectValue else {
        errorMessage = "The server returned an unexpected profile configuration document."
        isLoading = false
        return
      }
      profileObject = profile
      form = ProfileCodeForm(config: config)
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

  private func saveProfile() async {
    guard var object = profileObject else { return }
    isSaving = true
    errorMessage = nil
    saveFeedback = nil
    do {
      object["code"] = try JSONValue(encoding: form.code())
      let updated = try await ZhermexAPIClient.shared.putConfig(
        scope: .profile,
        object: .object(object),
        profileSlug: effectiveSlug
      )
      profileObject = updated.profileObject.objectValue
      saveFeedback = CodeSaveFeedback(message: "Profile code rules saved.", isError: false)
      await auth.refreshCodeEnabled()
    } catch {
      saveFeedback = CodeSaveFeedback(message: formatNetworkError(error), isError: true)
    }
    isSaving = false
  }
}

// MARK: - Form State

private struct CodeSaveFeedback {
  let message: String
  let isError: Bool
}

private struct RepoDraft: Identifiable {
  let id = UUID()
  var repo = ""
  var project = ""
  var baseRef = ""
}

/// Editable copy of the profile Code config; starts from the server-side defaults.
private struct ProfileCodeForm {
  var repos: [RepoDraft] = []
  var maxPerRun = "2"
  var retryAfterDays = "7"
  var skipLabels = ProfileCodeConfig().skipLabels.joined(separator: ", ")
  var tierHighLabel = "tier:high"
  var tierLowLabel = "tier:low"
  var modelHigh = ProfileCodeConfig().models.high
  var modelLow = ProfileCodeConfig().models.low
}

extension ProfileCodeForm {
  init(config: ConfigFullResponse) {
    self.init()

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
  }

  /// Throws an `APIClientError` describing the first invalid rule, so nothing is sent to the server.
  func code() throws -> ProfileCodeConfig {
    var entries: [CodeRepoConfig] = []
    for draft in repos {
      let repo = trim(draft.repo)
      let project = trim(draft.project)
      let baseRef = trim(draft.baseRef)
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
    guard !trim(modelHigh).isEmpty, !trim(modelLow).isEmpty else {
      throw APIClientError(status: 0, message: "Both tier models are required.")
    }

    return ProfileCodeConfig(
      repos: entries,
      maxPerRun: maxPerRun,
      retryAfterDays: retryAfterDays,
      skipLabels: splitList(skipLabels),
      tierHighLabel: trim(tierHighLabel),
      tierLowLabel: trim(tierLowLabel),
      models: CodeModelsConfig(high: trim(modelHigh), low: trim(modelLow))
    )
  }

  private func trim(_ text: some StringProtocol) -> String {
    text.trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func positiveInt(_ text: String) -> Int? {
    guard let value = Int(trim(text)) else { return nil }
    return value > 0 ? value : nil
  }

  private func nonNegativeInt(_ text: String) -> Int? {
    guard let value = Int(trim(text)) else { return nil }
    return value >= 0 ? value : nil
  }

  private func splitList(_ text: String) -> [String] {
    var seen = Set<String>()
    return text.split(separator: ",").map(trim).filter { !$0.isEmpty && seen.insert($0).inserted }
  }
}
