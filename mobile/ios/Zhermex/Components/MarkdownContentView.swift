import SwiftUI
import UIKit
import ZhermexCore

struct MarkdownContentView: View {
  let markdown: String
  var streaming: Bool = false

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let blocks = MarkdownParser.parse(markdown, streaming: streaming)
    let hasUnclosedFence = streaming && MarkdownParser.hasUnclosedFence(markdown)
    let hasUnclosedMath = streaming && MarkdownParser.hasUnclosedMathBlock(markdown)

    VStack(alignment: .leading, spacing: 10) {
      ForEach(Array(blocks.enumerated()), id: \.offset) { idx, block in
        let isLast = idx == blocks.count - 1
        MarkdownBlockView(
          block: block,
          palette: palette,
          depth: 0,
          isIncompleteFence: isLast && hasUnclosedFence,
          isIncompleteMath: isLast && hasUnclosedMath
        )
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

private struct MarkdownBlockView: View {
  let block: MarkdownBlock
  let palette: ZhermexPalette
  let depth: Int
  var isIncompleteFence: Bool = false
  var isIncompleteMath: Bool = false

  var body: some View {
    switch block {
    case .heading(let level, let inlines):
      if inlines.contains(where: \.math) {
        MarkdownInlineMathTextView(
          runs: inlines,
          fontSize: headingFontSize(level),
          boldDefault: true
        )
        .padding(.top, level <= 2 ? 4 : 2)
      } else {
        Text(
          Self.attributedInlines(
            inlines,
            palette: palette,
            baseFont: headingFont(level),
            boldDefault: true
          )
        )
        .foregroundStyle(palette.text)
        .textSelection(.enabled)
        .padding(.top, level <= 2 ? 4 : 2)
      }

    case .paragraph(let inlines):
      if inlines.contains(where: \.math) {
        MarkdownInlineMathTextView(
          runs: inlines,
          fontSize: 17,
          boldDefault: false
        )
      } else {
        Text(Self.attributedInlines(inlines, palette: palette, baseFont: .body, boldDefault: false))
          .foregroundStyle(palette.text)
          .lineSpacing(3)
          .textSelection(.enabled)
      }

    case .code(let language, let code):
      if language?.lowercased() == "mermaid" {
        MermaidDiagramView(code: code, palette: palette, isIncomplete: isIncompleteFence)
      } else {
        MarkdownCodeBlockView(language: language, code: code, palette: palette)
      }

    case .math(let latex):
      MarkdownMathBlockView(latex: latex, palette: palette, isIncomplete: isIncompleteMath)

    case .blockquote(let children):
      HStack(alignment: .top, spacing: 10) {
        RoundedRectangle(cornerRadius: 2)
          .fill(palette.blockquoteBar)
          .frame(width: 3)
        VStack(alignment: .leading, spacing: 6) {
          ForEach(Array(children.enumerated()), id: \.offset) { _, child in
            MarkdownBlockView(block: child, palette: palette, depth: depth + 1)
          }
        }
        .opacity(0.92)
      }
      .padding(.vertical, 2)

    case .list(let ordered, let start, let items):
      VStack(alignment: .leading, spacing: 6) {
        ForEach(Array(items.enumerated()), id: \.offset) { idx, item in
          HStack(alignment: .top, spacing: 8) {
            listMarker(ordered: ordered, index: start + idx, checked: item.checked)
              .padding(.top, 2)
            VStack(alignment: .leading, spacing: 6) {
              ForEach(Array(item.blocks.enumerated()), id: \.offset) { _, child in
                MarkdownBlockView(block: child, palette: palette, depth: depth + 1)
              }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
          }
        }
      }

    case .table(let alignments, let headers, let rows):
      MarkdownTableView(alignments: alignments, headers: headers, rows: rows, palette: palette)

    case .thematicBreak:
      Divider()
        .overlay(palette.border)
        .padding(.vertical, 4)

    case .image(let urlString, let alt):
      if let url = URL(string: urlString),
        let scheme = url.scheme?.lowercased(),
        scheme == "http" || scheme == "https"
      {
        VStack(alignment: .leading, spacing: 4) {
          RemoteAttachmentImage(source: .remoteURL(url), contentMode: .fit)
            .frame(maxWidth: .infinity, maxHeight: 280)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
              RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.border, lineWidth: 1)
            )
            .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 10, style: .continuous))
            .imageAttachmentContextMenu(
              source: .remoteURL(url),
              filename: url.lastPathComponent.isEmpty ? "image.png" : url.lastPathComponent
            )
          if !alt.isEmpty {
            Text(alt)
              .font(.caption)
              .foregroundStyle(palette.textMuted)
          }
        }
      } else if !alt.isEmpty {
        Text(alt)
          .font(.footnote)
          .foregroundStyle(palette.textMuted)
      }
    }
  }

