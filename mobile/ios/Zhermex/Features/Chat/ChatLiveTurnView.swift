import BotAvatarsKit
import SwiftUI
import ZhermexCore

struct ChatLiveTurnView: View {
  let store: SessionStreamStore
  let committedToolCallIds: Set<String>
  let profile: ProfileRecord?

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let uncommittedTools = filterUncommittedLiveToolCalls(
      store.toolCalls,
      committedToolCallIds: committedToolCallIds
    )
    let isThinkingActive = store.isRunning && !store.thinkingDone
    let thinkingSubtitle: String? =
      (store.thinkingExpanded || store.thinkingDone) && store.thinkingChars > 0
        ? "\(store.thinkingChars) chars"
        : nil

    VStack(alignment: .leading, spacing: 8) {
      if store.hasThinking {
        CollapsibleBlock(
          title: isThinkingActive ? "Thinking…" : "Thought",
          subtitle: thinkingSubtitle,
          statusColor: isThinkingActive ? palette.warning : palette.success,
          isExpanded: Binding(
            get: { store.thinkingExpanded },
            set: { store.setThinkingExpanded($0) }
          )
        ) {
          if isThinkingActive {
            ZhermexThinkingOrb(stateName: "thinking", size: 16)
          } else {
            Image(systemName: "brain")
              .font(.caption.weight(.medium))
              .foregroundStyle(palette.textMuted)
          }
        } content: {
          Text(store.thinking)
            .font(.footnote)
            .foregroundStyle(palette.textMuted)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
      }

      ForEach(uncommittedTools) { tool in
        LiveToolCallRow(store: store, tool: tool)
      }

      if !store.text.isEmpty {
        MarkdownContentView(markdown: store.text, streaming: store.isRunning)
      } else if store.isRunning && !store.hasThinking && uncommittedTools.isEmpty {
        HStack(spacing: 8) {
          ZhermexThinkingOrb(stateName: "thinking", size: 16)
          Text(store.activeModel.map { "Running (\($0))…" } ?? "Thinking…")
            .font(.subheadline)
            .foregroundStyle(palette.textMuted)
        }
        .padding(.top, 2)
      }

      if store.isRunning, let rawStart = store.runStartedAt, let startedAt = parseISODate(rawStart) {
        HStack(spacing: 5) {
          ZhermexBotAvatar(profile: profile, size: 14, state: .working)
          TimelineView(.periodic(from: .now, by: 1)) { context in
            Text(formatElapsedSince(startedAt: startedAt, now: context.date))
              .font(.caption.monospacedDigit())
              .foregroundStyle(palette.textMuted)
          }
        }
        .padding(.top, 2)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func parseISODate(_ raw: String) -> Date? {
    if let date = try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }
}

private struct LiveToolCallRow: View {
  let store: SessionStreamStore
  let tool: LiveToolCall

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let statusColor: Color =
      switch tool.status {
      case .error: palette.error
      case .done: palette.success
      case .running, .pending: palette.warning
      }

    CollapsibleBlock(
      title: summarizeToolCall(name: tool.name, arguments: tool.arguments),
      subtitle: tool.status.rawValue,
      statusColor: statusColor,
      isExpanded: Binding(
        get: { store.isToolExpanded(tool.id) },
        set: { store.setToolExpanded(tool.id, expanded: $0) }
      )
    ) {
      if tool.status == .running {
        ZhermexThinkingOrb(stateName: orbStateForTool(tool.name), size: 16)
      } else {
        ToolIconView(
          toolName: tool.name,
          color: tool.status == .error ? palette.error : palette.textMuted
        )
      }
    } content: {
      ScrollView(.horizontal, showsIndicators: true) {
        Text(formatToolBody(arguments: tool.arguments, output: tool.output))
          .font(.caption.monospaced())
          .foregroundStyle(palette.text)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
    }
  }
}
