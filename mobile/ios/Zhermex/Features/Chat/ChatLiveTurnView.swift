import SwiftUI
import ZhermexCore

struct ChatLiveTurnView: View {
  let store: SessionStreamStore
  let committedToolCallIds: Set<String>
  var skipUncommittedTools = false
  var skipThinking = false

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let allUncommittedTools = filterUncommittedLiveToolCalls(
      store.toolCalls,
      committedToolCallIds: committedToolCallIds
    )
    let uncommittedTools = skipUncommittedTools ? [] : allUncommittedTools
    let showThinking = !skipThinking && store.hasThinking
    let isThinkingActive = store.isRunning && !store.thinkingDone
    let thinkingSubtitle: String? =
      (store.thinkingExpanded || store.thinkingDone) && store.thinkingChars > 0
      ? "\(store.thinkingChars) chars"
      : nil

    VStack(alignment: .leading, spacing: 8) {
      if showThinking {
        CollapsibleBlock(
          title: isThinkingActive ? "Thinking…" : "Thought",
          subtitle: thinkingSubtitle,
          statusColor: isThinkingActive ? palette.warning : palette.success,
          isExpanded: Binding(
            get: { store.thinkingExpanded },
            set: { store.setThinkingExpanded($0) }
          )
        ) {
          ZStack {
            if isThinkingActive {
              ZhermexThinkingOrb(stateName: "thinking", size: 16)
                .transition(.opacity)
            } else {
              Image(systemName: "brain")
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.textMuted)
                .transition(.opacity)
            }
          }
        } content: {
          Text(store.thinking)
            .font(.footnote)
            .foregroundStyle(palette.textMuted)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .transition(ChatMotion.transition(reduceMotion: reduceMotion))
      }

      if !uncommittedTools.isEmpty {
        ToolCallGroupView(
          steps: uncommittedTools.map {
            .toolCall(id: $0.id, name: $0.name, arguments: $0.arguments, live: $0)
          },
          toolResults: [:],
          streamStore: store
        )
        .transition(ChatMotion.transition(reduceMotion: reduceMotion))
      }

      if !store.text.isEmpty {
        MarkdownContentView(markdown: store.text, streaming: store.isRunning)
      } else if store.isRunning && !store.hasThinking && allUncommittedTools.isEmpty {
        HStack(spacing: 8) {
          ZhermexThinkingOrb(stateName: "thinking", size: 16)
          Text(store.activeModel.map { "Running (\($0))…" } ?? "Thinking…")
            .font(.subheadline)
            .foregroundStyle(palette.textMuted)
        }
        .padding(.top, 2)
        .transition(ChatMotion.transition(reduceMotion: reduceMotion))
      }

      if store.isRunning, let rawStart = store.runStartedAt, let startedAt = parseISODate(rawStart) {
        TimelineView(.periodic(from: .now, by: 1)) { context in
          Text(formatElapsedSince(startedAt: startedAt, now: context.date))
            .font(.caption.monospacedDigit())
            .foregroundStyle(palette.textMuted)
        }
        .padding(.top, 2)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: showThinking)
    .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: isThinkingActive)
    .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: uncommittedTools.isEmpty)
    .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: store.text.isEmpty)
  }

  private func parseISODate(_ raw: String) -> Date? {
    if let date = try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }
}
