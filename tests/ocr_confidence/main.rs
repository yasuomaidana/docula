//! What the reviewer relies on: text that was read with doubt sends the document to a person, whatever the
//! model made of it. Every model answer here is valid.

#[path = "../common/mod.rs"]
mod common;
#[path = "../common/pdf.rs"]
mod pdf;

use common::{Doc, page, png};
use docula::ocr::{MockOcrEngine, OcrEngine, OcrError};
use docula::{BoundingBox, DoculaPipeline, DocumentSource, ExtractionResult, SpatialSpan};
use docula_llm::MockLlmBackend;
use image::{Rgba, RgbaImage};
use pdf::{Page, pdf};
use rstest::{fixture, rstest};
use std::sync::Arc;

/// Fails the test when a page is read although its text layer should be used.
struct NoOcrExpected;

impl OcrEngine for NoOcrExpected {
    fn extract_spans(&self, _image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        panic!("a page with a text layer must not go through OCR")
    }
}

/// A row of text at height `y`: its parts from left to right, with their confidences.
fn row(y: f32, parts: &[(&str, f32)]) -> Vec<SpatialSpan> {
    let place = |(i, (text, confidence)): (usize, &(&str, f32))| {
        let x = 0.05 + 0.3 * i as f32;
        let bbox = BoundingBox::from_coords_clamped(x, y, x + 0.2, y + 0.03);
        SpatialSpan::with_clamped_confidence(*text, bbox, 0, *confidence)
    };
    parts.iter().enumerate().map(place).collect()
}

#[fixture]
fn scan() -> DocumentSource {
    png(&RgbaImage::from_pixel(200, 300, Rgba([255; 4])))
}

async fn extract(
    source: &DocumentSource,
    ocr: impl OcrEngine + 'static,
) -> (DoculaPipeline, ExtractionResult<Doc>) {
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(ocr))
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response(
            r#"{"vendor":"Acme"}"#,
        )))
        .build();
    let result = pipeline
        .process_document::<Doc>("doc", source)
        .await
        .expect("extraction");
    assert!(result.outcome.is_strict(), "the answer itself is valid");
    (pipeline, result)
}

#[rstest]
#[tokio::test]
async fn a_doubtful_line_sends_a_valid_extraction_to_review(scan: DocumentSource) {
    let mut spans = row(0.1, &[("Acme", 0.99)]);
    spans.extend(row(0.5, &[("Total", 0.97), ("72.50", 0.30)]));
    let (pipeline, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;

    assert!(result.routed_to_triage);
    assert_eq!(
        result.triage_reasons,
        [r#"Low OCR confidence on line "Total 72.50": "72.50" read at 0.30, required 0.85"#]
    );
    assert!((result.confidence - 0.30).abs() < 1e-6);
    let item = pipeline.triage_queue().dequeue().expect("queued");
    assert_eq!(item.reasons, result.triage_reasons);
    assert!((item.confidence - 0.30).abs() < 1e-6);
}

#[rstest]
#[tokio::test]
async fn a_scan_read_with_confidence_passes(scan: DocumentSource) {
    let spans = row(0.1, &[("Acme", 0.99), ("72.50", 0.85)]);
    let (_, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    assert!((result.confidence - 0.85).abs() < 1e-6);
}

#[rstest]
#[tokio::test]
async fn the_most_doubtful_lines_come_first_and_the_list_stays_short(scan: DocumentSource) {
    let spans = (0..8)
        .flat_map(|i| row(0.1 * i as f32, &[("smudge", 0.8 - 0.1 * i as f32)]))
        .collect();
    let (_, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;
    assert_eq!(
        result.triage_reasons.len(),
        6,
        "{:?}",
        result.triage_reasons
    );
    assert!(result.triage_reasons[0].contains("0.10"));
    assert_eq!(
        result.triage_reasons[5],
        "Low OCR confidence on 3 more lines"
    );
}

#[rstest]
#[tokio::test]
async fn a_scan_without_any_text_goes_to_review(scan: DocumentSource) {
    let (_, result) = extract(&scan, MockOcrEngine::new()).await;
    assert!(result.routed_to_triage);
    assert_eq!(result.triage_reasons, ["No text was read from the page"]);
}

#[tokio::test]
async fn a_page_that_only_holds_a_decoded_code_passes() {
    let (_, result) = extract(&png(&page()), MockOcrEngine::new()).await;
    assert_eq!(result.optical_codes.len(), 1);
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

#[tokio::test]
async fn a_text_layer_is_not_marked_down() {
    let bytes = pdf(&[Page::Digital("Acme invoice, total 72.50")]);
    let source = DocumentSource::from_pdf_bytes(bytes);
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert!(result.formatted_text.contains("total 72.50"));
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    assert!((result.confidence - 0.95).abs() < 1e-6);
}

/// Only the first page is read, so a scan behind it must not be passed over in silence.
#[rstest]
#[case::digital_then_scanned(&[Page::Digital("Acme invoice, page one"), Page::Scanned], "Page 2 is a scan")]
#[case::scanned_twice(&[Page::Scanned, Page::Scanned], "Page 2 is a scan")]
#[case::many_scans(&[Page::Scanned, Page::Scanned, Page::Scanned], "2 pages are scans and were not read, the first is page 2")]
#[case::doubtful_scan_then_digital(&[Page::Scanned, Page::Digital("Terms and conditions")], "smudge")]
#[tokio::test]
async fn a_document_with_scanned_and_digital_pages(#[case] pages: &[Page], #[case] reason: &str) {
    let ocr = MockOcrEngine::with_spans(row(0.1, &[("smudge", 0.4)]));
    let (_, result) = extract(&DocumentSource::from_pdf_bytes(pdf(pages)), ocr).await;
    assert!(result.routed_to_triage);
    assert!(
        result.triage_reasons.iter().any(|r| r.contains(reason)),
        "{:?}",
        result.triage_reasons
    );
}
