//! Accuracy of the native engine against hand-checked transcripts.
//!
//! The tests that read pictures need the models, which are never downloaded silently, so they are ignored by
//! default. Run them with:
//!
//! ```sh
//! cargo run --release -p docula-cli -- ocr-models download
//! cargo test --release -p docula-ocr --features native-ocr --test native_accuracy -- --ignored --nocapture
//! ```

mod truth;

use docula_ocr::OcrEngine;
use docula_ocr::native::{ModelStore, NativeOcrEngine};
use rstest::rstest;
use std::sync::LazyLock;
use truth::{Score, edit_distance, picture, transcript, turn};

static ENGINE: LazyLock<NativeOcrEngine> = LazyLock::new(|| {
    let store = ModelStore::default_dir().expect("model directory");
    NativeOcrEngine::load(&store).unwrap_or_else(|error| panic!("{error}"))
});

fn report(name: &str, score: &Score) {
    println!(
        "{name}: CER {:.2} % ({} of {}), fields {} of {}",
        score.error_rate(),
        score.errors,
        score.characters,
        score.fields_read,
        score.fields
    );
    for mistake in &score.mistakes {
        println!("    {mistake}");
    }
}

/// Limits are the measured values plus a small margin for other processors.
#[rstest]
#[case::clean_photograph("receipt.png", "receipt", 1.5, 14)]
#[case::crumpled_and_tilted("receipt-v2.png", "receipt-v2", 3.5, 15)]
#[case::badly_damaged("receipt-v3.png", "receipt-v3", 23.0, 10)]
#[case::born_digital("invoice_example.png", "invoice_example", 1.0, 22)]
#[case::partly_handwritten("application.png", "application", 10.0, 12)]
#[case::spanish_accents("ocr/recibo-sintetico.png", "recibo-sintetico", 1.0, 37)]
#[ignore = "needs the OCR models"]
fn reads_the_fixtures(
    #[case] file: &str,
    #[case] name: &str,
    #[case] most_errors: f32,
    #[case] least_fields: usize,
) {
    let page = ENGINE.read(&picture(file)).expect("read");
    let score = Score::of(&page, &transcript(name));
    report(name, &score);
    assert!(
        score.error_rate() <= most_errors,
        "CER {}",
        score.error_rate()
    );
    assert!(
        score.fields_read >= least_fields,
        "fields {}",
        score.fields_read
    );
}

#[rstest]
#[ignore = "needs the OCR models"]
fn reads_tilted_pages(
    #[values(-20.0, -8.0, 8.0, 20.0)] degrees: f32,
    #[values(
        ("receipt.png", "receipt"),
        ("invoice_example.png", "invoice_example"),
        ("ocr/recibo-sintetico.png", "recibo-sintetico")
    )]
    fixture: (&str, &str),
) {
    let (image, rows) = turn(&picture(fixture.0), &transcript(fixture.1), degrees);
    let page = ENGINE.read(&image).expect("read");
    let score = Score::of(&page, &rows);
    report(&format!("{} turned {degrees}", fixture.1), &score);
    assert!(score.error_rate() <= 3.0, "CER {}", score.error_rate());
}

/// What sends a damaged field to a person: at the pipeline's triage threshold few wrong lines pass.
#[test]
#[ignore = "needs the OCR models"]
fn confidence_separates_wrong_lines_from_right_ones() {
    const THRESHOLD: f32 = 0.85;
    let lines: Vec<_> = [
        "receipt",
        "receipt-v2",
        "receipt-v3",
        "invoice_example",
        "application",
    ]
    .iter()
    .flat_map(|name| {
        let page = ENGINE.read(&picture(&format!("{name}.png"))).expect("read");
        Score::of(&page, &transcript(name)).lines
    })
    .collect();
    let count = |right: bool, passed: bool| {
        lines
            .iter()
            .filter(|(r, line)| *r == right && (line.confidence >= THRESHOLD) == passed)
            .count()
    };
    let (wrong_passed, wrong_stopped) = (count(false, true), count(false, false));
    let (right_passed, right_stopped) = (count(true, true), count(true, false));
    println!(
        "wrong: {wrong_passed} passed, {wrong_stopped} stopped; right: {right_passed} passed, {right_stopped} stopped"
    );
    for (right, line) in lines
        .iter()
        .filter(|(right, line)| !right && line.confidence >= THRESHOLD)
    {
        println!("    right={right} {:.3} {:?}", line.confidence, line.text);
    }
    assert!(wrong_passed * 5 <= wrong_passed + wrong_stopped);
    assert!(right_stopped * 4 <= right_passed + right_stopped);
}

/// These pictures hold hatching where a document has text. Whatever is read there must look doubtful.
#[rstest]
#[case("sample_receipt.png")]
#[case("sample_document.jpg")]
#[case("sample_qr_bill.png")]
#[ignore = "needs the OCR models"]
fn hatching_is_never_confident_text(#[case] file: &str) {
    let image = image::DynamicImage::ImageRgb8(picture(file)).to_rgba8();
    let spans = ENGINE.extract_spans(&image).expect("read");
    for span in &spans {
        assert!(
            span.confidence < 0.6,
            "{:?} at {}",
            span.text,
            span.confidence
        );
    }
}

#[rstest]
#[case("", "abc", 3)]
#[case("kitten", "sitting", 3)]
#[case("año", "ano", 1)]
fn counts_edits(#[case] a: &str, #[case] b: &str, #[case] expected: usize) {
    assert_eq!(edit_distance(a, b), expected);
}
