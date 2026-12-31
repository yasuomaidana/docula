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
use image::{Rgba, RgbaImage};
use rstest::rstest;
use std::sync::LazyLock;
use truth::{Score, Verdict, edit_distance, picture, transcript, turn, whole_words};

static ENGINE: LazyLock<NativeOcrEngine> = LazyLock::new(|| {
    let store = ModelStore::default_dir().expect("model directory");
    NativeOcrEngine::load(&store).unwrap_or_else(|error| panic!("{error}"))
});

fn report(name: &str, score: &Score) {
    println!(
        "{name}: CER {:.2} % ({} of {}), fields {} of {}, {} characters read on unreadable rows",
        score.error_rate(),
        score.errors,
        score.characters,
        score.fields_read,
        score.fields,
        score.unjudged
    );
    for mistake in &score.mistakes {
        println!("    {mistake}");
    }
}

/// Fails when a score is outside its limits: highest CER in percent, fewest key fields.
fn check(name: &str, score: &Score, (most_errors, least_fields): (f32, usize)) {
    report(name, score);
    let (errors, fields) = (score.error_rate(), score.fields_read);
    assert!(errors <= most_errors, "CER {errors}, limit {most_errors}");
    assert!(
        fields >= least_fields,
        "fields {fields}, limit {least_fields}"
    );
}

/// The limits allow two or three characters more than CI measured on 2026-12-26 (run 52037497013), and no key
/// field less. The last number is the most text on rows that a person cannot read.
#[rstest]
#[case::clean_photograph("receipt.png", "receipt", (0.8, 14), 0)]
#[case::crumpled_and_tilted("receipt-v2.png", "receipt-v2", (2.1, 16), 0)]
#[case::badly_damaged("receipt-v3.png", "receipt-v3", (21.2, 11), 30)]
#[case::born_digital("invoice_example.png", "invoice_example", (0.7, 22), 12)]
#[case::partly_handwritten("application.png", "application", (7.8, 13), 0)]
#[case::spanish_accents("ocr/recibo-sintetico.png", "recibo-sintetico", (0.7, 37), 0)]
#[ignore = "needs the OCR models"]
fn reads_the_fixtures(
    #[case] file: &str,
    #[case] name: &str,
    #[case] limits: (f32, usize),
    #[case] most_unjudged: usize,
) {
    let page = ENGINE.read(&picture(file)).expect("read");
    let score = Score::of(&page, &transcript(name));
    check(name, &score, limits);
    assert!(
        score.unjudged <= most_unjudged,
        "{} characters on unreadable rows",
        score.unjudged
    );
}

/// A thin picture is not enlarged until its line is higher than any print on a page. These three gave no text at all.
#[rstest]
#[case::address(79, "Av. Benito Juárez 120, Col. Peñón")]
#[case::town(108, "Querétaro, Qro. C.P. 76000")]
#[case::tax_number(137, "RFC: XAXX010101000")]
#[ignore = "needs the OCR models"]
fn reads_a_picture_of_one_line(#[case] centre: u32, #[case] expected: &str) {
    let page = picture("ocr/recibo-sintetico.png");
    let line = image::imageops::crop_imm(&page, 0, centre - 14, page.width(), 28).to_image();
    let read = ENGINE.read(&line).expect("read");
    let texts: Vec<_> = read.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, [expected]);
}

/// Drawn lines in 20 and 24 points, cut out of a rendered page. Enlarged by 1.5 they gave no text, by 1.25 they are read.
#[rstest]
#[case::total("ocr/total-line.png", "Total EUR 9601.54")]
#[case::amount_due("ocr/amount-due-line.png", "Amount due: EUR 2971.85")]
#[ignore = "needs the OCR models"]
fn reads_one_line_in_large_letters(#[case] file: &str, #[case] expected: &str) {
    let read = ENGINE.read(&picture(file)).expect("read");
    let texts: Vec<_> = read.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, [expected]);
}

