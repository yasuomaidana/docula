//! Finds the text in a photo, whatever the paper under it looks like, and the paper around a text.
//!
//! Bright paper on a dark ground is found by its brightness. A receipt in the shade, one of dark paper or one on a
//! bright table is not, but it has lines of text, and a table, a shadow and a dark border have none.

use image::GrayImage;
use oxipix::imgproc::arith::convert_scale;
use oxipix::imgproc::components::{Connectivity, connected_components_with_stats};
use oxipix::imgproc::resize::resize_area;
use oxipix::imgproc::threshold::adaptive_threshold;
use std::collections::HashMap;

/// The photo is reduced to this many pixels on its longer side. A letter that OCR can read is still seen then.
const LONGEST_SIDE: u32 = 2000;
/// Ink differs from the pixels around it, up to `WINDOW` away, by more than `MIN_CONTRAST` levels.
const WINDOW: u32 = 12;
const MIN_CONTRAST: f32 = 8.0;
/// Heights of letters in the reduced photo.
const LETTER_HEIGHTS: std::ops::RangeInclusive<u32> = 4..=60;
const MIN_MEAN_HEIGHT: u32 = 6;
/// Lines go up or down by up to this, about 11 degrees.
const MAX_SLOPE: f64 = 0.2;
/// Letters that run into each other are a word. A longer thing is a line or a grain of wood.
const MAX_WORD_LENGTH: u32 = 8;
/// A line has this many letters. A word counts as up to three of them.
const MIN_LETTERS: u32 = 5;

/// `(left, top, right, bottom)`, all inclusive.
pub(crate) type Corners = (u32, u32, u32, u32);

pub(crate) fn width(of: Corners) -> u32 {
    of.2 - of.0 + 1
}

pub(crate) fn height(of: Corners) -> u32 {
    of.3 - of.1 + 1
}

pub(crate) fn area(of: Corners) -> f64 {
    f64::from(width(of)) * f64::from(height(of))
}

pub(crate) fn joined(a: Corners, b: Corners) -> Corners {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// How many pixels two stretches share.
pub(crate) fn shared(a: (u32, u32), b: (u32, u32)) -> u32 {
    (a.1.min(b.1) + 1).saturating_sub(a.0.max(b.0))
}

/// Rows for columns.
fn transposed(of: Corners) -> Corners {
    (of.1, of.0, of.3, of.2)
}

/// Lines of text below each other, or one alone.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    /// In the reduced photo.
    pub corners: Corners,
    pub lines: Vec<Line>,
    /// The paper is brighter than the ink.
    pub is_dark_on_bright: bool,
}

impl Block {
    /// How far its lines go down to the right, for each pixel. 0 when it lies on its side.
    pub fn slope(&self) -> f64 {
        let is_upright = |line: &&Line| width(line.corners) > height(line.corners);
        let lines = self.lines.iter().filter(is_upright);
        let mut slopes: Vec<_> = lines.map(|line| line.slope).collect();
        slopes.sort_by(f64::total_cmp);
        slopes.get(slopes.len() / 2).copied().unwrap_or_default()
    }
}

/// A reduced photo.
pub(crate) struct Photo {
    pub luma: GrayImage,
    /// Pixels of the photo for one of the reduced photo.
    scale: f64,
    size: (u32, u32),
}

impl Photo {
    pub fn new(luma: &GrayImage) -> Self {
        let (width, height) = luma.dimensions();
        let scale = (f64::from(width.max(height)) / f64::from(LONGEST_SIDE)).max(1.0);
        let reduced = |side: u32| ((f64::from(side) / scale).round() as u32).max(1);
        let small = if scale > 1.0 {
            resize_area(luma, reduced(width), reduced(height))
        } else {
            luma.clone()
        };
        Self {
            luma: small,
            scale,
            size: (width, height),
        }
    }

    /// From the reduced photo to the photo.
    pub fn enlarged(&self, (left, top, right, bottom): Corners) -> Corners {
        let start = |at: u32| (f64::from(at) * self.scale) as u32;
        let end = |at: u32, side: u32| ((f64::from(at + 1) * self.scale) as u32).clamp(1, side) - 1;
        (
            start(left),
            start(top),
            end(right, self.size.0),
            end(bottom, self.size.1),
        )
    }

    pub fn reduced(&self, (left, top, right, bottom): Corners) -> Corners {
        let place = |at: u32, side: u32| ((f64::from(at) / self.scale) as u32).min(side - 1);
        let (width, height) = self.luma.dimensions();
        (
            place(left, width),
            place(top, height),
            place(right, width),
            place(bottom, height),
        )
    }

