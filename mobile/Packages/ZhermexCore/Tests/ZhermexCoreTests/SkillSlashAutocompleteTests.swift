import Foundation
import Testing

@testable import ZhermexCore

@Suite("SkillSlashAutocomplete")
struct SkillSlashAutocompleteTests {
  private let sampleSkills = [
    SkillInfo(
      slug: "devops/dockstack-api",
      name: "dockstack-api",
      description: "Manage Docker stacks cleanly",
      category: "devops"
    ),
    SkillInfo(
      slug: "productivity/our-home",
      name: "Our Home",
      description: "Household operations and chores",
      category: "productivity"
    ),
    SkillInfo(
      slug: "nixos-ops",
      name: "nixos-ops",
      description: "Manage NixOS flakes safely",
      category: nil
    )
  ]

  @Test("Detects slash trigger at start or after whitespace, never in URLs or paths")
  func triggerDetection() throws {
    let bare = try #require(detectSlashSkillToken(in: "/"))
    #expect(bare.query.isEmpty)

    let leading = try #require(detectSlashSkillToken(in: "/devops/dock"))
    #expect(leading.query == "devops/dock")

    let afterSpace = try #require(detectSlashSkillToken(in: "Please use /our"))
    #expect(afterSpace.query == "our")

    let afterNewline = try #require(detectSlashSkillToken(in: "Line 1\n/nix"))
    #expect(afterNewline.query == "nix")

    #expect(detectSlashSkillToken(in: "https://example.com/") == nil)
    #expect(detectSlashSkillToken(in: "foo/bar") == nil)
    #expect(detectSlashSkillToken(in: "/our-home ") == nil)
    #expect(detectSlashSkillToken(in: "") == nil)
  }

  @Test("Filters and ranks skills by slug, short name, display name, and description")
  func filteringAndRanking() {
    #expect(filterSkillsForSlash(sampleSkills, query: "").count == 3)

    let byShort = filterSkillsForSlash(sampleSkills, query: "dock")
    #expect(byShort.map(\.slug) == ["devops/dockstack-api"])

    let byDesc = filterSkillsForSlash(sampleSkills, query: "household")
    #expect(byDesc.map(\.slug) == ["productivity/our-home"])

    let byCategory = filterSkillsForSlash(sampleSkills, query: "devops/dock")
    #expect(byCategory.map(\.slug) == ["devops/dockstack-api"])

    #expect(filterSkillsForSlash(sampleSkills, query: "etc/hosts").isEmpty)
  }

  @Test("Replaces active slash token cleanly without doubling spaces")
  func selectionInsertion() throws {
    let tok1 = try #require(detectSlashSkillToken(in: "/dock"))
    let res1 = applySlashSkillSelection(in: "/dock", token: tok1, slug: "devops/dockstack-api")
    #expect(res1.text == "/devops/dockstack-api ")
    #expect(res1.cursor == res1.text.endIndex)

    let text2 = "check /our now"
    let cursor2 = text2.index(text2.startIndex, offsetBy: 10)
    let tok2 = try #require(detectSlashSkillToken(in: text2, cursor: cursor2))
    let res2 = applySlashSkillSelection(in: text2, token: tok2, slug: "productivity/our-home")
    #expect(res2.text == "check /productivity/our-home now")
  }
}
