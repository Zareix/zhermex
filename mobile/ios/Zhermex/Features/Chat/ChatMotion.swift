import SwiftUI

enum ChatMotion {
  static func transition(reduceMotion: Bool) -> AnyTransition {
    reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.98, anchor: .topLeading))
  }

  static func animation(reduceMotion: Bool, duration: Double = 0.22) -> Animation {
    reduceMotion ? .easeOut(duration: 0.12) : .snappy(duration: duration)
  }
}

private struct ChatEntryAnimationModifier: ViewModifier {
  let isNew: Bool

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var appeared = false

  func body(content: Content) -> some View {
    content
      .opacity(isNew && !appeared ? 0 : 1)
      .offset(y: isNew && !reduceMotion && !appeared ? 8 : 0)
      .scaleEffect(isNew && !reduceMotion && !appeared ? 0.98 : 1, anchor: .bottom)
      .onAppear {
        guard isNew, !appeared else { return }
        withAnimation(ChatMotion.animation(reduceMotion: reduceMotion, duration: 0.24)) {
          appeared = true
        }
      }
  }
}

extension View {
  func chatEntryAnimation(isNew: Bool) -> some View {
    modifier(ChatEntryAnimationModifier(isNew: isNew))
  }
}
