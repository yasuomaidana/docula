//! Where the spans of a page stand: on one row, below each other, in the columns of a table.

use docula_core::{BoundingBox, SpatialSpan, find_sideways};
use std::collections::BTreeMap;

fn middle(span: &SpatialSpan) -> f32 {
    f32::midpoint(span.bbox.top_left.y, span.bbox.bottom_right.y)
}

/// Whether `other` stands on the row of `span`.
fn is_same_row(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    other.page_index == span.page_index && other.bbox.is_on_row_of(&span.bbox)
}

/// Whether `other` stands on the next rows above `span`.
pub(crate) fn is_next_row(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    let above = middle(span) - middle(other);
    other.page_index == span.page_index && (0.0..3.0 * span.bbox.height()).contains(&above)
}

/// Whether `other` stands on the row of `span` to its left, or on the next rows above.
pub(crate) fn stands_before(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    if is_same_row(other, span) {
        other.bbox.top_left.x < span.bbox.top_left.x
    } else {
        is_next_row(other, span)
    }
}

/// Whether two spans share a part of the width of the page.
pub(crate) fn is_in_column(other: &SpatialSpan, span: &SpatialSpan) -> bool {
    other.bbox.top_left.x < span.bbox.bottom_right.x
        && span.bbox.top_left.x < other.bbox.bottom_right.x
}

/// The spans in the rows that the model gets as lines, page by page from the top, each from left to right. Text on its
/// side is high enough to stand on many rows. Each such span is a row of its own, behind the others of its page.
pub(crate) fn rows(page: &[SpatialSpan]) -> Vec<Vec<usize>> {
    let is_sideways = find_sideways(page);
    let mut pages: BTreeMap<usize, [Vec<usize>; 2]> = BTreeMap::new();
    for (at, span) in page.iter().enumerate() {
        let spans = pages.entry(span.page_index).or_default();
        spans[usize::from(is_sideways[at])].push(at);
    }
    let rows_of = |spans: &[usize]| -> Vec<Vec<usize>> {
        let boxes: Vec<_> = spans.iter().map(|&at| page[at].bbox).collect();
        let rows = BoundingBox::rows(&boxes).into_iter();
        rows.map(|row| row.iter().map(|&at| spans[at]).collect())
            .collect()
    };
    let rows = pages.values().flat_map(|[upright, sideways]| {
        let alone = rows_of(sideways).into_iter().flatten().map(|at| vec![at]);
        rows_of(upright).into_iter().chain(alone)
    });
    rows.collect()
}

/// The spans that stand below each other, from the top. A span can be in several columns.
pub(crate) fn columns(page: &[SpatialSpan]) -> Vec<Vec<usize>> {
    let below: Vec<Option<usize>> = page.iter().map(|span| next_below(page, span)).collect();
    let is_first = |span: &usize| !below.contains(&Some(*span));
    let firsts = (0..page.len()).filter(is_first);
    firsts
        .map(|first| std::iter::successors(Some(first), |&span| below[span]).collect())
        .collect()
}

fn next_below(page: &[SpatialSpan], span: &SpatialSpan) -> Option<usize> {
    let is_below = |other: &&SpatialSpan| {
        !is_same_row(span, other)
            && is_next_row(span, other)
            && middle(other) > middle(span)
            && is_in_column(span, other)
    };
    let others = page.iter().enumerate();
    others
        .filter(|(_, other)| is_below(other))
        .min_by(|(_, a), (_, b)| middle(a).total_cmp(&middle(b)))
        .map(|(at, _)| at)
}
