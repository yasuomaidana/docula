//! What was read of a document, and what about it is in doubt.
//!
//! The extraction takes a [`Reading`] and nothing else, so every entry point has to say which pages it did not
//! read. The reading keeps the text as it was read; codes and censored text are removed from a copy.
//! [`DoculaPipeline::doubts`] gets both, so text cannot be removed without being judged.

use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::{BoundingBox, DocumentSource, JoinedSpan, SpatialSpan, join_split_amounts};
use docula_ingest::{DocumentRoutingReport, PageRoute, PicturePlace};
use docula_ocr::SpatialLayoutMap;
use docula_preprocess::PageRasterBuffer;

/// Why the text layer of a searchable scan needs a person.
pub(super) const SEARCHABLE_SCAN: &str =
    "Scanned page with an embedded text layer, which was not compared with the picture";

/// The page of a document that is extracted, with its text. Made by [`Reading::new`] only.
pub(super) struct Reading {
    pub buffer: PageRasterBuffer,
    spans: Vec<SpatialSpan>,
    unread: Unread,
    is_searchable_scan: bool,
}

/// What a document holds that is not in the picture that is read.
#[derive(Clone, Default)]
pub(super) struct Unread {
    /// Names the pages that are not in it, such as "page 2".
    pages: Vec<String>,
    /// Names the pages in it that have values of form fields, or notes, which no picture of the page shows.
    undrawn: Vec<String>,
    /// Names the pictures beside digital text that were not read.
    pictures: Vec<String>,
    /// Names the places where letters are drawn as shapes and were not read.
    outlined: Vec<String>,
}

impl Unread {
    /// The pages after the first: the pipeline reads one page of a document.
    fn later_pages(report: &DocumentRoutingReport) -> Self {
        let pages = report.routes.iter().skip(1).map(name).collect();
        Self {
            pages,
            ..Self::default()
        }
    }

    /// What is lost when only a picture of the first page is read.
    fn beside_picture(report: &DocumentRoutingReport) -> Self {
        let first = report.routes.first();
        let undrawn = first.filter(|route| !undrawn_text(route).is_empty());
        Self {
            undrawn: undrawn.map(name).into_iter().collect(),
            ..Self::later_pages(report)
        }
    }

    /// Adds the pictures that were not read of a page.
    fn add_pictures(&mut self, page_index: usize, pictures: &[PicturePlace]) {
        let per_cent = |share: f32| (share * 100.0).round();
        for picture in pictures {
            let corner = picture.bbox.top_left;
            let place = format!(
                "on page {}, {} % from the left and {} % from the top",
                page_index + 1,
                per_cent(corner.x),
                per_cent(corner.y),
            );
            if !picture.outlined.is_empty() {
                self.outlined.push(place);
            } else {
                let share = per_cent(picture.share);
                self.pictures
                    .push(format!("{place}, {share} % of the page"));
            }
        }
    }

    /// Adds what is unread of another document, called `document`.
    pub fn add(&mut self, other: Self, document: &str) {
        let named = |page: String| format!("{page} of {document}");
        self.pages.extend(other.pages.into_iter().map(named));
        self.undrawn.extend(other.undrawn.into_iter().map(named));
        self.pictures.extend(other.pictures.into_iter().map(named));
        self.outlined.extend(other.outlined.into_iter().map(named));
    }

    fn is_empty(&self) -> bool {
        let names = [&self.pages, &self.undrawn, &self.pictures, &self.outlined];
        names.into_iter().all(Vec::is_empty)
    }

    /// Never quotes the text: it may be a secret.
    fn reasons(&self) -> impl Iterator<Item = String> {
        let counted = |names: &[String], noun: &str| match names {
            [] => None,
            [name] => Some(format!("1 {noun} was not read: {name}")),
            [first, ..] => Some(format!(
                "{} {noun}s were not read, the first is {first}",
                names.len()
            )),
        };
        let pages = counted(&self.pages, "page");
        let pictures = counted(&self.pictures, "picture");
        let outlined = counted(&self.outlined, "outlined text");
        let undrawn = (!self.undrawn.is_empty()).then(|| {
            format!(
                "Values of form fields or notes are not in the picture that was read: {}",
                self.undrawn.join(", ")
            )
        });
        let beside_text = pictures.into_iter().chain(outlined);
        pages.into_iter().chain(undrawn).chain(beside_text)
    }
}

