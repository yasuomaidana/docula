//! Reads the pictures beside the digital text of a page, such as a receipt pasted into a report.

use super::outlined::{Sheet, unread_lines};
use super::reading::usable_spans;
use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::{BoundingBox, PixelRect, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_ocr::OcrError;
use docula_preprocess::{
    PageRasterBuffer, PrintLine, is_one_colour, lines_of_print, rgba_to_grayscale,
};
use image::{GrayImage, Rgba, RgbaImage};
use std::collections::HashMap;

/// Whether a picture without visible lines of text can be more than a logo, a signature or a banner: it covers this share
/// of the page and is higher than this part of it. A crumpled receipt in a photo has no straight lines either.
const LARGE_SHARE: f32 = 0.04;
const LARGE_HEIGHT: f32 = 0.12;
/// A picture with text on it that covers so much of the page is the paper the text is written on.
const PAPER_SHARE: f32 = 0.5;
/// A picture with fewer lines of print is a logo or a signature, unless it stands between the head and the foot of the page
/// and one of its lines is long. In the measured pages logos and signatures have up to 3 lines (one of 80 logos with text has 8)
/// and a picture with an address has 5 or more.
const MIN_LINES: usize = 4;
/// A line of a list is not higher than this part of the picture.
const MAX_LINE_SHARE: u32 = 5;
const HEAD: f32 = 0.2;
const FOOT: f32 = 0.88;
/// "Amount due: EUR 72.50" is 14.7 times as long as high or more, and 19 of 20 names in a signature are below 9.2.
const LONG_LINE: f32 = 14.0;
/// Letters reach out of the box of their text by up to this part of its height.
const OVERHANG: f32 = 0.2;
/// So many places are read on a page, the largest first; each takes as long as a small scan. The others are reported.
const MAX_PLACES: usize = 16;
/// Boxes of digital text may cover a place so many times. Text that is written twice to look bold covers it twice.
const MAX_LAYERS: u64 = 16;

/// What was read of the pictures of a page.
pub(super) struct PictureText {
    pub spans: Vec<SpatialSpan>,
    /// Those that may hold text and could not be read, and the lines drawn as shapes that OCR left out.
    pub unread: Vec<PicturePlace>,
}

impl DoculaPipeline {
    /// Reads each of the `pictures` on a page that is digital otherwise. `page` is the page as it is rendered.
    pub(super) fn read_pictures(
        &self,
        page: &PageRasterBuffer,
        mut pictures: Vec<PicturePlace>,
    ) -> Result<PictureText, DoculaPipelineError> {
        pictures.sort_by(|a, b| b.share.total_cmp(&a.share));
        let mut text = PictureText {
            spans: Vec::new(),
            unread: pictures.split_off(MAX_PLACES.min(pictures.len())),
        };
        for place in pictures {
            let Some(view) = without_digital_text(page, &place)? else {
                text.unread.push(place);
                continue;
            };
            let gray = rgba_to_grayscale(&view);
            // The renderer leaves out a picture that it cannot unpack.
            if is_one_colour(&gray) {
                text.unread.push(place);
                continue;
            }
            if !place.outlined.is_empty() {
                self.read_outlined(page, place, &view, &mut text)?;
                continue;
            }
            let is_decoration = is_decoration(&gray, page.dpi, &place);
            match self.ocr_engine.extract_spans(&view) {
                Ok(spans) => {
                    let spans = usable_spans(spans);
                    // It is no logo, so the engine may have missed its text.
                    if spans.is_empty() && !is_decoration {
                        text.unread.push(place);
                        continue;
                    }
                    text.spans.extend(
                        spans
                            .into_iter()
                            .filter(|span| !is_decoration || self.is_worth_a_look(span))
                            .map(|span| on_page(span, &place.bbox)),
                    );
                }
                Err(OcrError::NotConfigured) if is_decoration => {}
                Err(OcrError::NotConfigured) => text.unread.push(place),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(text)
    }

    /// Reads a place with text that is drawn as shapes. All that is read there counts.
    fn read_outlined(
        &self,
        page: &PageRasterBuffer,
        place: PicturePlace,
        view: &RgbaImage,
        text: &mut PictureText,
    ) -> Result<(), DoculaPipelineError> {
        let sheet = Sheet::around(view);
        let spans = match self.ocr_engine.extract_spans(&sheet.image) {
            Ok(spans) => usable_spans(spans).into_iter(),
            Err(OcrError::NotConfigured) => {
                text.unread.push(place);
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        let spans: Vec<_> = spans
            .map(|span| on_page(sheet.on_view(span), &place.bbox))
            .collect();
        text.unread.extend(unread_lines(page, &place, &spans));
        text.spans.extend(spans);
        Ok(())
    }

    /// Whether text in a logo or a signature counts. Letters in a special font are read with doubt on every letter of a
    /// sender, which says nothing about the document; a digit can be part of an amount.
    fn is_worth_a_look(&self, span: &SpatialSpan) -> bool {
        self.triage_gate.accepts(span.confidence) || span.text.chars().any(char::is_numeric)
    }
}

/// The place on the page, with the text of the text layer painted over in the colour around it. `None` if the boxes of
/// the text cover the place more than [`MAX_LAYERS`] times.
fn without_digital_text(
    page: &PageRasterBuffer,
    place: &PicturePlace,
) -> Result<Option<RgbaImage>, DoculaPipelineError> {
    let mut view = page.crop_region(&place.bbox)?;
    let mut left = MAX_LAYERS * u64::from(view.width()) * u64::from(view.height());
    for text in &place.text_on_it {
        let (from, to) = (text.top_left, text.bottom_right);
        let over = OVERHANG * (to.y - from.y);
        // In parts of the page, whose sides differ.
        let across = over * page.height() as f32 / page.width().max(1) as f32;
        let grown = BoundingBox::from_coords_clamped(
            from.x - across,
            from.y - over,
            to.x + across,
            to.y + over,
        );
        let area = on_place(&grown, &place.bbox).to_pixel_rect(view.width(), view.height());
        let pixels = u64::from(area.width) * u64::from(area.height);
        let Some(rest) = left.checked_sub(pixels) else {
            return Ok(None);
        };
        left = rest;
        paint_over(&mut view, area);
    }
    Ok(Some(view))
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
    let colour = colour_around(image, area);
    let right = (area.x + area.width).min(image.width());
    let bottom = (area.y + area.height).min(image.height());
    for (x, y) in (area.y..bottom).flat_map(|y| (area.x..right).map(move |x| (x, y))) {
        image.put_pixel(x, y, colour);
    }
}

/// The colour that most pixels at the edge of `area` have, white if it is empty.
pub(super) fn colour_around(image: &RgbaImage, area: PixelRect) -> Rgba<u8> {
    const WHITE: Rgba<u8> = Rgba([255; 4]);
    let right = (area.x + area.width).min(image.width());
    let bottom = (area.y + area.height).min(image.height());
    if area.x >= right || area.y >= bottom {
        return WHITE;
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
    common.map_or(WHITE, |(colour, _)| colour)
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

/// Whether a picture is a logo, a signature, a banner or the paper of a letter, and not something with text to read.
fn is_decoration(view: &GrayImage, dpi: u32, place: &PicturePlace) -> bool {
    let (top, bottom) = (place.bbox.top_left.y, place.bbox.bottom_right.y);
    let is_paper = place.share >= PAPER_SHARE && !place.text_on_it.is_empty();
    let is_large = place.share >= LARGE_SHARE && bottom - top >= LARGE_HEIGHT;
    if is_large && !is_paper {
        return false;
    }
    let is_in_letter = bottom > HEAD && top < FOOT;
    let lines = lines_of_print(view, dpi);
    let is_low = |line: &&PrintLine| MAX_LINE_SHARE * line.height <= view.height();
    let is_long = |line: &PrintLine| line.aspect() >= LONG_LINE;
    lines.iter().filter(is_low).count() < MIN_LINES && !(is_in_letter && lines.iter().any(is_long))
}
