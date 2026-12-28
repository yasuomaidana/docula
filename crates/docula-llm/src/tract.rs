use crate::scaffold::backend_without_inference;
use std::path::{Path, PathBuf};

/// Backend for ONNX models with Sonos tract. It does not run a model yet (DOC-1201): every generation is
/// [`LlmError::NotImplemented`](crate::LlmError::NotImplemented).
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

backend_without_inference!(TractBackend, "tract-onnx-pure-rust");
