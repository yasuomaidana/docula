//! What sends an extraction to a person: doubt about the result here, doubt about the text in `reading`.

use super::DoculaPipeline;
use super::prompt::encode_png;
use docula_hitl::{TriageDecision, TriageItem};
use docula_ocr::SpatialLayoutMap;
use docula_schema::ValidationError;
use uuid::Uuid;

impl DoculaPipeline {
    /// Doubt about the extracted values, from their validation.
    pub(super) fn validation_doubts(
        &self,
        confidence: f32,
        domain_errors: &[ValidationError],
    ) -> Vec<String> {
        match self.triage_gate.evaluate(confidence, domain_errors) {
            TriageDecision::Pass => Vec::new(),
            TriageDecision::NeedsReview { reasons } => reasons,
        }
    }

    pub(super) fn enqueue_for_review(
        &self,
        reasons: &[String],
        layout: &SpatialLayoutMap,
        page: &image::RgbaImage,
        final_json: &str,
        confidence: f32,
    ) {
        self.triage_queue.enqueue(TriageItem {
            id: Uuid::now_v7(),
            model_output: serde_json::from_str(final_json).unwrap_or(serde_json::Value::Null),
            reasons: reasons.to_vec(),
            spatial_layout: layout.clone(),
            confidence,
            artifact_png: encode_png(page),
        });
    }
}
