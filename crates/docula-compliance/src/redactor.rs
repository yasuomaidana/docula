use crate::card;
use crate::directive::ActionDirective;
use crate::pattern::CensorPattern;
use docula_core::{BoundingBox, SpatialSpan};
use image::{Rgba, RgbaImage};

/// Pure-Rust deterministic compliance engine for pixel blackouts and PII purge.
#[derive(Clone, Debug)]
pub struct ComplianceRedactor {
    patterns: Vec<CensorPattern>,
}

impl Default for ComplianceRedactor {
    fn default() -> Self {
        Self {
            patterns: vec![
                CensorPattern::default_iban(),
                CensorPattern::default_credit_card(),
                CensorPattern::default_ssn(),
            ],
        }
    }
}

impl ComplianceRedactor {
    /// Creates a redactor initialized with custom patterns.
    #[must_use]
    pub fn new(patterns: Vec<CensorPattern>) -> Self {
        Self { patterns }
    }

    /// Appends a new pattern to the redactor's active ruleset.
    pub fn add_pattern(&mut self, pattern: CensorPattern) {
        self.patterns.push(pattern);
    }

    /// Overwrites all pixels inside the bounding box with opaque black `[0, 0, 0, 255]`.
    pub fn apply_blackout(image: &mut RgbaImage, bbox: &BoundingBox) {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return;
        }

        let rect = bbox.to_pixel_rect(width, height);
        let x_end = (rect.x + rect.width).min(width);
        let y_end = (rect.y + rect.height).min(height);

        let black = Rgba([0, 0, 0, 255]);
        for y in rect.y..y_end {
            for x in rect.x..x_end {
                image.put_pixel(x, y, black);
            }
        }
    }

    /// Alias for `apply_blackout` matching naming conventions.
    #[inline]
    pub fn apply_pixel_blackout(image: &mut RgbaImage, bbox: &BoundingBox) {
        Self::apply_blackout(image, bbox);
    }

    /// Purges all text spans that overlap with the redacted bounding box.
    pub fn purge_text_spans(spans: &mut Vec<SpatialSpan>, bbox: &BoundingBox) {
        spans.retain(|span| !span.bbox.overlaps(bbox));
    }

    /// Alias for `purge_text_spans` matching naming conventions.
    #[inline]
    pub fn purge_intersecting_spans(spans: &mut Vec<SpatialSpan>, bbox: &BoundingBox) {
        Self::purge_text_spans(spans, bbox);
    }

    /// Redacts a spatial region completely: blacking out image pixels and purging intersecting spans.
    pub fn redact_region(image: &mut RgbaImage, spans: &mut Vec<SpatialSpan>, bbox: &BoundingBox) {
        Self::apply_blackout(image, bbox);
        Self::purge_text_spans(spans, bbox);
    }

    /// Whether [`ComplianceRedactor::auto_censor`] removes this text wherever it stands. See
    /// [`ComplianceRedactor::censors_span`] for a text on a page.
    #[must_use]
    pub fn censors(&self, text: &str) -> bool {
        self.censoring().any(|p| p.is_match(text.trim()))
    }

    /// Whether [`ComplianceRedactor::auto_censor`] removes this span from a page with these spans.
    ///
    /// That is so when it [`censors`](Self::censors) the text. It is also so for an article number when a span in front
    /// of it names a kind of card or ends with a few digits: together they could be a card number that was cut in two.
    #[must_use]
    pub fn censors_span(&self, span: &SpatialSpan, page: &[SpatialSpan]) -> bool {
        self.censors(&span.text)
            || self.spares_article(&span.text)
                && page
                    .iter()
                    .any(|other| stands_before(other, span) && card::may_begin_a_card(&other.text))
    }

    /// Whether a pattern would match if the text were not an article number.
    fn spares_article(&self, text: &str) -> bool {
        self.censoring().any(|p| p.regex().is_match(text.trim()))
    }

    /// Whether a censored number in this text may be something else than its pattern looks for, see
    /// [`CensorPattern::is_doubtful`].
    #[must_use]
    pub fn is_doubtful(&self, text: &str) -> bool {
        self.censoring().any(|p| p.is_doubtful(text.trim()))
    }

    /// Whether `text` holds anything visible outside the parts that match a censoring pattern. When
    /// [`ComplianceRedactor::censors`] is true too, that text is removed with them.
    #[must_use]
    pub fn has_text_beside_matches(&self, text: &str) -> bool {
        let text = text.trim();
        let matches: Vec<_> = self.censoring().flat_map(|p| p.matches(text)).collect();
        text.char_indices().any(|(at, c)| {
            !c.is_whitespace() && !matches.iter().any(|matched| matched.contains(&at))
        })
    }

    fn censoring(&self) -> impl Iterator<Item = &CensorPattern> {
        let patterns = self.patterns.iter();
        patterns.filter(|p| p.action() == ActionDirective::Censor)
    }

    /// Evaluates text spans against all registered regex patterns, blacking out matching regions
    /// on the image and purging the spans from the layout list.
    ///
    /// Returns the number of redacted text spans.
    pub fn auto_censor(&self, image: &mut RgbaImage, spans: &mut Vec<SpatialSpan>) -> usize {
        let mut bboxes_to_censor = Vec::new();
        let mut redacted_count = 0;
        let page = spans.clone();

        spans.retain(|span| {
            if self.censors_span(span, &page) {
                bboxes_to_censor.push(span.bbox);
                redacted_count += 1;
                false
            } else {
                true
            }
        });

        for bbox in &bboxes_to_censor {
            Self::apply_blackout(image, bbox);
        }

        for bbox in &bboxes_to_censor {
            Self::purge_text_spans(spans, bbox);
        }

        redacted_count
    }
}

/// Whether `other` stands on the row of `span` to its left, or on the next rows above.
fn stands_before(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    let middle = |span: &SpatialSpan| f32::midpoint(span.bbox.top_left.y, span.bbox.bottom_right.y);
    let height = span.bbox.height();
    let above = middle(span) - middle(other);
    let is_left = other.bbox.top_left.x < span.bbox.top_left.x;
    other.page_index == span.page_index
        && if above.abs() < height / 2.0 {
            is_left
        } else {
            (0.0..3.0 * height).contains(&above)
        }
}