fn name(route: &PageRoute) -> String {
    format!("page {}", route.page_index() + 1)
}

fn undrawn_text(route: &PageRoute) -> &[SpatialSpan] {
    match route {
        PageRoute::BornDigital { undrawn_text, .. } | PageRoute::NeedsOcr { undrawn_text, .. } => {
            undrawn_text
        }
    }
}

/// Why the text of a reading needs a person, and the confidence of its weakest part.
#[must_use]
pub(super) struct Doubts {
    pub reasons: Vec<String>,
    /// 0.0 when no text was read or a page was not read.
    pub confidence: f32,
}

impl Reading {
    /// `unread` is what the document holds beside `buffer`.
    pub fn new(buffer: PageRasterBuffer, spans: Vec<SpatialSpan>, unread: Unread) -> Self {
        Self {
            buffer,
            spans: usable_spans(spans),
            unread,
            is_searchable_scan: false,
        }
    }

    /// The text as it was read.
    pub fn spans(&self) -> &[SpatialSpan] {
        &self.spans
    }

    /// The spans that are not in `kept`, which holds the others in the same order.
    fn removed<'a>(&'a self, kept: &'a [SpatialSpan]) -> impl Iterator<Item = &'a SpatialSpan> {
        let mut kept = kept.iter().peekable();
        self.spans
            .iter()
            .filter(move |span| kept.next_if_eq(span).is_none())
    }
}

/// The spans that hold text, with a confidence between 0 and 1. Digits in two sizes that may not be one amount are marked,
/// so that the confidence of the result shows it too. The others are joined when the text is laid out.
pub(super) fn usable_spans(mut spans: Vec<SpatialSpan>) -> Vec<SpatialSpan> {
    spans.retain(|span| !span.text.trim().is_empty());
    for span in &mut spans {
        span.confidence = span.known_confidence();
    }
    for JoinedSpan { span, sources } in join_split_amounts(spans.clone()) {
        if let [source] = sources[..] {
            spans[source].confidence = span.confidence;
        }
    }
    spans
}

fn weakest(spans: &[&SpatialSpan]) -> Option<f32> {
    let confidences = spans.iter().map(|span| span.confidence);
    confidences.min_by(f32::total_cmp)
}

/// `one` for one span, "3 `many`" for three, with the weakest confidence. Never the text: it may be a secret.
fn removed_reason(spans: &[&SpatialSpan], one: &str, many: &str) -> Option<String> {
    let weakest = weakest(spans)?;
    Some(match spans.len() {
        1 => format!("{one} (read at {weakest:.2})"),
        n => format!("{n} {many} (the weakest read at {weakest:.2})"),
    })
}

/// `one` for one line, "3 `many`" for three.
fn counted(lines: usize, one: &str, many: &str) -> Option<String> {
    match lines {
        0 => None,
        1 => Some(one.to_string()),
        n => Some(format!("{n} {many}")),
    }
}

