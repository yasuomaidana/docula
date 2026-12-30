//! OCR in native Rust: PP-OCRv6 small (Apache-2.0 weights) on the `rten` runtime.
//!
//! ```no_run
//! use docula_ocr::native::{ModelStore, NativeOcrEngine};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let store = ModelStore::default_dir()?;
//! store.download()?; // once; the only step that uses the network
//! let engine = NativeOcrEngine::load(&store)?;
//! let page = engine.read(&image::open("receipt.png")?.to_rgb8())?;
//! for line in &page.lines {
//!     println!("{:.2} {}", line.confidence, line.text);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Pages may be tilted by up to about 40 degrees; closer to 45, short words and single characters can be read
//! sideways. Pages lying on their side or upside down are not turned upright.
//!
//! The recogniser's alphabet has no `¡`: `¡Gracias!` comes back as `iGracias!`, with nothing in the confidence
//! to show it. It is returned as read.

mod detect;
mod geometry;
mod marks;
mod models;
mod page;
mod recognize;
mod sizes;
mod whole_amounts;

pub use geometry::{PixelPoint, Quad};
pub use models::{ALPHABET, DETECTOR, MODEL_DIR_VARIABLE, ModelFile, ModelStore, RECOGNIZER};
pub use page::{OcrLine, OcrPage, OcrWord};

use crate::engine::OcrEngine;
use crate::error::OcrError;
use detect::SideLimits;
use docula_core::{Doubt, SpatialSpan};
use image::{DynamicImage, Rgb, RgbImage, RgbaImage};
use recognize::Glyph;
use rten::Model;
use sizes::Sizes;

/// Regions this much taller than wide may hold a line on its side, so those readings are tried too.
const UPRIGHT_RATIO: f32 = 1.5;
/// Text read upside down has a lower mean score than this.
const CLEAR: f32 = 0.9;

fn inference_error(error: impl std::fmt::Display) -> OcrError {
    OcrError::InferenceFailure(error.to_string())
}

/// What was read in a region.
struct Reading {
    parts: Vec<(Vec<Glyph>, Quad)>,
    /// It has small cents, or digits of several sizes that cannot be told apart.
    has_small_cents: bool,
    /// Why the text cannot be trusted.
    doubt: Option<Doubt>,
}

/// Reads printed text, and handwriting with less success, in Latin and CJK scripts.
pub struct NativeOcrEngine {
    detector: Model,
    recognizer: Model,
    alphabet: Vec<String>,
    limits: SideLimits,
}

impl NativeOcrEngine {
    /// Loads the models from disk after checking their SHA-256. Never uses the network.
    ///
    /// # Errors
    /// [`OcrError::ModelNotFound`] when the models were not downloaded, [`OcrError::ModelCorrupt`] when a
    /// file is not the pinned one, [`OcrError::InferenceFailure`] when the runtime rejects a model.
    pub fn load(store: &ModelStore) -> Result<Self, OcrError> {
        let model = |file| Model::load(store.read(file)?).map_err(inference_error);
        let config = String::from_utf8_lossy(&store.read(&ALPHABET)?).into_owned();
        Ok(Self {
            detector: model(&DETECTOR)?,
            recognizer: model(&RECOGNIZER)?,
            alphabet: recognize::parse_alphabet(&config),
            limits: SideLimits {
                min_short: 736,
                max_long: 2560,
            },
        })
    }

    /// Longest image side used to find lines (2560 by default). Larger finds smaller print on big
    /// photographs and takes more time and memory. The text is always read from the original pixels.
    #[must_use]
    pub fn with_max_detection_side(mut self, pixels: u32) -> Self {
        self.limits.max_long = pixels.max(1);
        self
    }

    /// Reads the lines of an image. Doubtful lines are returned with their low confidence, not dropped. A region
    /// that looks like text but gives no visible character is left out here; `extract_spans` reports it.
    ///
    /// # Errors
    /// [`OcrError::EmptyImage`] for an image without pixels, [`OcrError::InferenceFailure`] when a network fails.
    pub fn read(&self, image: &RgbImage) -> Result<OcrPage, OcrError> {
        Ok(self.read_with_blanks(image)?.0)
    }

