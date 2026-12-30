//! What sends an extraction to a person: doubt about the result and its codes here, doubt about the text in `reading`.

use super::prompt::encode_png;
use super::{DoculaPipeline, DoculaPipelineError};
use docula_domains::comparison::contradictions;
use docula_hitl::{TriageDecision, TriageItem};
use docula_ocr::SpatialLayoutMap;
use docula_schema::ValidationError;
use docula_vision_codes::{FinancialQrPayload, OpticalCodeResult};
use serde::Serialize;
use std::collections::HashSet;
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

    /// Doubt from the payment codes: values that contradict the extracted ones, and codes that were refused. Only
    /// codes that the model may see are given here, so a reason never holds a value of a dropped code.
    pub(super) fn code_doubts<T: Serialize>(
        data: Option<&T>,
        codes: &[OpticalCodeResult],
    ) -> Result<Vec<String>, DoculaPipelineError> {
        let extracted = serde_json::to_value(data)?;
        let mut reasons = Vec::new();
        for payload in codes.iter().filter_map(|c| c.financial_payload.as_ref()) {
            if let FinancialQrPayload::Refused(refused) = payload {
                reasons.push(format!("An optical code {refused}, so it was not compared"));
            }
            let contradictions = contradictions(&extracted, payload);
            reasons.extend(contradictions.into_iter().map(|c| c.error_message));
        }
        // A code that is printed twice is one reason.
        let mut seen = HashSet::new();
        reasons.retain(|reason| seen.insert(reason.clone()));
        Ok(reasons)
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
