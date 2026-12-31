//! What the engine read on a page.

use super::geometry::Quad;
use super::recognize::Glyph;
use super::whole_amounts;
use docula_core::{BoundingBox, Doubt, SpatialSpan};

/// Lines whose tilt is averaged around a line when a page is levelled.
const TILT_NEIGHBOURS: usize = 7;
/// Regions without a character count from this many pixels on, in both directions. On the fixtures, also shrunk to a
/// sixth, blurred and faded, the smallest region that gave a character had 2.6 x 3.6 pixels.
const MIN_UNREADABLE_SIDE: f32 = 2.0;

/// A word of a line.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrWord {
    pub text: String,
    /// Score of the least certain character.
    pub confidence: f32,
    /// Corners in image pixels, estimated from the character positions.
    pub quad: Quad,
}

/// A line of text, or the part of a line up to a wide gap (a table cell, a price column).
#[derive(Clone, Debug, PartialEq)]
pub struct OcrLine {
    pub text: String,
    /// Score of the least certain character, from 0 to 1. One doubtful digit makes a whole amount doubtful,
    /// and an average over the line would hide it.
    pub confidence: f32,
    /// Mean score of the characters, the usual PP-OCR line score.
    pub mean_confidence: f32,
    /// Why the scores were set to 0.
    pub doubt: Option<Doubt>,
    /// Corners in image pixels.
    pub quad: Quad,
    pub words: Vec<OcrWord>,
}

impl OcrLine {
    /// Builds a line from decoded characters; `None` when they hold no visible text.
    pub(super) fn from_glyphs(glyphs: &[Glyph], quad: Quad) -> Option<Self> {
        let words: Vec<OcrWord> = glyphs
            .split(|glyph| glyph.text.trim().is_empty())
            .filter(|word| !word.is_empty())
            .map(|word| {
                // Half a character on each side of the outermost centres.
                let half = 0.5 / glyphs.len() as f32;
                let from = (word[0].at - half).max(0.0);
                let to = (word[word.len() - 1].at + half).min(1.0);
                OcrWord {
                    text: word.iter().map(|glyph| glyph.text.as_str()).collect(),
                    confidence: weakest(word),
                    quad: quad.slice(from, to),
                }
            })
            .collect();
        if words.is_empty() {
            return None;
        }
        let text: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        let has_no_score = glyphs.iter().any(|glyph| glyph.score.is_nan());
        Some(Self {
            text: text.join(" "),
            confidence: weakest(glyphs),
            mean_confidence: mean(glyphs),
            doubt: has_no_score.then_some(Doubt::NoConfidence),
            quad,
            words,
        })
    }

    /// Sets every score to 0, so that a person looks at the line. An earlier cause stays.
    pub(super) fn distrust(&mut self, doubt: Doubt) {
        self.doubt.get_or_insert(doubt);
        self.confidence = 0.0;
        self.mean_confidence = 0.0;
        for word in &mut self.words {
            word.confidence = 0.0;
        }
    }
}

/// The lowest score. NaN counts as 0.0; `f32::min` alone would skip it.
fn weakest(glyphs: &[Glyph]) -> f32 {
    let scores = glyphs.iter().map(|glyph| glyph.score);
    scores
        .map(|score| if score.is_nan() { 0.0 } else { score })
        .fold(1.0, f32::min)
}

pub(super) fn mean(glyphs: &[Glyph]) -> f32 {
    if glyphs.is_empty() {
        return 0.0;
    }
    glyphs.iter().map(|glyph| glyph.score).sum::<f32>() / glyphs.len() as f32
}

/// The text of one image.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrPage {
    /// Lines from top to bottom, then left to right, by their centres.
    pub lines: Vec<OcrLine>,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
}

impl OcrPage {
    /// The page with these lines. Each comes with whether it has small cents, or may have some. If others do, an
    /// amount without cents gets confidence 0.
    pub(super) fn new(mut lines: Vec<(OcrLine, bool)>, (width, height): (u32, u32)) -> Self {
        lines.sort_by(|(a, _), (b, _)| {
            let ((ax, ay), (bx, by)) = (a.quad.center(), b.quad.center());
            ay.total_cmp(&by).then(ax.total_cmp(&bx))
        });
        let (lines, has_small_cents): (Vec<_>, Vec<_>) = lines.into_iter().unzip();
        let mut page = Self {
            lines,
            width,
            height,
        };
        for line in whole_amounts::doubtful(&page, &has_small_cents) {
            page.lines[line].distrust(Doubt::CentsElsewhere);
        }
        page
    }

    /// One span per line, with its box in the image.
    #[must_use]
    pub fn spans(&self) -> Vec<SpatialSpan> {
        let span = |line: &OcrLine| self.span(&line.text, line.confidence, line.doubt, &line.quad);
        self.lines.iter().map(span).collect()
    }

