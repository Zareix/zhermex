import SwiftUI
import UIKit
import ZhermexCore

struct ZhermexSyntaxColors: Sendable {
  let plain: Color
  let comment: Color
  let keyword: Color
  let string: Color
  let number: Color
  let function: Color
  let type: Color
  let `operator`: Color
  let punctuation: Color
  let property: Color
  let inserted: Color
  let deleted: Color

  func color(for kind: SyntaxTokenKind) -> Color {
    switch kind {
    case .plain: return plain
    case .comment: return comment
    case .keyword: return keyword
    case .string: return string
    case .number: return number
    case .function: return function
    case .type: return type
    case .operator: return `operator`
    case .punctuation: return punctuation
    case .property: return property
    case .inserted: return inserted
    case .deleted: return deleted
    }
  }
}

struct ZhermexPalette: Sendable {
  let background: Color
  let surface: Color
  let surfaceMuted: Color
  let border: Color
  let text: Color
  let textMuted: Color
  let accent: Color
  let accentText: Color
  let userBubble: Color
  let userBubbleText: Color
  let toolSurface: Color
  let success: Color
  let warning: Color
  let error: Color
  let link: Color
  let inlineCodeBg: Color
  let inlineCodeText: Color
  let codeBg: Color
  let codeHeaderBg: Color
  let tableHeaderBg: Color
  let tableRowAltBg: Color
  let blockquoteBar: Color
  let syntax: ZhermexSyntaxColors

  static let light = ZhermexPalette(
    background: Color(hex: 0xFAFAF9),
    surface: Color(hex: 0xFFFFFF),
    surfaceMuted: Color(hex: 0xF5F5F4),
    border: Color(hex: 0xE7E5E4),
    text: Color(hex: 0x1C1917),
    textMuted: Color(hex: 0x78716C),
    accent: Color(hex: 0x1C1917),
    accentText: Color(hex: 0xFAFAF9),
    userBubble: Color(hex: 0x1C1917),
    userBubbleText: Color(hex: 0xFAFAF9),
    toolSurface: Color(hex: 0xF5F5F4),
    success: Color(hex: 0x15803D),
    warning: Color(hex: 0xB45309),
    error: Color(hex: 0xB91C1C),
    link: Color(hex: 0x2563EB),
    inlineCodeBg: Color(hex: 0xE7E5E4),
    inlineCodeText: Color(hex: 0x1C1917),
    codeBg: Color(hex: 0xF5F5F4),
    codeHeaderBg: Color(hex: 0xEDEAE7),
    tableHeaderBg: Color(hex: 0xF5F5F4),
    tableRowAltBg: Color(hex: 0xFAFAF9),
    blockquoteBar: Color(hex: 0xA8A29E),
    syntax: ZhermexSyntaxColors(
      plain: Color(hex: 0x1C1917),
      comment: Color(hex: 0x78716C),
      keyword: Color(hex: 0x7C3AED),
      string: Color(hex: 0x15803D),
      number: Color(hex: 0xB45309),
      function: Color(hex: 0x1D4ED8),
      type: Color(hex: 0x0F766E),
      operator: Color(hex: 0x57534E),
      punctuation: Color(hex: 0x78716C),
      property: Color(hex: 0x0369A1),
      inserted: Color(hex: 0x15803D),
      deleted: Color(hex: 0xB91C1C)
    )
  )

  static let dark = ZhermexPalette(
    background: Color(hex: 0x0C0A09),
    surface: Color(hex: 0x1C1917),
    surfaceMuted: Color(hex: 0x292524),
    border: Color(hex: 0x44403C),
    text: Color(hex: 0xFAFAF9),
    textMuted: Color(hex: 0xA8A29E),
    accent: Color(hex: 0xFAFAF9),
    accentText: Color(hex: 0x0C0A09),
    userBubble: Color(hex: 0xE7E5E4),
    userBubbleText: Color(hex: 0x0C0A09),
    toolSurface: Color(hex: 0x292524),
    success: Color(hex: 0x4ADE80),
    warning: Color(hex: 0xFBBF24),
    error: Color(hex: 0xF87171),
    link: Color(hex: 0x60A5FA),
    inlineCodeBg: Color(hex: 0x292524),
    inlineCodeText: Color(hex: 0xF5F5F4),
    codeBg: Color(hex: 0x161413),
    codeHeaderBg: Color(hex: 0x221F1D),
    tableHeaderBg: Color(hex: 0x24211F),
    tableRowAltBg: Color(hex: 0x141210),
    blockquoteBar: Color(hex: 0x57534E),
    syntax: ZhermexSyntaxColors(
      plain: Color(hex: 0xF5F5F4),
      comment: Color(hex: 0x78716C),
      keyword: Color(hex: 0xC4B5FD),
      string: Color(hex: 0x86EFAC),
      number: Color(hex: 0xFCD34D),
      function: Color(hex: 0x93C5FD),
      type: Color(hex: 0x5EEAD4),
      operator: Color(hex: 0xD6D3D1),
      punctuation: Color(hex: 0xA8A29E),
      property: Color(hex: 0x7DD3FC),
      inserted: Color(hex: 0x4ADE80),
      deleted: Color(hex: 0xF87171)
    )
  )

  static func forScheme(_ scheme: ColorScheme) -> ZhermexPalette {
    scheme == .dark ? .dark : .light
  }
}

extension Color {
  init(hex: UInt32, opacity: Double = 1.0) {
    let r = Double((hex >> 16) & 0xFF) / 255.0
    let g = Double((hex >> 8) & 0xFF) / 255.0
    let b = Double(hex & 0xFF) / 255.0
    self.init(.sRGB, red: r, green: g, blue: b, opacity: opacity)
  }

  init?(cssHex: String) {
    var cleaned = cssHex.trimmingCharacters(in: .whitespacesAndNewlines)
    if cleaned.hasPrefix("#") {
      cleaned.removeFirst()
    }
    guard cleaned.count == 6, let value = UInt32(cleaned, radix: 16) else {
      return nil
    }
    self.init(hex: value)
  }

  func cssHexString() -> String? {
    var r: CGFloat = 0
    var g: CGFloat = 0
    var b: CGFloat = 0
    var a: CGFloat = 0
    guard UIColor(self).getRed(&r, green: &g, blue: &b, alpha: &a) else {
      return nil
    }
    let ri = Int((min(max(r, 0), 1) * 255).rounded())
    let gi = Int((min(max(g, 0), 1) * 255).rounded())
    let bi = Int((min(max(b, 0), 1) * 255).rounded())
    return String(format: "#%02X%02X%02X", ri, gi, bi)
  }
}

extension AppearanceMode {
  var preferredColorScheme: ColorScheme? {
    switch self {
    case .system: return nil
    case .light: return .light
    case .dark: return .dark
    }
  }

  var displayLabel: String {
    switch self {
    case .system: return "System"
    case .light: return "Light"
    case .dark: return "Dark"
    }
  }
}
