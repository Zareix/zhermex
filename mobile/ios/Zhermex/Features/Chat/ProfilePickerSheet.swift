import SwiftUI
import ZhermexCore

struct ProfilePickerSheet: View {
  let profiles: [ProfileRecord]
  let activeSlug: String?
  let onSelect: (ProfileRecord) -> Void

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      ScrollView {
        VStack(spacing: 10) {
          ForEach(profiles) { profile in
            let isActive = profile.slug == activeSlug
            Button {
              dismiss()
              onSelect(profile)
            } label: {
              HStack(spacing: 12) {
                ZhermexBotAvatar(profile: profile, size: 30)
                Text(profile.displayName)
                  .font(.body.weight(isActive ? .semibold : .regular))
                  .foregroundStyle(palette.text)
                  .lineLimit(1)
                Spacer(minLength: 8)
                if isActive {
                  Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(palette.success)
                }
              }
              .frame(maxWidth: .infinity, alignment: .leading)
              .padding(.horizontal, 14)
              .padding(.vertical, 10)
              .contentShape(Rectangle())
            }
            .buttonStyle(.glass)
            .accessibilityLabel(
              isActive ? "\(profile.displayName), current profile" : profile.displayName
            )
          }
        }
        .padding(20)
      }
      .background(palette.background.ignoresSafeArea())
      .navigationTitle("New Chat")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
        }
      }
    }
    .presentationDetents([.medium])
  }
}
