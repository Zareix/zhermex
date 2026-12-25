import SwiftUI
import ZhermexCore

struct MemoryView: View {
  var profileSlug: String?

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var target: MemoryTarget = .memory
  @State private var content: String = ""
  @State private var savedContent: String = ""
  @State private var recommendedChars: Int = 4000
  @State private var loadedTarget: MemoryTarget?
  @State private var isLoading = true
  @State private var isSaving = false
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

  private var hasUnsavedChanges: Bool {
    loadedTarget == target && content != savedContent
  }

  private var overBudget: Bool {
    content.count > recommendedChars
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(spacing: 12) {
      ProfileTargetBanner(
        profile: targetProfile,
        fallbackSlug: effectiveSlug,
        isActiveProfile: isActiveProfile,
        fileLabel: fileName(for: target)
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

      Picker("Memory Target", selection: $target) {
        ForEach(MemoryTarget.allCases) { item in
          Text(fileName(for: item)).tag(item)
        }
      }
      .pickerStyle(.segmented)
      .padding(.horizontal)

      HStack(spacing: 8) {
        Text("\(content.count) / \(recommendedChars) recommended chars")
          .font(.caption.monospacedDigit())
          .foregroundStyle(overBudget ? palette.warning : palette.textMuted)

        if hasUnsavedChanges {
          Text("Unsaved")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.warning)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(palette.warning.opacity(0.14), in: Capsule())
        }

        Spacer()
      }
      .padding(.horizontal)

      if let flashMessage {
        statusBanner(text: flashMessage, color: palette.success)
          .padding(.horizontal)
      }

      if let errorMessage {
        statusBanner(text: errorMessage, color: palette.error)
          .padding(.horizontal)
      }

      if isLoading {
        Spacer()
        ProgressView("Loading \(fileName(for: target))…")
          .tint(palette.textMuted)
        Spacer()
      } else {
        TextEditor(text: $content)
          .font(.system(.callout, design: .monospaced))
          .scrollContentBackground(.hidden)
          .padding(10)
          .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
          .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
              .strokeBorder(palette.border, lineWidth: 1)
          )
          .padding(.horizontal)
          .padding(.bottom, 12)
      }
    }
    .background(palette.background.ignoresSafeArea())
    .navigationTitle("Memory & Soul")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Button {
          Task {
            await save()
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
        .disabled(isLoading || isSaving || loadedTarget != target)
      }
    }
    .task(id: "\(target.rawValue)-\(effectiveSlug ?? "")-\(auth.profileVersion)") {
      await load(target: target)
    }
  }

  private func fileName(for target: MemoryTarget) -> String {
    switch target {
    case .memory: return "MEMORY.md"
    case .user: return "USER.md"
    case .soul: return "SOUL.md"
    }
  }

  @ViewBuilder
  private func statusBanner(text: String, color: Color) -> some View {
    Text(text)
      .font(.caption)
      .foregroundStyle(color)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(color.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
  }

  private func load(target requestedTarget: MemoryTarget) async {
    isLoading = true
    flashMessage = nil
    errorMessage = nil
    do {
      let response = try await ZhermexAPIClient.shared.getMemory(
        target: requestedTarget,
        profileSlug: effectiveSlug
      )
      if Task.isCancelled || requestedTarget != target { return }
      content = response.content
      savedContent = response.content
      recommendedChars = response.recommendedChars
      loadedTarget = requestedTarget
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func save() async {
    isSaving = true
    flashMessage = nil
    errorMessage = nil
    let activeTarget = target
    do {
      let updated = try await ZhermexAPIClient.shared.putMemory(
        target: activeTarget,
        content: content,
        profileSlug: effectiveSlug
      )
      savedContent = content
      recommendedChars = updated.recommendedChars
      flashMessage = "Saved \(fileName(for: activeTarget)) (\(updated.chars) chars)."
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isSaving = false
  }
}
