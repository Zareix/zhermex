import SwiftUI
import ZhermexCore

struct ProfilesView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var editorTarget: ProfileEditorTarget?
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
          HStack(spacing: 12) {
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

                Spacer(minLength: 8)

                if isActive {
                  Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(palette.success)
                }
              }
              .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Button {
              editorTarget = .edit(profile)
            } label: {
              Image(systemName: "pencil")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(palette.textMuted)
                .frame(width: 30, height: 30)
                .background(palette.surfaceMuted, in: Circle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Edit \(profile.displayName)")
          }
          .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button {
              editorTarget = .edit(profile)
            } label: {
              Label("Edit", systemImage: "pencil")
            }
            .tint(.blue)
          }
          .contextMenu {
            if !isActive {
              Button {
                Task {
                  await auth.switchProfile(slug: profile.slug)
                }
              } label: {
                Label("Switch to Profile", systemImage: "checkmark.circle")
              }
            }
            Button {
              editorTarget = .edit(profile)
            } label: {
              Label("Edit Profile", systemImage: "pencil")
            }
          }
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
          editorTarget = .create
        } label: {
          Image(systemName: "plus")
        }
        .accessibilityLabel("Create Profile")
      }
    }
    .refreshable {
      await refreshProfiles()
    }
    .sheet(item: $editorTarget) { target in
      ProfileEditorSheet(target: target) { saved, wasCreate in
        flashMessage =
          wasCreate
          ? "Created profile \"\(saved.displayName)\"."
          : "Updated profile \"\(saved.displayName)\"."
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

// MARK: - Create / Edit Sheet

private enum ProfileEditorTarget: Identifiable {
  case create
  case edit(ProfileRecord)

  var id: String {
    switch self {
    case .create: return "create"
    case .edit(let profile): return "edit-\(profile.id)"
    }
  }
}

private struct ProfileEditorSheet: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  let target: ProfileEditorTarget
  let onSaved: (ProfileRecord, Bool) -> Void

  @State private var slug: String
  @State private var displayName: String
  @State private var avatar: ProfileAvatar?
  @State private var avatarTouched = false
  @State private var isSaving = false
  @State private var errorMessage: String?

  private static let shadings = ["fabric", "plastic", "crisp", "smooth", "flat"]
  private static let hats = ["none", "beret", "beanie", "party", "crown"]
  private static let glassesOptions = ["none", "round", "square", "shades"]

  private var isEdit: Bool {
    if case .edit = target { return true }
    return false
  }

  private var editingProfile: ProfileRecord? {
    if case .edit(let profile) = target { return profile }
    return nil
  }

  private var effectiveSlug: String {
    let clean = slug.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    return clean.isEmpty ? "profile" : clean
  }

  private var activeAvatar: ProfileAvatar {
    avatar
      ?? ProfileAvatar(
        bot: defaultProfileAvatar(effectiveSlug).bot,
        shading: "fabric",
        face: "eyes"
      )
  }

  private var canSave: Bool {
    guard !isSaving else { return false }
    if isEdit {
      return !displayName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    return !slug.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  init(target: ProfileEditorTarget, onSaved: @escaping (ProfileRecord, Bool) -> Void) {
    self.target = target
    self.onSaved = onSaved
    switch target {
    case .create:
      _slug = State(initialValue: "")
      _displayName = State(initialValue: "")
      _avatar = State(initialValue: nil)
    case .edit(let profile):
      _slug = State(initialValue: profile.slug)
      _displayName = State(initialValue: profile.displayName)
      _avatar = State(initialValue: profile.avatar)
    }
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let resolvedAvatar = profileAvatarOf(slug: effectiveSlug, avatar: avatar)

    NavigationStack {
      Form {
        Section {
          if isEdit {
            LabeledContent("Slug") {
              Text(slug)
                .font(.body.monospaced())
                .foregroundStyle(palette.textMuted)
            }
          } else {
            TextField("Slug (e.g. work)", text: $slug)
              .font(.body.monospaced())
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()
          }
          TextField("Display name (e.g. Work)", text: $displayName)
        } footer: {
          Text(
            isEdit
              ? "Slug is immutable: sessions, memory, and skills are tied to it."
              : "Slug is used in API headers and profile directories (lowercase letters, digits, hyphens, underscores)."
          )
        }

        Section {
          VStack(spacing: 14) {
            ZhermexBotAvatar(
              slug: effectiveSlug,
              avatar: resolvedAvatar,
              size: 68,
              paused: false
            )
            .frame(maxWidth: .infinity)
            .padding(.top, 4)

            LazyVGrid(
              columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 6),
              spacing: 8
            ) {
              ForEach(botAvatarTypes, id: \.self) { botType in
                let selected = resolvedAvatar.bot == botType
                Button {
                  patchAvatar(bot: botType)
                } label: {
                  ZhermexBotAvatar(
                    slug: effectiveSlug,
                    avatar: ProfileAvatar(bot: botType),
                    size: 32,
                    paused: true
                  )
                  .frame(maxWidth: .infinity)
                  .padding(.vertical, 6)
                  .background(
                    selected ? palette.accent.opacity(0.14) : palette.surfaceMuted.opacity(0.55),
                    in: RoundedRectangle(cornerRadius: 10, style: .continuous)
                  )
                  .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                      .strokeBorder(selected ? palette.accent : .clear, lineWidth: 1.5)
                  )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(botType)
                .accessibilityAddTraits(selected ? .isSelected : [])
              }
            }
          }
          .padding(.vertical, 4)

          HStack {
            ColorPicker(
              "Color",
              selection: colorBinding(for: resolvedAvatar),
              supportsOpacity: false
            )
            if avatar?.color != nil {
              Button("Auto") {
                patchAvatar(clearColor: true)
              }
              .font(.caption.weight(.medium))
              .buttonStyle(.bordered)
              .controlSize(.mini)
            }
          }

          VStack(alignment: .leading, spacing: 8) {
            Text("Shading")
              .font(.subheadline)
              .foregroundStyle(palette.text)
            ScrollView(.horizontal, showsIndicators: false) {
              HStack(spacing: 6) {
                ForEach(Self.shadings, id: \.self) { shading in
                  let active = (resolvedAvatar.shading ?? "fabric") == shading
                  Button {
                    patchAvatar(shading: shading)
                  } label: {
                    Text(shading.capitalized)
                      .font(.caption.weight(active ? .semibold : .regular))
                      .foregroundStyle(active ? palette.accentText : palette.text)
                      .padding(.horizontal, 10)
                      .padding(.vertical, 6)
                      .background(
                        active ? palette.accent : palette.surfaceMuted,
                        in: Capsule()
                      )
                  }
                  .buttonStyle(.plain)
                }
              }
            }
          }
          .padding(.vertical, 2)

          Picker(
            "Face",
            selection: Binding(
              get: { resolvedAvatar.face == "mouth" ? "mouth" : "eyes" },
              set: { patchAvatar(face: $0) }
            )
          ) {
            Text("Eyes").tag("eyes")
            Text("Mouth").tag("mouth")
          }
          .pickerStyle(.segmented)

          Picker(
            "Hat",
            selection: Binding(
              get: { resolvedAvatar.hat ?? "none" },
              set: { patchAvatar(hat: $0) }
            )
          ) {
            ForEach(Self.hats, id: \.self) { hat in
              Text(hat.capitalized).tag(hat)
            }
          }

          Picker(
            "Glasses",
            selection: Binding(
              get: { resolvedAvatar.glasses ?? "none" },
              set: { patchAvatar(glasses: $0) }
            )
          ) {
            ForEach(Self.glassesOptions, id: \.self) { item in
              Text(item.capitalized).tag(item)
            }
          }

          Toggle(
            "Headphones",
            isOn: Binding(
              get: { resolvedAvatar.headphones == true },
              set: { patchAvatar(headphones: $0 ? true : false) }
            )
          )

          Toggle(
            "Bow tie",
            isOn: Binding(
              get: { resolvedAvatar.bowTie == true },
              set: { patchAvatar(bowTie: $0 ? true : false) }
            )
          )
        } header: {
          HStack {
            Text("Avatar")
            Spacer()
            if avatar != nil {
              Button("Reset to Auto") {
                avatar = nil
                avatarTouched = true
              }
              .font(.caption)
              .textCase(nil)
            }
          }
        } footer: {
          Text("Custom accessories sync with the webapp.")
        }

        if let errorMessage {
          Section {
            Text(errorMessage)
              .font(.caption)
              .foregroundStyle(palette.error)
          }
        }
      }
      .navigationTitle(isEdit ? "Edit Profile" : "New Profile")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
          .disabled(isSaving)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            Task {
              await save()
            }
          } label: {
            if isSaving {
              ProgressView()
                .controlSize(.small)
            } else {
              Text(isEdit ? "Save" : "Create")
                .fontWeight(.semibold)
            }
          }
          .disabled(!canSave)
        }
      }
    }
  }

  private func colorBinding(for resolved: ProfileAvatar) -> Binding<Color> {
    let fallbackHex = resolved.color ?? botAvatarColors[resolved.bot] ?? "#41C4FF"
    return Binding(
      get: { Color(cssHex: fallbackHex) ?? .accentColor },
      set: { next in
        if let hex = next.cssHexString() {
          patchAvatar(color: hex)
        }
      }
    )
  }

  private func patchAvatar(
    bot: String? = nil,
    color: String? = nil,
    clearColor: Bool = false,
    shading: String? = nil,
    hat: String? = nil,
    glasses: String? = nil,
    headphones: Bool? = nil,
    bowTie: Bool? = nil,
    face: String? = nil
  ) {
    let base = activeAvatar
    let nextColor: String? = clearColor ? nil : (color ?? base.color)
    let nextHeadphones: Bool? =
      if let headphones {
        headphones ? true : nil
      } else {
        base.headphones
      }
    let nextBowTie: Bool? =
      if let bowTie {
        bowTie ? true : nil
      } else {
        base.bowTie
      }
    avatar = ProfileAvatar(
      bot: bot ?? base.bot,
      color: nextColor,
      shading: shading ?? base.shading,
      hat: hat ?? base.hat,
      glasses: glasses ?? base.glasses,
      headphones: nextHeadphones,
      bowTie: nextBowTie,
      face: face ?? base.face
    )
    avatarTouched = true
  }

  private func save() async {
    isSaving = true
    errorMessage = nil
    do {
      if let existing = editingProfile {
        let cleanName = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanName.isEmpty else {
          errorMessage = "Display name is required."
          isSaving = false
          return
        }
        let avatarPatch: ProfileAvatarUpdate =
          if !avatarTouched {
            .unchanged
          } else if let avatar {
            .set(avatar)
          } else {
            .resetToAuto
          }
        let updated = try await ZhermexAPIClient.shared.updateProfile(
          slug: existing.slug,
          displayName: cleanName,
          avatar: avatarPatch
        )
        try await auth.refreshProfiles()
        onSaved(updated, false)
        dismiss()
      } else {
        let cleanSlug = slug.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !cleanSlug.isEmpty else {
          errorMessage = "Profile slug is required (e.g. work, personal)."
          isSaving = false
          return
        }
        let cleanName = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedName = cleanName.isEmpty ? cleanSlug : cleanName
        let created = try await ZhermexAPIClient.shared.createProfile(
          slug: cleanSlug,
          displayName: resolvedName,
          avatar: avatar
        )
        try await auth.refreshProfiles()
        await auth.switchProfile(slug: created.slug)
        onSaved(created, true)
        dismiss()
      }
    } catch {
      errorMessage = formatNetworkError(error)
      isSaving = false
    }
  }
}
