//! Text of a digital page that the reader misses or cannot read must not pass as if nothing was there.

use super::pdf_fixture::{HELVETICA, pdf, picture};
use super::{NoOcrExpected, extract, row};
use docula::DocumentSource;
use docula::ocr::MockOcrEngine;
use rstest::rstest;

const ODD_FONT: &str =
    "<< /Type /Font /Subtype /Type3 /Encoding << /Differences [48 /g1 /one /two] >> >>";

#[rstest]
#[case::both_show_operators("[(Total) -300 (72.50)] TJ", "Total 72.50", &[])]
#[case::code_without_a_character(
    "/F2 12 Tf (210) Tj",
    "21\u{FFFD}",
    &["Check \"21\u{FFFD}\" on line \"21\u{FFFD}\": the file has text there that could not be read"]
)]
#[case::amount_in_two_parts(
    "(1,) Tj 13.6 0 Td (160.00) Tj",
    "1, 160.00",
    &["Check \"1,\" on line \"1, 160.00\": these may be parts of one amount"]
)]
#[tokio::test]
async fn text_is_read_or_goes_to_review(
    #[case] show: &str,
    #[case] text: &str,
    #[case] reasons: &[&str],
) {
    let resources = format!("/Font << /F1 {HELVETICA} /F2 {ODD_FONT} >>");
    let content = format!("BT /F1 12 Tf 72 700 Td (Acme invoice) Tj 0 -40 Td {show} ET");
    let source = DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[]));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert!(result.formatted_text.contains("Acme invoice"));
    assert!(result.formatted_text.contains(text), "{result:?}");
    assert_eq!(result.triage_reasons, reasons);
    let confidence = if reasons.is_empty() { 0.95 } else { 0.0 };
    assert!((result.confidence - confidence).abs() < 1e-6);
}

/// Chrome places both halves of "11" on their own, 0.074 of the font size nearer than their widths say.
#[tokio::test]
async fn a_number_in_parts_has_no_blank_and_two_numbers_have_one() {
    let amount = "(2,41) Tj 22.46 0 Td (1.17) Tj";
    let content =
        format!("BT /F1 12 Tf 72 700 Td (Acme invoice) Tj 0 -40 Td {amount} 26.7 0 Td {amount} ET");
    let resources = format!("/Font << /F1 {HELVETICA} >>");
    let source = DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[]));
    let (_, result) = extract(&source, NoOcrExpected).await;
    let expected = "2,411.17 2,411.17";
    assert!(result.formatted_text.contains(expected), "{result:?}");
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
}

#[tokio::test]
async fn digits_that_can_be_one_number_or_two_go_to_review() {
    let content =
        "BT /F1 12 Tf 72 700 Td (Acme invoice) Tj 0 -40 Td (100) Tj 21.7 0 Td (25.00) Tj ET";
    let resources = format!("/Font << /F1 {HELVETICA} >>");
    let source = DocumentSource::from_pdf_bytes(pdf(&resources, content, &[]));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert_eq!(
        result.triage_reasons[0],
        r#"Check "10025.00" on line "10025.00": the digits may be one number or several"#
    );
}

/// How card numbers stand in digital documents: with hard spaces or dashes, in the boxes of a form, over two lines.
#[rstest]
#[case::hard_spaces("(4111\\2401111\\2401111\\2401111) Tj", &[])]
#[case::en_dashes("(4111\\2261111\\2261111\\2261111) Tj", &[])]
#[case::long_number("(6222020200112345679) Tj", &[])]
#[case::name_at_the_number("(VISA4111111111111111) Tj", &["1 censored line held other text too, which is missing"])]
#[case::boxes("(4111) Tj 60 0 Td (1111) Tj 60 0 Td (1111) Tj 60 0 Td (1111) Tj", &[])]
#[case::two_lines(
    "(4111 1111) Tj 0 -16 Td (1111 1111) Tj",
    &["2 censored lines look like card numbers, but may be other numbers"]
)]
#[tokio::test]
async fn a_card_number_in_digital_text_is_censored(#[case] show: &str, #[case] reasons: &[&str]) {
    let resources = format!("/Font << /F1 {HELVETICA} >>");
    let content = format!("BT /F1 12 Tf 72 700 Td (Acme invoice) Tj 0 -80 Td {show} ET");
    let source = DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[]));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert!(result.formatted_text.contains("Acme invoice"));
    assert!(!result.formatted_text.contains("11"), "{result:?}");
    assert_eq!(result.triage_reasons, reasons);
}

/// The boxes of a form have one digit each. Narrow ones reach the page as one text, wide ones as 16.
#[rstest]
#[tokio::test]
async fn a_card_number_in_boxes_of_one_digit_is_censored(
    #[values(6, 7, 9, 12, 15, 17, 22, 28)] width: usize,
    #[values("Tarjeta VISA", "Acme invoice")] above: &str,
) {
    let resources = format!("/Font << /F1 {HELVETICA} >>");
    let boxes = format!("(4) Tj{}", format!(" {width} 0 Td (1) Tj").repeat(15));
    let content = format!("BT /F1 10 Tf 72 700 Td ({above}) Tj 0 -14 Td {boxes} ET");
    let source = DocumentSource::from_pdf_bytes(pdf(&resources, &content, &[]));
    let (_, result) = extract(&source, NoOcrExpected).await;
    let lines: Vec<_> = result.formatted_text.lines().collect();
    assert!(lines.len() == 1 && lines[0].ends_with(above), "{lines:?}");
}

const SCAN: &str = "q 595 0 0 842 0 0 cm /X Do Q";
const STAMP: &str = "BT /F1 18 Tf 400 760 Td (RECEIVED 12 DEC 2026) Tj ET";

fn with_picture(content: &str) -> DocumentSource {
    let resources = format!("/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >>");
    DocumentSource::from_pdf_bytes(pdf(&resources, content, &[picture("")]))
}

#[tokio::test]
async fn a_scan_with_a_stamp_is_read_by_ocr() {
    let ocr = MockOcrEngine::with_spans(row(0.1, &[("RECEIVED", 0.97), ("Total 72.50", 0.91)]));
    let (_, result) = extract(&with_picture(&format!("{SCAN} {STAMP}")), ocr).await;
    assert!(result.formatted_text.contains("Total 72.50"), "{result:?}");
    assert!(!result.routed_to_triage, "{:?}", result.triage_reasons);
    assert!((result.confidence - 0.91).abs() < 1e-6);
}

#[tokio::test]
async fn text_painted_under_the_picture_goes_to_review() {
    let source = with_picture(&format!("{STAMP} {SCAN}"));
    let (_, result) = extract(&source, NoOcrExpected).await;
    assert_eq!(
        result.triage_reasons,
        ["Scanned page with an embedded text layer, which was not compared with the picture"]
    );
}
