import ActivityKit
import Foundation
import Observation
import ZhermexCore

@Observable
final class LiveActivityManager {
  static let shared = LiveActivityManager()

  private(set) var isEnabled: Bool

  private let api: ZhermexAPIClient
  private let settings: SettingsStore
  private var activities: [String: Activity<RunActivityAttributes>] = [:]
  private var states: [String: RunActivityAttributes.ContentState] = [:]
  private var tokenTasks: [String: Task<Void, Never>] = [:]

  init(api: ZhermexAPIClient = .shared, settings: SettingsStore = .shared) {
    self.api = api
    self.settings = settings
    self.isEnabled = settings.isLiveActivitiesEnabled()
  }

  func setEnabled(_ enabled: Bool) async {
    isEnabled = enabled
    settings.setLiveActivitiesEnabled(enabled)
    if !enabled {
      await endAll()
    }
  }

  @discardableResult
  func startRun(
    runId: String,
    sessionId: String,
    sessionTitle: String,
    profileSlug: String,
    startedAt: Date = Date()
  ) -> Activity<RunActivityAttributes>? {
    guard isEnabled else { return nil }
    if let existing = activities[runId] {
      return existing
    }
    guard ActivityAuthorizationInfo().areActivitiesEnabled else { return nil }

    let attributes = RunActivityAttributes(
      sessionId: sessionId,
      profileSlug: profileSlug,
      sessionTitle: String(sessionTitle.prefix(80)),
      startedAt: startedAt.timeIntervalSince1970
    )
    let initial = RunActivityAttributes.ContentState(phase: .thinking)
    do {
      let activity = try Activity.request(
        attributes: attributes,
        content: ActivityContent(state: initial, staleDate: nil),
        pushType: .token
      )
      activities[runId] = activity
      states[runId] = initial
      observePushToken(activity: activity, runId: runId)
      return activity
    } catch {
      return nil
    }
  }

  func handle(
    event: SessionEvent,
    sessionId: String,
    sessionTitle: String,
    profileSlug: String
  ) async {
    guard isEnabled else { return }
    switch event.payload {
    case .runStarted:
      if activities[event.runId] == nil {
        startRun(
          runId: event.runId,
          sessionId: event.sessionId.isEmpty ? sessionId : event.sessionId,
          sessionTitle: sessionTitle,
          profileSlug: profileSlug,
          startedAt: parseTimestamp(event.timestamp) ?? Date()
        )
      }
      await update(runId: event.runId, phase: .thinking)
    case .thinkingDelta:
      await update(runId: event.runId, phase: .thinking)
    case .toolStarted(_, let name, _):
      await update(runId: event.runId, phase: .tool, activeTool: name, incrementSteps: true)
    case .textDelta:
      await update(runId: event.runId, phase: .streaming)
    case .runCompleted:
      await end(runId: event.runId, phase: .completed, finalState: "Completed")
    case .runFailed:
      await end(runId: event.runId, phase: .failed, finalState: "Failed")
    case .runCancelled:
      await end(runId: event.runId, phase: .cancelled, finalState: "Cancelled")
    case .sessionDeleted(let targetSessionId):
      await endForSession(
        sessionId: targetSessionId,
        phase: .cancelled,
        finalState: "Cancelled"
      )
    default:
      break
    }
  }

  func endAll() async {
    for task in tokenTasks.values {
      task.cancel()
    }
    tokenTasks.removeAll()
    let terminal = RunActivityAttributes.ContentState(
      phase: .cancelled,
      completedAt: Date().timeIntervalSince1970,
      finalState: "Cancelled"
    )
    let current = activities.map { ($0.value, states[$0.key] ?? terminal) }
    activities.removeAll()
    states.removeAll()
    for (activity, state) in current {
      await activity.end(
        ActivityContent(state: state, staleDate: nil),
        dismissalPolicy: .immediate
      )
    }
    for activity in Activity<RunActivityAttributes>.activities {
      await activity.end(
        ActivityContent(state: terminal, staleDate: nil),
        dismissalPolicy: .immediate
      )
    }
  }

  private func update(
    runId: String,
    phase: RunActivityPhase,
    activeTool: String? = nil,
    incrementSteps: Bool = false
  ) async {
    guard let activity = activities[runId] else { return }
    var next = states[runId] ?? RunActivityAttributes.ContentState(phase: .thinking)
    if incrementSteps {
      next.stepCount += 1
      next.activeTool = activeTool.map { String($0.prefix(64)) }
      next.phase = .tool
    } else {
      guard next.phase != phase else { return }
      next.phase = phase
      next.activeTool = nil
    }
    states[runId] = next
    await activity.update(ActivityContent(state: next, staleDate: nil))
  }

  private func end(
    runId: String,
    phase: RunActivityPhase,
    finalState: String
  ) async {
    tokenTasks.removeValue(forKey: runId)?.cancel()
    guard let activity = activities.removeValue(forKey: runId) else {
      states.removeValue(forKey: runId)
      return
    }
    var next = states.removeValue(forKey: runId) ?? RunActivityAttributes.ContentState(phase: phase)
    next.phase = phase
    next.activeTool = nil
    next.completedAt = Date().timeIntervalSince1970
    next.finalState = finalState
    await activity.end(
      ActivityContent(state: next, staleDate: nil),
      dismissalPolicy: .after(Date().addingTimeInterval(300))
    )
  }

  private func endForSession(
    sessionId: String,
    phase: RunActivityPhase,
    finalState: String
  ) async {
    let runIds = activities.filter { $0.value.attributes.sessionId == sessionId }.map(\.key)
    for runId in runIds {
      await end(runId: runId, phase: phase, finalState: finalState)
    }
  }

  private func observePushToken(activity: Activity<RunActivityAttributes>, runId: String) {
    tokenTasks[runId]?.cancel()
    tokenTasks[runId] = Task { [weak self] in
      for await tokenData in activity.pushTokenUpdates {
        if Task.isCancelled { break }
        let token = ApnsHelpers.hexToken(from: tokenData)
        guard let self else { break }
        _ = try? await self.api.registerLiveActivityToken(
          runId: runId,
          token: token,
          environment: PushNotificationManager.currentApnsEnvironment
        )
      }
    }
  }

  private func parseTimestamp(_ raw: String) -> Date? {
    if let date = try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }
}
