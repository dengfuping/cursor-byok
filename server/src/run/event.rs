//! Defines Run events and terminal outcomes.

use std::time::Duration;

use tokio::sync::oneshot;

use crate::model::{CheckpointId, ToolCall, ToolRoundId, Usage};

/// A provider-side model call failure. HTTP failures keep the status and
/// `Retry-After` the provider returned so retry policy does not have to
/// re-parse the rendered message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderFailure {
    pub message: String,
    pub status: Option<u16>,
    pub retry_after_seconds: Option<u64>,
}

impl ProviderFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            status: None,
            retry_after_seconds: None,
        }
    }
}

impl From<&str> for ProviderFailure {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl From<String> for ProviderFailure {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunFailure {
    Protocol(String),
    Provider(ProviderFailure),
    Store(String),
    Client(String),
}

impl RunFailure {
    pub fn category(&self) -> &'static str {
        match self {
            Self::Protocol(_) => "protocol",
            Self::Provider(_) => "provider",
            Self::Store(_) => "store",
            Self::Client(_) => "client",
        }
    }
}

impl From<crate::Error> for RunFailure {
    fn from(error: crate::Error) -> Self {
        use crate::Error;
        match error {
            Error::Protocol(message) | Error::Config(message) => Self::Protocol(message),
            Error::Provider(message) => Self::Provider(message.into()),
            Error::ProviderHttp(response) => Self::Provider(ProviderFailure {
                message: response.to_string(),
                status: Some(response.status),
                retry_after_seconds: response.retry_after_seconds,
            }),
            Error::Store(message) => Self::Store(message),
            Error::Cancelled => Self::Client("run was cancelled".into()),
            Error::Http(error) => Self::Provider(error.to_string().into()),
            Error::Database(error) => Self::Store(error.to_string()),
            Error::Migration(error) => Self::Store(error.to_string()),
            Error::MigrationTimeout {
                stage,
                timeout_seconds,
            } => Self::Store(format!(
                "database migration stage '{stage}' timed out after {timeout_seconds} seconds"
            )),
            Error::Io(error) => Self::Store(error.to_string()),
            Error::Decode(error) => Self::Protocol(error.to_string()),
            Error::Encode(error) => Self::Protocol(error.to_string()),
            Error::Json(error) => Self::Protocol(error.to_string()),
            Error::RunNotFound(run_id) => Self::Store(format!("run not found: {run_id}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    Completed,
    Cancelled,
    Failed(RunFailure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitCause {
    InitialMessages,
    ToolRoundStarted(ToolRoundId),
    ToolResult { call_id: String, interrupted: bool },
    FinalTurn,
    Compaction { summary: String },
    RuntimeEvent { event_id: String },
}

#[derive(Debug)]
pub enum CommitBarrier {
    None,
    BeforeContinue(oneshot::Sender<std::result::Result<(), String>>),
}

impl CommitBarrier {
    pub fn before_continue() -> (Self, oneshot::Receiver<std::result::Result<(), String>>) {
        let (sender, receiver) = oneshot::channel();
        (Self::BeforeContinue(sender), receiver)
    }

    pub fn is_required(&self) -> bool {
        matches!(self, Self::BeforeContinue(_))
    }

    pub fn complete(self, result: std::result::Result<(), String>) {
        if let Self::BeforeContinue(sender) = self {
            let _ = sender.send(result);
        }
    }
}

#[derive(Debug)]
pub struct MessagesCommitted {
    pub checkpoint_id: CheckpointId,
    pub tool_round_version: u64,
    pub cause: CommitCause,
    pub barrier: CommitBarrier,
}

#[derive(Debug)]
pub enum RunEvent {
    AutoCompactionStarted,
    AutoCompactionCompleted,
    CycleInterrupted,
    ModelAttemptFailed {
        attempt: u32,
        message: String,
    },
    TextStart,
    TextDelta(String),
    TextEnd,
    ThinkingStart,
    ThinkingDelta(String),
    ThinkingEnd {
        duration: Duration,
    },
    ToolCallStart {
        index: usize,
        call_id: String,
        name: String,
        model_call_id: String,
    },
    ToolCallArgumentsDelta {
        index: usize,
        delta: String,
    },
    ToolCallEnd {
        index: usize,
    },
    UsageSnapshot(Usage),
    Usage(Usage),
    ExecuteToolRound {
        round_id: ToolRoundId,
        calls: Vec<ToolCall>,
    },
    MessagesCommitted(MessagesCommitted),
    Ended(RunOutcome),
}
