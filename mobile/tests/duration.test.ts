import { describe, expect, test } from "bun:test";
import type { MessageRecord, RunRecord } from "../src/api/types";
import {
  formatElapsedSince,
  formatTurnDuration,
  turnDurationLabelsByMessage,
} from "../src/lib/duration";

function run(id: string, status: string, duration_ms: number | null): RunRecord {
  return {
    id,
    session_id: "s",
    status,
    started_at: "2026-01-01T00:00:00Z",
    finished_at: null,
    error: null,
    last_seq: 0,
    model_used: null,
    usage: null,
    duration_ms,
  };
}

function msg(id: string, role: MessageRecord["role"], run_id: string | null): MessageRecord {
  return { id, session_id: "s", run_id, role, parts: [], usage: null, created_at: "" };
}

describe("formatTurnDuration", () => {
  test("formats sub-second, seconds, minutes, and hours", () => {
    expect(formatTurnDuration(800)).toBe("0.8s");
    expect(formatTurnDuration(12_400)).toBe("12s");
    expect(formatTurnDuration(65_000)).toBe("1m 05s");
    expect(formatTurnDuration(3_720_000)).toBe("1h 02m");
    expect(formatTurnDuration(-5)).toBe("0.0s");
  });

  test("live elapsed ticks in whole seconds and clamps clock skew", () => {
    expect(formatElapsedSince(1_000, 1_500)).toBe("0s");
    expect(formatElapsedSince(1_000, 13_999)).toBe("12s");
    expect(formatElapsedSince(5_000, 1_000)).toBe("0s");
  });
});

describe("turnDurationLabelsByMessage", () => {
  const messages = [
    msg("u1", "user", "r1"),
    msg("a1", "assistant", "r1"),
    msg("t1", "tool", "r1"),
    msg("a2", "assistant", "r1"),
    msg("u2", "user", "r2"),
    msg("a3", "assistant", "r2"),
    msg("u3", "user", "r3"),
    msg("a4", "assistant", "r3"),
  ];

  test("labels the last assistant message of each finished turn only", () => {
    const labels = turnDurationLabelsByMessage(
      [run("r1", "completed", 42_000), run("r2", "cancelled", 3_000), run("r3", "failed", 1_000)],
      messages,
      null,
      null,
    );
    expect(labels.get("a2")).toBe("Took 42s");
    expect(labels.has("a1")).toBe(false);
    expect(labels.get("a3")).toBe("Stopped after 3s");
    expect(labels.get("a4")).toBe("Failed after 1s");
  });

  test("skips the active run and uses the live event duration before refetch", () => {
    const labels = turnDurationLabelsByMessage(
      [run("r1", "completed", 42_000), run("r2", "running", null)],
      messages,
      "r2",
      null,
    );
    expect(labels.has("a3")).toBe(false);

    const afterCompletion = turnDurationLabelsByMessage(
      [run("r1", "completed", 42_000), run("r2", "running", null)],
      messages,
      null,
      { runId: "r2", durationMs: 7_000 },
    );
    expect(afterCompletion.get("a3")).toBe("Took 7s");
  });
});
