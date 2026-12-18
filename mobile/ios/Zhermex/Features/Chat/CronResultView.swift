import BotAvatarsKit
import SwiftUI
import UIKit
import ZhermexCore

/// Fullscreen centered reader view for cron sessions: shows only the final
/// assistant output (Markdown, images, HTML embeds, files) without prompt/tool noise.
struct CronResultView: View {
  let session: SessionRecord
  let outputMessage: MessageRecord?
  let isRunning: Bool
  let streamText: String
  let activeError: String?
  let durationLabel: String?
  let profile: ProfileRecord?
  let onPreviewAttachment: (AttachmentPreviewItem) -> Void
  let onSwitchToThread: () -> Void

  @Environment(\.colorScheme) private var colorScheme
  @State private var copiedText = false
  @State private var showSelectText = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let title = cleanCronTitle(session.title)
    let timestamp = formatTimestamp(outputMessage?.createdAt ?? session.updatedAt)
    let text = joinedTextParts()
    let attachments = outputMessage.map { attachmentsFromParts($0.parts) } ?? []
    let embedUrls = extractEmbedUrls()
    let images = attachments.filter(\.isImage)
    let htmlFiles = attachments.filter { $0.isHtml && $0.id != nil }
    let files = attachments.filter { !$0.isImage && !($0.isHtml && $0.id != nil) }
    let trimmedStream = streamText.trimmingCharacters(in: .whitespacesAndNewlines)
    let showLiveStreaming = isRunning && (outputMessage == nil || !trimmedStream.isEmpty)

