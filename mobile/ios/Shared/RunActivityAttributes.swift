import ActivityKit
import Foundation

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
    public var activeTool: String?
    public var stepCount: Int
    public var completedAt: Double?
    public var finalState: String?

    public init(
      phase: RunActivityPhase,
      activeTool: String? = nil,
      stepCount: Int = 0,
      completedAt: Double? = nil,
      finalState: String? = nil
    ) {
      self.phase = phase
      self.activeTool = activeTool
      self.stepCount = stepCount
      self.completedAt = completedAt
      self.finalState = finalState
    }
  }

  public var sessionId: String
  public var profileSlug: String
  public var sessionTitle: String
  public var startedAt: Double

  public init(
    sessionId: String,
    profileSlug: String,
    sessionTitle: String,
    startedAt: Double
  ) {
    self.sessionId = sessionId
    self.profileSlug = profileSlug
    self.sessionTitle = sessionTitle
    self.startedAt = startedAt
  }
}
