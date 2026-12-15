use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::secrets::SecretResolutionStatus;
use crate::traits::{MessageRole, TokenUsage};

/// Typed event emitted during a session run, persisted in SQLite (`run_events`)
/// and fanned out live over SSE.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionEvent {
    pub seq: i64,
    pub run_id: String,
    pub session_id: String,
    pub timestamp: String,
    #[serde(flatten)]
    pub kind: RunEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunEventKind {
    RunStarted {
        model: String,
    },
    ThinkingDelta {
        delta: String,
    },
    TextDelta {
        delta: String,
    },
    ToolStarted {
        tool_call_id: String,
        name: String,
        arguments: serde_json::Value,
    },
    ToolOutput {
        tool_call_id: String,
        chunk: String,
    },
    ToolFinished {
        tool_call_id: String,
        content: String,
        is_error: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    MessageCommitted {
        message_id: String,
        role: MessageRole,
    },
    ContextCompacted {
        compacted_messages: usize,
        summary_chars: usize,
        /// Last message present in the session at the moment compaction ran
        /// (visual checkpoint anchor).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_message_id: Option<String>,
        /// Last message folded into the persisted summary (`summary_through_message_id`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        through_message_id: Option<String>,
    },
    SessionUpdated {
        target_session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archived: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_override: Option<Option<String>>,
    },
    SessionDeleted {
        target_session_id: String,
    },
    RunCompleted {
        usage: Option<TokenUsage>,
        /// Server-measured wall-clock duration of the whole turn (user message ->
        /// final assistant response, all LLM calls and tool iterations included).
        /// Absent on events persisted before this field existed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    RunFailed {
        error: String,
    },
    RunCancelled,
    /// A user message was injected into the active run (steering).
    RunSteered {
        message_id: String,
    },
    /// A user message was added to the durable per-session queue while a run was active.
    MessageQueued {
        message_id: String,
        position: i64,
    },
    /// A queued message was dequeued to start the next run.
    MessageDequeued {
        message_id: String,
        position: i64,
    },
    /// The last queued message of the session was dequeued.
    QueueDrained {
        message_id: String,
        position: i64,
    },
    /// The agent requested a secret value from the user via `request_secret` (never contains the value).
    SecretRequested {
        request_id: String,
        label: String,
        description: String,
        name: String,
    },
    /// A pending `request_secret` prompt reached a terminal state (never contains the value).
    SecretResolved {
        request_id: String,
        name: String,
        status: SecretResolutionStatus,
    },
}

impl RunEventKind {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::RunStarted { .. } => "run_started",
            Self::ThinkingDelta { .. } => "thinking_delta",
            Self::TextDelta { .. } => "text_delta",
            Self::ToolStarted { .. } => "tool_started",
            Self::ToolOutput { .. } => "tool_output",
            Self::ToolFinished { .. } => "tool_finished",
            Self::MessageCommitted { .. } => "message_committed",
            Self::ContextCompacted { .. } => "context_compacted",
            Self::SessionUpdated { .. } => "session_updated",
            Self::SessionDeleted { .. } => "session_deleted",
            Self::RunCompleted { .. } => "run_completed",
            Self::RunFailed { .. } => "run_failed",
            Self::RunCancelled => "run_cancelled",
            Self::RunSteered { .. } => "run_steered",
            Self::MessageQueued { .. } => "message_queued",
            Self::MessageDequeued { .. } => "message_dequeued",
            Self::QueueDrained { .. } => "queue_drained",
            Self::SecretRequested { .. } => "secret_requested",
            Self::SecretResolved { .. } => "secret_resolved",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::RunCompleted { .. } | Self::RunFailed { .. } | Self::RunCancelled
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_completed_serializes_duration_ms() {
        let kind = RunEventKind::RunCompleted {
            usage: None,
            duration_ms: Some(42_000),
        };
        let json = serde_json::to_value(&kind).unwrap();
        assert_eq!(json["type"], "run_completed");
        assert_eq!(json["duration_ms"], 42_000);
        assert!(json["usage"].is_null());

        let back: RunEventKind = serde_json::from_value(json).unwrap();
        assert!(matches!(
            back,
            RunEventKind::RunCompleted {
                duration_ms: Some(42_000),
                ..
            }
        ));
    }

    #[test]
    fn legacy_run_completed_without_duration_still_deserializes() {
        let back: RunEventKind =
            serde_json::from_str(r#"{"type":"run_completed","usage":null}"#).unwrap();
        assert!(matches!(
            back,
            RunEventKind::RunCompleted {
                duration_ms: None,
                ..
            }
        ));
        // And `None` is omitted on the wire.
        let json = serde_json::to_value(&back).unwrap();
        assert!(json.get("duration_ms").is_none());
    }

    #[test]
    fn steer_and_queue_events_roundtrip() {
        for kind in [
            RunEventKind::RunSteered {
                message_id: "m1".into(),
            },
            RunEventKind::MessageQueued {
                message_id: "m2".into(),
                position: 3,
            },
            RunEventKind::MessageDequeued {
                message_id: "m2".into(),
                position: 3,
            },
            RunEventKind::QueueDrained {
                message_id: "m2".into(),
                position: 3,
            },
            RunEventKind::SecretRequested {
                request_id: "sec_1".into(),
                label: "Wi-Fi".into(),
                description: "Connect".into(),
                name: "WIFI_PASSWORD".into(),
            },
            RunEventKind::SecretResolved {
                request_id: "sec_1".into(),
                name: "WIFI_PASSWORD".into(),
                status: SecretResolutionStatus::Provided,
            },
        ] {
            let json = serde_json::to_value(&kind).unwrap();
            let back: RunEventKind = serde_json::from_value(json).unwrap();
            assert_eq!(back.event_type(), kind.event_type());
        }
    }
}
