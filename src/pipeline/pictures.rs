//! Reads the pictures beside the digital text of a page, such as a receipt pasted into a report.

use super::reading::usable_spans;
use super::{DoculaPipeline, DoculaPipelineError};
use docula_core::{BoundingBox, PixelRect, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_ocr::OcrError;
use docula_preprocess::PageRasterBuffer;
use image::{GrayImage, Rgba, RgbaImage, imageops};

/// Whether a picture without visible lines of text can be more than a logo, a signature or a banner: it covers this share
/// of the page and is higher than this part of it. A crumpled receipt in a photo has no straight lines either.
const LARGE_SHARE: f32 = 0.04;
const LARGE_HEIGHT: f32 = 0.12;
/// A picture with text on it that covers so much of the page is the paper the text is written on.
const PAPER_SHARE: f32 = 0.5;
/// A picture with fewer lines of text is a logo or a signature.
const MIN_LINES: usize = 3;
/// In a row through a line of text the brightness jumps this often, by at least so much from one pixel to the second next.
const MIN_JUMPS: usize = 8;
const JUMP: u8 = 40;
/// The lowest line of text that can be read has so many rows of pixels. One higher than this part of the picture is none.
const MIN_ROWS: usize = 4;
const MAX_ROWS_SHARE: usize = 5;
/// Letters reach out of the box of their text by up to this part of its height.
const OVERHANG: f32 = 0.2;
/// Brightness of a picture that shows one colour only varies by less.
const PLAIN: u8 = 6;
/// So many places are read on a page, the largest first; each takes as long as a small scan. The others are reported.
const MAX_PLACES: usize = 16;
/// Boxes of digital text may cover a place so many times. Text that is written twice to look bold covers it twice.
const MAX_LAYERS: u64 = 16;

/// What was read of the pictures of a page.
pub(super) struct PictureText {
    pub spans: Vec<SpatialSpan>,
    /// Those that may hold text and could not be read. Where letters are drawn as shapes, finding no text counts so too.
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
            let gray = imageops::grayscale(&view);
            // The renderer leaves out a picture that it cannot unpack.
            if is_plain(&gray) {
                text.unread.push(place);
                continue;
            }
            let is_decoration = !place.is_outlined && is_decoration(&gray, &place);
            match self.ocr_engine.extract_spans(&view) {
                Ok(spans) => {
                    let spans = usable_spans(spans);
                    if spans.is_empty() && place.is_outlined {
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

/// Fills `area` with the middle colour of its edge.
fn paint_over(image: &mut RgbaImage, area: PixelRect) {
    let (width, height) = image.dimensions();
    let right = (area.x + area.width).min(width);
    let bottom = (area.y + area.height).min(height);
    if area.x >= right || area.y >= bottom {
        return;
    }
    let rows = (area.y..bottom).flat_map(|y| [(area.x, y), (right - 1, y)]);
    let columns = (area.x..right).flat_map(|x| [(x, area.y), (x, bottom - 1)]);
    let edge: Vec<[u8; 4]> = rows
        .chain(columns)
        .map(|(x, y)| image.get_pixel(x, y).0)
        .collect();
    let middle = |channel: usize| {
        let mut values: Vec<u8> = edge.iter().map(|pixel| pixel[channel]).collect();
        let half = values.len() / 2;
        *values.select_nth_unstable(half).1
    };
    let colour = Rgba([middle(0), middle(1), middle(2), middle(3)]);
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

fn is_plain(view: &GrayImage) -> bool {
    let brightness = || view.pixels().map(|pixel| pixel.0[0]);
    let darkest = brightness().min().unwrap_or(0);
    brightness().max().unwrap_or(0) - darkest < PLAIN
}

/// Whether a picture is a logo, a signature, a banner or the paper of a letter, and not something with text to read.
fn is_decoration(view: &GrayImage, place: &PicturePlace) -> bool {
    let height = place.bbox.bottom_right.y - place.bbox.top_left.y;
    let is_paper = place.share >= PAPER_SHARE && !place.text_on_it.is_empty();
    let is_large = place.share >= LARGE_SHARE && height >= LARGE_HEIGHT;
    (is_paper || !is_large)
        && lines_of_text(view) < MIN_LINES
        && lines_of_text(&imageops::rotate90(view)) < MIN_LINES
}

/// How many rows of print there are below each other.
fn lines_of_text(view: &GrayImage) -> usize {
    let is_print: Vec<bool> = view
        .rows()
        .map(|row| {
            let row: Vec<u8> = row.map(|pixel| pixel.0[0]).collect();
            let jumps = row
                .windows(3)
                .filter(|part| part[0].abs_diff(part[2]) >= JUMP);
            jumps.count() >= MIN_JUMPS
        })
        .collect();
    let max_rows = (is_print.len() / MAX_ROWS_SHARE).max(MIN_ROWS);
    is_print
        .split(|is_print| !is_print)
        .filter(|rows| (MIN_ROWS..=max_rows).contains(&rows.len()))
        .count()
}
