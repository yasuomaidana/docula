//! Draws a picture and knows which documents are in it.
#![allow(dead_code)]

use docula_composer::{DroppedRegions, MultiDocumentSegmenter, SegmentationConfig};
use image::{Rgba, RgbaImage};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 480;
pub const DARK: u8 = 30;
pub const PAPER: u8 = 235;
/// How far an edge may be from where it was drawn.
const TOLERANCE: u32 = 6;

/// `(x, y, width, height)`.
pub type Rect = (u32, u32, u32, u32);

pub struct Scene {
    canvas: RgbaImage,
    ground: u8,
    documents: Vec<Rect>,
    /// How bright the letters are.
    pub ink: u8,
    /// What has to be reported as left out.
    pub dropped: DroppedRegions,
    /// The table falls apart into bright spots, and nobody can say how many are left out as too small.
    pub has_spots: bool,
    /// The table falls apart into strips, and only that it is left out matters, not how it is counted.
    pub is_table_in_strips: bool,
    /// Where text is in none of the documents. The reasons have to say so.
    pub text_left: Option<&'static str>,
    /// Whether the reasons say that a document may be several. `None` when either is right.
    pub may_be_several: Option<bool>,
}

impl Scene {
    pub fn new(ground: u8) -> Self {
        Self {
            canvas: RgbaImage::from_pixel(WIDTH, HEIGHT, grey(ground)),
            ground,
            documents: Vec::new(),
            ink: DARK,
            dropped: DroppedRegions::default(),
            has_spots: false,
            is_table_in_strips: false,
            text_left: None,
            may_be_several: Some(false),
        }
    }

    /// Gives each pixel a new value from its place and its old one.
    pub fn paint(&mut self, value: impl Fn(u32, u32, f64) -> f64) {
        for (x, y, pixel) in self.canvas.enumerate_pixels_mut() {
            *pixel = grey(value(x, y, f64::from(pixel[0])).clamp(0.0, 255.0) as u8);
        }
    }

    pub fn fill(&mut self, (x, y, width, height): Rect, colour: u8) {
        for (x, y) in (y..y + height).flat_map(|y| (x..x + width).map(move |x| (x, y))) {
            self.canvas.put_pixel(x, y, grey(colour));
        }
    }

    /// Fills a rectangle that is turned by `slope` around its middle.
    pub fn fill_turned(&mut self, (x, y, width, height): Rect, slope: f64, colour: u8) {
        let middle = (x + width / 2, y + height / 2);
        for (px, py, pixel) in self.canvas.enumerate_pixels_mut() {
            let (from_x, from_y) = turned((px, py), middle, slope);
            let is_in = |at: f64, start: u32, length: u32| {
                at >= f64::from(start) && at < f64::from(start + length)
            };
            if is_in(from_x, x, width) && is_in(from_y, y, height) {
                *pixel = grey(colour);
            }
        }
    }

    /// The outline of a box.
    pub fn rule(&mut self, (x, y, width, height): Rect, line: u32) {
        self.fill((x, y, width, line), DARK);
        self.fill((x, y + height - line, width, line), DARK);
        self.fill((x, y, line, height), DARK);
        self.fill((x + width - line, y, line, height), DARK);
    }

    /// A line of so many letters.
    pub fn print(&mut self, (x, y): (u32, u32), letters: u32) {
        for letter in 0..letters {
            self.fill((x + 7 * letter, y, 4, 7), self.ink);
        }
    }

    /// Lines of words with letters of different widths, from edge to edge of the rectangle.
    pub fn write(&mut self, (x, y, width, height): Rect, ink: u8) {
        for top in (y..y + height - 10).step_by(18) {
            let mut left = x;
            for letter in 0.. {
                let shape = random(letter, top);
                let (wide, tall) = (4 + (6.0 * shape) as u32, 8 + (top + letter) % 3);
                if left + wide > x + width {
                    break;
                }
                self.fill((left, top + 10 - tall, wide, tall), ink);
                left += wide + if letter % 6 == 5 { 8 } else { 3 };
            }
        }
    }

    /// A sheet of any brightness with text all over, which has to be found.
    pub fn sheet(&mut self, rect: Rect, (paper, ink): (u8, u8)) {
        self.fill(rect, paper);
        self.write((rect.0 + 12, rect.1 + 14, rect.2 - 24, rect.3 - 28), ink);
        self.documents.push(rect);
    }

    /// A blank sheet of paper that has to be found.
    pub fn document(&mut self, rect: Rect) {
        self.fill(rect, PAPER);
        self.documents.push(rect);
    }

    /// Like [`Scene::document`], with a few lines of text.
    pub fn receipt(&mut self, rect: Rect) {
        self.document(rect);
        for line in 0..rect.3 / 40 {
            self.print((rect.0 + 10, rect.1 + 15 + 40 * line), (rect.2 - 20) / 7);
        }
    }

    /// This rectangle has to be found.
    pub fn expect(&mut self, rect: Rect) {
        self.documents.push(rect);
    }

    /// The whole picture has to be the document.
    pub fn expect_whole(&mut self) {
        self.documents.push((0, 0, WIDTH, HEIGHT));
    }

