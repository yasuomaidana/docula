//! Capturing a human correction into the cold archive.
//!
//! The reviewer sees, and the archive keeps, the artifact attached to the [`TriageItem`]. The pipeline
//! attaches the picture *after* optical-code routing and compliance redaction, so censored regions are
//! already black and their text is already gone before a person or the archive ever sees them.

use crate::error::HitlError;
use crate::lineage::CorrectionLineageTracker;
use crate::storage::ColdArchiveStore;
use crate::triad::{CorrectionTriad, JsonPatchDiff, TriadMetadata};
use crate::triage::TriageItem;
use chrono::Utc;
use docula_exemplar::compute_layout_fingerprint;
use docula_schema::ValidationError;
use std::path::PathBuf;
use uuid::Uuid;

/// Who reviewed an item and for which vendor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewerContext {
    /// Vendor or merchant identifier, if known.
    pub vendor_id: Option<String>,
    /// Identifier of the reviewing person.
    pub user_id: Option<String>,
    /// Time the review took, in milliseconds.
    pub review_latency_ms: u64,
}

impl ColdArchiveStore {
    /// Directory holding the redacted artifacts, one `<sha256>.png` each.
    #[must_use]
    pub fn artifact_dir(&self) -> PathBuf {
        self.base_dir().join("artifacts")
    }

    /// Path of the redacted artifact whose SHA-256 is `sha256`.
    #[must_use]
    pub fn artifact_path(&self, sha256: &str) -> PathBuf {
        self.artifact_dir().join(format!("{sha256}.png"))
    }

    /// Records the human correction of `item` as an immutable [`CorrectionTriad`]: the redacted artifact
    /// is written once under its hash, and the triad is appended as one JSONL line.
    ///
    /// # Errors
    /// Returns the I/O or JSON error that stopped the write.
    pub fn capture_correction(
        &self,
        item: &TriageItem,
        corrected: serde_json::Value,
        reviewer: &ReviewerContext,
    ) -> Result<CorrectionTriad, HitlError> {
        let artifact_sha256 = match &item.artifact_png {
            Some(png) => {
                let sha = CorrectionTriad::hash_artifact(png);
                let path = self.artifact_path(&sha);
                if !path.exists() {
                    std::fs::create_dir_all(self.artifact_dir())?;
                    std::fs::write(path, png)?;
                }
                sha
            }
            None => CorrectionTriad::hash_artifact(
                serde_json::to_string(&item.spatial_layout)?.as_bytes(),
            ),
        };
        let triad = CorrectionTriad {
            triad_id: Uuid::now_v7(),
            source_artifact_sha256: artifact_sha256,
            intermediate_ocr_layout: item.spatial_layout.clone(),
            model_output_bad: item.model_output.clone(),
            gate_errors: item
                .reasons
                .iter()
                .map(|reason| ValidationError::new("triage", reason.clone()))
                .collect(),
            diff: JsonPatchDiff::compute(&item.model_output, &corrected),
            ground_truth_corrected: corrected,
            metadata: TriadMetadata {
                vendor_id: reviewer.vendor_id.clone(),
                layout_fingerprint: compute_layout_fingerprint(&item.spatial_layout),
                user_id: reviewer.user_id.clone(),
                review_latency_ms: reviewer.review_latency_ms,
                captured_at: Utc::now(),
            },
        };
        self.append(&triad)?;
        Ok(triad)
    }
}

impl CorrectionLineageTracker {
    /// Records `triad` as revision `id` of the lineage table, below `parent_id` (the previous correction of
    /// the same layout, if any). The patch summary is the number of corrected fields.
    ///
    /// # Errors
    /// Returns the database error of the insert.
    pub fn record_triad(
        &mut self,
        id: i32,
        parent_id: Option<i32>,
        triad: &CorrectionTriad,
    ) -> Result<(), HitlError> {
        let summary = format!("{} corrected field(s)", triad.diff.patch.len());
        self.insert_revision(
            id,
            parent_id,
            &triad.triad_id.to_string(),
            triad.metadata.user_id.as_deref().unwrap_or("unknown"),
            &summary,
        )
    }
}
