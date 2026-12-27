//! Text recognition: a straightened strip goes through the PP-OCRv6 network, and CTC decoding turns the
//! per-step class scores into characters.

use super::geometry::Quad;
use super::inference_error;
use crate::error::OcrError;
use image::RgbImage;
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

/// Strip height the network expects.
const STRIP_HEIGHT: u32 = 48;
/// Shorter strips are padded on the right to this width, as in training.
const MIN_STRIP_WIDTH: u32 = 320;
/// Longest strip read in one pass.
const MAX_STRIP_WIDTH: u32 = 3200;

/// One decoded character.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Glyph {
    pub text: String,
    /// Class score of the character.
    pub score: f32,
    /// Position of its centre along the strip, from 0 to 1.
    pub at: f32,
}

/// Reads the character list of a PaddleOCR `inference.yml`. The order is the network's class order, after
/// the CTC blank and before the space.
pub(super) fn parse_alphabet(config: &str) -> Vec<String> {
    config
        .lines()
        .skip_while(|line| line.trim() != "character_dict:")
        .skip(1)
        .map_while(|line| line.trim_start_matches(' ').strip_prefix("- "))
        .map(unquote)
        .collect()
}

/// Undoes the YAML quoting of a one-line scalar.
fn unquote(scalar: &str) -> String {
    let inside = |quote: char| scalar.strip_prefix(quote)?.strip_suffix(quote);
    if let Some(text) = inside('\'') {
        text.replace("''", "'")
    } else if let Some(text) = inside('"') {
        text.replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        scalar.to_string()
    }
}

/// Reads the characters inside `quad`.
pub(super) fn read(
    model: &Model,
    alphabet: &[String],
    image: &RgbImage,
    quad: &Quad,
) -> Result<Vec<Glyph>, OcrError> {
    let ratio = quad.width() / quad.height().max(1.0);
    let width = ((STRIP_HEIGHT as f32 * ratio).ceil() as u32).clamp(8, MAX_STRIP_WIDTH);
    let strip = quad.crop(image, width, STRIP_HEIGHT);
    let padded = width.max(MIN_STRIP_WIDTH);
    let shape = [1, 3, STRIP_HEIGHT as usize, padded as usize];
    let input = NdTensor::<f32, 4>::from_fn(shape, |[_, c, y, x]| {
        if x as u32 >= width {
            return 0.0;
        }
        // BGR, scaled to -1..=1.
        f32::from(strip.get_pixel(x as u32, y as u32)[2 - c]) / 127.5 - 1.0
    });
    let output: NdTensor<f32, 3> = model
        .run_one(input.view().into(), None)
        .map_err(inference_error)?
        .try_into()
        .map_err(inference_error)?;
    decode(output.slice([0]), alphabet, padded as f32 / width as f32)
}

/// Greedy CTC decoding: the best class of each step, with repeats merged and blanks (class 0) dropped.
/// `stretch` is the width of the padded strip over the width of the text in it.
fn decode(
    scores: NdTensorView<f32, 2>,
    alphabet: &[String],
    stretch: f32,
) -> Result<Vec<Glyph>, OcrError> {
    let [steps, classes] = scores.shape();
    if classes != alphabet.len() + 2 {
        return Err(OcrError::RecognitionFailure(format!(
            "the model has {classes} classes but the alphabet has {} characters",
            alphabet.len()
        )));
    }
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut previous = 0;
    for step in 0..steps {
        let (class, score) = best_class(scores.slice([step]));
        if class != 0 && class != previous {
            glyphs.push(Glyph {
                text: alphabet
                    .get(class - 1)
                    .map_or_else(|| " ".to_string(), String::clone),
                score,
                at: ((step as f32 + 0.5) / steps as f32 * stretch).min(1.0),
            });
        } else if class != 0
            && let Some(glyph) = glyphs.last_mut()
        {
            glyph.score = glyph.score.max(score);
        }
        previous = class;
    }
    Ok(glyphs)
}

fn best_class(row: NdTensorView<f32, 1>) -> (usize, f32) {
    row.iter().copied().enumerate().fold(
        (0, f32::MIN),
        |best, next| {
            if next.1 > best.1 { next } else { best }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn alphabet_keeps_the_order_and_undoes_quoting() {
        let config = "PostProcess:\n  name: CTC\n  character_dict:\n  - '!'\n  - $\n  - ''''\n  - \"\\\\\"\n  - '\"'\n  - \u{3000}\n  - ñ\nNext: 1\n  - no\n";
        let expected = ["!", "$", "'", "\\", "\"", "\u{3000}", "ñ"];
        assert_eq!(parse_alphabet(config), expected);
        assert!(parse_alphabet("nothing: here").is_empty());
    }

    /// Scores where step `i` picks `classes[i].0` with score `classes[i].1`; alphabet "a", "b", then space.
    fn scores(classes: &[(usize, f32)]) -> NdTensor<f32, 2> {
        NdTensor::from_fn([classes.len(), 4], |[step, class]| {
            let (chosen, score) = classes[step];
            if class == chosen { score } else { 0.0 }
        })
    }

    #[rstest]
    #[case::repeats_merge(&[(1, 0.5), (1, 0.9), (2, 0.8)], "ab", 0.9)]
    #[case::blank_separates_repeats(&[(1, 0.7), (0, 1.0), (1, 0.6)], "aa", 0.7)]
    #[case::last_class_is_space(&[(1, 0.7), (3, 0.9), (2, 0.8)], "a b", 0.7)]
    fn decodes_ctc(#[case] steps: &[(usize, f32)], #[case] text: &str, #[case] first: f32) {
        let alphabet = ["a".to_string(), "b".to_string()];
        let glyphs = decode(scores(steps).view(), &alphabet, 1.0).expect("decode");
        let read: String = glyphs.iter().map(|g| g.text.as_str()).collect();
        assert_eq!((read.as_str(), glyphs[0].score), (text, first));
    }

    #[test]
    fn an_alphabet_of_another_model_is_an_error() {
        let result = decode(scores(&[(1, 1.0)]).view(), &["a".to_string()], 1.0);
        assert!(matches!(result, Err(OcrError::RecognitionFailure(_))));
    }
}
