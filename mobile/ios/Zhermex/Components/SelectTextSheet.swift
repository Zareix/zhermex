import SwiftUI
import UIKit

/// Read-only native `UITextView` sheet providing fine-grained iOS character/word selection
/// across an entire message (working around SwiftUI `Text.textSelection(.enabled)` whole-block selection).
struct SelectTextSheet: View {
  let text: String
  var title: String = "Select Text"

  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme
  @State private var copied = false

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      SelectableTextView(text: text, textColor: UIColor(palette.text))
        .background(palette.background.ignoresSafeArea())
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .topBarLeading) {
            Button {
              UIPasteboard.general.string = text
              copied = true
              Task {
                try? await Task.sleep(for: .seconds(1.5))
                copied = false
              }
            } label: {
              Label(copied ? "Copied" : "Copy All", systemImage: copied ? "checkmark" : "doc.on.doc")
            }
          }
          ToolbarItem(placement: .topBarTrailing) {
            Button("Done") {
              dismiss()
            }
          }
        }
    }
    .presentationDragIndicator(.visible)
  }
}

private struct SelectableTextView: UIViewRepresentable {
  let text: String
  let textColor: UIColor

  func makeUIView(context: Context) -> UITextView {
    let textView = UITextView()
    textView.isEditable = false
    textView.isSelectable = true
    textView.isScrollEnabled = true
    textView.alwaysBounceVertical = true
    textView.backgroundColor = .clear
    textView.font = .preferredFont(forTextStyle: .body)
    textView.adjustsFontForContentSizeCategory = true
    textView.dataDetectorTypes = []
    textView.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    textView.textColor = textColor
    textView.text = text
    return textView
  }

  func updateUIView(_ uiView: UITextView, context: Context) {
    // Only replace text when content actually changed so active selection handles are preserved.
    if uiView.text != text {
      uiView.text = text
    }
    uiView.textColor = textColor
  }
}
