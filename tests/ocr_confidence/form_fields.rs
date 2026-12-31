//! Values of form fields reach the result, or a person hears of them, also on a page that OCR reads.

use super::every_path::{Entry, clear, reasons};
use super::pdf_fixture::{HELVETICA, form, pdf_with_page, picture};
use super::{ANSWER, Doc, ExtractionResult, NoOcrExpected, extract, pipeline, row, scan};
use docula::ocr::{MockOcrEngine, OcrEngine, OcrError};
use docula::{DoculaPipeline, DocumentSource, SpatialSpan};
use image::RgbaImage;
use rstest::rstest;

const TEXT: &str = "BT /F1 12 Tf 72 700 Td (Acme invoice) Tj ET";
const SCAN: &str = "q 595 0 0 842 0 0 cm /X Do Q";

/// A page with a field on it. Object 6 is an appearance of the size of the page that shows `shown` in the middle.
fn page(content: &str, field: &str, shown: &str) -> Vec<u8> {
    let fonts = format!("/Font << /F1 {HELVETICA} >>");
    let page = format!(
        "/MediaBox [0 0 595 842] /Annots [5 0 R] /Resources << {fonts} /XObject << /X 7 0 R >> >>"
    );
    let field =
        format!("<< /Type /Annot /Subtype /Widget /FT /Tx /F 4 /Rect [0 0 595 842] {field} >>");
    let shown = form(&format!("/Resources << {fonts} >>"), shown);
    pdf_with_page(&page, content, &[field, shown, picture("")])
}

#[rstest]
#[case::same("/V (72.50) /AP << /N 6 0 R >>", &[])]
#[case::no_appearance("/V (72.50)", &[])]
#[case::other_value(
    "/V (99.90) /AP << /N 6 0 R >>",
    &["Check \"72.50\" on line \"72.50\": the value in the form field or note and what the page shows differ, or could not be compared"]
)]
#[tokio::test]
async fn the_value_of_a_digital_page_is_read_or_goes_to_review(
    #[case] field: &str,
    #[case] reasons: &[&str],
) {
    let shown = "BT /F1 12 Tf 300 400 Td (72.50) Tj ET";
    let source = DocumentSource::from_pdf_bytes(page(TEXT, field, shown));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert!(result.formatted_text.contains("72.50"), "{result:?}");
    assert_eq!(result.triage_reasons, reasons);
}

/// The text is clear and still on the page. The reason names it with its line.
#[tokio::test]
async fn text_that_somebody_struck_out_goes_to_review_and_is_named() {
    let content = format!("{TEXT} BT /F1 12 Tf 72 600 Td (Total 72.50) Tj ET");
    let bytes = page(&content, "/Rect [72 595 140 612] /Subtype /StrikeOut", "");
    let (_, result) = extract(&DocumentSource::from_pdf_bytes(bytes), NoOcrExpected).await;
    let [reason] = &result.triage_reasons[..] else {
        panic!("one reason: {result:?}");
    };
    assert!(reason.contains("Total 72.50"), "{reason}");
    assert!(
        reason.ends_with("somebody struck out the text there or wants it removed"),
        "{reason}"
    );
}

/// The scan of a form: its picture lacks the value of a field without an appearance.
#[tokio::test]
async fn a_value_that_the_picture_of_a_scan_lacks_goes_to_review() {
    let source = DocumentSource::from_pdf_bytes(page(SCAN, "/V (72.50)", ""));
    let ocr = MockOcrEngine::with_spans(row(0.1, &[("Acme invoice", 0.99)]));
    let (_, result) = extract(&source, ocr).await;
    assert!(result.formatted_text.contains("Acme invoice"));
    assert!(result.formatted_text.contains("72.50"));
    assert_eq!(
        result.triage_reasons,
        [
            r#"Check "72.50" on line "72.50": the form field or note is not in the picture of the page that was read"#
        ]
    );
}

