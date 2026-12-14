import Foundation

/// Pure-Swift GFM + streaming Markdown parser producing `MarkdownBlock` AST nodes.
public enum MarkdownParser {

  // MARK: - Public API

  /// Parses Markdown source into block-level AST nodes.
  /// When `streaming` is `true`, incomplete fences, inline code spans, and emphasis delimiters
  /// are auto-closed via `preprocessStreaming(_:)` before parsing.
  public static func parse(_ markdown: String, streaming: Bool = false) -> [MarkdownBlock] {
    let normalized = normalizeNewlines(markdown)
    let source = streaming ? preprocessStreaming(normalized) : normalized
    if source.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      return []
    }
    let lines = splitLines(source)
    return parseBlocks(lines)
  }

  /// Returns `true` when the raw Markdown ends inside an unclosed fenced code block
  /// (used during streaming to avoid mounting Mermaid/diagram renderers on partial fences).
  public static func hasUnclosedFence(_ markdown: String) -> Bool {
    let normalized = normalizeNewlines(markdown)
    let lines = splitLines(normalized)
    var openFence: (char: Character, length: Int)?

    for line in lines {
      let trimmed = line.drop(while: { $0 == " " || $0 == "\t" })
      if let fence = openFence {
        if isClosingFence(trimmed, char: fence.char, minLength: fence.length) {
          openFence = nil
        }
      } else if let opened = parseOpeningFence(trimmed) {
        openFence = (opened.char, opened.length)
      }
    }
    return openFence != nil
  }

  /// Returns `true` when the raw Markdown ends inside an unclosed display math block
  /// (`$$`, `\[`, or a fenced `math` code block).
  public static func hasUnclosedMathBlock(_ markdown: String) -> Bool {
    let normalized = normalizeNewlines(markdown)
    let lines = splitLines(normalized)
    var openFence: (char: Character, length: Int, isMath: Bool)?
    var openMath: DisplayMathKind?

    for line in lines {
      let trimmed = line.drop(while: { $0 == " " || $0 == "\t" })
      if let fence = openFence {
        if isClosingFence(trimmed, char: fence.char, minLength: fence.length) {
          openFence = nil
        }
        continue
      }
      if let mathKind = openMath {
        if isClosingDisplayMath(trimmed, kind: mathKind) {
          openMath = nil
        }
        continue
      }
      if let opened = parseOpeningFence(trimmed) {
        let isMath = opened.language?.lowercased() == "math"
        openFence = (opened.char, opened.length, isMath)
        continue
      }
      if let kind = parseMultiLineDisplayMathOpener(trimmed) {
        openMath = kind
      }
    }

    if let fence = openFence, fence.isMath {
      return true
    }
    return openMath != nil
  }

  /// Auto-closes dangling fenced code blocks, display math blocks, inline backtick spans,
  /// links, and emphasis delimiters (`**`, `__`, `~~`, `*`, `_`) during active LLM streaming
  /// so partial output renders cleanly without raw delimiter flicker.
  public static func preprocessStreaming(_ markdown: String) -> String {
    let normalized = normalizeNewlines(markdown)
    if normalized.isEmpty {
      return normalized
    }

    let lines = splitLines(normalized)
    var openFence: (char: Character, length: Int)?
    var openMath: DisplayMathKind?
    var lastClosedBlockLineIndex = -1

    for (index, line) in lines.enumerated() {
      let trimmed = line.drop(while: { $0 == " " || $0 == "\t" })
      if let fence = openFence {
        if isClosingFence(trimmed, char: fence.char, minLength: fence.length) {
          openFence = nil
          lastClosedBlockLineIndex = index
        }
      } else if let mathKind = openMath {
        if isClosingDisplayMath(trimmed, kind: mathKind) {
          openMath = nil
          lastClosedBlockLineIndex = index
        }
      } else if let opened = parseOpeningFence(trimmed) {
        openFence = (opened.char, opened.length)
      } else if let kind = parseMultiLineDisplayMathOpener(trimmed) {
        openMath = kind
      }
    }

    // If a fenced code block is still open at EOF, close it immediately and avoid
    // modifying any Markdown-like characters inside the code block.
    if let fence = openFence {
      var result = normalized
      if !result.hasSuffix("\n") {
        result.append("\n")
      }
      result.append(String(repeating: fence.char, count: fence.length))
      return result
    }

    // Close an open display math block without altering its LaTeX contents.
    if let mathKind = openMath {
      var result = normalized
      if !result.hasSuffix("\n") {
        result.append("\n")
      }
      result.append(mathKind.closingDelimiter)
      return result
    }

    // Only inspect trailing text after the last closed code/math block.
    let tailLines =
      lastClosedBlockLineIndex >= 0
      ? Array(lines.dropFirst(lastClosedBlockLineIndex + 1))
      : lines
    let tail = tailLines.joined(separator: "\n")
    if tail.isEmpty {
      return normalized
    }

    let suffix = computeTrailingInlineClosures(tail)
    return suffix.isEmpty ? normalized : normalized + suffix
  }

  /// Decodes common named, decimal (`&#123;`), and hexadecimal (`&#x1F600;`) HTML entities.
  public static func decodeHtmlEntities(_ input: String) -> String {
    guard input.contains("&") else { return input }

    var output = String()
    output.reserveCapacity(input.count)
    var index = input.startIndex

    while index < input.endIndex {
      let ch = input[index]
      if ch == "&", let semi = input[index...].firstIndex(of: ";") {
        let entityStart = input.index(after: index)
        let distance = input.distance(from: entityStart, to: semi)
        if distance > 0 && distance <= 16 {
          let entity = input[entityStart..<semi]
          if let decoded = decodeSingleEntity(entity) {
            output.append(decoded)
            index = input.index(after: semi)
            continue
          }
        }
      }
      output.append(ch)
      index = input.index(after: index)
    }

    return output
  }

  // MARK: - Streaming Preprocessor Helpers

  private struct OpenDelimiter {
    let marker: String
    var hasContent: Bool
  }

  private static func computeTrailingInlineClosures(_ tail: String) -> String {
    // Reset inline state across blank lines (\n\n) so an unmatched marker in an earlier
    // paragraph does not bleed into later paragraphs.
    let chars = Array(tail)
    let count = chars.count
    var i = 0
    var openBackticks: Int?
    var backtickHasContent = false
    var openStack: [OpenDelimiter] = []
    var unclosedLinkParen = false
    var lineStart = true

    func markContent() {
      if openBackticks != nil {
        backtickHasContent = true
      }
      for idx in openStack.indices {
        openStack[idx].hasContent = true
      }
    }

    while i < count {
      let ch = chars[i]

      if ch == "\n" {
        if i + 1 < count && chars[i + 1] == "\n" {
          // Blank line resets inline state.
          openBackticks = nil
          backtickHasContent = false
          openStack.removeAll()
          unclosedLinkParen = false
        } else {
          unclosedLinkParen = false
        }
        lineStart = true
        i += 1
        continue
      }

      if lineStart {
        // Skip leading indentation when checking for list bullets / headings / blockquotes.
        var k = i
        while k < count && (chars[k] == " " || chars[k] == "\t") {
          k += 1
        }
        if k < count && chars[k] == "#" {
          // Heading line; keep scanning inline from after #'s.
          lineStart = false
        } else if k < count && (chars[k] == "-" || chars[k] == "*" || chars[k] == "+"),
          k + 1 < count && (chars[k + 1] == " " || chars[k + 1] == "\t")
        {
          // Skip list bullet marker so `* item` is not treated as an italic opener.
          i = k + 2
          lineStart = false
          continue
        }
        lineStart = false
      }

      if ch == "\\" && i + 1 < count {
        if chars[i + 1] == "(",
          let closeParen = findClosingEscapedDelimiter(chars, from: i + 2, closingChar: ")")
        {
          markContent()
          i = closeParen + 2
          continue
        }
        if chars[i + 1] == "[",
          let closeBracket = findClosingEscapedDelimiter(chars, from: i + 2, closingChar: "]")
        {
          markContent()
          i = closeBracket + 2
          continue
        }
        markContent()
        i += 2
        continue
      }

      if ch == "$" && openBackticks == nil {
        if i + 1 < count && chars[i + 1] == "$" {
          if let closeDouble = findClosingDoubleDollar(chars, from: i + 2) {
            markContent()
            i = closeDouble + 2
            continue
          }
        } else if let closeSingle = findClosingSingleDollar(chars, openIndex: i) {
          markContent()
          i = closeSingle + 1
          continue
        }
      }

      if ch == "`" {
        var runLen = 0
        while i + runLen < count && chars[i + runLen] == "`" {
          runLen += 1
        }
        if let targetLen = openBackticks {
          if runLen == targetLen {
            openBackticks = nil
            backtickHasContent = false
          } else {
            backtickHasContent = true
          }
        } else {
          markContent()
          openBackticks = runLen
          backtickHasContent = false
        }
        i += runLen
        continue
      }

      if openBackticks != nil {
        if !ch.isWhitespace {
          backtickHasContent = true
        }
        i += 1
        continue
      }

      if unclosedLinkParen {
        if ch == ")" {
          unclosedLinkParen = false
        } else if ch.isWhitespace {
          unclosedLinkParen = false
        }
        i += 1
        continue
      }

      if ch == "]" && i + 1 < count && chars[i + 1] == "(" {
        unclosedLinkParen = true
        i += 2
        continue
      }

      if ch == "~" && i + 1 < count && chars[i + 1] == "~" {
        toggleMarker("~~", stack: &openStack)
        i += 2
        continue
      }

      if ch == "*" {
        var runLen = 0
        while i + runLen < count && chars[i + runLen] == "*" {
          runLen += 1
        }
        let prev: Character? = i > 0 ? chars[i - 1] : nil
        let next: Character? = (i + runLen) < count ? chars[i + runLen] : nil
        let prevIsSpace = prev?.isWhitespace ?? true
        let nextIsSpace = next?.isWhitespace ?? true

        if runLen >= 3 {
          toggleThreeOrMore("*", stack: &openStack, canOpen: !nextIsSpace, canClose: !prevIsSpace)
        } else if runLen == 2 {
          handlePairMarker("**", stack: &openStack, canOpen: !nextIsSpace, canClose: !prevIsSpace)
        } else {
          handlePairMarker("*", stack: &openStack, canOpen: !nextIsSpace, canClose: !prevIsSpace)
        }
        i += runLen
        continue
      }

      if ch == "_" {
        var runLen = 0
        while i + runLen < count && chars[i + runLen] == "_" {
          runLen += 1
        }
        let prev: Character? = i > 0 ? chars[i - 1] : nil
        let next: Character? = (i + runLen) < count ? chars[i + runLen] : nil
        let prevIsWord = prev.map(isWordChar) ?? false
        let nextIsWord = next.map(isWordChar) ?? false
        let prevIsSpace = prev?.isWhitespace ?? true
        let nextIsSpace = next?.isWhitespace ?? true

        // Avoid treating snake_case_identifiers as emphasis delimiters.
        if !(prevIsWord && nextIsWord) {
          if runLen >= 3 {
            toggleThreeOrMore(
              "_",
              stack: &openStack,
              canOpen: !nextIsSpace && !prevIsWord,
              canClose: !prevIsSpace && !nextIsWord
            )
          } else if runLen == 2 {
            handlePairMarker(
              "__",
              stack: &openStack,
              canOpen: !nextIsSpace && !prevIsWord,
              canClose: !prevIsSpace && !nextIsWord
            )
          } else {
            handlePairMarker(
              "_",
              stack: &openStack,
              canOpen: !nextIsSpace && !prevIsWord,
              canClose: !prevIsSpace && !nextIsWord
            )
          }
        } else {
          markContent()
        }
        i += runLen
        continue
      }

      if !ch.isWhitespace {
        markContent()
      }
      i += 1
    }

    var closing = ""
    if let backtickCount = openBackticks, backtickHasContent {
      closing.append(String(repeating: "`", count: backtickCount))
    }
    if unclosedLinkParen {
      closing.append(")")
    }
    for item in openStack.reversed() where item.hasContent {
      closing.append(item.marker)
    }
    return closing
  }

  private static func toggleMarker(_ marker: String, stack: inout [OpenDelimiter]) {
    if let idx = stack.lastIndex(where: { $0.marker == marker }) {
      stack.removeSubrange(idx..<stack.endIndex)
    } else {
      stack.append(OpenDelimiter(marker: marker, hasContent: false))
    }
  }

  private static func handlePairMarker(
    _ marker: String,
    stack: inout [OpenDelimiter],
    canOpen: Bool,
    canClose: Bool
  ) {
    if canClose, let idx = stack.lastIndex(where: { $0.marker == marker }) {
      stack.removeSubrange(idx..<stack.endIndex)
    } else if canOpen {
      stack.append(OpenDelimiter(marker: marker, hasContent: false))
    }
  }

  private static func toggleThreeOrMore(
    _ char: String,
    stack: inout [OpenDelimiter],
    canOpen: Bool,
    canClose: Bool
  ) {
    let triple = char + char + char
    let double = char + char
    if canClose, let idx = stack.lastIndex(where: { $0.marker == triple }) {
      stack.removeSubrange(idx..<stack.endIndex)
    } else if canClose, stack.contains(where: { $0.marker == double || $0.marker == char }) {
      if let dIdx = stack.lastIndex(where: { $0.marker == double }) {
        stack.remove(at: dIdx)
      }
      if let sIdx = stack.lastIndex(where: { $0.marker == char }) {
        stack.remove(at: sIdx)
      }
    } else if canOpen {
      stack.append(OpenDelimiter(marker: triple, hasContent: false))
    }
  }

  // MARK: - Block Parsing

  private static func parseBlocks(_ lines: [Substring]) -> [MarkdownBlock] {
    var blocks: [MarkdownBlock] = []
    var i = 0
    let count = lines.count

    while i < count {
      let line = lines[i]
      if isBlankLine(line) {
        i += 1
        continue
      }

      let indent = leadingSpaceCount(line)
      let trimmedLeading = dropIndent(line, maxSpaces: 3)

      // 1. Fenced code block (``` or ~~~)
      if indent <= 3, let fence = parseOpeningFence(trimmedLeading) {
        i += 1
        var codeLines: [String] = []
        while i < count {
          let bodyLine = lines[i]
          let bodyTrimmed = dropIndent(bodyLine, maxSpaces: 3)
          if isClosingFence(bodyTrimmed, char: fence.char, minLength: fence.length) {
            i += 1
            break
          }
          codeLines.append(String(dropIndent(bodyLine, maxSpaces: indent)))
          i += 1
        }
        let body = codeLines.joined(separator: "\n")
        if fence.language?.lowercased() == "math" {
          let trimmedMath = body.trimmingCharacters(in: .whitespacesAndNewlines)
          if !trimmedMath.isEmpty {
            blocks.append(.math(latex: trimmedMath))
          }
        } else {
          blocks.append(.code(language: fence.language, code: body))
        }
        continue
      }

      // 1b. Display math block ($$ ... $$ or \[ ... \])
      if indent <= 3, let singleMath = parseSingleLineDisplayMath(trimmedLeading) {
        blocks.append(.math(latex: singleMath))
        i += 1
        continue
      }

      if indent <= 3, let mathKind = parseMultiLineDisplayMathOpener(trimmedLeading) {
        var mathLines: [String] = []
        let firstRemainder = remainderAfterDisplayMathOpener(trimmedLeading)
        if !firstRemainder.isEmpty {
          mathLines.append(firstRemainder)
        }
        i += 1
        while i < count {
          let bodyLine = lines[i]
          let bodyTrimmed = dropIndent(bodyLine, maxSpaces: 3)
          if let beforeClose = contentBeforeDisplayMathCloser(bodyTrimmed, kind: mathKind) {
            if !beforeClose.isEmpty {
              mathLines.append(beforeClose)
            }
            i += 1
            break
          }
          mathLines.append(String(dropIndent(bodyLine, maxSpaces: indent)))
          i += 1
        }
        let latex = mathLines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        if !latex.isEmpty {
          blocks.append(.math(latex: latex))
        }
        continue
      }

      // 2. Thematic break (---, ***, ___)
      if indent <= 3, isThematicBreak(trimmedLeading) {
        blocks.append(.thematicBreak)
        i += 1
        continue
      }

      // 3. ATX Heading (# .. ######)
      if indent <= 3, let heading = parseAtxHeading(trimmedLeading) {
        let inlines = parseInlines(heading.text)
        blocks.append(.heading(level: heading.level, inlines: inlines))
        i += 1
        continue
      }

      // 4. Blockquote (>)
      if indent <= 3, trimmedLeading.first == ">" {
        var quoteLines: [Substring] = []
        while i < count {
          let qLine = lines[i]
          let qIndent = leadingSpaceCount(qLine)
          let qTrimmed = dropIndent(qLine, maxSpaces: 3)
          if qIndent <= 3, qTrimmed.first == ">" {
            quoteLines.append(stripBlockquotePrefix(qTrimmed))
            i += 1
          } else if !isBlankLine(qLine),
            let lastQuote = quoteLines.last,
            !isBlankLine(lastQuote),
            !startsNewBlock(qLine)
          {
            // Lazy continuation line inside blockquote paragraph.
            quoteLines.append(qLine.drop(while: { $0 == " " || $0 == "\t" }))
            i += 1
          } else {
            break
          }
        }
        let innerBlocks = parseBlocks(quoteLines)
        if !innerBlocks.isEmpty {
          blocks.append(.blockquote(blocks: innerBlocks))
        }
        continue
      }

      // 5. GFM Table
      if i + 1 < count,
        let tableStart = parseTableHeaderAndDelimiter(headerLine: line, delimiterLine: lines[i + 1])
      {
        i += 2
        var rows: [[[InlineRun]]] = []
        let colCount = tableStart.alignments.count
        while i < count {
          let rowLine = lines[i]
          if isBlankLine(rowLine) || !rowLine.contains("|") || startsNonTableBlock(rowLine) {
            break
          }
          let rawCells = splitTableRow(rowLine)
          var parsedRow: [[InlineRun]] = []
          parsedRow.reserveCapacity(colCount)
          for col in 0..<colCount {
            if col < rawCells.count {
              parsedRow.append(parseInlines(rawCells[col]))
            } else {
              parsedRow.append([])
            }
          }
          rows.append(parsedRow)
          i += 1
        }
        blocks.append(
          .table(
            alignments: tableStart.alignments,
            headers: tableStart.headers,
            rows: rows
          )
        )
        continue
      }

      // 6. Lists (ordered / unordered / task)
      if indent <= 3, let firstMarker = parseListMarker(line) {
        let (listBlock, nextIndex) = parseList(lines: lines, startIndex: i, initialMarker: firstMarker)
        blocks.append(listBlock)
        i = nextIndex
        continue
      }

      // 7. Paragraph / Standalone Image
      var paraLines: [Substring] = []
      while i < count {
        let pLine = lines[i]
        if isBlankLine(pLine) {
          break
        }
        if !paraLines.isEmpty {
          if startsParagraphInterruptingBlock(pLine) {
            break
          }
          if i + 1 < count,
            parseTableHeaderAndDelimiter(headerLine: pLine, delimiterLine: lines[i + 1]) != nil
          {
            break
          }
        }
        paraLines.append(pLine)
        i += 1
      }

      if let block = makeParagraphOrImageBlock(from: paraLines) {
        blocks.append(block)
      }
    }

    return blocks
  }

  // MARK: - Block Detectors

  private enum DisplayMathKind {
    case dollar
    case bracket

    var closingDelimiter: String {
      switch self {
      case .dollar: return "$$"
      case .bracket: return "\\]"
      }
    }
  }

  private static func parseSingleLineDisplayMath(_ trimmedLine: Substring) -> String? {
    let trimmed = trimmedLine.trimmingCharacters(in: .whitespaces)
    if trimmed.hasPrefix("$$") && trimmed.hasSuffix("$$") && trimmed.count > 4 {
      let inner = trimmed.dropFirst(2).dropLast(2).trimmingCharacters(in: .whitespaces)
      if !inner.isEmpty && !inner.contains("$$") {
        return inner
      }
    }
    if trimmed.hasPrefix("\\[") && trimmed.hasSuffix("\\]") && trimmed.count > 4 {
      let inner = trimmed.dropFirst(2).dropLast(2).trimmingCharacters(in: .whitespaces)
      if !inner.isEmpty && !inner.contains("\\]") {
        return inner
      }
    }
    return nil
  }

  private static func parseMultiLineDisplayMathOpener(_ trimmedLine: Substring) -> DisplayMathKind? {
    let trimmed = trimmedLine.trimmingCharacters(in: .whitespaces)
    if trimmed == "$$" {
      return .dollar
    }
    if trimmed.hasPrefix("$$") && !trimmed.dropFirst(2).contains("$$") {
      return .dollar
    }
    if trimmed == "\\[" {
      return .bracket
    }
    if trimmed.hasPrefix("\\[") && !trimmed.dropFirst(2).contains("\\]") {
      return .bracket
    }
    return nil
  }

  private static func remainderAfterDisplayMathOpener(_ trimmedLine: Substring) -> String {
    let trimmed = trimmedLine.trimmingCharacters(in: .whitespaces)
    return String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
  }

  private static func isClosingDisplayMath(_ trimmedLine: Substring, kind: DisplayMathKind) -> Bool {
    contentBeforeDisplayMathCloser(trimmedLine, kind: kind) != nil
  }

  private static func contentBeforeDisplayMathCloser(
    _ trimmedLine: Substring,
    kind: DisplayMathKind
  ) -> String? {
    let trimmed = trimmedLine.trimmingCharacters(in: .whitespaces)
    let closer = kind.closingDelimiter
    guard trimmed.hasSuffix(closer) else { return nil }
    let before = trimmed.dropLast(closer.count)
    return String(before).trimmingCharacters(in: .whitespaces)
  }

  private static func startsDisplayMathBlock(_ trimmedLine: Substring) -> Bool {
    parseSingleLineDisplayMath(trimmedLine) != nil || parseMultiLineDisplayMathOpener(trimmedLine) != nil
  }

  private struct OpeningFence {
    let char: Character
    let length: Int
    let language: String?
  }

  private static func parseOpeningFence(_ trimmedLine: Substring) -> OpeningFence? {
    guard let first = trimmedLine.first, first == "`" || first == "~" else {
      return nil
    }
    var length = 0
    var idx = trimmedLine.startIndex
    while idx < trimmedLine.endIndex && trimmedLine[idx] == first {
      length += 1
      idx = trimmedLine.index(after: idx)
    }
    guard length >= 3 else { return nil }

    let info = trimmedLine[idx...].trimmingCharacters(in: .whitespaces)
    if first == "`" && info.contains("`") {
      return nil
    }
    let lang = info.split(whereSeparator: \.isWhitespace).first.map(String.init)
    return OpeningFence(char: first, length: length, language: lang?.isEmpty == true ? nil : lang)
  }

  private static func isClosingFence(_ trimmedLine: Substring, char: Character, minLength: Int) -> Bool {
    var idx = trimmedLine.startIndex
    var len = 0
    while idx < trimmedLine.endIndex && trimmedLine[idx] == char {
      len += 1
      idx = trimmedLine.index(after: idx)
    }
    guard len >= minLength else { return false }
    return trimmedLine[idx...].allSatisfy { $0 == " " || $0 == "\t" }
  }

  private static func isThematicBreak(_ trimmedLine: Substring) -> Bool {
    let compact = trimmedLine.filter { $0 != " " && $0 != "\t" }
    guard compact.count >= 3, let first = compact.first,
      first == "-" || first == "*" || first == "_"
    else {
      return false
    }
    return compact.allSatisfy { $0 == first }
  }

  private static func parseAtxHeading(_ trimmedLine: Substring) -> (level: Int, text: String)? {
    var level = 0
    var idx = trimmedLine.startIndex
    while idx < trimmedLine.endIndex && trimmedLine[idx] == "#" {
      level += 1
      idx = trimmedLine.index(after: idx)
    }
    guard (1...6).contains(level) else { return nil }
    if idx < trimmedLine.endIndex && trimmedLine[idx] != " " && trimmedLine[idx] != "\t" {
      return nil
    }

    var content = String(trimmedLine[idx...]).trimmingCharacters(in: .whitespaces)
    // Strip optional closing sequence of `#` preceded by whitespace (CommonMark §4.2).
    if content.hasSuffix("#") {
      var end = content.endIndex
      while end > content.startIndex && content[content.index(before: end)] == "#" {
        end = content.index(before: end)
      }
      if end == content.startIndex {
        content = ""
      } else if content[content.index(before: end)].isWhitespace {
        content = String(content[..<end]).trimmingCharacters(in: .whitespaces)
      }
    }
    return (level, content)
  }

  private static func stripBlockquotePrefix(_ trimmedLine: Substring) -> Substring {
    var idx = trimmedLine.index(after: trimmedLine.startIndex)
    if idx < trimmedLine.endIndex && (trimmedLine[idx] == " " || trimmedLine[idx] == "\t") {
      idx = trimmedLine.index(after: idx)
    }
    return trimmedLine[idx...]
  }

  private static func startsParagraphInterruptingBlock(_ line: Substring) -> Bool {
    let indent = leadingSpaceCount(line)
    guard indent <= 3 else { return false }
    let trimmed = dropIndent(line, maxSpaces: 3)
    if parseOpeningFence(trimmed) != nil { return true }
    if startsDisplayMathBlock(trimmed) { return true }
    if isThematicBreak(trimmed) { return true }
    if parseAtxHeading(trimmed) != nil { return true }
    if trimmed.first == ">" { return true }
    if let marker = parseListMarker(line) {
      if !marker.contentAfterMarker.trimmingCharacters(in: .whitespaces).isEmpty {
        return true
      }
    }
    return false
  }

  private static func startsNonTableBlock(_ line: Substring) -> Bool {
    let indent = leadingSpaceCount(line)
    guard indent <= 3 else { return false }
    let trimmed = dropIndent(line, maxSpaces: 3)
    if parseOpeningFence(trimmed) != nil { return true }
    if startsDisplayMathBlock(trimmed) { return true }
    if isThematicBreak(trimmed) { return true }
    if parseAtxHeading(trimmed) != nil { return true }
    if trimmed.first == ">" { return true }
    if parseListMarker(line) != nil { return true }
    return false
  }

  private static func startsNewBlock(_ line: Substring) -> Bool {
    startsNonTableBlock(line)
  }

  // MARK: - GFM Table Parsing

  private static func parseTableHeaderAndDelimiter(
    headerLine: Substring,
    delimiterLine: Substring
  ) -> (alignments: [TableAlignment], headers: [[InlineRun]])? {
    guard headerLine.contains("|") || delimiterLine.contains("|") else {
      return nil
    }

    let delimCells = splitTableRow(delimiterLine)
    guard !delimCells.isEmpty else { return nil }

    var alignments: [TableAlignment] = []
    alignments.reserveCapacity(delimCells.count)

    for cell in delimCells {
      let trimmed = cell.trimmingCharacters(in: .whitespaces)
      guard !trimmed.isEmpty else { return nil }
      let startsColon = trimmed.hasPrefix(":")
      let endsColon = trimmed.hasSuffix(":")
      let dashStart = startsColon ? trimmed.index(after: trimmed.startIndex) : trimmed.startIndex
      let dashEnd = endsColon ? trimmed.index(before: trimmed.endIndex) : trimmed.endIndex
      guard dashStart < dashEnd else { return nil }
      let dashes = trimmed[dashStart..<dashEnd]
      guard dashes.allSatisfy({ $0 == "-" }) else { return nil }

      if startsColon && endsColon {
        alignments.append(.center)
      } else if endsColon {
        alignments.append(.trailing)
      } else {
        alignments.append(.leading)
      }
    }

    let headerCells = splitTableRow(headerLine)
    guard headerCells.count == alignments.count else { return nil }
    let headers = headerCells.map { parseInlines($0) }
    return (alignments, headers)
  }

  private static func splitTableRow(_ line: Substring) -> [String] {
    var cells: [String] = []
    var current = ""
    var backtickRun = 0
    var inCodeSpan = false
    var codeTargetLen = 0

    let chars = Array(line.trimmingCharacters(in: .whitespaces))
    var i = 0
    while i < chars.count {
      let ch = chars[i]
      if ch == "\\" && i + 1 < chars.count && chars[i + 1] == "|" {
        current.append("|")
        i += 2
        continue
      }
      if ch == "`" {
        backtickRun = 0
        while i + backtickRun < chars.count && chars[i + backtickRun] == "`" {
          backtickRun += 1
        }
        if inCodeSpan {
          if backtickRun == codeTargetLen {
            inCodeSpan = false
            codeTargetLen = 0
          }
        } else {
          inCodeSpan = true
          codeTargetLen = backtickRun
        }
        for _ in 0..<backtickRun {
          current.append("`")
        }
        i += backtickRun
        continue
      }
      if ch == "|" && !inCodeSpan {
        cells.append(current)
        current = ""
        i += 1
        continue
      }
      current.append(ch)
      i += 1
    }
    cells.append(current)

    if let first = cells.first, first.trimmingCharacters(in: .whitespaces).isEmpty {
      cells.removeFirst()
    }
    if let last = cells.last, last.trimmingCharacters(in: .whitespaces).isEmpty {
      cells.removeLast()
    }
    return cells.map { $0.trimmingCharacters(in: .whitespaces) }
  }

  // MARK: - List Parsing

  private struct ListMarker {
    let ordered: Bool
    let start: Int
    let delimiter: Character  // '-', '*', '+', '.', or ')'
    let markerIndent: Int
    let contentIndent: Int
    let contentAfterMarker: Substring
  }

  private static func parseListMarker(_ line: Substring) -> ListMarker? {
    let indent = leadingSpaceCount(line)
    let rest = dropIndent(line, maxSpaces: indent)
    guard let first = rest.first else { return nil }

    // Check thematic break first so `* * *` or `- - -` is not mistaken for a list.
    if indent <= 3 && isThematicBreak(rest) {
      return nil
    }

    if first == "-" || first == "*" || first == "+" {
      let afterChar = rest.dropFirst()
      if afterChar.isEmpty {
        return ListMarker(
          ordered: false,
          start: 1,
          delimiter: first,
          markerIndent: indent,
          contentIndent: indent + 2,
          contentAfterMarker: afterChar
        )
      }
      guard let space = afterChar.first, space == " " || space == "\t" else {
        return nil
      }
      let spaceCount = leadingSpaceCount(afterChar)
      let effectiveSpace = spaceCount > 4 ? 1 : spaceCount
      let content = dropIndent(afterChar, maxSpaces: effectiveSpace)
      return ListMarker(
        ordered: false,
        start: 1,
        delimiter: first,
        markerIndent: indent,
        contentIndent: indent + 1 + effectiveSpace,
        contentAfterMarker: content
      )
    }

    // Ordered list: 1..9 digits followed by '.' or ')'
    var digitsCount = 0
    var idx = rest.startIndex
    while idx < rest.endIndex && rest[idx].isASCII && rest[idx].isNumber && digitsCount < 9 {
      digitsCount += 1
      idx = rest.index(after: idx)
    }
    guard digitsCount > 0, idx < rest.endIndex else { return nil }
    let delim = rest[idx]
    guard delim == "." || delim == ")" else { return nil }
    guard let startNum = Int(rest[rest.startIndex..<idx]) else { return nil }

    let afterDelim = rest[rest.index(after: idx)...]
    if afterDelim.isEmpty {
      return ListMarker(
        ordered: true,
        start: startNum,
        delimiter: delim,
        markerIndent: indent,
        contentIndent: indent + digitsCount + 2,
        contentAfterMarker: afterDelim
      )
    }
    guard let space = afterDelim.first, space == " " || space == "\t" else {
      return nil
    }
    let spaceCount = leadingSpaceCount(afterDelim)
    let effectiveSpace = spaceCount > 4 ? 1 : spaceCount
    let content = dropIndent(afterDelim, maxSpaces: effectiveSpace)
    return ListMarker(
      ordered: true,
      start: startNum,
      delimiter: delim,
      markerIndent: indent,
      contentIndent: indent + digitsCount + 1 + effectiveSpace,
      contentAfterMarker: content
    )
  }

  private static func parseList(
    lines: [Substring],
    startIndex: Int,
    initialMarker: ListMarker
  ) -> (MarkdownBlock, Int) {
    var items: [ListItemNode] = []
    var i = startIndex
    var currentMarker = initialMarker

    while i < lines.count {
      var itemLines: [Substring] = []
      let (checked, firstLineContent) = extractTaskCheckbox(currentMarker.contentAfterMarker)
      itemLines.append(firstLineContent)
      i += 1

      var pendingBlanks: [Substring] = []

      while i < lines.count {
        let nextLine = lines[i]
        if isBlankLine(nextLine) {
          pendingBlanks.append("")
          i += 1
          continue
        }

        let nextIndent = leadingSpaceCount(nextLine)
        if nextIndent >= currentMarker.contentIndent {
          itemLines.append(contentsOf: pendingBlanks)
          pendingBlanks.removeAll()
          itemLines.append(dropIndent(nextLine, maxSpaces: currentMarker.contentIndent))
          i += 1
          continue
        }

        // A nested list indented more than the parent marker (e.g. 2 spaces under `- `)
        if nextIndent > currentMarker.markerIndent, parseListMarker(nextLine) != nil {
          itemLines.append(contentsOf: pendingBlanks)
          pendingBlanks.removeAll()
          itemLines.append(dropIndent(nextLine, maxSpaces: currentMarker.markerIndent + 1))
          i += 1
          continue
        }

        // Lazy continuation when no blank line intervened.
        if pendingBlanks.isEmpty,
          !startsNewBlock(nextLine),
          let lastItemLine = itemLines.last,
          !isBlankLine(lastItemLine)
        {
          itemLines.append(nextLine.drop(while: { $0 == " " || $0 == "\t" }))
          i += 1
          continue
        }

        break
      }

      let itemBlocks = parseBlocks(itemLines)
      items.append(ListItemNode(checked: checked, blocks: itemBlocks))

      // Consume blank lines only if the next line continues the exact same list.
      let scanAfterBlanks = i
      if scanAfterBlanks < lines.count,
        leadingSpaceCount(lines[scanAfterBlanks]) <= 3,
        let nextMarker = parseListMarker(lines[scanAfterBlanks]),
        nextMarker.ordered == currentMarker.ordered,
        nextMarker.delimiter == currentMarker.delimiter,
        abs(nextMarker.markerIndent - currentMarker.markerIndent) <= 1
      {
        currentMarker = nextMarker
        i = scanAfterBlanks
        continue
      }
      break
    }

    return (
      .list(ordered: initialMarker.ordered, start: initialMarker.start, items: items),
      i
    )
  }

  private static func extractTaskCheckbox(_ content: Substring) -> (checked: Bool?, remainder: Substring) {
    let trimmed = content.drop(while: { $0 == " " || $0 == "\t" })
    guard trimmed.count >= 3 else { return (nil, content) }
    let idx0 = trimmed.startIndex
    let idx1 = trimmed.index(after: idx0)
    let idx2 = trimmed.index(after: idx1)
    guard trimmed[idx0] == "[", trimmed[idx2] == "]" else {
      return (nil, content)
    }
    let stateChar = trimmed[idx1]
    guard stateChar == " " || stateChar == "x" || stateChar == "X" else {
      return (nil, content)
    }
    let afterBracket = trimmed.index(after: idx2)
    if afterBracket < trimmed.endIndex {
      guard trimmed[afterBracket] == " " || trimmed[afterBracket] == "\t" else {
        return (nil, content)
      }
      return (stateChar != " ", trimmed[trimmed.index(after: afterBracket)...])
    }
    return (stateChar != " ", trimmed[afterBracket...])
  }

  // MARK: - Paragraph & Standalone Image

  private static func makeParagraphOrImageBlock(from paraLines: [Substring]) -> MarkdownBlock? {
    guard !paraLines.isEmpty else { return nil }

    // Join lines handling CommonMark hard breaks (trailing `  ` or `\`) vs soft breaks.
    var joined = ""
    for (idx, rawLine) in paraLines.enumerated() {
      let trimmedLeft = idx == 0 ? rawLine : rawLine.drop(while: { $0 == " " || $0 == "\t" })
      if idx + 1 < paraLines.count {
        if trimmedLeft.hasSuffix("  ") {
          joined.append(String(trimmedLeft.dropLast(2)).trimmingCharacters(in: .whitespaces))
          joined.append("\n")
        } else if trimmedLeft.hasSuffix("\\") {
          joined.append(String(trimmedLeft.dropLast(1)))
          joined.append("\n")
        } else {
          joined.append(String(trimmedLeft).trimmingCharacters(in: .whitespaces))
          joined.append(" ")
        }
      } else {
        joined.append(String(trimmedLeft).trimmingCharacters(in: .whitespaces))
      }
    }

    let inlines = parseInlines(joined)
    if inlines.isEmpty {
      return nil
    }

    // Check for standalone image paragraph (`![alt](url)` with no other visible text).
    let significant = inlines.filter { run in
      run.image != nil || !run.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    if significant.count == 1, let only = significant.first, let img = only.image, only.link == nil {
      return .image(url: img.url, alt: img.alt)
    }

    return .paragraph(inlines: inlines)
  }

  // MARK: - Inline Parsing (Delimiter Stack)

  private indirect enum InlineToken {
    case text(String)
    case code(String)
    case math(String)
    case lineBreak
    case image(InlineImage)
    case link(url: String, children: [InlineToken])
    case delimiter(char: Character, count: Int, canOpen: Bool, canClose: Bool)
    case styled(bold: Bool, italic: Bool, strikethrough: Bool, children: [InlineToken])
  }

  public static func parseInlines(_ text: String) -> [InlineRun] {
    if text.isEmpty {
      return []
    }
    var tokens = tokenizeInlines(text)
    resolveEmphasis(&tokens)
    var out: [InlineRun] = []
    flattenInlineTokens(
      tokens,
      bold: false,
      italic: false,
      strikethrough: false,
      link: nil,
      into: &out
    )
    return out
  }

  private static func tokenizeInlines(_ text: String) -> [InlineToken] {
    let chars = Array(text)
    let count = chars.count
    var tokens: [InlineToken] = []
    var textBuffer = ""
    var i = 0

    func flushText() {
      if !textBuffer.isEmpty {
        tokens.append(.text(decodeHtmlEntities(textBuffer)))
        textBuffer = ""
      }
    }

    while i < count {
      let ch = chars[i]

      // 1. Hard newline preserved from paragraph line-break processing
      if ch == "\n" {
        flushText()
        tokens.append(.lineBreak)
        i += 1
        continue
      }

      // 2. Backslash escape & LaTeX `\( ... \)` / `\[ ... \]`
      if ch == "\\" && i + 1 < count {
        let next = chars[i + 1]
        if next == "(" {
          if let closeIdx = findClosingEscapedDelimiter(chars, from: i + 2, closingChar: ")") {
            let inner = String(chars[(i + 2)..<closeIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
            if !inner.isEmpty {
              flushText()
              tokens.append(.math(inner))
              i = closeIdx + 2
              continue
            }
          }
        }
        if next == "[" {
          if let closeIdx = findClosingEscapedDelimiter(chars, from: i + 2, closingChar: "]") {
            let inner = String(chars[(i + 2)..<closeIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
            if !inner.isEmpty {
              flushText()
              tokens.append(.math(inner))
              i = closeIdx + 2
              continue
            }
          }
        }
        if next == "\n" {
          flushText()
          tokens.append(.lineBreak)
          i += 2
          continue
        }
        if isAsciiPunctuation(next) {
          textBuffer.append(next)
          i += 2
          continue
        }
      }

      // 3. Inline code span (`...` or ``...``)
      if ch == "`" {
        var openLen = 0
        while i + openLen < count && chars[i + openLen] == "`" {
          openLen += 1
        }
        if let closeStart = findClosingBackticks(chars, from: i + openLen, targetLength: openLen) {
          flushText()
          var rawCode = String(chars[(i + openLen)..<closeStart])
          rawCode = rawCode.replacingOccurrences(of: "\n", with: " ")
          if rawCode.count >= 2,
            rawCode.first == " ",
            rawCode.last == " ",
            rawCode.contains(where: { $0 != " " })
          {
            rawCode.removeFirst()
            rawCode.removeLast()
          }
          tokens.append(.code(rawCode))
          i = closeStart + openLen
          continue
        } else {
          for _ in 0..<openLen {
            textBuffer.append("`")
          }
          i += openLen
          continue
        }
      }

      // 3b. Inline LaTeX (`$$...$$` or Pandoc-valid `$...$`)
      if ch == "$" {
        if i + 1 < count && chars[i + 1] == "$" {
          if let closeIdx = findClosingDoubleDollar(chars, from: i + 2) {
            let inner = String(chars[(i + 2)..<closeIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
            if !inner.isEmpty {
              flushText()
              tokens.append(.math(inner))
              i = closeIdx + 2
              continue
            }
          }
        } else if let closeIdx = findClosingSingleDollar(chars, openIndex: i) {
          let inner = String(chars[(i + 1)..<closeIdx])
          if !inner.isEmpty {
            flushText()
            tokens.append(.math(inner))
            i = closeIdx + 1
            continue
          }
        }
      }

      // 4. Inline image: ![alt](url)
      if ch == "!" && i + 1 < count && chars[i + 1] == "[" {
        if let parsed = parseBracketDestination(chars, bracketStart: i + 1) {
          flushText()
          tokens.append(.image(InlineImage(url: parsed.url, alt: decodeHtmlEntities(parsed.label))))
          i = parsed.nextIndex
          continue
        }
      }

      // 5. Inline link: [text](url)
      if ch == "[" {
        if let parsed = parseBracketDestination(chars, bracketStart: i) {
          flushText()
          var innerTokens = tokenizeInlines(parsed.label)
          resolveEmphasis(&innerTokens)
          tokens.append(.link(url: parsed.url, children: innerTokens))
          i = parsed.nextIndex
          continue
        }
      }

      // 6. Angle-bracket autolinks & inline HTML (<https://...>, <br>, <span>...</span>)
      if ch == "<" {
        if let closeAngle = findAngleClose(chars, from: i + 1) {
          let inside = String(chars[(i + 1)..<closeAngle])
          if inside.hasPrefix("http://") || inside.hasPrefix("https://") {
            flushText()
            tokens.append(.link(url: inside, children: [.text(inside)]))
            i = closeAngle + 1
            continue
          }
          if inside.hasPrefix("mailto:") {
            flushText()
            let display = String(inside.dropFirst("mailto:".count))
            tokens.append(.link(url: inside, children: [.text(display)]))
            i = closeAngle + 1
            continue
          }
          if isHtmlBreakTag(inside) {
            flushText()
            tokens.append(.lineBreak)
            i = closeAngle + 1
            continue
          }
          if isPlausibleHtmlTag(inside) {
            // Strip inline HTML tag markup cleanly like marked/markdownAst.ts.
            i = closeAngle + 1
            continue
          }
        }
      }

      // 7. Bare GFM autolinks (https://... or http://...)
      if ch == "h",
        let (url, nextIndex) = parseBareAutolink(chars, at: i)
      {
        flushText()
        tokens.append(.link(url: url, children: [.text(url)]))
        i = nextIndex
        continue
      }

      // 8. Emphasis / Strikethrough delimiters (*, _, ~)
      if ch == "*" || ch == "_" || ch == "~" {
        var runLen = 0
        while i + runLen < count && chars[i + runLen] == ch {
          runLen += 1
        }

        // Strikethrough uses exact `~~`.
        if ch == "~" && runLen != 2 {
          for _ in 0..<runLen {
            textBuffer.append(ch)
          }
          i += runLen
          continue
        }

        let before: Character? = i > 0 ? chars[i - 1] : nil
        let after: Character? = (i + runLen) < count ? chars[i + runLen] : nil
        let (canOpen, canClose) = flankingFlags(char: ch, before: before, after: after)

        if canOpen || canClose {
          flushText()
          tokens.append(.delimiter(char: ch, count: runLen, canOpen: canOpen, canClose: canClose))
        } else {
          for _ in 0..<runLen {
            textBuffer.append(ch)
          }
        }
        i += runLen
        continue
      }

      textBuffer.append(ch)
      i += 1
    }

    flushText()
    return tokens
  }

  private static func resolveEmphasis(_ tokens: inout [InlineToken]) {
    var closerIndex = 0
    while closerIndex < tokens.count {
      guard
        case .delimiter(let closeChar, let closeCount, let closeCanOpen, let closeCanClose) = tokens[
          closerIndex],
        closeCanClose, closeCount > 0
      else {
        closerIndex += 1
        continue
      }

      // Find nearest matching opener to the left.
      var openerIndex: Int?
      var scan = closerIndex - 1
      while scan >= 0 {
        if case .delimiter(let openChar, let openCount, let openCanOpen, let openCanClose) = tokens[scan],
          openChar == closeChar, openCanOpen, openCount > 0
        {
          // CommonMark "rule of 3" for emphasis delimiters.
          if openCanClose || closeCanOpen,
            (openCount + closeCount) % 3 == 0,
            !(openCount % 3 == 0 && closeCount % 3 == 0)
          {
            scan -= 1
            continue
          }
          openerIndex = scan
          break
        }
        scan -= 1
      }

      guard let openIdx = openerIndex,
        case .delimiter(let openChar, let openCount, let openCanOpen, let openCanClose) = tokens[openIdx]
      else {
        closerIndex += 1
        continue
      }

      let useCount: Int
      if closeChar == "~" {
        useCount = 2
      } else {
        useCount = (openCount >= 2 && closeCount >= 2) ? 2 : 1
      }

      let innerRange = (openIdx + 1)..<closerIndex
      let innerTokens = Array(tokens[innerRange])
      let wrapped: InlineToken
      if closeChar == "~" {
        wrapped = .styled(bold: false, italic: false, strikethrough: true, children: innerTokens)
      } else if useCount == 2 {
        wrapped = .styled(bold: true, italic: false, strikethrough: false, children: innerTokens)
      } else {
        wrapped = .styled(bold: false, italic: true, strikethrough: false, children: innerTokens)
      }

      let remainingOpen = openCount - useCount
      let remainingClose = closeCount - useCount

      var replacement: [InlineToken] = []
      if remainingOpen > 0 {
        replacement.append(
          .delimiter(char: openChar, count: remainingOpen, canOpen: openCanOpen, canClose: openCanClose))
      }
      replacement.append(wrapped)
      if remainingClose > 0 {
        replacement.append(
          .delimiter(char: closeChar, count: remainingClose, canOpen: closeCanOpen, canClose: closeCanClose))
      }

      tokens.replaceSubrange(openIdx...closerIndex, with: replacement)
      // Re-check at the position of the wrapped/remaining closer.
      closerIndex = openIdx + (remainingOpen > 0 ? 1 : 0) + 1
      if remainingClose > 0 {
        closerIndex -= 1
      }
    }

    // Convert any unmatched delimiters back to literal text.
    for idx in tokens.indices {
      if case .delimiter(let ch, let cnt, _, _) = tokens[idx] {
        tokens[idx] = .text(String(repeating: ch, count: cnt))
      }
    }
  }

  private static func flattenInlineTokens(
    _ tokens: [InlineToken],
    bold: Bool,
    italic: Bool,
    strikethrough: Bool,
    link: String?,
    into out: inout [InlineRun]
  ) {
    for token in tokens {
      switch token {
      case .text(let str):
        appendInlineRun(
          InlineRun(
            text: str,
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: false,
            link: link,
            image: nil
          ),
          into: &out
        )
      case .code(let codeText):
        appendInlineRun(
          InlineRun(
            text: codeText,
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: true,
            link: link,
            image: nil
          ),
          into: &out
        )
      case .math(let latex):
        out.append(
          InlineRun(
            text: latex,
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: false,
            math: true,
            link: link,
            image: nil
          )
        )
      case .lineBreak:
        appendInlineRun(
          InlineRun(
            text: "\n",
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: false,
            link: link,
            image: nil
          ),
          into: &out
        )
      case .image(let img):
        out.append(
          InlineRun(
            text: img.alt,
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: false,
            link: link,
            image: img
          )
        )
      case .link(let url, let children):
        let resolvedLink = url.isEmpty ? link : url
        flattenInlineTokens(
          children,
          bold: bold,
          italic: italic,
          strikethrough: strikethrough,
          link: resolvedLink,
          into: &out
        )
      case .styled(let b, let it, let st, let children):
        flattenInlineTokens(
          children,
          bold: bold || b,
          italic: italic || it,
          strikethrough: strikethrough || st,
          link: link,
          into: &out
        )
      case .delimiter(let ch, let cnt, _, _):
        appendInlineRun(
          InlineRun(
            text: String(repeating: ch, count: cnt),
            bold: bold,
            italic: italic,
            strikethrough: strikethrough,
            code: false,
            link: link,
            image: nil
          ),
          into: &out
        )
      }
    }
  }

  private static func appendInlineRun(_ run: InlineRun, into out: inout [InlineRun]) {
    guard !run.text.isEmpty else { return }
    if var last = out.last,
      last.image == nil,
      run.image == nil,
      !last.math,
      !run.math,
      last.bold == run.bold,
      last.italic == run.italic,
      last.strikethrough == run.strikethrough,
      last.code == run.code,
      last.link == run.link
    {
      last.text.append(run.text)
      out[out.count - 1] = last
      return
    }
    out.append(run)
  }

  // MARK: - Inline Scanning Primitives

  private static func isEscapedChar(_ chars: [Character], at index: Int) -> Bool {
    var backslashes = 0
    var scan = index - 1
    while scan >= 0 && chars[scan] == "\\" {
      backslashes += 1
      scan -= 1
    }
    return backslashes % 2 == 1
  }

  private static func findClosingEscapedDelimiter(
    _ chars: [Character],
    from start: Int,
    closingChar: Character
  ) -> Int? {
    var i = start
    while i + 1 < chars.count {
      if chars[i] == "\\" && chars[i + 1] == closingChar && !isEscapedChar(chars, at: i) {
        return i
      }
      if chars[i] == "`" {
        var runLen = 0
        while i + runLen < chars.count && chars[i + runLen] == "`" {
          runLen += 1
        }
        if let close = findClosingBackticks(chars, from: i + runLen, targetLength: runLen) {
          i = close + runLen
          continue
        }
        i += runLen
        continue
      }
      i += 1
    }
    return nil
  }

  private static func findClosingDoubleDollar(_ chars: [Character], from start: Int) -> Int? {
    var i = start
    while i + 1 < chars.count {
      if chars[i] == "$" && chars[i + 1] == "$" && !isEscapedChar(chars, at: i) {
        return i
      }
      i += 1
    }
    return nil
  }

  private static func findClosingSingleDollar(_ chars: [Character], openIndex: Int) -> Int? {
    guard openIndex + 1 < chars.count else { return nil }
    let afterOpen = chars[openIndex + 1]
    if afterOpen == "$" || afterOpen.isWhitespace {
      return nil
    }
    var i = openIndex + 1
    while i < chars.count {
      let ch = chars[i]
      if ch == "\\" && i + 1 < chars.count {
        i += 2
        continue
      }
      if ch == "\n" {
        return nil
      }
      if ch == "`" {
        var runLen = 0
        while i + runLen < chars.count && chars[i + runLen] == "`" {
          runLen += 1
        }
        guard let close = findClosingBackticks(chars, from: i + runLen, targetLength: runLen) else {
          return nil
        }
        i = close + runLen
        continue
      }
      if ch == "$" {
        if i + 1 < chars.count && chars[i + 1] == "$" {
          return nil
        }
        let prev = chars[i - 1]
        let next: Character? = i + 1 < chars.count ? chars[i + 1] : nil
        let nextIsDigit = next.map { $0.isASCII && $0.isNumber } ?? false
        if !prev.isWhitespace && !nextIsDigit && !isEscapedChar(chars, at: i) {
          return i
        }
      }
      i += 1
    }
    return nil
  }

  private static func findClosingBackticks(_ chars: [Character], from start: Int, targetLength: Int) -> Int? {
    var i = start
    while i < chars.count {
      if chars[i] == "`" {
        var runLen = 0
        while i + runLen < chars.count && chars[i + runLen] == "`" {
          runLen += 1
        }
        if runLen == targetLength {
          return i
        }
        i += runLen
      } else {
        i += 1
      }
    }
    return nil
  }

  private static func parseBracketDestination(
    _ chars: [Character],
    bracketStart: Int
  ) -> (label: String, url: String, nextIndex: Int)? {
    guard bracketStart < chars.count, chars[bracketStart] == "[" else { return nil }
    var depth = 1
    var i = bracketStart + 1
    while i < chars.count && depth > 0 {
      if chars[i] == "\\" && i + 1 < chars.count {
        i += 2
        continue
      }
      if chars[i] == "`" {
        var bt = 0
        while i + bt < chars.count && chars[i + bt] == "`" {
          bt += 1
        }
        if let close = findClosingBackticks(chars, from: i + bt, targetLength: bt) {
          i = close + bt
          continue
        }
        i += bt
        continue
      }
      if chars[i] == "[" {
        depth += 1
      } else if chars[i] == "]" {
        depth -= 1
        if depth == 0 {
          break
        }
      }
      i += 1
    }
    guard depth == 0 else { return nil }
    let label = String(chars[(bracketStart + 1)..<i])

    let parenStart = i + 1
    guard parenStart < chars.count, chars[parenStart] == "(" else { return nil }

    // Parse destination inside (...), allowing balanced parens and optional "title".
    var pDepth = 1
    var j = parenStart + 1
    var inQuotes: Character?
    while j < chars.count && pDepth > 0 {
      let c = chars[j]
      if c == "\\" && j + 1 < chars.count {
        j += 2
        continue
      }
      if let quote = inQuotes {
        if c == quote {
          inQuotes = nil
        }
        j += 1
        continue
      }
      if c == "\"" || c == "'" {
        inQuotes = c
        j += 1
        continue
      }
      if c == "(" {
        pDepth += 1
      } else if c == ")" {
        pDepth -= 1
        if pDepth == 0 {
          break
        }
      }
      j += 1
    }
    guard pDepth == 0 else { return nil }

    let rawInside = String(chars[(parenStart + 1)..<j]).trimmingCharacters(in: .whitespaces)
    let url = extractLinkDestination(rawInside)
    return (label, url, j + 1)
  }

  private static func extractLinkDestination(_ raw: String) -> String {
    if raw.hasPrefix("<"), let close = raw.firstIndex(of: ">") {
      return String(raw[raw.index(after: raw.startIndex)..<close]).trimmingCharacters(in: .whitespaces)
    }
    // Strip trailing optional title (`url "title"` or `url 'title'`)
    if let spaceIdx = raw.firstIndex(where: { $0 == " " || $0 == "\t" }) {
      return String(raw[..<spaceIdx])
    }
    return raw
  }

  private static func findAngleClose(_ chars: [Character], from start: Int) -> Int? {
    var i = start
    while i < chars.count {
      if chars[i] == "\n" || chars[i] == "<" {
        return nil
      }
      if chars[i] == ">" {
        return i
      }
      i += 1
    }
    return nil
  }

  private static func isHtmlBreakTag(_ inside: String) -> Bool {
    let lower = inside.trimmingCharacters(in: .whitespaces).lowercased()
    return lower == "br" || lower == "br/" || lower == "br /"
  }

  private static func isPlausibleHtmlTag(_ inside: String) -> Bool {
    guard let first = inside.first else { return false }
    if first == "/" {
      guard inside.count >= 2 else { return false }
      let second = inside[inside.index(after: inside.startIndex)]
      return second.isASCII && second.isLetter
    }
    if inside.hasPrefix("!--") && inside.hasSuffix("--") {
      return true
    }
    return first.isASCII && first.isLetter
  }

  private static func parseBareAutolink(_ chars: [Character], at index: Int) -> (String, Int)? {
    if index > 0 {
      let prev = chars[index - 1]
      if prev.isLetter || prev.isNumber || prev == "/" || prev == "(" || prev == "[" {
        return nil
      }
    }
    let remaining = chars.count - index
    let isHttps = remaining >= 8 && String(chars[index..<(index + 8)]) == "https://"
    let isHttp = !isHttps && remaining >= 7 && String(chars[index..<(index + 7)]) == "http://"
    guard isHttps || isHttp else { return nil }

    var end = index + (isHttps ? 8 : 7)
    while end < chars.count && !chars[end].isWhitespace && chars[end] != "<" && chars[end] != ">" {
      end += 1
    }
    var urlChars = Array(chars[index..<end])
    // Trim trailing punctuation commonly attached in prose.
    while let last = urlChars.last,
      last == "." || last == "," || last == ";" || last == ":" || last == "!" || last == "?" || last == "'"
        || last == "\""
    {
      urlChars.removeLast()
      end -= 1
    }
    while urlChars.last == ")" {
      let opens = urlChars.filter { $0 == "(" }.count
      let closes = urlChars.filter { $0 == ")" }.count
      if closes > opens {
        urlChars.removeLast()
        end -= 1
      } else {
        break
      }
    }
    let url = String(urlChars)
    guard url.count > (isHttps ? 8 : 7) else { return nil }
    return (url, end)
  }

  private static func flankingFlags(
    char: Character,
    before: Character?,
    after: Character?
  ) -> (canOpen: Bool, canClose: Bool) {
    let beforeSpace = before.map(\.isWhitespace) ?? true
    let afterSpace = after.map(\.isWhitespace) ?? true
    let beforePunct = before.map(isPunctuationChar) ?? false
    let afterPunct = after.map(isPunctuationChar) ?? false

    let leftFlanking = !afterSpace && (!afterPunct || beforeSpace || beforePunct)
    let rightFlanking = !beforeSpace && (!beforePunct || afterSpace || afterPunct)

    if char == "_" {
      let canOpen = leftFlanking && (!rightFlanking || beforePunct)
      let canClose = rightFlanking && (!leftFlanking || afterPunct)
      return (canOpen, canClose)
    }
    return (leftFlanking, rightFlanking)
  }

  // MARK: - Entity & Character Utilities

  private static let namedEntities: [String: Character] = [
    "amp": "&",
    "lt": "<",
    "gt": ">",
    "quot": "\"",
    "apos": "'",
    "nbsp": "\u{00A0}"
  ]

  private static func decodeSingleEntity(_ entity: Substring) -> Character? {
    if entity.hasPrefix("#x") || entity.hasPrefix("#X") {
      let hex = entity.dropFirst(2)
      guard !hex.isEmpty, let code = UInt32(hex, radix: 16), let scalar = UnicodeScalar(code) else {
        return nil
      }
      return Character(scalar)
    }
    if entity.hasPrefix("#") {
      let dec = entity.dropFirst(1)
      guard !dec.isEmpty, let code = UInt32(dec, radix: 10), let scalar = UnicodeScalar(code) else {
        return nil
      }
      return Character(scalar)
    }
    return namedEntities[String(entity)]
  }

  private static func normalizeNewlines(_ input: String) -> String {
    if !input.contains("\r") {
      return input
    }
    return
      input
      .replacingOccurrences(of: "\r\n", with: "\n")
      .replacingOccurrences(of: "\r", with: "\n")
  }

  private static func splitLines(_ input: String) -> [Substring] {
    input.split(separator: "\n", omittingEmptySubsequences: false)
  }

  private static func isBlankLine(_ line: Substring) -> Bool {
    line.allSatisfy { $0 == " " || $0 == "\t" }
  }

  private static func leadingSpaceCount(_ line: Substring) -> Int {
    var count = 0
    for ch in line {
      if ch == " " {
        count += 1
      } else if ch == "\t" {
        count += 4
      } else {
        break
      }
    }
    return count
  }

  private static func dropIndent(_ line: Substring, maxSpaces: Int) -> Substring {
    var remaining = maxSpaces
    var idx = line.startIndex
    while idx < line.endIndex && remaining > 0 {
      let ch = line[idx]
      if ch == " " {
        remaining -= 1
        idx = line.index(after: idx)
      } else if ch == "\t" {
        if remaining >= 4 {
          remaining -= 4
          idx = line.index(after: idx)
        } else {
          break
        }
      } else {
        break
      }
    }
    return line[idx...]
  }

  private static func isWordChar(_ ch: Character) -> Bool {
    ch.isLetter || ch.isNumber
  }

  private static func isPunctuationChar(_ ch: Character) -> Bool {
    isAsciiPunctuation(ch) || ch.isPunctuation
  }

  private static func isAsciiPunctuation(_ ch: Character) -> Bool {
    switch ch {
    case "!", "\"", "#", "$", "%", "&", "'", "(", ")", "*", "+", ",", "-", ".", "/",
      ":", ";", "<", "=", ">", "?", "@", "[", "\\", "]", "^", "_", "`", "{", "|", "}", "~":
      return true
    default:
      return false
    }
  }
}
