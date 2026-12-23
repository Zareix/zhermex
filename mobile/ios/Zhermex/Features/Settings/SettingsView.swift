import SwiftUI
import ZhermexCore

struct SettingsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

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

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    @Bindable var bindableAuth = auth

    List {
      Section {
        accountHeader(palette: palette)
      }

      Section("Appearance") {
        Picker("Appearance", selection: $bindableAuth.appearanceMode) {
          ForEach(AppearanceMode.allCases) { mode in
            Text(mode.displayLabel).tag(mode)
          }
        }
        .pickerStyle(.segmented)
      }

      Section("Agent & Workspace") {
        settingsLink(
          route: .memory,
          title: "Memory & Soul",
          subtitle: "MEMORY.md, USER.md, SOUL.md",
          systemImage: "doc.text",
          palette: palette
        )
        settingsLink(
          route: .skillsList,
          title: "Skills",
          subtitle: "View, edit and create agent skills",
          systemImage: "sparkles",
          palette: palette
        )
        settingsLink(
          route: .mcp,
          title: "MCP Servers",
          subtitle: "Connected tools & hot-reload",
          systemImage: "puzzlepiece.extension",
          palette: palette
        )
        settingsLink(
          route: .observability,
          title: "Usage & Health",
          subtitle: "Tokens, tool latency, storage & OTLP",
          systemImage: "chart.bar.xaxis",
          palette: palette
        )
        settingsLink(
          route: .notifications,
          title: "Notifications & Web",
          subtitle: "Bark / Webhook test & web tools",
          systemImage: "bell.badge",
          palette: palette
        )
        settingsLink(
          route: .codeSettings,
          title: "Code & Integrations",
          subtitle: "GitHub, T3 Code, repos & cleanup",
          systemImage: "arrow.triangle.branch",
          palette: palette
        )
        settingsLink(
          route: .configYaml,
          title: "Config YAML",
          subtitle: "Profile & Global configuration",
          systemImage: "chevron.left.forwardslash.chevron.right",
          palette: palette
        )
      }

      Section("Account & Access") {
        NavigationLink(value: SettingsRoute.profiles) {
          HStack(spacing: 12) {
            Image(systemName: "person.2")
              .font(.body.weight(.medium))
              .foregroundStyle(palette.text)
              .frame(width: 24)
            VStack(alignment: .leading, spacing: 2) {
              Text("Profiles")
                .font(.body)
                .foregroundStyle(palette.text)
              Text("Isolated workspaces & histories")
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

        settingsLink(
          route: .tokens,
          title: "API Tokens",
          subtitle: "Manage Bearer tokens for mobile & CLI",
          systemImage: "key.horizontal",
          palette: palette
        )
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
            Text("Profile: \(profile.displayName) (\(profile.slug))")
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
  private func settingsLink(
    route: SettingsRoute,
    title: String,
    subtitle: String,
    systemImage: String,
    palette: ZhermexPalette
  ) -> some View {
    NavigationLink(value: route) {
      HStack(spacing: 12) {
        Image(systemName: systemImage)
          .font(.body.weight(.medium))
          .foregroundStyle(palette.text)
          .frame(width: 24)
        VStack(alignment: .leading, spacing: 2) {
          Text(title)
            .font(.body)
            .foregroundStyle(palette.text)
          Text(subtitle)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
      }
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
