//! Where text stands that the file states and nobody painted.
//!
//! The rectangle of a field can be as high as ten lines. Text that is given all of it would be put into a line with
//! whatever is printed beside the field, so each line gets the height of a line.

use super::super::geometry::{Matrix, Rect};
use lopdf::{Dictionary, Document};

/// The size of a font in points, when the file leaves it to the viewer.
const USUAL_SIZE: f32 = 12.0;
/// Smaller print cannot be read; such a size is a mistake or a trick.
const MIN_SIZE: f32 = 4.0;
/// A style is a few operators. A longer one is not read, because all fields of a form can share it.
const MAX_STYLE: usize = 1_000;
/// The height of a line in parts of the font size, as that of painted text.
const LINE: f32 = 1.2;

#[derive(Clone, Copy)]
pub(super) struct Place {
    /// All of the annotation.
    pub area: Rect,
    /// The height of a point on the page.
    point: f32,
    size: f32,
}

impl Place {
    pub fn new(area: Rect, page: Matrix) -> Self {
        Self {
            area,
            point: page.height_of_point(),
            size: USUAL_SIZE,
        }
    }

    /// The same place, for text in the font size that `/DA` of one of the `entries` names, the nearest first.
    pub fn sized<'d>(
        self,
        doc: &'d Document,
        entries: impl IntoIterator<Item = &'d Dictionary>,
    ) -> Self {
        let mut entries = entries.into_iter();
        let style = entries.find_map(|entries| entries.get_deref(b"DA", doc).ok()?.as_str().ok());
        let size = style.and_then(font_size).unwrap_or(USUAL_SIZE);
        Self { size, ..self }
    }

    /// Line `i` of `count`, from the top of the annotation, or with all lines in its middle.
    pub fn line(self, i: usize, count: usize, is_in_middle: bool) -> Rect {
        let height = self.point * LINE * self.size;
        self.area.row(i, count, height, is_in_middle)
    }

    /// One line in the middle.
    pub fn middle(self) -> Rect {
        self.line(0, 1, true)
    }
}

/// The number before the last `Tf`; 0 leaves the size to the viewer.
fn font_size(style: &[u8]) -> Option<f32> {
    let style = Some(style).filter(|style| style.len() <= MAX_STYLE)?;
    let style = std::str::from_utf8(style).ok()?;
    let (before, _) = style.rsplit_once("Tf")?;
    let size: f32 = before.split_whitespace().next_back()?.parse().ok()?;
    (size.is_finite() && size > 0.0).then_some(size.max(MIN_SIZE))
}
