use crate::business::{is_clabe, names_a_clabe};
use crate::card;
use crate::directive::ActionDirective;
use crate::page::rows::stands_before;
use crate::page::split_cards;
use crate::pattern::CensorPattern;
use docula_core::{BoundingBox, SpatialSpan};
use image::{Rgba, RgbaImage};
use std::borrow::Cow;

/// What [`ComplianceRedactor::judge_page`] says of one span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Judgement {
    /// [`ComplianceRedactor::auto_censor`] removes the span.
    pub is_censored: bool,
    /// What looks like a card number may be another number.
    pub is_doubtful: bool,
    /// The span holds text beside the censored number, which is removed with it.
    pub holds_other_text: bool,
}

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
    /// [`ComplianceRedactor::judge_page`] for the texts of a page.
    #[must_use]
    pub fn censors(&self, text: &str) -> bool {
        self.censoring().any(|p| p.is_match(text.trim()))
    }

    /// Judges each span of a page, in their order.
    ///
    /// A span is censored when its text alone [`is`](Self::censors). With the default card pattern it is also censored
    /// when a card number is cut into several spans and a part of it stands there, and when it is the line of an
    /// article behind a span that names a kind of card or ends with digits that could be the first part of one.
    #[must_use]
    pub fn judge_page(&self, page: &[SpatialSpan]) -> Vec<Judgement> {
        let split = if self.censoring().any(CensorPattern::is_card) {
            split_cards(page)
        } else {
            vec![None; page.len()]
        };
        let spans = page.iter().zip(split);
        spans
            .map(|(span, card)| self.judge(span, card, page))
            .collect()
    }

    /// `card` says whether a part of a card number stands in the span, and whether that is sure.
    fn judge(&self, span: &SpatialSpan, card: Option<bool>, page: &[SpatialSpan]) -> Judgement {
        let text = &with_name_of_account(span, page);
        if self.censors(text) {
            Judgement {
                is_censored: true,
                is_doubtful: self.is_doubtful(text),
                holds_other_text: self.has_text_beside_matches(text),
            }
        } else if card.is_some() || self.is_behind_a_first_part(span, page) {
            Judgement {
                is_censored: true,
                is_doubtful: card != Some(true),
                holds_other_text: text.contains(char::is_alphabetic),
            }
        } else {
            Judgement::default()
        }
    }

    fn is_behind_a_first_part(&self, span: &SpatialSpan, page: &[SpatialSpan]) -> bool {
        self.spares_article(&span.text)
            && page
                .iter()
                .filter(|other| stands_before(other, span))
                .any(|other| card::may_begin_a_card(&other.text, &span.text))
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

    pub(crate) fn censoring(&self) -> impl Iterator<Item = &CensorPattern> {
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
        let mut judgements = self.judge_page(spans).into_iter();

        spans.retain(|span| {
            if judgements.next().is_some_and(|judged| judged.is_censored) {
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

/// The text of the span. A CLABE gets its name before it when that stands in another span, as in a form.
fn with_name_of_account<'a>(span: &'a SpatialSpan, page: &[SpatialSpan]) -> Cow<'a, str> {
    let is_name = |other: &SpatialSpan| names_a_clabe(&other.text) && stands_before(other, span);
    if is_clabe(span.text.trim()) && page.iter().any(is_name) {
        Cow::Owned(format!("CLABE {}", span.text))
    } else {
        Cow::Borrowed(&span.text)
    }
}