    /// All text in blocks, dark on bright or bright on dark, upright or lying on their side.
    pub fn blocks(&self) -> Vec<Block> {
        let inverse = inverted(&self.luma);
        let mut blocks = Vec::new();
        for (picture, is_dark_on_bright) in [(&self.luma, true), (&inverse, false)] {
            let letters = letters(picture);
            let lying = letters.iter().copied().map(transposed).collect();
            let upright = text_blocks(letters);
            let lying = text_blocks(lying).into_iter();
            let lying = lying.map(|mut block| {
                block.corners = transposed(block.corners);
                for line in &mut block.lines {
                    line.corners = transposed(line.corners);
                }
                block
            });
            blocks.extend(upright.into_iter().chain(lying).map(|block| Block {
                is_dark_on_bright,
                ..block
            }));
        }
        blocks
    }
}

pub(crate) fn inverted(picture: &GrayImage) -> GrayImage {
    convert_scale(picture, -1.0, 255.0)
}

/// The boxes of what can be a letter or a word: small, and darker than what is around it.
fn letters(picture: &GrayImage) -> Vec<Corners> {
    let ink = inverted(&adaptive_threshold(picture, WINDOW, MIN_CONTRAST));
    let (_, found) = connected_components_with_stats(&ink, Connectivity::Eight);
    let boxes = found.iter().filter(|found| found.area >= 6).map(|found| {
        let (left, top, width, height) = found.bbox;
        (left, top, left + width - 1, top + height - 1)
    });
    let is_letter = |of: &Corners| {
        let (short, long) = (width(*of).min(height(*of)), width(*of).max(height(*of)));
        LETTER_HEIGHTS.contains(&long)
            || LETTER_HEIGHTS.contains(&short) && long <= MAX_WORD_LENGTH * short
    };
    boxes.filter(is_letter).collect()
}

/// A line of text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    pub corners: Corners,
    slope: f64,
    shapes: Shapes,
}

impl Line {
    /// Whether these are letters, also when the line is short and alone: a total is one.
    pub fn is_clear(&self) -> bool {
        self.shapes.are_surely_letters() && self.shapes.level + 1 >= self.shapes.following
    }
}

fn middle(of: Corners) -> (f64, f64) {
    (f64::from(of.0 + of.2) / 2.0, f64::from(of.1 + of.3) / 2.0)
}

/// From the first to the last of these letters.
fn slope(line: &[Corners]) -> f64 {
    let (first, last) = (middle(line[0]), middle(line[line.len() - 1]));
    (last.1 - first.1) / (last.0 - first.0).max(1.0)
}

/// What stands in a line or block, to tell text from the grain of wood, stone and cloth.
#[derive(Clone, Copy, Debug, Default)]
struct Shapes {
    count: u32,
    /// The sum of their heights.
    height: u32,
    /// More than twice as wide as high, or four times as high as wide.
    streaks: u32,
    /// They stand on the same line as the shape before them, or end at the same height above.
    level: u32,
    /// As wide and as high as the shape before them, like the dots and squares of a pattern.
    repeated: u32,
    /// They have a shape before them.
    following: u32,
}

impl Shapes {
    /// The shapes of a line from left to right. The line may go up or down by up to `MAX_SLOPE`.
    fn of(line: &[Corners]) -> Self {
        let slope = slope(line);
        let mut shapes = Self {
            count: line.len() as u32,
            height: line.iter().map(|&letter| height(letter)).sum(),
            streaks: line
                .iter()
                .filter(|of| width(**of) > 2 * height(**of) || height(**of) > 4 * width(**of))
                .count() as u32,
            following: line.len() as u32 - 1,
            ..Self::default()
        };
        for pair in line.windows(2) {
            let (before, letter) = (pair[0], pair[1]);
            let rise = slope.clamp(-MAX_SLOPE, MAX_SLOPE) * (middle(letter).0 - middle(before).0);
            let step = f64::from((height(letter).max(height(before)) / 8).max(1));
            let is_near = |a: u32, b: u32| (f64::from(b) - f64::from(a) - rise).abs() <= step;
            let is_level = is_near(before.3, letter.3) || is_near(before.1, letter.1);
            let is_repeated = height(letter).abs_diff(height(before)) <= 1
                && width(letter).abs_diff(width(before)) <= 1;
            shapes.level += u32::from(is_level);
            shapes.repeated += u32::from(is_repeated);
        }
        shapes
    }

    fn and(self, other: Self) -> Self {
        Self {
            count: self.count + other.count,
            height: self.height + other.height,
            streaks: self.streaks + other.streaks,
            level: self.level + other.level,
            repeated: self.repeated + other.repeated,
            following: self.following + other.following,
        }
    }

    /// The grain of wood is made of flat streaks, and that of stone and cloth goes up and down.
    fn are_letters(&self) -> bool {
        self.height >= MIN_MEAN_HEIGHT * self.count
            && 5 * self.streaks <= 2 * self.count
            && 10 * self.level >= 7 * self.following
    }

    /// Hardly chance, but maybe a pattern.
    fn are_surely_letters(&self) -> bool {
        self.height >= 7 * self.count
            && 4 * self.streaks <= self.count
            && 5 * self.level >= 4 * self.following
    }
}

