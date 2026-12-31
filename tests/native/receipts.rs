//! From pixels to line items: nothing here is given to the code but pictures.
//!
//! Needs the models (`docula ocr-models download`), so the tests are ignored by default.

use docula::domains::line_items::{ParsedReceipt, Reconciliation, UnparsedReason, parse_receipt};
use docula::ocr::{ModelStore, NativeOcrEngine, SpatialLayoutMap};
use docula::{DoculaPipeline, DocumentSource};
use docula_llm::MockLlmBackend;
use rstest::rstest;
use std::path::Path;
use std::sync::{Arc, LazyLock};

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

/// The network reads the cents of "$12" and a raised "25" as "$1225" or "$125", with a high score.
#[test]
#[ignore = "needs the OCR models"]
fn raised_cents_are_read_from_a_picture() {
    let receipt = receipt("two_sizes/raised-cents.png");
    let read: Vec<i64> = receipt.items.iter().map(|i| i.amount.value()).collect();
    assert_eq!(read, [35_000, 122_500, 49_900]);
    let total = receipt.total.as_ref().map(|total| total.amount.value());
    assert_eq!(total, Some(207_400));
    assert_eq!(receipt.reconcile(), Reconciliation::Balanced);
}

/// The network reads "4 12.50" with a smaller price as "412.50". Every row stays whole, but a quantity without a unit price
/// goes to a person. The shop name is the last line of a header, which the parser reports above rows that do not balance.
#[test]
#[ignore = "needs the OCR models"]
fn a_quantity_is_no_part_of_the_price_beside_it() {
    let receipt = receipt("two_sizes/quantities.png");
    assert_eq!(receipt.items, []);
    let rows: Vec<_> = receipt
        .unparsed
        .iter()
        .map(|row| (row.reason, row.printed.text.as_str()))
        .collect();
    let expected = [
        (UnparsedReason::NoAmount, "TIENDA LA ESQUINA"),
        (UnparsedReason::UnclearAmount, "Milk 2 12.50"),
        (UnparsedReason::UnclearAmount, "Table 4 12.50"),
        (UnparsedReason::UnclearAmount, "No. 3 1,250.00"),
    ];
    assert_eq!(rows, expected);
}

/// "7" and a raised "10" were read as "710", with a confidence of 1.00.
#[rstest]
#[case::bare("Agua", "7,10")]
#[case::currency_behind("Leche", "7,10 €")]
#[ignore = "needs the OCR models"]
fn raised_cents_without_a_currency_in_front_are_read_or_marked(
    #[case] name: &str,
    #[case] price: &str,
) {
    let picture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/two_sizes/without-dollars.png"
    );
    let image = image::open(picture).expect("fixture").to_rgb8();
    let spans = ENGINE.read(&image).expect("read").level_spans();
    let layout = SpatialLayoutMap::from_spans(spans, image.dimensions());
    let mut rows = layout.lines.iter();
    let row = rows.find(|line| line.text.starts_with(name)).expect("row");
    let is_marked = row.spans.iter().any(|span| span.confidence < 0.85);
    assert!(row.text.ends_with(price) || is_marked, "{row:?}");
}

/// "12" and a raised "46" are read as "1246" with a confidence of 1.00. The other rows show that cents are missing.
#[test]
#[ignore = "needs the OCR models"]
fn a_whole_amount_among_raised_cents_goes_to_a_person() {
    let picture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/two_sizes/old-style-figures.png"
    );
    let image = image::open(picture).expect("fixture").to_rgb8();
    let page = ENGINE.read(&image).expect("read");
    let certain = page.lines.iter().filter(|line| line.confidence >= 0.85);
    let certain: Vec<&str> = certain.map(|line| line.text.as_str()).collect();
    println!("{certain:?}");
    assert!(!certain.contains(&"1246"));
    assert!(
        certain.contains(&"4,35") && certain.contains(&"4,17"),
        "plain prices stay"
    );
}

/// The numbers of the header are no prices whose cents were lost.
#[test]
#[ignore = "needs the OCR models"]
fn a_folio_and_a_date_above_raised_cents_go_to_nobody() {
    let receipt = receipt("two_sizes/raised-cents-with-header.png");
    let read: Vec<i64> = receipt.items.iter().map(|i| i.amount.value()).collect();
    assert_eq!(read, [35_000, 122_500, 49_900]);
    let picture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/two_sizes/raised-cents-with-header.png"
    );
    let image = image::open(picture).expect("fixture").to_rgb8();
    let page = ENGINE.read(&image).expect("read");
    let texts: Vec<&str> = page.lines.iter().map(|line| line.text.as_str()).collect();
    assert!(
        texts.contains(&"004711") && texts.contains(&"24.12.2026"),
        "{texts:?}"
    );
    let doubtful = page.lines.iter().filter(|line| line.confidence < 0.85);
    let doubtful: Vec<&str> = doubtful.map(|line| line.text.as_str()).collect();
    assert_eq!(doubtful, [""; 0]);
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, schemars::JsonSchema)]
struct Doc {
    vendor: String,
}

impl docula::DocuValidate for Doc {
    fn validate_integrity(&self) -> Result<(), Vec<docula::ValidationError>> {
        Ok(())
    }
}

/// A picture through the whole pipeline, up to the review gate.
async fn extract(picture: &str) -> docula::ExtractionResult<Doc> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let store = ModelStore::default_dir().expect("model directory");
    let engine = NativeOcrEngine::load(&store).unwrap_or_else(|error| panic!("{error}"));
    let answer = MockLlmBackend::with_canned_response(r#"{"vendor":"Tienda"}"#);
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(engine))
        .with_llm_backend(Arc::new(answer))
        .build();
    let source = DocumentSource::ImagePath(fixtures.join(picture));
    let result = pipeline.process_document::<Doc>("doc", &source).await;
    let result = result.expect("extraction");
    println!("{}\n{:?}", result.formatted_text, result.triage_reasons);
    result
}

#[tokio::test]
#[ignore = "needs the OCR models"]
async fn raised_cents_in_a_picture_reach_the_model_as_amounts() {
    let result = extract("two_sizes/raised-cents.png").await;
    for amount in ["$3.50", "$12.25", "$4.99", "$20.74"] {
        assert!(
            result.formatted_text.contains(amount),
            "{}",
            result.formatted_text
        );
    }
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

/// The digits "1246" are on the paper, so the person has to read why they are in doubt.
#[tokio::test]
#[ignore = "needs the OCR models"]
async fn the_person_reads_that_cents_may_be_missing() {
    let result = extract("two_sizes/old-style-figures.png").await;
    assert!(result.routed_to_triage);
    let mut reasons = result.triage_reasons.iter();
    let reason = reasons.find(|reason| reason.starts_with(r#"Check "1246" on line"#));
    let cause = "other amounts on the page have small cents, which may be missing here or joined to the amount";
    assert!(
        reason.is_some_and(|reason| reason.ends_with(cause)),
        "{:?}",
        result.triage_reasons
    );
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
