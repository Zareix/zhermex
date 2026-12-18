import BotAvatarsKit
import SwiftUI
import UIKit
import ZhermexCore

struct ChatMessageRow: View {
  let message: MessageRecord
  let toolResults: [String: ToolResultEntry]
  let streamStore: SessionStreamStore
  let profile: ProfileRecord?
  let isLatestAssistant: Bool
  let durationLabel: String?
  let onPreviewAttachment: (AttachmentPreviewItem) -> Void

  @Environment(\.colorScheme) private var colorScheme
  @State private var copiedText = false
  @State private var showSelectText = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    Group {
      switch message.role {
      case .user:
        userBubble(palette: palette)
      case .assistant:
        assistantBlock(palette: palette)
      case .system, .tool:
        EmptyView()
      }
    }
    .sheet(isPresented: $showSelectText) {
      SelectTextSheet(text: joinedTextParts())
    }
  }

  // MARK: - User Message

  @ViewBuilder
  private func userBubble(palette: ZhermexPalette) -> some View {
    let text = joinedTextParts()
    let attachments = attachmentsFromParts(message.parts)
    let images = attachments.filter(\.isImage)
    let files = attachments.filter { !$0.isImage }

    HStack {
      Spacer(minLength: 48)

      VStack(alignment: .trailing, spacing: 6) {
        if !images.isEmpty {
          ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
              ForEach(Array(images.enumerated()), id: \.offset) { _, att in
                attachmentThumbnail(att, palette: palette)
              }
            }
          }
          .scrollBounceBehavior(.basedOnSize)
        }

        ForEach(Array(files.enumerated()), id: \.offset) { _, att in
          attachmentFileCard(att, palette: palette)
        }

        if !text.isEmpty || attachments.isEmpty {
          let displayText = text.isEmpty ? "(attachment)" : text
          Text(displayText)
            .font(.body)
            .foregroundStyle(palette.userBubbleText)
            .textSelection(.enabled)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(palette.userBubble, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
            .contextMenu {
              Button {
                UIPasteboard.general.string = displayText
              } label: {
                Label("Copy", systemImage: "doc.on.doc")
              }
              if !text.isEmpty {
                Button {
                  showSelectText = true
                } label: {
                  Label("Select Text", systemImage: "selection.pin.in.out")
                }
              }
            }
        }
      }
    }
  }

  // MARK: - Assistant Message

  @ViewBuilder
  private func assistantBlock(palette: ZhermexPalette) -> some View {
    let thinkingParts = extractThinkingParts()
    let toolCalls = extractToolCalls()
    let text = joinedTextParts()
    let attachments = attachmentsFromParts(message.parts)
    let embedUrls = extractEmbedUrls()
    let images = attachments.filter(\.isImage)
    let htmlFiles = attachments.filter { $0.isHtml && $0.id != nil }
    let files = attachments.filter { !$0.isImage && !($0.isHtml && $0.id != nil) }

    if !thinkingParts.isEmpty || !toolCalls.isEmpty || !text.isEmpty || !attachments.isEmpty
      || !embedUrls.isEmpty
    {
      VStack(alignment: .leading, spacing: 8) {
        ForEach(Array(thinkingParts.enumerated()), id: \.offset) { _, thought in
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
        }

        ForEach(toolCalls, id: \.id) { call in
          if let result = toolResults[call.id] {
            LocalCollapsibleBlock(
              title: summarizeToolCall(name: call.name, arguments: call.arguments),
              subtitle: result.isError ? "error" : "done",
              statusColor: result.isError ? palette.error : palette.success
            ) {
              ToolIconView(
                toolName: call.name,
                color: result.isError ? palette.error : palette.textMuted
              )
            } content: {
              ScrollView(.horizontal, showsIndicators: true) {
                Text(formatToolBody(arguments: call.arguments, output: result.content))
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.text)
                  .textSelection(.enabled)
                  .frame(maxWidth: .infinity, alignment: .leading)
              }
            }
          } else {
            CommittedPendingToolRow(
              store: streamStore,
              callId: call.id,
              name: call.name,
              arguments: call.arguments
            )
          }
        }

        if !text.isEmpty {
          MarkdownContentView(markdown: text, streaming: false)
        }

        if !images.isEmpty {
          ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
              ForEach(Array(images.enumerated()), id: \.offset) { _, att in
                attachmentThumbnail(att, palette: palette)
              }
            }
          }
        }

        ForEach(Array(htmlFiles.enumerated()), id: \.offset) { _, att in
          HtmlAttachmentView(attachment: att, palette: palette)
        }

        ForEach(Array(files.enumerated()), id: \.offset) { _, att in
          attachmentFileCard(att, palette: palette)
        }

        ForEach(Array(embedUrls.enumerated()), id: \.offset) { _, rawUrl in
          EmbedUrlView(rawUrl: rawUrl, palette: palette)
        }

        if durationLabel != nil || !text.isEmpty {
          HStack(spacing: 12) {
            if let durationLabel, !durationLabel.isEmpty {
              HStack(spacing: 4) {
                ZhermexBotAvatar(
                  profile: profile,
                  size: 14,
                  state: .default,
                  paused: !isLatestAssistant
                )
                Text(durationLabel)
                  .font(.caption.monospacedDigit())
                  .foregroundStyle(palette.textMuted)
              }
            }

            if !text.isEmpty {
              Button {
                UIPasteboard.general.string = text
                copiedText = true
                Task {
                  try? await Task.sleep(for: .seconds(1.5))
                  copiedText = false
                }
              } label: {
                Label(copiedText ? "Copied" : "Copy", systemImage: copiedText ? "checkmark" : "doc.on.doc")
                  .font(.caption)
                  .foregroundStyle(copiedText ? palette.success : palette.textMuted)
              }
              .buttonStyle(.plain)

              Button {
                showSelectText = true
              } label: {
                Label("Select Text", systemImage: "selection.pin.in.out")
                  .font(.caption)
                  .foregroundStyle(palette.textMuted)
              }
              .buttonStyle(.plain)
            }
          }
          .padding(.top, 2)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
  }

  // MARK: - Attachment Views

  @ViewBuilder
  private func attachmentThumbnail(_ att: MessageAttachmentInfo, palette: ZhermexPalette) -> some View {
    if let id = att.id {
      let source = RemoteAttachmentImage.Source.attachmentId(id)
      Button {
        onPreviewAttachment(
          AttachmentPreviewItem(
            remoteId: id,
            filename: att.filename,
            mimeType: att.mimeType,
            sizeBytes: att.sizeBytes,
            isImage: true
          )
        )
      } label: {
        RemoteAttachmentImage(source: source, contentMode: .fill)
          .frame(width: 110, height: 110)
          .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
          .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
              .strokeBorder(palette.border, lineWidth: 1)
          )
      }
      .buttonStyle(.plain)
      .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 14, style: .continuous))
      .imageAttachmentContextMenu(source: source, filename: att.filename)
    }
  }

  @ViewBuilder
  private func attachmentFileCard(_ att: MessageAttachmentInfo, palette: ZhermexPalette) -> some View {
    Button {
      onPreviewAttachment(
        AttachmentPreviewItem(
          remoteId: att.id,
          filename: att.filename,
          mimeType: att.mimeType,
          sizeBytes: att.sizeBytes,
          isImage: att.isImage
        )
      )
    } label: {
      HStack(spacing: 8) {
        Image(systemName: "doc.fill")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
        VStack(alignment: .leading, spacing: 2) {
          Text(att.filename)
            .font(.footnote.weight(.medium))
            .foregroundStyle(palette.text)
            .lineLimit(2)
          Text(att.sizeBytes > 0 ? formatBytes(att.sizeBytes) : att.mimeType)
            .font(.caption2)
            .foregroundStyle(palette.textMuted)
        }
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 14, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
    }
    .buttonStyle(.plain)
  }

  // MARK: - Part Extraction

  private struct ExtractedToolCall {
    let id: String
    let name: String
    let arguments: JSONValue
  }

  private func joinedTextParts() -> String {
    message.parts.compactMap { part in
      if case .text(let value) = part { return value }
      return nil
    }
    .joined(separator: "\n")
    .trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func extractThinkingParts() -> [String] {
    message.parts.compactMap { part in
      if case .thinking(let value) = part, !value.isEmpty { return value }
      return nil
    }
  }

  private func extractToolCalls() -> [ExtractedToolCall] {
    message.parts.compactMap { part in
      if case .toolCall(let id, let name, let arguments) = part {
        return ExtractedToolCall(id: id, name: name, arguments: arguments)
      }
      return nil
    }
  }

  private func extractEmbedUrls() -> [String] {
    message.parts.compactMap { part in
      if case .embedUrl(let value) = part, !value.isEmpty { return value }
      return nil
    }
  }
}

/// Renders a committed tool call whose `tool_result` is still streaming via `SessionStreamStore`.
private struct CommittedPendingToolRow: View {
  let store: SessionStreamStore
  let callId: String
  let name: String
  let arguments: JSONValue

  @Environment(\.colorScheme) private var colorScheme
  @State private var expanded = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let live = store.tool(for: callId)
    let status = live?.status ?? .pending
    let output = live?.output ?? ""

    let statusColor: Color =
      switch status {
      case .error: palette.error
      case .done: palette.success
      case .running, .pending: palette.warning
      }

    CollapsibleBlock(
      title: summarizeToolCall(name: name, arguments: arguments),
      subtitle: status.rawValue,
      statusColor: statusColor,
      isExpanded: $expanded
    ) {
      if status == .running {
        ZhermexThinkingOrb(stateName: orbStateForTool(name), size: 16)
      } else {
        ToolIconView(
          toolName: name,
          color: status == .error ? palette.error : palette.textMuted
        )
      }
    } content: {
      ScrollView(.horizontal, showsIndicators: true) {
        Text(formatToolBody(arguments: arguments, output: output))
          .font(.caption.monospaced())
          .foregroundStyle(palette.text)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
    }
    .onChange(of: expanded) { _, isOpen in
      store.setToolExpanded(callId, expanded: isOpen)
    }
  }
}
