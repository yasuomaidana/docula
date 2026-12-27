//! An OCR engine for tests about something other than OCR. A page without text goes to review, so an engine
//! that finds nothing does not fit a test that expects a pass.

use docula::ocr::MockOcrEngine;
use docula::{BoundingBox, SpatialSpan};
use std::sync::Arc;

/// Reads `text` on every page, with high confidence.
pub fn clear_text(text: &str) -> Arc<MockOcrEngine> {
    let bbox = BoundingBox::from_coords_clamped(0.1, 0.1, 0.9, 0.14);
    let span = SpatialSpan::with_clamped_confidence(text, bbox, 0, 0.99);
    Arc::new(MockOcrEngine::with_spans(vec![span]))
}
