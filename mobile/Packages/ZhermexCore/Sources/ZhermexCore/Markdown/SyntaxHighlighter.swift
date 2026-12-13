import Foundation

/// Semantic token categories matching Zhermex's 12-color syntax palette.
public enum SyntaxTokenKind: String, Sendable, Equatable, CaseIterable {
    case plain
    case comment
    case keyword
    case string
    case number
    case function
    case type
    case `operator`
    case punctuation
    case property
    case inserted
    case deleted
}

/// A highlighted slice of source code.
public struct SyntaxToken: Sendable, Equatable {
    public let text: String
    public let kind: SyntaxTokenKind

    public init(text: String, kind: SyntaxTokenKind) {
        self.text = text
        self.kind = kind
    }
}

/// Fast, non-backtracking, Foundation-only multi-language syntax highlighter.
public enum SyntaxHighlighter {

    /// Maximum character count highlighted synchronously before falling back to a single plain token.
    public static let maxHighlightCharacters = 16_000

    private static let languageAliases: [String: String] = [
        "ts": "typescript",
        "mts": "typescript",
        "cts": "typescript",
        "tsx": "tsx",
        "js": "javascript",
        "mjs": "javascript",
        "cjs": "javascript",
        "jsx": "jsx",
        "py": "python",
        "python3": "python",
        "rs": "rust",
        "sh": "bash",
        "shell": "bash",
        "zsh": "bash",
        "fish": "bash",
        "console": "bash",
        "yml": "yaml",
        "md": "markdown",
        "mdx": "markdown",
        "rb": "ruby",
        "cs": "csharp",
        "c#": "csharp",
        "c++": "cpp",
        "cc": "cpp",
        "cxx": "cpp",
        "hpp": "cpp",
        "h": "c",
        "kt": "kotlin",
        "kts": "kotlin",
        "golang": "go",
        "jsonc": "json",
        "json5": "json",
        "patch": "diff",
        "postgres": "sql",
        "postgresql": "sql",
        "sqlite": "sql",
        "mysql": "sql",
        "htm": "html",
        "svg": "xml",
        "dockerfile": "docker",
    ]

    /// Normalizes a fenced code language tag or alias (e.g. `"ts"` -> `"typescript"`, `"RS"` -> `"rust"`).
    public static func normalizeLanguage(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard let firstToken = trimmed.split(whereSeparator: \.isWhitespace).first,
              !firstToken.isEmpty
        else {
            return nil
        }
        let key = String(firstToken)
        return languageAliases[key] ?? key
    }

    /// Tokenizes `code` for `language` into compact `SyntaxToken` runs whose concatenated `.text`
    /// always equals `code`.
    public static func highlight(_ code: String, language: String?) -> [SyntaxToken] {
        guard !code.isEmpty else { return [] }
        if code.count > maxHighlightCharacters {
            return [SyntaxToken(text: code, kind: .plain)]
        }
        guard let lang = normalizeLanguage(language),
              lang != "text", lang != "plain", lang != "plaintext"
        else {
            return [SyntaxToken(text: code, kind: .plain)]
        }

        var builder = TokenBuilder()
        switch lang {
        case "diff":
            highlightDiff(code, into: &builder)
        case "json":
            highlightJson(code, into: &builder)
        case "yaml":
            highlightYaml(code, into: &builder)
        case "toml":
            highlightToml(code, into: &builder)
        case "html", "xml":
            highlightMarkup(code, into: &builder)
        case "css":
            highlightCss(code, into: &builder)
        case "markdown":
            highlightMarkdown(code, into: &builder)
        default:
            if let spec = languageSpecs[lang] {
                highlightGeneric(code, spec: spec, into: &builder)
            } else {
                return [SyntaxToken(text: code, kind: .plain)]
            }
        }

        let tokens = builder.tokens
        return tokens.isEmpty ? [SyntaxToken(text: code, kind: .plain)] : tokens
    }

    // MARK: - Token Coalescer

    private struct TokenBuilder {
        private(set) var tokens: [SyntaxToken] = []

        mutating func append(_ text: String, kind: SyntaxTokenKind) {
            guard !text.isEmpty else { return }
            if let last = tokens.last, last.kind == kind {
                tokens[tokens.count - 1] = SyntaxToken(text: last.text + text, kind: kind)
            } else {
                tokens.append(SyntaxToken(text: text, kind: kind))
            }
        }
    }

    // MARK: - Language Specs (Imperative / C-family / Scripting)

    private struct LanguageSpec: Sendable {
        let lineComments: [String]
        let hasSlashStarComments: Bool
        let nestedBlockComments: Bool
        let hasBacktickStrings: Bool
        let hasTripleQuotes: Bool
        let hasSingleQuoteStrings: Bool
        let rustLifetimes: Bool
        let caseInsensitiveKeywords: Bool
        let keywords: Set<String>
        let types: Set<String>
        let constants: Set<String>
        let builtins: Set<String>
    }

    private static let cStyleControlKeywords: Set<String> = [
        "if", "else", "for", "while", "do", "switch", "case", "default",
        "break", "continue", "return", "try", "catch", "throw", "finally",
    ]

