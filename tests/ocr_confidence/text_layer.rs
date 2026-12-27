//! Text of a digital page that the reader misses or cannot read must not pass as if nothing was there.

use super::pdf_fixture::{HELVETICA, pdf};
use super::{NoOcrExpected, extract};
use docula::DocumentSource;
use rstest::rstest;

const ODD_FONT: &str =
    "<< /Type /Font /Subtype /Type3 /Encoding << /Differences [48 /g1 /one /two] >> >>";

#[rstest]
#[case::both_show_operators("[(Total) -300 (72.50)] TJ", "Total 72.50", &[])]
#[case::code_without_a_character(
    "/F2 12 Tf (210) Tj",
    "21\u{FFFD}",
    &["Low OCR confidence on line \"21\u{FFFD}\": \"21\u{FFFD}\" read at 0.00, required 0.85"]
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
