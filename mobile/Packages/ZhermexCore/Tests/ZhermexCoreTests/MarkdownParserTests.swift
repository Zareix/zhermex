import Foundation
import Testing
import ZhermexCore

@Suite("MarkdownParser")
struct MarkdownParserTests {

  @Test("Parses ATX headings levels 1 through 6 and strips trailing hashes")
  func atxHeadings() {
    let md = """
      # Heading 1
      ## Heading **2** ##
      ###### Heading 6
      """
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 3)

    #expect(blocks[0] == .heading(level: 1, inlines: [InlineRun(text: "Heading 1")]))
    #expect(
      blocks[1]
        == .heading(
          level: 2,
          inlines: [
            InlineRun(text: "Heading "),
            InlineRun(text: "2", bold: true)
          ]
        )
    )
    #expect(blocks[2] == .heading(level: 6, inlines: [InlineRun(text: "Heading 6")]))
  }

  @Test("Parses rich inline formatting (bold, italic, bold-italic, strikethrough, code, links)")
  func richInlineFormatting() {
    let md =
      "Hello **bold**, *italic*, ***both***, ~~strike~~, `a < b && c > d`, and [Zhermex](https://example.com)."
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 1)

    guard case .paragraph(let runs) = blocks[0] else {
      Issue.record("Expected paragraph block, got \(blocks[0])")
      return
    }

    #expect(runs.first(where: { $0.text == "bold" })?.bold == true)
    #expect(runs.first(where: { $0.text == "italic" })?.italic == true)

    let both = runs.first(where: { $0.text == "both" })
    #expect(both?.bold == true)
    #expect(both?.italic == true)

    #expect(runs.first(where: { $0.text == "strike" })?.strikethrough == true)

    let codeRun = runs.first(where: { $0.code })
    #expect(codeRun?.text == "a < b && c > d")

    let linkRun = runs.first(where: { $0.link == "https://example.com" })
    #expect(linkRun?.text == "Zhermex")
  }

  @Test("Preserves snake_case identifiers, escaped characters, and autolinks")
  func escapesAutolinksAndSnakeCase() {
    let md = #"Use my_snake_case, \*literal\*, and visit https://zhermex.dev/docs."#
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 1)

    guard case .paragraph(let runs) = blocks[0] else {
      Issue.record("Expected paragraph block")
      return
    }

    #expect(runs.contains(where: { $0.text.contains("my_snake_case") && !$0.italic }))
    #expect(runs.contains(where: { $0.text.contains("*literal*") && !$0.italic }))
    #expect(
      runs.contains(where: { $0.link == "https://zhermex.dev/docs" && $0.text == "https://zhermex.dev/docs" })
    )
  }

  @Test("Parses standalone and inline images")
  func images() {
    let standalone = MarkdownParser.parse("![Architecture](https://example.com/arch.png)")
    #expect(standalone == [.image(url: "https://example.com/arch.png", alt: "Architecture")])

    let inline = MarkdownParser.parse("See ![icon](https://example.com/icon.png) here.")
    #expect(inline.count == 1)
    guard case .paragraph(let runs) = inline[0] else {
      Issue.record("Expected paragraph block for inline image")
      return
    }
    #expect(
      runs.contains(where: { $0.image == InlineImage(url: "https://example.com/icon.png", alt: "icon") }))
  }

  @Test("Parses fenced code blocks with backticks and tildes")
  func fencedCodeBlocks() {
    let md = """
      ```swift
      let x = 42
      ```

      ~~~
      plain block
      ~~~
      """
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 2)
    #expect(blocks[0] == .code(language: "swift", code: "let x = 42"))
    #expect(blocks[1] == .code(language: nil, code: "plain block"))
  }

  @Test("Self-heals incomplete streaming markdown delimiters and fences")
  func streamingSelfHealing() {
    let partialInline = "Intro paragraph.\n\nStreaming **bold and `inline"
    let inlineBlocks = MarkdownParser.parse(partialInline, streaming: true)
    #expect(inlineBlocks.count == 2)
    if case .paragraph(let runs) = inlineBlocks[1] {
      #expect(runs.contains(where: { $0.bold }))
      #expect(runs.contains(where: { $0.code }))
    } else {
      Issue.record("Expected second block to be a paragraph")
    }

    let partialCode = "Before\n\n```rust\nfn main() {\n  println!(\"hi\");"
    let codeBlocks = MarkdownParser.parse(partialCode, streaming: true)
    #expect(codeBlocks.count == 2)
    #expect(codeBlocks[1] == .code(language: "rust", code: "fn main() {\n  println!(\"hi\");"))

    let partialStrike = MarkdownParser.preprocessStreaming("Check ~~delet")
    #expect(partialStrike == "Check ~~delet~~")

    let partialUnder = MarkdownParser.preprocessStreaming("Check __strong")
    #expect(partialUnder == "Check __strong__")

    let snake = MarkdownParser.preprocessStreaming("keep_snake_case")
    #expect(snake == "keep_snake_case")
  }

  @Test("Parses GFM tables with alignments, inline formatting, and coded pipes")
  func gfmTables() {
    let md = """
      | Name | Role | Score |
      |:-----|:----:|------:|
      | Alice | **Admin** | `99` |
      | Bob | *User* | [profile](https://example.com/bob) |
      | `a | b` | `plain` | 100 |
      """

    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 1)
    guard case .table(let alignments, let headers, let rows) = blocks[0] else {
      Issue.record("Expected table block")
      return
    }

    #expect(alignments == [.leading, .center, .trailing])
    #expect(headers.count == 3)
    #expect(rows.count == 3)
    #expect(rows[0][1].first?.bold == true)
    #expect(rows[0][2].first?.code == true)
    #expect(rows[1][2].first?.link == "https://example.com/bob")
    #expect(rows[2][0].first?.text == "a | b")
    #expect(rows[2][0].first?.code == true)
  }

  @Test("Parses nested lists, ordered start numbers, task checkboxes, blockquotes, and thematic breaks")
  func listsBlockquotesAndThematicBreaks() {
    let md = """
      - [x] Completed task
      - [ ] Pending task
        - Nested bullet
          3. Deep ordered

      > Level 1 quote
      > > Level 2 **nested** quote

      ---
      """

    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 3)

    guard case .list(let ordered, let start, let items) = blocks[0] else {
      Issue.record("Expected list block")
      return
    }
    #expect(!ordered)
    #expect(start == 1)
    #expect(items.count == 2)
    #expect(items[0].checked == true)
    #expect(items[1].checked == false)

    let nestedList = items[1].blocks.first(where: {
      if case .list = $0 { return true }
      return false
    })
    guard case .list(let nestedOrdered, _, let nestedItems)? = nestedList else {
      Issue.record("Expected nested bullet list")
      return
    }
    #expect(!nestedOrdered)

    let deepOrdered = nestedItems[0].blocks.first(where: {
      if case .list = $0 { return true }
      return false
    })
    guard case .list(let isDeepOrdered, let deepStart, _)? = deepOrdered else {
      Issue.record("Expected deep ordered list")
      return
    }
    #expect(isDeepOrdered)
    #expect(deepStart == 3)

    guard case .blockquote(let quoteBlocks) = blocks[1] else {
      Issue.record("Expected blockquote block")
      return
    }
    #expect(
      quoteBlocks.contains(where: {
        if case .blockquote = $0 { return true }
        return false
      }))

    #expect(blocks[2] == .thematicBreak)
  }

  @Test("Decodes named and numeric HTML entities")
  func htmlEntityDecoding() {
    let decoded = MarkdownParser.decodeHtmlEntities(
      "a &lt; b &amp;&amp; c &gt; d &quot;ok&quot; &#39;x&#39; &#x2713;"
    )
    #expect(decoded == "a < b && c > d \"ok\" 'x' ✓")
  }

  @Test("Parses display LaTeX blocks ($$, \\[...\\], and math fences)")
  func displayLatexBlocks() {
    let md = """
      $$E = mc^2$$

      $$
      \\int_0^1 x^2 \\, dx = \\frac{1}{3}
      $$

      \\[
      \\sum_{i=1}^n i = \\frac{n(n+1)}{2}
      \\]

      ```math
      a^2 + b^2 = c^2
      ```
      """
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 4)
    #expect(blocks[0] == .math(latex: "E = mc^2"))
    #expect(blocks[1] == .math(latex: "\\int_0^1 x^2 \\, dx = \\frac{1}{3}"))
    #expect(blocks[2] == .math(latex: "\\sum_{i=1}^n i = \\frac{n(n+1)}{2}"))
    #expect(blocks[3] == .math(latex: "a^2 + b^2 = c^2"))
  }

  @Test("Parses inline LaTeX delimiters while leaving currency and code untouched")
  func inlineLatexAndCurrency() {
    let md =
      "Energy $E = mc^2$, angle \\(\\theta_1 + \\theta_2\\), cost $5 and $10, range $10-$20, code `$x$`."
    let blocks = MarkdownParser.parse(md)
    #expect(blocks.count == 1)

    guard case .paragraph(let runs) = blocks[0] else {
      Issue.record("Expected paragraph block, got \(blocks[0])")
      return
    }

    let mathRuns = runs.filter(\.math)
    #expect(mathRuns.map(\.text) == ["E = mc^2", "\\theta_1 + \\theta_2"])

    let nonMathText = runs.filter { !$0.math && !$0.code }.map(\.text).joined()
    #expect(nonMathText.contains("$5 and $10"))
    #expect(nonMathText.contains("$10-$20"))

    let codeRun = runs.first(where: { $0.code })
    #expect(codeRun?.text == "$x$")
  }

  @Test("Detects unclosed code fences and math blocks during streaming")
  func streamingFenceAndMathDetection() {
    let openMermaid = "```mermaid\ngraph TD\n  A --> B"
    #expect(MarkdownParser.hasUnclosedFence(openMermaid))
    #expect(!MarkdownParser.hasUnclosedFence(openMermaid + "\n```"))

    let openMath = "$$\n\\frac{a}{b}"
    #expect(MarkdownParser.hasUnclosedMathBlock(openMath))
    #expect(!MarkdownParser.hasUnclosedMathBlock(openMath + "\n$$"))

    let parsedOpenMath = MarkdownParser.parse(openMath, streaming: true)
    #expect(parsedOpenMath == [.math(latex: "\\frac{a}{b}")])

    let inlineMathUnderscore = MarkdownParser.preprocessStreaming("Compute $x_1 + x_2$ now")
    #expect(inlineMathUnderscore == "Compute $x_1 + x_2$ now")
  }
}

