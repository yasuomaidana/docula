use docula_schema::SchemaError;
use thiserror::Error;

/// Errors arising during LLM inference, schema masking, or response decoding.
#[derive(Error, Debug)]
pub enum LlmError {
    /// Schema or grammar compilation failure.
    #[error("Schema error: {0}")]
    Schema(#[from] SchemaError),

    /// An extraction needed a model but no backend was chosen.
    #[error(
        "No LLM backend is configured, and an extraction needs a model. Pass your own `LlmBackend` to the pipeline with `with_llm_backend`; docula has no backend with real inference yet (DOC-1201)"
    )]
    NotConfigured,

    /// The named backend cannot run a model yet, so it has no answer.
    #[error(
        "Backend `{0}`: inference is not implemented yet (DOC-1201). Pass your own `LlmBackend` instead"
    )]
    NotImplemented(&'static str),

    /// Model inference or generation failure.
    #[error("Neural inference failure: {0}")]
    InferenceFailure(String),

    /// Model weights or session not found.
    #[error("Model not found: {0}")]
    ModelNotFound(String),

    /// Maximum context window exceeded.
    #[error("Context window exceeded (max: {max}, actual: {actual})")]
    ContextWindowExceeded {
        /// Maximum allowed tokens.
        max: usize,
        /// Actual prompt token count.
        actual: usize,
    },

    /// A remote backend was asked to run while `zero_data_egress` forbids sending data out.
    #[error("Zero data egress: {0}")]
    EgressDenied(String),

    /// JSON serialization or deserialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}
