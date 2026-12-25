import SwiftUI
import ZhermexCore

struct SettingsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var scope: SettingsScope = .global
  @State private var selectedProfileSlug: String?
  @State private var healthStatus: HealthCheckState = .idle
  @State private var showLogoutConfirm = false

  private enum HealthCheckState: Equatable {
    case idle
    case checking
    case connected(version: String)
    case failed(String)
  }

  private var appVersion: String {
    (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "—"
  }

  private var targetProfile: ProfileRecord? {
    resolveSettingsTargetProfile(
      selectedSlug: selectedProfileSlug,
      activeProfile: auth.activeProfile,
      profiles: auth.profiles
    )
  }

  private var targetProfileSlug: String? {
    targetProfile?.slug
  }

  private var targetDisplayName: String {
    targetProfile?.displayName ?? targetProfile?.slug ?? "Profile"
  }

  private var isEditingNonActiveProfile: Bool {
    guard let targetSlug = targetProfile?.slug, let activeSlug = auth.activeProfile?.slug else {
      return false
    }
    return targetSlug != activeSlug
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    @Bindable var bindableAuth = auth

    List {
      Section {
        accountHeader(palette: palette)
      }

      Section {
        Picker("Scope", selection: $scope) {
          ForEach(SettingsScope.allCases) { item in
            Text(scopeSegmentLabel(for: item)).tag(item)
          }
        }
        .pickerStyle(.segmented)
      } footer: {
        Text(
          scope == .global
            ? "Global settings apply across the entire Zhermex instance (config.yaml & account)."
            : "Profile settings only apply to the selected profile (profile.yaml & workspace)."
        )
      }

      if scope == .global {
        globalScopeSections(palette: palette)
      } else {
        profileScopeSections(palette: palette)
      }

      Section("Appearance") {
        Picker("Appearance", selection: $bindableAuth.appearanceMode) {
          ForEach(AppearanceMode.allCases) { mode in
            Text(mode.displayLabel).tag(mode)
          }
        }
        .pickerStyle(.segmented)
      }

      Section {
        Button(role: .destructive) {
          showLogoutConfirm = true
        } label: {
          HStack {
            Spacer()
            Label("Sign Out", systemImage: "rectangle.portrait.and.arrow.right")
              .font(.body.weight(.semibold))
            Spacer()
          }
        }
      } footer: {
        Text("Zhermex iOS v\(appVersion)")
          .frame(maxWidth: .infinity, alignment: .center)
          .padding(.top, 4)
      }
    }
    .navigationTitle("Settings")
    .refreshable {
      await runHealthCheck()
    }
    .task(id: auth.serverUrl) {
      await runHealthCheck()
    }
    .onChange(of: auth.profileVersion) { _, _ in
      selectedProfileSlug = nil
    }
    .alert("Sign Out", isPresented: $showLogoutConfirm) {
      Button("Cancel", role: .cancel) {}
      Button("Sign Out", role: .destructive) {
        Task {
          await auth.logout()
        }
      }
    } message: {
      Text("Are you sure you want to sign out of \(auth.serverUrl)?")
    }
  }

  // MARK: - Scoped Sections

  @ViewBuilder
  private func globalScopeSections(palette: ZhermexPalette) -> some View {
    let instanceSections = SettingsCatalog.globalSections.filter { $0.sourceFile == .configYaml }
    let accountSections = SettingsCatalog.globalSections.filter { $0.sourceFile == .account }

    Section {
      ForEach(instanceSections) { item in
        settingsRow(for: item, palette: palette)
      }
    } header: {
      Text("Instance · config.yaml")
    }

    Section {
      ForEach(accountSections) { item in
        if item.id == .profiles {
          NavigationLink(value: SettingsRoute.profiles) {
            HStack(spacing: 12) {
              Image(systemName: item.systemImage)
                .font(.body.weight(.medium))
                .foregroundStyle(palette.text)
                .frame(width: 24)
              VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                  .font(.body)
                  .foregroundStyle(palette.text)
                Text(item.subtitle)
                  .font(.caption)
                  .foregroundStyle(palette.textMuted)
              }
              Spacer()
              Text(auth.activeProfile?.displayName ?? "\(auth.profiles.count)")
                .font(.subheadline)
                .foregroundStyle(palette.textMuted)
                .lineLimit(1)
            }
          }
        } else {
          settingsRow(for: item, palette: palette)
        }
      }
    } header: {
      Text("Account & Access")
    }
  }

  @ViewBuilder
  private func profileScopeSections(palette: ZhermexPalette) -> some View {
    Section {
      targetProfileHeader(palette: palette)

      if auth.profiles.count > 1 {
        profilePickerStrip(palette: palette)
      }
    } header: {
      Text("Target Profile")
    } footer: {
      if isEditingNonActiveProfile, let activeName = auth.activeProfile?.displayName {
        Text(
          "Editing \(targetDisplayName) without switching your active chat profile (\(activeName))."
        )
      } else if let slug = targetProfileSlug {
        Text("Changes below apply to \(slug)/profile.yaml and its workspace.")
      }
    }

    Section {
      ForEach(SettingsCatalog.profileSections) { item in
        settingsRow(for: item, palette: palette)
      }
    } header: {
      Text("\(targetDisplayName) · profile.yaml")
    }
  }

  @ViewBuilder
  private func targetProfileHeader(palette: ZhermexPalette) -> some View {
    HStack(spacing: 12) {
      ZhermexBotAvatar(profile: targetProfile, size: 36, paused: true)

      VStack(alignment: .leading, spacing: 2) {
        Text(targetDisplayName)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
          .lineLimit(1)

        if let slug = targetProfileSlug {
          Text("Editing: \(slug)")
            .font(.caption.monospaced())
            .foregroundStyle(palette.textMuted)
            .lineLimit(1)
        }
      }

      Spacer(minLength: 6)

      if isEditingNonActiveProfile, let slug = targetProfileSlug {
        Button("Set Active") {
          Task {
            await auth.switchProfile(slug: slug)
          }
        }
        .font(.caption.weight(.semibold))
        .buttonStyle(.bordered)
        .controlSize(.small)
      } else {
        Text("Active")
          .font(.caption2.weight(.semibold))
          .foregroundStyle(palette.success)
          .padding(.horizontal, 8)
          .padding(.vertical, 3)
          .background(palette.success.opacity(0.12), in: Capsule())
      }
    }
    .padding(.vertical, 2)
  }

  @ViewBuilder
  private func profilePickerStrip(palette: ZhermexPalette) -> some View {
    ScrollView(.horizontal, showsIndicators: false) {
      HStack(spacing: 8) {
        ForEach(auth.profiles) { profile in
          let isSelected = profile.slug == targetProfileSlug
          let isActiveChat = profile.slug == auth.activeProfile?.slug
          Button {
            selectedProfileSlug = profile.slug
          } label: {
            HStack(spacing: 6) {
              ZhermexBotAvatar(profile: profile, size: 18, paused: true)
              Text(profile.displayName)
                .font(.caption.weight(isSelected ? .semibold : .medium))
                .foregroundStyle(isSelected ? palette.accentText : palette.text)
                .lineLimit(1)
              if isActiveChat {
                Circle()
                  .fill(isSelected ? palette.accentText : palette.success)
                  .frame(width: 6, height: 6)
              }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(
              isSelected ? palette.accent : palette.surfaceMuted,
              in: Capsule()
            )
          }
          .buttonStyle(.plain)
          .accessibilityAddTraits(isSelected ? .isSelected : [])
        }
      }
      .padding(.vertical, 2)
    }
  }

  // MARK: - Account Header & Rows

  @ViewBuilder
  private func accountHeader(palette: ZhermexPalette) -> some View {
    VStack(alignment: .leading, spacing: 12) {
      HStack(spacing: 12) {
        ZhermexBotAvatar(profile: auth.activeProfile, size: 44)

        VStack(alignment: .leading, spacing: 3) {
          HStack(spacing: 6) {
            Text(auth.user.map { "@\($0.username)" } ?? "Signed in")
              .font(.headline)
              .foregroundStyle(palette.text)
              .lineLimit(1)

            if let role = auth.user?.role, !role.isEmpty {
              Text(role)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(palette.textMuted)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(palette.surfaceMuted, in: Capsule())
            }
          }

          if let profile = auth.activeProfile {
            Text("Active: \(profile.displayName) (\(profile.slug))")
              .font(.subheadline)
              .foregroundStyle(palette.textMuted)
              .lineLimit(1)
          }
        }

        Spacer(minLength: 4)

        GlassActionButton(
          title: healthStatus == .checking ? "…" : "Ping",
          compact: true,
          isLoading: healthStatus == .checking
        ) {
          Task {
            await runHealthCheck()
          }
        }
      }

      Divider()
        .overlay(palette.border)

      VStack(alignment: .leading, spacing: 4) {
        Text(auth.serverUrl)
          .font(.caption.monospaced())
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
          .truncationMode(.middle)

        HStack(spacing: 6) {
          Circle()
            .fill(statusColor(palette: palette))
            .frame(width: 8, height: 8)
          Text(statusLabel)
            .font(.caption)
            .foregroundStyle(statusColor(palette: palette))
            .lineLimit(2)
        }
      }
    }
    .padding(.vertical, 4)
  }

  @ViewBuilder
  private func settingsRow(for item: SettingsSectionMeta, palette: ZhermexPalette) -> some View {
    NavigationLink(value: route(for: item.id)) {
      HStack(spacing: 12) {
        Image(systemName: item.systemImage)
          .font(.body.weight(.medium))
          .foregroundStyle(palette.text)
          .frame(width: 24)
        VStack(alignment: .leading, spacing: 2) {
          Text(item.title)
            .font(.body)
            .foregroundStyle(palette.text)
          Text(item.subtitle)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
      }
    }
  }

  private func scopeSegmentLabel(for scope: SettingsScope) -> String {
    switch scope {
    case .global:
      return "Global"
    case .profile:
      if auth.profiles.count > 1 {
        return "Profile (\(auth.profiles.count))"
      }
      return targetProfile?.displayName ?? "Profile"
    }
  }

  private func route(for id: SettingsSectionId) -> SettingsRoute {
    switch id {
    case .systemHealth:
      return .systemHealth
    case .notifiers:
      return .notifiers
    case .integrations:
      return .integrations
    case .profiles:
      return .profiles
    case .tokens:
      return .tokens
    case .globalYaml:
      return .configYaml(scope: .global, profileSlug: nil)
    case .agentWeb:
      return .agentWeb(profileSlug: targetProfileSlug)
    case .memory:
      return .memory(profileSlug: targetProfileSlug)
    case .skills:
      return .skillsList(profileSlug: targetProfileSlug)
    case .mcp:
      return .mcp(profileSlug: targetProfileSlug)
    case .code:
      return .codeSettings(profileSlug: targetProfileSlug)
    case .profileUsage:
      return .profileUsage(profileSlug: targetProfileSlug)
    case .profileYaml:
      return .configYaml(scope: .profile, profileSlug: targetProfileSlug)
    }
  }

  private func statusColor(palette: ZhermexPalette) -> Color {
    switch healthStatus {
    case .idle, .checking: return palette.textMuted
    case .connected: return palette.success
    case .failed: return palette.error
    }
  }

  private var statusLabel: String {
    switch healthStatus {
    case .idle:
      return "Not checked"
    case .checking:
      return "Checking /api/v1/health…"
    case .connected(let version):
      return "Connected · Server v\(version) · App v\(appVersion)"
    case .failed(let message):
      return "Unreachable (\(message))"
    }
  }

  private func runHealthCheck() async {
    healthStatus = .checking
    do {
      let response = try await ZhermexAPIClient.shared.health(serverUrl: auth.serverUrl)
      if Task.isCancelled { return }
      healthStatus = .connected(version: response.version)
    } catch {
      if Task.isCancelled { return }
      healthStatus = .failed(formatNetworkError(error))
    }
  }
}
