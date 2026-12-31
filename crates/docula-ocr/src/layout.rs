use docula_core::{BoundingBox, JoinedSpan, SpatialSpan, find_sideways, join_split_amounts};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// Cohesive horizontal line of text constructed from grouped spatial spans.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLine {
    /// Ordered constituent text spans from left to right.
    pub spans: Vec<SpatialSpan>,
    /// Axis-aligned bounding box enclosing all spans in the line.
    pub bbox: BoundingBox,
    /// Concatenated text representation of the line.
    pub text: String,
}

impl TextLine {
    /// Constructs a `TextLine` from a non-empty sequence of sorted spans.
    #[must_use]
    pub fn from_spans(spans: Vec<SpatialSpan>) -> Option<Self> {
        if spans.is_empty() {
            return None;
        }

        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;

        let mut line_text = String::new();

        for (idx, span) in spans.iter().enumerate() {
            min_x = min_x.min(span.bbox.top_left.x);
            min_y = min_y.min(span.bbox.top_left.y);
            max_x = max_x.max(span.bbox.bottom_right.x);
            max_y = max_y.max(span.bbox.bottom_right.y);

            if idx > 0 {
                // If there's a horizontal gap, separate with spaces
                let prev_right = spans[idx - 1].bbox.bottom_right.x;
                let gap = span.bbox.top_left.x - prev_right;
                if gap > 0.05 {
                    line_text.push_str("    "); // Tabular column gap
                } else {
                    line_text.push(' ');
                }
            }
            line_text.push_str(span.text.trim());
        }

        let bbox = BoundingBox::from_coords_clamped(min_x, min_y, max_x, max_y);

        Some(Self {
            spans,
            bbox,
            text: line_text,
        })
    }

    /// The span that was read with the least confidence.
    #[must_use]
    pub fn weakest_span(&self) -> Option<&SpatialSpan> {
        self.spans
            .iter()
            .min_by(|a, b| a.known_confidence().total_cmp(&b.known_confidence()))
    }

    /// Returns the baseline vertical center of the text line.
    #[must_use]
    pub fn vertical_center(&self) -> f32 {
        (self.bbox.top_left.y + self.bbox.bottom_right.y) * 0.5
    }

    /// Checks if a span shares vertical baseline proximity with this line.
    #[must_use]
    pub fn matches_vertical_baseline(&self, span: &SpatialSpan, tolerance: f32) -> bool {
        let span_mid_y = (span.bbox.top_left.y + span.bbox.bottom_right.y) * 0.5;
        let line_mid_y = self.vertical_center();
        let height = self.bbox.height().max(span.bbox.height());

        (span_mid_y - line_mid_y).abs() <= (height * tolerance).max(0.015)
    }
}

/// 2D spatial layout map preserving reading order, columns, and tabular alignments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpatialLayoutMap {
    /// Ordered horizontal lines from top to bottom.
    pub lines: Vec<TextLine>,
    /// Page dimensions `(width, height)` in pixels or points.
    pub page_dimensions: (u32, u32),
}

impl SpatialLayoutMap {
    /// Constructs a `SpatialLayoutMap` by clustering unordered spans into reading order.
    ///
    /// The parts of an amount printed in two sizes are joined, or marked with confidence 0 when it is not certain that
    /// they are one ([`join_split_amounts`]). Sideways text beside upright rows gets lines of its own
    /// ([`find_sideways`]).
    #[must_use]
    pub fn from_spans(spans: Vec<SpatialSpan>, page_dimensions: (u32, u32)) -> Self {
        Self::with_rows(spans, page_dimensions, cluster)
    }

    /// Like [`Self::from_spans`], for the text layer of a page and what was read of the pictures on it. A span that is so
    /// high that it reaches several rows of the others gets a line of its own: "SALE" in a picture beside a table, or a
    /// slanted "COPY" over it, would make one row of them all.
    #[must_use]
    pub fn from_digital_page(spans: Vec<SpatialSpan>, page_dimensions: (u32, u32)) -> Self {
        Self::with_rows(spans, page_dimensions, |spans| {
            let (tall, others) = split_tall(spans);
            let tall = tall.into_iter().map(|span| vec![span]);
            cluster(others).into_iter().chain(tall).collect()
        })
    }

    fn with_rows(
        spans: Vec<SpatialSpan>,
        page_dimensions: (u32, u32),
        rows: impl FnOnce(Vec<SpatialSpan>) -> Vec<Vec<SpatialSpan>>,
    ) -> Self {
        let is_sideways = find_sideways(&spans);
        let (mut sideways, mut upright) = (Vec::new(), Vec::new());
        for JoinedSpan { span, sources } in join_split_amounts(spans) {
            let lines = if is_sideways[sources[0]] {
                &mut sideways
            } else {
                &mut upright
            };
            lines.push(span);
        }

        // Sort spans primarily by vertical Y, secondarily by horizontal X
        upright.sort_by(|a, b| a.bbox.compare_reading_order(&b.bbox));

        // Each line with the height at which it is read
        let mut lines: Vec<(f32, TextLine)> = rows(upright)
            .into_iter()
            .filter_map(|mut line_spans| {
                line_spans.sort_by(|a, b| a.bbox.top_left.x.total_cmp(&b.bbox.top_left.x));
                TextLine::from_spans(line_spans)
            })
            .map(|line| (line.bbox.top_left.y, line))
            .chain(sideways_lines(sideways))
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lines = lines.into_iter().map(|(_, line)| line).collect();

        Self {
            lines,
            page_dimensions,
        }
    }

