@preconcurrency import ActivityKit
import Foundation
import Observation
import ZhermexCore

private final class ActivityHandle: @unchecked Sendable {
  let activity: Activity<RunActivityAttributes>

  init(_ activity: Activity<RunActivityAttributes>) {
    self.activity = activity
  }
}

@Observable
final class LiveActivityManager {
  static let shared = LiveActivityManager()

  private(set) var isEnabled: Bool

  private let api: ZhermexAPIClient
  private let settings: SettingsStore
  private var activities: [String: ActivityHandle] = [:]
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
    profileAvatar: ProfileAvatar? = nil,
    startedAt: Date = Date()
  ) async -> Activity<RunActivityAttributes>? {
    guard isEnabled else { return nil }
    if let existing = activities[runId] {
      await updateSessionTitle(sessionId: sessionId, title: sessionTitle)
      return existing.activity
    }
    guard ActivityAuthorizationInfo().areActivitiesEnabled else { return nil }
    let title = String(sessionTitle.prefix(80))

    // Adopt an existing activity for the same run (e.g. orphan from relaunch).
    if let existing = Activity<RunActivityAttributes>.activities.first(where: {
      $0.attributes.sessionId == sessionId && $0.attributes.runId == runId
    }) {
      activities[runId] = ActivityHandle(existing)
      states[runId] = existing.content.state
      observePushToken(activity: existing, runId: runId)
      if let tokenData = existing.pushToken {
        await registerToken(tokenData, runId: runId)
      }
      await updateSessionTitle(sessionId: sessionId, title: sessionTitle)
      return existing
    }

    // At most one Live Activity per session: dismiss any prior run's activity
    // (including orphans from a previous launch) before creating the new one.
    await dismissSessionActivities(
      sessionId: sessionId,
      phase: .cancelled,
      finalState: "Replaced"
    )

    let attributes = RunActivityAttributes(
      sessionId: sessionId,
      profileSlug: profileSlug,
      startedAt: startedAt.timeIntervalSince1970,
      runId: runId,
      avatar: profileAvatar
    )
    let initial = RunActivityAttributes.ContentState(phase: .thinking, sessionTitle: title)
    do {
      let activity = try Activity.request(
        attributes: attributes,
        content: ActivityContent(state: initial, staleDate: Self.nextStaleDate()),
        pushType: .token
      )
      activities[runId] = ActivityHandle(activity)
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
    profileSlug: String,
    profileAvatar: ProfileAvatar? = nil
  ) async {
    guard isEnabled else { return }
    let effectiveSessionId = event.sessionId.isEmpty ? sessionId : event.sessionId
    switch event.payload {
    case .runStarted:
      if activities[event.runId] == nil {
        await startRun(
          runId: event.runId,
          sessionId: effectiveSessionId,
          sessionTitle: sessionTitle,
          profileSlug: profileSlug,
          profileAvatar: profileAvatar,
          startedAt: parseTimestamp(event.timestamp) ?? Date()
        )
      }
      await update(runId: event.runId, phase: .thinking)
    case .sessionUpdated(let targetSessionId, let title, _, _, _):
      if let title {
        await updateSessionTitle(sessionId: targetSessionId, title: title)
      }
    case .thinkingDelta:
      await update(runId: event.runId, phase: .thinking)
    case .toolStarted(_, let name, _):
      await update(runId: event.runId, phase: .tool, activeTool: name, incrementSteps: true)
    case .textDelta:
      await update(runId: event.runId, phase: .streaming)
    case .runCompleted:
      await end(
        runId: event.runId,
        sessionId: effectiveSessionId,
        phase: .completed,
        finalState: "Completed"
      )
    case .runFailed:
      await end(
        runId: event.runId,
        sessionId: effectiveSessionId,
        phase: .failed,
        finalState: "Failed"
      )
    case .runCancelled:
      await end(
        runId: event.runId,
        sessionId: effectiveSessionId,
        phase: .cancelled,
        finalState: "Cancelled"
      )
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

  /// Local manual rename or stream `sessionUpdated` title propagation.
  func updateSessionTitle(sessionId: String, title: String) async {
    let trimmed = String(title.prefix(80))
    for (runId, handle) in activities
    where handle.activity.attributes.sessionId == sessionId {
      var next = states[runId] ?? handle.activity.content.state
      guard next.sessionTitle != trimmed else { continue }
      next.sessionTitle = trimmed
      states[runId] = next
      await Self.updateActivity(handle, state: next)
    }
  }

  /// Reconciles one session against the authoritative `active_run` snapshot.
  func reconcileSession(
    sessionId: String,
    activeRun: RunRecord?,
    lastRunStatus: String?,
    sessionTitle: String,
    profileSlug: String,
    profileAvatar: ProfileAvatar? = nil
  ) async {
    guard isEnabled else { return }
    if let activeRun, activeRun.finishedAt == nil {
      await startRun(
        runId: activeRun.id,
        sessionId: sessionId,
        sessionTitle: sessionTitle,
        profileSlug: profileSlug,
        profileAvatar: profileAvatar,
        startedAt: parseTimestamp(activeRun.startedAt) ?? Date()
      )
    } else {
      let (phase, label) = Self.terminalState(for: lastRunStatus ?? "completed")
      await endForSession(
        sessionId: sessionId,
        phase: phase,
        finalState: label,
        dismissalPolicy: .immediate,
        includeTerminal: false
      )
    }
  }

  /// Closes Live Activities whose session no longer has an active run. Called
  /// on launch and when returning to the foreground to clean up orphans.
  func reconcileOrphans() async {
    guard isEnabled else { return }
    let sessionIds = Set(
      Activity<RunActivityAttributes>.activities
        .filter { !$0.content.state.phase.isTerminal }
        .map(\.attributes.sessionId)
    )
    for sessionId in sessionIds {
      guard
        let activity = Activity<RunActivityAttributes>.activities.first(where: {
          $0.attributes.sessionId == sessionId && !$0.content.state.phase.isTerminal
        })
      else { continue }
      let profileSlug = activity.attributes.profileSlug
      do {
        let detail = try await api.getSession(
          id: sessionId,
          profileSlug: profileSlug.isEmpty ? nil : profileSlug
        )
        if let activeRun = detail.activeRun, activeRun.finishedAt == nil {
          continue
        }
        let (phase, label) = Self.terminalState(for: detail.runs?.last?.status ?? "completed")
        await endForSession(
          sessionId: sessionId,
          phase: phase,
          finalState: label,
          dismissalPolicy: .immediate,
          includeTerminal: false
        )
      } catch let error as APIClientError where error.status == 404 || error.status == 403 {
        await endForSession(
          sessionId: sessionId,
          phase: .cancelled,
          finalState: "Ended",
          dismissalPolicy: .immediate,
          includeTerminal: false
        )
      } catch {
        // Offline: leave the activity for the next foreground/APNs update.
      }
    }
  }

  /// Profile-wide `/api/v1/events` snapshots close orphaned activities.
  func handleActivitySnapshot(sessionId: String, isRunning: Bool) async {
    guard isEnabled, !isRunning else { return }
    await endForSession(
      sessionId: sessionId,
      phase: .completed,
      finalState: "Completed",
      includeTerminal: false
    )
  }

  func endForSession(
    sessionId: String,
    phase: RunActivityPhase,
    finalState: String,
    dismissalPolicy: ActivityUIDismissalPolicy? = nil,
    includeTerminal: Bool = true
  ) async {
    let policy = dismissalPolicy ?? Self.defaultDismissalPolicy()
    let mapped = activities.filter { $0.value.activity.attributes.sessionId == sessionId }
    for (runId, handle) in mapped {
      tokenTasks.removeValue(forKey: runId)?.cancel()
      let current = states.removeValue(forKey: runId) ?? handle.activity.content.state
      activities.removeValue(forKey: runId)
      if !includeTerminal && current.phase.isTerminal { continue }
      let next = Self.terminalState(current, phase: phase, finalState: finalState)
      await Self.endActivity(handle, state: next, dismissalPolicy: policy)
    }
    for activity in Activity<RunActivityAttributes>.activities
    where activity.attributes.sessionId == sessionId {
      let current = activity.content.state
      if !includeTerminal && current.phase.isTerminal { continue }
      let next = Self.terminalState(current, phase: phase, finalState: finalState)
      await Self.endActivity(ActivityHandle(activity), state: next, dismissalPolicy: policy)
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
    for (handle, state) in current {
      await Self.endActivity(handle, state: state, dismissalPolicy: .immediate)
    }
    for activity in Activity<RunActivityAttributes>.activities {
      await Self.endActivity(
        ActivityHandle(activity),
        state: terminal,
        dismissalPolicy: .immediate
      )
    }
  }

  private func dismissSessionActivities(
    sessionId: String,
    phase: RunActivityPhase,
    finalState: String
  ) async {
    let mapped = activities.filter { $0.value.activity.attributes.sessionId == sessionId }
    for (runId, handle) in mapped {
      tokenTasks.removeValue(forKey: runId)?.cancel()
      let current = states.removeValue(forKey: runId) ?? handle.activity.content.state
      activities.removeValue(forKey: runId)
      let next = Self.terminalState(current, phase: phase, finalState: finalState)
      await Self.endActivity(handle, state: next, dismissalPolicy: .immediate)
    }
    for activity in Activity<RunActivityAttributes>.activities
    where activity.attributes.sessionId == sessionId {
      let next = Self.terminalState(activity.content.state, phase: phase, finalState: finalState)
      await Self.endActivity(ActivityHandle(activity), state: next, dismissalPolicy: .immediate)
    }
  }

  private nonisolated static func nextStaleDate() -> Date {
    Date().addingTimeInterval(120)
  }

  private nonisolated static func defaultDismissalPolicy() -> ActivityUIDismissalPolicy {
    .after(Date().addingTimeInterval(300))
  }

  private nonisolated static func updateActivity(
    _ handle: ActivityHandle,
    state: RunActivityAttributes.ContentState
  ) async {
    await handle.activity.update(ActivityContent(state: state, staleDate: nextStaleDate()))
  }

  private nonisolated static func endActivity(
    _ handle: ActivityHandle,
    state: RunActivityAttributes.ContentState,
    dismissalPolicy: ActivityUIDismissalPolicy
  ) async {
    await handle.activity.end(
      ActivityContent(state: state, staleDate: nextStaleDate()),
      dismissalPolicy: dismissalPolicy
    )
  }

  private nonisolated static func terminalState(
    _ current: RunActivityAttributes.ContentState?,
    phase: RunActivityPhase,
    finalState: String
  ) -> RunActivityAttributes.ContentState {
    var next = current ?? RunActivityAttributes.ContentState(phase: phase)
    next.phase = phase
    next.activeTool = nil
    next.completedAt = Date().timeIntervalSince1970
    next.finalState = finalState
    return next
  }

  private nonisolated static func terminalState(
    for status: String
  ) -> (RunActivityPhase, String) {
    switch status.lowercased() {
    case "completed", "complete":
      return (.completed, "Completed")
    case "failed", "error":
      return (.failed, "Failed")
    case "cancelled", "canceled":
      return (.cancelled, "Cancelled")
    default:
      return (.cancelled, "Ended")
    }
  }

  private func update(
    runId: String,
    phase: RunActivityPhase,
    activeTool: String? = nil,
    incrementSteps: Bool = false
  ) async {
    guard let handle = activities[runId] else { return }
    var next = states[runId] ?? handle.activity.content.state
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
    await Self.updateActivity(handle, state: next)
  }

  private func end(
    runId: String,
    sessionId: String?,
    phase: RunActivityPhase,
    finalState: String,
    dismissalPolicy: ActivityUIDismissalPolicy? = nil
  ) async {
    let policy = dismissalPolicy ?? Self.defaultDismissalPolicy()
    tokenTasks.removeValue(forKey: runId)?.cancel()
    if let handle = activities.removeValue(forKey: runId) {
      let current = states.removeValue(forKey: runId) ?? handle.activity.content.state
      let next = Self.terminalState(current, phase: phase, finalState: finalState)
      await Self.endActivity(handle, state: next, dismissalPolicy: policy)
      return
    }
    states.removeValue(forKey: runId)
    // Terminal event for an activity not tracked in-memory (e.g. after relaunch).
    if let sessionId {
      await endForSession(
        sessionId: sessionId,
        phase: phase,
        finalState: finalState,
        dismissalPolicy: policy,
        includeTerminal: false
      )
    }
  }

  private func observePushToken(activity: Activity<RunActivityAttributes>, runId: String) {
    tokenTasks[runId]?.cancel()
    tokenTasks[runId] = Task { [weak self] in
      for await tokenData in activity.pushTokenUpdates {
        if Task.isCancelled { break }
        await self?.registerToken(tokenData, runId: runId)
      }
    }
  }

  private func registerToken(_ tokenData: Data, runId: String) async {
    let token = ApnsHelpers.hexToken(from: tokenData)
    do {
      let response = try await api.registerLiveActivityToken(
        runId: runId,
        token: token,
        environment: PushNotificationManager.currentApnsEnvironment
      )
      if !response.registered {
        let (phase, label) = Self.terminalState(for: response.runStatus ?? "cancelled")
        await end(
          runId: runId,
          sessionId: response.sessionId,
          phase: phase,
          finalState: label,
          dismissalPolicy: .immediate
        )
      }
    } catch let error as APIClientError where error.status == 404 || error.status == 410 {
      let sessionId = activities[runId]?.activity.attributes.sessionId
      await end(
        runId: runId,
        sessionId: sessionId,
        phase: .cancelled,
        finalState: "Ended",
        dismissalPolicy: .immediate
      )
    } catch {
      // Transient network error: the stale fallback still protects the UI.
    }
  }

  private func parseTimestamp(_ raw: String) -> Date? {
    if let date = try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }
}
