import SwiftUI

enum SendWhileRunningChoice: Sendable {
  case steer
  case queue
}

struct SendChoiceSheet: View {
  let onChoose: (SendWhileRunningChoice) -> Void

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      VStack(alignment: .leading, spacing: 16) {
        VStack(spacing: 10) {
          Button {
            dismiss()
            onChoose(.steer)
          } label: {
            Label("Steer now", systemImage: "arrow.triangle.turn.up.right.diamond.fill")
              .font(.subheadline.weight(.semibold))
              .frame(maxWidth: .infinity)
              .padding(.vertical, 10)
          }
          .buttonStyle(.glassProminent)

          Button {
            dismiss()
            onChoose(.queue)
          } label: {
            Label("Queue after run", systemImage: "text.append")
              .font(.subheadline.weight(.semibold))
              .frame(maxWidth: .infinity)
              .padding(.vertical, 10)
          }
          .buttonStyle(.glass)
        }

        Text(
          "Steering interrupts the current response and continues the same run with your message. Queued messages are sent automatically when the run finishes."
        )
        .font(.footnote)
        .foregroundStyle(palette.textMuted)
        .fixedSize(horizontal: false, vertical: true)

        Spacer(minLength: 0)
      }
      .padding(20)
      .background(palette.background.ignoresSafeArea())
      .navigationTitle("Send while running")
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
