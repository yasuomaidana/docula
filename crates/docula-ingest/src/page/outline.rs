//! Finds text that is drawn as shapes: letters as outlines, which some programs write in place of characters.
//!
//! The shapes are not read here. Those that stand beside each other like the letters of a word are named, so that OCR can
//! read that part of the page.

use super::geometry::{Matrix, Rect};
use super::lookup::numbers;
use lopdf::Object;
use std::collections::HashSet;

/// Letters are so high, in points.
const HEIGHT: std::ops::RangeInclusive<f32> = 2.5..=150.0;
/// The widest letters, in parts of their height: an "m" or an em dash in a wide font.
const MAX_WIDTH: f32 = 2.6;
/// A dot, a comma or a hyphen is lower than this part of the letters beside it.
const SMALL: f32 = 0.4;
/// Letters are lower than the highest one of their line by up to this part.
const MIN_HEIGHT_SHARE: f32 = 0.4;
/// So far apart, in parts of the height of the line, are letters at most, also those of two words.
const MAX_GAP: f32 = 0.8;
/// Two parts of a line are no further apart, in a font with wide blanks. They are named one by one. A part that is too short to
/// be known as text, such as "5%", is named when it stands beside one that is.
const MAX_BLANK: f32 = 2.5;
/// Two edges within this part of the height are level. Round letters are a little higher than straight ones.
const LEVEL: f32 = 0.04;
/// A letter overlaps the next one if it covers more than this part of the narrower one. An accent or a slanted letter can, but
/// not more than this part of all letters.
const OVERLAP: f32 = 0.35;
const MAX_OVERLAPS: f32 = 0.35;
/// A letter has no more corners and curves than this. A drawing in one line has more.
const MAX_STEPS: u32 = 400;

/// A closed or open line of a path.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    left: f32,
    right: f32,
    /// In points from the upper left corner of the page, as it is shown.
    top: f32,
    bottom: f32,
    /// How many lines and curves it has.
    lines: u32,
    curves: u32,
    /// Whether a part of it is neither upright nor level.
    is_slanted: bool,
    /// The number of its path on the page.
    path: usize,
}

impl Shape {
    fn at((x, y): (f32, f32)) -> Self {
        Self {
            left: x,
            right: x,
            top: y,
            bottom: y,
            lines: 0,
            curves: 0,
            is_slanted: false,
            path: 0,
        }
    }

    fn add(&mut self, (x, y): (f32, f32)) {
        self.left = self.left.min(x);
        self.right = self.right.max(x);
        self.top = self.top.min(y);
        self.bottom = self.bottom.max(y);
    }

    fn unite(&mut self, other: &Self) {
        self.add((other.left, other.top));
        self.add((other.right, other.bottom));
    }

    fn holds(&self, other: &Self) -> bool {
        self.left <= other.left
            && self.right >= other.right
            && self.top <= other.top
            && self.bottom >= other.bottom
    }

    fn edges(&self) -> [u32; 4] {
        [self.left, self.right, self.top, self.bottom].map(f32::to_bits)
    }

    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn width(&self) -> f32 {
        self.right - self.left
    }

    /// For text that runs up or down.
    fn turned(self) -> Self {
        Self {
            left: self.top,
            right: self.bottom,
            top: self.left,
            bottom: self.right,
            ..self
        }
    }
}

/// Whether an operator paints the path that was built.
pub(super) fn is_painting(operator: &str) -> bool {
    matches!(
        operator,
        "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "S" | "s"
    )
}

/// The path that is being built.
#[derive(Debug, Default)]
struct Path {
    shapes: Vec<Shape>,
    from: (f32, f32),
}

impl Path {
    fn start(&mut self, point: (f32, f32)) {
        self.from = point;
        self.shapes.push(Shape::at(point));
    }

    /// Goes on over `points`, of which the last one is the end and the others bend the way.
    fn go(&mut self, points: &[(f32, f32)]) {
        let (Some(shape), Some(end)) = (self.shapes.last_mut(), points.last()) else {
            return;
        };
        if points.len() > 1 {
            shape.curves += 1;
        } else {
            shape.lines += 1;
        }
        let (across, down) = ((end.0 - self.from.0).abs(), (end.1 - self.from.1).abs());
        shape.is_slanted |= points.len() > 1 || across.min(down) > 0.05 * across.max(down);
        points.iter().for_each(|point| shape.add(*point));
        self.from = *end;
    }
}

/// Shapes beside each other, in the order in which they are painted. Letters are painted in the order of the text.
#[derive(Debug, Default)]
struct Row {
    /// Holds all of them.
    bounds: Option<Shape>,
    letters: Vec<Shape>,
    /// Dots, commas and hyphens.
    small: usize,
    /// The edges of all shapes. Some programs fill a whole word and then draw the lines around its letters.
    seen: HashSet<[u32; 4]>,
}

