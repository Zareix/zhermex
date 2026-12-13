import SwiftUI
import ZhermexCore

struct ProfilesView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var showCreateSheet = false
  @State private var flashMessage: String?
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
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

      Section {
        ForEach(auth.profiles) { profile in
          let isActive = auth.activeProfile?.slug == profile.slug
          Button {
            Task {
              await auth.switchProfile(slug: profile.slug)
            }
          } label: {
            HStack(spacing: 12) {
              ZhermexBotAvatar(profile: profile, size: 36)

              VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                  Text(profile.displayName)
                    .font(.body.weight(isActive ? .semibold : .regular))
                    .foregroundStyle(palette.text)
                  if !profile.enabled {
                    Text("Disabled")
                      .font(.caption2.weight(.semibold))
                      .foregroundStyle(palette.textMuted)
                      .padding(.horizontal, 6)
                      .padding(.vertical, 2)
                      .background(palette.surfaceMuted, in: Capsule())
                  }
                }
                Text(profile.slug)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              }

              Spacer()

              if isActive {
                Image(systemName: "checkmark.circle.fill")
                  .foregroundStyle(palette.success)
              }
            }
            .contentShape(Rectangle())
          }
          .buttonStyle(.plain)
        }
      } header: {
        Text("Workspaces")
      } footer: {
        Text("Each profile keeps its own sessions, memory, skills, MCP servers, and crons.")
      }
    }
    .navigationTitle("Profiles")
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Button {
          showCreateSheet = true
        } label: {
          Image(systemName: "plus")
        }
        .accessibilityLabel("Create Profile")
      }
    }
    .refreshable {
      await refreshProfiles()
    }
    .sheet(isPresented: $showCreateSheet) {
      CreateProfileSheet { created in
        flashMessage = "Created profile \"\(created.displayName)\"."
        errorMessage = nil
      }
    }
  }

  private func refreshProfiles() async {
    do {
      try await auth.refreshProfiles()
      errorMessage = nil
    } catch {
      errorMessage = formatNetworkError(error)
    }
  }
}

private struct CreateProfileSheet: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  let onCreated: (ProfileRecord) -> Void

  @State private var slug: String = ""
  @State private var displayName: String = ""
  @State private var isCreating = false
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Form {
        Section {
          TextField("Slug (e.g. work)", text: $slug)
            .font(.body.monospaced())
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
          TextField("Display name (e.g. Work)", text: $displayName)
        } footer: {
          Text("Slug is used in API headers and profile directories (lowercase letters, digits, hyphens).")
        }

        if let errorMessage {
          Section {
            Text(errorMessage)
              .font(.caption)
              .foregroundStyle(palette.error)
          }
        }
      }
      .navigationTitle("New Profile")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
          .disabled(isCreating)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            Task {
              await create()
            }
          } label: {
            if isCreating {
              ProgressView()
                .controlSize(.small)
            } else {
              Text("Create")
                .fontWeight(.semibold)
            }
          }
          .disabled(isCreating || slug.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
      }
    }
  }

  private func create() async {
    let cleanSlug = slug.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    guard !cleanSlug.isEmpty else {
      errorMessage = "Profile slug is required (e.g. work, personal)."
      return
    }
    let cleanName = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
    let resolvedName = cleanName.isEmpty ? cleanSlug : cleanName

    isCreating = true
    errorMessage = nil
    do {
      let created = try await ZhermexAPIClient.shared.createProfile(
        slug: cleanSlug, displayName: resolvedName)
      try await auth.refreshProfiles()
      onCreated(created)
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isCreating = false
    }
  }
}
