//! Grouping OCR spans into the printed rows of a receipt.

use super::Printed;
use docula_core::SpatialSpan;

/// One word, with the span it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Word<'a> {
    pub text: &'a str,
    /// Index into the spans given to the parser.
    pub span: usize,
}

/// Spans at the same height, from left to right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row(pub Vec<usize>);

/// Two spans share a row when their centres are closer than this part of the smaller height.
const SAME_ROW: f32 = 0.5;

/// Groups the given spans of every page into rows, from top to bottom.
pub(super) fn group(spans: &[SpatialSpan], mut order: Vec<usize>) -> Vec<Row> {
    let center = |i: usize| spans[i].bbox.centroid();
    order.sort_by(|&a, &b| {
        let pages = spans[a].page_index.cmp(&spans[b].page_index);
        pages.then(center(a).y.total_cmp(&center(b).y))
    });
    let mut rows: Vec<Row> = Vec::new();
    for next in order {
        // The distance to the horizontally nearest member, so that a slightly curled row still holds together.
        let gap = |row: &Row| {
            let near = row
                .0
                .iter()
                .copied()
                .filter(|&i| spans[i].page_index == spans[next].page_index)
                .min_by(|&a, &b| {
                    let far = |i: usize| (center(i).x - center(next).x).abs();
                    far(a).total_cmp(&far(b))
                })?;
            let height = spans[near].bbox.height().min(spans[next].bbox.height());
            let gap = (center(near).y - center(next).y).abs();
            (gap <= height * SAME_ROW).then_some(gap)
        };
        let nearest = (0..rows.len())
            .filter_map(|i| Some((i, gap(&rows[i])?)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match nearest {
            Some((row, _)) => rows[row].0.push(next),
            None => rows.push(Row(vec![next])),
        }
    }
    for row in &mut rows {
        row.0.sort_by(|&a, &b| center(a).x.total_cmp(&center(b).x));
    }
    rows
}

impl Row {
    pub fn words<'a>(&self, spans: &'a [SpatialSpan]) -> Vec<Word<'a>> {
        self.0
            .iter()
            .flat_map(|&span| {
                let words = spans[span].text.split_whitespace();
                words.map(move |text| Word { text, span })
            })
            .collect()
    }

    /// What is reported of the row.
    pub fn printed(&self, spans: &[SpatialSpan]) -> Printed {
        Printed {
            text: self.text(spans),
            confidence: self.confidence(spans),
            doubt: self.0.iter().find_map(|&i| spans[i].known_doubt()),
            spans: self.0.clone(),
        }
    }

    fn text(&self, spans: &[SpatialSpan]) -> String {
        let texts: Vec<&str> = self.0.iter().map(|&i| spans[i].text.trim()).collect();
        texts.join(" ")
    }

    /// The least certain span of the row.
    fn confidence(&self, spans: &[SpatialSpan]) -> f32 {
        let scores = self.0.iter().map(|&i| spans[i].known_confidence());
        scores.fold(1.0, f32::min)
    }
}