impl Row {
    /// Takes a shape that stands beside the others, and gives it back otherwise.
    fn take(&mut self, shape: Shape) -> Result<(), Shape> {
        let Some(bounds) = &mut self.bounds else {
            if is_letter(&shape) {
                self.seen.insert(shape.edges());
                self.bounds = Some(shape);
                self.letters.push(shape);
            }
            return Ok(());
        };
        if shape.height().max(shape.width()) > *HEIGHT.end() {
            return Ok(()); // Paper, a frame or a rule around or below the text.
        }
        if self.seen.contains(&shape.edges()) {
            return Ok(());
        }
        // A frame around the letters, painted before them or after them.
        let of_other_path = self.letters.last().filter(|last| last.path != shape.path);
        if let Some(last) = of_other_path
            && !(last.holds(&shape) && shape.holds(last))
        {
            if is_letter(&shape) && last.holds(&shape) {
                return Err(shape);
            }
            if shape.holds(bounds) {
                return Ok(());
            }
        }
        let height = bounds.height();
        let gap = (shape.left - bounds.right).max(bounds.left - shape.right);
        let is_small = shape.height() < SMALL * height;
        let shared = shape.bottom.min(bounds.bottom) - shape.top.max(bounds.top);
        // A comma hangs below the line, and an accent stands above it.
        let is_level = if is_small {
            shared > -SMALL * height
        } else {
            shared >= 0.5 * shape.height().min(height)
        };
        if gap > MAX_GAP * height.max(shape.height()) || !is_level {
            return Err(shape);
        }
        if is_small {
            self.seen.insert(shape.edges());
            self.small += 1;
            bounds.unite(&shape);
            return Ok(());
        }
        if !is_letter(&shape) || MIN_HEIGHT_SHARE * shape.height() > height {
            return Err(shape);
        }
        self.seen.insert(shape.edges());
        bounds.unite(&shape);
        // The holes of an "8" come before or after the line around it. Painted twice, it is one letter too.
        if !self.letters.last().is_some_and(|last| last.holds(&shape)) {
            while self.letters.last().is_some_and(|last| shape.holds(last)) {
                self.letters.pop();
            }
            self.letters.push(shape);
        }
        Ok(())
    }

    /// Whether these are the letters of a word. They differ, they stand on one line, some of them have the same height, and
    /// they stand beside each other. The strokes of a signature do not.
    fn is_text(&self) -> bool {
        let count = self.letters.len();
        if count < 2 || count + self.small < 3 {
            return false;
        }
        let of_all = |value: fn(&Shape) -> f32| self.letters.iter().map(value).collect::<Vec<_>>();
        let near = LEVEL * of_all(Shape::height).into_iter().fold(0.0, f32::max);
        let kinds: HashSet<_> = self.letters.iter().map(|l| (l.lines, l.curves)).collect();
        let slanted = self.letters.iter().filter(|l| l.is_slanted).count();
        let of_same_height = most_within(of_all(Shape::height), near);
        // Of "Total" only "T" and "l" are equal.
        let enough = if count < 4 {
            count.div_ceil(2)
        } else {
            count.div_ceil(3)
        };
        kinds.len() > 1
            && 3 * slanted >= count
            && 2 * most_within(of_all(|l| l.bottom), near) >= count
            && of_same_height >= enough
            && self.overlaps() <= MAX_OVERLAPS * (count - 1) as f32
    }

    /// How many letters overlap the next one.
    fn overlaps(&self) -> f32 {
        let mut letters = self.letters.clone();
        letters.sort_by(|a, b| a.left.total_cmp(&b.left));
        let overlaps = letters.windows(2).filter(|pair| {
            let narrow = pair[0].width().min(pair[1].width());
            pair[0].right - pair[1].left > OVERLAP * narrow
        });
        overlaps.count() as f32
    }
}

/// A row that has ended.
#[derive(Clone, Copy, Debug)]
struct Part {
    bounds: Shape,
    letters: usize,
    is_text: bool,
}

impl Part {
    /// `None` for a single shape, which can be anything.
    fn of(row: &Row) -> Option<Self> {
        let letters = row.letters.len();
        Some(Self {
            bounds: row.bounds.filter(|_| letters + row.small > 1)?,
            letters,
            is_text: row.is_text(),
        })
    }

    /// Whether both can be of one line: they are as high, level, and only a blank apart.
    fn is_beside(&self, other: &Self) -> bool {
        let (a, b) = (&self.bounds, &other.bounds);
        let height = a.height().max(b.height());
        let gap = (b.left - a.right).max(a.left - b.right);
        let is_near = |a: f32, b: f32| (a - b).abs() <= SMALL * height;
        is_near(a.top, b.top) && is_near(a.bottom, b.bottom) && gap <= MAX_BLANK * height
    }
}

