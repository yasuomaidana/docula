//! Operational settings of the pipeline.

use super::DoculaPipelineError;
use docula_core::{DoculaConfig, ExemplarConfig, OpticalCodeAction};
use docula_llm::{LlmBackend, LlmError};
use docula_schema::ValidationMode;
use std::path::PathBuf;

/// Operational configuration parameters for [`DoculaPipeline`].
#[derive(Clone, Debug)]
pub struct PipelineConfig {
    pub dpi: u32,
    /// How often the model may repair an answer that is not valid. It is always asked once before, so 0 means one
    /// question and no repair.
    pub max_repair_attempts: usize,
    pub min_token_confidence: f32,
    pub enable_redaction: bool,
    pub enable_vision_codes: bool,
    pub enable_exemplars: bool,
    /// When set, nothing leaves the machine: remote LLM backends are refused and exemplars cannot be exported.
    pub zero_data_egress: bool,
    /// Action for 2-D codes (QR and similar) without a schema tag; see [`code_routing`].
    pub qr_code_action: OpticalCodeAction,
    /// Action for 1-D barcodes without a schema tag.
    pub barcode_action: OpticalCodeAction,
    /// Most exemplars a prompt carries (`1..=8`).
    pub max_injected_exemplars: usize,
    /// Directory of example documents with their expected JSON (`[exemplars] pool_directory`).
    pub exemplar_directory: Option<PathBuf>,
    pub enable_rag: bool,
    pub validation_mode: ValidationMode,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            dpi: 150,
            max_repair_attempts: 2,
            min_token_confidence: 0.85,
            enable_redaction: true,
            enable_vision_codes: true,
            enable_exemplars: true,
            zero_data_egress: true,
            qr_code_action: OpticalCodeAction::Decode,
            barcode_action: OpticalCodeAction::Decode,
            max_injected_exemplars: 2,
            exemplar_directory: None,
            enable_rag: false,
            validation_mode: ValidationMode::Strict,
        }
    }
}

impl PipelineConfig {
    /// Refuses a backend that cannot run at all ([`LlmBackend::check_ready`]), and a remote one while
    /// `zero_data_egress` is set, in this order. This is the pipeline's own decision: it does
    /// not depend on any flag the backend carries, and it runs both when the pipeline is built and before
    /// every generation, so an unchecked `build()` cannot bypass it.
    ///
    /// # Errors
    /// Returns [`DoculaPipelineError::Llm`] with the reason of a backend that cannot run, or with `EgressDenied` for
    /// a remote backend under zero egress.
    pub fn check_backend(&self, backend: &dyn LlmBackend) -> Result<(), DoculaPipelineError> {
        backend.check_ready()?;
        if self.zero_data_egress && backend.is_remote() {
            return Err(LlmError::EgressDenied(format!(
                "backend `{}` is remote and `zero_data_egress` is enabled",
                backend.name()
            ))
            .into());
        }
        Ok(())
    }

    /// The pipeline settings a `Docula.toml` implies: DPI from `[ocr]`, the triage confidence from `[hitl]`
    /// and the exemplar switches from `[exemplars]`; everything else keeps its default.
    #[must_use]
    pub fn from_docula_config(config: &DoculaConfig) -> Self {
        Self {
            dpi: config.ocr.dpi,
            min_token_confidence: config.hitl.min_token_confidence,
            enable_exemplars: config.exemplars.enabled,
            zero_data_egress: config.compliance.zero_data_egress,
            qr_code_action: config.compliance.unannotated_qr_code,
            barcode_action: config.compliance.unannotated_1d_barcode,
            max_injected_exemplars: config
                .exemplars
                .max_injected_exemplars
                .clamp(1, ExemplarConfig::MAX_INJECTED_EXEMPLARS),
            exemplar_directory: config.exemplars.pool_directory.clone(),
            ..Self::default()
        }
    }
}
