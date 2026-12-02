//! Remote backends (`remote-ollama`, `remote-openai`) and the zero-egress guard.
//!
//! The HTTP clients are not implemented (real inference is DOC-1201); what is here is the policy: a remote
//! backend never runs while `zero_data_egress` is set, before any request could be built.

use crate::backend::LlmBackend;
use crate::error::LlmError;
use async_trait::async_trait;

/// The inference engines a pipeline can be configured with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LlmBackendKind {
    /// Deterministic mock for tests.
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

    /// Fails with [`LlmError::EgressDenied`] when this backend is remote and `zero_data_egress` is set.
    ///
    /// # Errors
    /// Returns the denial, naming the backend.
    pub fn check_egress(self, zero_data_egress: bool) -> Result<(), LlmError> {
        if zero_data_egress && self.is_remote() {
            return Err(LlmError::EgressDenied(format!(
                "{self:?} is a remote backend and `zero_data_egress` is enabled"
            )));
        }
        Ok(())
    }
}

/// A remote backend that has not got an HTTP client yet: it enforces the egress policy and otherwise
/// reports that inference is not implemented.
#[derive(Clone, Debug)]
pub struct RemoteLlmBackend {
    kind: LlmBackendKind,
    endpoint: String,
    zero_data_egress: bool,
}

impl RemoteLlmBackend {
    /// A backend of the remote `kind` at `endpoint`.
    ///
    /// # Errors
    /// Returns [`LlmError::InferenceFailure`] when `kind` is a local backend: the egress check would pass
    /// for it, so a remote backend must not be made from one.
    pub fn new(
        kind: LlmBackendKind,
        endpoint: impl Into<String>,
        zero_data_egress: bool,
    ) -> Result<Self, LlmError> {
        if !kind.is_remote() {
            return Err(LlmError::InferenceFailure(format!(
                "{kind:?} is not a remote backend"
            )));
        }
        Ok(Self {
            kind,
            endpoint: endpoint.into(),
            zero_data_egress,
        })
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

    async fn generate_constrained(
        &self,
        _system_prompt: &str,
        _user_prompt: &str,
        _schema: &schemars::Schema,
    ) -> Result<String, LlmError> {
        self.kind.check_egress(self.zero_data_egress)?;
        Err(LlmError::InferenceFailure(format!(
            "no HTTP client for {} yet (DOC-1201)",
            self.endpoint
        )))
    }
}
