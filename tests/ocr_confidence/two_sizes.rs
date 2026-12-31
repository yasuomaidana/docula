//! Amounts with small, raised cents reach the model as amounts, or the document goes to review.

use super::{NoOcrExpected, extract, scan};
use docula::domains::line_items::{Reconciliation, parse_receipt};
use docula::ocr::MockOcrEngine;
use docula::{BoundingBox, DocumentSource, SpatialSpan};
use docula_ingest::{DocumentRouter, PageRoute};
use rstest::rstest;

const ROWS: [&str; 4] = ["$3.50", "$12.25", "$4.99", "$20.74"];

fn fixture(file: &str) -> Vec<u8> {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two_sizes/");
    std::fs::read(format!("{directory}{file}")).expect("fixture")
}

/// The files are written by three programs. Each has "Original 77.10" on its side beside the rows.
#[rstest]
#[case::reportlab("reportlab.pdf")]
#[case::fpdf2("fpdf2.pdf")]
#[case::chrome("chrome.pdf")]
#[tokio::test]
async fn a_receipt_with_raised_cents_is_read(#[case] file: &str) {
    let source = DocumentSource::from_pdf_bytes(fixture(file));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    let text = &result.formatted_text;
    let lines: Vec<&str> = text
        .lines()
        .filter_map(|line| line.split_once("] "))
        .map(|l| l.1)
        .collect();
    let prices: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.split_once("    "))
        .map(|l| l.1)
        .collect();
    assert_eq!(prices, ROWS, "{text}");
    assert!(lines.contains(&"Original 77.10"), "{text}");
}

#[rstest]
#[case::reportlab("reportlab.pdf")]
#[case::fpdf2("fpdf2.pdf")]
#[case::chrome("chrome.pdf")]
fn its_items_make_the_total(#[case] file: &str) {
    let report = DocumentRouter::new()
        .route_pdf_bytes(&fixture(file))
        .expect("route");
    let Some(PageRoute::BornDigital { text_layer, .. }) = report.routes.into_iter().next() else {
        panic!("the page has a text layer");
    };
    let receipt = parse_receipt(&text_layer);
    let amounts: Vec<i64> = receipt
        .items
        .iter()
        .map(|item| item.amount.value())
        .collect();
    assert_eq!(amounts, [35_000, 122_500, 49_900]);
    let total = receipt.total.as_ref().map(|total| total.amount.value());
    assert_eq!(total, Some(207_400));
    // The amount on its side belongs to no row, and a person has to say what it is.
    assert_eq!(receipt.reconcile(), Reconciliation::Incomplete);
    let last = receipt.unparsed.last().map(|row| row.printed.text.as_str());
    assert_eq!(last, Some("Original 77.10"));
}

/// The price is a little smaller than the quantity one blank before it. "212.50" would look certain.
#[tokio::test]
async fn a_quantity_and_a_smaller_price_stay_two_numbers() {
    let source = DocumentSource::from_pdf_bytes(fixture("quantities.pdf"));
    let (_, result) = extract(&source, NoOcrExpected).await;
    let text = &result.formatted_text;
    for row in ["2 12.50", "4 12.50", "3 1,250.00"] {
        assert!(text.contains(row), "{text}");
    }
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

/// "Total", "7" and a small raised "49", without anything that shows a price.
#[rstest]
#[tokio::test]
async fn digits_in_two_sizes_that_may_not_be_a_price_go_to_review(scan: DocumentSource) {
    let span = |text: &str, x: f32, y: f32, size: f32| {
        let width = 0.55 * size * text.len() as f32;
        let bbox = BoundingBox::from_coords_clamped(x, y, x + width, y + 1.2 * size);
        SpatialSpan::with_clamped_confidence(text, bbox, 0, 0.97)
    };
    let spans = vec![
        span("Total", 0.1, 0.1, 0.03),
        span("7", 0.5, 0.1, 0.03),
        span("49", 0.5165, 0.1, 0.0165),
    ];
    let (_, result) = extract(&scan, MockOcrEngine::with_spans(spans)).await;
    assert_eq!(
        result.triage_reasons,
        [
            "Check \"7\" on line \"Total 7 49\": digits beside each other may be one amount or several numbers, and a \
          separator may be missing"
        ]
    );
    assert!(result.confidence < 1e-6);
}
