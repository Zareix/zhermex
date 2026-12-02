internal import UIKit

final class SelectableTextView: UITextView {
  var paragraphAlignment: SelectableTextAlignment?

  var resolvedParagraphAlignment: NSTextAlignment {
    switch paragraphAlignment {
    case .center:
      return .center
    case .start:
      return effectiveUserInterfaceLayoutDirection == .rightToLeft ? .right : .left
    case .end:
      return effectiveUserInterfaceLayoutDirection == .rightToLeft ? .left : .right
    case .justify:
      return .justified
    case nil:
      return .natural
    }
  }

  override init(frame: CGRect, textContainer: NSTextContainer?) {
    super.init(frame: frame, textContainer: textContainer)
    configure()
  }

  required init?(coder: NSCoder) {
    super.init(coder: coder)
    configure()
  }

  private func configure() {
    isEditable = false
    isSelectable = true
    isScrollEnabled = false
    isOpaque = false
    backgroundColor = .clear
    textContainerInset = .zero
    textContainer.lineFragmentPadding = 0
    showsVerticalScrollIndicator = false
    showsHorizontalScrollIndicator = false
    adjustsFontForContentSizeCategory = false
    dataDetectorTypes = []
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let alignment = resolvedParagraphAlignment
    if textAlignment != alignment {
      textAlignment = alignment
    }
  }
}
