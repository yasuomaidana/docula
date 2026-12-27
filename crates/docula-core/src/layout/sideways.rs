//! Text that is turned by 90 or 270 degrees, told by the shape of its box.

use crate::geometry::SpatialSpan;
use std::collections::HashMap;

/// The height of a box in parts of the font size.
const LINE_HEIGHT: f32 = 1.2;
/// Text shorter than this, in parts of the font size, has a box of about the same shape either way.
const MIN_LENGTH: f32 = 1.6;
/// A box is turned if it is narrower than its height by this. The box of three digits is 1.4 times as wide as high,
/// and 0.7 times when they are turned.
const MAX_SHAPE: f32 = 0.9;
/// And it is at most this much wider than the shape that turned text of its length has.
const NEAR_TURNED: f32 = 1.25;
/// The box of an upright word that holds a part of a rule is as high as that of turned text, but as wide as the word. A
/// turned one is narrower than this part of it.
const MAX_WIDTH: f32 = 0.75;

/// For each span, whether its text stands on its side on a page whose text is upright.
///
/// The boxes are compared with the other boxes of the page, so its size need not be known. A page that is turned as a
/// whole has no sideways text. Ask before [`join_split_amounts`](super::join_split_amounts): the box of an amount with small
/// cents is as narrow as a turned one. Not found are texts of one or two characters, whose box does not show it, and text at
/// another angle.
#[must_use]
pub fn find_sideways(spans: &[SpatialSpan]) -> Vec<bool> {
    let mut pages: HashMap<usize, Vec<Shape>> = HashMap::new();
    for span in spans {
        let shapes = pages.entry(span.page_index).or_default();
        shapes.extend(Shape::of(span).filter(|shape| shape.length >= MIN_LENGTH));
    }
    let scales: HashMap<usize, (f32, f32)> = pages
        .into_iter()
        .filter_map(|(page, shapes)| {
            let sizes = shapes.iter().map(|shape| shape.across / shape.length);
            Some((page, (scale(&shapes)?, median(sizes.collect())?)))
        })
        .collect();
    let is_sideways = |span: &SpatialSpan| {
        let shape = Shape::of(span)?;
        let (scale, size) = scales.get(&span.page_index)?;
        let is_turned = shape.width < MAX_SHAPE * scale && shape.turned() < NEAR_TURNED * scale;
        let is_narrow = shape.across < MAX_WIDTH * size * shape.length;
        Some(shape.length >= MIN_LENGTH && is_turned && is_narrow)
    };
    spans
        .iter()
        .map(|span| is_sideways(span).unwrap_or(false))
        .collect()
}

struct Shape {
    /// The width of the box in parts of its height.
    width: f32,
    /// The width of the box on the page.
    across: f32,
    /// About how long the text is, in parts of its font size.
    length: f32,
}

impl Shape {
    fn of(span: &SpatialSpan) -> Option<Self> {
        let shape = Self {
            width: span.bbox.width() / span.bbox.height(),
            across: span.bbox.width(),
            length: length(&span.text),
        };
        (shape.width.is_finite() && shape.width > 0.0 && shape.length > 0.0).then_some(shape)
    }

    /// The width in parts of what it is for upright text on a square page.
    fn upright(&self) -> f32 {
        self.width / (self.length / LINE_HEIGHT)
    }

    /// The same for text on its side.
    fn turned(&self) -> f32 {
        self.width * self.length / LINE_HEIGHT
    }
}

/// About how long a text is, in parts of its font size.
pub(super) fn length(text: &str) -> f32 {
    text.trim().chars().map(advance).sum()
}

