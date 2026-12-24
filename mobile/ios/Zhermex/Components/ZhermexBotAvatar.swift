import BotAvatarsKit
import SwiftUI
import ZhermexCore

struct ZhermexBotAvatar: View {
  let profileSlug: String
  let avatar: ProfileAvatar?
  var size: CGFloat = 32
  var state: BotAvatarState = .default
  var paused: Bool = false

  @Environment(\.colorScheme) private var colorScheme

  /// Matches web `ProfileBotAvatar`: no full-turn spin and no spontaneous idle hops.
  private static let calmJump = BotAvatarJumpConfig(spin: 0, every: 0)

  init(
    profile: ProfileRecord?,
    size: CGFloat = 32,
    state: BotAvatarState = .default,
    paused: Bool = false
  ) {
    self.profileSlug = profile?.slug ?? ""
    self.avatar = profile?.avatar
    self.size = size
    self.state = state
    self.paused = paused
  }

  init(
    slug: String,
    avatar: ProfileAvatar? = nil,
    size: CGFloat = 32,
    state: BotAvatarState = .default,
    paused: Bool = false
  ) {
    self.profileSlug = slug
    self.avatar = avatar
    self.size = size
    self.state = state
    self.paused = paused
  }

  var body: some View {
    let resolved = profileAvatarOf(slug: profileSlug, avatar: avatar)
    let botType = BotAvatarType(rawValue: resolved.bot) ?? .clover
    let shading = Self.mappedShading(resolved.shading)
    let face = resolved.face.flatMap(BotAvatarFace.init(rawValue:)) ?? .eyes
    let color = resolved.color.flatMap(BotColor.init(_:))

    BotAvatar(
      type: botType,
      face: face,
      state: state,
      size: Double(size),
      color: color,
      paused: paused,
      shading: shading,
      interactive: false,
      theme: colorScheme,
      whirl: .off,
      jump: Self.calmJump
    )
    .frame(width: size, height: size)
    // BotAvatarsKit attaches `.onTapGesture` unconditionally even when `interactive == false`.
    .allowsHitTesting(false)
  }

  private static func mappedShading(_ raw: String?) -> BotAvatarShading {
    guard let raw else { return .plastic }
    if raw == "fabric" { return .smooth }
    return BotAvatarShading(rawValue: raw) ?? .plastic
  }
}
