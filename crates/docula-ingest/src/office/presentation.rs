use super::parts::{ordered_parts, unread_parts};
use super::text::{Mark, PageText, note, odf_marks, ooxml_marks, read_page, read_pages};
use super::xml::{OfficeXml, Piece};
use super::zipio::{open_archive, read_entry, xml_entry_names};
use super::{text_span, unread_lines};
use crate::error::IngestError;
use crate::types::PageRoute;
use docula_core::{BoundingBox, Doubt, PresentationSubtype, SpatialSpan};
use quick_xml::events::BytesStart;

/// Extracted presentation slide with ordered text elements and spatial positions.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationSlide {
    /// 0-indexed slide position.
    pub slide_index: usize,
    /// Extracted text elements with spatial bounds.
    pub spans: Vec<SpatialSpan>,
}

impl PresentationSlide {
    /// Converts slide into born-digital page route.
    #[must_use]
    pub fn to_page_route(&self) -> PageRoute {
        PageRoute::BornDigital {
            page_index: self.slide_index,
            text_layer: self.spans.clone(),
            is_searchable_scan: false,
            undrawn_text: Vec::new(),
            pictures: Vec::new(),
        }
    }
}

/// Extracted presentation deck containing slides.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationDeck {
    /// Ordered slides in the presentation.
    pub slides: Vec<PresentationSlide>,
}

impl PresentationDeck {
    /// Converts deck slides into born-digital page routes.
    #[must_use]
    pub fn to_page_routes(&self) -> Vec<PageRoute> {
        self.slides
            .iter()
            .map(PresentationSlide::to_page_route)
            .collect()
    }
}

/// Pure-Rust parser for slide presentation formats (.pptx, .odp).
pub struct PresentationReader;

impl PresentationReader {
    /// Ingests presentation bytes based on subtype into a [`PresentationDeck`].
    pub fn read_bytes(
        subtype: PresentationSubtype,
        bytes: &[u8],
    ) -> Result<PresentationDeck, IngestError> {
        dispatch_subtype!(subtype, bytes;
            PresentationSubtype::Pptx => Self::read_pptx,
            PresentationSubtype::Odp => Self::read_odp;
        PresentationSubtype::Ppt => "Legacy binary .ppt format is deprecated; please convert to .pptx")
    }

    /// Parses Microsoft PowerPoint OpenXML (`.pptx`) ZIP streams.
    pub fn read_pptx(bytes: &[u8]) -> Result<PresentationDeck, IngestError> {
        let mut archive = open_archive(bytes, "PPTX")?;
        let parts = ordered_parts(
            &mut archive,
            ["ppt", "presentation", "sldId", "slides/slide"],
        )?;
        if parts.is_empty() {
            return Err(IngestError::OfficeFormat(
                "No slides found in PPTX presentation".into(),
            ));
        }
        let mut pages = Vec::with_capacity(parts.len());
        for part in parts {
            let xml = read_entry(&mut archive, &part.path, "PPTX")?;
            pages.push(read_page(&xml, &part.path, ooxml_marks)?);
        }
        let notes = ["ppt/notesSlides/", "ppt/comments/"];
        let mut unread = unread_parts(&mut archive, &notes, note_marks)?;
        for prefix in ["ppt/slideLayouts/", "ppt/slideMasters/"] {
            for path in xml_entry_names(&mut archive, prefix)? {
                let xml = read_entry(&mut archive, &path, "PPTX")?;
                note_background(OfficeXml::new(&xml, &path), &mut unread)?;
            }
        }
        Ok(deck(pages, unread))
    }

    /// Parses OpenDocument Presentation (`.odp`) ZIP streams.
    pub fn read_odp(bytes: &[u8]) -> Result<PresentationDeck, IngestError> {
        let mut archive = open_archive(bytes, "ODP")?;
        let xml = read_entry(&mut archive, "content.xml", "ODP")?;
        let pages = read_pages(&xml, "content.xml", odf_marks)?;
        Ok(deck(pages, Vec::new()))
    }
}

/// The slides of a deck. The first one says what is `unread` in the parts beside the slides.
fn deck(mut pages: Vec<PageText>, unread: Vec<Doubt>) -> PresentationDeck {
    if let Some(first) = pages.first_mut() {
        unread
            .into_iter()
            .for_each(|doubt| note(&mut first.unread, doubt));
    }
    let slides = pages.iter().enumerate().map(|(slide_index, page)| {
        let mut spans = stack_paragraphs(page.lines().into_iter(), slide_index);
        spans.extend(unread_lines(&page.unread, slide_index));
        PresentationSlide { slide_index, spans }
    });
    PresentationDeck {
        slides: slides.collect(),
    }
}

/// The elements of notes and comments. Every page of notes has the number of its slide in a field.
fn note_marks(element: &BytesStart<'_>) -> Mark {
    match element.local_name().as_ref() {
        "fld" => Mark::Skip(None),
        "text" => Mark::TextParagraph,
        _ => ooxml_marks(element),
    }
}

/// Notes the pictures and texts that a layout or master shows on its slides. The text of a placeholder is not shown.
fn note_background(mut xml: OfficeXml<'_>, unread: &mut Vec<Doubt>) -> Result<(), IngestError> {
    let (mut is_placeholder, mut in_text) = (false, false);
    while let Some(piece) = xml.next()? {
        match piece {
            Piece::Open(element) => match element.local_name().as_ref() {
                "sp" | "graphicFrame" => is_placeholder = false,
                "ph" => is_placeholder = true,
                "t" => in_text = true,
                "blip" => note(unread, Doubt::UnreadPicture),
                _ => {}
            },
            Piece::Close(element) if element.local_name().as_ref() == "t" => in_text = false,
            Piece::Text(text) if in_text && !is_placeholder && !text.trim().is_empty() => {
                note(unread, Doubt::UnreadPart);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Stacks `paragraphs` top to bottom as spatial spans on page `page_index`.
fn stack_paragraphs(
    paragraphs: impl ExactSizeIterator<Item = String>,
    page_index: usize,
) -> Vec<SpatialSpan> {
    let total = paragraphs.len().max(1) as f32;
    let step = 0.85 / total;

    paragraphs
        .enumerate()
        .map(|(i, text)| {
            let y0 = (0.08 + i as f32 * step).clamp(0.0, 1.0);
            let y1 = (y0 + step * 0.80).clamp(0.0, 1.0);
            let bbox = BoundingBox::from_coords_clamped(0.08, y0, 0.92, y1);
            text_span(text, bbox, page_index)
        })
        .collect()
}
