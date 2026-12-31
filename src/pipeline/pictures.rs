//! Reads the pictures beside the digital text of a page, such as a receipt pasted into a report.

mod print;

use super::reading::usable_spans;
use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::{BoundingBox, PixelRect, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_ocr::OcrError;
use docula_preprocess::{PageRasterBuffer, is_one_colour, rgba_to_grayscale};
use image::{Rgba, RgbaImage};
use print::Print;
use std::collections::HashMap;

/// A place that covers less of the page is only read by OCR if it shows a line of print: 50 by 50 points on an A4 page.
const SMALL_SHARE: f32 = 0.005;
/// Letters reach out of the box of their word by up to this part of its height.
const OVERHANG: f32 = 0.2;
/// So many places are read by OCR on a page, the largest first, and all of them together are not larger than so many pages.
/// The boxes of places can lie in each other. The others are reported.
const MAX_PLACES: usize = 32;
const MAX_PAGES: f32 = 4.0;
/// What is painted over may cover a place so many times. Text that is written twice to look bold covers it twice.
const MAX_LAYERS: u64 = 16;

/// What was read of the pictures of a page.
pub(super) struct PictureText {
    pub spans: Vec<SpatialSpan>,
    /// Those that hold text which was not read, or not all of it, or that may do so.
    pub unread: Vec<PicturePlace>,
}

/// How much OCR may still do for a page.
struct Work {
    places: usize,
    pages: f32,
}

impl Work {
    fn spend(&mut self, place: &PicturePlace) -> bool {
        let pages = self.pages - place.bbox.width() * place.bbox.height();
        let is_enough = self.places > 0 && pages >= 0.0;
        if is_enough {
            (self.places, self.pages) = (self.places - 1, pages);
        }
        is_enough
    }
}

impl DoculaPipeline {
    /// Reads each of the `pictures` on a page that is digital otherwise. `page` is the page as it is rendered.
    pub(super) fn read_pictures(
        &self,
        page: &PageRasterBuffer,
        mut pictures: Vec<PicturePlace>,
    ) -> Result<PictureText, DoculaPipelineError> {
        pictures.sort_by(|a, b| b.share.total_cmp(&a.share));
        let mut work = Work {
            places: MAX_PLACES,
            pages: MAX_PAGES,
        };
        let mut text = PictureText {
            spans: Vec::new(),
            unread: Vec::new(),
        };
        for place in pictures {
            if !self.read_picture(page, &place, &mut work, &mut text.spans)? {
                text.unread.push(place);
            }
        }
        Ok(text)
    }

    /// Adds what is read in a place to `text`. `false` if that is not all, or if it is not known.
    fn read_picture(
        &self,
        page: &PageRasterBuffer,
        place: &PicturePlace,
        work: &mut Work,
        text: &mut Vec<SpatialSpan>,
    ) -> Result<bool, DoculaPipelineError> {
        if place.has_slanted_text {
            return Ok(false);
        }
        let Some(view) = without_the_rest(page, place)? else {
            return Ok(false);
        };
        let gray = rgba_to_grayscale(&view);
        // The renderer leaves out a picture that it cannot unpack.
        if is_one_colour(&gray) {
            return Ok(false);
        }
        let print = Print::of(&gray, page.dpi, place);
        if place.share < SMALL_SHARE && print.is_empty() {
            return Ok(true);
        }
        if !work.spend(place) {
            return Ok(false);
        }
        let spans = match self.ocr_engine.extract_spans(&view) {
            Ok(spans) => usable_spans(spans),
            Err(OcrError::NotConfigured) => return Ok(!print.has_content()),
            Err(error) => return Err(error.into()),
        };
        let is_read = print.is_read_by(&spans);
        // Where no print is seen, OCR takes a leaf or a face for a sign or two.
        let is_noise = print.is_empty() && spans.iter().all(|span| self.is_doubtful_sign(span));
        let spans = spans.into_iter().filter(|span| {
            !is_noise && (self.is_clear_or_digit(span) || !print.is_of_sender(span))
        });
        text.extend(spans.map(|span| on_page(span, &place.bbox)));
        Ok(is_read)
    }

    /// Whether a word counts wherever it stands. U+FFFD is print that could not be read, so it can be a digit.
    fn is_clear_or_digit(&self, span: &SpatialSpan) -> bool {
        let can_be_digit = |c: char| c.is_numeric() || c == '\u{FFFD}';
        self.triage_gate.accepts(span.confidence) || span.text.chars().any(can_be_digit)
    }

    fn is_doubtful_sign(&self, span: &SpatialSpan) -> bool {
        span.text.trim().chars().count() == 1 && !self.is_clear_or_digit(span)
    }
}

/// The place on the page. The words of the text layer, and what is beside the pictures, are painted over in the colour
/// around them. `None` if their boxes cover the place more than [`MAX_LAYERS`] times.
fn without_the_rest(
    page: &PageRasterBuffer,
    place: &PicturePlace,
) -> Result<Option<RgbaImage>, DoculaPipelineError> {
    let mut view = page.crop_region(&place.bbox)?;
    let words = place.text_on_it.iter().map(|word| grown(word, page));
    // First what is beside the pictures, whose colour is that of the paper and not of a word on it.
    let boxes = place.beside.iter().cloned().chain(words);
    let mut left = MAX_LAYERS * u64::from(view.width()) * u64::from(view.height());
    for area in boxes {
        let area = on_place(&area, &place.bbox).to_pixel_rect(view.width(), view.height());
        let pixels = u64::from(area.width) * u64::from(area.height);
        let Some(rest) = left.checked_sub(pixels) else {
            return Ok(None);
        };
        left = rest;
        paint_over(&mut view, area);
    }
    Ok(Some(view))
}

/// The box of a word with the letters that reach out of it.
fn grown(word: &BoundingBox, page: &PageRasterBuffer) -> BoundingBox {
    let (from, to) = (word.top_left, word.bottom_right);
    let over = OVERHANG * (to.y - from.y);
    // In parts of the page, whose sides differ.
    let across = over * page.height() as f32 / page.width().max(1) as f32;
    BoundingBox::from_coords_clamped(from.x - across, from.y - over, to.x + across, to.y + over)
}

/// From the coordinates of the page to those of a place.
fn on_place(area: &BoundingBox, place: &BoundingBox) -> BoundingBox {
    let (from, to) = (place.top_left, place.bottom_right);
    let x = |x: f32| (x - from.x) / (to.x - from.x);
    let y = |y: f32| (y - from.y) / (to.y - from.y);
    let (start, end) = (area.top_left, area.bottom_right);
    BoundingBox::from_coords_clamped(x(start.x), y(start.y), x(end.x), y(end.y))
}

/// Fills `area` with the colour that most pixels of its edge have.
fn paint_over(image: &mut RgbaImage, area: PixelRect) {
    let (width, height) = image.dimensions();
    let right = (area.x + area.width).min(width);
    let bottom = (area.y + area.height).min(height);
    if area.x >= right || area.y >= bottom {
        return;
    }
    let rows = (area.y..bottom).flat_map(|y| [(area.x, y), (right - 1, y)]);
    let columns = (area.x..right).flat_map(|x| [(x, area.y), (x, bottom - 1)]);
    let mut counts: HashMap<Rgba<u8>, usize> = HashMap::new();
    for (x, y) in rows.chain(columns) {
        *counts.entry(*image.get_pixel(x, y)).or_default() += 1;
    }
    // Of two that are equally common always the same one.
    let common = counts
        .into_iter()
        .max_by_key(|(colour, count)| (*count, colour.0));
    let Some((colour, _)) = common else {
        return;
    };
    for (x, y) in (area.y..bottom).flat_map(|y| (area.x..right).map(move |x| (x, y))) {
        image.put_pixel(x, y, colour);
    }
}

/// From the coordinates of a place to those of the page.
fn on_page(span: SpatialSpan, place: &BoundingBox) -> SpatialSpan {
    let (from, to) = (place.top_left, place.bottom_right);
    let x = |share: f32| from.x + share * (to.x - from.x);
    let y = |share: f32| from.y + share * (to.y - from.y);
    let (start, end) = (span.bbox.top_left, span.bbox.bottom_right);
    let bbox = BoundingBox::from_coords_clamped(x(start.x), y(start.y), x(end.x), y(end.y));
    SpatialSpan { bbox, ..span }
}
