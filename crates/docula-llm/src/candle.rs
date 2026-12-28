use crate::backend::LlmBackend;
use crate::error::LlmError;
use async_trait::async_trait;
use std::path::{Path, PathBuf};

/// Backend for GGUF / Safetensors models with Hugging Face Candle. It does not run a model yet (DOC-1201):
/// every generation is [`LlmError::NotImplemented`].
#[derive(Clone, Debug)]
pub struct CandleBackend {
    model_path: PathBuf,
}

impl CandleBackend {
    /// Constructs a `CandleBackend` targeting a specific model checkpoint.
    pub fn new(model_path: impl Into<PathBuf>) -> Self {
        Self {
            model_path: model_path.into(),
        }
    }

    /// Returns the filesystem path to the model weights.
    #[inline]
    #[must_use]
    pub fn model_path(&self) -> &Path {
        self.model_path.as_path()
    }

    /// Verifies device allocation on the current hardware.
    pub fn check_device(&self) -> Result<&'static str, LlmError> {
        #[cfg(feature = "local-candle")]
        {
            let _device = candle_core::Device::Cpu;
            Ok("candle-cpu-pure-rust")
        }
        #[cfg(not(feature = "local-candle"))]
        {
            Ok("candle-stub")
        }
    }
}

#[async_trait]
impl LlmBackend for CandleBackend {
    fn name(&self) -> &'static str {
        "candle-pure-rust-gguf"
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
