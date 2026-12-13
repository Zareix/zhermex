import SwiftUI
import ZhermexCore

struct ProfileSwitcherSheet: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      List {
        Section {
          ForEach(auth.profiles) { profile in
            let isSelected = auth.activeProfile?.slug == profile.slug
            Button {
              Task {
                if !isSelected {
                  await auth.switchProfile(slug: profile.slug)
                }
                dismiss()
              }
            } label: {
              HStack(spacing: 12) {
                ZhermexBotAvatar(profile: profile, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                  Text(profile.displayName)
                    .font(.body.weight(isSelected ? .semibold : .regular))
                    .foregroundStyle(palette.text)
                  Text(profile.slug)
                    .font(.caption)
                    .foregroundStyle(palette.textMuted)
                }
                Spacer()
                if isSelected {
                  Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(palette.success)
                }
              }
              .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
          }
        } header: {
          Text("Chats, crons and settings follow the active profile.")
            .textCase(nil)
            .font(.footnote)
            .foregroundStyle(palette.textMuted)
        }
      }
      .navigationTitle("Switch Profile")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button("Close") {
            dismiss()
          }
        }
      }
    }
    .presentationDetents([.medium, .large])
  }
}