    private static let languageSpecs: [String: LanguageSpec] = [
        "swift": LanguageSpec(
            lineComments: ["//"],
            hasSlashStarComments: true,
            nestedBlockComments: true,
            hasBacktickStrings: false,
            hasTripleQuotes: true,
            hasSingleQuoteStrings: false,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: cStyleControlKeywords.union([
                "import", "struct", "class", "enum", "protocol", "extension", "actor",
                "func", "init", "deinit", "subscript", "typealias", "associatedtype",
                "let", "var", "static", "private", "fileprivate", "internal", "public",
                "package", "open", "mutating", "nonmutating", "override", "final",
                "guard", "defer", "repeat", "in", "where", "as", "is", "throws",
                "rethrows", "async", "await", "some", "any", "inout", "consuming",
                "borrowing", "sendable", "self", "Self", "super", "isolated",
                "nonisolated", "weak", "unowned", "lazy", "convenience", "required",
            ]),
            types: [
                "String", "Int", "Int8", "Int16", "Int32", "Int64", "UInt", "UInt8",
                "UInt16", "UInt32", "UInt64", "Double", "Float", "Bool", "Character",
                "Array", "Dictionary", "Set", "Optional", "Result", "Error", "Void",
                "Never", "Any", "AnyObject", "Sendable", "Equatable", "Hashable",
                "Codable", "Data", "URL", "Date", "UUID", "Task",
            ],
            constants: ["true", "false", "nil"],
            builtins: ["print", "debugPrint", "fatalError", "precondition", "assert"]
        ),
        "rust": LanguageSpec(
            lineComments: ["//"],
            hasSlashStarComments: true,
            nestedBlockComments: true,
            hasBacktickStrings: false,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: true,
            caseInsensitiveKeywords: false,
            keywords: [
                "as", "async", "await", "break", "const", "continue", "crate", "dyn",
                "else", "enum", "extern", "fn", "for", "if", "impl", "in", "let",
                "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
                "self", "Self", "static", "struct", "super", "trait", "type",
                "unsafe", "use", "where", "while", "macro_rules",
            ],
            types: [
                "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize",
                "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64",
                "String", "Vec", "Option", "Result", "Box", "Rc", "Arc", "Cell",
                "RefCell", "HashMap", "HashSet", "BTreeMap", "BTreeSet", "Path", "PathBuf",
                "Send", "Sync", "Sized", "Copy", "Clone", "Debug", "Default",
            ],
            constants: ["true", "false", "Some", "None", "Ok", "Err"],
            builtins: ["println", "eprintln", "print", "format", "vec", "panic", "assert", "assert_eq", "todo"]
        ),
        "typescript": makeJsSpec(isTypeScript: true),
        "tsx": makeJsSpec(isTypeScript: true),
        "javascript": makeJsSpec(isTypeScript: false),
        "jsx": makeJsSpec(isTypeScript: false),
        "python": LanguageSpec(
            lineComments: ["#"],
            hasSlashStarComments: false,
            nestedBlockComments: false,
            hasBacktickStrings: false,
            hasTripleQuotes: true,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: [
                "and", "as", "assert", "async", "await", "break", "class", "continue",
                "def", "del", "elif", "else", "except", "finally", "for", "from",
                "global", "if", "import", "in", "is", "lambda", "match", "case",
                "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
                "with", "yield", "self", "cls",
            ],
            types: ["int", "float", "str", "bool", "list", "dict", "set", "tuple", "bytes", "object", "Any", "Optional", "Union"],
            constants: ["True", "False", "None"],
            builtins: ["print", "len", "range", "enumerate", "zip", "map", "filter", "isinstance", "type", "open"]
        ),
        "go": LanguageSpec(
            lineComments: ["//"],
            hasSlashStarComments: true,
            nestedBlockComments: false,
            hasBacktickStrings: true,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: [
                "break", "case", "chan", "const", "continue", "default", "defer",
                "else", "fallthrough", "for", "func", "go", "goto", "if", "import",
                "interface", "map", "package", "range", "return", "select", "struct",
                "switch", "type", "var",
            ],
            types: [
                "bool", "byte", "complex64", "complex128", "error", "float32", "float64",
                "int", "int8", "int16", "int32", "int64", "rune", "string",
                "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "any", "comparable",
            ],
            constants: ["true", "false", "nil", "iota"],
            builtins: ["append", "cap", "close", "copy", "delete", "len", "make", "new", "panic", "recover"]
        ),
        "c": makeCStyleSpec(extraKeywords: ["typedef", "struct", "union", "enum", "sizeof", "static", "extern", "const", "volatile", "inline"]),
        "cpp": makeCStyleSpec(extraKeywords: [
            "class", "struct", "namespace", "using", "template", "typename", "public", "private", "protected",
            "virtual", "override", "final", "constexpr", "consteval", "auto", "nullptr", "new", "delete",
            "noexcept", "concept", "requires", "co_await", "co_return", "co_yield", "static", "const",
        ]),
        "csharp": makeCStyleSpec(extraKeywords: [
            "namespace", "using", "class", "struct", "record", "interface", "enum", "public", "private",
            "protected", "internal", "static", "readonly", "const", "async", "await", "var", "new", "override",
            "virtual", "sealed", "abstract", "get", "set", "init", "where", "select", "from", "linq",
        ]),
        "kotlin": makeCStyleSpec(extraKeywords: [
            "package", "import", "fun", "val", "var", "class", "object", "interface", "data", "sealed",
            "enum", "companion", "override", "open", "abstract", "private", "internal", "public", "protected",
            "suspend", "inline", "when", "is", "in", "out", "by", "init", "constructor", "typealias",
        ]),
        "java": makeCStyleSpec(extraKeywords: [
            "package", "import", "class", "interface", "enum", "record", "extends", "implements",
            "public", "private", "protected", "static", "final", "abstract", "synchronized",
            "volatile", "throws", "new", "super", "this", "instanceof", "var", "void",
        ]),
        "ruby": LanguageSpec(
            lineComments: ["#"],
            hasSlashStarComments: false,
            nestedBlockComments: false,
            hasBacktickStrings: true,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: [
                "BEGIN", "END", "alias", "and", "begin", "break", "case", "class", "def",
                "defined?", "do", "else", "elsif", "end", "ensure", "for", "if", "in",
                "module", "next", "not", "or", "redo", "rescue", "retry", "return",
                "self", "super", "then", "undef", "unless", "until", "when", "while", "yield",
                "require", "require_relative", "attr_reader", "attr_writer", "attr_accessor",
            ],
            types: ["String", "Integer", "Float", "Array", "Hash", "Symbol", "Struct", "Module", "Class"],
            constants: ["true", "false", "nil"],
            builtins: ["puts", "print", "p", "raise", "lambda", "proc"]
        ),
        "bash": LanguageSpec(
            lineComments: ["#"],
            hasSlashStarComments: false,
            nestedBlockComments: false,
            hasBacktickStrings: true,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: [
                "if", "then", "else", "elif", "fi", "case", "esac", "for", "select",
                "while", "until", "do", "done", "in", "function", "time", "coproc",
                "local", "export", "readonly", "declare", "typeset", "unset", "return", "exit",
            ],
            types: [],
            constants: ["true", "false"],
            builtins: ["echo", "printf", "cd", "pwd", "ls", "grep", "rg", "sed", "awk", "cat", "curl", "git", "cargo", "just", "bun", "swift"]
        ),
        "sql": LanguageSpec(
            lineComments: ["--"],
            hasSlashStarComments: true,
            nestedBlockComments: false,
            hasBacktickStrings: true,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: true,
            keywords: [
                "select", "from", "where", "insert", "into", "values", "update", "set",
                "delete", "create", "alter", "drop", "table", "index", "view", "trigger",
                "join", "inner", "left", "right", "full", "outer", "on", "as", "and", "or",
                "not", "in", "is", "like", "between", "group", "by", "having", "order",
                "asc", "desc", "limit", "offset", "union", "all", "distinct", "primary",
                "key", "foreign", "references", "unique", "check", "default", "constraint",
                "begin", "commit", "rollback", "transaction", "pragma", "exists", "case",
                "when", "then", "else", "end", "with", "recursive", "returning",
            ],
            types: ["integer", "int", "bigint", "text", "varchar", "char", "boolean", "bool", "real", "float", "numeric", "blob", "timestamp", "json", "jsonb", "uuid"],
            constants: ["true", "false", "null"],
            builtins: ["count", "sum", "avg", "min", "max", "coalesce", "nullif", "lower", "upper", "strftime"]
        ),
        "nix": LanguageSpec(
            lineComments: ["#"],
            hasSlashStarComments: true,
            nestedBlockComments: false,
            hasBacktickStrings: false,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: false,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: ["let", "in", "with", "rec", "inherit", "if", "then", "else", "assert", "or", "import"],
            types: [],
            constants: ["true", "false", "null"],
            builtins: ["builtins", "pkgs", "lib", "stdenv", "mkDerivation", "fetchFromGitHub"]
        ),
        "docker": LanguageSpec(
            lineComments: ["#"],
            hasSlashStarComments: false,
            nestedBlockComments: false,
            hasBacktickStrings: false,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: true,
            keywords: [
                "from", "as", "run", "cmd", "label", "maintainer", "expose", "env",
                "add", "copy", "entrypoint", "volume", "user", "workdir", "arg",
                "onbuild", "stopsignal", "healthcheck", "shell",
            ],
            types: [],
            constants: ["true", "false"],
            builtins: []
        ),
    ]

