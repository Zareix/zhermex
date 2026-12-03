internal import Foundation
internal import NitroUIRenderer
internal import UIKit

enum SelectableTextAttributedBuilder {
  private static let allowedSchemes: Set<String> = ["http", "https", "mailto"]

  static func uiFontWeight(for weight: SelectableFontWeight) -> UIFont.Weight {
    switch weight {
    case .regular: return .regular
    case .medium: return .medium
    case .semibold: return .semibold
    case .bold: return .bold
    }
  }

  static func resolveBaseFont(
    fontSize: Double,
    fontWeight: SelectableFontWeight,
    monospace: Bool
  ) -> UIFont {
    let uiWeight = uiFontWeight(for: fontWeight)
    return monospace
      ? UIFont.monospacedSystemFont(ofSize: fontSize, weight: uiWeight)
      : UIFont.systemFont(ofSize: fontSize, weight: uiWeight)
  }

  static func buildPlain(
    text: String,
    fontSize: Double,
    fontWeight: SelectableFontWeight,
    color: UIColor,
    lineHeight: Double?,
    alignment: NSTextAlignment,
    monospace: Bool,
    noWrap: Bool
  ) -> NSAttributedString {
    let font = resolveBaseFont(fontSize: fontSize, fontWeight: fontWeight, monospace: monospace)
    let paragraph = makeParagraphStyle(
      alignment: alignment,
      lineHeight: lineHeight,
      noWrap: noWrap
    )
    return NSAttributedString(
      string: text,
      attributes: [
        .font: font,
        .foregroundColor: color,
        .paragraphStyle: paragraph,
      ]
    )
  }

  static func buildRuns(
    runs: [SelectableTextRun],
    fontSize: Double,
    fontWeight: SelectableFontWeight,
    baseColor: UIColor,
    linkColor: UIColor?,
    lineHeight: Double?,
    alignment: NSTextAlignment,
    monospace: Bool,
    noWrap: Bool
  ) -> NSAttributedString {
    let paragraph = makeParagraphStyle(
      alignment: alignment,
      lineHeight: lineHeight,
      noWrap: noWrap
    )
    let result = NSMutableAttributedString()
    let defaultWeight = uiFontWeight(for: fontWeight)

    for run in runs {
      if run.text.isEmpty {
        continue
      }

      let isCode = run.code == true || monospace
      let isBold = run.bold == true
      let isItalic = run.italic == true
      let runWeight: UIFont.Weight = isBold ? .bold : defaultWeight
      let runFontSize: Double =
        (run.code == true && !monospace) ? max(11.0, fontSize - 1.0) : fontSize
      let runFont = resolveRunFont(
        fontSize: runFontSize,
        weight: runWeight,
        monospace: isCode,
        bold: isBold,
        italic: isItalic
      )

      let linkURL = parseSafeURL(run.href)
      let foreground: UIColor
      if let rawColor = run.color, let rgba = UInt32(exactly: rawColor) {
        foreground = UIColor(rgba: rgba)
      } else if linkURL != nil, let linkColor {
        foreground = linkColor
      } else {
        foreground = baseColor
      }

      var attributes: [NSAttributedString.Key: Any] = [
        .font: runFont,
        .foregroundColor: foreground,
        .paragraphStyle: paragraph,
      ]

      if run.strikethrough == true {
        attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
      }
      if run.underline == true || linkURL != nil {
        attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
      }
      if let rawBg = run.backgroundColor, let bgRgba = UInt32(exactly: rawBg) {
        attributes[.backgroundColor] = UIColor(rgba: bgRgba)
      }
      if let linkURL {
        attributes[.link] = linkURL
      }

      result.append(NSAttributedString(string: run.text, attributes: attributes))
    }

    return result
  }

  private static func makeParagraphStyle(
    alignment: NSTextAlignment,
    lineHeight: Double?,
    noWrap: Bool
  ) -> NSMutableParagraphStyle {
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = alignment
    paragraph.lineBreakMode = noWrap ? .byClipping : .byWordWrapping
    if let lineHeight {
      paragraph.minimumLineHeight = lineHeight
      paragraph.maximumLineHeight = lineHeight
    }
    return paragraph
  }

  private static func resolveRunFont(
    fontSize: Double,
    weight: UIFont.Weight,
    monospace: Bool,
    bold: Bool,
    italic: Bool
  ) -> UIFont {
    let base: UIFont =
      monospace
      ? UIFont.monospacedSystemFont(ofSize: fontSize, weight: weight)
      : UIFont.systemFont(ofSize: fontSize, weight: weight)

    guard italic else {
      return base
    }

    var traits = base.fontDescriptor.symbolicTraits
    traits.insert(.traitItalic)
    if bold || weight == .bold || weight == .semibold {
      traits.insert(.traitBold)
    }

    if let descriptor = base.fontDescriptor.withSymbolicTraits(traits) {
      let candidate = UIFont(descriptor: descriptor, size: fontSize)
      if candidate.fontDescriptor.symbolicTraits.contains(.traitItalic) {
        return candidate
      }
    }

    if !monospace && !bold && weight == .regular {
      return UIFont.italicSystemFont(ofSize: fontSize)
    }

    // Fallback oblique matrix for monospace faces (e.g. SF Mono) without a native italic trait.
    let obliqueMatrix = CGAffineTransform(a: 1, b: 0, c: 0.2, d: 1, tx: 0, ty: 0)
    let obliqueDescriptor = base.fontDescriptor.withMatrix(obliqueMatrix)
    return UIFont(descriptor: obliqueDescriptor, size: fontSize)
  }

  private static func parseSafeURL(_ href: String?) -> URL? {
    guard let href, !href.isEmpty, let url = URL(string: href) else {
      return nil
    }
    guard let scheme = url.scheme?.lowercased(), allowedSchemes.contains(scheme) else {
      return nil
    }
    return url
  }
}
