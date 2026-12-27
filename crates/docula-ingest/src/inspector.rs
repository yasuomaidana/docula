use crate::error::IngestError;
use crate::types::RouterConfig;
use docula_core::{BoundingBox, SpatialSpan};
use lopdf::content::Content;
use lopdf::{Document, Encoding, Object, ObjectId};
use std::collections::BTreeMap;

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
    /// Whether the page has an image and invisible characters: a scan with the text layer of some OCR software.
    pub is_searchable_scan: bool,
    /// Extracted spatial text spans for born-digital routing.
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
        let page_dict = doc
            .get_object(page_id)
            .and_then(Object::as_dict)
            .map_err(|e| {
                IngestError::PdfStructure(format!("Page {page_number} dict not found: {e}"))
            })?;

        // 1. Inspect Fonts and /ToUnicode mapping streams
        let is_tounicode_corrupted = Self::evaluate_page_fonts(doc, page_dict, page_id);

        // 2. Inspect embedded images, and text that is there but not shown
        let content = Content::decode(&doc.get_page_content(page_id))
            .unwrap_or_else(|_| Content { operations: vec![] });
        let has_images = Self::inspect_embedded_images(doc, page_id)
            || content.operations.iter().any(|op| op.operator == "BI");
        let is_searchable_scan = has_images && Self::has_invisible_text(doc, page_id, &content);

        // 3. Extract digital text and check text quality
        let (has_valid_text, extracted_text) =
            Self::evaluate_page_text(doc, page_number, config, is_tounicode_corrupted);

        // 4. Construct spatial text spans if born-digital
        let mut spatial_spans = Vec::new();
        if has_valid_text && !is_tounicode_corrupted {
            spatial_spans =
                Self::extract_spatial_spans(doc, page_dict, page_id, page_index, &extracted_text);
        }

        Ok(PageInspection {
            page_index,
            page_number,
            has_valid_text,
            is_tounicode_corrupted,
            has_images,
            is_searchable_scan,
            spatial_spans,
        })
    }

    /// Evaluates all fonts on the page to verify `/ToUnicode` stream integrity.
    fn evaluate_page_fonts(
        doc: &Document,
        _page_dict: &lopdf::Dictionary,
        page_id: ObjectId,
    ) -> bool {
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

    /// Whether characters, not only blanks, are written in rendering mode 3, neither filled nor stroked. Mode and
    /// font are part of the graphics state that `q` saves and `Q` restores.
    fn has_invisible_text(doc: &Document, page_id: ObjectId, content: &Content) -> bool {
        const INVISIBLE: f32 = 3.0;
        let fonts = doc.get_page_fonts(page_id).unwrap_or_default();
        let encodings: BTreeMap<_, _> = fonts
            .into_iter()
            .filter_map(|(name, font)| Some((name, font.get_font_encoding(doc).ok()?)))
            .collect();
        let mut state = (0.0, None);
        let mut saved = Vec::new();
        for op in &content.operations {
            let operand = op.operands.first();
            match op.operator.as_str() {
                "q" => saved.push(state),
                "Q" => state = saved.pop().unwrap_or((0.0, None)),
                "Tr" => state.0 = operand.and_then(|o| o.as_float().ok()).unwrap_or(0.0),
                "Tf" => {
                    let name = operand.and_then(|o| o.as_name().ok());
                    state.1 = name.and_then(|name| encodings.get(name));
                }
                "Tj" | "TJ" | "'" | "\"" if state.0 == INVISIBLE => {
                    // The text is the last operand; `"` has two numbers before it.
                    let text = op.operands.last();
                    if text.is_some_and(|text| Self::holds_character(text, state.1)) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Whether the string, or a string of the array, has a character that is not a blank. Text that cannot be
    /// decoded counts as characters.
    fn holds_character(text: &Object, encoding: Option<&Encoding>) -> bool {
        let is_blank = |c: char| {
            c.is_whitespace()
                || c.is_control()
                || matches!(
                    c,
                    '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'
                )
        };
        match text {
            Object::Array(parts) => parts.iter().any(|p| Self::holds_character(p, encoding)),
            Object::String(bytes, _) if !bytes.is_empty() => {
                // An encoding of one byte per character leaves out bytes it does not know, so each is decoded alone.
                let size = match encoding {
                    Some(Encoding::UnicodeMapEncoding(_)) => bytes.len(),
                    _ => 1,
                };
                let decode = |part| Document::decode_text(encoding?, part).ok();
                bytes.chunks(size).any(|part| {
                    decode(part).is_none_or(|text| text.is_empty() || !text.chars().all(is_blank))
                })
            }
            _ => false,
        }
    }

    /// Extracts text and evaluates character counts and replacement character ratios.
    fn evaluate_page_text(
        doc: &Document,
        page_number: u32,
        config: &RouterConfig,
        is_tounicode_corrupted: bool,
    ) -> (bool, String) {
        if is_tounicode_corrupted {
            return (false, String::new());
        }

        let text = match doc.extract_text(&[page_number]) {
            Ok(t) => t,
            Err(_) => return (false, String::new()),
        };

        let non_whitespace: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let non_whitespace_count = non_whitespace.len();

        if non_whitespace_count < config.min_text_chars {
            return (false, text);
        }

        // Count replacement chars (\u{FFFD} or unmapped control characters)
        let replacement_count = non_whitespace
            .iter()
            .filter(|&&c| c == '\u{FFFD}' || c == '\0')
            .count();

        let ratio = replacement_count as f32 / non_whitespace_count as f32;
        if ratio > config.max_replacement_char_ratio {
            return (false, text);
        }

        (true, text)
    }

    /// Constructs spatial spans from the page's text streams or lines.
    fn extract_spatial_spans(
        doc: &Document,
        page_dict: &lopdf::Dictionary,
        page_id: ObjectId,
        page_index: usize,
        extracted_text: &str,
    ) -> Vec<SpatialSpan> {
        let mut spans = Vec::new();

        // Retrieve page boundary (MediaBox or CropBox)
        let (page_w, page_h) = Self::get_page_dimensions(doc, page_dict);

        // Attempt fine-grained content stream operation parsing
        let content_data = doc.get_page_content(page_id);
        if !content_data.is_empty()
            && let Ok(content) = Content::decode(&content_data)
        {
            spans = Self::parse_content_operations(&content, page_index, page_w, page_h);
        }

        // If content stream parsing yielded no spans, fallback to line-level layout
        if spans.is_empty() {
            let lines: Vec<&str> = extracted_text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();

            let total_lines = lines.len().max(1);
            let line_height = 0.85 / (total_lines as f32);

            for (idx, line) in lines.into_iter().enumerate() {
                let top_y = (0.05 + idx as f32 * line_height).clamp(0.0, 0.95);
                let bottom_y = (top_y + line_height.min(0.04)).clamp(top_y + 0.01, 1.0);
                let bbox = BoundingBox::from_coords_clamped(0.05, top_y, 0.95, bottom_y);

                if let Ok(span) = SpatialSpan::new(line.to_string(), bbox, page_index, 1.0) {
                    spans.push(span);
                }
            }
        }

        spans
    }

    /// Extracts `(width, height)` in points from the page dictionary.
    fn get_page_dimensions(doc: &Document, page_dict: &lopdf::Dictionary) -> (f32, f32) {
        let box_entry = page_dict
            .get(b"CropBox")
            .or_else(|_| page_dict.get(b"MediaBox"));
        if let Ok(entry) = box_entry
            && let Ok((_, obj)) = doc.dereference(entry)
            && let Ok(arr) = obj.as_array()
            && arr.len() == 4
        {
            let x0 = arr[0]
                .as_float()
                .or_else(|_| arr[0].as_i64().map(|i| i as f32))
                .unwrap_or(0.0);
            let y0 = arr[1]
                .as_float()
                .or_else(|_| arr[1].as_i64().map(|i| i as f32))
                .unwrap_or(0.0);
            let x1 = arr[2]
                .as_float()
                .or_else(|_| arr[2].as_i64().map(|i| i as f32))
                .unwrap_or(612.0);
            let y1 = arr[3]
                .as_float()
                .or_else(|_| arr[3].as_i64().map(|i| i as f32))
                .unwrap_or(792.0);
            return ((x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
        }
        (612.0, 792.0) // Standard US Letter default
    }

    /// Parses text matrices (`Tm`, `Td`, `T*`) and show operators to extract positioned spans.
    fn parse_content_operations(
        content: &Content,
        page_index: usize,
        page_w: f32,
        page_h: f32,
    ) -> Vec<SpatialSpan> {
        let mut spans = Vec::new();
        let mut curr_x = 0.0f32;
        let mut curr_y = 0.0f32;
        let mut font_size = 12.0f32;

        for op in &content.operations {
            match op.operator.as_str() {
                "Tf" => {
                    if let Some(size_obj) = op.operands.get(1) {
                        font_size = size_obj
                            .as_float()
                            .or_else(|_| size_obj.as_i64().map(|i| i as f32))
                            .unwrap_or(12.0)
                            .max(1.0);
                    }
                }
                "Tm" => {
                    if op.operands.len() >= 6 {
                        curr_x = op.operands[4]
                            .as_float()
                            .or_else(|_| op.operands[4].as_i64().map(|i| i as f32))
                            .unwrap_or(0.0);
                        curr_y = op.operands[5]
                            .as_float()
                            .or_else(|_| op.operands[5].as_i64().map(|i| i as f32))
                            .unwrap_or(0.0);
                    }
                }
                "Td" | "TD" => {
                    if op.operands.len() >= 2 {
                        let tx = op.operands[0]
                            .as_float()
                            .or_else(|_| op.operands[0].as_i64().map(|i| i as f32))
                            .unwrap_or(0.0);
                        let ty = op.operands[1]
                            .as_float()
                            .or_else(|_| op.operands[1].as_i64().map(|i| i as f32))
                            .unwrap_or(0.0);
                        curr_x += tx;
                        curr_y += ty;
                    }
                }
                "T*" => {
                    curr_y -= font_size * 1.2;
                }
                "Tj" | "'" | "\"" => {
                    if let Some(text_obj) = op.operands.first() {
                        let text_str = Self::extract_string_from_object(text_obj);
                        if !text_str.trim().is_empty() {
                            let norm_x0 = (curr_x / page_w).clamp(0.0, 1.0);
                            let norm_y0 = (1.0 - (curr_y + font_size) / page_h).clamp(0.0, 1.0);
                            let char_w = font_size * 0.5 * text_str.len() as f32;
                            let norm_x1 = ((curr_x + char_w) / page_w).clamp(norm_x0 + 0.01, 1.0);
                            let norm_y1 =
                                (norm_y0 + (font_size * 1.2) / page_h).clamp(norm_y0 + 0.01, 1.0);

                            let bbox = BoundingBox::from_coords_clamped(
                                norm_x0, norm_y0, norm_x1, norm_y1,
                            );
                            if let Ok(span) = SpatialSpan::new(text_str, bbox, page_index, 1.0) {
                                spans.push(span);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        spans
    }

    /// Extracts string from an Object (String or Array).
    fn extract_string_from_object(obj: &Object) -> String {
        match obj {
            Object::String(bytes, _) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        }
    }
}