/// The limits for up to 20 degrees, then those for up to 40.
#[rstest]
#[ignore = "needs the OCR models"]
fn reads_tilted_pages(
    #[values(-40.0, -30.0, -20.0, -8.0, 8.0, 20.0, 30.0, 40.0)] degrees: f32,
    #[values(
        ("receipt.png", "receipt", [(2.3, 14), (3.3, 12)]),
        ("invoice_example.png", "invoice_example", [(0.7, 22), (0.9, 21)]),
        ("ocr/recibo-sintetico.png", "recibo-sintetico", [(0.9, 36), (0.9, 36)])
    )]
    fixture: (&str, &str, [(f32, usize); 2]),
) {
    let (file, name, [slight, strong]) = fixture;
    let (image, rows) = turn(&picture(file), &transcript(name), degrees);
    let page = ENGINE.read(&image).expect("read");
    let limits = if degrees.abs() <= 20.0 {
        slight
    } else {
        strong
    };
    check(
        &format!("{name} turned {degrees}"),
        &Score::of(&page, &rows),
        limits,
    );
}

/// What sends a damaged field to a person: at the threshold of the pipeline's review gate, which gets the
/// confidence of every line, few wrong lines pass.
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
    let count = |verdict: Verdict| {
        let (passed, stopped): (Vec<_>, Vec<_>) = lines
            .iter()
            .filter(|(v, _)| *v == verdict)
            .partition(|(_, line)| line.confidence >= THRESHOLD);
        println!(
            "{verdict:?}: {} passed, {} stopped",
            passed.len(),
            stopped.len()
        );
        if verdict != Verdict::Right {
            for (_, line) in &passed {
                println!("    {:.3} {:?}", line.confidence, line.text);
            }
        }
        (passed.len(), stopped.len())
    };
    let (_, right_stopped) = count(Verdict::Right);
    let (wrong_passed, _) = count(Verdict::Wrong);
    let (unjudged_passed, _) = count(Verdict::Unjudged);
    // CI measured 18, 3 and 0.
    assert!(right_stopped <= 21, "{right_stopped} right lines stopped");
    assert!(wrong_passed <= 4, "{wrong_passed} wrong lines passed");
    assert!(unjudged_passed <= 1, "{unjudged_passed} unreadable passed");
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

/// The detector takes a black bar for text and the recogniser finds no character in it.
#[test]
#[ignore = "needs the OCR models"]
fn a_region_without_a_character_is_not_passed_over() {
    let image = RgbaImage::from_fn(800, 800, |x, y| {
        let is_bar = (100..500).contains(&x) && (300..330).contains(&y);
        Rgba(if is_bar { [20, 20, 20, 255] } else { [255; 4] })
    });
    let page = ENGINE
        .read(&image::DynamicImage::ImageRgba8(image.clone()).to_rgb8())
        .expect("read");
    assert_eq!(page.lines, []);
    let spans = ENGINE.extract_spans(&image).expect("read");
    assert!(!spans.is_empty());
    for span in &spans {
        assert_eq!((span.text.as_str(), span.confidence), ("\u{FFFD}", 0.0));
        let y = span.bbox.centroid().y * 800.0;
        assert!((290.0..340.0).contains(&y), "at {y}");
    }
}

#[rstest]
#[case("", "abc", 3)]
#[case("kitten", "sitting", 3)]
#[case("año", "ano", 1)]
fn counts_edits(#[case] a: &str, #[case] b: &str, #[case] expected: usize) {
    assert_eq!(edit_distance(a, b), expected);
}

#[rstest]
#[case::whole_row("Total 12,50", &["Total 12,50"], &[true])]
#[case::two_columns("Total 12,50", &["Total", "12,50"], &[true, true])]
#[case::spacing("Croque Madam", &["CroqueMadam"], &[true])]
#[case::part_of_an_amount("Total 12,50", &["Total", "2,50"], &[true, false])]
#[case::part_of_a_word("Totals", &["Total"], &[false])]
#[case::lost_thousands("1 234,50", &["234,50"], &[false])]
#[case::lost_word_between("Total 1 234,50", &["Total", "234,50"], &[false, false])]
#[case::misread_neighbour("Total 12,50", &["Tota1", "12,50"], &[false, true])]
#[case::same_word_twice("1 1", &["1", "1"], &[true, true])]
#[case::text_from_nowhere("Total", &["Total", "x"], &[true, false])]
fn a_line_is_right_when_it_holds_whole_fields(
    #[case] row: &str,
    #[case] lines: &[&str],
    #[case] expected: &[bool],
) {
    assert_eq!(whole_words(row, lines), expected);
}
