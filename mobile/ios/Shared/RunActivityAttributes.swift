import ActivityKit
import Foundation
import ZhermexCore

nonisolated public enum RunActivityPhase: String, Codable, Sendable, Hashable {
  case thinking
  case tool
  case streaming
  case completed
  case failed
  case cancelled

  public var isTerminal: Bool {
    switch self {
    case .completed, .failed, .cancelled:
      return true
    case .thinking, .tool, .streaming:
      return false
    }
  }
}

nonisolated public struct RunActivityAttributes: ActivityAttributes {
  nonisolated public struct ContentState: Codable, Hashable, Sendable {
    public var phase: RunActivityPhase
    public var sessionTitle: String
    public var activeTool: String?
    public var stepCount: Int
    public var completedAt: Double?
    public var finalState: String?

    enum CodingKeys: String, CodingKey {
      case phase, sessionTitle, activeTool, stepCount, completedAt, finalState
    }

    public init(
      phase: RunActivityPhase,
      sessionTitle: String = "Chat",
      activeTool: String? = nil,
      stepCount: Int = 0,
      completedAt: Double? = nil,
      finalState: String? = nil
    ) {
      self.phase = phase
      self.sessionTitle = sessionTitle
      self.activeTool = activeTool
      self.stepCount = stepCount
      self.completedAt = completedAt
      self.finalState = finalState
    }

    // Tolerates activities archived before the title moved into ContentState.
    public init(from decoder: Decoder) throws {
      let container = try decoder.container(keyedBy: CodingKeys.self)
      self.phase = try container.decode(RunActivityPhase.self, forKey: .phase)
      self.sessionTitle =
        try container.decodeIfPresent(String.self, forKey: .sessionTitle) ?? "Chat"
      self.activeTool = try container.decodeIfPresent(String.self, forKey: .activeTool)
      self.stepCount = try container.decodeIfPresent(Int.self, forKey: .stepCount) ?? 0
      self.completedAt = try container.decodeIfPresent(Double.self, forKey: .completedAt)
      self.finalState = try container.decodeIfPresent(String.self, forKey: .finalState)
    }
  }

  public var sessionId: String
  public var profileSlug: String
  public var startedAt: Double
  public var runId: String?
  public var avatar: ProfileAvatar?

  public init(
    sessionId: String,
    profileSlug: String,
    startedAt: Double,
    runId: String? = nil,
    avatar: ProfileAvatar? = nil
  ) {
    self.sessionId = sessionId
    self.profileSlug = profileSlug
    self.startedAt = startedAt
    self.runId = runId
    self.avatar = avatar
  }
}
