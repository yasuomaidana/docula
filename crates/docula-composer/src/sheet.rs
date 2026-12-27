//! Tells a page from a table. Both can be a bright region with others inside it: a page has boxes printed on it, and on
//! a bright table can lie a dark mat with receipts.

use crate::lines::{Bounds, are_text};
use crate::regions::Region;
use image::{GrayImage, Luma};
use oxipix::imgproc::components::{Connectivity, connected_components_with_stats};
use std::collections::{HashMap, HashSet};

/// A dark stretch up to this share of the picture (the square root of its pixels) is a printed line: 10 pixels of 1000,
/// 2.5 mm on a scanned A4 page.
const LINE_SHARE: f64 = 0.01;
/// Letters, words and lines of text are not higher than this share of the picture.
const TEXT_SHARE: f64 = 0.03;
/// A page has at least this many of them outside its boxes. A bright table has a pen or a coin on it.
const MIN_PRINT: usize = 20;
/// The text of a receipt is a block: in both directions it is longer than this share of the picture, 22 mm on a scanned
/// A4 page. A field on a form holds a few lines.
const BLOCK_SHARE: f64 = 0.09;
/// The rows of a form are flatter than this. A receipt that lies on its side can be too, but it has text.
const FLAT_ROW: u32 = 6;
/// Faint ink and small letters are grey in a photo. They are darker than this share of the paper around them.
const INK_SHARE: f64 = 0.7;
/// Smaller spots are noise.
const MIN_INK: u32 = 3;

/// Which region each pixel belongs to.
pub(crate) struct Labels {
    pub width: u32,
    /// Row by row, 0 where the picture is dark.
    pub of_pixels: Vec<u32>,
    /// How bright each pixel is.
    pub luma: Vec<u8>,
}

impl Labels {
    fn at(&self, x: u32, y: u32) -> u32 {
        let index = y as usize * self.width as usize + x as usize;
        self.of_pixels.get(index).copied().unwrap_or(0)
    }

    /// The label and the brightness of a pixel of the picture.
    pub fn pixel(&self, x: u32, y: u32) -> (u32, u8) {
        let index = y as usize * self.width as usize + x as usize;
        (self.of_pixels[index], self.luma[index])
    }

    /// What is darker than this in the region is ink.
    fn paper_level(&self, region: &Region, label: u32) -> f64 {
        let (left, top, right, bottom) = region.corners;
        let rows = (top..=bottom).map(|y| y as usize * self.width as usize);
        let (mut sum, mut count) = (0, 0);
        for index in rows.flat_map(|row| row + left as usize..=row + right as usize) {
            if self.of_pixels[index] == label {
                sum += u64::from(self.luma[index]);
                count += 1;
            }
        }
        INK_SHARE * sum as f64 / f64::from(count.max(1))
    }
}

/// What is between the paper and the regions in a hole, on one side.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    /// Nothing wider than a printed line.
    Line,
    Wide,
    /// The paper is not there.
    Open,
}

type Corners = (u32, u32, u32, u32);

/// A bright region, and what lies within it.
///
/// It is a table if there is a mat on it: a dark box without lines of ink along its edge, in which something with a block
/// of text lies. Dark spots on the table do not matter, because the grain of wood and stone, a pattern and the noise of a
/// photo in dim light look like print. But if there are lines of text above or below the box, it is a field on a page.
///
/// Without a mat it is a page if it has print of its own. If it has none, such as a blank form, all of its boxes must
/// look printed: they have lines of ink along the edge, or hold nothing but flat rows without text.
///
/// This is decided once for the region and not for each box. Else some rows of a table would be documents, and others
/// not.
#[derive(Debug, Default)]
pub(crate) struct Sheet {
    pub is_page: bool,
    /// The regions that lie in its holes.
    pub parts: HashSet<Corners>,
}

impl Sheet {
    /// Looks for those of `candidates` that lie within `region`.
    pub fn of(region: &Region, candidates: &[Region], labels: &Labels) -> Self {
        let is_same =
            |other: &Region| other.corners == region.corners && other.label == region.label;
        let within: Vec<_> = candidates
            .iter()
            .filter(|other| !is_same(other) && region.contains(other))
            .collect();
        let Some(paper) = region.label else {
            // A bright frame, of which only the outline is known.
            return Self {
                is_page: true,
                parts: within.iter().map(|other| other.corners).collect(),
            };
        };
        let window = Window::new(region, paper, labels);
        let boxes = window.boxes(&within);
        let mut mats = boxes
            .iter()
            .filter(|(_, found)| found.is_mat(labels))
            .peekable();
        let ink = mats.peek().map(|_| Window::with_ink(region, paper, labels));
        // Not in a field with a block of text on a page.
        let is_on_table =
            |ink: &Window| mats.any(|(number, _)| !window.has_text_around(*number, &boxes, ink));
        let has_mat = ink.as_ref().is_some_and(is_on_table);
        let is_page = !has_mat
            && (window.count_print(&boxes) >= MIN_PRINT
                || (!boxes.is_empty() && boxes.values().all(Hole::is_printed)));
        Self {
            is_page,
            parts: boxes
                .values()
                .flat_map(|found| found.parts.iter().map(|part| part.corners))
                .collect(),
        }
    }
}

