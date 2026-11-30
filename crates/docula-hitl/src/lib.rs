//! # docula-hitl
//!
//! Human-in-the-loop (HITL) triage gates, immutable correction triad capture,
//! two-tier storage, active learning promotion engine, and recursive lineage DAG tracking for `docula`.

pub mod capture;
pub mod curator;
pub mod error;
pub mod lineage;
pub mod promotion;
pub mod storage;
pub mod triad;
pub mod triage;

pub use capture::ReviewerContext;
pub use curator::{Curator, example_stem};
pub use error::HitlError;
pub use lineage::{CorrectionLineageTracker, LineageRevision, LineageTableConfig};
pub use promotion::{PromotionPolicy, ThresholdPromotionPolicy};
pub use storage::ColdArchiveStore;
pub use triad::{CorrectionTriad, JsonPatchDiff, TriadMetadata};
pub use triage::{TriageDecision, TriageGate, TriageItem, TriageQueue};

/// Re-exported so callers can build [`TriageItem`]s without their own `uuid` dependency.
pub use uuid::Uuid;