/// The address stands beside three printed lines, in a field as high as they are. Only what is at the same height comes
/// into one line.
#[tokio::test]
async fn a_value_in_a_high_field_does_not_join_the_lines_beside_it() {
    let lines = "BT /F1 12 Tf 72 700 Td (Acme invoice) Tj 0 -40 Td (Deliver to:) Tj 0 -40 Td (Total 72.50) Tj ET";
    let field = "/Ff 4096 /V (Ann Smith\\nMain Street 5) /Rect [200 610 400 690]";
    let source = DocumentSource::from_pdf_bytes(page(lines, field, ""));
    let (_, result) = extract(&source, NoOcrExpected).await;
    let text = &result.formatted_text;
    let lines: Vec<_> = text
        .lines()
        .filter_map(|line| Some(line.split_once("] ")?.1))
        .collect();
    let expected = [
        "Acme invoice",
        "Ann Smith",
        "Deliver to:    Main Street 5",
        "Total 72.50",
    ];
    assert_eq!(lines, expected, "{text}");
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

/// Reads "72.50" if there is something black in the middle of the picture.
struct SeesBlack;

impl OcrEngine for SeesBlack {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        let middle = image.get_pixel(image.width() / 2, image.height() / 2);
        let text = if middle.0[0] < 50 { "72.50" } else { "nothing" };
        Ok(row(0.5, &[(text, 0.99)]))
    }
}

/// The picture that OCR gets shows the appearances, so what they show is not reported as missing.
#[tokio::test]
async fn the_picture_of_a_scan_shows_the_appearance_of_a_field() {
    let bytes = page(SCAN, "/AP << /N 6 0 R >>", "0 g 200 300 200 200 re f");
    let (_, result) = extract(&DocumentSource::from_pdf_bytes(bytes), SeesBlack).await;
    assert!(result.formatted_text.contains("72.50"), "{result:?}");
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

#[test]
fn an_example_whose_picture_lacks_a_value_is_warned_about() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("form.pdf"), page(SCAN, "/V (72.50)", "")).expect("pdf");
    std::fs::write(dir.path().join("form.json"), ANSWER).expect("json");
    let ocr = MockOcrEngine::with_spans(row(0.1, &[("Acme invoice", 0.99)]));
    let pool = pipeline(ocr).load_exemplar_pool(dir.path()).expect("pool");
    let example = DoculaPipeline::builder().with_exemplar_pool(pool).build();
    let doubts = example.exemplar_doubts();
    assert_eq!(doubts.len(), 1, "{doubts:?}");
    assert!(doubts[0].contains("72.50"), "{doubts:?}");
}

/// A form filled in by a program that writes the value and no appearance: no picture of the page shows it.
#[rstest]
#[case::digital("BT /F1 12 Tf 72 700 Td (Acme invoice) Tj ET", "/V (72.50)")]
#[case::scan("q 595 0 0 842 0 0 cm /X Do Q", "/V (72.50)")]
#[case::other_value(
    "BT /F1 12 Tf 72 700 Td (Acme invoice) Tj ET",
    "/V (72.50) /AP << /N 6 0 R >>"
)]
#[tokio::test]
async fn a_value_that_the_picture_lacks_goes_to_review_when_only_the_picture_is_read(
    #[values(Entry::Reconstruct, Entry::Segment)] entry: Entry,
    #[case] content: &str,
    #[case] field: &str,
) {
    let shown = "BT /F1 12 Tf 300 400 Td (99.90) Tj ET";
    let source = DocumentSource::from_pdf_bytes(page(content, field, shown));
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let result = entry.run(&pipeline, &source).await;
    assert_eq!(
        reasons(&result),
        "Values of form fields or notes are not in the picture that was read: page 1"
    );
    assert!(result.confidence.abs() < 1e-6, "{}", result.confidence);
}

/// What the picture shows is not reported.
#[rstest]
#[tokio::test]
async fn a_value_that_the_picture_shows_is_no_doubt(
    #[values(Entry::Reconstruct, Entry::Segment)] entry: Entry,
) {
    let shown = "BT /F1 12 Tf 300 400 Td (72.50) Tj ET";
    let content = "BT /F1 12 Tf 72 700 Td (Acme invoice) Tj ET";
    let bytes = page(content, "/V (72.50) /AP << /N 6 0 R >>", shown);
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let source = DocumentSource::from_pdf_bytes(bytes);
    let result = entry.run(&pipeline, &source).await;
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

#[rstest]
#[tokio::test]
async fn a_value_that_the_picture_of_a_fragment_lacks_names_the_fragment(scan: DocumentSource) {
    let form = page("q 595 0 0 842 0 0 cm /X Do Q", "/V (72.50)", "");
    let fragments = [scan, DocumentSource::from_pdf_bytes(form)];
    let pipeline = pipeline(MockOcrEngine::with_spans(vec![clear(0.1)]));
    let result: ExtractionResult<Doc> = pipeline
        .reconstruct_and_extract(&fragments, None)
        .await
        .expect("extraction");
    assert_eq!(
        reasons(&result),
        "Values of form fields or notes are not in the picture that was read: page 1 of fragment 2"
    );
}