/// A hole in the paper with regions inside.
struct Hole<'a> {
    parts: Vec<&'a Region>,
    /// On at least two sides nothing wider than a line is dark between the paper and what is in the box. The other sides
    /// can be a dark table head, foot or column. A mat is seen around the receipts, but one can lie near its edge.
    has_lines: bool,
}

impl Hole<'_> {
    fn is_mat(&self, labels: &Labels) -> bool {
        let has_text = |part: &&Region| {
            part.label
                .is_some_and(|label| Window::with_ink(part, label, labels).has_block_of_text())
        };
        !self.has_lines && self.parts.iter().any(has_text)
    }

    /// For a box that is no mat.
    fn is_printed(&self) -> bool {
        let is_row = |part: &&Region| {
            let (width, height) = part.size();
            width > FLAT_ROW * height
        };
        self.has_lines || self.parts.iter().all(is_row)
    }
}

/// The rows and columns of a hole in which a candidate lies.
struct Extent {
    rows: Vec<bool>,
    columns: Vec<bool>,
    parts: HashSet<u32>,
}

/// The box around a region.
struct Window<'a> {
    labels: &'a Labels,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    /// Row by row, 0 for the paper, else the number of the hole. What is outside of the paper is one too.
    holes: Vec<u32>,
    /// `(x, y, width, height)` and area of the holes, from number 1 on.
    sizes: Vec<(Bounds, u32)>,
    /// Square root of the pixels of the picture.
    scale: f64,
}

impl<'a> Window<'a> {
    fn new(region: &Region, paper: u32, labels: &'a Labels) -> Self {
        Self::of_holes(region, labels, |x, y| labels.at(x, y) != paper)
    }

    /// Faint ink is a hole too.
    fn with_ink(region: &Region, paper: u32, labels: &'a Labels) -> Self {
        let level = labels.paper_level(region, paper);
        Self::of_holes(region, labels, |x, y| {
            let (label, luma) = labels.pixel(x, y);
            label != paper || f64::from(luma) < level
        })
    }

    /// `is_hole` takes a place in the picture.
    fn of_holes(region: &Region, labels: &'a Labels, is_hole: impl Fn(u32, u32) -> bool) -> Self {
        let (left, top, ..) = region.corners;
        let (width, height) = region.size();
        let mask = GrayImage::from_fn(width, height, |x, y| {
            Luma([if is_hole(left + x, top + y) { 255 } else { 0 }])
        });
        let (holes, stats) = connected_components_with_stats(&mask, Connectivity::Four);
        Self {
            labels,
            left,
            top,
            width,
            height,
            holes,
            sizes: stats.iter().map(|s| (s.bbox, s.area)).collect(),
            scale: (labels.of_pixels.len() as f64).sqrt(),
        }
    }

    fn hole(&self, x: u32, y: u32) -> u32 {
        self.holes[(y * self.width + x) as usize]
    }

