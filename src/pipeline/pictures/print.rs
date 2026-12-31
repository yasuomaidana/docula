//! Compares the print that a place shows with what OCR read there, so that nothing is left out in silence.

use docula_core::{BoundingBox, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_preprocess::{lines_of_large_print, lines_of_print};
use image::GrayImage;

/// So much of the length of a line has to be read. The boxes of OCR can end a little before the last letter.
const MIN_READ: f32 = 0.85;
/// Letters that stand below each other look like lines across the text. OCR reads them with their rows, which are not further
/// apart than this many inches.
const MAX_GAP: f32 = 0.28;
/// The confidence from which on a doubtful word can be one. Scribbles stay below it, "PAID" on its side had 0.58.
const MIN_WORD: f32 = 0.5;
/// The parts of the page that hold the letterhead and the footer.
const HEAD: f32 = 0.2;
const FOOT: f32 = 0.88;
/// A letterhead with a sender has fewer lines of print, one with an address has more.
const MIN_LINES: usize = 4;
/// A picture that is a part of the page of this size, and as high and as wide as this, can be a photo of a receipt that is
/// too crumpled to show straight lines.
const LARGE_SHARE: f32 = 0.04;
const LARGE_SIDE: f32 = 0.12;
/// A picture with text on it that covers so much of the page is the paper the text is written on.
const PAPER_SHARE: f32 = 0.5;

/// The lines of print in the picture of a place.
pub(super) struct Print<'a> {
    place: &'a PicturePlace,
    /// Within the place, from 0 to 1.
    lines: Vec<BoundingBox>,
    /// The size of the picture in pixels.
    size: (f32, f32),
    dpi: f32,
}

impl<'a> Print<'a> {
    pub fn of(view: &GrayImage, dpi: u32, place: &'a PicturePlace) -> Self {
        let size = (view.width() as f32, view.height() as f32);
        let part = |x: u32, y: u32| (x as f32 / size.0, y as f32 / size.1);
        let mut lines = lines_of_print(view, dpi);
        if lines.is_empty() {
            lines = lines_of_large_print(view, dpi);
        }
        let lines = lines.into_iter().map(|line| {
            let area = line.area;
            let from = part(area.x, area.y);
            let to = part(area.x + area.width, area.y + area.height);
            BoundingBox::from_coords_clamped(from.0, from.1, to.0, to.1)
        });
        Self {
            place,
            lines: lines.collect(),
            size,
            dpi: dpi as f32,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Whether the picture is so large, and as wide as high, that it can hold more than a line.
    fn is_large(&self) -> bool {
        let PicturePlace { bbox, share, .. } = self.place;
        *share >= LARGE_SHARE && bbox.width().min(bbox.height()) >= LARGE_SIDE
    }

    /// Whether `area` of the place stands in the letterhead or the footer of the page.
    fn is_in_letterhead(&self, area: &BoundingBox) -> bool {
        let (top, height) = (self.place.bbox.top_left.y, self.place.bbox.height());
        let on_page = |y: f32| top + y * height;
        on_page(area.bottom_right.y) <= HEAD || on_page(area.top_left.y) >= FOOT
    }

    /// Whether the picture may hold something that matters, as far as that can be said without reading it. Few lines in the
    /// letterhead are the sender.
    pub fn has_content(&self) -> bool {
        let is_paper = self.place.share >= PAPER_SHARE && !self.place.text_on_it.is_empty();
        (self.is_large() && !is_paper)
            || self.lines.len() >= MIN_LINES
            || self.lines.iter().any(|line| !self.is_in_letterhead(line))
    }

    /// Whether a doubtful word is part of a logo. The letters of a sender in a special font are often read with doubt,
    /// which says nothing about the document. Elsewhere it can be "PAID".
    pub fn is_of_sender(&self, word: &SpatialSpan) -> bool {
        self.lines.len() < MIN_LINES && self.is_in_letterhead(&word.bbox)
    }

    /// Whether a doubtful word without a digit is no text. Where no print is seen, OCR takes a leaf for a letter, and a
    /// scribble in a small picture for a word.
    pub fn is_noise(&self, word: &SpatialSpan) -> bool {
        let is_sign = word.text.trim().chars().count() == 1;
        self.lines.is_empty() && word.confidence < MIN_WORD && (is_sign || !self.is_large())
    }

    /// Whether every line is read. `spans` have their places within this one.
    pub fn is_read_by(&self, spans: &[SpatialSpan]) -> bool {
        let (width, height) = self.size;
        let is_upright = |bbox: &BoundingBox| bbox.height() * height > bbox.width() * width;
        let long = |upright: bool| -> f32 {
            let boxes = spans.iter().map(|span| &span.bbox);
            let boxes = boxes.filter(|bbox| is_upright(bbox) == upright);
            boxes
                .map(|bbox| (bbox.width() * width).max(bbox.height() * height))
                .sum()
        };
        // The direction of the text.
        let upright = long(true) > long(false);
        self.lines.iter().all(|line| {
            let reading = Reading::of(line, spans, self.size);
            let is_across = is_upright(line) != upright;
            let longest = MAX_GAP * self.dpi;
            reading.share() >= MIN_READ || is_across && reading.longest_gap() <= longest
        })
    }
}

/// What OCR read along a line of print, in pixels.
struct Reading {
    line: (f32, f32),
    /// From the start to the end of the line, within it. They can overlap.
    parts: Vec<(f32, f32)>,
}

impl Reading {
    fn of(line: &BoundingBox, spans: &[SpatialSpan], (width, height): (f32, f32)) -> Self {
        let is_upright = line.height() * height > line.width() * width;
        // Along the line, and across it.
        let sides = |bbox: &BoundingBox| {
            let (from, to) = (bbox.top_left, bbox.bottom_right);
            let level = (from.x * width, to.x * width);
            let upright = (from.y * height, to.y * height);
            if is_upright {
                (upright, level)
            } else {
                (level, upright)
            }
        };
        let (line, (top, bottom)) = sides(line);
        let middle = f32::midpoint(top, bottom);
        let part = |span: &SpatialSpan| {
            let ((from, to), (top, bottom)) = sides(&span.bbox);
            let is_on_line = (top..=bottom).contains(&middle);
            let (from, to) = (from.max(line.0), to.min(line.1));
            (is_on_line && from < to).then_some((from, to))
        };
        let mut parts: Vec<_> = spans.iter().filter_map(part).collect();
        parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { line, parts }
    }

    /// The parts of the line that are not read.
    fn gaps(&self) -> impl Iterator<Item = f32> {
        let end = (self.line.1, self.line.1);
        let mut read_to = self.line.0;
        self.parts
            .iter()
            .copied()
            .chain([end])
            .map(move |(from, to)| {
                let gap = (from - read_to).max(0.0);
                read_to = read_to.max(to);
                gap
            })
    }

    fn longest_gap(&self) -> f32 {
        self.gaps().fold(0.0, f32::max)
    }

    /// How much of the length of the line is read, from 0 to 1.
    fn share(&self) -> f32 {
        let length = (self.line.1 - self.line.0).max(f32::EPSILON);
        1.0 - self.gaps().sum::<f32>() / length
    }
}
