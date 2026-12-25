import SwiftUI
import ZhermexCore

struct SkillsListView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var skills: [SkillInfo] = []
  @State private var isLoading = true
  @State private var hasLoadedOnce = false
  @State private var errorMessage: String?
  @State private var pendingDeleteSkill: SkillInfo?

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

    Group {
      if isLoading && !hasLoadedOnce {
        ProgressView("Loading skills…")
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .background(palette.background)
      } else if skills.isEmpty {
        List {
          Section {
            ProfileTargetBanner(
              profile: targetProfile,
              fallbackSlug: effectiveSlug,
              isActiveProfile: isActiveProfile,
              fileLabel: "skills/"
            )
          }

          if let errorMessage {
            Section {
              Text(errorMessage)
                .font(.caption)
                .foregroundStyle(palette.error)
            }
          }
          Section {
            ContentUnavailableView {
              Label("No Skills", systemImage: "sparkles")
            } description: {
              Text("No skills in this profile yet. Tap + to create one.")
            }
          }
          .listRowBackground(Color.clear)
        }
      } else {
        List {
          Section {
            ProfileTargetBanner(
              profile: targetProfile,
              fallbackSlug: effectiveSlug,
              isActiveProfile: isActiveProfile,
              fileLabel: "skills/"
            )
          }

          if let errorMessage {
            Section {
              Text(errorMessage)
                .font(.caption)
                .foregroundStyle(palette.error)
            }
          }

          Section {
            ForEach(skills) { skill in
              NavigationLink(
                value: SettingsRoute.skillEditor(slug: skill.slug, profileSlug: effectiveSlug)
              ) {
                VStack(alignment: .leading, spacing: 4) {
                  Text(skill.name.isEmpty ? skill.slug : skill.name)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(palette.text)
                    .lineLimit(1)

                  if !skill.description.isEmpty {
                    Text(skill.description)
                      .font(.caption)
                      .foregroundStyle(palette.textMuted)
                      .lineLimit(2)
                  }

                  Text(skill.slug)
                    .font(.caption2.monospaced())
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(1)
                }
                .padding(.vertical, 2)
              }
              .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                Button(role: .destructive) {
                  pendingDeleteSkill = skill
                } label: {
                  Label("Delete", systemImage: "trash")
                }
              }
            }
          } header: {
            Text("agentskills.io · SKILL.md")
          }
        }
      }
    }
    .navigationTitle("Skills")
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        NavigationLink(value: SettingsRoute.skillEditor(slug: nil, profileSlug: effectiveSlug)) {
          Image(systemName: "plus")
        }
        .accessibilityLabel("New Skill")
      }
    }
    .refreshable {
      await loadSkills(showLoader: false)
    }
    .task(id: "\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await loadSkills(showLoader: !hasLoadedOnce)
    }
    .onAppear {
      if hasLoadedOnce {
        Task {
          await loadSkills(showLoader: false)
        }
      }
    }
    .alert(
      "Delete Skill?",
      isPresented: Binding(
        get: { pendingDeleteSkill != nil },
        set: { if !$0 { pendingDeleteSkill = nil } }
      ),
      presenting: pendingDeleteSkill
    ) { skill in
      Button("Cancel", role: .cancel) {}
      Button("Delete", role: .destructive) {
        Task {
          await deleteSkill(skill)
        }
      }
    } message: { skill in
      Text(
        "Delete \"\(skill.name.isEmpty ? skill.slug : skill.name)\" (\(skill.slug))? This removes SKILL.md from this profile."
      )
    }
  }

  private func loadSkills(showLoader: Bool) async {
    if showLoader {
      isLoading = true
    }
    do {
      let fetched = try await ZhermexAPIClient.shared.listSkills(profileSlug: effectiveSlug)
      if Task.isCancelled { return }
      skills = fetched
      errorMessage = nil
      hasLoadedOnce = true
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func deleteSkill(_ skill: SkillInfo) async {
    errorMessage = nil
    do {
      try await ZhermexAPIClient.shared.deleteSkill(slug: skill.slug, profileSlug: effectiveSlug)
      skills.removeAll { $0.slug == skill.slug }
    } catch {
      errorMessage = formatNetworkError(error)
    }
  }
}
