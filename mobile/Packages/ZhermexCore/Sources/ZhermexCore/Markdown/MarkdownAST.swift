import Foundation

/// Horizontal column alignment for a GitHub-Flavored Markdown table column.
public enum TableAlignment: Sendable, Equatable {
    case leading
    case center
    case trailing
}

/// An inline image embedded inside a run of rich text.
public struct InlineImage: Sendable, Equatable {
    public let url: String
    public let alt: String

    public init(url: String, alt: String = "") {
        self.url = url
        self.alt = alt
    }
}

/// A styled span of inline Markdown content.
public struct InlineRun: Sendable, Equatable {
    public var text: String
    public var bold: Bool
    public var italic: Bool
    public var strikethrough: Bool
    public var code: Bool
    public var link: String?
    public var image: InlineImage?

    public init(
        text: String,
        bold: Bool = false,
        italic: Bool = false,
        strikethrough: Bool = false,
        code: Bool = false,
        link: String? = nil,
        image: InlineImage? = nil
    ) {
        self.text = text
        self.bold = bold
        self.italic = italic
        self.strikethrough = strikethrough
        self.code = code
        self.link = link
        self.image = image
    }
}

/// A single item inside an ordered, unordered, or task list.
public struct ListItemNode: Sendable, Equatable {
    /// `nil` for standard list items; `true`/`false` for GFM task checkboxes.
    public var checked: Bool?
    public var blocks: [MarkdownBlock]

    public init(checked: Bool? = nil, blocks: [MarkdownBlock]) {
        self.checked = checked
        self.blocks = blocks
    }
}

/// A block-level Markdown AST node.
public enum MarkdownBlock: Sendable, Equatable {
    case heading(level: Int, inlines: [InlineRun])
    case paragraph(inlines: [InlineRun])
    case code(language: String?, code: String)
    case blockquote(blocks: [MarkdownBlock])
    case list(ordered: Bool, start: Int, items: [ListItemNode])
    case table(alignments: [TableAlignment], headers: [[InlineRun]], rows: [[[InlineRun]]])
    case thematicBreak
    case image(url: String, alt: String)
}
