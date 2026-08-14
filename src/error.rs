use crate::ids::{AuthoringId, ResourceId, RuntimeHandle};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub type AuraliaResult<T> = Result<T, AuraliaError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticClass {
    Recoverable,
    InstanceFatal,
    RuntimeFatal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: u32,
    pub classification: DiagnosticClass,
    pub runtime_sample_time: u64,
    pub resource_id: Option<ResourceId>,
    pub runtime_handle: Option<RuntimeHandle>,
    pub authoring_id: Option<AuthoringId>,
    pub message_template_id: u32,
    pub numeric_context: [i64; 4],
}

#[derive(Debug, Error)]
pub enum AuraliaError {
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("invalid UUIDv7: {0}")]
    InvalidUuid(String),
    #[error("queue full")]
    QueueFull,
    #[error("resource pool exhausted: {0}")]
    ResourceExhausted(&'static str),
    #[error("stale or invalid handle")]
    InvalidHandle,
    #[error("unsupported feature {0}")]
    UnsupportedFeature(u32),
    #[error("bank validation failed: {0}")]
    InvalidBank(String),
    #[error("structured payload is not canonical ASD1: {0}")]
    InvalidStructuredData(String),
    #[error("source diagnostic {code}: {message}")]
    Source { code: &'static str, message: String },
    #[error("revision conflict for {0}")]
    RevisionConflict(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("asynchronous I/O was canceled")]
    Canceled,
    #[error("asynchronous I/O provider failed")]
    IoProvider,
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("TOML decode error: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("internal runtime error: {0}")]
    Internal(String),
}