  @ViewBuilder
  private func listMarker(ordered: Bool, index: Int, checked: Bool?) -> some View {
    if let checked {
      Image(systemName: checked ? "checkmark.square.fill" : "square")
        .font(.footnote)
        .foregroundStyle(checked ? palette.success : palette.textMuted)
        .frame(width: 18, alignment: .center)
    } else if ordered {
      Text("\(index).")
        .font(.subheadline.monospacedDigit())
        .foregroundStyle(palette.textMuted)
        .frame(minWidth: 20, alignment: .trailing)
    } else {
      let glyph = depth % 3 == 0 ? "•" : (depth % 3 == 1 ? "◦" : "▪")
      Text(glyph)
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(palette.textMuted)
        .frame(width: 16, alignment: .center)
    }
  }

  private func headingFont(_ level: Int) -> Font {
    switch level {
    case 1: return .title2.bold()
    case 2: return .title3.bold()
    case 3: return .headline
    case 4: return .subheadline.bold()
    default: return .footnote.bold()
    }
  }

  private func headingFontSize(_ level: Int) -> CGFloat {
    switch level {
    case 1: return 22
    case 2: return 20
    case 3: return 17
    case 4: return 15
    default: return 13
    }
  }

  static func attributedInlines(
    _ runs: [InlineRun],
    palette: ZhermexPalette,
    baseFont: Font,
    boldDefault: Bool
  ) -> AttributedString {
    var result = AttributedString()
    for run in runs {
      var chunk = AttributedString(run.text)

      if run.code {
        chunk.font = .system(.callout, design: .monospaced)
        chunk.foregroundColor = palette.inlineCodeText
        chunk.backgroundColor = palette.inlineCodeBg
      } else {
        var font = baseFont
        if run.bold || boldDefault {
          font = font.bold()
        }
        if run.italic {
          font = font.italic()
        }
        chunk.font = font
        if run.link != nil {
          chunk.foregroundColor = palette.link
        }
      }

      if run.strikethrough {
        chunk.strikethroughStyle = .single
      }

      if let link = run.link, let url = URL(string: link) {
        chunk.link = url
        chunk.underlineStyle = .single
      }

      result.append(chunk)
    }
    return result
  }
}

private struct MarkdownCodeBlockView: View {
  let language: String?
  let code: String
  let palette: ZhermexPalette

  @State private var copied = false

