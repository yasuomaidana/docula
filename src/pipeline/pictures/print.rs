//! Compares the print that a place shows with what OCR read there, so that nothing is left out in silence.

use docula_core::{BoundingBox, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_preprocess::lines_of_print;
use image::GrayImage;

/// So much of the length of a line has to be read. The boxes of OCR can end a little before the last letter.
const MIN_READ: f32 = 0.85;
/// The box of OCR counts for print up to this part of its height beside it.
const REACH: f32 = 0.5;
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
}

impl<'a> Print<'a> {
    pub fn of(view: &GrayImage, dpi: u32, place: &'a PicturePlace) -> Self {
        let size = (view.width() as f32, view.height() as f32);
        let part = |x: u32, y: u32| (x as f32 / size.0, y as f32 / size.1);
        let lines = lines_of_print(view, dpi).into_iter().map(|line| {
            let area = line.area;
            let from = part(area.x, area.y);
            let to = part(area.x + area.width, area.y + area.height);
            BoundingBox::from_coords_clamped(from.0, from.1, to.0, to.1)
        });
        Self {
            place,
            lines: lines.collect(),
            size,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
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
        let PicturePlace { bbox, share, .. } = self.place;
        let is_paper = *share >= PAPER_SHARE && !self.place.text_on_it.is_empty();
        let is_large = *share >= LARGE_SHARE && bbox.width().min(bbox.height()) >= LARGE_SIDE;
        (is_large && !is_paper)
            || self.lines.len() >= MIN_LINES
            || self.lines.iter().any(|line| !self.is_in_letterhead(line))
    }

    /// Whether a doubtful word is part of a logo. The letters of a sender in a special font are often read with doubt,
    /// which says nothing about the document. Elsewhere it can be "PAID".
    pub fn is_of_sender(&self, word: &SpatialSpan) -> bool {
        self.lines.len() < MIN_LINES && self.is_in_letterhead(&word.bbox)
    }

    /// Whether every line is read. `spans` have their places within this one.
    pub fn is_read_by(&self, spans: &[SpatialSpan]) -> bool {
        let read = |line| read_share(line, spans, self.size) >= MIN_READ;
        self.lines.iter().all(read)
    }
}

/// How much of the length of `line` the spans at its height cover, from 0 to 1.
fn read_share(line: &BoundingBox, spans: &[SpatialSpan], (width, height): (f32, f32)) -> f32 {
    let is_upright = line.height() * height > line.width() * width;
    // Along the line, and across it.
    let sides = |bbox: &BoundingBox, reach: f32| {
        let (from, to) = (bbox.top_left, bbox.bottom_right);
        let (across, down) = (reach * height / width, reach);
        let level = (from.x - across, to.x + across);
        let upright = (from.y - down, to.y + down);
        if is_upright {
            (upright, level)
        } else {
            (level, upright)
        }
    };
    let ((start, end), (top, bottom)) = sides(line, 0.0);
    let middle = f32::midpoint(top, bottom);
    let on_line = spans.iter().map(|span| {
        let thin = (span.bbox.height() * height).min(span.bbox.width() * width);
        sides(&span.bbox, REACH * thin / height)
    });
    let on_line = on_line.filter(|(_, (top, bottom))| (*top..=*bottom).contains(&middle));
    let mut parts: Vec<_> = on_line.map(|(along, _)| along).collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut read, mut read_to) = (0.0, start);
    for (from, to) in parts {
        let (from, to) = (from.max(read_to), to.min(end));
        read += (to - from).max(0.0);
        read_to = read_to.max(to);
    }
    read / (end - start).max(f32::EPSILON)
}
