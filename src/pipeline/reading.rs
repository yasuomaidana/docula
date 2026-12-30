//! What was read of a document, and what about it is in doubt.
//!
//! The extraction takes a [`Reading`] and nothing else, so every entry point has to say which pages it did not
//! read. The reading keeps the text as it was read; codes and censored text are removed from a copy.
//! [`DoculaPipeline::doubts`] gets both, so text cannot be removed without being judged.

use super::{DoculaPipeline, DoculaPipelineError};
use docula_compliance::Judgement;
use docula_core::{BoundingBox, DocumentSource, JoinedSpan, SpatialSpan, join_split_amounts};
use docula_ingest::{DocumentRoutingReport, PageRoute};
use docula_ocr::SpatialLayoutMap;
use docula_preprocess::PageRasterBuffer;

/// Why the text layer of a searchable scan needs a person.
pub(super) const SEARCHABLE_SCAN: &str =
    "Scanned page with an embedded text layer, which was not compared with the picture";

/// The page of a document that is extracted, with its text. Made by [`Reading::new`] only.
pub(super) struct Reading {
    pub buffer: PageRasterBuffer,
    spans: Vec<SpatialSpan>,
    unread: Vec<String>,
    is_searchable_scan: bool,
}

/// Why the text of a reading needs a person, and the confidence of its weakest part.
#[must_use]
pub(super) struct Doubts {
    pub reasons: Vec<String>,
    /// 0.0 when no text was read or a page was not read.
    pub confidence: f32,
}

impl Reading {
    /// `unread` names the pages of the document that are not in `buffer`, such as "page 2".
    pub fn new(buffer: PageRasterBuffer, spans: Vec<SpatialSpan>, unread: Vec<String>) -> Self {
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

    /// The spans that are not in `kept`, which holds the others in the same order, and their places.
    fn removed<'a>(
        &'a self,
        kept: &'a [SpatialSpan],
    ) -> impl Iterator<Item = (usize, &'a SpatialSpan)> {
        let mut kept = kept.iter().peekable();
        let spans = self.spans.iter().enumerate();
        spans.filter(move |(_, span)| kept.next_if_eq(span).is_none())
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

/// Names the pages after the first: the pipeline reads one page of a document.
fn unread_pages(report: &DocumentRoutingReport) -> Vec<String> {
    let later = report.routes.iter().skip(1);
    later
        .map(|route| format!("page {}", route.page_index() + 1))
        .collect()
}

fn unread_reason(unread: &[String]) -> Option<String> {
    match unread {
        [] => None,
        [page] => Some(format!("1 page was not read: {page}")),
        [first, ..] => Some(format!(
            "{} pages were not read, the first is {first}",
            unread.len()
        )),
    }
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
pub(super) fn counted(lines: usize, one: &str, many: &str) -> Option<String> {
    match lines {
        0 => None,
        1 => Some(one.to_string()),
        n => Some(format!("{n} {many}")),
    }
}

impl DoculaPipeline {
    /// The first page and its text: from the file's own text layer when it has a usable one, else by OCR.
    pub(super) fn read_first_page(
        &self,
        source: &DocumentSource,
    ) -> Result<Reading, DoculaPipelineError> {
        let report = self.router.route_source(source)?;
        let unread = unread_pages(&report);
        let Some(PageRoute::BornDigital {
            text_layer,
            is_searchable_scan,
            ..
        }) = report.routes.into_iter().next()
        else {
            return self.read_buffer(self.render_or_load_source(source)?, unread);
        };
        let buffer = if source.is_pdf() {
            self.render_or_load_source(source)?
        } else {
            self.office_rasterizer
                .render_spans(&text_layer, 0, self.config.dpi)?
        };
        Ok(Reading {
            is_searchable_scan,
            ..Reading::new(buffer, text_layer, unread)
        })
    }

    /// Reads a page picture by OCR.
    pub(super) fn read_buffer(
        &self,
        buffer: PageRasterBuffer,
        unread: Vec<String>,
    ) -> Result<Reading, DoculaPipelineError> {
        let spans = self.ocr_engine.extract_spans(&buffer.image)?;
        Ok(Reading::new(buffer, spans, unread))
    }

    /// The pages of `source` that are lost when only its first page is rendered.
    pub(super) fn unread_pages(
        &self,
        source: &DocumentSource,
    ) -> Result<Vec<String>, DoculaPipelineError> {
        Ok(unread_pages(&self.router.route_source(source)?))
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
        let judged = if self.config.enable_redaction {
            self.compliance_redactor.judge_page(&reading.spans)
        } else {
            vec![Judgement::default(); reading.spans.len()]
        };
        let (censored, neighbours): (Vec<_>, Vec<_>) = reading
            .removed(kept)
            .map(|(at, span)| (judged[at], span))
            .filter(|(_, span)| !codes.iter().any(|code| code.contains_box(&span.bbox)))
            .partition(|(judged, _)| judged.is_censored);
        let count = |is_so: fn(&Judgement) -> bool| {
            censored.iter().filter(|(judged, _)| is_so(judged)).count()
        };
        let with_other_text = count(|judged| judged.holds_other_text);
        let doubtful = count(|judged| judged.is_doubtful);
        let (_, mut censored): (Vec<_>, Vec<_>) = censored.into_iter().unzip();
        let (_, neighbours): (Vec<_>, Vec<_>) = neighbours.into_iter().unzip();
        let text: Vec<_> = kept.iter().chain(censored.iter().copied()).collect();
        let text = [text, neighbours.clone()].concat();
        let only_censored = text.len() == censored.len();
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
        reasons.extend(unread_reason(&reading.unread));

        let is_complete = reading.unread.is_empty();
        Doubts {
            reasons,
            confidence: weakest(&text).filter(|_| is_complete).unwrap_or(0.0),
        }
    }
}
