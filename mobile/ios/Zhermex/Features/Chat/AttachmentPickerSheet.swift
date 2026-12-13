import SwiftUI
import UIKit

enum AttachmentPickerAction: Sendable {
  case photoLibrary
  case camera
  case files
  case pasteClipboard
}

struct AttachmentPickerSheet: View {
  let supportsVision: Bool?
  let hasVisionFallback: Bool
  let hasClipboardContent: Bool
  let onSelect: (AttachmentPickerAction) -> Void

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  private var visionBlocked: Bool {
    supportsVision == false && !hasVisionFallback
  }

  private var cameraAvailable: Bool {
    UIImagePickerController.isSourceTypeAvailable(.camera)
  }

  var body: some View {
    NavigationStack {
      List {
        Section {
          optionRow(
            title: "Photo Library",
            subtitle: visionBlocked
              ? "Current model does not support images"
              : "Attach images for the model to see",
            systemImage: "photo.on.rectangle",
            disabled: visionBlocked,
            highlight: false
          ) {
            trigger(.photoLibrary)
          }

          if cameraAvailable {
            optionRow(
              title: "Take Photo",
              subtitle: visionBlocked
                ? "Current model does not support images"
                : "Capture a new photo with the camera",
              systemImage: "camera",
              disabled: visionBlocked,
              highlight: false
            ) {
              trigger(.camera)
            }
          }

          optionRow(
            title: "Choose Files",
            subtitle: "Documents of any type",
            systemImage: "folder",
            disabled: false,
            highlight: false
          ) {
            trigger(.files)
          }

          optionRow(
            title: "Paste from Clipboard",
            subtitle: hasClipboardContent
              ? "Image or text found in clipboard"
              : "Nothing attached in the clipboard",
            systemImage: "doc.on.clipboard",
            disabled: false,
            highlight: hasClipboardContent
          ) {
            trigger(.pasteClipboard)
          }
        }
      }
      .navigationTitle("Add Attachments")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
        }
      }
    }
    .presentationDetents([.medium])
  }

  @ViewBuilder
  private func optionRow(
    title: String,
    subtitle: String,
    systemImage: String,
    disabled: Bool,
    highlight: Bool,
    action: @escaping () -> Void
  ) -> some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    Button(action: action) {
      HStack(spacing: 12) {
        Image(systemName: systemImage)
          .font(.body.weight(.medium))
          .foregroundStyle(highlight ? palette.accent : palette.text)
          .frame(width: 28)

        VStack(alignment: .leading, spacing: 2) {
          Text(title)
            .font(.body.weight(.medium))
            .foregroundStyle(palette.text)
          Text(subtitle)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        Spacer()
      }
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(disabled)
    .opacity(disabled ? 0.45 : 1)
  }

  private func trigger(_ action: AttachmentPickerAction) {
    dismiss()
    Task {
      // Wait briefly for sheet dismissal before presenting system photo/file/camera pickers.
      try? await Task.sleep(for: .milliseconds(250))
      onSelect(action)
    }
  }
}

struct CameraCaptureView: UIViewControllerRepresentable {
  let onCapture: (UIImage?) -> Void
  @Environment(\.dismiss) private var dismiss

  func makeCoordinator() -> Coordinator {
    Coordinator(onCapture: onCapture, dismiss: dismiss)
  }

  func makeUIViewController(context: Context) -> UIImagePickerController {
    let picker = UIImagePickerController()
    picker.sourceType = .camera
    picker.delegate = context.coordinator
    return picker
  }

  func updateUIViewController(_ uiViewController: UIImagePickerController, context: Context) {}

  final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
    private let onCapture: (UIImage?) -> Void
    private let dismiss: DismissAction

    init(onCapture: @escaping (UIImage?) -> Void, dismiss: DismissAction) {
      self.onCapture = onCapture
      self.dismiss = dismiss
    }

    func imagePickerController(
      _ picker: UIImagePickerController,
      didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
    ) {
      let image = info[.originalImage] as? UIImage
      dismiss()
      onCapture(image)
    }

    func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
      dismiss()
      onCapture(nil)
    }
  }
}
