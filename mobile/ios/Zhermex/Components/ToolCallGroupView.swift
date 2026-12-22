import SwiftUI
import ZhermexCore

/// Renders a sequence of tool calls (and optional intermediate thinking steps).
/// Single tool calls render flat without an outer wrapper; 2+ tool calls fold
/// into a collapsed-by-default group card with an indented vertical tree rail.
struct ToolCallGroupView: View {
  let steps: [ToolGroupStep]
  let toolResults: [String: ToolResultEntry]
  let streamStore: SessionStreamStore

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var isExpanded = false
  @State private var mountChildren = false

  private struct ResolvedStepTool {
    let id: String
    let name: String
    let arguments: JSONValue
    let status: ToolCallStatus
    let output: String
    let isLive: Bool
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let resolvedTools = extractResolvedTools()

    if resolvedTools.count <= 1 {
      VStack(alignment: .leading, spacing: 8) {
        ForEach(steps) { step in
          singleStepView(step, palette: palette)
        }
      }
    } else {
      groupedCard(resolvedTools: resolvedTools, palette: palette)
    }
  }

  // MARK: - Single Tool Rendering

  @ViewBuilder
  private func singleStepView(_ step: ToolGroupStep, palette: ZhermexPalette) -> some View {
    switch step {
    case .thinking(_, let thought):
      LocalCollapsibleBlock(
        title: "Thought",
        subtitle: "\(thought.count) chars"
      ) {
        Image(systemName: "brain")
          .font(.caption.weight(.medium))
          .foregroundStyle(palette.textMuted)
      } content: {
        Text(thought)
          .font(.footnote)
          .foregroundStyle(palette.textMuted)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }

    case .toolCall(let id, let name, let arguments, let live):
      let resolved = resolveTool(id: id, name: name, arguments: arguments, live: live)
      SingleToolCallRow(
        callId: resolved.id,
        name: resolved.name,
        arguments: resolved.arguments,
        status: resolved.status,
        output: resolved.output,
        isLive: resolved.isLive,
        streamStore: streamStore
      )
    }
  }

  // MARK: - Grouped Chain-of-Thought Rendering