    /// A span with the text U+FFFD and confidence 0 for every region that gave no visible character, except specks.
    pub(super) fn unreadable_spans(&self, regions: &[Quad]) -> Vec<SpatialSpan> {
        regions
            .iter()
            .filter(|quad| quad.width().min(quad.height()) >= MIN_UNREADABLE_SIDE)
            .map(|quad| self.span("\u{FFFD}", 0.0, Some(Doubt::UnreadableRegion), quad))
            .collect()
    }

    /// One span per word, with its box in the image.
    #[must_use]
    pub fn word_spans(&self) -> Vec<SpatialSpan> {
        self.lines
            .iter()
            .flat_map(|line| line.words.iter().map(move |word| (line, word)))
            .map(|(line, word)| {
                // The cause can lie in another word.
                let doubt = line.doubt.filter(|_| word.confidence == 0.0);
                self.span(&word.text, word.confidence, doubt, &word.quad)
            })
            .collect()
    }

    /// One span per line, with the tilt of the page taken out, for code that groups spans into rows by height.
    ///
    /// On a tilted photograph the price of an item can sit level with the name of the next one. Each line is
    /// moved along the tilt of the lines around it, as if the page had been turned level around its vertical
    /// middle axis. The boxes no longer point at the pixels of the image; use [`OcrPage::spans`] for those,
    /// which come in the same order.
    ///
    /// The box of text on its side stays higher than wide, and such text says nothing about the tilt.
    ///
    /// Crumpled or curled paper can still leave a column up to a row off, because its rows do not follow the
    /// tilt of the text.
    #[must_use]
    pub fn level_spans(&self) -> Vec<SpatialSpan> {
        let (width, height) = (self.width as f32, self.height as f32);
        self.lines
            .iter()
            .map(|line| {
                let (x, y) = line.quad.center();
                let level = y - self.tilt_around(line) * (x - width / 2.0);
                let (mut half_w, mut half_h) = (line.quad.width() / 2.0, line.quad.height() / 2.0);
                if line.quad.is_sideways() {
                    std::mem::swap(&mut half_w, &mut half_h);
                }
                let bbox = BoundingBox::from_coords_clamped(
                    (x - half_w) / width,
                    (level - half_h) / height,
                    (x + half_w) / width,
                    (level + half_h) / height,
                );
                SpatialSpan {
                    doubt: line.doubt,
                    ..SpatialSpan::with_clamped_confidence(&line.text, bbox, 0, line.confidence)
                }
            })
            .collect()
    }

    /// Median slope of the lines nearest in height, weighted by their length: a long line shows the tilt
    /// better than a two-digit number.
    fn tilt_around(&self, line: &OcrLine) -> f32 {
        let y = line.quad.center().1;
        let quads = self.lines.iter().map(|other| &other.quad);
        let mut near: Vec<&Quad> = quads.filter(|quad| !quad.is_sideways()).collect();
        near.sort_by(|a, b| {
            (a.center().1 - y)
                .abs()
                .total_cmp(&(b.center().1 - y).abs())
        });
        near.truncate(TILT_NEIGHBOURS);
        near.sort_by(|a, b| a.slope().total_cmp(&b.slope()));
        let half = near.iter().map(|quad| quad.width()).sum::<f32>() / 2.0;
        let mut covered = 0.0;
        near.iter()
            .find(|quad| {
                covered += quad.width();
                covered >= half
            })
            .map_or(0.0, |quad| quad.slope())
    }