    /// Serializes the spatial layout into a clean plain text representation.
    #[must_use]
    pub fn to_plain_text(&self) -> String {
        let mut output = String::new();
        for line in &self.lines {
            output.push_str(&line.text);
            output.push('\n');
        }
        output
    }

    /// Serializes the layout with normalized coordinate timestamps suitable for LLM spatial reasoning.
    ///
    /// Format: `[y0, x0] Content`
    #[must_use]
    pub fn to_coordinate_formatted_text(&self) -> String {
        let mut output = String::new();
        let (w, h) = self.page_dimensions;
        let w_f = if w == 0 { 1000.0 } else { w as f32 };
        let h_f = if h == 0 { 1000.0 } else { h as f32 };

        for line in &self.lines {
            let px_x = (line.bbox.top_left.x * w_f).round() as u32;
            let px_y = (line.bbox.top_left.y * h_f).round() as u32;

            let _ = writeln!(output, "[{px_y:04}, {px_x:04}] {}", line.text);
        }

        output
    }

    /// Confidence of the most doubtful span; `None` for a layout without text.
    #[must_use]
    pub fn weakest_confidence(&self) -> Option<f32> {
        self.lines
            .iter()
            .filter_map(TextLine::weakest_span)
            .map(SpatialSpan::known_confidence)
            .min_by(f32::total_cmp)
    }

    /// Total number of reconstructed lines in the layout.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Checks if the layout contains any text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Whether two spans of these heights, with their middles so far apart, stand in one row.
fn are_in_row(distance: f32, height: f32, other: f32) -> bool {
    distance.abs() <= height.max(other) * 0.65
}

/// Groups upright spans in reading order into horizontal lines.
fn cluster(spans: Vec<SpatialSpan>) -> Vec<Vec<SpatialSpan>> {
    let mut lines: Vec<Vec<SpatialSpan>> = Vec::new();
    for span in spans {
        let is_in_line = |line: &&mut Vec<SpatialSpan>| {
            line.first().is_some_and(|first| {
                let distance = span.bbox.centroid().y - first.bbox.centroid().y;
                are_in_row(distance, first.bbox.height(), span.bbox.height())
            })
        };
        match lines.iter_mut().find(is_in_line) {
            Some(line) => line.push(span),
            None => lines.push(vec![span]),
        }
    }
    lines
}

/// Takes out the spans that reach several rows of spans which are not half as high.
fn split_tall(spans: Vec<SpatialSpan>) -> (Vec<SpatialSpan>, Vec<SpatialSpan>) {
    let places = spans
        .iter()
        .map(|span| (span.bbox.centroid().y, span.bbox.height()));
    let places: Vec<_> = places.collect();
    let is_tall = |span: &SpatialSpan| {
        let (middle, height) = (span.bbox.centroid().y, span.bbox.height());
        let mut reached = places
            .iter()
            .filter(|(other, low)| 2.0 * low < height && are_in_row(other - middle, height, *low));
        let Some((first, mut highest)) = reached.next().copied() else {
            return false;
        };
        let (mut top, mut bottom) = (first, first);
        for (other, low) in reached {
            (top, bottom) = (top.min(*other), bottom.max(*other));
            highest = highest.max(*low);
        }
        !are_in_row(bottom - top, highest, highest)
    };
    spans.into_iter().partition(is_tall)
}

/// A line for each sideways span, with the height at which it is read. Spans side by side are the lines of one text: they
/// are read at the height of the highest one, from left to right.
fn sideways_lines(mut spans: Vec<SpatialSpan>) -> Vec<(f32, TextLine)> {
    spans.sort_by(|a, b| a.bbox.top_left.y.total_cmp(&b.bbox.top_left.y));
    let mut texts: Vec<Vec<SpatialSpan>> = Vec::new();
    for span in spans {
        let is_beside = |text: &&mut Vec<SpatialSpan>| {
            let first = &text[0].bbox;
            span.bbox.top_left.y < first.bottom_right.y
        };
        match texts.last_mut().filter(is_beside) {
            Some(text) => text.push(span),
            None => texts.push(vec![span]),
        }
    }
    let lines = texts.into_iter().flat_map(|mut text| {
        let top = text[0].bbox.top_left.y;
        text.sort_by(|a, b| a.bbox.top_left.x.total_cmp(&b.bbox.top_left.x));
        let lines = text
            .into_iter()
            .filter_map(|span| TextLine::from_spans(vec![span]));
        lines.map(move |line| (top, line))
    });
    lines.collect()
}