    ScrollView {
      VStack(alignment: .leading, spacing: 20) {
        headerSection(title: title, timestamp: timestamp, palette: palette)

        if showLiveStreaming {
          liveStreamingSection(trimmedStream: trimmedStream, palette: palette)
        } else if outputMessage != nil {
          outputContentSection(
            text: text,
            images: images,
            htmlFiles: htmlFiles,
            files: files,
            embedUrls: embedUrls,
            palette: palette
          )
        } else if let activeError, !activeError.isEmpty {
          errorCard(message: activeError, palette: palette)
        } else {
          emptySection(palette: palette)
        }

        if let activeError, !activeError.isEmpty, outputMessage != nil {
          errorCard(message: activeError, palette: palette)
        }

        if outputMessage != nil || showLiveStreaming {
          footerSection(text: text, palette: palette)
        }
      }
      .frame(maxWidth: 720, alignment: .leading)
      .frame(maxWidth: .infinity)
      .padding(.horizontal, 20)
      .padding(.top, 12)
      .padding(.bottom, 40)
    }
    .sheet(isPresented: $showSelectText) {
      SelectTextSheet(text: text)
    }
  }

  // MARK: - Sections

  @ViewBuilder
  private func headerSection(title: String, timestamp: String?, palette: ZhermexPalette) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack(spacing: 8) {
        Label("Cron", systemImage: "clock")
          .font(.caption.weight(.medium))
          .foregroundStyle(palette.textMuted)
          .padding(.horizontal, 9)
          .padding(.vertical, 3)
          .background(palette.surfaceMuted, in: Capsule())

        if let timestamp {
          Text(timestamp)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
      }

      Text(title)
        .font(.title2.weight(.semibold))
        .foregroundStyle(palette.text)
        .textSelection(.enabled)
    }
    .padding(.bottom, 12)
    .frame(maxWidth: .infinity, alignment: .leading)
    .overlay(alignment: .bottom) {
      Rectangle()
        .fill(palette.border)
        .frame(height: 1)
    }
  }

  @ViewBuilder
  private func liveStreamingSection(trimmedStream: String, palette: ZhermexPalette) -> some View {
    if !trimmedStream.isEmpty {
      MarkdownContentView(markdown: streamText, streaming: true)
    } else {
      HStack(spacing: 10) {
        ZhermexThinkingOrb(stateName: "composing", size: 20)
        Text("Cron is running…")
          .font(.subheadline)
          .foregroundStyle(palette.textMuted)
      }
      .padding(14)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 14, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
    }
  }

  @ViewBuilder
  private func outputContentSection(
    text: String,
    images: [MessageAttachmentInfo],
    htmlFiles: [MessageAttachmentInfo],
    files: [MessageAttachmentInfo],
    embedUrls: [String],
    palette: ZhermexPalette
  ) -> some View {
    VStack(alignment: .leading, spacing: 14) {
      if !text.isEmpty {
        MarkdownContentView(markdown: text, streaming: false)
      }

      if !images.isEmpty {
        ScrollView(.horizontal, showsIndicators: false) {
          HStack(spacing: 10) {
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
        EmbedUrlView(rawUrl: rawUrl, tall: true, palette: palette)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  @ViewBuilder
  private func errorCard(message: String, palette: ZhermexPalette) -> some View {
    VStack(alignment: .leading, spacing: 10) {
      Label("Cron run failed", systemImage: "exclamationmark.triangle.fill")
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(palette.error)
      Text(message)
        .font(.footnote)
        .foregroundStyle(palette.error)
        .textSelection(.enabled)
      Button {
        onSwitchToThread()
      } label: {
        Label("Full thread", systemImage: "bubble.left.and.text.bubble.right")
          .font(.caption.weight(.medium))
      }
      .buttonStyle(.glass)
      .controlSize(.small)
    }
    .padding(14)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 14, style: .continuous)
        .strokeBorder(palette.error, lineWidth: 1)
    )
  }

  @ViewBuilder
  private func emptySection(palette: ZhermexPalette) -> some View {
    VStack(spacing: 12) {
      Text("No output recorded for this cron run.")
        .font(.subheadline)
        .foregroundStyle(palette.textMuted)
      Button {
        onSwitchToThread()
      } label: {
        Label("View full thread", systemImage: "bubble.left.and.text.bubble.right")
          .font(.subheadline.weight(.medium))
      }
      .buttonStyle(.glass)
    }
    .frame(maxWidth: .infinity)
    .padding(.vertical, 36)
  }

  @ViewBuilder
  private func footerSection(text: String, palette: ZhermexPalette) -> some View {
    HStack(spacing: 12) {
      if let durationLabel, !durationLabel.isEmpty, !isRunning {
        HStack(spacing: 4) {
          ZhermexBotAvatar(
            profile: profile,
            size: 14,
            state: .default,
            paused: true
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
          Label(
            copiedText ? "Copied" : "Copy",
            systemImage: copiedText ? "checkmark" : "doc.on.doc"
          )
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

      Spacer()

      Button {
        onSwitchToThread()
      } label: {
        Label("Full thread", systemImage: "bubble.left.and.text.bubble.right")
          .font(.caption)
          .foregroundStyle(palette.textMuted)
      }
      .buttonStyle(.plain)
    }
    .padding(.top, 12)
    .overlay(alignment: .top) {
      Rectangle()
        .fill(palette.border.opacity(0.6))
        .frame(height: 1)
    }
  }

  // MARK: - Attachments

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
          .frame(width: 140, height: 140)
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

  // MARK: - Helpers

  private func joinedTextParts() -> String {
    guard let outputMessage else { return "" }
    return outputMessage.parts.compactMap { part in
      if case .text(let value) = part { return value }
      return nil
    }
    .joined(separator: "\n")
    .trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func extractEmbedUrls() -> [String] {
    guard let outputMessage else { return [] }
    return outputMessage.parts.compactMap { part in
      if case .embedUrl(let value) = part, !value.isEmpty { return value }
      return nil
    }
  }

  private func formatTimestamp(_ iso: String) -> String? {
    let parser = ISO8601DateFormatter()
    parser.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    let date = parser.date(from: iso) ?? ISO8601DateFormatter().date(from: iso)
    guard let date else { return nil }
    return date.formatted(date: .abbreviated, time: .shortened)
  }
}
