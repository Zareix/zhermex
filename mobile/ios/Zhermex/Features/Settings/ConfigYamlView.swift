import SwiftUI
import ZhermexCore

struct ConfigYamlView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var scope: ConfigScope = .profile
  @State private var profileYaml: String = ""
  @State private var globalYaml: String = ""
  @State private var isLoaded = false
  @State private var isLoading = true
  @State private var isSaving = false
  @State private var flashMessage: String?
  @State private var errorMessage: String?

  private var activeYamlBinding: Binding<String> {
    Binding(
      get: { scope == .profile ? profileYaml : globalYaml },
      set: { newValue in
        if scope == .profile {
          profileYaml = newValue
        } else {
          globalYaml = newValue
        }
      }
    )
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(spacing: 12) {
      Picker("Config Scope", selection: $scope) {
        Text("profile.yaml").tag(ConfigScope.profile)
        Text("config.yaml").tag(ConfigScope.global)
      }
      .pickerStyle(.segmented)
      .padding(.horizontal)
      .padding(.top, 8)
      .onChange(of: scope) { _, _ in
        flashMessage = nil
        errorMessage = nil
      }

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
        ProgressView("Loading YAML…")
          .tint(palette.textMuted)
        Spacer()
      } else {
        TextEditor(text: activeYamlBinding)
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
    .navigationTitle("Config YAML")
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
    .task(id: auth.profileVersion) {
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
    errorMessage = nil
    do {
      let res = try await ZhermexAPIClient.shared.getConfig()
      if Task.isCancelled { return }
      profileYaml = res.profileYaml
      globalYaml = res.globalYaml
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
    let activeScope = scope
    let yaml = activeScope == .profile ? profileYaml : globalYaml
    do {
      let updated = try await ZhermexAPIClient.shared.putConfigYaml(scope: activeScope, yaml: yaml)
      profileYaml = updated.profileYaml
      globalYaml = updated.globalYaml
      flashMessage = "Saved & validated \(activeScope == .profile ? "profile.yaml" : "config.yaml")."
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isSaving = false
  }
}
