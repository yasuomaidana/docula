//! Checks what OCR reads of text that is drawn as shapes. The file says where each line of it stands,
//! so a line that OCR leaves out is known.

use docula_core::{BoundingBox, SpatialSpan};
use docula_ingest::PicturePlace;
use docula_preprocess::PageRasterBuffer;

/// So much of the length of a line has to be read. The boxes of OCR can end a little before the last letter.
const MIN_READ: f32 = 0.85;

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
        share: place.share,
        outlined: vec![*line],
        text_on_it: Vec::new(),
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
}
