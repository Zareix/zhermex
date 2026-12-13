import SwiftUI

struct GlassActionButton: View {
  enum Role {
    case normal
    case primary
    case destructive
  }

  let title: String
  var systemImage: String? = nil
  var role: Role = .normal
  var compact: Bool = false
  var isLoading: Bool = false
  var isDisabled: Bool = false
  let action: () -> Void

  var body: some View {
    Button(role: role == .destructive ? .destructive : nil, action: action) {
      HStack(spacing: 6) {
        if isLoading {
          ProgressView()
            .controlSize(.small)
        } else if let systemImage {
          Image(systemName: systemImage)
            .font(compact ? .caption.weight(.semibold) : .subheadline.weight(.semibold))
        }
        Text(title)
          .font(compact ? .footnote.weight(.semibold) : .subheadline.weight(.semibold))
      }
      .padding(.horizontal, compact ? 10 : 14)
      .padding(.vertical, compact ? 6 : 10)
    }
    .modifier(GlassButtonStyleModifier(role: role))
    .disabled(isDisabled || isLoading)
  }
}

private struct GlassButtonStyleModifier: ViewModifier {
  let role: GlassActionButton.Role

  func body(content: Content) -> some View {
    switch role {
    case .primary:
      content.buttonStyle(.glassProminent)
    case .normal, .destructive:
      content.buttonStyle(.glass)
    }
  }
}
