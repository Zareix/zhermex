import Foundation
import Testing

@testable import ZhermexCore

@Suite("ProfileUpdate")
struct ProfileUpdateTests {
  @Test("Encodes tri-state avatar patch cleanly (unchanged, resetToAuto, set)")
  func encodesTriStateAvatarPatch() throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]

    let unchanged = try encoder.encode(
      UpdateProfileRequest(displayName: "Work", avatar: .unchanged)
    )
    let unchangedJson = try #require(String(data: unchanged, encoding: .utf8))
    #expect(unchangedJson == #"{"display_name":"Work"}"#)

    let reset = try encoder.encode(
      UpdateProfileRequest(displayName: "Work", avatar: .resetToAuto)
    )
    let resetJson = try #require(String(data: reset, encoding: .utf8))
    #expect(resetJson == #"{"avatar":null,"display_name":"Work"}"#)

    let custom = ProfileAvatar(
      bot: "cat",
      color: "#EAA06F",
      shading: "plastic",
      hat: "beret",
      glasses: "round",
      headphones: true,
      bowTie: true,
      face: "mouth"
    )
    let set = try encoder.encode(
      UpdateProfileRequest(displayName: "Cat", avatar: .set(custom))
    )
    let setDict = try JSONSerialization.jsonObject(with: set) as? [String: Any]
    #expect(setDict?["display_name"] as? String == "Cat")
    let avatarDict = setDict?["avatar"] as? [String: Any]
    #expect(avatarDict?["bot"] as? String == "cat")
    #expect(avatarDict?["color"] as? String == "#EAA06F")
    #expect(avatarDict?["bow_tie"] as? Bool == true)
    #expect(avatarDict?["headphones"] as? Bool == true)
  }
}
