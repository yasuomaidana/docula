//! Where things are on a page. PDF puts the origin at the lower left and counts in points; a [`Rect`] on the page
//! counts from 0 to 1, from the upper left corner of the page as it is shown.

use super::lookup::{Ancestry, numbers};
use docula_core::BoundingBox;
use lopdf::{Document, Object};
use std::ops::Range;

/// US Letter, for a page that states no size.
const DEFAULT_BOX: [f32; 4] = [0.0, 0.0, 612.0, 792.0];

/// A PDF matrix `[a b c d e f]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Matrix(pub [f32; 6]);

impl Matrix {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub const fn translation(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// The matrix of six numbers, if there are six.
    pub fn from_objects(objects: &[Object]) -> Option<Self> {
        numbers(objects).map(Self)
    }

    /// This matrix first, then `outer`.
    pub fn then(self, outer: Self) -> Self {
        let ([a, b, c, d, e, f], [oa, ob, oc, od, oe, of]) = (self.0, outer.0);
        Self([
            a * oa + b * oc,
            a * ob + b * od,
            c * oa + d * oc,
            c * ob + d * od,
            e * oa + f * oc + oe,
            e * ob + f * od + of,
        ])
    }

    pub const fn scaling(x: f32, y: f32) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// The matrix that undoes this one, if there is one.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let area = a * d - b * c;
        let inverse = Self([
            d / area,
            -b / area,
            -c / area,
            a / area,
            (c * f - d * e) / area,
            (b * e - a * f) / area,
        ]);
        inverse
            .0
            .iter()
            .all(|part| part.is_finite())
            .then_some(inverse)
    }

    /// Fits a form into the rectangle between two `corners`, the lower left one first: the form has these `bounds`,
    /// and its own matrix comes first. `None` if the form has no size.
    pub fn fitting(bounds: [f32; 4], form: Self, corners: [f32; 4]) -> Option<Self> {
        let [x0, y0, x1, y1] = bounds;
        let form = Rect::enclosing(form, (x0, y0), (x1, y1));
        let [left, low, right, high] = corners;
        let across = (right - left) / (form.right - form.left);
        let up = (high - low) / (form.bottom - form.top);
        let fit = Self::translation(-form.left, -form.top)
            .then(Self::scaling(across, up))
            .then(Self::translation(left, low));
        fit.0.iter().all(|part| part.is_finite()).then_some(fit)
    }

    /// How high a point is on the page, for the matrix of a page.
    pub fn height_of_point(self) -> f32 {
        self.0[1].abs().max(self.0[3].abs())
    }

    /// Where the matrix puts the origin.
    pub const fn origin(self) -> (f32, f32) {
        (self.0[4], self.0[5])
    }

    /// Whether the baseline of text goes neither along nor up or down the page.
    pub fn is_slanted(self) -> bool {
        const SLOPE: f32 = 0.05;
        let (across, down) = (self.0[0].abs(), self.0[1].abs());
        across.min(down) > SLOPE * across.max(down)
    }

    fn apply(self, (x, y): (f32, f32)) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// From the coordinates of the page to those of a [`Rect`]: the crop box within the media box, turned by
    /// `/Rotate`, as the page is rendered.
    pub fn of_page(doc: &Document, page: &Ancestry) -> Self {
        let page_box = |key: &[u8]| {
            let corners = page.attribute(doc, key)?.as_array().ok()?;
            let [x0, y0, x1, y1] = numbers(corners)?;
            Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
        };
        let has_area = |[x0, y0, x1, y1]: &[f32; 4]| x1 > x0 && y1 > y0;
        let media = page_box(b"MediaBox").filter(has_area);
        let media = media.unwrap_or(DEFAULT_BOX);
        let crop = page_box(b"CropBox").unwrap_or(media);
        let shown = [
            crop[0].max(media[0]),
            crop[1].max(media[1]),
            crop[2].min(media[2]),
            crop[3].min(media[3]),
        ];
        let [x0, y0, x1, y1] = Some(shown).filter(has_area).unwrap_or(media);
        let (across, up) = (1.0 / (x1 - x0), 1.0 / (y1 - y0));
        let turn = page.attribute(doc, b"Rotate");
        let turn = turn.and_then(|turn| turn.as_i64().ok()).unwrap_or(0);
        let turned = match turn.rem_euclid(360) {
            90 => [0.0, across, up, 0.0, 0.0, 0.0],
            180 => [-across, 0.0, 0.0, up, 1.0, 0.0],
            270 => [0.0, -across, -up, 0.0, 1.0, 1.0],
            _ => [across, 0.0, 0.0, -up, 0.0, 1.0],
        };
        Self::translation(-x0, -y0).then(Self(turned))
    }
}

