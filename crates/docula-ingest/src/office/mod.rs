/// Rejects empty payloads, then dispatches `$subtype` to its reader; `$legacy` is the deprecated
/// binary variant that is refused with `$message`.
macro_rules! dispatch_subtype {
    ($subtype:expr, $bytes:expr; $($variant:path => $reader:path),+; $legacy:path => $message:expr) => {{
        if $bytes.is_empty() {
            return Err(IngestError::EmptyPayload);
        }
        match $subtype {
            $($variant => $reader($bytes),)+
            $legacy => Err(IngestError::OfficeFormat($message.into())),
        }
    }};
}

mod ods;
mod parts;
pub mod presentation;
mod rtf;
pub mod spreadsheet;
mod text;
pub mod word;
mod xlsx;
mod xml;
mod zipio;

pub use presentation::{PresentationDeck, PresentationReader, PresentationSlide};
pub use spreadsheet::{SpreadsheetCell, SpreadsheetReader, SpreadsheetSheet, SpreadsheetWorkbook};
pub use word::{WordDocument, WordProcessingReader};

use crate::error::IngestError;
use crate::types::{DocumentRoutingReport, PageRoute};
use docula_core::{BoundingBox, DocumentSource, Doubt, OfficeFormat, SpatialSpan};
use std::fs;

/// Central orchestrator for inspecting and routing ofimatic and office suite documents.
pub struct OfficeInspector;

impl OfficeInspector {
    /// Ingests and routes raw bytes according to the specified [`OfficeFormat`].
    pub fn inspect_bytes(
        format: OfficeFormat,
        bytes: &[u8],
    ) -> Result<DocumentRoutingReport, IngestError> {
        let routes = match format {
            OfficeFormat::Spreadsheet(subtype) => {
                let workbook = SpreadsheetReader::read_bytes(subtype, bytes)?;
                workbook.to_page_routes()
            }
            OfficeFormat::Presentation(subtype) => {
                let deck = PresentationReader::read_bytes(subtype, bytes)?;
                deck.to_page_routes()
            }
            OfficeFormat::WordProcessing(subtype) => {
                let doc = WordProcessingReader::read_bytes(subtype, bytes)?;
                doc.to_page_routes()
            }
        };

        Ok(DocumentRoutingReport::new(routes))
    }

    /// Evaluates a [`DocumentSource`] representing an office document.
    pub fn inspect_source(source: &DocumentSource) -> Result<DocumentRoutingReport, IngestError> {
        match source {
            DocumentSource::OfficeBytes { format, data } => Self::inspect_bytes(*format, data),
            DocumentSource::OfficePath { path, format } => {
                let bytes = fs::read(path)?;
                Self::inspect_bytes(*format, &bytes)
            }
            _ => Err(IngestError::OfficeFormat(
                "Source is not an office document variant".into(),
            )),
        }
    }
}

/// Turns one text layer per page into born-digital page routes.
pub(crate) fn born_digital_routes(
    layers: impl Iterator<Item = Vec<SpatialSpan>>,
) -> Vec<PageRoute> {
    layers
        .enumerate()
        .map(|(page_index, text_layer)| PageRoute::BornDigital {
            page_index,
            text_layer,
            is_searchable_scan: false,
            undrawn_text: Vec::new(),
            pictures: Vec::new(),
        })
        .collect()
}

/// A span for a text of the file. It is in doubt when a character of it is not known: U+FFFD, or one of the private use
/// area, which looks different in each font.
pub(crate) fn text_span(text: String, bbox: BoundingBox, page_index: usize) -> SpatialSpan {
    let is_unknown = |c: char| matches!(c, '\u{FFFD}' | '\u{E000}'..='\u{F8FF}');
    let is_readable = !text.contains(is_unknown);
    let mut span = SpatialSpan::with_clamped_confidence(text, bbox, page_index, 1.0);
    if !is_readable {
        span.distrust(Doubt::UnreadableText);
    }
    span
}

/// A span for something in the file that is not read, so that a person looks at it.
pub(crate) fn unread_span(doubt: Doubt, bbox: BoundingBox, page_index: usize) -> SpatialSpan {
    let mut span = SpatialSpan::with_clamped_confidence("\u{FFFD}", bbox, page_index, 0.0);
    span.distrust(doubt);
    span
}

/// A line for each cause, on the first page of a text or on a slide, below its text, which ends at 0.95.
pub(crate) fn unread_lines(
    unread: &[Doubt],
    page_index: usize,
) -> impl Iterator<Item = SpatialSpan> {
    unread.iter().enumerate().map(move |(at, &doubt)| {
        let top = 0.96 + at as f32 * 0.02;
        let bbox = BoundingBox::from_coords_clamped(0.05, top, 0.95, top + 0.015);
        unread_span(doubt, bbox, page_index)
    })
}
