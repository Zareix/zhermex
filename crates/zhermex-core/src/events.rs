use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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
    },
    MessageCommitted {
        message_id: String,
        role: MessageRole,
    },
    ContextCompacted {
        compacted_messages: usize,
        summary_chars: usize,
    },
    RunCompleted {
        usage: Option<TokenUsage>,
    },
    RunFailed {
        error: String,
    },
    RunCancelled,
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
            Self::RunCompleted { .. } => "run_completed",
            Self::RunFailed { .. } => "run_failed",
            Self::RunCancelled => "run_cancelled",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::RunCompleted { .. } | Self::RunFailed { .. } | Self::RunCancelled
        )
    }
}
