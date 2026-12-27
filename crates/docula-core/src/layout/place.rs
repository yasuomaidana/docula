//! Where a span stands on its page, and how its size and height compare with those of its neighbours.

use super::sideways::length;
use crate::geometry::{BoundingBox, SpatialSpan};

/// Digits whose heights have a ratio above this are of one size.
pub(super) const SAME_SIZE: f32 = 0.9;
/// Cents on the line of the amount, without a separator, are not larger than this.
pub(super) const SMALL: f32 = 0.8;
/// Baselines further apart than this, in parts of the smaller height, are two.
const SAME_BASELINE: f32 = 0.08;
/// Digits behind a blank are raised if their baseline is this much higher, in parts of the height of the others. On a
/// page that leans a little, the next word is a little higher too.
const RAISED: f32 = 0.2;
/// The part of a box that is below the baseline.
const DESCENT: f32 = 1.0 / 6.0;

/// The place of a span on its page.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) page: usize,
    pub(super) left: f32,
    pub(super) right: f32,
    top: f32,
    bottom: f32,
    /// About the font size, in parts of the width of the page.
    pub(super) em: f32,
}

impl Place {
    pub(super) fn of(span: &SpatialSpan) -> Self {
        let BoundingBox {
            top_left,
            bottom_right,
        } = span.bbox;
        Self {
            page: span.page_index,
            left: top_left.x,
            right: bottom_right.x,
            top: top_left.y,
            bottom: bottom_right.y,
            em: span.bbox.width() / length(&span.text).max(f32::EPSILON),
        }
    }

    pub(super) fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub(super) fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }

    /// Whether the middle of one is within the height of the other.
    pub(super) fn is_beside(&self, other: &Self) -> bool {
        let holds = |a: &Self, b: &Self| (a.top..=a.bottom).contains(&b.middle());
        holds(self, other) || holds(other, self)
    }

    pub(super) fn has_size_of(&self, other: &Self) -> bool {
        (SAME_SIZE..=1.0 / SAME_SIZE).contains(&(other.height() / self.height()))
    }

    pub(super) fn has_baseline_of(&self, other: &Self) -> bool {
        let limit = SAME_BASELINE * self.height().min(other.height());
        (self.baseline() - other.baseline()).abs() <= limit
    }

    pub(super) fn baseline(&self) -> f32 {
        self.bottom - DESCENT * self.height()
    }

    /// Whether digits behind a blank are as small or as high as cents.
    pub(super) fn has_small(&self, other: &Self) -> bool {
        let rise = (self.baseline() - other.baseline()) / self.height();
        other.height() <= SMALL * self.height() || rise >= RAISED
    }

    /// The gap to a place on the right, in parts of the smaller font size.
    pub(super) fn gap_to(&self, next: &Self) -> f32 {
        (next.left - self.right) / self.em.min(next.em)
    }
}
