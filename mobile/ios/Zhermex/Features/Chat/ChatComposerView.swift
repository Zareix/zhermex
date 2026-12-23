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
  let availableSkills: [SkillInfo]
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
  @State private var selection: TextSelection?
  @State private var dismissedTokenKey: String?
  @State private var highlightedIndex = 0

  private var stopMode: Bool {
    isRunning && !canSend
  }

  private var cursorIndex: String.Index {
    guard let selection else { return text.endIndex }
    switch selection.indices {
    case .selection(let range):
      if range.upperBound >= text.startIndex, range.upperBound <= text.endIndex {
        return range.upperBound
      }
      return text.endIndex
    case .multiSelection(let rangeSet):
      if let upper = rangeSet.ranges.last?.upperBound,
        upper >= text.startIndex, upper <= text.endIndex
      {
        return upper
      }
      return text.endIndex
    @unknown default:
      return text.endIndex
    }
  }

  private var activeSlashToken: SlashSkillToken? {
    detectSlashSkillToken(in: text, cursor: cursorIndex)
  }

  private var slashTokenKey: String? {
    guard let token = activeSlashToken else { return nil }
    let offset = text.distance(from: text.startIndex, to: token.range.lowerBound)
    return "\(offset):\(token.query)"
  }

  private var filteredSkills: [SkillInfo] {
    guard let token = activeSlashToken else { return [] }
    return filterSkillsForSlash(availableSkills, query: token.query)
  }

  private var showSlashSuggestions: Bool {
    guard activeSlashToken != nil, !filteredSkills.isEmpty else { return false }
    return dismissedTokenKey != slashTokenKey
  }

  private var clampedHighlightedIndex: Int {
    guard !filteredSkills.isEmpty else { return 0 }
    return min(max(0, highlightedIndex), filteredSkills.count - 1)
  }

  private func selectSkill(_ skill: SkillInfo) {
    guard let token = activeSlashToken else { return }
    let applied = applySlashSkillSelection(in: text, token: token, slug: skill.slug)
    text = applied.text
    selection = TextSelection(insertionPoint: applied.cursor)
    dismissedTokenKey = nil
    highlightedIndex = 0
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(alignment: .leading, spacing: 8) {
      if showSlashSuggestions {
        slashSuggestionsCard(palette: palette)
      }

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

          TextField("Message Zhermex…", text: $text, selection: $selection, axis: .vertical)
            .lineLimit(1...6)
            .font(.body)
            .padding(.horizontal, 4)
            .padding(.vertical, 2)
            .onKeyPress(.downArrow) {
              guard showSlashSuggestions else { return .ignored }
              highlightedIndex = (clampedHighlightedIndex + 1) % filteredSkills.count
              return .handled
            }
            .onKeyPress(.upArrow) {
              guard showSlashSuggestions else { return .ignored }
              highlightedIndex =
                (clampedHighlightedIndex - 1 + filteredSkills.count) % filteredSkills.count
              return .handled
            }
            .onKeyPress(.tab) {
              guard showSlashSuggestions else { return .ignored }
              selectSkill(filteredSkills[clampedHighlightedIndex])
              return .handled
            }
            .onKeyPress(.return) {
              guard showSlashSuggestions else { return .ignored }
              selectSkill(filteredSkills[clampedHighlightedIndex])
              return .handled
            }
            .onKeyPress(.escape) {
              guard showSlashSuggestions else { return .ignored }
              dismissedTokenKey = slashTokenKey
              return .handled
            }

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
            } else {
              Button(action: onSend) {
                Group {
                  if isSending {
                    ProgressView()
                      .controlSize(.small)
                  } else {
                    Image(systemName: "arrow.up")
                      .font(.subheadline.weight(.bold))
                  }
                }
                .frame(width: 34, height: 34)
              }
              .buttonStyle(.glassProminent)
              .buttonBorderShape(.circle)
              .disabled(!canSend)
              .accessibilityLabel("Send message")
            }
          }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
      }
    }
    .onChange(of: slashTokenKey) { _, nextKey in
      highlightedIndex = 0
      if nextKey == nil {
        dismissedTokenKey = nil
      }
    }
    .onChange(of: text) { _, nextText in
      if nextText.isEmpty {
        selection = nil
      }
    }
  }

  @ViewBuilder
  private func slashSuggestionsCard(palette: ZhermexPalette) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 6) {
        Image(systemName: "sparkles")
          .font(.caption.weight(.semibold))
          .foregroundStyle(palette.textMuted)
        Text("Skills")
          .font(.caption.weight(.semibold))
          .foregroundStyle(palette.textMuted)
        Spacer()
        Button {
          dismissedTokenKey = slashTokenKey
        } label: {
          Image(systemName: "xmark")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.textMuted)
            .padding(4)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Dismiss skill suggestions")
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 8)

      Divider()

      ScrollView {
        LazyVStack(alignment: .leading, spacing: 2) {
          ForEach(Array(filteredSkills.enumerated()), id: \.element.id) { index, skill in
            let isHighlighted = index == clampedHighlightedIndex
            Button {
              selectSkill(skill)
            } label: {
              VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                  Text("/\(skill.slug)")
                    .font(.caption.monospaced().weight(.semibold))
                    .foregroundStyle(palette.text)
                    .lineLimit(1)
                  if let category = skill.category, !category.isEmpty {
                    Text(category)
                      .font(.caption2.weight(.medium))
                      .foregroundStyle(palette.textMuted)
                      .padding(.horizontal, 6)
                      .padding(.vertical, 2)
                      .background(palette.surfaceMuted, in: Capsule())
                  }
                  Spacer(minLength: 0)
                }
                if !skill.description.isEmpty {
                  Text(skill.description)
                    .font(.caption)
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(1)
                }
              }
              .padding(.horizontal, 10)
              .padding(.vertical, 7)
              .frame(maxWidth: .infinity, alignment: .leading)
              .background(
                isHighlighted ? palette.surfaceMuted : Color.clear,
                in: RoundedRectangle(cornerRadius: 10, style: .continuous)
              )
            }
            .buttonStyle(.plain)
          }
        }
        .padding(6)
      }
      .frame(maxHeight: 200)
    }
    .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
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
