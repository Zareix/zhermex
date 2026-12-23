import type { SkillInfo } from "@/lib/api"

export interface SlashSkillToken {
  /** Start index of the leading `/`. */
  start: number
  /** End index of the whitespace-delimited token containing the caret. */
  end: number
  /** Text typed after `/` up to the caret. */
  query: string
}

const WHITESPACE_RE = /\s/

/**
 * Detects an active `/skill` autocomplete trigger at `caret`.
 *
 * Triggers only when the whitespace-delimited token starts with `/` (start of
 * message or preceded by whitespace), never inside URLs (`https://...`) or
 * relative paths (`foo/bar`). Supports categorized slugs (`devops/dockstack-api`).
 */
export function detectSlashSkillToken(text: string, caret: number): SlashSkillToken | null {
  const clampedCaret = Math.max(0, Math.min(caret, text.length))
  let start = clampedCaret
  while (start > 0 && !WHITESPACE_RE.test(text[start - 1])) {
    start -= 1
  }
  if (start === clampedCaret || text[start] !== "/") {
    return null
  }
  let end = clampedCaret
  while (end < text.length && !WHITESPACE_RE.test(text[end])) {
    end += 1
  }
  return {
    start,
    end,
    query: text.slice(start + 1, clampedCaret),
  }
}

function matchRank(skill: SkillInfo, q: string): number {
  const slug = skill.slug.toLowerCase()
  const shortName = slug.split("/").pop() ?? slug
  const name = skill.name.toLowerCase()
  const description = skill.description.toLowerCase()

  if (slug.startsWith(q) || shortName.startsWith(q)) return 0
  if (name.startsWith(q)) return 1
  if (slug.includes(q) || name.includes(q)) return 2
  if (description.includes(q)) return 3
  return -1
}

/** Filters and ranks skills by slug, short name, display name, and description. */
export function filterSkillsForSlash(skills: SkillInfo[], query: string): SkillInfo[] {
  const q = query.trim().toLowerCase()
  if (!q) return skills
  const scored: Array<{ skill: SkillInfo; rank: number; index: number }> = []
  for (let i = 0; i < skills.length; i += 1) {
    const rank = matchRank(skills[i], q)
    if (rank >= 0) {
      scored.push({ skill: skills[i], rank, index: i })
    }
  }
  scored.sort((a, b) => a.rank - b.rank || a.index - b.index)
  return scored.map((entry) => entry.skill)
}

/** Replaces the active `/token` with `/<slug> ` and returns the next value + caret offset. */
export function applySlashSkillSelection(
  text: string,
  token: SlashSkillToken,
  slug: string,
): { value: string; caret: number } {
  const before = text.slice(0, token.start)
  const after = text.slice(token.end)
  const hasTrailingSpace = after.length > 0 && WHITESPACE_RE.test(after[0])
  const inserted = hasTrailingSpace ? `/${slug}` : `/${slug} `
  return {
    value: `${before}${inserted}${after}`,
    caret: before.length + inserted.length + (hasTrailingSpace ? 1 : 0),
  }
}
