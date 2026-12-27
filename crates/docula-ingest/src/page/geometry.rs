//! Where things are on a page. PDF puts the origin at the lower left and counts in points; a [`Rect`] on the page
//! counts from 0 to 1, from the upper left corner of the page as it is shown.

use super::lookup::{Ancestry, numbers};
use docula_core::BoundingBox;
use lopdf::{Document, Object};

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
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// The part on the page.
    pub fn bounding_box(self) -> BoundingBox {
        BoundingBox::from_coords_clamped(self.left, self.top, self.right, self.bottom)
    }
}
