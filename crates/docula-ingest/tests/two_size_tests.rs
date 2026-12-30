//! Digits of two sizes on one line come as two spans, so that the layout step can judge them. Joined they would be a
//! hundred times the amount.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_core::join_split_amounts;
use pdf_fixture::{helvetica, texts};
use rstest::rstest;

#[rstest]
#[case::cents("/F1 20 Tf ($1) Tj /F1 11 Tf (99) Tj", &["$1", "99"], &["$1.99"])]
#[case::cents_near("/F1 20 Tf ($1) Tj /F1 11 Tf [-150 (99)] TJ", &["$1", "99"], &["$1.99"])]
#[case::cents_raised("/F1 20 Tf ($1) Tj /F1 11 Tf 6 Ts (99) Tj", &["$1", "99"], &["$1.99"])]
#[case::printed_point("/F1 20 Tf (12) Tj /F1 14 Tf (.50) Tj", &["12.50"], &["12.50"])]
#[case::point_of_the_large_size("/F1 20 Tf (12.) Tj /F1 14 Tf (50) Tj", &["12.50"], &["12.50"])]
#[case::one_size("/F1 20 Tf (12) Tj /F1 19 Tf (50) Tj", &["1250"], &["1250"])]
#[case::letters("/F1 20 Tf (T) Tj /F1 14 Tf (OTAL) Tj", &["TOTAL"], &["TOTAL"])]
#[case::matrix("/F1 20 Tf ($1) Tj ET BT .5 0 0 .5 92.24 700 Tm /F1 20 Tf (99) Tj", &["$1", "99"], &["$1.99"])]
fn digits_of_two_sizes(#[case] content: &str, #[case] read: &[&str], #[case] joined: &[&str]) {
    let label = "BT /F1 9 Tf 70 760 Td (Total amount) Tj ET";
    let mut spans = helvetica(&format!("{label} BT 70 700 Td {content} ET"));
    assert_eq!(spans.remove(0).text, "Total amount");
    assert_eq!(texts(&spans), read);
    let spans = join_split_amounts(spans);
    let texts: Vec<_> = spans
        .iter()
        .map(|joined| joined.span.text.as_str())
        .collect();
    assert_eq!(texts, joined);
    assert!(spans.iter().all(|joined| joined.span.confidence > 0.99));
}

/// Every word is placed by itself, one blank (0.28 of the size) behind the last one.
#[rstest]
#[case::quantity("/F1 20 Tf (2) Tj ET BT 86.7 700 Td /F1 16 Tf (12.50) Tj", &["2", "12.50"], true)]
#[case::raised_price("/F1 20 Tf (2) Tj ET BT 86.7 706 Td /F1 11 Tf (12.50) Tj", &["2", "12.50"], true)]
#[case::thousands("/F1 20 Tf (No. 3) Tj ET BT 123.4 700 Td /F1 16 Tf (1,250.00) Tj", &["No. 3", "1,250.00"], true)]
#[case::price_of_three_digits("/F1 20 Tf (2) Tj ET BT 86.7 700 Td /F1 16 Tf (100.00) Tj", &["2", "100.00"], true)]
#[case::point_before_the_blank("/F1 20 Tf ($12.) Tj /F1 11 Tf [-250 (50)] TJ", &["$12. 50"], false)]
#[case::may_be_cents("/F1 20 Tf ($1) Tj /F1 11 Tf [-250 (99)] TJ", &["$1", "99"], false)]
fn digits_behind_a_blank_are_never_joined(
    #[case] content: &str,
    #[case] expected: &[&str],
    #[case] is_certain: bool,
) {
    let label = "BT /F1 9 Tf 70 760 Td (Total amount) Tj ET";
    let spans = helvetica(&format!("{label} BT 70 700 Td {content} ET"));
    let spans = join_split_amounts(spans[1..].to_vec());
    let texts: Vec<_> = spans.iter().map(|part| part.span.text.as_str()).collect();
    assert_eq!(texts, expected);
    let confidence = if is_certain { 1.0 } else { 0.0 };
    assert!(
        spans.iter().all(|part| part.span.confidence == confidence),
        "{spans:?}"
    );
}
