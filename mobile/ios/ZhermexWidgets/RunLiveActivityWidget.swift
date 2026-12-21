import ActivityKit
import SwiftUI
import WidgetKit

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
          Label("Zhermex", systemImage: "brain.head.profile")
            .font(.caption.weight(.semibold))
            .foregroundStyle(.white)
        }
        DynamicIslandExpandedRegion(.trailing) {
          RunTimerView(attributes: context.attributes, state: context.state)
            .font(.caption.monospacedDigit())
            .foregroundStyle(.white)
        }
        DynamicIslandExpandedRegion(.center) {
          Text(context.attributes.sessionTitle)
            .font(.caption2)
            .foregroundStyle(.white.opacity(0.85))
            .lineLimit(1)
        }
        DynamicIslandExpandedRegion(.bottom) {
          HStack(spacing: 6) {
            Image(systemName: phaseIcon(context.state.phase))
            Text(phaseLabel(context.state))
              .lineLimit(1)
            if context.state.stepCount > 0 {
              Text("· \(context.state.stepCount) steps")
                .foregroundStyle(.white.opacity(0.7))
            }
          }
          .font(.caption.weight(.medium))
          .foregroundStyle(.white)
        }
      } compactLeading: {
        Image(systemName: phaseIcon(context.state.phase))
          .foregroundStyle(.white)
      } compactTrailing: {
        RunTimerView(attributes: context.attributes, state: context.state)
          .font(.caption2.monospacedDigit())
          .foregroundStyle(.white)
          .frame(width: 46)
      } minimal: {
        Image(systemName: phaseIcon(context.state.phase))
          .foregroundStyle(.white)
      }
      .widgetURL(deepLinkURL(context.attributes))
    }
  }
}

private struct RunLockScreenView: View {
  let context: ActivityViewContext<RunActivityAttributes>

  var body: some View {
    HStack(alignment: .center, spacing: 12) {
      Image(systemName: phaseIcon(context.state.phase))
        .font(.title3.weight(.semibold))
        .foregroundStyle(.white)
        .frame(width: 32, height: 32)
        .background(.white.opacity(0.15), in: Circle())

      VStack(alignment: .leading, spacing: 3) {
        Text(context.attributes.sessionTitle)
          .font(.headline)
          .foregroundStyle(.white)
          .lineLimit(1)
        HStack(spacing: 6) {
          Text(phaseLabel(context.state))
            .lineLimit(1)
          if context.state.stepCount > 0 {
            Text("· \(context.state.stepCount) steps")
              .foregroundStyle(.white.opacity(0.7))
          }
        }
        .font(.subheadline)
        .foregroundStyle(.white.opacity(0.85))
      }

      Spacer(minLength: 4)

      RunTimerView(attributes: context.attributes, state: context.state)
        .font(.subheadline.monospacedDigit().weight(.semibold))
        .foregroundStyle(.white)
    }
    .padding(.horizontal, 16)
    .padding(.vertical, 12)
  }
}

private struct RunTimerView: View {
  let attributes: RunActivityAttributes
  let state: RunActivityAttributes.ContentState

  var body: some View {
    if state.phase.isTerminal {
      Text(state.finalState ?? phaseLabel(phase: state.phase))
    } else {
      Text(Date(timeIntervalSince1970: attributes.startedAt), style: .timer)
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

private func phaseIcon(_ phase: RunActivityPhase) -> String {
  switch phase {
  case .thinking:
    return "brain.head.profile"
  case .tool:
    return "wrench.and.screwdriver.fill"
  case .streaming:
    return "text.bubble.fill"
  case .completed:
    return "checkmark.circle.fill"
  case .failed:
    return "exclamationmark.triangle.fill"
  case .cancelled:
    return "stop.circle.fill"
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