    private static func makeJsSpec(isTypeScript: Bool) -> LanguageSpec {
        var keywords: Set<String> = cStyleControlKeywords.union([
            "import", "export", "from", "as", "default", "function", "class", "extends",
            "new", "this", "super", "const", "let", "var", "async", "await", "yield",
            "typeof", "instanceof", "in", "of", "delete", "void", "static", "get", "set",
            "debugger", "with",
        ])
        var types: Set<String> = [
            "Array", "Object", "String", "Number", "Boolean", "Promise", "Map", "Set",
            "Date", "RegExp", "Error", "Uint8Array", "Record",
        ]
        if isTypeScript {
            keywords.formUnion([
                "interface", "type", "enum", "implements", "namespace", "declare",
                "abstract", "readonly", "private", "protected", "public", "override",
                "keyof", "infer", "is", "satisfies", "module",
            ])
            types.formUnion([
                "string", "number", "boolean", "unknown", "never", "any", "void",
                "Partial", "Required", "Readonly", "Pick", "Omit", "Exclude", "Extract",
            ])
        }
        return LanguageSpec(
            lineComments: ["//"],
            hasSlashStarComments: true,
            nestedBlockComments: false,
            hasBacktickStrings: true,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: keywords,
            types: types,
            constants: ["true", "false", "null", "undefined", "NaN", "Infinity"],
            builtins: ["console", "Math", "JSON", "fetch", "setTimeout", "clearTimeout"]
        )
    }

