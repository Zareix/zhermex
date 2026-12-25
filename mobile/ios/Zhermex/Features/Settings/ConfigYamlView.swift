import SwiftUI
import ZhermexCore

/// Direct validated YAML editor bound to a single scope (`profile.yaml` or `config.yaml`).
struct ConfigYamlView: View {
  let scope: ConfigScope
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var yamlContent: String = ""
  @State private var isLoaded = false
  @State private var isLoading = true
  @State private var isSaving = false
  @State private var flashMessage: String?
  @State private var errorMessage: String?

  private var targetProfile: ProfileRecord? {
    guard scope == .profile else { return nil }
    return resolvedSettingsProfile(for: profileSlug, auth: auth)
  }

  private var effectiveSlug: String? {
    guard scope == .profile else { return nil }
    return targetProfile?.slug ?? profileSlug
  }

  private var isActiveProfile: Bool {
    guard let effectiveSlug else { return true }
    return effectiveSlug == auth.activeProfile?.slug
  }

  private var fileName: String {
    scope == .profile ? "profile.yaml" : "config.yaml"
  }

  private var reloadKey: String {
    if scope == .profile {
      return "profile-\(effectiveSlug ?? "")-\(auth.profileVersion)"
    }
    return "global-\(auth.profileVersion)"
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(spacing: 12) {
      Group {
        if scope == .profile {
          ProfileTargetBanner(
            profile: targetProfile,
            fallbackSlug: effectiveSlug,
            isActiveProfile: isActiveProfile,
            fileLabel: "profile.yaml"
          )
        } else {
          GlobalScopeBanner(fileLabel: "config.yaml")
        }
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(palette.surface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 12, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
      .padding(.horizontal)
      .padding(.top, 8)

      HStack {
        Text("Auto-backup & schema validation enabled")
          .font(.caption)
          .foregroundStyle(palette.textMuted)
        Spacer()
      }
      .padding(.horizontal)

      if let flashMessage {
        banner(text: flashMessage, color: palette.success)
          .padding(.horizontal)
      }

      if let errorMessage {
        banner(text: errorMessage, color: palette.error)
          .padding(.horizontal)
      }

      if isLoading {
        Spacer()
        ProgressView("Loading \(fileName)…")
          .tint(palette.textMuted)
        Spacer()
      } else {
        TextEditor(text: $yamlContent)
          .font(.system(.footnote, design: .monospaced))
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .scrollContentBackground(.hidden)
          .padding(10)
          .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
          .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
              .strokeBorder(errorMessage != nil ? palette.error : palette.border, lineWidth: 1)
          )
          .padding(.horizontal)
          .padding(.bottom, 12)
      }
    }
    .background(palette.background.ignoresSafeArea())
    .navigationTitle(fileName)
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Button {
          Task {
            await saveConfig()
          }
        } label: {
          if isSaving {
            ProgressView()
              .controlSize(.small)
          } else {
            Text("Save")
              .fontWeight(.semibold)
          }
        }
        .disabled(!isLoaded || isLoading || isSaving)
      }
    }
    .task(id: reloadKey) {
      await loadConfig()
    }
  }

  @ViewBuilder
  private func banner(text: String, color: Color) -> some View {
    Text(text)
      .font(.caption)
      .foregroundStyle(color)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(color.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
  }

  private func loadConfig() async {
    isLoading = true
    isLoaded = false
    flashMessage = nil
    errorMessage = nil
    do {
      let res = try await ZhermexAPIClient.shared.getConfig(profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      yamlContent = scope == .profile ? res.profileYaml : res.globalYaml
      isLoaded = true
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func saveConfig() async {
    isSaving = true
    flashMessage = nil
    errorMessage = nil
    do {
      let updated = try await ZhermexAPIClient.shared.putConfigYaml(
        scope: scope,
        yaml: yamlContent,
        profileSlug: effectiveSlug
      )
      yamlContent = scope == .profile ? updated.profileYaml : updated.globalYaml
      let label =
        if scope == .profile, let slug = effectiveSlug {
          "\(slug)/profile.yaml"
        } else {
          fileName
        }
      flashMessage = "Saved & validated \(label)."
      await auth.refreshCodeEnabled()
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isSaving = false
  }
}
