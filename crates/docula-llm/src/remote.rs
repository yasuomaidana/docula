//! Remote backends (`remote-ollama`, `remote-openai`).
//!
//! The HTTP clients are not implemented (real inference is DOC-1201). Whether a remote backend may run at all
//! is not decided here: the pipeline's `zero_data_egress` setting is the single gate
//! (`docula::PipelineConfig::check_backend`), applied to every backend that says it
//! [`is_remote`](LlmBackend::is_remote), at build time and before every generation. A caller that drives a
//! backend directly, without a pipeline, makes that decision itself.

use crate::backend::LlmBackend;
use crate::error::LlmError;
use async_trait::async_trait;

/// The inference engines a pipeline can be configured with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LlmBackendKind {
    /// A canned answer, for tests (feature `mock`).
    Mock,
    /// Local `candle` tensors.
    Candle,
    /// Local `tract` ONNX runtime.
    Tract,
    /// A remote Ollama server.
    RemoteOllama,
    /// A remote OpenAI-compatible API.
    RemoteOpenAi,
}

impl LlmBackendKind {
    /// `true` for backends that send prompts to another machine.
    #[must_use]
    pub const fn is_remote(self) -> bool {
        matches!(self, Self::RemoteOllama | Self::RemoteOpenAi)
    }
}

/// A remote backend that has not got an HTTP client yet: every generation is [`LlmError::NotImplemented`].
#[derive(Clone, Debug)]
pub struct RemoteLlmBackend {
    kind: LlmBackendKind,
    endpoint: String,
}

impl RemoteLlmBackend {
    /// A backend of the remote `kind` at `endpoint`.
    ///
    /// # Errors
    /// Returns [`LlmError::InferenceFailure`] when `kind` is a local backend: it would be reported as remote
    /// while running nothing of that kind.
    pub fn new(kind: LlmBackendKind, endpoint: impl Into<String>) -> Result<Self, LlmError> {
        if !kind.is_remote() {
            return Err(LlmError::InferenceFailure(format!(
                "{kind:?} is not a remote backend"
            )));
        }
        Ok(Self {
            kind,
            endpoint: endpoint.into(),
        })
    }

    /// The address of the model server.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

#[async_trait]
impl LlmBackend for RemoteLlmBackend {
    fn name(&self) -> &'static str {
        match self.kind {
            LlmBackendKind::RemoteOpenAi => "remote-openai",
            _ => "remote-ollama",
        }
    }

    fn is_remote(&self) -> bool {
        true
    }

    /// To be removed with the HTTP client (DOC-1201).
    fn check_ready(&self) -> Result<(), LlmError> {
        Err(LlmError::NotImplemented(self.name()))
    }

    async fn generate_constrained(
        &self,
        _system_prompt: &str,
        _user_prompt: &str,
        _schema: &schemars::Schema,
    ) -> Result<String, LlmError> {
        Err(LlmError::NotImplemented(self.name()))
    }
}
