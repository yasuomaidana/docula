use crate::doubt::Doubt;
use crate::error::GeometryError;
use crate::geometry::BoundingBox;
use serde::{Deserialize, Serialize};

/// Text token or line associated with a spatial bounding box on a document page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpatialSpan {
    /// Extracted textual content.
    pub text: String,
    /// Spatial bounding box on the page.
    pub bbox: BoundingBox,
    /// 0-indexed page number.
    pub page_index: usize,
    /// Recognition or extraction confidence score $[0.0, 1.0]$; see [`SpatialSpan::known_confidence`].
    pub confidence: f32,
    /// Why the confidence was set to 0, if it was not the score of an engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doubt: Option<Doubt>,
}

impl SpatialSpan {
    /// Constructs a validated spatial span.
    pub fn new(
        text: impl Into<String>,
        bbox: BoundingBox,
        page_index: usize,
        confidence: f32,
    ) -> Result<Self, GeometryError> {
        if !(0.0..=1.0).contains(&confidence) {
            return Err(GeometryError::InvalidConfidence {
                score: confidence.to_string(),
            });
        }

        Ok(Self {
            text: text.into(),
            bbox,
            page_index,
            confidence,
            doubt: None,
        })
    }

    /// The confidence, or 0.0 when it is not a number between 0 and 1: such a score says nothing about the
    /// text. Compare this value rather than the field, because every comparison with NaN is false.
    #[must_use]
    pub fn known_confidence(&self) -> f32 {
        if (0.0..=1.0).contains(&self.confidence) {
            self.confidence
        } else {
            0.0
        }
    }

    /// The cause of the doubt; [`Doubt::NoConfidence`] if there is none and the confidence is not between 0 and 1.
    #[must_use]
    pub fn known_doubt(&self) -> Option<Doubt> {
        let is_score = (0.0..=1.0).contains(&self.confidence);
        self.doubt.or((!is_score).then_some(Doubt::NoConfidence))
    }

    /// Sets the confidence to 0, so that a person looks at the text. An earlier cause stays.
    pub fn distrust(&mut self, doubt: Doubt) {
        self.confidence = 0.0;
        self.doubt.get_or_insert(doubt);
    }

    /// Constructs a spatial span with confidence clamped to $[0.0, 1.0]$; NaN becomes 0.0. A score that is NaN or
    /// negative has the cause [`Doubt::NoConfidence`]. For a text in doubt use [`SpatialSpan::distrust`], not a score of 0.
    pub fn with_clamped_confidence(
        text: impl Into<String>,
        bbox: BoundingBox,
        page_index: usize,
        confidence: f32,
    ) -> Self {
        Self {
            text: text.into(),
            bbox,
            page_index,
            confidence: if confidence.is_nan() {
                0.0
            } else {
                confidence.clamp(0.0, 1.0)
            },
            doubt: (confidence.is_nan() || confidence < 0.0).then_some(Doubt::NoConfidence),
        }
    }
}
