use thiserror::Error;

/// Errors returned by `trace-core`.
#[derive(Debug, Error)]
pub enum TraceError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON parse/serialize error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Unsupported .vyltrace schema_version '{0}' (expected '1.0.0')")]
    UnsupportedSchema(String),

    #[error("Empty trace: no timelines present")]
    EmptyTrace,

    #[error("Timeline #{0:02} not found")]
    TimelineNotFound(u64),

    #[error("Tick t={tick} not found in timeline #{timeline_id:02}")]
    TickNotFound { timeline_id: u64, tick: i64 },

    #[error("No tick matching hash '{0}'")]
    HashNotFound(String),

    #[error("Invalid breakpoint expression '{0}': {1}")]
    InvalidBreakpoint(String, String),

    #[error("Invalid query '{0}': {1}")]
    InvalidQuery(String, String),

    #[error("Invalid watch expression '{0}': {1}")]
    InvalidWatch(String, String),

    #[error("Invalid NDJSON event on line {line}: {message}")]
    InvalidNdjson { line: usize, message: String },
}