@Suite("SyntaxHighlighter")
struct SyntaxHighlighterTests {

  @Test("Exposes all 12 semantic token categories")
  func tokenCategories() {
    #expect(SyntaxTokenKind.allCases.count == 12)
    let rawValues = Set(SyntaxTokenKind.allCases.map(\.rawValue))
    #expect(
      rawValues == [
        "plain", "comment", "keyword", "string", "number", "function",
        "type", "operator", "punctuation", "property", "inserted", "deleted"
      ]
    )
  }

  @Test("Normalizes common language aliases")
  func languageAliases() {
    #expect(SyntaxHighlighter.normalizeLanguage("ts") == "typescript")
    #expect(SyntaxHighlighter.normalizeLanguage("tsx") == "tsx")
    #expect(SyntaxHighlighter.normalizeLanguage("js") == "javascript")
    #expect(SyntaxHighlighter.normalizeLanguage("RS") == "rust")
    #expect(SyntaxHighlighter.normalizeLanguage("py") == "python")
    #expect(SyntaxHighlighter.normalizeLanguage("sh") == "bash")
    #expect(SyntaxHighlighter.normalizeLanguage("zsh") == "bash")
    #expect(SyntaxHighlighter.normalizeLanguage("yml") == "yaml")
    #expect(SyntaxHighlighter.normalizeLanguage("md") == "markdown")
    #expect(SyntaxHighlighter.normalizeLanguage("rb") == "ruby")
    #expect(SyntaxHighlighter.normalizeLanguage("cs") == "csharp")
    #expect(SyntaxHighlighter.normalizeLanguage("   ") == nil)
    #expect(SyntaxHighlighter.normalizeLanguage(nil) == nil)
  }

  @Test("Highlights Swift code preserving exact text")
  func swiftHighlighting() {
    let code = """
      // Swift greeting
      struct Greeter: Sendable {
          let count = 42
          func greet(name: String) -> String {
              return "Hello, \\(name)"
          }
      }
      """
    let tokens = SyntaxHighlighter.highlight(code, language: "swift")
    #expect(tokens.map(\.text).joined() == code)
    #expect(tokens.contains(where: { $0.kind == .comment && $0.text.contains("Swift greeting") }))
    #expect(tokens.contains(where: { $0.kind == .keyword && $0.text == "struct" }))
    #expect(tokens.contains(where: { $0.kind == .type && $0.text == "Greeter" }))
    #expect(tokens.contains(where: { $0.kind == .number && $0.text == "42" }))
    #expect(tokens.contains(where: { $0.kind == .function && $0.text == "greet" }))
    #expect(tokens.contains(where: { $0.kind == .string }))
  }

  @Test("Highlights Rust code including macros and lifetimes without misclassifying lifetimes as strings")
  func rustHighlighting() {
    let code = """
      // greeting
      fn parse<'a>(input: &'a str) -> usize {
          let n = 0x2A;
          println!("hi");
          n
      }
      """
    let tokens = SyntaxHighlighter.highlight(code, language: "rs")
    #expect(tokens.map(\.text).joined() == code)
    #expect(tokens.contains(where: { $0.kind == .comment }))
    #expect(tokens.contains(where: { $0.kind == .keyword && $0.text == "fn" }))
    #expect(tokens.contains(where: { $0.kind == .type && $0.text == "'a" }))
    #expect(tokens.contains(where: { $0.kind == .function && $0.text == "println!" }))
    #expect(tokens.contains(where: { $0.kind == .number && $0.text == "0x2A" }))
    #expect(tokens.contains(where: { $0.kind == .string && $0.text == "\"hi\"" }))
  }

  @Test("Highlights TypeScript, Python, JSON, and Diff")
  func multiLanguageHighlighting() {
    let ts = "export async function fetchUser(id: number): Promise<string> { return 'ok'; }"
    let tsTokens = SyntaxHighlighter.highlight(ts, language: "ts")
    #expect(tsTokens.map(\.text).joined() == ts)
    #expect(tsTokens.contains(where: { $0.kind == .keyword && $0.text == "export" }))
    #expect(tsTokens.contains(where: { $0.kind == .function && $0.text == "fetchUser" }))
    #expect(tsTokens.contains(where: { $0.kind == .string && $0.text == "'ok'" }))

    let py = "# comment\ndef solve(x):\n    return True if x > 10 else None"
    let pyTokens = SyntaxHighlighter.highlight(py, language: "py")
    #expect(pyTokens.map(\.text).joined() == py)
    #expect(pyTokens.contains(where: { $0.kind == .comment }))
    #expect(pyTokens.contains(where: { $0.kind == .keyword && $0.text == "def" }))
    #expect(pyTokens.contains(where: { $0.kind == .number && $0.text == "True" }))

    let json = #"{"name": "zhermex", "version": 2, "active": true}"#
    let jsonTokens = SyntaxHighlighter.highlight(json, language: "json")
    #expect(jsonTokens.map(\.text).joined() == json)
    #expect(jsonTokens.contains(where: { $0.kind == .property && $0.text == "\"name\"" }))
    #expect(jsonTokens.contains(where: { $0.kind == .string && $0.text == "\"zhermex\"" }))
    #expect(jsonTokens.contains(where: { $0.kind == .number && $0.text == "2" }))

    let diff = """
      --- a/file.swift
      +++ b/file.swift
      @@ -1,2 +1,2 @@
      -let old = 1
      +let new = 2
      """
    let diffTokens = SyntaxHighlighter.highlight(diff, language: "diff")
    #expect(diffTokens.map(\.text).joined() == diff)
    #expect(diffTokens.contains(where: { $0.kind == .comment && $0.text.hasPrefix("---") }))
    #expect(diffTokens.contains(where: { $0.kind == .keyword && $0.text.hasPrefix("@@") }))
    #expect(diffTokens.contains(where: { $0.kind == .deleted && $0.text == "-let old = 1" }))
    #expect(diffTokens.contains(where: { $0.kind == .inserted && $0.text == "+let new = 2" }))
  }

  @Test("Falls back to plain token for unknown languages and oversized code blocks")
  func fallbackAndSizeCap() {
    let sample = "hello world"
    #expect(
      SyntaxHighlighter.highlight(sample, language: "unknownlang")
        == [SyntaxToken(text: sample, kind: .plain)]
    )

    let huge = String(repeating: "let x = 1\n", count: 2_000)
    #expect(huge.count > SyntaxHighlighter.maxHighlightCharacters)
    #expect(
      SyntaxHighlighter.highlight(huge, language: "swift")
        == [SyntaxToken(text: huge, kind: .plain)]
    )
  }
}
