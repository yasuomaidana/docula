//! # docula-llm
//!
//! Sovereign local-embedded and remote LLM backends with DFA logits masking for `docula`.
//!
//! Provides the [`LlmBackend`] trait and concrete strategies:
//! - [`CandleBackend`]: for GGUF/Safetensors models with Hugging Face Candle.
//! - [`TractBackend`]: for ONNX models with tract.
//! - [`RemoteLlmBackend`]: for models on another machine.
//!
//! None of them runs a model yet (DOC-1201): each returns [`LlmError::NotImplemented`]. Until then, supply your
//! own [`LlmBackend`]. Tests can use `MockLlmBackend`, behind the feature `mock`.

pub mod backend;
pub mod candle;
pub mod error;
#[cfg(any(test, feature = "mock"))]
pub mod mock;
pub mod remote;
mod scaffold;
pub mod tract;

pub use backend::LlmBackend;
pub use candle::CandleBackend;
pub use error::LlmError;
#[cfg(any(test, feature = "mock"))]
pub use mock::MockLlmBackend;
pub use remote::{LlmBackendKind, RemoteLlmBackend};
pub use tract::TractBackend;
