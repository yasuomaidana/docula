use docula_ocr::SpatialLayoutMap;
use docula_schema::ValidationError;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Decision outcome emitted by automated verification gates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriageDecision {
    /// Extraction meets all schema invariants, arithmetic rules, and confidence thresholds.
    Pass,
    /// Extraction failed one or more gates and must be reviewed by a human specialist.
    NeedsReview {
        /// Explicit gate rejection reasons.
        reasons: Vec<String>,
    },
}

/// Verification gate evaluating token confidence and domain consistency rules.
#[derive(Clone, Debug)]
pub struct TriageGate {
    /// Minimum allowed token confidence score $[0.0, 1.0]$.
    pub min_token_confidence: f32,
    /// Whether domain validation rules are enforced.
    pub enforce_domain_validation: bool,
}

impl Default for TriageGate {
    fn default() -> Self {
        Self {
            min_token_confidence: 0.85,
            enforce_domain_validation: true,
        }
    }
}

impl TriageGate {
    /// Constructs a new `TriageGate` with the given minimum confidence threshold.
    #[must_use]
    pub const fn new(min_token_confidence: f32) -> Self {
        Self {
            min_token_confidence,
            enforce_domain_validation: true,
        }
    }

    /// Whether a confidence reaches the threshold. NaN never does.
    #[must_use]
    pub fn accepts(&self, confidence: f32) -> bool {
        confidence >= self.min_token_confidence
    }

    /// Evaluates extraction results against confidence and domain consistency gates.
    #[must_use]
    pub fn evaluate(
        &self,
        token_confidence: f32,
        domain_errors: &[ValidationError],
    ) -> TriageDecision {
        let mut reasons = Vec::new();

        if !self.accepts(token_confidence) {
            reasons.push(format!(
                "Token confidence ({token_confidence:.2}) below required threshold ({:.2})",
                self.min_token_confidence
            ));
        }

        if self.enforce_domain_validation && !domain_errors.is_empty() {
            for err in domain_errors {
                reasons.push(format!(
                    "Domain validation error at '{}': {}",
                    err.field_path, err.error_message
                ));
            }
        }

        if reasons.is_empty() {
            TriageDecision::Pass
        } else {
            TriageDecision::NeedsReview { reasons }
        }
    }
}

impl TriageGate {
    /// Most lines that [`TriageGate::doubtful_lines`] names one by one.
    const MAX_NAMED_LINES: usize = 5;

    /// One reason for each line of the page holding text that was read below the threshold, the most
    /// doubtful first. It names the [`Doubt`](docula_core::Doubt) if there is one, and the score otherwise. A long list
    /// ends with the number of lines left out.
    ///
    /// Every line counts, not only those the extraction seems to use: the model does not say which line a
    /// value came from, and a doubtful line can also be the reason that a value is missing.
    #[must_use]
    pub fn doubtful_lines(&self, layout: &SpatialLayoutMap) -> Vec<String> {
        let mut doubtful: Vec<_> = layout
            .lines
            .iter()
            .filter_map(|line| Some((line, line.weakest_span()?)))
            .map(|(line, span)| (line, span, span.known_confidence()))
            .filter(|(.., confidence)| !self.accepts(*confidence))
            .collect();
        doubtful.sort_by(|(.., a), (.., b)| a.total_cmp(b));
        let mut reasons: Vec<String> = doubtful
            .iter()
            .take(Self::MAX_NAMED_LINES)
            .map(|(line, span, confidence)| {
                let row: Vec<&str> = line.text.split_whitespace().collect();
                let (row, text) = (row.join(" "), span.text.trim());
                match span.known_doubt() {
                    Some(doubt) => format!("Check \"{text}\" on line \"{row}\": {doubt}"),
                    None => format!(
                        "Low OCR confidence on line \"{row}\": \"{text}\" read at {confidence:.2}, required {:.2}",
                        self.min_token_confidence
                    ),
                }
            })
            .collect();
        match doubtful.len().saturating_sub(Self::MAX_NAMED_LINES) {
            0 => {}
            1 => reasons.push("Low OCR confidence on 1 more line".to_string()),
            more => reasons.push(format!("Low OCR confidence on {more} more lines")),
        }
        reasons
    }
}

/// An extraction item queued for human specialist review.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TriageItem {
    /// Unique item identifier.
    pub id: Uuid,
    /// Model-generated candidate JSON output.
    pub model_output: serde_json::Value,
    /// Rejection reasons that routed this item to triage.
    pub reasons: Vec<String>,
    /// Intermediate OCR spatial layout.
    pub spatial_layout: SpatialLayoutMap,
    /// Extraction token confidence score.
    pub confidence: f32,
    /// The page as the reviewer sees it (PNG), after optical-code routing and redaction.
    #[serde(default)]
    pub artifact_png: Option<Vec<u8>>,
}

/// Thread-safe in-memory review queue holding flagged extractions.
#[derive(Clone, Debug, Default)]
pub struct TriageQueue {
    items: Arc<Mutex<Vec<TriageItem>>>,
}

impl TriageQueue {
    /// Constructs an empty `TriageQueue`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues an item for human review.
    pub fn enqueue(&self, item: TriageItem) {
        if let Ok(mut lock) = self.items.lock() {
            lock.push(item);
        }
    }

    /// Dequeues the next item awaiting review.
    #[must_use]
    pub fn dequeue(&self) -> Option<TriageItem> {
        let mut lock = self.items.lock().ok()?;
        if lock.is_empty() {
            None
        } else {
            Some(lock.remove(0))
        }
    }

    /// Current number of items awaiting review.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.items.lock().map(|lock| lock.len()).unwrap_or(0)
    }
}
