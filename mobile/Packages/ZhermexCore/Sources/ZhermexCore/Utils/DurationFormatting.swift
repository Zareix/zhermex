import Foundation

private let posixLocale = Locale(identifier: "en_US_POSIX")

/// Formats a turn duration for the chat UI: `0.8s`, `12s`, `1m 05s`, `1h 02m`.
/// Sub-second values keep one decimal so very fast turns don't read as `0s`.
public func formatTurnDuration(_ ms: Double) -> String {
  let safe = max(0, ms)
  if safe < 1000 {
    return String(format: "%.1fs", locale: posixLocale, safe / 1000.0)
  }
  let totalSeconds = Int(floor(safe / 1000.0))
  if totalSeconds < 60 {
    return "\(totalSeconds)s"
  }
  let hours = totalSeconds / 3600
  let minutes = (totalSeconds % 3600) / 60
  let seconds = totalSeconds % 60
  if hours > 0 {
    return String(format: "%dh %02dm", locale: posixLocale, hours, minutes)
  }
  return String(format: "%dm %02ds", locale: posixLocale, minutes, seconds)
}

/// Live elapsed time (whole seconds) since a start instant, clamped against clock skew.
public func formatElapsedSince(startedAtMs: Double, nowMs: Double) -> String {
  let elapsed = max(0, nowMs - startedAtMs)
  return elapsed < 1000 ? "0s" : formatTurnDuration(floor(elapsed / 1000.0) * 1000.0)
}

public func formatElapsedSince(startedAt: Date, now: Date = Date()) -> String {
  formatElapsedSince(
    startedAtMs: startedAt.timeIntervalSince1970 * 1000.0,
    nowMs: now.timeIntervalSince1970 * 1000.0
  )
}

/// Maps the last assistant message of each finished turn to its final badge label
/// (`Took 42s` / `Stopped after 12s`). Runs without a known duration and the active run
/// are skipped. The `run_completed` event duration fills the gap until the session detail is refetched.
public func turnDurationLabelsByMessage(
  runs: [RunRecord],
  messages: [MessageRecord],
  activeRunId: String?,
  lastCompletion: RunCompletionInfo?
) -> [String: String] {
  var labels: [String: String] = [:]
  for run in runs {
    if run.id == activeRunId { continue }
    if run.status != "completed" && run.status != "cancelled" && run.status != "failed" {
      continue
    }
    let durationMs: Double? =
      if let d = run.durationMs {
        d
      } else if lastCompletion?.runId == run.id {
        lastCompletion?.durationMs
      } else {
        nil
      }
    guard let durationMs else { continue }
    let prefix =
      switch run.status {
      case "cancelled": "Stopped after"
      case "failed": "Failed after"
      default: "Took"
      }
    labels[run.id] = "\(prefix) \(formatTurnDuration(durationMs))"
  }
  if let lastCompletion, lastCompletion.runId != activeRunId, labels[lastCompletion.runId] == nil {
    labels[lastCompletion.runId] = "Took \(formatTurnDuration(lastCompletion.durationMs))"
  }

  var lastAssistantByRun: [String: String] = [:]
  for msg in messages {
    if msg.role == .assistant, let runId = msg.runId {
      lastAssistantByRun[runId] = msg.id
    }
  }

  var byMessage: [String: String] = [:]
  for (runId, label) in labels {
    if let messageId = lastAssistantByRun[runId] {
      byMessage[messageId] = label
    }
  }
  return byMessage
}
