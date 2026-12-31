//! Large letters beside several rows of smaller text, told by the height of their box.

use crate::{BoundingBox, SpatialSpan};

/// For each span, whether it is so high that it reaches several rows of spans on its page that are not half as high: "SALE"
/// in a picture beside a table. [`BoundingBox::rows`] would make one row of them all.
#[must_use]
pub fn find_tall(spans: &[SpatialSpan]) -> Vec<bool> {
    let is_tall = |span: &SpatialSpan| {
        let is_reached = |low: &&SpatialSpan| {
            low.page_index == span.page_index
                && 2.0 * low.bbox.height() < span.bbox.height()
                && low.bbox.is_on_row_of(&span.bbox)
        };
        let reached = || spans.iter().filter(is_reached).map(|low| low.bbox);
        let by_middle =
            |a: &BoundingBox, b: &BoundingBox| a.centroid().y.total_cmp(&b.centroid().y);
        let ends = reached().min_by(by_middle).zip(reached().max_by(by_middle));
        ends.is_some_and(|(first, last)| !first.is_on_row_of(&last))
    };
    spans.iter().map(is_tall).collect()
}