/// Whether there is text on these lines beyond doubt: so many lines below each other, or a long one.
pub(crate) fn is_surely_text(lines: &[Line], min_rows: usize) -> bool {
    let shapes = shapes(lines);
    let is_pattern = 20 * shapes.repeated > 9 * shapes.following;
    shapes.are_surely_letters() && !is_pattern && rows(lines) >= min_rows
}

fn shapes(lines: &[Line]) -> Shapes {
    let shapes = lines.iter().map(|line| line.shapes);
    shapes.fold(Shapes::default(), Shapes::and)
}

fn text_blocks(mut letters: Vec<Corners>) -> Vec<Block> {
    letters.retain(|&of| {
        LETTER_HEIGHTS.contains(&height(of)) && width(of) <= MAX_WORD_LENGTH * height(of)
    });
    blocks(&lines(&letters))
}

/// Joins letters that stand beside each other at the same height.
fn lines(letters: &[Corners]) -> Vec<Line> {
    const ROWS: u32 = 16;
    let rows = |letter: Corners| letter.1 / ROWS..=letter.3 / ROWS;
    let mut letters = letters.to_vec();
    letters.sort_by_key(|letter| letter.0);
    let mut lines: Vec<Vec<Corners>> = Vec::new();
    // The lines that end in a row and may go on.
    let mut open: HashMap<u32, Vec<usize>> = HashMap::new();
    for letter in letters {
        let mut best: Option<(u32, usize)> = None;
        for row in rows(letter) {
            let Some(open) = open.get_mut(&row) else {
                continue;
            };
            open.retain(|&line| {
                let end = lines[line][lines[line].len() - 1].2;
                end + 2 * LETTER_HEIGHTS.end() > letter.0
            });
            let gaps = open.iter().filter_map(|&line| {
                let gap = gap(lines[line][lines[line].len() - 1], letter)?;
                Some((gap, line))
            });
            best = gaps.chain(best).min();
        }
        let line = if let Some((_, line)) = best {
            lines[line].push(letter);
            line
        } else {
            lines.push(vec![letter]);
            lines.len() - 1
        };
        for row in rows(letter) {
            let open = open.entry(row).or_default();
            if !open.contains(&line) {
                open.push(line);
            }
        }
    }
    let weight = |letter: &Corners| (width(*letter) / height(*letter)).clamp(1, 3);
    lines.retain(|line| line.iter().map(weight).sum::<u32>() >= MIN_LETTERS);
    let line = |letters: &Vec<Corners>| Line {
        corners: letters.iter().copied().fold(letters[0], joined),
        slope: slope(letters),
        shapes: Shapes::of(letters),
    };
    lines.iter().map(line).collect()
}

/// The gap to the next letter of a line. `None` when the letter does not go on with the line.
fn gap(before: Corners, letter: Corners) -> Option<u32> {
    let gap = letter.0.saturating_sub(before.2);
    let low = height(before).min(height(letter));
    let high = height(before).max(height(letter));
    let is_next = letter.0 > before.0
        && 5 * gap <= 6 * high
        && 5 * high <= 11 * low
        && 2 * shared((before.1, before.3), (letter.1, letter.3)) >= low;
    is_next.then_some(gap)
}

/// Joins lines that stand below each other.
fn blocks(lines: &[Line]) -> Vec<Block> {
    let mut blocks: Vec<(Corners, Vec<Line>)> = Vec::new();
    let mut order = lines.to_vec();
    order.sort_by_key(|line| line.corners.1);
    for line in order {
        let of = line.corners;
        let is_near = |other: &Line| {
            let above = other.corners;
            let (low, high) = (height(above).min(height(of)), height(above).max(height(of)));
            of.1.saturating_sub(above.3) <= 6 * high
                && high <= 3 * low
                && shared((above.0, above.2), (of.0, of.2)) * 3 >= width(above).min(width(of))
        };
        let (near, others): (Vec<_>, Vec<_>) = blocks
            .into_iter()
            .partition(|(_, block)| block.iter().rev().any(is_near));
        let mut block = (of, vec![line]);
        for (corners, lines) in near {
            block.0 = joined(block.0, corners);
            block.1.extend(lines);
        }
        blocks = others;
        blocks.push(block);
    }
    let texts = blocks.into_iter();
    let texts = texts.filter(|(_, lines)| shapes(lines).are_letters());
    let block = |(corners, lines)| Block {
        corners,
        lines,
        is_dark_on_bright: true,
    };
    texts.map(block).collect()
}

/// How many of these lines stand below each other, and not beside each other.
pub(crate) fn rows(lines: &[Line]) -> usize {
    let mut places: Vec<_> = lines.iter().map(|line| line.corners).collect();
    places.sort_by_key(|of| of.3);
    let mut end = None;
    let mut count = 0;
    for of in places {
        if end.is_none_or(|end| of.1 > end) {
            end = Some(of.3);
            count += 1;
        }
    }
    count
}
