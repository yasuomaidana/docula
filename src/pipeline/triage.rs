//! What sends an extraction to a person: doubt about the text that was read, and doubt about the result.

use super::DoculaPipeline;
use super::prompt::encode_png;
use docula_core::SpatialSpan;
use docula_hitl::{TriageDecision, TriageItem};
use docula_ocr::SpatialLayoutMap;
use docula_preprocess::PageRasterBuffer;
use docula_schema::ValidationError;
use uuid::Uuid;

/// The page of a document that is extracted, with its text.
pub(super) struct Reading {
    pub buffer: PageRasterBuffer,
    pub spans: Vec<SpatialSpan>,
    /// 0-indexed later pages that would need OCR. The pipeline reads the first page only.
    pub unread_scans: Vec<usize>,
}

impl DoculaPipeline {
    /// Doubt about the text: lines read with low confidence, a page without text, scans that were not read.
    pub(super) fn reading_doubts(
        &self,
        layout: &SpatialLayoutMap,
        has_decoded_codes: bool,
        unread_scans: &[usize],
    ) -> Vec<String> {
        let mut reasons = self.triage_gate.doubtful_lines(layout);
        if layout.is_empty() && !has_decoded_codes {
            reasons.push("No text was read from the page".to_string());
        }
        match unread_scans {
            [] => {}
            [page] => reasons.push(format!("Page {} is a scan and was not read", page + 1)),
            [first, ..] => reasons.push(format!(
                "{} pages are scans and were not read, the first is page {}",
                unread_scans.len(),
                first + 1
            )),
        }
        reasons
    }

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
