import Foundation

/// Active `/skill` token detected in a chat composer at the current cursor.
public struct SlashSkillToken: Equatable, Sendable {
  /// Full range of the whitespace-delimited token starting at `/`.
  public let range: Range<String.Index>
  /// Characters typed after `/` up to the cursor.
  public let query: String

  public init(range: Range<String.Index>, query: String) {
    self.range = range
    self.query = query
  }
}

/// Detects an active `/skill` trigger at `cursor` (defaults to `text.endIndex`).
///
/// Triggers only when the whitespace-delimited token starts with `/` (start of
/// message or preceded by whitespace), never inside URLs (`https://...`) or
/// relative paths (`foo/bar`). Supports categorized slugs (`devops/dockstack-api`).
public func detectSlashSkillToken(
  in text: String,
  cursor: String.Index? = nil
) -> SlashSkillToken? {
  let caret: String.Index
  if let cursor, cursor >= text.startIndex, cursor <= text.endIndex {
    caret = cursor
  } else {
    caret = text.endIndex
  }

  var start = caret
  while start > text.startIndex {
    let prev = text.index(before: start)
    if text[prev].isWhitespace {
      break
    }
    start = prev
  }

  guard start < caret, text[start] == "/" else {
    return nil
  }

  var end = caret
  while end < text.endIndex, !text[end].isWhitespace {
    end = text.index(after: end)
  }

  let queryStart = text.index(after: start)
  return SlashSkillToken(
    range: start..<end,
    query: String(text[queryStart..<caret])
  )
}

private func skillMatchRank(_ skill: SkillInfo, query: String) -> Int? {
  let slug = skill.slug.lowercased()
  let shortName = slug.split(separator: "/").last.map(String.init) ?? slug
  let name = skill.name.lowercased()
  let description = skill.description.lowercased()

  if slug.hasPrefix(query) || shortName.hasPrefix(query) {
    return 0
  }
  if name.hasPrefix(query) {
    return 1
  }
  if slug.contains(query) || name.contains(query) {
    return 2
  }
  if description.contains(query) {
    return 3
  }
  return nil
}

/// Filters and ranks skills by slug, short name, display name, and description.
public func filterSkillsForSlash(_ skills: [SkillInfo], query: String) -> [SkillInfo] {
  let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  guard !q.isEmpty else { return skills }

  var scored: [(skill: SkillInfo, rank: Int, index: Int)] = []
  for (index, skill) in skills.enumerated() {
    if let rank = skillMatchRank(skill, query: q) {
      scored.append((skill, rank, index))
    }
  }
  scored.sort { lhs, rhs in
    if lhs.rank != rhs.rank {
      return lhs.rank < rhs.rank
    }
    return lhs.index < rhs.index
  }
  return scored.map(\.skill)
}

/// Replaces `token.range` with `/<slug> ` (avoiding double spaces when whitespace
/// already follows) and returns the updated text plus the new cursor position.
public func applySlashSkillSelection(
  in text: String,
  token: SlashSkillToken,
  slug: String
) -> (text: String, cursor: String.Index) {
  let prefix = String(text[..<token.range.lowerBound])
  let suffix = String(text[token.range.upperBound...])
  let hasTrailingWhitespace = suffix.first?.isWhitespace == true
  let inserted = hasTrailingWhitespace ? "/\(slug)" : "/\(slug) "
  let updated = prefix + inserted + suffix

  var offset = prefix.count + inserted.count
  if hasTrailingWhitespace {
    offset += 1
  }
  let cursor =
    updated.index(updated.startIndex, offsetBy: min(offset, updated.count))
  return (updated, cursor)
}