  @ViewBuilder
  private func groupedCard(resolvedTools: [ResolvedStepTool], palette: ZhermexPalette) -> some View {
    let runningTools = resolvedTools.filter { $0.status == .running || $0.status == .pending }
    let errorCount = resolvedTools.filter { $0.status == .error }.count
    let completedCount = resolvedTools.count - runningTools.count
    let isRunning = !runningTools.isEmpty
    let activeTool = runningTools.last(where: { $0.status == .running }) ?? runningTools.last

    let summaryTitle: String =
      if isRunning {
        if runningTools.count == 1, let activeTool {
          summarizeToolCall(name: activeTool.name, arguments: activeTool.arguments)
        } else {
          "Running \(runningTools.count) tools"
        }
      } else {
        summarizeToolGroupNames(resolvedTools.map(\.name))
      }

    let trailingBadge: String? =
      if isRunning {
        "\(completedCount)/\(resolvedTools.count)"
      } else if errorCount > 0 {
        "\(errorCount) failed"
      } else {
        nil
      }

    VStack(alignment: .leading, spacing: 0) {
      Button {
        toggleExpanded()
      } label: {
        HStack(spacing: 9) {
          ZStack {
            if isRunning, let activeTool {
              ZhermexThinkingOrb(stateName: orbStateForTool(activeTool.name), size: 16)
                .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
            } else if errorCount > 0 {
              Image(systemName: "exclamationmark.circle")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(palette.error)
                .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
            } else {
              Image(systemName: "checkmark.circle")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(palette.success)
                .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
            }
          }
          .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: isRunning)

          Text(summaryTitle)
            .font(.footnote.weight(.medium))
            .foregroundStyle(errorCount > 0 && !isRunning ? palette.error : palette.text)
            .lineLimit(1)

          Spacer(minLength: 6)

          if let trailingBadge {
            Text(trailingBadge)
              .font(.caption2.monospacedDigit().weight(.medium))
              .foregroundStyle(errorCount > 0 && !isRunning ? palette.error : palette.textMuted)
          }

          Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.textMuted)
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 10)
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain)
      .background(palette.toolSurface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 16, style: .continuous)
          .strokeBorder(
            errorCount > 0 && !isRunning ? palette.error.opacity(0.45) : palette.border, lineWidth: 1)
      )

      CollapsibleLayout(progress: isExpanded ? 1 : 0) {
        if mountChildren {
          HStack(alignment: .top, spacing: 10) {
            Capsule()
              .fill(palette.border)
              .frame(width: 1.5)
              .padding(.leading, 18)
              .padding(.vertical, 4)

            VStack(alignment: .leading, spacing: 6) {
              ForEach(steps) { step in
                switch step {
                case .thinking(_, let thought):
                  GroupedThoughtChildRow(text: thought)
                case .toolCall(let id, let name, let arguments, let live):
                  let resolved = resolveTool(id: id, name: name, arguments: arguments, live: live)
                  GroupedToolChildRow(
                    callId: resolved.id,
                    name: resolved.name,
                    arguments: resolved.arguments,
                    status: resolved.status,
                    output: resolved.output,
                    isLive: resolved.isLive,
                    streamStore: streamStore
                  )
                }
              }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
          }
          .padding(.top, 8)
        }
      }
      .opacity(isExpanded ? 1 : 0)
      .clipped()
      .allowsHitTesting(isExpanded)
      .accessibilityHidden(!isExpanded)
    }
  }

  private func toggleExpanded() {
    if reduceMotion {
      isExpanded.toggle()
      mountChildren = isExpanded
      return
    }
    if isExpanded {
      withAnimation(.snappy(duration: 0.22)) {
        isExpanded = false
      } completion: {
        if !isExpanded {
          mountChildren = false
        }
      }
    } else {
      mountChildren = true
      withAnimation(.snappy(duration: 0.22)) {
        isExpanded = true
      }
    }
  }

  // MARK: - Resolution

  private func extractResolvedTools() -> [ResolvedStepTool] {
    steps.compactMap { step in
      guard case .toolCall(let id, let name, let arguments, let live) = step else { return nil }
      return resolveTool(id: id, name: name, arguments: arguments, live: live)
    }
  }

  private func resolveTool(
    id: String,
    name: String,
    arguments: JSONValue,
    live: LiveToolCall?
  ) -> ResolvedStepTool {
    if let result = toolResults[id] {
      return ResolvedStepTool(
        id: id,
        name: name,
        arguments: arguments,
        status: result.isError ? .error : .done,
        output: result.content,
        isLive: false
      )
    }
    if let liveCall = live ?? streamStore.tool(for: id) {
      return ResolvedStepTool(
        id: id,
        name: name,
        arguments: arguments,
        status: liveCall.status,
        output: liveCall.output,
        isLive: true
      )
    }
    return ResolvedStepTool(
      id: id,
      name: name,
      arguments: arguments,
      status: .pending,
      output: "",
      isLive: true
    )
  }
}

// MARK: - Child Rows

private struct SingleToolCallRow: View {
  let callId: String
  let name: String
  let arguments: JSONValue
  let status: ToolCallStatus
  let output: String
  let isLive: Bool
  let streamStore: SessionStreamStore

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var localExpanded = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let statusColor: Color =
      switch status {
      case .error: palette.error
      case .done: palette.success
      case .running, .pending: palette.warning
      }
    let expandedBinding = Binding(
      get: { isLive ? streamStore.isToolExpanded(callId) : localExpanded },
      set: { next in
        if isLive {
          streamStore.setToolExpanded(callId, expanded: next)
        } else {
          localExpanded = next
        }
      }
    )

    CollapsibleBlock(
      title: summarizeToolCall(name: name, arguments: arguments),
      subtitle: status.rawValue,
      statusColor: statusColor,
      isExpanded: expandedBinding
    ) {
      ZStack {
        if status == .running {
          ZhermexThinkingOrb(stateName: orbStateForTool(name), size: 16)
            .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
        } else {
          ToolIconView(
            toolName: name,
            color: status == .error ? palette.error : palette.textMuted
          )
          .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
        }
      }
      .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: status == .running)
    } content: {
      ScrollView(.horizontal, showsIndicators: true) {
        Text(formatToolBody(arguments: arguments, output: output))
          .font(.caption.monospaced())
          .foregroundStyle(palette.text)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
    }
  }
}

