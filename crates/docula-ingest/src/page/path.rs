//! Follows the path that a page draws, as far as it bounds what is painted: the areas that are filled, and the clips.

use super::geometry::{Matrix, Rect};
use super::lookup::numbers;
use lopdf::Object;

/// The path since the last operator that ended one.
#[derive(Default)]
pub(super) struct Path {
    /// The upright box around it.
    area: Option<Rect>,
    is_clip: bool,
}

impl Path {
    /// Follows an operator that adds to the path. `false` if it is another one.
    pub fn follow(&mut self, operator: &str, operands: &[Object], matrix: Matrix) -> bool {
        match operator {
            "re" => {
                if let Some([x, y, width, height]) = numbers(operands) {
                    self.add(Rect::enclosing(matrix, (x, y), (x + width, y + height)));
                }
            }
            // The points that a curve bends to hold it between them.
            "m" | "l" | "c" | "v" | "y" => {
                for point in operands.as_chunks::<2>().0 {
                    if let Some([x, y]) = numbers(point) {
                        self.add(Rect::enclosing(matrix, (x, y), (x, y)));
                    }
                }
            }
            "W" | "W*" => self.is_clip = true,
            "h" => {}
            _ => return false,
        }
        true
    }

    fn add(&mut self, area: Rect) {
        self.area = Some(self.area.map_or(area, |known| known.union(area)));
    }

    /// Ends the path. Gives the box around it, and whether what is painted from now on is cut off at it.
    pub fn end(&mut self) -> Option<(Rect, bool)> {
        let Self { area, is_clip } = std::mem::take(self);
        area.map(|area| (area, is_clip))
    }
}