  var body: some View {
    let normalized = SyntaxHighlighter.normalizeLanguage(language)
    let label = normalized ?? language?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "text"

    VStack(alignment: .leading, spacing: 0) {
      HStack {
        Text(label.isEmpty ? "text" : label)
          .font(.caption.monospaced().weight(.medium))
          .foregroundStyle(palette.textMuted)
        Spacer()
        Button {
          UIPasteboard.general.string = code
          copied = true
          Task {
            try? await Task.sleep(for: .seconds(1.5))
            copied = false
          }
        } label: {
          HStack(spacing: 4) {
            Image(systemName: copied ? "checkmark" : "doc.on.doc")
            Text(copied ? "Copied" : "Copy")
          }
          .font(.caption2.weight(.medium))
          .foregroundStyle(copied ? palette.success : palette.textMuted)
        }
        .buttonStyle(.plain)
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(palette.codeHeaderBg)

      Divider()
        .overlay(palette.border)

      ScrollView(.horizontal, showsIndicators: true) {
        Text(highlightedCode())
          .font(.system(.footnote, design: .monospaced))
          .lineSpacing(3)
          .textSelection(.enabled)
          .padding(12)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .background(palette.codeBg)
    }
    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 10, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
  }

  private func highlightedCode() -> AttributedString {
    let tokens = SyntaxHighlighter.highlight(code, language: language)
    var out = AttributedString()
    for token in tokens {
      var piece = AttributedString(token.text)
      piece.foregroundColor = palette.syntax.color(for: token.kind)
      out.append(piece)
    }
    return out
  }
}

private struct MarkdownTableView: View {
  let alignments: [TableAlignment]
  let headers: [[InlineRun]]
  let rows: [[[InlineRun]]]
  let palette: ZhermexPalette

  var body: some View {
    let colCount = max(headers.count, rows.map(\.count).max() ?? 0)
    ScrollView(.horizontal, showsIndicators: true) {
      Grid(alignment: .leading, horizontalSpacing: 0, verticalSpacing: 0) {
        if !headers.isEmpty {
          GridRow {
            ForEach(0..<colCount, id: \.self) { col in
              let cell = col < headers.count ? headers[col] : []
              tableCell(cell, col: col, boldDefault: true)
            }
          }
          .background(palette.tableHeaderBg)

          Divider().overlay(palette.border)
        }

        ForEach(Array(rows.enumerated()), id: \.offset) { rowIdx, row in
          GridRow {
            ForEach(0..<colCount, id: \.self) { col in
              let cell = col < row.count ? row[col] : []
              tableCell(cell, col: col, boldDefault: false)
            }
          }
          .background(rowIdx % 2 == 1 ? palette.tableRowAltBg : palette.surface)

          if rowIdx + 1 < rows.count {
            Divider().overlay(palette.border.opacity(0.6))
          }
        }
      }
      .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: 10, style: .continuous)
          .strokeBorder(palette.border, lineWidth: 1)
      )
    }
  }

  @ViewBuilder
  private func tableCell(_ cell: [InlineRun], col: Int, boldDefault: Bool) -> some View {
    if cell.contains(where: \.math) {
      MarkdownInlineMathTextView(
        runs: cell,
        fontSize: 13,
        boldDefault: boldDefault,
        alignment: textAlignment(for: col)
      )
      .frame(minWidth: 96, maxWidth: 260, alignment: frameAlignment(for: col))
      .padding(.horizontal, 10)
      .padding(.vertical, 8)
    } else {
      Text(
        MarkdownBlockView.attributedInlines(
          cell,
          palette: palette,
          baseFont: .footnote,
          boldDefault: boldDefault
        )
      )
      .foregroundStyle(palette.text)
      .textSelection(.enabled)
      .multilineTextAlignment(textAlignment(for: col))
      .frame(minWidth: 96, maxWidth: 260, alignment: frameAlignment(for: col))
      .padding(.horizontal, 10)
      .padding(.vertical, 8)
    }
  }

  private func alignment(for col: Int) -> TableAlignment {
    col < alignments.count ? alignments[col] : .leading
  }

  private func frameAlignment(for col: Int) -> Alignment {
    switch alignment(for: col) {
    case .leading: return .leading
    case .center: return .center
    case .trailing: return .trailing
    }
  }

  private func textAlignment(for col: Int) -> TextAlignment {
    switch alignment(for: col) {
    case .leading: return .leading
    case .center: return .center
    case .trailing: return .trailing
    }
  }
}
