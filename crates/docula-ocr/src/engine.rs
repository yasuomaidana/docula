use crate::error::OcrError;
use docula_core::SpatialSpan;
use image::RgbaImage;

/// Strategy trait for optical character recognition engines.
///
/// The confidence of each span decides whether a person checks the document, so it must be the engine's own
/// doubt about that text, from 0.0 to 1.0. An engine without scores reports 0.0, not 1.0: then everything is
/// checked. Text that could hardly be read is returned with a low confidence, not left out. In a pipeline, spans
/// without visible text are ignored, and a confidence that is NaN or outside 0.0 to 1.0 counts as 0.0.
pub trait OcrEngine: Send + Sync {
    /// Extracts spatial text spans and normalized coordinates from an image.
    ///
    /// # Errors
    /// Returns [`OcrError`] if image detection or character recognition fails.
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError>;
}

/// The engine of a pipeline that was given none: every call fails with [`OcrError::NotConfigured`].
///
/// An empty or invented text would look like a page that was read.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnconfiguredOcrEngine;

impl OcrEngine for UnconfiguredOcrEngine {
    fn extract_spans(&self, _image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        Err(OcrError::NotConfigured)
    }
}

/// Returns the spans it was given, whatever the image shows. For tests.
#[derive(Clone, Debug, Default)]
pub struct MockOcrEngine {
    spans: Vec<SpatialSpan>,
}

impl MockOcrEngine {
    /// Creates a mock that finds no text.
    #[must_use]
    pub fn new() -> Self {
        Self { spans: Vec::new() }
    }

    /// Constructs a mock engine pre-loaded with static spatial spans.
    #[must_use]
    pub fn with_spans(spans: Vec<SpatialSpan>) -> Self {
        Self { spans }
    }

    /// Appends a span to the mock engine in place.
    pub fn add_span(&mut self, span: SpatialSpan) -> &mut Self {
        self.spans.push(span);
        self
    }
}

impl OcrEngine for MockOcrEngine {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Err(OcrError::EmptyImage { width, height });
        }

        Ok(self.spans.clone())
    }
}
