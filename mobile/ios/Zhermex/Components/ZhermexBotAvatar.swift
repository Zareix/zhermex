import BotAvatarsKit
import SwiftUI
import UIKit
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
  private static var snapshotCache: [String: UIImage] = [:]

  /// Renders a static full-color UIImage for SwiftUI `Menu` items (which only display `Image`).
  static func snapshotImage(
    profile: ProfileRecord,
    size: CGFloat = 24,
    colorScheme: ColorScheme,
    displayScale: CGFloat
  ) -> UIImage? {
    let resolved = profileAvatarOf(slug: profile.slug, avatar: profile.avatar)
    let cacheKey = [
      profile.slug,
      resolved.bot,
      resolved.color ?? "",
      resolved.face ?? "",
      resolved.shading ?? "",
      String(describing: size),
      String(describing: colorScheme),
      String(describing: displayScale)
    ].joined(separator: "|")
    if let cached = snapshotCache[cacheKey] {
      return cached
    }

    let botType = BotAvatarType(rawValue: resolved.bot) ?? .clover
    let shading = Self.mappedShading(resolved.shading)
    let face = resolved.face.flatMap(BotAvatarFace.init(rawValue:)) ?? .eyes
    let picked = resolved.color.flatMap(BotColor.init(_:)) ?? botType.preset.color
    let bodyColor = picked.shade(0, 0.25)

    var cfg = BotAvatarDrawConfig(type: botType, face: face, color: bodyColor)
    cfg.shading = shading
    cfg.theme = colorScheme
    cfg.scale = min(2, Double(displayScale))
    cfg.still = true

    let box = Double(size)
    let full = box * BOT_AVATAR_OVERSCAN
    let pose = BotAvatarPose.rest(.default)
    let state = BotAvatarRenderState()

    let canvas = Color.clear
      .frame(width: size, height: size)
      .overlay {
        Canvas(opaque: false, colorMode: .nonLinear, rendersAsynchronously: false) { ctx, _ in
          drawBotAvatarFrame(&ctx, box: box, pose: pose, cfg: cfg, state: state)
        }
        .frame(width: full, height: full)
        .offset(y: -BOT_AVATAR_RISE * box)
      }

    let renderer = ImageRenderer(content: canvas)
    renderer.scale = displayScale
    guard let image = renderer.uiImage?.withRenderingMode(.alwaysOriginal) else { return nil }
    snapshotCache[cacheKey] = image
    return image
  }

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
