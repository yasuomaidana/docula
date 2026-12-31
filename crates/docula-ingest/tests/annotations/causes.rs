//! Why the text of a form field or note is in doubt. A person reads the cause, because the characters look right.

use crate::fixture::{annotation, appearance, drawn, field, page_with, undrawn};
use crate::pdf_fixture::text_layer;
use docula_core::{Doubt, SpatialSpan};
use rstest::rstest;

const AP: &str = "/AP << /N 6 0 R >>";
const PRINTED: &str = "BT /F1 10 Tf 102 606 Td (99.90) Tj ET";

fn only_printed() -> String {
    annotation(&format!("/Subtype /FreeText {AP}")).replace("/F 4", "/F 36")
}

fn causes(spans: &[SpatialSpan]) -> Vec<(&str, Option<Doubt>)> {
    let causes = spans.iter().filter(|span| span.doubt.is_some());
    causes
        .map(|span| (span.text.as_str(), span.doubt))
        .collect()
}

#[rstest]
#[case::other_value(field(&format!("/V (99.90) {AP}")), appearance("72.50"), "", ("72.50", Doubt::DisputedValue))]
#[case::cleared_value(field(&format!("/V () {AP}")), appearance("72.50"), "", ("72.50", Doubt::DisputedValue))]
#[case::value_of_an_empty_field(field(&format!("/V (72.50) {AP}")), drawn(""), "", ("72.50", Doubt::DisputedValue))]
#[case::other_value_that_the_page_holds(field(&format!("/V (72.50) {AP}")), appearance("99.90"), PRINTED, ("99.90", Doubt::DisputedValue))]
#[case::box_and_value(annotation("/Subtype /Widget /FT /Btn /V /Off /AS /Yes /AP << /N << /Yes 6 0 R >> >>"), drawn("1 1 m 19 19 l S"), "", ("\u{2612}", Doubt::DisputedValue))]
#[case::comment(annotation("/Subtype /Text /Contents (Wrong)"), "null".to_string(), "", ("Wrong", Doubt::Comment))]
#[case::invisible(annotation(&format!("/Subtype /FreeText {AP}")), drawn("BT 3 Tr /Helv 10 Tf 2 6 Td (Pay) Tj ET"), "", ("Pay", Doubt::HiddenText))]
#[case::invisible_value(field(&format!("/V (72.50) {AP}")), drawn("BT 3 Tr /Helv 10 Tf 2 6 Td (72.50) Tj ET"), "", ("72.50", Doubt::HiddenText))]
#[case::only_printed(only_printed(), appearance("Pay"), "", ("Pay", Doubt::OneMedium))]
#[case::other_text(field(&format!("/V (72.50) {AP}")), appearance("72.50"), PRINTED, ("72.50", Doubt::OtherTextThere))]
#[case::struck_out(annotation("/Subtype /StrikeOut"), "null".to_string(), PRINTED, ("\u{FFFD}", Doubt::MarkedForRemoval))]
#[case::to_be_removed(annotation("/Subtype /Redact"), "null".to_string(), PRINTED, ("\u{FFFD}", Doubt::MarkedForRemoval))]
#[case::value_that_is_no_text(field("/V 72.5"), "null".to_string(), "", ("\u{FFFD}", Doubt::UnreadableText))]
#[case::password(field("/Ff 8192 /V (secret)"), "null".to_string(), "", ("\u{FFFD}", Doubt::UnreadableText))]
fn a_doubt_names_its_cause(
    #[case] annotation: String,
    #[case] form: String,
    #[case] content: &str,
    #[case] (text, cause): (&str, Doubt),
) {
    let bytes = page_with("", content, "[5 0 R]", &[annotation, form]);
    assert_eq!(causes(&text_layer(&bytes)), [(text, Some(cause))]);
}

/// The value itself can be certain, and the picture still lacks it.
#[rstest]
#[case::no_appearance(field("/V (72.50)"), "null".to_string(), ("72.50", Doubt::NotInPicture))]
#[case::only_printed(only_printed(), appearance("Pay"), ("Pay", Doubt::NotInPicture))]
#[case::comment(annotation("/Subtype /Text /Contents (Wrong)"), "null".to_string(), ("Wrong", Doubt::Comment))]
#[case::other_value(field(&format!("/V (99.90) {AP}")), appearance("72.50"), ("\u{FFFD}", Doubt::DisputedValue))]
#[case::struck_out(annotation("/Subtype /StrikeOut"), "null".to_string(), ("\u{FFFD}", Doubt::MarkedForRemoval))]
#[case::stamp_of_unknown_text(annotation("/Subtype /Stamp"), "null".to_string(), ("\u{FFFD}", Doubt::UnreadableText))]
fn text_that_the_picture_lacks_says_so(
    #[case] annotation: String,
    #[case] form: String,
    #[case] (text, cause): (&str, Doubt),
) {
    let (spans, _) = undrawn(&page_with("", "", "[5 0 R]", &[annotation, form]));
    assert_eq!(causes(&spans), [(text, Some(cause))]);
}
