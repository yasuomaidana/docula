use crate::backend::LlmBackend;
use crate::error::LlmError;
use async_trait::async_trait;
use std::path::{Path, PathBuf};

/// Backend for ONNX models with Sonos tract. It does not run a model yet (DOC-1201): every generation is
/// [`LlmError::NotImplemented`].
#[derive(Clone, Debug)]
pub struct TractBackend {
    model_path: PathBuf,
}

impl TractBackend {
    /// Constructs a `TractBackend` pointing to an ONNX model file.
    pub fn new(model_path: impl Into<PathBuf>) -> Self {
        Self {
            model_path: model_path.into(),
        }
    }

    /// Model weights path.
    #[must_use]
    pub fn model_path(&self) -> &Path {
        &self.model_path
    }
}

#[async_trait]
impl LlmBackend for TractBackend {
    fn name(&self) -> &'static str {
        "tract-onnx-pure-rust"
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
