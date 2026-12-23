import ActivityKit
import BotAvatarsKit
import SwiftUI
import WidgetKit
import ZhermexCore

struct RunLiveActivityWidget: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: RunActivityAttributes.self) { context in
      RunLockScreenView(context: context)
        .activityBackgroundTint(Color.black.opacity(0.55))
        .activitySystemActionForegroundColor(.white)
        .widgetURL(deepLinkURL(context.attributes))
    } dynamicIsland: { context in
      DynamicIsland {
        DynamicIslandExpandedRegion(.leading) {
          RunProfileAvatarView(
            slug: context.attributes.profileSlug,
            avatar: context.attributes.avatar,
            size: 26
          )
          .padding(.leading, 6)
        }
        DynamicIslandExpandedRegion(.trailing) {
          RunTimerView(
            attributes: context.attributes,
            state: context.state,
            isStale: context.isStale
          )
          .font(.subheadline.monospacedDigit().weight(.semibold))
          .foregroundStyle(.white)
          .padding(.trailing, 6)
        }
        DynamicIslandExpandedRegion(.bottom) {
          RunDetailsView(state: context.state)
            .padding(.horizontal, 6)
            .padding(.bottom, 4)
        }
      } compactLeading: {
        RunProfileAvatarView(
          slug: context.attributes.profileSlug,
          avatar: context.attributes.avatar,
          size: 22
        )
      } compactTrailing: {
        RunTimerView(
          attributes: context.attributes,
          state: context.state,
          isStale: context.isStale,
          compact: true
        )
        .font(.caption2.monospacedDigit())
        .foregroundStyle(.white)
      } minimal: {
        RunProfileAvatarView(
          slug: context.attributes.profileSlug,
          avatar: context.attributes.avatar,
          size: 24
        )
      }
      .widgetURL(deepLinkURL(context.attributes))
    }
  }
}

private struct RunLockScreenView: View {
  let context: ActivityViewContext<RunActivityAttributes>

  var body: some View {
    HStack(alignment: .center, spacing: 12) {
      RunProfileAvatarView(
        slug: context.attributes.profileSlug,
        avatar: context.attributes.avatar,
        size: 32
      )

      RunDetailsView(state: context.state)

      RunTimerView(
        attributes: context.attributes,
        state: context.state,
        isStale: context.isStale
      )
      .font(.subheadline.monospacedDigit().weight(.semibold))
      .foregroundStyle(.white)
    }
    .padding(.horizontal, 16)
    .padding(.vertical, 12)
  }
}

private struct RunDetailsView: View {
  let state: RunActivityAttributes.ContentState

  var body: some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(state.sessionTitle)
        .font(.headline)
        .foregroundStyle(.white)
        .lineLimit(1)
        .truncationMode(.tail)
      HStack(spacing: 6) {
        Text(phaseLabel(state))
          .lineLimit(1)
          .truncationMode(.tail)
        if state.stepCount > 0 {
          Text("· \(state.stepCount) steps")
            .foregroundStyle(.white.opacity(0.7))
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
        }
      }
      .font(.subheadline)
      .foregroundStyle(.white.opacity(0.85))
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

private struct RunProfileAvatarView: View {
  let slug: String
  let avatar: ProfileAvatar?
  var size: CGFloat = 24

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let resolved = profileAvatarOf(slug: slug, avatar: avatar)
    let botType = BotAvatarType(rawValue: resolved.bot) ?? .clover
    let shading = Self.mappedShading(resolved.shading)
    let face = resolved.face.flatMap(BotAvatarFace.init(rawValue:)) ?? .eyes
    let picked = resolved.color.flatMap(BotColor.init(_:)) ?? botType.preset.color
    let bodyColor = picked.shade(0, 0.25)
    let cfg = Self.drawingConfig(
      botType: botType,
      face: face,
      color: bodyColor,
      shading: shading,
      colorScheme: colorScheme
    )

    let box = Double(size)
    let full = box * BOT_AVATAR_OVERSCAN
    let pose = BotAvatarPose.rest(.default)
    let state = BotAvatarRenderState()

    Color.clear
      .frame(width: size, height: size)
      .overlay {
        Canvas(opaque: false, colorMode: .nonLinear, rendersAsynchronously: false) { ctx, _ in
          drawBotAvatarFrame(&ctx, box: box, pose: pose, cfg: cfg, state: state)
        }
        .frame(width: full, height: full)
        .offset(y: -BOT_AVATAR_RISE * box)
      }
      .accessibilityHidden(true)
  }

  private static func drawingConfig(
    botType: BotAvatarType,
    face: BotAvatarFace,
    color: BotColor,
    shading: BotAvatarShading,
    colorScheme: ColorScheme
  ) -> BotAvatarDrawConfig {
    var cfg = BotAvatarDrawConfig(type: botType, face: face, color: color)
    cfg.shading = shading
    cfg.theme = colorScheme
    cfg.scale = 2
    // Live Activities only render one static snapshot: no animated Canvas.
    cfg.still = true
    return cfg
  }

  private static func mappedShading(_ raw: String?) -> BotAvatarShading {
    guard let raw else { return .plastic }
    if raw == "fabric" { return .smooth }
    return BotAvatarShading(rawValue: raw) ?? .plastic
  }
}

private struct RunTimerView: View {
  let attributes: RunActivityAttributes
  let state: RunActivityAttributes.ContentState
  let isStale: Bool
  var compact: Bool = false

  var body: some View {
    if state.phase.isTerminal {
      Text(state.finalState ?? phaseLabel(phase: state.phase))
        .lineLimit(1)
        .fixedSize(horizontal: true, vertical: false)
    } else if isStale {
      Text("Stale")
        .foregroundStyle(.orange)
        .lineLimit(1)
        .fixedSize(horizontal: true, vertical: false)
    } else {
      // `Text(_, style: .timer)` expands greedily and left-aligns in WidgetKit;
      // overlaying it onto a hidden template keeps it compact and trailing-aligned.
      let elapsed = Date().timeIntervalSince1970 - attributes.startedAt
      let template = (compact && elapsed < 3600) ? "00:00" : "0:00:00"
      Text(template)
        .hidden()
        .overlay(alignment: .trailing) {
          Text(Date(timeIntervalSince1970: attributes.startedAt), style: .timer)
            .multilineTextAlignment(.trailing)
            .lineLimit(1)
            .minimumScaleFactor(0.75)
        }
    }
  }
}

private func phaseLabel(_ state: RunActivityAttributes.ContentState) -> String {
  phaseLabel(phase: state.phase, activeTool: state.activeTool, finalState: state.finalState)
}

private func phaseLabel(
  phase: RunActivityPhase,
  activeTool: String? = nil,
  finalState: String? = nil
) -> String {
  switch phase {
  case .thinking:
    return "Thinking…"
  case .tool:
    if let activeTool, !activeTool.isEmpty {
      return activeTool
    }
    return "Using tools…"
  case .streaming:
    return "Writing response…"
  case .completed:
    return finalState ?? "Completed"
  case .failed:
    return finalState ?? "Failed"
  case .cancelled:
    return finalState ?? "Cancelled"
  }
}

private func deepLinkURL(_ attributes: RunActivityAttributes) -> URL? {
  let encodedSession =
    attributes.sessionId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed)
    ?? attributes.sessionId
  let encodedProfile =
    attributes.profileSlug.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed)
    ?? attributes.profileSlug
  if encodedProfile.isEmpty {
    return URL(string: "zhermex://session/\(encodedSession)")
  }
  return URL(string: "zhermex://session/\(encodedSession)?profile=\(encodedProfile)")
}