    /// Turns the picture around its middle.
    pub fn turn(&mut self, slope: f64) {
        if slope == 0.0 {
            return;
        }
        let middle = (WIDTH / 2, HEIGHT / 2);
        let (old, ground) = (self.canvas.clone(), grey(self.ground));
        for (x, y, pixel) in self.canvas.enumerate_pixels_mut() {
            let (from_x, from_y) = turned((x, y), middle, slope);
            let is_in = from_x >= 0.0 && from_y >= 0.0;
            let from = is_in.then_some((from_x.round() as u32, from_y.round() as u32));
            *pixel = from
                .and_then(|(x, y)| old.get_pixel_checked(x, y))
                .copied()
                .unwrap_or(ground);
        }
        for rect in &mut self.documents {
            *rect = box_of_turned(*rect, middle, slope);
        }
    }

    #[track_caller]
    pub fn check(mut self) {
        let (mut found, dropped) = segment(&self.canvas);
        found.sort_unstable();
        self.documents.sort_unstable();
        let is_near = |a: &Rect, b: &Rect| {
            let edges = |r: &Rect| [r.0, r.1, r.0 + r.2, r.1 + r.3];
            edges(a)
                .iter()
                .zip(edges(b))
                .all(|(a, b)| a.abs_diff(b) <= TOLERANCE)
        };
        let are_same = found.len() == self.documents.len()
            && self
                .documents
                .iter()
                .all(|rect| found.iter().any(|other| is_near(rect, other)));
        let expected = &self.documents;
        assert!(are_same, "found {found:?}, not {expected:?}; {dropped:?}");
        let counts = |d: DroppedRegions| [d.too_small, d.too_large, d.wrong_shape, d.over_limit];
        if self.has_spots {
            self.dropped.too_small = dropped.too_small;
        }
        if self.is_table_in_strips {
            assert!(dropped.wrong_shape > 0, "{dropped:?}");
            self.dropped = dropped;
        }
        assert_eq!(counts(dropped), counts(self.dropped));
        let reasons = dropped.reasons();
        let left = reasons.iter().find(|reason| reason.contains("not read"));
        assert_eq!(left.is_some(), self.text_left.is_some(), "{reasons:?}");
        if let (Some(reason), Some(place)) = (left, self.text_left) {
            assert!(reason.contains(place), "{reason}, not {place}");
        }
        let may_be_several = reasons
            .iter()
            .any(|reason| reason.contains("may be several"));
        let expected = self.may_be_several.unwrap_or(may_be_several);
        assert_eq!(may_be_several, expected, "{reasons:?}");
    }
}

fn segment(canvas: &RgbaImage) -> (Vec<Rect>, DroppedRegions) {
    let config = SegmentationConfig {
        scan_optical_codes: false,
        preprocess_subdocs: false,
        ..Default::default()
    };
    let segmentation = MultiDocumentSegmenter::new(config)
        .segment_from_rgba(canvas, 300)
        .expect("segmentation");
    let rect = |document: &docula_composer::SegmentedSubDocument| {
        let (x, y) = document.quadrilateral_corners[0];
        (x as u32, y as u32, document.width, document.height)
    };
    let documents = segmentation.documents.iter().map(rect).collect();
    (documents, segmentation.dropped)
}

/// A number from 0 to 1 that looks random and is the same for the same place in every run.
pub fn random(x: u32, y: u32) -> f64 {
    let mut bits = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    for factor in [0xC2B2_AE3D, 0x27D4_EB2F] {
        bits = (bits ^ (bits >> 15)).wrapping_mul(factor);
    }
    f64::from((bits ^ (bits >> 16)) & 0xFFFF) / 65535.0
}

const fn grey(value: u8) -> Rgba<u8> {
    Rgba([value, value, value, 255])
}

/// Where a point was before everything was turned.
fn turned((x, y): (u32, u32), middle: (u32, u32), slope: f64) -> (f64, f64) {
    let (dx, dy) = (
        f64::from(x) - f64::from(middle.0),
        f64::from(y) - f64::from(middle.1),
    );
    let length = slope.hypot(1.0);
    (
        f64::from(middle.0) + (dx + slope * dy) / length,
        f64::from(middle.1) + (dy - slope * dx) / length,
    )
}

fn box_of_turned((x, y, width, height): Rect, middle: (u32, u32), slope: f64) -> Rect {
    let corners = [
        (x, y),
        (x + width, y),
        (x, y + height),
        (x + width, y + height),
    ];
    let corners = corners.map(|corner| turned(corner, middle, -slope));
    let edge = |pick: fn(f64, f64) -> f64, start: f64, of: fn(&(f64, f64)) -> f64| {
        corners.iter().map(of).fold(start, pick)
    };
    let (left, top) = (
        edge(f64::min, f64::MAX, |c| c.0).max(0.0),
        edge(f64::min, f64::MAX, |c| c.1).max(0.0),
    );
    let (right, bottom) = (
        edge(f64::max, 0.0, |c| c.0).min(f64::from(WIDTH)),
        edge(f64::max, 0.0, |c| c.1).min(f64::from(HEIGHT)),
    );
    (
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    )
}