    /// The holes that hold candidates, by number. Not those that the paper does not enclose.
    fn boxes<'r>(&self, within: &[&'r Region]) -> HashMap<u32, Hole<'r>> {
        let regions: HashMap<u32, &Region> = within
            .iter()
            .filter_map(|region| Some((region.label?, *region)))
            .collect();
        let mut extents: HashMap<u32, Extent> = HashMap::new();
        if regions.is_empty() {
            return HashMap::new();
        }
        for (y, x) in (0..self.height).flat_map(|y| (0..self.width).map(move |x| (y, x))) {
            let label = self.labels.at(self.left + x, self.top + y);
            if regions.contains_key(&label) {
                let extent = extents.entry(self.hole(x, y)).or_insert_with(|| Extent {
                    rows: vec![false; self.height as usize],
                    columns: vec![false; self.width as usize],
                    parts: HashSet::new(),
                });
                extent.rows[y as usize] = true;
                extent.columns[x as usize] = true;
                extent.parts.insert(label);
            }
        }
        let holes = extents.into_iter().filter_map(|(hole, extent)| {
            let sides = self.sides(hole, &extent);
            let count = |is: fn(&Side) -> bool| sides.iter().filter(|side| is(side)).count();
            // The fourth side can be cut off by the edge of the picture.
            let is_enclosed = count(|side| *side != Side::Open) >= 3;
            let found = Hole {
                parts: extent.parts.iter().map(|label| regions[label]).collect(),
                has_lines: count(|side| *side == Side::Line) >= 2,
            };
            is_enclosed.then_some((hole, found))
        });
        holes.collect()
    }

    /// Letters, words and lines on the paper, outside of `boxes`. Notches in the edge of the paper are none.
    fn print<'b>(&'b self, boxes: &'b HashMap<u32, Hole>) -> impl Iterator<Item = Bounds> + 'b {
        let is_print = |&((x, y, width, height), area): &(Bounds, u32)| {
            let is_inside = x > 0 && y > 0 && x + width < self.width && y + height < self.height;
            let is_low = f64::from(width.min(height)) <= TEXT_SHARE * self.scale;
            is_inside && is_low && area >= MIN_INK
        };
        let holes = (1..).zip(&self.sizes);
        holes
            .filter(move |(number, hole)| !boxes.contains_key(number) && is_print(hole))
            .map(|(_, (bounds, _))| *bounds)
    }

    fn count_print(&self, boxes: &HashMap<u32, Hole>) -> usize {
        self.print(boxes).count()
    }

    /// Whether the paper is a page with lines of text above and below a box. Next to the box they can be on a receipt that
    /// lies beside the mat. `ink` is the same window with faint ink.
    fn has_text_around(&self, number: u32, boxes: &HashMap<u32, Hole>, ink: &Window) -> bool {
        let bounds = |number: u32| self.sizes[number as usize - 1].0;
        let is_within = |spot: Bounds, (x, y, width, height): Bounds| {
            let is_across = spot.0 >= x && spot.0 < x + width;
            (is_across, spot.1 >= y && spot.1 < y + height)
        };
        let no_boxes = HashMap::new();
        let print = ink.print(&no_boxes);
        let is_on_paper = |spot: &Bounds| {
            let mut boxes = boxes.keys().map(|number| bounds(*number));
            !boxes.any(|found| is_within(*spot, found) == (true, true))
        };
        let is_above_or_below = |spot| is_within(spot, bounds(number)) == (true, false);
        are_text(print.filter(is_on_paper), is_above_or_below)
    }

    fn has_block_of_text(&self) -> bool {
        let no_boxes = HashMap::new();
        let print: Vec<_> = self.print(&no_boxes).collect();
        let is_long = |start: Option<u32>, end: Option<u32>| {
            let length = end.unwrap_or(0) - start.unwrap_or(0);
            f64::from(length) > BLOCK_SHARE * self.scale
        };
        let (left, right) = (print.iter().map(|p| p.0), print.iter().map(|p| p.0 + p.2));
        let (top, bottom) = (print.iter().map(|p| p.1), print.iter().map(|p| p.1 + p.3));
        print.len() >= MIN_PRINT
            && is_long(left.min(), right.max())
            && is_long(top.min(), bottom.max())
    }

    fn sides(&self, hole: u32, extent: &Extent) -> [Side; 4] {
        let (width, height) = (self.width, self.height);
        let rows = |y| (0..width).map(move |x| (x, y));
        let columns = |x| (0..height).map(move |y| (x, y));
        [
            self.side(hole, &extent.rows, rows),
            self.side(hole, &extent.rows, |y| rows(y).rev()),
            self.side(hole, &extent.columns, columns),
            self.side(hole, &extent.columns, |x| columns(x).rev()),
        ]
    }

    /// What most of the rays meet that come from one side of the window. `is_used` tells which rays meet a candidate.
    fn side<I: Iterator<Item = (u32, u32)>>(
        &self,
        hole: u32,
        is_used: &[bool],
        ray: impl Fn(u32) -> I,
    ) -> Side {
        let widest_line = (LINE_SHARE * self.scale).max(1.0) as usize;
        let (mut used, mut found, mut lines) = (0, 0, 0);
        for (i, _) in (0..).zip(is_used).filter(|(_, is_used)| **is_used) {
            used += 1;
            let is_paper = |&(x, y): &(u32, u32)| self.hole(x, y) != hole;
            let mut ray = ray(i).peekable();
            // If the hole begins at the edge of the window, the paper is not on this side.
            if ray.next_if(is_paper).is_none() {
                continue;
            }
            let ray = ray.skip_while(is_paper);
            found += 1;
            let is_dark = |&(x, y): &(u32, u32)| self.labels.at(self.left + x, self.top + y) == 0;
            lines += usize::from(ray.take_while(is_dark).count() <= widest_line);
        }
        if 2 * found <= used {
            Side::Open
        } else if 2 * lines > used {
            Side::Line
        } else {
            Side::Wide
        }
    }
}
