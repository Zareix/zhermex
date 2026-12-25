import SwiftUI
import ZhermexCore

struct McpView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var servers: [McpServerStatus] = []
  @State private var isLoading = true
  @State private var isReloading = false
  @State private var flashMessage: String?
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

      if let flashMessage {
        Section {
          Text(flashMessage)
            .font(.caption)
            .foregroundStyle(palette.success)
        }
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }

      if isLoading && servers.isEmpty {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading MCP servers…")
              .foregroundStyle(palette.textMuted)
          }
        }
      } else if servers.isEmpty {
        Section {
          ContentUnavailableView {
            Label("No MCP Servers", systemImage: "puzzlepiece.extension")
          } description: {
            Text("No MCP servers configured in this profile. Add them under profile.yaml.")
          }
        }
        .listRowBackground(Color.clear)
      } else {
        ForEach(servers) { server in
          Section {
            VStack(alignment: .leading, spacing: 8) {
              HStack(spacing: 8) {
                Circle()
                  .fill(statusColor(for: server, palette: palette))
                  .frame(width: 9, height: 9)

                Text(server.name)
                  .font(.headline)
                  .foregroundStyle(palette.text)

                Spacer()

                Text(server.transport)
                  .font(.caption2.weight(.semibold).monospaced())
                  .foregroundStyle(palette.textMuted)
                  .padding(.horizontal, 8)
                  .padding(.vertical, 3)
                  .background(palette.surfaceMuted, in: Capsule())
              }

              Text(statusDescription(for: server))
                .font(.caption)
                .foregroundStyle(statusColor(for: server, palette: palette))

              if let error = server.error, !error.isEmpty {
                Text(error)
                  .font(.caption)
                  .foregroundStyle(palette.error)
                  .padding(8)
                  .frame(maxWidth: .infinity, alignment: .leading)
                  .background(
                    palette.error.opacity(0.1), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
              }
            }
            .padding(.vertical, 2)

            DisclosureGroup("Tools (\(server.tools.count))") {
              if server.tools.isEmpty {
                Text("No tools discovered.")
                  .font(.caption)
                  .foregroundStyle(palette.textMuted)
              } else {
                ForEach(server.tools) { tool in
                  VStack(alignment: .leading, spacing: 2) {
                    Text(tool.name)
                      .font(.subheadline.weight(.medium).monospaced())
                      .foregroundStyle(palette.text)
                    if !tool.description.isEmpty {
                      Text(tool.description)
                        .font(.caption)
                        .foregroundStyle(palette.textMuted)
                    }
                  }
                  .padding(.vertical, 2)
                }
              }
            }
          }
        }
      }
    }
    .navigationTitle("MCP Servers")
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Button {
          Task {
            await reloadServers()
          }
        } label: {
          if isReloading {
            ProgressView()
              .controlSize(.small)
          } else {
            Label("Reload", systemImage: "arrow.clockwise")
          }
        }
        .disabled(isReloading)
      }
    }
    .refreshable {
      await loadServers()
    }
    .task(id: "\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await loadServers()
    }
  }

  private func statusColor(for server: McpServerStatus, palette: ZhermexPalette) -> Color {
    if !server.enabled { return palette.textMuted }
    return server.connected ? palette.success : palette.error
  }

  private func statusDescription(for server: McpServerStatus) -> String {
    if !server.enabled { return "Disabled" }
    return server.connected ? "Connected" : "Offline"
  }

  private func loadServers() async {
    do {
      let list = try await ZhermexAPIClient.shared.listMcpServers(profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      servers = list
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func reloadServers() async {
    isReloading = true
    flashMessage = nil
    errorMessage = nil
    do {
      let list = try await ZhermexAPIClient.shared.reloadMcpServers(profileSlug: effectiveSlug)
      servers = list
      flashMessage = "Reloaded \(list.count) MCP server(s)."
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isReloading = false
  }
}
