//! The lines of a text as the rows of a page, on which a card number can be cut into several.

use super::is_billing_information;
use docula_core::{BoundingBox, SpatialSpan};
use std::ops::Range;

/// The width of a letter and the height of a line, as shares of the distance between two lines.
const LETTER: f32 = 0.4;
const HEIGHT: f32 = 0.8;

/// A line that holds something, or the label above the text.
pub(super) struct Row {
    /// Where it stands in the text, without the blanks around it. Empty for the label.
    pub range: Range<usize>,
    pub span: SpatialSpan,
}

/// The rows of a text with several lines, and none for others: there each line is judged alone.
pub(super) fn rows(label: &str, text: &str, lines: &[Range<usize>]) -> Vec<Row> {
    let bare = |line: &Range<usize>| {
        let content = &text[line.clone()];
        let start = line.end - content.trim_start().len();
        start..start + content.trim().len()
    };
    let bares: Vec<_> = lines.iter().map(bare).collect();
    let is_row =
        |line: &Range<usize>| !line.is_empty() && !is_billing_information(&text[line.clone()]);
    if bares.iter().filter(|line| is_row(line)).count() < 2 {
        return Vec::new();
    }
    let longest = bares.iter().map(ExactSizeIterator::len).max().unwrap_or(0);
    let size = 1.0 / (longest as f32 * LETTER).max(lines.len() as f32 + 1.0);
    let row = |range: Range<usize>, content: &str, at: usize| {
        let (top, width) = (
            at as f32 * size,
            content.chars().count() as f32 * LETTER * size,
        );
        let bbox = BoundingBox::from_coords_clamped(0.0, top, width, top + HEIGHT * size);
        let span = SpatialSpan {
            text: content.to_string(),
            bbox,
            page_index: 0,
            confidence: 1.0,
            doubt: None,
        };
        Row { range, span }
    };
    let label = (!label.is_empty()).then(|| row(0..0, label.trim(), 0));
    let rows = bares
        .into_iter()
        .enumerate()
        .filter(|(_, line)| is_row(line));
    let rows = rows.map(|(at, line)| row(line.clone(), &text[line], at + 1));
    label.into_iter().chain(rows).collect()
}
