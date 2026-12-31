use super::parts::{odf_header_marks, unread_parts};
use super::text::{Marks, note, odf_marks, ooxml_marks, read_page};
use super::zipio::{open_archive, read_entry};
use super::{born_digital_routes, rtf, text_span, unread_lines};
use crate::error::IngestError;
use crate::types::PageRoute;
use docula_core::{BoundingBox, Doubt, SpatialSpan, WordSubtype};

/// Extracted textual document partitioned into paginated sections.
#[derive(Clone, Debug, PartialEq)]
pub struct WordDocument {
    /// Pages of extracted spatial text spans.
    pub pages: Vec<Vec<SpatialSpan>>,
}

impl WordDocument {
    /// Converts word document pages into born-digital page routes.
    #[must_use]
    pub fn to_page_routes(&self) -> Vec<PageRoute> {
        born_digital_routes(self.pages.iter().cloned())
    }
}

/// Pure-Rust parser for word processing and rich/plain text documents.
pub struct WordProcessingReader;

impl WordProcessingReader {
    /// Ingests document bytes based on subtype into a [`WordDocument`].
    pub fn read_bytes(subtype: WordSubtype, bytes: &[u8]) -> Result<WordDocument, IngestError> {
        dispatch_subtype!(subtype, bytes;
            WordSubtype::Docx => Self::read_docx,
            WordSubtype::Odt => Self::read_odt,
            WordSubtype::PlainText => Self::read_plain_text,
            WordSubtype::Rtf => Self::read_rtf;
        WordSubtype::Doc => "Legacy binary .doc format is deprecated; please convert to .docx or .pdf")
    }

    /// Parses Microsoft Word OpenXML (`.docx`) ZIP streams.
    pub fn read_docx(bytes: &[u8]) -> Result<WordDocument, IngestError> {
        let others = ["header", "footer", "footnotes", "endnotes", "comments"];
        let others = others.map(|name| format!("word/{name}"));
        read_zip(
            bytes,
            ("DOCX", "word/document.xml", ooxml_marks),
            (&others.each_ref().map(String::as_str), ooxml_marks),
        )
    }

    /// Parses OpenDocument Text (`.odt`) ZIP streams.
    pub fn read_odt(bytes: &[u8]) -> Result<WordDocument, IngestError> {
        read_zip(
            bytes,
            ("ODT", "content.xml", odf_marks),
            (&["styles.xml"], odf_header_marks),
        )
    }

    /// Parses plain text bytes into paginated spatial spans.
    pub fn read_plain_text(bytes: &[u8]) -> Result<WordDocument, IngestError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| IngestError::OfficeFormat(format!("Invalid UTF-8 in plain text: {e}")))?;

        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        Ok(paginate_lines(&lines, &[]))
    }

    /// Parses rich text format (RTF) byte streams.
    pub fn read_rtf(bytes: &[u8]) -> Result<WordDocument, IngestError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| IngestError::OfficeFormat(format!("Invalid UTF-8 in RTF payload: {e}")))?;

        let read = rtf::read_rtf(text)?;
        let lines: Vec<&str> = read
            .text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        Ok(paginate_lines(&lines, &read.unread))
    }
}

/// Reads the `body` of a ZIP archive, given as format, part and elements, and looks what the `others` hold.
fn read_zip(
    bytes: &[u8],
    body: (&str, &str, Marks),
    others: (&[&str], Marks),
) -> Result<WordDocument, IngestError> {
    let (format, part, marks) = body;
    let mut archive = open_archive(bytes, format)?;
    let page = read_page(&read_entry(&mut archive, part, format)?, part, marks)?;
    let lines = page.lines();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut unread = page.unread;
    for doubt in unread_parts(&mut archive, others.0, others.1)? {
        note(&mut unread, doubt);
    }
    Ok(paginate_lines(&lines, &unread))
}

/// Chunks sequential text lines into pages of normalized spatial spans. The first page says what is `unread`.
fn paginate_lines(lines: &[&str], unread: &[Doubt]) -> WordDocument {
    let lines_per_page = 40;
    let mut pages = Vec::new();

    for (page_idx, chunk) in lines.chunks(lines_per_page).enumerate() {
        let count = chunk.len().max(1) as f32;
        let step = 0.90 / count;
        let mut page_spans = Vec::with_capacity(chunk.len());

        for (i, &line) in chunk.iter().enumerate() {
            let y0 = (0.05 + i as f32 * step).clamp(0.0, 1.0);
            let y1 = (y0 + step * 0.85).clamp(0.0, 1.0);

            let bbox = BoundingBox::from_coords_clamped(0.05, y0, 0.95, y1);
            page_spans.push(text_span(line.to_string(), bbox, page_idx));
        }
        pages.push(page_spans);
    }

    if pages.is_empty() {
        pages.push(Vec::new());
    }
    pages[0].extend(unread_lines(unread, 0));
    WordDocument { pages }
}
