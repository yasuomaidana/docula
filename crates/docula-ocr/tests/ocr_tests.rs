#![cfg(feature = "region-detector")]

use docula_core::{BoundingBox, SpatialSpan};
use docula_ocr::{DbNetDetector, MockOcrEngine, OcrEngine, OcrError, UnconfiguredOcrEngine};
use image::{Rgba, RgbaImage};
use rstest::{fixture, rstest};

/// Helper to render simulated text lines as high-contrast dark strokes on white background.
#[fixture]
fn create_simulated_receipt_image(
    #[default(600)] width: u32,
    #[default(400)] height: u32,
) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));
    let black = Rgba([10, 10, 10, 255]);

    // Draw simulated line 1: "Invoice Number: INV-987654" at y=50..65
    for x in (50..350).step_by(8) {
        for y in 50..=65 {
            img.put_pixel(x, y, black);
            img.put_pixel(x + 1, y, black);
        }
    }

    // Draw simulated line 2: "Total: $1,250.00" at y=100..115
    for x in (50..250).step_by(8) {
        for y in 100..=115 {
            img.put_pixel(x, y, black);
            img.put_pixel(x + 1, y, black);
        }
    }

    img
}

#[test]
fn an_unconfigured_engine_fails_instead_of_inventing_text() {
    let error = UnconfiguredOcrEngine
        .extract_spans(&RgbaImage::new(10, 10))
        .unwrap_err();
    assert!(matches!(error, OcrError::NotConfigured));
}

#[test]
fn test_mock_ocr_engine_polymorphism() {
    let bbox = BoundingBox::from_coords_clamped(0.1, 0.1, 0.5, 0.2);
    let span = SpatialSpan::new("Subtotal: $89.00".to_string(), bbox, 0, 0.99).expect("valid span");

    let mock = MockOcrEngine::with_spans(vec![span.clone()]);
    let engine: Box<dyn OcrEngine> = Box::new(mock);

    let img = RgbaImage::new(100, 100);
    let extracted = engine.extract_spans(&img).expect("mock extraction");

    assert_eq!(extracted.len(), 1);
    assert_eq!(extracted[0].text, "Subtotal: $89.00");
    assert_eq!(extracted[0].confidence, 0.99);
}

#[rstest]
fn test_dbnet_detector_unclip_and_sorting(
    #[from(create_simulated_receipt_image)]
    #[with(500, 300)]
    img: RgbaImage,
) {
    let detector = DbNetDetector::new(0.2, 1.6);

    let boxes = detector.detect(&img).expect("detect boxes");
    assert!(!boxes.is_empty(), "should detect connected text components");

    // Assert that boxes are sorted top to bottom
    for i in 1..boxes.len() {
        assert!(
            boxes[i].bbox.top_left.y >= boxes[i - 1].bbox.top_left.y - 0.05,
            "boxes must be sorted vertically"
        );
    }
}