    /// The page, and the regions that look like text but gave no visible character.
    fn read_with_blanks(&self, image: &RgbImage) -> Result<(OcrPage, Vec<Quad>), OcrError> {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Err(OcrError::EmptyImage { width, height });
        }
        let (mut lines, mut blanks) = (Vec::new(), Vec::new());
        for quad in detect::detect(&self.detector, image, self.limits)? {
            let Reading {
                parts,
                has_small_cents,
                doubt,
            } = self.read_parts(image, quad)?;
            for (glyphs, quad) in parts {
                match OcrLine::from_glyphs(&glyphs, quad) {
                    Some(mut line) => {
                        if let Some(doubt) = doubt {
                            line.distrust(doubt);
                        }
                        lines.push((line, has_small_cents));
                    }
                    None => blanks.push(quad),
                }
            }
        }
        Ok((OcrPage::new(lines, (width, height)), blanks))
    }

    /// Reads a region. If digits of two sizes touch in it, each part is read on its own, because the network does not
    /// see that the "99" of "$1" and a raised "99" are cents. When that is not possible the line gets the score 0.
    fn read_parts(&self, image: &RgbImage, quad: Quad) -> Result<Reading, OcrError> {
        let (glyphs, quad) = self.read_region(image, quad)?;
        let mut parts = Vec::new();
        let mut is_cents = true;
        match sizes::measure(image, &quad, &glyphs) {
            Sizes::One => {
                return Ok(Reading {
                    parts: vec![(glyphs, quad)],
                    has_small_cents: false,
                    doubt: None,
                });
            }
            Sizes::Unclear => {}
            Sizes::Several {
                parts: quads,
                has_small_cents,
            } => {
                is_cents = has_small_cents;
                for part in quads {
                    let read = recognize::read(&self.recognizer, &self.alphabet, image, &part)?;
                    parts.push((read, part));
                }
            }
        }
        if !parts.is_empty() && holds_all(&parts, &glyphs) {
            return Ok(Reading {
                parts,
                has_small_cents: is_cents,
                doubt: None,
            });
        }
        Ok(Reading {
            parts: vec![(glyphs, quad)],
            has_small_cents: true,
            doubt: Some(if is_cents {
                Doubt::SmallCents
            } else {
                Doubt::SplitAmount
            }),
        })
    }

    fn read_region(&self, image: &RgbImage, quad: Quad) -> Result<(Vec<Glyph>, Quad), OcrError> {
        let read = |quad: &Quad| recognize::read(&self.recognizer, &self.alphabet, image, quad);
        let glyphs = read(&quad)?;
        if quad.height() <= UPRIGHT_RATIO * quad.width() {
            return Ok((glyphs, quad));
        }
        // A tall region is a narrow character, or a line on its side: usually one that runs upwards, so that
        // is tried first. If the region leans the other way, or that gives no clear text, it can also be a line that goes
        // down, so that is tried too.
        let mut best = (glyphs, quad);
        for turned in [quad.turned(), quad.turned_down()] {
            let is_down = turned == quad.turned_down();
            if is_down && quad.slope() >= 0.0 && page::mean(&best.0) >= CLEAR {
                break;
            }
            let other = read(&turned)?;
            if is_better_on_its_side(&other, &best.0) {
                best = (other, turned);
            }
        }
        Ok(best)
    }
}

/// Whether every part gave text and nothing is missing that was read of the whole line.
fn holds_all(parts: &[(Vec<Glyph>, Quad)], line: &[Glyph]) -> bool {
    let printed = |glyph: &&Glyph| !glyph.text.trim().is_empty();
    let mut read = parts.iter().flat_map(|(glyphs, _)| glyphs).filter(printed);
    let is_whole = line
        .iter()
        .filter(printed)
        .all(|glyph| read.any(|other| other.text == upright_digit(&glyph.text)));
    is_whole
        && parts
            .iter()
            .all(|(glyphs, _)| glyphs.iter().any(|glyph| printed(&glyph)))
}

/// "2" for "²": the network can read a small raised digit either way.
fn upright_digit(text: &str) -> &str {
    match text {
        "¹" => "1",
        "²" => "2",
        "³" => "3",
        _ => text,
    }
}

/// Whether a tall region holds a line on its side rather than what was read so far. A single character says
/// nothing: an upright "1" also looks like some character when it is turned.
fn is_better_on_its_side(turned: &[Glyph], best: &[Glyph]) -> bool {
    turned.len() > 1 && page::mean(turned) > page::mean(best)
}

/// Puts an image with transparency on white, as paper would show it.
fn on_white(image: &RgbaImage) -> RgbImage {
    if image.pixels().all(|pixel| pixel[3] == u8::MAX) {
        return DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    }
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image.get_pixel(x, y).0.map(u16::from);
        Rgb([r, g, b].map(|channel| ((channel * a + 255 * (255 - a)) / 255) as u8))
    })
}

impl OcrEngine for NativeOcrEngine {
    /// One span per line; see [`OcrPage`] for words, corners and levelled spans. A region that looks like text but
    /// gave no visible character is a span with the text U+FFFD and confidence 0, so that a person looks at it.
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        let (page, blanks) = self.read_with_blanks(&on_white(image))?;
        Ok([page.spans(), page.unreadable_spans(&blanks)].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use rstest::rstest;

    #[rstest]
    #[case::opaque([10, 20, 30, 255], [10, 20, 30])]
    #[case::clear([0, 0, 0, 0], [255, 255, 255])]
    #[case::half([0, 0, 0, 128], [127, 127, 127])]
    fn transparency_shows_white_paper(#[case] pixel: [u8; 4], #[case] expected: [u8; 3]) {
        let image = RgbaImage::from_pixel(2, 2, Rgba(pixel));
        assert_eq!(on_white(&image).get_pixel(1, 1).0, expected);
    }

    #[rstest]
    #[case::line_on_its_side(&[0.9, 0.9], &[0.4], true)]
    #[case::upright_line(&[0.4, 0.5], &[0.9], false)]
    #[case::upright_digit(&[0.9], &[0.8], false)]
    #[case::nothing_upright(&[0.9, 0.9], &[], true)]
    fn a_tall_region_is_turned_for_a_line_only(
        #[case] turned: &[f32],
        #[case] upright: &[f32],
        #[case] expected: bool,
    ) {
        let glyphs = |scores: &[f32]| -> Vec<Glyph> {
            let glyph = |score: &f32| Glyph {
                text: "1".to_string(),
                score: *score,
                at: 0.5,
            };
            scores.iter().map(glyph).collect()
        };
        assert_eq!(
            is_better_on_its_side(&glyphs(turned), &glyphs(upright)),
            expected
        );
    }

    #[test]
    fn missing_models_are_an_error_that_says_what_to_do() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = NativeOcrEngine::load(&ModelStore::new(dir.path()))
            .err()
            .expect("no models");
        assert!(matches!(error, OcrError::ModelNotFound { .. }));
        assert!(
            error.to_string().contains("docula ocr-models download"),
            "{error}"
        );
    }
}
