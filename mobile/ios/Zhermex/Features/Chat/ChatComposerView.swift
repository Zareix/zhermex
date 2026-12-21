import SwiftUI
import UIKit
import ZhermexCore

struct DraftAttachment: Identifiable, Equatable {
  enum UploadStatus: Equatable {
    case uploading
    case ready(AttachmentUploadResponse)
    case failed(String)
  }

  let localId: String
  let data: Data
  let filename: String
  let mimeType: String
  let sizeBytes: Int
  let isImage: Bool
  var status: UploadStatus

  var id: String { localId }

  var uploadedRecord: AttachmentUploadResponse? {
    if case .ready(let record) = status { return record }
    return nil
  }

  var isUploading: Bool {
    if case .uploading = status { return true }
    return false
  }
}

struct ChatComposerView: View {
  @Binding var text: String
  let draftAttachments: [DraftAttachment]
  let modelLabel: String
  let statusColor: Color
  let isRunning: Bool
  let isSending: Bool
  let canSend: Bool
  let visionBlocked: Bool
  let onSelectAttachment: (AttachmentPickerAction) -> Void
  let onTapModel: () -> Void
  let onRemoveAttachment: (String) -> Void
  let onPreviewAttachment: (DraftAttachment) -> Void
  let onSend: () -> Void
  let onStop: () -> Void

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private var stopMode: Bool {
    isRunning && !canSend
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    GlassEffectContainer(spacing: 10) {
      VStack(alignment: .leading, spacing: 8) {
        if !draftAttachments.isEmpty {
          ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
              ForEach(draftAttachments) { item in
                attachmentChip(item, palette: palette)
              }
            }
          }
        }

        TextField("Message Zhermex…", text: $text, axis: .vertical)
          .lineLimit(1...6)
          .font(.body)
          .padding(.horizontal, 4)
          .padding(.vertical, 2)

        HStack(spacing: 8) {
          Menu {
            Button {
              onSelectAttachment(.files)
            } label: {
              Label("Choose Files", systemImage: "folder")
            }

            Button {
              onSelectAttachment(.photoLibrary)
            } label: {
              Label("Photo Library", systemImage: "photo.on.rectangle")
            }
            .disabled(visionBlocked)

            if UIImagePickerController.isSourceTypeAvailable(.camera) {
              Button {
                onSelectAttachment(.camera)
              } label: {
                Label("Take Photo", systemImage: "camera")
              }
              .disabled(visionBlocked)
            }

            Button {
              onSelectAttachment(.pasteClipboard)
            } label: {
              Label("Paste from Clipboard", systemImage: "doc.on.clipboard")
            }
          } label: {
            Image(systemName: "plus")
              .font(.subheadline.weight(.semibold))
              .frame(width: 30, height: 30)
          }
          .menuOrder(.fixed)
          .buttonStyle(.glass)
          .buttonBorderShape(.circle)
          .accessibilityLabel("Add attachment")

          Button(action: onTapModel) {
            HStack(spacing: 6) {
              Circle()
                .fill(statusColor)
                .frame(width: 7, height: 7)
              Text(modelLabel)
                .font(.footnote.weight(.medium))
                .foregroundStyle(palette.textMuted)
                .lineLimit(1)
              Image(systemName: "chevron.down")
                .font(.caption2.weight(.semibold))
                .foregroundStyle(palette.textMuted)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
          }
          .buttonStyle(.glass)

          Spacer(minLength: 4)

          ZStack {
            if stopMode {
              Button(action: onStop) {
                Image(systemName: "stop.fill")
                  .font(.subheadline.weight(.bold))
                  .foregroundStyle(.white)
                  .frame(width: 34, height: 34)
                  .background(palette.error, in: Circle())
              }
              .buttonStyle(.plain)
              .accessibilityLabel("Stop run")
              .transition(ChatMotion.transition(reduceMotion: reduceMotion))
            } else {
              Button(action: onSend) {
                ZStack {
                  if isSending {
                    ProgressView()
                      .controlSize(.small)
                      .transition(ChatMotion.transition(reduceMotion: reduceMotion))
                  } else {
                    Image(systemName: "arrow.up")
                      .font(.subheadline.weight(.bold))
                      .transition(ChatMotion.transition(reduceMotion: reduceMotion))
                  }
                }
                .frame(width: 34, height: 34)
                .animation(
                  ChatMotion.animation(reduceMotion: reduceMotion, duration: 0.18),
                  value: isSending
                )
              }
              .buttonStyle(.glassProminent)
              .buttonBorderShape(.circle)
              .disabled(!canSend)
              .accessibilityLabel("Send message")
              .transition(ChatMotion.transition(reduceMotion: reduceMotion))
            }
          }
          .frame(width: 34, height: 34)
          .animation(ChatMotion.animation(reduceMotion: reduceMotion), value: stopMode)
        }
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 10)
      .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
  }

  @ViewBuilder
  private func attachmentChip(_ item: DraftAttachment, palette: ZhermexPalette) -> some View {
    if item.isImage {
      ZStack(alignment: .topTrailing) {
        Button {
          onPreviewAttachment(item)
        } label: {
          ZStack {
            RemoteAttachmentImage(
              source: .localData(item.data, cacheKey: "draft-\(item.localId)"),
              contentMode: .fill
            )
            .frame(width: 60, height: 60)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            if item.isUploading {
              RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(.black.opacity(0.35))
                .frame(width: 60, height: 60)
              ProgressView()
                .tint(.white)
                .controlSize(.small)
            }
          }
        }
        .buttonStyle(.plain)

        Button {
          onRemoveAttachment(item.localId)
        } label: {
          Image(systemName: "xmark.circle.fill")
            .font(.subheadline)
            .foregroundStyle(.white, .black.opacity(0.7))
        }
        .buttonStyle(.plain)
        .offset(x: 4, y: -4)
      }
      .padding(.top, 4)
      .padding(.trailing, 4)
    } else {
      HStack(spacing: 6) {
        Button {
          onPreviewAttachment(item)
        } label: {
          VStack(alignment: .leading, spacing: 2) {
            Text(item.filename)
              .font(.caption.weight(.medium))
              .foregroundStyle(palette.text)
              .lineLimit(1)
            Text(item.isUploading ? "Uploading…" : formatBytes(item.sizeBytes))
              .font(.caption2)
              .foregroundStyle(palette.textMuted)
          }
        }
        .buttonStyle(.plain)

        Button {
          onRemoveAttachment(item.localId)
        } label: {
          Image(systemName: "xmark.circle.fill")
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        .buttonStyle(.plain)
      }
      .padding(.horizontal, 10)
      .padding(.vertical, 6)
      .frame(maxWidth: 170)
      .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 10, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
    }
  }
}