impl DoculaPipeline {
    /// The first page and its text: from the file's own text layer when it has a usable one, else by OCR. Pictures beside
    /// the text layer are read by OCR too.
    pub(super) fn read_first_page(
        &self,
        source: &DocumentSource,
    ) -> Result<Reading, DoculaPipelineError> {
        let report = self.router.route_source(source)?;
        let mut unread = Unread::later_pages(&report);
        let (mut text, is_searchable_scan, pictures) = match report.routes.into_iter().next() {
            Some(PageRoute::BornDigital {
                text_layer,
                is_searchable_scan,
                pictures,
                ..
            }) => (text_layer, is_searchable_scan, pictures),
            route => {
                let mut reading = self.read_buffer(self.render_or_load_source(source)?, unread)?;
                if let Some(PageRoute::NeedsOcr { undrawn_text, .. }) = route {
                    reading.spans.extend(usable_spans(undrawn_text));
                }
                return Ok(reading);
            }
        };
        let buffer = if source.is_pdf() {
            self.render_or_load_source(source)?
        } else {
            self.office_rasterizer
                .render_spans(&text, 0, self.config.dpi)?
        };
        let of_pictures = self.read_pictures(&buffer, pictures)?;
        text.extend(of_pictures.spans);
        unread.add_pictures(0, &of_pictures.unread);
        Ok(Reading {
            is_searchable_scan,
            ..Reading::new(buffer, text, unread)
        })
    }

    /// Reads a page picture by OCR.
    pub(super) fn read_buffer(
        &self,
        buffer: PageRasterBuffer,
        unread: Unread,
    ) -> Result<Reading, DoculaPipelineError> {
        let spans = self.ocr_engine.extract_spans(&buffer.image)?;
        Ok(Reading::new(buffer, spans, unread))
    }

    /// What of `source` is lost when only a picture of its first page is read.
    pub(super) fn unread_beside_picture(
        &self,
        source: &DocumentSource,
    ) -> Result<Unread, DoculaPipelineError> {
        Ok(Unread::beside_picture(&self.router.route_source(source)?))
    }

    /// Judges a reading. `kept` is the text that is left of it for the model, `layout` the same text in
    /// lines, and `codes` the boxes of the optical codes: what OCR read inside one is not text. The reasons
    /// quote `layout` only, never removed text.
    pub(super) fn doubts(
        &self,
        reading: &Reading,
        kept: &[SpatialSpan],
        layout: &SpatialLayoutMap,
        codes: &[BoundingBox],
    ) -> Doubts {
        let is_censored = |span: &SpatialSpan| {
            self.config.enable_redaction
                && self.compliance_redactor.censors_span(span, &reading.spans)
        };
        let (mut censored, neighbours): (Vec<_>, Vec<_>) = reading
            .removed(kept)
            .filter(|span| !codes.iter().any(|code| code.contains_box(&span.bbox)))
            .partition(|span| is_censored(span));
        let text: Vec<_> = kept.iter().chain(censored.iter().copied()).collect();
        let text = [text, neighbours.clone()].concat();
        let only_censored = text.len() == censored.len();
        let with_other_text = censored
            .iter()
            .filter(|span| self.compliance_redactor.has_text_beside_matches(&span.text))
            .count();
        let doubtful = censored
            .iter()
            .filter(|span| self.compliance_redactor.is_doubtful(&span.text))
            .count();
        censored.retain(|span| !self.triage_gate.accepts(span.confidence));

        let mut reasons = self.triage_gate.doubtful_lines(layout);
        reasons.extend(removed_reason(
            &neighbours,
            "1 line is missing because it touches an optical code or censored text",
            "lines are missing because they touch an optical code or censored text",
        ));
        reasons.extend(removed_reason(
            &censored,
            "Low OCR confidence on 1 censored line",
            "censored lines have a low OCR confidence",
        ));
        reasons.extend(counted(
            with_other_text,
            "1 censored line held other text too, which is missing",
            "censored lines held other text too, which is missing",
        ));
        reasons.extend(counted(
            doubtful,
            "1 censored line looks like a card number, but may be another number",
            "censored lines look like card numbers, but may be other numbers",
        ));
        if text.is_empty() {
            reasons.push("No text was read from the page".to_string());
        } else if only_censored {
            reasons.push("All text of the page was censored".to_string());
        }
        if reading.is_searchable_scan {
            reasons.push(SEARCHABLE_SCAN.to_string());
        }
        reasons.extend(reading.unread.reasons());

        let is_complete = reading.unread.is_empty();
        Doubts {
            reasons,
            confidence: weakest(&text).filter(|_| is_complete).unwrap_or(0.0),
        }
    }
}
