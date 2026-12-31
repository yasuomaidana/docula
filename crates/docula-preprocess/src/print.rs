//! Finds lines of print in a picture without reading them, to tell a receipt from a logo when there is no OCR engine.

use docula_core::PixelRect;
use image::GrayImage;
use oxipix::imgproc::components::{Connectivity, connected_components_with_stats};
use oxipix::imgproc::morph::{close, gradient, top_hat};
use oxipix::imgproc::threshold::{histogram, threshold_binary};

/// The edge of a stroke is a step of brightness of more than this part of the contrast of the picture between
/// neighbouring pixels, and of more than this many levels, which noise stays below.
const MIN_STEP: f32 = 0.16;
const NOISE: u8 = 8;
/// A line has no gap wider than this many inches. The blank between two words of 12 points is a third of it.
const MAX_GAP: f32 = 0.14;
/// A stroke across the line of more than this many inches is the edge of the paper or a rule of a table, not a letter. It
/// would join the lines above each other. The letters of 25 points have strokes of this length.
const MAX_STROKE: f32 = 0.25;
/// The same for a headline: letters of 50 points.
const MAX_LARGE_STROKE: f32 = 0.5;
/// The lowest print that can be read has letters of this many pixels. A row of dashes is thinner. On a tilted page its box is
/// not, so the mean height counts too.
const MIN_HEIGHT: u32 = 4;
/// Shorter print is a sign or two. "7.50" has 2.7.
const MIN_ASPECT: f32 = 2.5;

/// A line of print, or a piece of it between two wide gaps, along or across the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrintLine {
    /// Where it is in the picture.
    pub area: PixelRect,
    /// In pixels, from the first letter to the last one.
    pub length: u32,
    /// In pixels, with the parts of letters above and below the line.
    pub height: u32,
}

impl PrintLine {
    /// How many times as long as high it is. A line of 22 letters has about 12.
    #[must_use]
    pub fn aspect(&self) -> f32 {
        self.length as f32 / self.height.max(1) as f32
    }
}

/// The lines of print in a picture with so many dots per inch, those along the picture first. A photo, a drawing or a line
/// of handwriting can give some too.
#[must_use]
pub fn lines_of_print(picture: &GrayImage, dpi: u32) -> Vec<PrintLine> {
    lines(picture, dpi, MAX_STROKE)
}

/// Like [`lines_of_print`], with letters of up to 50 instead of 25 points. In a picture of a receipt on a dark table the edge
/// of the paper can join its lines, so ask for these only when there are no others.
#[must_use]
pub fn lines_of_large_print(picture: &GrayImage, dpi: u32) -> Vec<PrintLine> {
    lines(picture, dpi, MAX_LARGE_STROKE)
}

fn lines(picture: &GrayImage, dpi: u32, max_stroke: f32) -> Vec<PrintLine> {
    let (dark, light) = brightness(picture).unwrap_or_default();
    let step = ((MIN_STEP * f32::from(light - dark)) as u8).max(NOISE);
    let radius = |inches: f32| ((inches * dpi as f32 / 2.0) as u32).max(1);
    let lines = |is_along: bool| {
        // Only steps in the direction of the line, so that the lines above each other stay apart.
        let turned = |along: u32, across: u32| {
            if is_along {
                (along, across)
            } else {
                (across, along)
            }
        };
        let one = turned(1, 0);
        let strokes = threshold_binary(&gradient(picture, one.0, one.1), step);
        let tall = turned(0, radius(max_stroke));
        let letters = top_hat(&strokes, tall.0, tall.1);
        let gap = turned(radius(MAX_GAP), 0);
        let print = close(&letters, gap.0, gap.1);
        let (_, stats) = connected_components_with_stats(&print, Connectivity::Four);
        stats.into_iter().filter_map(move |part| {
            let (x, y, width, height) = part.bbox;
            let area = PixelRect {
                x,
                y,
                width,
                height,
            };
            let (length, height) = if is_along {
                (width, height)
            } else {
                (height, width)
            };
            let line = PrintLine {
                area,
                length,
                height,
            };
            let is_high = height >= MIN_HEIGHT && part.area > MIN_HEIGHT * length;
            (is_high && line.aspect() >= MIN_ASPECT).then_some(line)
        })
    };
    lines(true).chain(lines(false)).collect()
}

/// Whether the brightness is nearly the same everywhere, so that there is nothing to see.
#[must_use]
pub fn is_one_colour(picture: &GrayImage) -> bool {
    const SPREAD: u8 = 6;
    brightness(picture).is_none_or(|(dark, light)| light - dark < SPREAD)
}

/// The darkest and the brightest level, `None` for a picture without pixels.
fn brightness(picture: &GrayImage) -> Option<(u8, u8)> {
    let levels = histogram(picture.as_raw());
    let dark = levels.iter().position(|count| *count > 0)?;
    let light = levels.iter().rposition(|count| *count > 0)?;
    Some((dark as u8, light as u8))
}
