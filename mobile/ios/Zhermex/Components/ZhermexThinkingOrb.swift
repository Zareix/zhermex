import SwiftUI
import ThinkingOrbsKit

struct ZhermexThinkingOrb: View {
  let stateName: String
  var size: CGFloat = 18
  var paused: Bool = false

  var body: some View {
    let orbState: OrbState = {
      if stateName == "thinking" { return .breathing }
      return OrbState(rawValue: stateName) ?? .working
    }()
    let presetSize: OrbSize = size <= 32 ? .px20 : .px64
    ThinkingOrb(
      state: orbState,
      size: presetSize,
      theme: .auto,
      paused: paused,
      displaySize: Double(size)
    )
    .frame(width: size, height: size)
  }
}
