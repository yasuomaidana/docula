//! Spans as a PDF reader or an OCR engine gives them for text printed on a page of 600 x 800 points.
#![allow(dead_code)]

use docula_core::{BoundingBox, SpatialSpan};

const PAGE: (f32, f32) = (600.0, 800.0);
pub const SIZE: f32 = 14.0;

/// About the advance of a character in Helvetica, in parts of the font size.
fn advance(c: char) -> f32 {
    match c {
        '.' | ',' | ' ' | '/' | 'i' | 'l' | 'j' | 't' | '-' | '\'' => 0.278,
        'm' | 'M' | 'W' | '%' => 0.85,
        'A'..='Z' => 0.68,
        _ => 0.556,
    }
}

fn length(text: &str, size: f32) -> f32 {
    text.chars().map(advance).sum::<f32>() * size
}

/// A box around text from 0.2 of the font size below the baseline to one above it, as the PDF reader makes it.
fn span(text: &str, corners: [f32; 4]) -> SpatialSpan {
    let [left, top, right, bottom] = corners;
    let (width, height) = PAGE;
    let bbox = BoundingBox::from_coords_clamped(
        left / width,
        top / height,
        right / width,
        bottom / height,
    );
    SpatialSpan::new(text, bbox, 0, 1.0).expect("a confidence of 1")
}

/// Text that starts at `x` on the baseline `y`.
pub fn text(text: &str, x: f32, y: f32, size: f32) -> SpatialSpan {
    span(text, [x, y - size, x + length(text, size), y + 0.2 * size])
}

/// Text that ends at `x`.
pub fn right(text: &str, x: f32, y: f32) -> SpatialSpan {
    self::text(text, x - length(text, SIZE), y, SIZE)
}

/// Text turned by 90 or 270 degrees, whose boxes look the same, with its upper end at `y`.
pub fn sideways(text: &str, x: f32, y: f32) -> SpatialSpan {
    span(text, [x, y, x + 1.2 * SIZE, y + length(text, SIZE)])
}

/// Parts that follow each other from `x` on: the text, its size and how far it is raised, in parts of [`SIZE`].
/// A part "_" leaves a gap of its size.
pub fn parts(x: f32, y: f32, parts: &[(&str, f32, f32)]) -> Vec<SpatialSpan> {
    let mut left = x;
    let mut spans = Vec::new();
    for (part, size, rise) in parts {
        if *part == "_" {
            left += size * SIZE;
            continue;
        }
        spans.push(text(part, left, y - rise * SIZE, size * SIZE));
        left += length(part, size * SIZE);
    }
    spans
}