fn is_letter(shape: &Shape) -> bool {
    HEIGHT.contains(&shape.height())
        && shape.width() <= MAX_WIDTH * shape.height()
        && shape.lines + shape.curves <= MAX_STEPS
}

/// How many of the values lie at most `reach` apart.
fn most_within(mut values: Vec<f32>, reach: f32) -> usize {
    values.sort_by(f32::total_cmp);
    let mut start = 0;
    let mut most = 0;
    for (end, value) in values.iter().enumerate() {
        while value - values[start] > reach {
            start += 1;
        }
        most = most.max(end + 1 - start);
    }
    most
}

/// A line of text that is drawn as shapes.
#[derive(Clone, Copy, Debug)]
pub(super) struct OutlinedLine {
    pub area: Rect,
    /// How many letters it has, without dots.
    pub letters: usize,
}

impl OutlinedLine {
    /// The line and as much around it as OCR needs, at least one point of a [`Coverage`](super::coverage::Coverage).
    pub fn with_margin(&self) -> Rect {
        self.area.grown(0.006, 0.006)
    }
}

/// Follows the paths of a page.
#[derive(Debug, Default)]
pub(super) struct Outlines {
    path: Path,
    /// How many paths the page has had so far.
    paths: usize,
    is_clip: bool,
    /// Text along the page, and text that runs up or down.
    rows: [Row; 2],
    /// The row before.
    last: [Option<Part>; 2],
    pub lines: Vec<OutlinedLine>,
}

impl Outlines {
    /// Follows an operator that builds or paints a path. `matrix` leads to the page, which is `size` points wide and high.
    pub fn trace(
        &mut self,
        operator: &str,
        operands: &[Object],
        matrix: Matrix,
        size: (f32, f32),
        is_visible: bool,
    ) {
        let on_page = |x, y| {
            let (x, y) = matrix.apply((x, y));
            (x * size.0, y * size.1)
        };
        match operator {
            "m" | "l" => {
                let Some([x, y]) = numbers(operands) else {
                    return;
                };
                if operator == "m" {
                    self.path.start(on_page(x, y));
                } else {
                    self.path.go(&[on_page(x, y)]);
                }
            }
            "c" => {
                if let Some([a, b, c, d, e, f]) = numbers(operands) {
                    self.path.go(&[on_page(a, b), on_page(c, d), on_page(e, f)]);
                }
            }
            "v" | "y" => {
                if let Some([a, b, c, d]) = numbers(operands) {
                    self.path.go(&[on_page(a, b), on_page(c, d)]);
                }
            }
            "re" => {
                if let Some([x, y, w, h]) = numbers(operands) {
                    self.path.start(on_page(x, y));
                    for (x, y) in [(x + w, y), (x + w, y + h), (x, y + h)] {
                        self.path.go(&[on_page(x, y)]);
                    }
                }
            }
            "W" | "W*" => self.is_clip = true,
            // A picture or a gradient can fill the letters of a clipping path.
            "n" => self.finish_path(size, is_visible && self.is_clip),
            _ if is_painting(operator) => self.finish_path(size, is_visible),
            _ => {}
        }
    }

    fn finish_path(&mut self, size: (f32, f32), is_painted: bool) {
        self.is_clip = false;
        self.paths += 1;
        let shapes = std::mem::take(&mut self.path.shapes);
        for mut shape in shapes.into_iter().filter(|_| is_painted) {
            shape.path = self.paths;
            for (is_turned, turned) in [(0, shape), (1, shape.turned())] {
                if let Err(shape) = self.rows[is_turned].take(turned) {
                    self.finish_row(is_turned, size);
                    let _ = self.rows[is_turned].take(shape);
                }
            }
        }
    }

    /// To be called at the end of the page.
    pub fn finish(&mut self, size: (f32, f32)) {
        for row in 0..self.rows.len() {
            self.finish_row(row, size);
        }
    }

    fn finish_row(&mut self, index: usize, (width, height): (f32, f32)) {
        let row = std::mem::take(&mut self.rows[index]);
        let Some(part) = Part::of(&row) else {
            return;
        };
        let last = self.last[index].replace(part);
        let last = last.filter(|last| last.is_text != part.is_text && last.is_beside(&part));
        // A short part in front of a text, or behind it.
        let short = last.map(|last| if part.is_text { last } else { part });
        let text = Some(part).filter(|part| part.is_text);
        for part in short.into_iter().chain(text) {
            self.name(index, part.bounds, part.letters, (width, height));
        }
    }

    fn name(&mut self, index: usize, bounds: Shape, letters: usize, (width, height): (f32, f32)) {
        let bounds = if index == 1 { bounds.turned() } else { bounds };
        let to_page = Matrix::scaling(1.0 / width, 1.0 / height);
        let area = Rect::enclosing(
            to_page,
            (bounds.left, bounds.top),
            (bounds.right, bounds.bottom),
        );
        self.lines.push(OutlinedLine { area, letters });
    }
}
