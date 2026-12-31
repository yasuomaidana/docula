//! Reads text that is drawn as shapes. The file says where each line of it stands, so a line that OCR leaves out is known.

use super::pictures::colour_around;
use docula_core::{BoundingBox, PixelRect, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_preprocess::PageRasterBuffer;
use image::RgbaImage;
use image::imageops::replace;

/// The detector enlarges a picture whose shorter side is below this, and then the letters of a thin strip are too large
/// for it.
const MIN_SIDE: u32 = 736;
/// So much of the length of a line has to be read. The boxes of OCR can end a little before the last letter.
const MIN_READ: f32 = 0.85;

/// A picture on a larger sheet of the same colour.
pub(super) struct Sheet {
    pub image: RgbaImage,
    place: PixelRect,
}

impl Sheet {
    pub fn around(view: &RgbaImage) -> Self {
        let (width, height) = view.dimensions();
        let size = (width.max(MIN_SIDE), height.max(MIN_SIDE));
        let whole = |x, y, width, height| PixelRect {
            x,
            y,
            width,
            height,
        };
        let place = whole((size.0 - width) / 2, (size.1 - height) / 2, width, height);
        let paper = colour_around(view, whole(0, 0, width, height));
        let mut image = RgbaImage::from_pixel(size.0, size.1, paper);
        replace(&mut image, view, place.x.into(), place.y.into());
        Self { image, place }
    }

    /// From the coordinates of the sheet to those of the picture.
    pub fn on_view(&self, span: SpatialSpan) -> SpatialSpan {
        let along = |share: f32, size: u32, from: u32, length: u32| {
            (share * size as f32 - from as f32) / length.max(1) as f32
        };
        let x = |x| along(x, self.image.width(), self.place.x, self.place.width);
        let y = |y| along(y, self.image.height(), self.place.y, self.place.height);
        let (from, to) = (span.bbox.top_left, span.bbox.bottom_right);
        let bbox = BoundingBox::from_coords_clamped(x(from.x), y(from.y), x(to.x), y(to.y));
        SpatialSpan { bbox, ..span }
    }
}

/// The lines of `place` that `spans` leave out or read only in part, each as a place of its own.
pub(super) fn unread_lines<'a>(
    page: &PageRasterBuffer,
    place: &'a PicturePlace,
    spans: &'a [SpatialSpan],
) -> impl Iterator<Item = PicturePlace> + 'a {
    let size = (page.width() as f32, page.height() as f32);
    let is_read = move |line: &&BoundingBox| read_share(line, spans, size) >= MIN_READ;
    let lines = place.outlined.iter().filter(move |line| !is_read(line));
    lines.map(|line| PicturePlace {
        bbox: *line,
        outlined: vec![*line],
        ..place.clone()
    })
}

/// How much of the length of `line` the spans at its height cover, from 0 to 1.
fn read_share(line: &BoundingBox, spans: &[SpatialSpan], (width, height): (f32, f32)) -> f32 {
    let is_upright = line.height() * height > line.width() * width;
    // Along the line, and across it.
    let sides = |bbox: &BoundingBox| {
        let (from, to) = (bbox.top_left, bbox.bottom_right);
        let (level, upright) = ((from.x, to.x), (from.y, to.y));
        if is_upright {
            (upright, level)
        } else {
            (level, upright)
        }
    };
    let ((start, end), (top, bottom)) = sides(line);
    let middle = f32::midpoint(top, bottom);
    let on_line = spans.iter().map(|span| sides(&span.bbox));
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

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use rstest::rstest;

    fn span(x0: f32, y0: f32, x1: f32, y1: f32) -> SpatialSpan {
        let bbox = BoundingBox::from_coords_clamped(x0, y0, x1, y1);
        SpatialSpan::with_clamped_confidence("8", bbox, 0, 1.0)
    }

    #[rstest]
    #[case::nothing(&[], 0.0)]
    #[case::all(&[span(0.1, 0.4, 0.7, 0.6)], 1.0)]
    #[case::first_word(&[span(0.2, 0.4, 0.4, 0.6)], 0.5)]
    #[case::two_words_that_overlap(&[span(0.3, 0.4, 0.5, 0.6), span(0.2, 0.4, 0.4, 0.6)], 0.75)]
    #[case::one_word_in_another(&[span(0.2, 0.4, 0.5, 0.6), span(0.3, 0.4, 0.4, 0.6)], 0.75)]
    #[case::line_above(&[span(0.2, 0.2, 0.6, 0.4)], 0.0)]
    fn the_read_share_of_a_line(
        #[case] spans: &[SpatialSpan],
        #[case] expected: f32,
        #[values(false, true)] is_upright: bool,
    ) {
        let turn = |bbox: &BoundingBox| {
            let (from, to) = (bbox.top_left, bbox.bottom_right);
            BoundingBox::from_coords_clamped(from.y, from.x, to.y, to.x)
        };
        let mut line = BoundingBox::from_coords_clamped(0.2, 0.45, 0.6, 0.55);
        let mut spans = spans.to_vec();
        if is_upright {
            line = turn(&line);
            for span in &mut spans {
                span.bbox = turn(&span.bbox);
            }
        }
        let share = read_share(&line, &spans, (100.0, 100.0));
        assert!((share - expected).abs() < 1e-5, "{share}");
    }

    #[rstest]
    #[case::strip((400, 20))]
    #[case::large((900, 800))]
    fn what_is_read_on_a_sheet_gets_its_place_in_the_picture(#[case] (width, height): (u32, u32)) {
        let paper = Rgba([10, 20, 30, 255]);
        let sheet = Sheet::around(&RgbaImage::from_pixel(width, height, paper));
        assert!(sheet.image.width().min(sheet.image.height()) >= MIN_SIDE);
        assert!(sheet.image.pixels().all(|pixel| *pixel == paper));
        let (w, h) = (sheet.image.width() as f32, sheet.image.height() as f32);
        let (x, y) = (sheet.place.x as f32, sheet.place.y as f32);
        let half = (x + width as f32 / 2.0) / w;
        let read = sheet.on_view(span(x / w, y / h, half, (y + height as f32) / h));
        let (from, to) = (read.bbox.top_left, read.bbox.bottom_right);
        for (found, expected) in [(from.x, 0.0), (from.y, 0.0), (to.x, 0.5), (to.y, 1.0)] {
            assert!((found - expected).abs() < 1e-3, "{read:?}");
        }
    }
}