    private static func makeCStyleSpec(extraKeywords: [String]) -> LanguageSpec {
        LanguageSpec(
            lineComments: ["//"],
            hasSlashStarComments: true,
            nestedBlockComments: false,
            hasBacktickStrings: false,
            hasTripleQuotes: false,
            hasSingleQuoteStrings: true,
            rustLifetimes: false,
            caseInsensitiveKeywords: false,
            keywords: cStyleControlKeywords.union(extraKeywords),
            types: [
                "void", "bool", "char", "short", "int", "long", "float", "double",
                "signed", "unsigned", "size_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t",
                "int8_t", "int16_t", "int32_t", "int64_t", "String", "List", "Map", "Set",
            ],
            constants: ["true", "false", "null", "NULL"],
            builtins: ["printf", "println", "malloc", "free"]
        )
    }

    // MARK: - Generic Scanner

    private static func highlightGeneric(
        _ code: String,
        spec: LanguageSpec,
        into out: inout TokenBuilder
    ) {
        let chars = Array(code)
        let count = chars.count
        var i = 0
        var prevNonSpaceTokenWasDot = false

        while i < count {
            let ch = chars[i]

            // Whitespace
            if ch.isWhitespace {
                let start = i
                while i < count && chars[i].isWhitespace {
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .plain)
                continue
            }

            // Line comments
            if let matchedLineComment = spec.lineComments.first(where: { matches(chars, at: i, prefix: $0) }) {
                let start = i
                i += matchedLineComment.count
                while i < count && chars[i] != "\n" {
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .comment)
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Block comments `/* ... */`
            if spec.hasSlashStarComments && ch == "/" && i + 1 < count && chars[i + 1] == "*" {
                let start = i
                i += 2
                var depth = 1
                while i < count && depth > 0 {
                    if spec.nestedBlockComments && chars[i] == "/" && i + 1 < count && chars[i + 1] == "*" {
                        depth += 1
                        i += 2
                    } else if chars[i] == "*" && i + 1 < count && chars[i + 1] == "/" {
                        depth -= 1
                        i += 2
                    } else {
                        i += 1
                    }
                }
                out.append(String(chars[start..<i]), kind: .comment)
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Rust raw strings: r"..." / r#"..."#
            if spec.rustLifetimes && ch == "r",
               let rawEnd = scanRustRawString(chars, at: i)
            {
                out.append(String(chars[i..<rawEnd]), kind: .string)
                i = rawEnd
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Triple-quoted strings """...""" or '''...'''
            if spec.hasTripleQuotes && (ch == "\"" || ch == "'"),
               i + 2 < count && chars[i + 1] == ch && chars[i + 2] == ch
            {
                let start = i
                let quote = ch
                i += 3
                while i < count {
                    if chars[i] == "\\" && i + 1 < count {
                        i += 2
                        continue
                    }
                    if i + 2 < count && chars[i] == quote && chars[i + 1] == quote && chars[i + 2] == quote {
                        i += 3
                        break
                    }
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .string)
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Double-quoted strings
            if ch == "\"" {
                let end = scanQuotedString(chars, from: i, quote: "\"", allowNewline: true)
                out.append(String(chars[i..<end]), kind: .string)
                i = end
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Backtick strings / template literals
            if spec.hasBacktickStrings && ch == "`" {
                let end = scanQuotedString(chars, from: i, quote: "`", allowNewline: true)
                out.append(String(chars[i..<end]), kind: .string)
                i = end
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Single-quoted strings or Rust lifetimes ('a vs 'x')
            if ch == "'" {
                if spec.rustLifetimes {
                    // Check char literal ('x' or '\n') vs lifetime ('a / 'static)
                    if i + 2 < count && chars[i + 1] != "\\" && chars[i + 2] == "'" {
                        out.append(String(chars[i..<(i + 3)]), kind: .string)
                        i += 3
                    } else if i + 3 < count && chars[i + 1] == "\\" && chars[i + 3] == "'" {
                        out.append(String(chars[i..<(i + 4)]), kind: .string)
                        i += 4
                    } else if i + 1 < count && isIdentifierStart(chars[i + 1]) {
                        let start = i
                        i += 1
                        while i < count && isIdentifierPart(chars[i]) {
                            i += 1
                        }
                        out.append(String(chars[start..<i]), kind: .type)
                    } else {
                        out.append("'", kind: .punctuation)
                        i += 1
                    }
                    prevNonSpaceTokenWasDot = false
                    continue
                } else if spec.hasSingleQuoteStrings {
                    let end = scanQuotedString(chars, from: i, quote: "'", allowNewline: false)
                    out.append(String(chars[i..<end]), kind: .string)
                    i = end
                    prevNonSpaceTokenWasDot = false
                    continue
                }
            }

            // Attributes / Decorators / Directives (`@MainActor`, `#[derive(...)]`, `#include`)
            if ch == "@" && i + 1 < count && isIdentifierStart(chars[i + 1]) {
                let start = i
                i += 1
                while i < count && isIdentifierPart(chars[i]) {
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .type)
                prevNonSpaceTokenWasDot = false
                continue
            }
            if ch == "#" && !spec.lineComments.contains("#") {
                if i + 1 < count && isIdentifierStart(chars[i + 1]) {
                    let start = i
                    i += 1
                    while i < count && isIdentifierPart(chars[i]) {
                        i += 1
                    }
                    out.append(String(chars[start..<i]), kind: .keyword)
                    prevNonSpaceTokenWasDot = false
                    continue
                }
            }

            // Numbers
            if ch.isASCII && ch.isNumber {
                let end = scanNumber(chars, from: i)
                out.append(String(chars[i..<end]), kind: .number)
                i = end
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Identifiers, Keywords, Types, Functions, Properties
            if isIdentifierStart(ch) {
                let start = i
                i += 1
                while i < count && isIdentifierPart(chars[i]) {
                    i += 1
                }
                // Include trailing `!` for Rust macros like `println!`.
                var isMacro = false
                if spec.rustLifetimes && i < count && chars[i] == "!" {
                    isMacro = true
                    i += 1
                }
                let word = String(chars[start..<i])
                let lookup = spec.caseInsensitiveKeywords ? word.lowercased() : word

                let kind: SyntaxTokenKind
                if isMacro {
                    kind = .function
                } else if spec.keywords.contains(lookup) {
                    kind = .keyword
                } else if spec.constants.contains(lookup) {
                    kind = .number
                } else if spec.types.contains(lookup) {
                    kind = .type
                } else if isFollowedByCallParen(chars, from: i) {
                    kind = .function
                } else if prevNonSpaceTokenWasDot {
                    kind = .property
                } else if spec.builtins.contains(lookup) {
                    kind = .type
                } else if isPascalCaseTypeName(word) {
                    kind = .type
                } else {
                    kind = .plain
                }

                out.append(word, kind: kind)
                prevNonSpaceTokenWasDot = false
                continue
            }

            // Punctuation
            if isPunctuation(ch) {
                out.append(String(ch), kind: .punctuation)
                prevNonSpaceTokenWasDot = (ch == ".")
                i += 1
                continue
            }

            // Operators (consume multi-character operator runs together)
            if isOperatorChar(ch) {
                let start = i
                i += 1
                while i < count && isOperatorChar(chars[i]) {
                    // Stop before comment start
                    if chars[i] == "/" && i + 1 < count && (chars[i + 1] == "/" || chars[i + 1] == "*") {
                        break
                    }
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .operator)
                prevNonSpaceTokenWasDot = false
                continue
            }

            out.append(String(ch), kind: .plain)
            prevNonSpaceTokenWasDot = false
            i += 1
        }
    }

    // MARK: - Dedicated Scanners (Diff, JSON, YAML, TOML, Markup, CSS, Markdown)

    private static func highlightDiff(_ code: String, into out: inout TokenBuilder) {
        let lines = code.split(separator: "\n", omittingEmptySubsequences: false)
        for (idx, line) in lines.enumerated() {
            let s = String(line)
            if s.hasPrefix("+++") || s.hasPrefix("---") || s.hasPrefix("diff ") || s.hasPrefix("index ") {
                out.append(s, kind: .comment)
            } else if s.hasPrefix("@@") {
                out.append(s, kind: .keyword)
            } else if s.hasPrefix("+") {
                out.append(s, kind: .inserted)
            } else if s.hasPrefix("-") {
                out.append(s, kind: .deleted)
            } else {
                out.append(s, kind: .plain)
            }
            if idx + 1 < lines.count {
                out.append("\n", kind: .plain)
            }
        }
    }

    private static func highlightJson(_ code: String, into out: inout TokenBuilder) {
        let chars = Array(code)
        let count = chars.count
        var i = 0

        while i < count {
            let ch = chars[i]
            if ch.isWhitespace {
                let start = i
                while i < count && chars[i].isWhitespace { i += 1 }
                out.append(String(chars[start..<i]), kind: .plain)
                continue
            }
            if ch == "/" && i + 1 < count && chars[i + 1] == "/" {
                let start = i
                while i < count && chars[i] != "\n" { i += 1 }
                out.append(String(chars[start..<i]), kind: .comment)
                continue
            }
            if ch == "/" && i + 1 < count && chars[i + 1] == "*" {
                let start = i
                i += 2
                while i < count {
                    if chars[i] == "*" && i + 1 < count && chars[i + 1] == "/" {
                        i += 2
                        break
                    }
                    i += 1
                }
                out.append(String(chars[start..<i]), kind: .comment)
                continue
            }
            if ch == "\"" {
                let end = scanQuotedString(chars, from: i, quote: "\"", allowNewline: false)
                // Check if followed (after spaces) by ':' -> JSON property key
                var look = end
                while look < count && (chars[look] == " " || chars[look] == "\t") {
                    look += 1
                }
                let isKey = look < count && chars[look] == ":"
                out.append(String(chars[i..<end]), kind: isKey ? .property : .string)
                i = end
                continue
            }
            if (ch.isASCII && ch.isNumber) || (ch == "-" && i + 1 < count && chars[i + 1].isNumber) {
                let start = i
                if ch == "-" { i += 1 }
                let end = scanNumber(chars, from: i)
                out.append(String(chars[start..<end]), kind: .number)
                i = end
                continue
            }
            if isIdentifierStart(ch) {
                let start = i
                while i < count && isIdentifierPart(chars[i]) { i += 1 }
                let word = String(chars[start..<i])
                if word == "true" || word == "false" || word == "null" {
                    out.append(word, kind: .number)
                } else {
                    out.append(word, kind: .plain)
                }
                continue
            }
            if ch == "{" || ch == "}" || ch == "[" || ch == "]" || ch == "," || ch == ":" {
                out.append(String(ch), kind: .punctuation)
                i += 1
                continue
            }
            out.append(String(ch), kind: .plain)
            i += 1
        }
    }

    private static func highlightYaml(_ code: String, into out: inout TokenBuilder) {
        let lines = code.split(separator: "\n", omittingEmptySubsequences: false)
        for (lineIdx, line) in lines.enumerated() {
            let chars = Array(line)
            var i = 0
            let count = chars.count

            while i < count {
                let ch = chars[i]
                if ch.isWhitespace {
                    let start = i
                    while i < count && chars[i].isWhitespace { i += 1 }
                    out.append(String(chars[start..<i]), kind: .plain)
                    continue
                }
                if ch == "#" && (i == 0 || chars[i - 1].isWhitespace) {
                    out.append(String(chars[i..<count]), kind: .comment)
                    i = count
                    continue
                }
                if ch == "\"" || ch == "'" {
                    let end = scanQuotedString(chars, from: i, quote: ch, allowNewline: false)
                    out.append(String(chars[i..<end]), kind: .string)
                    i = end
                    continue
                }
                // Key before `:`
                if let colonIdx = findYamlKeyColon(chars, from: i) {
                    out.append(String(chars[i..<colonIdx]), kind: .property)
                    out.append(":", kind: .punctuation)
                    i = colonIdx + 1
                    continue
                }
                if ch == "-" && (i + 1 == count || chars[i + 1].isWhitespace) {
                    out.append("-", kind: .punctuation)
                    i += 1
                    continue
                }
                if ch.isASCII && ch.isNumber {
                    let end = scanNumber(chars, from: i)
                    out.append(String(chars[i..<end]), kind: .number)
                    i = end
                    continue
                }
                if isIdentifierStart(ch) {
                    let start = i
                    while i < count && isIdentifierPart(chars[i]) { i += 1 }
                    let word = String(chars[start..<i])
                    if word == "true" || word == "false" || word == "null" || word == "yes" || word == "no" {
                        out.append(word, kind: .number)
                    } else {
                        out.append(word, kind: .string)
                    }
                    continue
                }
                out.append(String(ch), kind: .plain)
                i += 1
            }

            if lineIdx + 1 < lines.count {
                out.append("\n", kind: .plain)
            }
        }
    }

    private static func highlightToml(_ code: String, into out: inout TokenBuilder) {
        let lines = code.split(separator: "\n", omittingEmptySubsequences: false)
        for (lineIdx, line) in lines.enumerated() {
            let chars = Array(line)
            var i = 0
            let count = chars.count
            var afterEquals = false

            while i < count {
                let ch = chars[i]
                if ch.isWhitespace {
                    let start = i
                    while i < count && chars[i].isWhitespace { i += 1 }
                    out.append(String(chars[start..<i]), kind: .plain)
                    continue
                }
                if ch == "#" {
                    out.append(String(chars[i..<count]), kind: .comment)
                    i = count
                    continue
                }
                if !afterEquals && ch == "[" {
                    let start = i
                    while i < count && chars[i] != "]" { i += 1 }
                    while i < count && chars[i] == "]" { i += 1 }
                    out.append(String(chars[start..<i]), kind: .type)
                    continue
                }
                if ch == "\"" || ch == "'" {
                    let end = scanQuotedString(chars, from: i, quote: ch, allowNewline: false)
                    out.append(String(chars[i..<end]), kind: afterEquals ? .string : .property)
                    i = end
                    continue
                }
                if ch == "=" {
                    out.append("=", kind: .operator)
                    afterEquals = true
                    i += 1
                    continue
                }
                if !afterEquals && (isIdentifierStart(ch) || ch == "-") {
                    let start = i
                    while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-" || chars[i] == ".") { i += 1 }
                    out.append(String(chars[start..<i]), kind: .property)
                    continue
                }
                if ch.isASCII && ch.isNumber {
                    let end = scanNumber(chars, from: i)
                    out.append(String(chars[i..<end]), kind: .number)
                    i = end
                    continue
                }
                if isIdentifierStart(ch) {
                    let start = i
                    while i < count && isIdentifierPart(chars[i]) { i += 1 }
                    let word = String(chars[start..<i])
                    if word == "true" || word == "false" {
                        out.append(word, kind: .number)
                    } else {
                        out.append(word, kind: .plain)
                    }
                    continue
                }
                if isPunctuation(ch) {
                    out.append(String(ch), kind: .punctuation)
                    i += 1
                    continue
                }
                out.append(String(ch), kind: .plain)
                i += 1
            }

            if lineIdx + 1 < lines.count {
                out.append("\n", kind: .plain)
            }
        }
    }

    private static func highlightMarkup(_ code: String, into out: inout TokenBuilder) {
        let chars = Array(code)
        let count = chars.count
        var i = 0

        while i < count {
            if matches(chars, at: i, prefix: "<!--") {
                let start = i
                i += 4
                while i < count && !matches(chars, at: i, prefix: "-->") { i += 1 }
                if i < count { i += 3 }
                out.append(String(chars[start..<i]), kind: .comment)
                continue
            }
            if chars[i] == "<" {
                out.append("<", kind: .punctuation)
                i += 1
                if i < count && (chars[i] == "/" || chars[i] == "!" || chars[i] == "?") {
                    out.append(String(chars[i]), kind: .punctuation)
                    i += 1
                }
                // Tag name
                if i < count && isIdentifierStart(chars[i]) {
                    let start = i
                    while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-" || chars[i] == ":") { i += 1 }
                    out.append(String(chars[start..<i]), kind: .type)
                }
                // Inside tag attributes
                while i < count && chars[i] != ">" {
                    let c = chars[i]
                    if c.isWhitespace {
                        let start = i
                        while i < count && chars[i].isWhitespace { i += 1 }
                        out.append(String(chars[start..<i]), kind: .plain)
                    } else if c == "\"" || c == "'" {
                        let end = scanQuotedString(chars, from: i, quote: c, allowNewline: true)
                        out.append(String(chars[i..<end]), kind: .string)
                        i = end
                    } else if c == "=" {
                        out.append("=", kind: .operator)
                        i += 1
                    } else if c == "/" {
                        out.append("/", kind: .punctuation)
                        i += 1
                    } else if isIdentifierStart(c) {
                        let start = i
                        while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-" || chars[i] == ":") { i += 1 }
                        out.append(String(chars[start..<i]), kind: .property)
                    } else {
                        out.append(String(c), kind: .plain)
                        i += 1
                    }
                }
                if i < count && chars[i] == ">" {
                    out.append(">", kind: .punctuation)
                    i += 1
                }
                continue
            }
            let start = i
            while i < count && chars[i] != "<" { i += 1 }
            out.append(String(chars[start..<i]), kind: .plain)
        }
    }

    private static func highlightCss(_ code: String, into out: inout TokenBuilder) {
        let chars = Array(code)
        let count = chars.count
        var i = 0
        var insideBlock = false

        while i < count {
            let ch = chars[i]
            if ch.isWhitespace {
                let start = i
                while i < count && chars[i].isWhitespace { i += 1 }
                out.append(String(chars[start..<i]), kind: .plain)
                continue
            }
            if ch == "/" && i + 1 < count && chars[i + 1] == "*" {
                let start = i
                i += 2
                while i < count && !(chars[i] == "*" && i + 1 < count && chars[i + 1] == "/") { i += 1 }
                if i < count { i += 2 }
                out.append(String(chars[start..<i]), kind: .comment)
                continue
            }
            if ch == "\"" || ch == "'" {
                let end = scanQuotedString(chars, from: i, quote: ch, allowNewline: false)
                out.append(String(chars[i..<end]), kind: .string)
                i = end
                continue
            }
            if ch == "{" {
                insideBlock = true
                out.append("{", kind: .punctuation)
                i += 1
                continue
            }
            if ch == "}" {
                insideBlock = false
                out.append("}", kind: .punctuation)
                i += 1
                continue
            }
            if ch == "@" {
                let start = i
                i += 1
                while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-") { i += 1 }
                out.append(String(chars[start..<i]), kind: .keyword)
                continue
            }
            if !insideBlock && (ch == "." || ch == "#") {
                let start = i
                i += 1
                while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-") { i += 1 }
                out.append(String(chars[start..<i]), kind: .type)
                continue
            }
            if insideBlock && ch == "#" {
                let start = i
                i += 1
                while i < count && chars[i].isHexDigit { i += 1 }
                out.append(String(chars[start..<i]), kind: .number)
                continue
            }
            if ch.isASCII && ch.isNumber {
                let start = i
                i = scanNumber(chars, from: i)
                while i < count && (chars[i].isLetter || chars[i] == "%") { i += 1 }
                out.append(String(chars[start..<i]), kind: .number)
                continue
            }
            if isIdentifierStart(ch) {
                let start = i
                while i < count && (isIdentifierPart(chars[i]) || chars[i] == "-") { i += 1 }
                let word = String(chars[start..<i])
                if insideBlock {
                    var look = i
                    while look < count && chars[look] == " " { look += 1 }
                    if look < count && chars[look] == ":" {
                        out.append(word, kind: .property)
                    } else if isFollowedByCallParen(chars, from: i) {
                        out.append(word, kind: .function)
                    } else {
                        out.append(word, kind: .plain)
                    }
                } else {
                    out.append(word, kind: .type)
                }
                continue
            }
            if isPunctuation(ch) {
                out.append(String(ch), kind: .punctuation)
                i += 1
                continue
            }
            out.append(String(ch), kind: .plain)
            i += 1
        }
    }

    private static func highlightMarkdown(_ code: String, into out: inout TokenBuilder) {
        let lines = code.split(separator: "\n", omittingEmptySubsequences: false)
        var inFence = false
        for (idx, line) in lines.enumerated() {
            let s = String(line)
            let trimmed = s.drop(while: { $0 == " " })
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                inFence.toggle()
                out.append(s, kind: .punctuation)
            } else if inFence {
                out.append(s, kind: .string)
            } else if trimmed.hasPrefix("#") {
                out.append(s, kind: .keyword)
            } else if trimmed.hasPrefix(">") {
                out.append(s, kind: .comment)
            } else {
                out.append(s, kind: .plain)
            }
            if idx + 1 < lines.count {
                out.append("\n", kind: .plain)
            }
        }
    }

    // MARK: - Scanner Primitives

    private static func matches(_ chars: [Character], at index: Int, prefix: String) -> Bool {
        let prefixChars = Array(prefix)
        guard index + prefixChars.count <= chars.count else { return false }
        for offset in 0..<prefixChars.count where chars[index + offset] != prefixChars[offset] {
            return false
        }
        return true
    }

    private static func scanQuotedString(
        _ chars: [Character],
        from start: Int,
        quote: Character,
        allowNewline: Bool
    ) -> Int {
        var i = start + 1
        while i < chars.count {
            let ch = chars[i]
            if !allowNewline && ch == "\n" {
                return i
            }
            if ch == "\\" && i + 1 < chars.count {
                i += 2
                continue
            }
            if ch == quote {
                return i + 1
            }
            i += 1
        }
        return i
    }

    private static func scanRustRawString(_ chars: [Character], at start: Int) -> Int? {
        var i = start + 1
        var hashes = 0
        while i < chars.count && chars[i] == "#" {
            hashes += 1
            i += 1
        }
        guard i < chars.count, chars[i] == "\"" else { return nil }
        i += 1
        while i < chars.count {
            if chars[i] == "\"" {
                var closeHashes = 0
                var k = i + 1
                while closeHashes < hashes && k < chars.count && chars[k] == "#" {
                    closeHashes += 1
                    k += 1
                }
                if closeHashes == hashes {
                    return k
                }
            }
            i += 1
        }
        return chars.count
    }

    private static func scanNumber(_ chars: [Character], from start: Int) -> Int {
        var i = start
        let count = chars.count
        if chars[i] == "0" && i + 1 < count {
            let next = chars[i + 1]
            if next == "x" || next == "X" {
                i += 2
                while i < count && (chars[i].isHexDigit || chars[i] == "_") { i += 1 }
                return i
            }
            if next == "b" || next == "B" {
                i += 2
                while i < count && (chars[i] == "0" || chars[i] == "1" || chars[i] == "_") { i += 1 }
                return i
            }
            if next == "o" || next == "O" {
                i += 2
                while i < count && ((chars[i] >= "0" && chars[i] <= "7") || chars[i] == "_") { i += 1 }
                return i
            }
        }
        while i < count && ((chars[i].isASCII && chars[i].isNumber) || chars[i] == "_") {
            i += 1
        }
        if i + 1 < count && chars[i] == "." && chars[i + 1].isASCII && chars[i + 1].isNumber {
            i += 1
            while i < count && ((chars[i].isASCII && chars[i].isNumber) || chars[i] == "_") {
                i += 1
            }
        }
        if i < count && (chars[i] == "e" || chars[i] == "E") {
            var expIdx = i + 1
            if expIdx < count && (chars[expIdx] == "+" || chars[expIdx] == "-") {
                expIdx += 1
            }
            if expIdx < count && chars[expIdx].isASCII && chars[expIdx].isNumber {
                i = expIdx
                while i < count && ((chars[i].isASCII && chars[i].isNumber) || chars[i] == "_") {
                    i += 1
                }
            }
        }
        return i
    }

    private static func findYamlKeyColon(_ chars: [Character], from start: Int) -> Int? {
        guard start < chars.count, isIdentifierStart(chars[start]) || chars[start] == "_" else {
            return nil
        }
        var i = start
        while i < chars.count {
            let ch = chars[i]
            if ch == ":" && (i + 1 == chars.count || chars[i + 1].isWhitespace) {
                return i
            }
            if ch == "\"" || ch == "'" || ch == "#" || ch == "\n" {
                return nil
            }
            if !isIdentifierPart(ch) && ch != "-" && ch != "." && ch != " " {
                return nil
            }
            i += 1
        }
        return nil
    }

    private static func isFollowedByCallParen(_ chars: [Character], from index: Int) -> Bool {
        var i = index
        while i < chars.count && (chars[i] == " " || chars[i] == "\t") {
            i += 1
        }
        return i < chars.count && chars[i] == "("
    }

    private static func isIdentifierStart(_ ch: Character) -> Bool {
        (ch.isASCII && (ch.isLetter || ch == "_")) || ch == "$"
    }

    private static func isIdentifierPart(_ ch: Character) -> Bool {
        (ch.isASCII && (ch.isLetter || ch.isNumber || ch == "_")) || ch == "$"
    }

    private static func isPascalCaseTypeName(_ word: String) -> Bool {
        guard let first = word.first, first.isASCII, first.isUppercase else {
            return false
        }
        return word.dropFirst().contains { $0.isASCII && $0.isLowercase }
    }

    private static func isPunctuation(_ ch: Character) -> Bool {
        switch ch {
        case "(", ")", "{", "}", "[", "]", ",", ";", ".":
            return true
        default:
            return false
        }
    }

    private static func isOperatorChar(_ ch: Character) -> Bool {
        switch ch {
        case "+", "-", "*", "/", "%", "=", "!", "<", ">", "&", "|", "^", "~", "?", ":":
            return true
        default:
            return false
        }
    }
}