    fn span(&self, text: &str, confidence: f32, doubt: Option<Doubt>, quad: &Quad) -> SpatialSpan {
        let bbox = quad.bounding_box(self.width, self.height);
        SpatialSpan {
            doubt,
            ..SpatialSpan::with_clamped_confidence(text, bbox, 0, confidence)
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn glyphs(text: &str, scores: &[f32]) -> Vec<Glyph> {
        let count = text.chars().count() as f32;
        text.chars()
            .zip(scores)
            .enumerate()
            .map(|(i, (c, score))| Glyph {
                text: c.to_string(),
                score: *score,
                at: (i as f32 + 0.5) / count,
            })
            .collect()
    }

    #[test]
    fn a_character_without_a_score_makes_the_line_doubtful() {
        let quad = Quad([(0.0, 0.0), (100.0, 0.0), (100.0, 10.0), (0.0, 10.0)]);
        let line = OcrLine::from_glyphs(&glyphs("a 7.5", &[0.9, 0.9, 0.9, f32::NAN, 0.8]), quad);
        let line = line.expect("text");
        assert_eq!(
            (line.confidence, line.doubt),
            (0.0, Some(Doubt::NoConfidence))
        );
        let page = OcrPage::new(vec![(line, false)], (100, 100));
        let words = page.word_spans();
        assert_eq!((words[0].confidence, words[0].doubt), (0.9, None));
        assert_eq!(
            (words[1].confidence, words[1].doubt),
            (0.0, Some(Doubt::NoConfidence))
        );
    }

    /// A line of text `width` wide centred at `(x, y)`, on a page tilted by `slope`.
    pub(in crate::native) fn line(text: &str, x: f32, y: f32, width: f32, slope: f32) -> OcrLine {
        let (dx, dy) = (width / 2.0, width / 2.0 * slope);
        let quad = Quad([
            (x - dx, y - dy - 8.0),
            (x + dx, y + dy - 8.0),
            (x + dx, y + dy + 8.0),
            (x - dx, y - dy + 8.0),
        ]);
        OcrLine::from_glyphs(&glyphs(text, &vec![0.9; text.len()]), quad).expect("text")
    }

    #[test]
    fn levelling_leaves_text_on_its_side_upright_in_its_box() {
        let side = line("Original", 350.0, 200.0, 120.0, 0.0);
        // Read upwards: 16 pixels wide and 120 high.
        let corners = Quad([
            (342.0, 140.0),
            (358.0, 140.0),
            (358.0, 260.0),
            (342.0, 260.0),
        ]);
        let quad = corners.turned();
        let side = OcrLine { quad, ..side };
        let page = OcrPage::new(
            vec![(line("milk", 50.0, 200.0, 40.0, 0.0), false), (side, false)],
            (400, 400),
        );
        let spans = page.level_spans();
        let of_side = spans.iter().find(|span| span.text == "Original");
        let bbox = of_side.expect("span").bbox;
        assert!((bbox.width() * 400.0 - 16.0).abs() < 0.1);
        assert!((bbox.height() * 400.0 - 120.0).abs() < 0.1);
        assert!((bbox.centroid().y * 400.0 - 200.0).abs() < 0.1);
    }

    #[test]
    fn a_region_without_a_character_is_kept_unless_it_is_a_speck() {
        let region = |width: f32, height: f32| {
            Quad([
                (20.0, 40.0),
                (20.0 + width, 40.0),
                (20.0 + width, 40.0 + height),
                (20.0, 40.0 + height),
            ])
        };
        let page = OcrPage::new(Vec::new(), (100, 100));
        let regions = [region(1.0, 1.0), region(30.0, 1.0), region(3.0, 4.0)];
        let spans = page.unreadable_spans(&regions);
        assert_eq!(spans.len(), 1);
        assert_eq!(
            (spans[0].text.as_str(), spans[0].confidence, spans[0].doubt),
            ("\u{FFFD}", 0.0, Some(Doubt::UnreadableRegion))
        );
        assert!((spans[0].bbox.top_left.y - 0.4).abs() < 1e-6);
        assert!(page.spans().is_empty());
    }

    #[test]
    fn a_line_is_as_certain_as_its_weakest_character() {
        let quad = Quad([(0.0, 0.0), (100.0, 0.0), (100.0, 10.0), (0.0, 10.0)]);
        let read = OcrLine::from_glyphs(&glyphs("ab 7", &[1.0, 0.9, 1.0, 0.5]), quad);
        let line = read.expect("text");
        assert_eq!((line.text.as_str(), line.confidence), ("ab 7", 0.5));
        assert!((line.mean_confidence - 0.85).abs() < 1e-6);
        assert_eq!(
            (line.words[0].text.as_str(), line.words[0].confidence),
            ("ab", 0.9)
        );
        assert!((line.words[0].quad.0[1].0 - 50.0).abs() < 1e-3);
        assert!((line.words[1].quad.0[0].0 - 75.0).abs() < 1e-3);
        assert_eq!(OcrLine::from_glyphs(&glyphs("  ", &[1.0, 1.0]), quad), None);
    }

    #[test]
    fn levelling_puts_a_price_back_on_the_row_of_its_item() {
        // Rows are 20 pixels apart, but over 300 pixels the page rises by 60.
        let slope = -0.2;
        let row = |name: &str, price: &str, y: f32| {
            [
                line(name, 50.0, y, 90.0, slope),
                line(price, 350.0, y + 300.0 * slope, 40.0, slope),
            ]
        };
        let lines = [
            row("milk", "1.00", 100.0),
            row("eggs", "2.00", 120.0),
            row("rice", "3.00", 140.0),
        ];
        let page = OcrPage::new(
            lines
                .into_iter()
                .flatten()
                .map(|line| (line, false))
                .collect(),
            (400, 400),
        );
        let y_of = |spans: &[SpatialSpan], text: &str| {
            let span = spans.iter().find(|s| s.text == text).expect("span");
            span.bbox.centroid().y * 400.0
        };
        let level = page.level_spans();
        for (name, price) in [("milk", "1.00"), ("eggs", "2.00"), ("rice", "3.00")] {
            assert!((y_of(&level, name) - y_of(&level, price)).abs() < 1.0);
            assert!((y_of(&page.spans(), name) - y_of(&page.spans(), price)).abs() > 50.0);
        }
        assert_eq!(page.word_spans().len(), 6);
    }
}