private struct GroupedToolChildRow: View {
  let callId: String
  let name: String
  let arguments: JSONValue
  let status: ToolCallStatus
  let output: String
  let isLive: Bool
  let streamStore: SessionStreamStore

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var localExpanded = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let parts = toolDisplayParts(name: name, arguments: arguments)
    let isExpanded = isLive ? streamStore.isToolExpanded(callId) : localExpanded
    let iconColor: Color =
      switch status {
      case .error: palette.error
      case .done: palette.success
      case .running, .pending: palette.warning
      }

    VStack(alignment: .leading, spacing: 0) {
      Button {
        withAnimation(.snappy(duration: 0.2)) {
          if isLive {
            streamStore.setToolExpanded(callId, expanded: !isExpanded)
          } else {
            localExpanded.toggle()
          }
        }
      } label: {
        HStack(spacing: 8) {
          ZStack {
            if status == .running {
              ZhermexThinkingOrb(stateName: orbStateForTool(name), size: 15)
                .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
            } else {
              ToolIconView(toolName: name, size: 13, color: iconColor)
                .transition(ChatMotion.iconTransition(reduceMotion: reduceMotion))
            }
          }
          .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: status == .running)

          HStack(spacing: 6) {
            Text(parts.action)
              .font(.footnote.weight(.semibold))
              .foregroundStyle(status == .error ? palette.error : palette.text)
              .lineLimit(1)
              .layoutPriority(1)

            if let detail = parts.detail, !detail.isEmpty {
              Text(detail)
                .font(.footnote)
                .foregroundStyle(palette.textMuted)
                .lineLimit(1)
                .truncationMode(.tail)
            }
          }

          Spacer(minLength: 4)

          Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.textMuted)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain)

      if isExpanded {
        Divider()
          .overlay(palette.border)
        ScrollView(.horizontal, showsIndicators: true) {
          Text(formatToolBody(arguments: arguments, output: output))
            .font(.caption.monospaced())
            .foregroundStyle(palette.text)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
      }
    }
    .background(palette.toolSurface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 12, style: .continuous)
        .strokeBorder(status == .error ? palette.error.opacity(0.45) : palette.border, lineWidth: 1)
    )
  }
}

private struct GroupedThoughtChildRow: View {
  let text: String

  @Environment(\.colorScheme) private var colorScheme
  @State private var expanded = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(alignment: .leading, spacing: 0) {
      Button {
        withAnimation(.snappy(duration: 0.2)) {
          expanded.toggle()
        }
      } label: {
        HStack(spacing: 8) {
          Image(systemName: "brain")
            .font(.caption.weight(.medium))
            .foregroundStyle(palette.textMuted)
            .frame(width: 17, height: 17)

          Text("Thought")
            .font(.footnote.weight(.medium))
            .foregroundStyle(palette.textMuted)

          Text("\(text.count) chars")
            .font(.caption2)
            .foregroundStyle(palette.textMuted.opacity(0.8))

          Spacer(minLength: 4)

          Image(systemName: expanded ? "chevron.up" : "chevron.down")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.textMuted)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain)

      if expanded {
        Divider()
          .overlay(palette.border)
        Text(text)
          .font(.footnote)
          .foregroundStyle(palette.textMuted)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.horizontal, 12)
          .padding(.vertical, 9)
      }
    }
    .background(palette.toolSurface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 12, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
  }
}

/// Animates height between 0 and the child's natural height while keeping the
/// child top-pinned so clipping never overflows above or below during collapse.
private struct CollapsibleLayout: Layout, Animatable {
  var progress: CGFloat

  var animatableData: CGFloat {
    get { progress }
    set { progress = newValue }
  }

  func sizeThatFits(
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGSize {
    guard let subview = subviews.first else {
      return CGSize(width: proposal.width ?? 0, height: 0)
    }
    let measured = subview.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
    return CGSize(width: measured.width, height: max(0, measured.height * progress))
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    guard let subview = subviews.first else { return }
    subview.place(
      at: CGPoint(x: bounds.minX, y: bounds.minY),
      anchor: .topLeading,
      proposal: ProposedViewSize(width: bounds.width, height: nil)
    )
  }
}
