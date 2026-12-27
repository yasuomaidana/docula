use crate::error::IngestError;
use crate::page::{PageContent, Run};
use crate::types::RouterConfig;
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
        doc.get_dictionary(page_id).map_err(|e| {
            IngestError::PdfStructure(format!("Page {page_number} dict not found: {e}"))
        })?;

        // 1. Inspect Fonts and /ToUnicode mapping streams
        let is_tounicode_corrupted = Self::evaluate_page_fonts(doc, page_id);

        // 2. Read what the page draws, and look for text that is there but not shown
        let mut content = PageContent::read(doc, page_id);
        let is_picture_page = content.picture_share() >= config.min_picture_share;
        if is_picture_page {
            content.hide_text_below_pictures();
        }
        let has_images = Self::inspect_embedded_images(doc, page_id) || content.has_inline_picture;
        let mut runs = content.runs.iter();
        let is_searchable_scan =
            has_images && runs.any(|run| !run.is_visible && run.characters > 0);

        let characters: usize = content.runs.iter().map(|run| run.characters).sum();
        let is_annotated_scan =
            is_picture_page && !is_searchable_scan && characters < config.min_chars_on_picture;

        // 3. Check text quality, and construct spatial text spans if born-digital
        let has_valid_text = !is_tounicode_corrupted && Self::has_valid_text(&content.runs, config);
        let spatial_spans = if has_valid_text {
            Self::spatial_spans(&content.runs, page_index)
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
        })
    }

    /// Evaluates all fonts on the page to verify `/ToUnicode` stream integrity.
    fn evaluate_page_fonts(doc: &Document, page_id: ObjectId) -> bool {
        let fonts = match doc.get_page_fonts(page_id) {
            Ok(f) => f,
            Err(_) => return false,
        };

        for (_name, font_dict) in fonts {
            // Check /ToUnicode stream presence and validity
            if let Ok(to_unicode_obj) = font_dict.get(b"ToUnicode") {
                if Self::is_to_unicode_object_corrupted(doc, to_unicode_obj) {
                    return true;
                }
            } else if let Ok(subtype) = font_dict.get(b"Subtype").and_then(Object::as_name)
                && subtype == b"Type0"
                && let Ok(encoding) = font_dict.get(b"Encoding").and_then(Object::as_name)
                && (encoding == b"Identity-H" || encoding == b"Identity-V")
            {
                // If font is a Type0 (CID) font with Identity encoding and lacks ToUnicode,
                // glyph IDs cannot be translated to Unicode characters!
                return true;
            }
        }

        false
    }

    /// Checks if a `/ToUnicode` object is invalid, un-decompressible, empty, or lacks CMap syntax.
    fn is_to_unicode_object_corrupted(doc: &Document, obj: &Object) -> bool {
        let resolved = match obj {
            Object::Reference(id) => match doc.get_object(*id) {
                Ok(o) => o,
                Err(_) => return true,
            },
            other => other,
        };

        match resolved {
            Object::Stream(stream) => {
                let content = match stream.decompressed_content() {
                    Ok(c) => c,
                    Err(_) => return true,
                };

                if content.is_empty() {
                    return true;
                }

                // Check for standard CMap tokens
                let has_cmap_tokens = content
                    .windows(9)
                    .any(|w| w == b"begincmap" || w == b"beginCMap")
                    || content.windows(11).any(|w| w == b"beginbfchar")
                    || content.windows(12).any(|w| w == b"beginbfrange")
                    || content.windows(7).any(|w| w == b"CIDInit");

                !has_cmap_tokens
            }
            _ => true,
        }
    }

    /// Resolves `dict[key]` (following an indirect reference) to a dictionary, if it is one.
    fn dictionary_entry<'a>(
        doc: &'a Document,
        dict: &'a lopdf::Dictionary,
        key: &[u8],
    ) -> Option<&'a lopdf::Dictionary> {
        let entry = dict.get(key).ok()?;
        doc.dereference(entry).ok()?.1.as_dict().ok()
    }

    /// Whether the resources of the page, its own or inherited ones, hold an `/XObject` of subtype `/Image`.
    fn inspect_embedded_images(doc: &Document, page_id: ObjectId) -> bool {
        let Ok((own, inherited)) = doc.get_page_resources(page_id) else {
            return false;
        };
        let inherited = inherited
            .into_iter()
            .filter_map(|id| doc.get_dictionary(id).ok());
        own.into_iter()
            .chain(inherited)
            .any(|resources| Self::resources_hold_image(doc, resources, 4))
    }

    /// Looks for an image in `resources` and in the forms they name, `depth` levels down.
    fn resources_hold_image(doc: &Document, resources: &lopdf::Dictionary, depth: u8) -> bool {
        let Some(xobjects) = Self::dictionary_entry(doc, resources, b"XObject") else {
            return false;
        };
        xobjects.iter().any(|(_, value)| {
            let Ok(Object::Stream(stream)) = doc.dereference(value).map(|(_, object)| object)
            else {
                return false;
            };
            match stream.dict.get(b"Subtype").and_then(Object::as_name) {
                Ok(b"Image") => true,
                Ok(b"Form") if depth > 0 => Self::dictionary_entry(doc, &stream.dict, b"Resources")
                    .is_some_and(|inner| Self::resources_hold_image(doc, inner, depth - 1)),
                _ => false,
            }
        })
    }

    /// Whether the page has enough characters, most of them known.
    fn has_valid_text(runs: &[Run], config: &RouterConfig) -> bool {
        let characters: usize = runs.iter().map(|run| run.characters).sum();
        let unread: usize = runs.iter().map(|run| run.unread).sum();
        characters >= config.min_text_chars.max(1)
            && unread as f32 / characters as f32 <= config.max_replacement_char_ratio
    }

    /// The runs as spans. One with a character that is not known has confidence 0, so that a person looks at it.
    fn spatial_spans(runs: &[Run], page_index: usize) -> Vec<SpatialSpan> {
        runs.iter()
            .filter(|run| run.characters > 0)
            .map(|run| {
                let confidence = if run.unread == 0 { 1.0 } else { 0.0 };
                let bbox = run.bounding_box();
                SpatialSpan::with_clamped_confidence(&*run.text, bbox, page_index, confidence)
            })
            .collect()
    }
}
