import SwiftUI
import ZhermexCore

private let defaultSkillTemplate = """
  ---
  name: my-skill
  description: Describe when the agent should use this skill.
  ---

  # Instructions

  Add clear step-by-step instructions here.
  """

struct SkillEditorView: View {
  let slug: String?
  let profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  @State private var draftSlug: String
  @State private var skillName: String = ""
  @State private var content: String
  @State private var files: [String] = []
  @State private var isLoaded: Bool
  @State private var isLoading: Bool
  @State private var isSaving = false
  @State private var showDeleteConfirm = false
  @State private var flashMessage: String?
  @State private var errorMessage: String?

  private var isNew: Bool { slug == nil }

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

  init(slug: String?, profileSlug: String? = nil) {
    self.slug = slug
    self.profileSlug = profileSlug
    _draftSlug = State(initialValue: slug ?? "")
    _content = State(initialValue: slug == nil ? defaultSkillTemplate : "")
    _isLoaded = State(initialValue: slug == nil)
    _isLoading = State(initialValue: slug != nil)
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(spacing: 12) {
      ProfileTargetBanner(
        profile: targetProfile,
        fallbackSlug: effectiveSlug,
        isActiveProfile: isActiveProfile,
        fileLabel: "SKILL.md"
      )
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(palette.surface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 12, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
      .padding(.horizontal)
      .padding(.top, 8)

      if isNew {
        VStack(alignment: .leading, spacing: 6) {
          Text("SKILL SLUG")
            .font(.caption.weight(.semibold))
            .foregroundStyle(palette.textMuted)
          TextField("daily-summary", text: $draftSlug)
            .font(.body.monospaced())
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(palette.surface, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
              RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.border, lineWidth: 1)
            )
        }
        .padding(.horizontal)
      }

      if !files.isEmpty {
        ScrollView(.horizontal, showsIndicators: false) {
          HStack(spacing: 6) {
            Text("Files:")
              .font(.caption.weight(.medium))
              .foregroundStyle(palette.textMuted)
            ForEach(files, id: \.self) { file in
              Text(file)
                .font(.caption.monospaced())
                .foregroundStyle(palette.text)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(palette.surfaceMuted, in: Capsule())
            }
          }
          .padding(.horizontal)
        }
        .padding(.top, isNew ? 0 : 8)
      }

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
        ProgressView("Loading SKILL.md…")
          .tint(palette.textMuted)
        Spacer()
      } else {
        TextEditor(text: $content)
          .font(.system(.callout, design: .monospaced))
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .scrollContentBackground(.hidden)
          .padding(10)
          .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
          .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
              .strokeBorder(palette.border, lineWidth: 1)
          )
          .padding(.horizontal)
      }

      HStack(spacing: 10) {
        GlassActionButton(
          title: isSaving ? "Saving…" : "Save SKILL.md",
          systemImage: "square.and.arrow.down",
          role: .primary,
          isLoading: isSaving,
          isDisabled: !isLoaded || isLoading || isSaving
        ) {
          Task {
            await saveSkill()
          }
        }
        .frame(maxWidth: .infinity)

        if !isNew {
          GlassActionButton(
            title: "Delete",
            systemImage: "trash",
            role: .destructive,
            isDisabled: isSaving
          ) {
            showDeleteConfirm = true
          }
        }
      }
      .padding(.horizontal)
      .padding(.bottom, 12)
    }
    .background(palette.background.ignoresSafeArea())
    .navigationTitle(resolvedTitle)
    .navigationBarTitleDisplayMode(.inline)
    .task(id: "\(slug ?? "")-\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      if let slug {
        await loadSkill(slug: slug)
      }
    }
    .alert("Delete Skill?", isPresented: $showDeleteConfirm) {
      Button("Cancel", role: .cancel) {}
      Button("Delete", role: .destructive) {
        Task {
          await deleteSkill()
        }
      }
    } message: {
      Text("Delete skill \"\(slug ?? "")\"? This cannot be undone.")
    }
  }

  private var resolvedTitle: String {
    if isNew { return "New Skill" }
    if !skillName.isEmpty { return skillName }
    return slug ?? "Skill"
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

  private func loadSkill(slug: String) async {
    isLoading = true
    errorMessage = nil
    do {
      let detail = try await ZhermexAPIClient.shared.getSkill(slug: slug, profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      skillName = detail.name
      content = detail.content
      files = detail.files
      isLoaded = true
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func saveSkill() async {
    let targetSlug = (slug ?? draftSlug).trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    guard !targetSlug.isEmpty else {
      errorMessage = "Skill slug is required (e.g. daily-summary)."
      return
    }
    isSaving = true
    flashMessage = nil
    errorMessage = nil
    do {
      let updated = try await ZhermexAPIClient.shared.putSkill(
        slug: targetSlug,
        content: content,
        profileSlug: effectiveSlug
      )
      skillName = updated.name
      files = updated.files
      flashMessage = "Saved skill \"\(updated.slug)\"."
      if isNew {
        dismiss()
      }
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isSaving = false
  }

  private func deleteSkill() async {
    guard let slug else { return }
    isSaving = true
    errorMessage = nil
    do {
      try await ZhermexAPIClient.shared.deleteSkill(slug: slug, profileSlug: effectiveSlug)
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isSaving = false
    }
  }
}
