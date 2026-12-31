use crate::error::IngestError;
use crate::page::{PageContent, PdfReader, Run};
use crate::types::{PicturePlace, RouterConfig};
use docula_core::SpatialSpan;
use lopdf::{Document, Object, ObjectId};

/// Internal evaluation details for a single PDF page.
#[derive(Debug, Clone)]
pub struct PageInspection {
    /// 0-indexed page index.
    pub page_index: usize,
    /// 1-indexed PDF page number.
    pub page_number: u32,
    /// Whether valid, decodable digital text meeting length thresholds is present.
    pub has_valid_text: bool,
    /// Whether any font has a missing, corrupt, or unparsable `/ToUnicode` stream.
    pub is_tounicode_corrupted: bool,
    /// Whether the page contains embedded raster images.
    pub has_images: bool,
    /// Whether the page has an image and characters nobody sees, because they are invisible or because the image was
    /// painted over them: a scan with the text layer of some OCR software.
    pub is_searchable_scan: bool,
    /// Whether pictures cover a good part of the page and there is little text, all of it visible: a scan with a
    /// stamp, a fax header or a signature. The text layer does not hold what the picture shows.
    pub is_annotated_scan: bool,
    /// Extracted spatial text spans for born-digital routing. A span with U+FFFD and confidence 0 holds text that
    /// could not be read.
    pub spatial_spans: Vec<SpatialSpan>,
    /// Text of annotations and form fields that is missing in a picture of the page, with confidence 0.
    pub undrawn_text: Vec<SpatialSpan>,
    /// Where pictures lie whose text is not in `spatial_spans`.
    pub pictures: Vec<PicturePlace>,
}

/// Low-level PDF object tree inspector built on `lopdf`.
pub struct PdfInspector;

impl PdfInspector {
    /// Inspects an individual page within the given `lopdf::Document`.
    ///
    /// # Errors
    /// Returns [`IngestError::PdfStructure`] if the page dictionary cannot be resolved.
    pub fn inspect_page(
        doc: &Document,
        page_index: usize,
        page_number: u32,
        page_id: ObjectId,
        config: &RouterConfig,
    ) -> Result<PageInspection, IngestError> {
        let mut reader = PdfReader::new(doc);
        Self::inspect(&mut reader, doc, page_index, (page_number, page_id), config)
    }

    /// Inspects a page with what is already known of the document. The pages share the work that a file may ask for.
    pub(crate) fn inspect<'a>(
        reader: &mut PdfReader<'a>,
        doc: &'a Document,
        page_index: usize,
        (page_number, page_id): (u32, ObjectId),
        config: &RouterConfig,
    ) -> Result<PageInspection, IngestError> {
        doc.get_dictionary(page_id).map_err(|e| {
            IngestError::PdfStructure(format!("Page {page_number} dict not found: {e}"))
        })?;

        // 1. Inspect Fonts and /ToUnicode mapping streams
        let is_tounicode_corrupted = Self::evaluate_page_fonts(reader, page_id);

        // 2. Read what the page draws, and look for text that is there but not shown
        let mut content = reader.read_page(page_id);
        let is_picture_page = content.picture_share() >= config.min_picture_share;
        reader.mark_text_below_pictures(&mut content, is_picture_page);
        reader.read_annotations(page_id, &mut content);
        let has_images = content.has_inline_picture || reader.has_picture(page_id);
        let mut runs = content.runs.iter();
        let is_searchable_scan =
            has_images && runs.any(|run| !run.is_visible && run.characters > 0);

        let characters: usize = content.runs.iter().map(|run| run.characters).sum();
        let is_annotated_scan =
            is_picture_page && !is_searchable_scan && characters < config.min_chars_on_picture;

        // 3. Find the pictures that nobody has read
        let pictures = reader.picture_places(&mut content, config);

        // 4. Check text quality, and construct spatial text spans if born-digital
        let has_valid_text = !is_tounicode_corrupted && Self::has_valid_text(&content, config);
        let spatial_spans = if has_valid_text {
            Self::spatial_spans(content.runs.iter().chain(&content.annotations), page_index)
        } else {
            Vec::new()
        };

        Ok(PageInspection {
            page_index,
            page_number,
            has_valid_text,
            is_tounicode_corrupted,
            has_images,
            is_searchable_scan,
            is_annotated_scan,
            spatial_spans,
            undrawn_text: Self::spatial_spans(&content.undrawn, page_index),
            pictures,
        })
    }

    /// Evaluates all fonts on the page to verify `/ToUnicode` stream integrity.
    fn evaluate_page_fonts(reader: &mut PdfReader, page_id: ObjectId) -> bool {
        reader.page_fonts(page_id).into_iter().any(|font| {
            if let Ok(map) = font.get(b"ToUnicode") {
                return reader.is_damaged_map(map);
            }
            // The codes of such a font are the numbers of its glyphs, which say nothing about the characters.
            let name = |key: &[u8]| font.get(key).and_then(Object::as_name).ok();
            name(b"Subtype") == Some(b"Type0")
                && matches!(name(b"Encoding"), Some(b"Identity-H" | b"Identity-V"))
        })
    }

    /// Whether the page has enough characters, most of them known.
    fn has_valid_text(content: &PageContent, config: &RouterConfig) -> bool {
        let characters: usize = content.deciding_runs().map(|run| run.characters).sum();
        let unread: usize = content.deciding_runs().map(|run| run.unread).sum();
        characters >= config.min_text_chars.max(1)
            && unread as f32 / characters as f32 <= config.max_replacement_char_ratio
    }

    /// The runs as spans. One with a character that is not known, or with digits of which it is not certain that they
    /// belong together, has confidence 0, so that a person looks at it.
    fn spatial_spans<'r>(
        runs: impl IntoIterator<Item = &'r Run>,
        page_index: usize,
    ) -> Vec<SpatialSpan> {
        runs.into_iter()
            .filter(|run| run.characters > 0)
            .map(|run| {
                let is_certain = run.unread == 0 && !run.is_doubtful;
                let confidence = if is_certain { 1.0 } else { 0.0 };
                let bbox = run.bounding_box();
                SpatialSpan::with_clamped_confidence(&*run.text, bbox, page_index, confidence)
            })
            .collect()
    }
}
