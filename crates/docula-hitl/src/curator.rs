//! Promotion of recurring, validated corrections from the cold archive into the curated example pool.
//!
//! Corrections are never written to the examples directory directly. A [`Curator`] promotes a triad only
//! when the [`PromotionPolicy`] accepts it (by default a layout that has recurred often enough and is not
//! in the pool yet), its corrected JSON passes the caller's validation, and either `auto_promote` is set
//! or the caller approves the run. A one-off correction, however wrong, therefore never reaches a prompt.

use crate::error::HitlError;
use crate::promotion::PromotionPolicy;
use crate::storage::ColdArchiveStore;
use crate::triad::CorrectionTriad;
use docula_exemplar::TemplatePair;
use std::path::Path;

/// Runs a [`PromotionPolicy`] over the cold archive.
pub struct Curator<P: PromotionPolicy> {
    policy: P,
    auto_promote: bool,
}

/// File stem of the promoted example for a layout fingerprint; one example per layout.
#[must_use]
pub fn example_stem(fingerprint: u64) -> String {
    format!("layout_{fingerprint:016x}")
}

impl<P: PromotionPolicy> Curator<P> {
    /// A curator that promotes on its own only when `auto_promote` is set.
    #[must_use]
    pub fn new(policy: P, auto_promote: bool) -> Self {
        Self {
            policy,
            auto_promote,
        }
    }

    /// Promotes every eligible triad of `archive` into `examples_dir` as `<stem>.png` (the redacted
    /// artifact) and `<stem>.json` (the corrected ground truth), and returns what was promoted.
    ///
    /// `approved` is the explicit go-ahead of a person; without it nothing is promoted unless
    /// `auto_promote` is set. `is_valid` decides whether a corrected JSON is fit to be an example.
    ///
    /// # Errors
    /// Returns the I/O or JSON error that stopped the run.
    pub fn promote_eligible(
        &self,
        archive: &ColdArchiveStore,
        examples_dir: &Path,
        document_type: &str,
        approved: bool,
        is_valid: &dyn Fn(&serde_json::Value) -> bool,
    ) -> Result<Vec<TemplatePair>, HitlError> {
        if !(approved || self.auto_promote) {
            return Ok(Vec::new());
        }
        let triads = archive.read_all()?;
        let mut promoted: Vec<TemplatePair> = Vec::new();
        for triad in &triads {
            let stem = example_stem(triad.metadata.layout_fingerprint);
            let recurrence = archive.count_by_fingerprint(triad.metadata.layout_fingerprint)?;
            let eligible = !examples_dir.join(format!("{stem}.json")).exists()
                && self.policy.evaluate_promotion(triad, recurrence, &promoted)
                && is_valid(&triad.ground_truth_corrected);
            if !eligible {
                continue;
            }
            let Some(artifact) = Self::artifact_of(archive, triad) else {
                continue;
            };
            let mut pair = self.policy.promote(triad, document_type)?;
            pair.metadata.exemplar_id = stem.clone();
            std::fs::create_dir_all(examples_dir)?;
            std::fs::copy(artifact, examples_dir.join(format!("{stem}.png")))?;
            std::fs::write(
                examples_dir.join(format!("{stem}.json")),
                serde_json::to_vec_pretty(&pair.ground_truth_json)?,
            )?;
            promoted.push(pair);
        }
        Ok(promoted)
    }

    fn artifact_of(
        archive: &ColdArchiveStore,
        triad: &CorrectionTriad,
    ) -> Option<std::path::PathBuf> {
        Some(archive.artifact_path(&triad.source_artifact_sha256)).filter(|path| path.is_file())
    }
}
