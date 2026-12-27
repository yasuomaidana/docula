//! A photo of several documents: each one is read, and the result says what was left out.

use super::every_path::clear;
use super::{ANSWER, pipeline, png};
use crate::common::Doc;
use docula::DroppedRegions;
use docula::ocr::MockOcrEngine;
use image::{Rgba, RgbaImage, imageops};
use rstest::rstest;

/// Bright sheets `(x, y, width, height)` with lines of text on a dark table of 1000 x 1000 pixels.
fn photo(sheets: &[(i64, i64, u32, u32)]) -> RgbaImage {
    let mut photo = RgbaImage::from_pixel(1000, 1000, Rgba([30, 30, 35, 255]));
    for &(x, y, width, height) in sheets {
        let sheet = RgbaImage::from_fn(width, height, |x, y| {
            let is_ink = y % 20 < 5 && (width / 10..width - width / 10).contains(&x);
            Rgba(if is_ink {
                [40, 40, 40, 255]
            } else {
                [240, 240, 240, 255]
            })
        });
        imageops::replace(&mut photo, &sheet, x, y);
    }
    photo
}

#[rstest]
#[case::one_to_eight((600, 50, 110, 880))]
#[case::one_to_fifteen((600, 50, 60, 900))]
#[tokio::test]
async fn a_long_receipt_is_read_and_a_dropped_region_is_named(#[case] long: (i64, i64, u32, u32)) {
    let source = png(&photo(&[(100, 100, 300, 500), long, (800, 50, 60, 60)]));
    let batch = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]))
        .segment_and_extract_batch::<Doc>(&source, None)
        .await
        .expect("extraction");
    assert_eq!(batch.results.len(), 2);
    for (_, result) in &batch.results {
        assert_eq!(result.raw_json, ANSWER);
        assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    }
    let one_small = DroppedRegions {
        too_small: 1,
        largest: Some((60, 60)),
        ..Default::default()
    };
    assert_eq!(batch.dropped, one_small);
    assert_eq!(
        batch.dropped.reasons(),
        [
            "1 region was left out: it is too small",
            "the largest has 60 x 60 pixels"
        ]
    );
}