/// An upright rectangle on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    /// A strip at the foot of the page, for text whose place is not known.
    pub const FOOT: Self = Self {
        left: 0.0,
        top: 0.99,
        right: 1.0,
        bottom: 1.0,
    };

    /// Has no size, so it has nothing in common with any other.
    pub const NOTHING: Self = Self {
        bottom: Self::FOOT.top,
        ..Self::FOOT
    };

    /// Encloses the rectangle between two corners after `matrix` has moved it.
    pub fn enclosing(matrix: Matrix, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) -> Self {
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|corner| matrix.apply(corner));
        if corners
            .iter()
            .any(|(x, y)| !(x.is_finite() && y.is_finite()))
        {
            return Self::FOOT;
        }
        let [first, rest @ ..] = corners.map(|(x, y)| Self {
            left: x,
            top: y,
            right: x,
            bottom: y,
        });
        rest.into_iter().fold(first, Self::union)
    }

    pub fn union(self, other: Self) -> Self {
        self.with(other, f32::min, f32::max)
    }

    /// What both have in common, `None` if that is no area.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let common = self.with(other, f32::max, f32::min);
        common.has_size().then_some(common)
    }

    /// `start` chooses the left and the top edge, `end` the other two.
    fn with(self, other: Self, start: fn(f32, f32) -> f32, end: fn(f32, f32) -> f32) -> Self {
        Self {
            left: start(self.left, other.left),
            top: start(self.top, other.top),
            right: end(self.right, other.right),
            bottom: end(self.bottom, other.bottom),
        }
    }

    pub fn has_centre_of(self, other: Self) -> bool {
        let (across, down) = other.centre();
        (self.left..=self.right).contains(&across) && (self.top..=self.bottom).contains(&down)
    }

    /// Whether `other` stands on it: they touch, and the middle of `other` is between the left and the right edge.
    pub fn is_under(self, other: Self) -> bool {
        let across = (other.left + other.right) / 2.0;
        self.touches(other) && (self.left..=self.right).contains(&across)
    }

    pub fn has_size(self) -> bool {
        self.right > self.left && self.bottom > self.top
    }

    /// Row `i` of `count` rows of this `height`, or less if they need more than there is. The first row is at the top,
    /// or all rows together are in the middle.
    pub fn row(self, i: usize, count: usize, height: f32, is_in_middle: bool) -> Self {
        let space = self.bottom - self.top;
        let height = height.min(space / count as f32);
        let above = if is_in_middle {
            (space - height * count as f32) / 2.0
        } else {
            0.0
        };
        let top = self.top + above + height * i as f32;
        Self {
            top,
            bottom: top + height,
            ..self
        }
    }

    /// The points of a grid of `count` by `count` over the page that lie in it, as columns and rows. The first point is
    /// half a step from the edge of the page.
    pub fn grid_points(self, count: usize) -> (Range<usize>, Range<usize>) {
        let index = |edge: f32| (edge.clamp(0.0, 1.0) * count as f32 + 0.5) as usize;
        let between = |from, to| index(from).min(count)..index(to).min(count);
        (
            between(self.left, self.right),
            between(self.top, self.bottom),
        )
    }

    /// The cells of such a grid that it touches; each has a point in its middle.
    pub fn grid_cells(self, count: usize) -> (Range<usize>, Range<usize>) {
        let index = |edge: f32| (edge.clamp(0.0, 1.0) * count as f32) as usize;
        let end = |edge: f32| (edge.clamp(0.0, 1.0) * count as f32).ceil() as usize;
        (
            index(self.left)..end(self.right),
            index(self.top)..end(self.bottom),
        )
    }

    /// The rectangle of these cells.
    pub fn of_grid_cells(columns: &Range<usize>, rows: &Range<usize>, count: usize) -> Self {
        let edge = |cell: usize| cell as f32 / count as f32;
        Self {
            left: edge(columns.start),
            top: edge(rows.start),
            right: edge(columns.end),
            bottom: edge(rows.end),
        }
    }

    /// The rectangle that reaches one step of such a grid beyond these points, so that it holds all that covers them.
    pub fn around_grid_points(columns: Range<usize>, rows: Range<usize>, count: usize) -> Self {
        let before = |point: usize| (point as f32 - 0.5) / count as f32;
        let after = |end: usize| (end as f32 + 0.5) / count as f32;
        Self {
            left: before(columns.start),
            top: before(rows.start),
            right: after(columns.end),
            bottom: after(rows.end),
        }
    }

    pub fn centre(self) -> (f32, f32) {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }

    pub fn touches(self, other: Self) -> bool {
        self.right > other.left
            && self.left < other.right
            && self.bottom > other.top
            && self.top < other.bottom
    }

    /// Whether any part of it is on the page.
    pub fn is_on_page(self) -> bool {
        self.right > 0.0 && self.left < 1.0 && self.bottom > 0.0 && self.top < 1.0
    }

    /// The part on the page.
    pub fn bounding_box(self) -> BoundingBox {
        BoundingBox::from_coords_clamped(self.left, self.top, self.right, self.bottom)
    }
}
