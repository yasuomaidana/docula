//! From pixels to line items: nothing here is given to the code but pictures.
//!
//! Needs the models (`docula ocr-models download`), so the tests are ignored by default.

use docula::domains::line_items::{ParsedReceipt, Reconciliation, UnparsedReason, parse_receipt};
use docula::ocr::{ModelStore, NativeOcrEngine};
use rstest::rstest;
use std::path::Path;
use std::sync::LazyLock;

static ENGINE: LazyLock<NativeOcrEngine> = LazyLock::new(|| {
    let store = ModelStore::default_dir().expect("model directory");
    NativeOcrEngine::load(&store).unwrap_or_else(|error| panic!("{error}"))
});

fn receipt(file: &str) -> ParsedReceipt {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let image = image::open(fixtures.join(file)).expect("fixture").to_rgb8();
    let receipt = parse_receipt(&ENGINE.read(&image).expect("read").level_spans());
    let review = receipt.needs_review(0.85);
    println!("{file}: {:?}, needs review: {review}", receipt.reconcile());
    let stated = receipt.subtotal.iter().chain(&receipt.taxes);
    for row in stated.chain(&receipt.total).chain(&receipt.payments) {
        println!("    {:.2} {:?}", row.printed.confidence, row.printed.text);
    }
    for item in &receipt.items {
        println!("    {:.2} {:?}", item.printed.confidence, item.printed.text);
    }
    for row in &receipt.unparsed {
        println!("    {:?} {:?}", row.reason, row.printed.text);
    }
    receipt
}

/// Amounts in ten-thousandths.
#[rstest]
#[case::german("receipt.png", &[90_000, 50_000, 220_000, 185_000], 545_000)]
#[case::digital_invoice("invoice_example.png", &[1_000_000, 300_000, 150_000], 1_540_600)]
#[case::spanish("ocr/recibo-sintetico.png", &[550_000, 899_000, 540_000, 1_245_000, 1_314_000, 762_000], 6_159_600)]
#[ignore = "needs the OCR models"]
fn reads_items_and_total_from_a_picture(
    #[case] file: &str,
    #[case] amounts: &[i64],
    #[case] total: i64,
) {
    let receipt = receipt(file);
    let read: Vec<i64> = receipt
        .items
        .iter()
        .map(|item| item.amount.value())
        .collect();
    assert_eq!(read, amounts);
    assert_eq!(
        receipt.total.as_ref().map(|t| t.amount.value()),
        Some(total)
    );
    assert_eq!(receipt.reconcile(), Reconciliation::Balanced);
}

/// Names and prices are a part of a row apart on this paper and cannot be matched with certainty.
#[rstest]
#[case::crumpled("receipt-v2.png")]
#[case::badly_damaged("receipt-v3.png")]
#[ignore = "needs the OCR models"]
fn a_crumpled_receipt_goes_to_a_person(#[case] file: &str) {
    let receipt = receipt(file);
    assert_eq!(receipt.items, []);
    let slipped = |reason| receipt.unparsed.iter().any(|row| row.reason == reason);
    assert!(slipped(UnparsedReason::RowsSlipped));
    assert!(receipt.needs_review(0.0));
}
