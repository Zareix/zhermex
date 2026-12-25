import SwiftUI
import ZhermexCore

func resolvedSettingsProfile(for slug: String?, auth: AuthStore) -> ProfileRecord? {
  resolveSettingsTargetProfile(
    selectedSlug: slug,
    activeProfile: auth.activeProfile,
    profiles: auth.profiles
  )
}

/// Compact context row shown at the top of profile-scoped settings screens so the target profile
/// is always unmistakable, especially when editing a profile other than the active chat profile.
struct ProfileTargetBanner: View {
  let profile: ProfileRecord?
  let fallbackSlug: String?
  let isActiveProfile: Bool
  let fileLabel: String

  @Environment(\.colorScheme) private var colorScheme

  private var displayName: String {
    if let profile, !profile.displayName.isEmpty {
      return profile.displayName
    }
    if let fallbackSlug, !fallbackSlug.isEmpty {
      return fallbackSlug
    }
    return "Profile"
  }

  private var resolvedSlug: String? {
    if let slug = profile?.slug, !slug.isEmpty {
      return slug
    }
    if let fallbackSlug, !fallbackSlug.isEmpty {
      return fallbackSlug
    }
    return nil
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    HStack(spacing: 10) {
      ZhermexBotAvatar(profile: profile, size: 28, paused: true)

      VStack(alignment: .leading, spacing: 1) {
        Text(displayName)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
          .lineLimit(1)

        Text(resolvedSlug.map { "\($0) · \(fileLabel)" } ?? fileLabel)
          .font(.caption2.monospaced())
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Spacer(minLength: 6)

      Text(isActiveProfile ? "Active" : "Other profile")
        .font(.caption2.weight(.semibold))
        .foregroundStyle(isActiveProfile ? palette.textMuted : palette.warning)
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(
          isActiveProfile ? palette.surfaceMuted : palette.warning.opacity(0.14),
          in: Capsule()
        )
    }
  }
}

/// Compact context header shown at the top of global-scoped settings screens (`config.yaml`).
struct GlobalScopeBanner: View {
  let fileLabel: String

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    HStack(spacing: 10) {
      Image(systemName: "globe")
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(palette.text)
        .frame(width: 28, height: 28)
        .background(palette.surfaceMuted, in: Circle())

      VStack(alignment: .leading, spacing: 1) {
        Text("Global · All profiles")
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
          .lineLimit(1)

        Text(fileLabel)
          .font(.caption2.monospaced())
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Spacer(minLength: 6)
    }
  }
}