/// Rather too short than too long: in a font whose characters are all of one width "m" is as wide as "i", and marks of
/// other scripts can take no space at all.
fn advance(c: char) -> f32 {
    match c {
        '.' | ',' | ':' | ';' | '\'' | '|' | '!' | '-' | '(' | ')' | '[' | ']' | '/' | ' ' => 0.28,
        'i' | 'j' | 'l' | 'I' | 'f' | 't' | 'r' => 0.28,
        '\0'..='\u{2FF}' | '\u{370}'..='\u{52F}' | '€' => 0.55,
        // Chinese, Japanese and Korean.
        '\u{2E80}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7A3}' | '\u{FF01}'..='\u{FF60}' => 1.0,
        _ => 0.28,
    }
}

/// How much wider than on a square page the boxes of upright text are. `None` if most text of the page is turned.
fn scale(shapes: &[Shape]) -> Option<f32> {
    let [upright, turned] = [Shape::upright, Shape::turned].map(|of| {
        let ratios = shapes.iter().map(|shape| of(shape).ln());
        let usual = median(ratios.clone().collect())?;
        let spread = median(ratios.map(|ratio| (ratio - usual).abs()).collect())?;
        Some((usual, spread))
    });
    // For the way that the text really stands, all boxes give the same scale.
    let ((usual, spread), (_, spread_if_turned)) = (upright?, turned?);
    (spread <= spread_if_turned).then(|| usual.exp())
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::BoundingBox;
    use rstest::rstest;

    /// Boxes for text of size 0.01 on a page `aspect` times as high as wide.
    fn span(text: &str, is_turned: bool, aspect: f32) -> SpatialSpan {
        let along = length(text) * 0.01;
        let (width, height) = if is_turned {
            (0.012, along)
        } else {
            (along, 0.012)
        };
        let bbox = BoundingBox::from_coords_clamped(0.1, 0.1, 0.1 + width, 0.1 + height / aspect);
        SpatialSpan::with_clamped_confidence(text, bbox, 0, 1.0)
    }

    #[rstest]
    #[case::paper(1.4)]
    #[case::till_roll(6.0)]
    #[case::wide_sign(0.4)]
    fn the_shape_of_the_page_does_not_matter(#[case] aspect: f32) {
        let texts = [
            ("Coffee and cake", false),
            ("Total", false),
            ("3.50", false),
            ("till", false),
            ("1.75", true),
            ("Original", true),
        ];
        let spans = texts.map(|(text, is_turned)| span(text, is_turned, aspect));
        assert_eq!(find_sideways(&spans), texts.map(|(_, is_turned)| is_turned));
    }

    #[rstest]
    #[case::turned_page(&["Coffee and cake", "3.50", "Total", "a very long line of text on this page"])]
    #[case::one_line(&["Original 77.10"])]
    fn without_upright_text_nothing_is_sideways(#[case] texts: &[&str]) {
        let spans: Vec<_> = texts.iter().map(|text| span(text, true, 1.4)).collect();
        assert!(!find_sideways(&spans).contains(&true));
    }

    /// "%%" in Courier and a syllable of two marks are higher than wide.
    #[rstest]
    #[case::one_width("%%", 1.05)]
    #[case::marks("\u{93F}\u{91F}\u{902}", 0.8)]
    fn narrow_text_is_not_taken_for_sideways(#[case] text: &str, #[case] length: f32) {
        let mut spans = ["Coffee and cake", "Bread", "3.50"]
            .map(|t| span(t, false, 1.4))
            .to_vec();
        let bbox =
            BoundingBox::from_coords_clamped(0.5, 0.1, 0.5 + 0.01 * length, 0.1 + 0.012 / 1.4);
        spans.push(SpatialSpan::with_clamped_confidence(text, bbox, 0, 1.0));
        assert!(!find_sideways(&spans).contains(&true));
    }

    #[test]
    fn a_box_without_an_area_is_left_alone() {
        let bbox = BoundingBox::from_coords_clamped(0.1, 0.1, 0.1, 0.1);
        let spans = [SpatialSpan::with_clamped_confidence("Total", bbox, 0, 1.0)];
        assert_eq!(find_sideways(&spans), [false]);
    }
}
