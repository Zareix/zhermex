internal import NitroLayout
internal import NitroModules
internal import NitroUIRenderer
internal import UIKit

final class HybridNativeSelectableText: HybridNativeSelectableTextSpec {
  typealias AllowedChildrenType = Never

  let view: SelectableTextView
  let layoutNode = LayoutNode()
  var parentReference: (any HybridViewSpec)?
  var gestureRecognizers: [any HybridGestureRecognizerSpec] = []

  private let measureContext: SelectableTextMeasureContext
  private var needsTextUpdate = true
  private var lastRenderedText: String?

  override init() throws {
    let textView = SelectableTextView(frame: .zero, textContainer: nil)
    view = textView
    let layoutRef = layoutNode.ref

    let context = SelectableTextMeasureContext { width, widthMode, height, heightMode in
      let insets = NLGetInsets(layoutRef)
      let contentInsets = UIEdgeInsets(
        top: CGFloat(insets.top),
        left: CGFloat(insets.left),
        bottom: CGFloat(insets.bottom),
        right: CGFloat(insets.right)
      )
      if textView.textContainerInset != contentInsets {
        textView.textContainerInset = contentInsets
      }

      let horizontalInsets = contentInsets.left + contentInsets.right
      let verticalInsets = contentInsets.top + contentInsets.bottom
      let availableWidth =
        widthMode == NLMeasureUndefined
        ? CGFloat.greatestFiniteMagnitude
        : CGFloat(width) + horizontalInsets
      let availableHeight =
        heightMode == NLMeasureUndefined
        ? CGFloat.greatestFiniteMagnitude
        : CGFloat(height) + verticalInsets

      let measuredSize = textView.sizeThatFits(
        CGSize(width: availableWidth, height: availableHeight)
      )
      var measuredWidth = Float(ceil(max(0, measuredSize.width - horizontalInsets)))
      var measuredHeight = Float(ceil(max(0, measuredSize.height - verticalInsets)))

      if widthMode == NLMeasureExactly {
        measuredWidth = width
      } else if widthMode == NLMeasureAtMost {
        measuredWidth = min(measuredWidth, width)
      }

      if heightMode == NLMeasureExactly {
        measuredHeight = height
      } else if heightMode == NLMeasureAtMost {
        measuredHeight = min(measuredHeight, height)
      }

      return NLSize(width: measuredWidth, height: measuredHeight)
    }

    measureContext = context
    let pointer = Unmanaged.passUnretained(context).toOpaque()
    NLSetMeasureCallback(layoutRef, pointer) { pointer, width, widthMode, height, heightMode in
      guard let pointer else {
        return NLSize(width: 0, height: 0)
      }
      let context = Unmanaged<SelectableTextMeasureContext>.fromOpaque(pointer).takeUnretainedValue()
      return context.measure(width, widthMode, height, heightMode)
    }

    try super.init()
  }

  deinit {
    NLSetMeasureCallback(layoutNode.ref, nil, nil)
  }

  func setFrame(frame: Frame) throws {
    let insets = NLGetInsets(layoutNode.ref)
    let contentInsets = UIEdgeInsets(
      top: CGFloat(insets.top),
      left: CGFloat(insets.left),
      bottom: CGFloat(insets.bottom),
      right: CGFloat(insets.right)
    )
    if view.textContainerInset != contentInsets {
      view.textContainerInset = contentInsets
    }
    view.bounds.size = CGSize(width: frame.width, height: frame.height)
    view.center = CGPoint(
      x: frame.x + frame.width / 2,
      y: frame.y + frame.height / 2
    )
  }

  var text: String? {
    didSet {
      guard text != oldValue else { return }
      needsTextUpdate = true
      NLMarkDirty(layoutNode.ref)
    }
  }

  var color: Double = 0x000000ff {
    didSet {
      guard color != oldValue else { return }
      needsTextUpdate = true
    }
  }

  var fontSize: Double = 15 {
    didSet {
      guard fontSize != oldValue else { return }
      needsTextUpdate = true
    }
  }

  var fontWeight: SelectableFontWeight = .regular {
    didSet {
      guard fontWeight != oldValue else { return }
      needsTextUpdate = true
    }
  }

  var lineHeight: Double? {
    didSet {
      guard lineHeight != oldValue else { return }
      needsTextUpdate = true
    }
  }

  var textAlign: SelectableTextAlignment? {
    get { view.paragraphAlignment }
    set {
      guard view.paragraphAlignment != newValue else { return }
      view.paragraphAlignment = newValue
      needsTextUpdate = true
    }
  }

  var monospace: Bool = false {
    didSet {
      guard monospace != oldValue else { return }
      needsTextUpdate = true
    }
  }

  func afterUpdate() throws {
    guard needsTextUpdate else { return }
    guard fontSize.isFinite && fontSize > 0 else {
      throw RuntimeError("fontSize must be a positive, finite number.")
    }
    guard let rgba = UInt32(exactly: color) else {
      throw RuntimeError("Text color must be an integer in 0xRRGGBBAA format.")
    }
    if let lineHeight {
      guard lineHeight.isFinite && lineHeight > 0 else {
        throw RuntimeError("lineHeight must be a positive, finite number.")
      }
    }

    let uiWeight: UIFont.Weight
    switch fontWeight {
    case .regular: uiWeight = .regular
    case .medium: uiWeight = .medium
    case .semibold: uiWeight = .semibold
    case .bold: uiWeight = .bold
    }

    let resolvedFont: UIFont =
      monospace
      ? UIFont.monospacedSystemFont(ofSize: fontSize, weight: uiWeight)
      : UIFont.systemFont(ofSize: fontSize, weight: uiWeight)
    let textColor = UIColor(rgba: rgba)

    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = view.resolvedParagraphAlignment
    paragraph.lineBreakMode = .byWordWrapping
    if let lineHeight {
      paragraph.minimumLineHeight = lineHeight
      paragraph.maximumLineHeight = lineHeight
    }

    let attributes: [NSAttributedString.Key: Any] = [
      .font: resolvedFont,
      .foregroundColor: textColor,
      .paragraphStyle: paragraph,
    ]
    let content = text ?? ""
    let contentChanged = lastRenderedText != content
    let previousSelection = view.selectedRange

    view.font = resolvedFont
    view.textColor = textColor
    view.attributedText = NSAttributedString(string: content, attributes: attributes)
    if contentChanged {
      view.selectedRange = NSRange(location: 0, length: 0)
      lastRenderedText = content
    } else if previousSelection.location + previousSelection.length <= (content as NSString).length {
      view.selectedRange = previousSelection
    }

    NLMarkDirty(layoutNode.ref)
    needsTextUpdate = false
  }
}
