//! A value of a form that the page seems to hold already. It is left out only where the same text stands in its field.

use crate::fixture::{
    RECT, annotation, appearance, assert_is_in, field, found, page_with, read, undrawn,
};
use crate::pdf_fixture::{HELVETICA, pdf_with_page, picture};
use rstest::rstest;

const AP: &str = "/AP << /N 6 0 R >>";

fn line(text: &str) -> String {
    format!("BT /F1 10 Tf 72 606 Td ({text}) Tj ET")
}

/// The page prints a line in one piece, with a line to write on in it. The field lies there, and the same word stands
/// elsewhere in the text.
#[rstest]
#[case::choice("Smoker Yes / No ____________________", "152 600 262 620", "No")]
#[case::limit("Quantity ____________________ of max 5 items", "114 600 222 620", "5")]
#[case::terms("Pay ____________________ within 30 days", "94 600 202 620", "30")]
#[case::other_word("Pay ____________________ within 30 days", "94 600 202 620", "45")]
#[case::over_the_line_and_more(
    "Quantity ____________________ of max 5 items",
    "114 600 310 620",
    "5"
)]
fn a_value_is_kept_when_the_line_has_the_same_word_elsewhere(
    #[case] printed: &str,
    #[case] rect: &str,
    #[case] value: &str,
    #[values(true, false)] is_drawn: bool,
) {
    let entries = if is_drawn { AP } else { "" };
    let field = field(&format!("/V ({value}) {entries}")).replace(RECT, &format!("/Rect [{rect}]"));
    let bytes = page_with("", &line(printed), "[5 0 R]", &[field, appearance(value)]);
    let spans = found(&bytes);
    let texts: Vec<_> = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(texts, [printed, value]);
    // Without an appearance the place in the field is not known, and a printed word in it is another text there.
    let has_print_in_field = rect.ends_with("310 620") && !is_drawn;
    assert_eq!(spans[1].confidence > 0.99, !has_print_in_field);
}

/// The value was painted on the page when the form was flattened, and the field is still there.
#[rstest]
#[case::alone("BT /F1 10 Tf 102 606 Td (72.50) Tj ET", "/V (72.50)", &[("72.50", true)])]
#[case::on_a_line("BT /F1 10 Tf 102 606 Td (______________) Tj ET BT /F1 10 Tf 102 606 Td (72.50) Tj ET", "/V (72.50)", &[("______________", true), ("72.50", true)])]
#[case::lines("BT /F1 10 Tf 102 640 Td (Main Street 5) Tj 0 -12 Td (Berlin) Tj ET", "/Ff 4096 /V (Main Street 5\\nBerlin)", &[("Main Street 5", true), ("Berlin", true)])]
#[case::wrapped("BT /F1 10 Tf 102 640 Td (Main Street 5) Tj 0 -12 Td (Berlin) Tj ET", "/Ff 4096 /V (Main Street 5 Berlin)", &[("Main Street 5", true), ("Berlin", true)])]
#[case::beside_a_caption("BT /F1 10 Tf 102 640 Td (Ship to:) Tj 0 -30 Td (Berlin) Tj ET", "/Ff 4096 /V (Berlin)", &[("Ship to:", true), ("Berlin", true), ("Berlin", false)])]
fn a_flattened_value_without_an_appearance(
    #[case] content: &str,
    #[case] entries: &str,
    #[case] expected: &[(&str, bool)],
) {
    let field = field(entries).replace(RECT, "/Rect [100 600 300 650]");
    // A field of one line has its text in the middle.
    let field = if entries.contains("4096") {
        field
    } else {
        field.replace("650]", "620]")
    };
    let spans = found(&page_with("", content, "[5 0 R]", &[field]));
    assert_eq!(read(&spans), expected);
}

/// The number of a row is printed in front of a line, and the field reaches from the number into the line.
#[rstest]
#[case::printed_number("1 ____________________", "", &[("1 ____________________", true), ("1", false)])]
#[case::written_on_the_line(
    "1 ____________________",
    "BT /F1 10 Tf 90 607 Td (1) Tj ET",
    &[("1 ____________________", true), ("1", true), ("1", false)]
)]
#[case::only_on_the_line("______________________", "BT /F1 10 Tf 90 607 Td (1) Tj ET", &[("______________________", true), ("1", true)])]
fn a_printed_number_in_front_of_the_line_is_not_the_value(
    #[case] printed: &str,
    #[case] written: &str,
    #[case] expected: &[(&str, bool)],
) {
    let field = field("/V (1)").replace(RECT, "/Rect [70 600 150 620]");
    let content = format!("{} {written}", line(printed));
    let spans = found(&page_with("", &content, "[5 0 R]", &[field]));
    assert_eq!(read(&spans), expected);
}

/// Two labels far apart in one piece of text say nothing about the field between them.
#[test]
fn a_field_between_two_labels_is_certain() {
    let content = line("Name:                                        Date:");
    let field = field("/V (Ann)").replace(RECT, "/Rect [105 600 180 620]");
    let spans = found(&page_with("", &content, "[5 0 R]", &[field]));
    assert_eq!(read(&spans)[1], ("Ann", true));
}

/// Text that nobody sees does not stand for a value: the picture that OCR reads lacks both.
#[rstest]
#[case::invisible("q 595 0 0 842 0 0 cm /X Do Q BT 3 Tr /F1 10 Tf 102 606 Td (72.50) Tj ET")]
#[case::below_the_picture("BT /F1 10 Tf 102 606 Td (72.50) Tj ET q 595 0 0 842 0 0 cm /X Do Q")]
fn a_value_that_only_hidden_text_repeats_is_reported(#[case] content: &str) {
    let page = format!(
        "/MediaBox [0 0 595 842] /Annots [5 0 R] /Resources << /Font << /F1 {HELVETICA} >> /XObject << /X 6 0 R >> >>"
    );
    let bytes = pdf_with_page(&page, content, &[field("/V (72.50)"), picture("")]);
    let (spans, _) = undrawn(&bytes);
    assert_eq!(read(&spans), [("72.50", false)]);
}

/// Some programs keep "1234.5" in the file and show "1,234.50". The page shows the second.
#[rstest]
#[case::thousands("1234.5", "1,234.50", true)]
#[case::currency("1234.5", "$1,234.50", true)]
#[case::currency_behind("1234.5", "1,234.50 MXN", true)]
#[case::decimal_comma("1234", "1.234,00", true)]
#[case::blanks_between_thousands("1234567", "1 234 567,00", true)]
#[case::negative("-1234.5", "-1,234.50", true)]
#[case::negative_currency("-5", "-$5.00", true)]
#[case::two_groups("1234567.89", "1,234,567.89", true)]
#[case::long("12345678901234567.25", "12,345,678,901,234,567.25", true)]
#[case::thousands_only("1234", "1,234", true)]
#[case::thousands_with_a_point("1234", "1.234", true)]
#[case::three_decimals_below_one("0.125", "0,125", true)]
#[case::three_decimals_and_groups("1234.567", "1,234.567", true)]
#[case::same_text("1.234", "1.234", true)]
#[case::three_decimals_or_thousands("1.234", "1,234", false)]
#[case::three_decimals_or_thousands_with_a_comma("1,234", "1.234", false)]
#[case::one_or_a_thousand("1", "1,000", false)]
#[case::a_thousand_or_one("1000", "1", false)]
#[case::a_thousand_with_a_comma_or_one("1,000", "1", false)]
#[case::a_half_or_five_hundred("12.5", "12,500", false)]
#[case::five_hundred_or_a_half("12500", "12.5", false)]
#[case::negative_thousand("-1", "-$1.000", false)]
#[case::other_digit("1234.5", "1,234.60", false)]
#[case::ten_times("1234.5", "12,345.00", false)]
#[case::rounded("1234.567", "1,234.57", false)]
#[case::sign_lost("-5", "5.00", false)]
#[case::brackets("-5", "\\(5.00\\)", false)]
#[case::percent("0.16", "16%", false)]
#[case::damaged_groups("12345", "12,34,5", false)]
#[case::date("20261230", "2026-12-30", false)]
#[case::two_currencies("5", "$5.00 MXN", false)]
#[case::value_with_a_word("5 kg", "5.00", false)]
fn a_number_in_another_format(
    #[case] value: &str,
    #[case] shown: &str,
    #[case] is_certain: bool,
    #[values("", "/NeedAppearances true")] form: &str,
) {
    let objects = [field(&format!("/V ({value}) {AP}")), appearance(shown)];
    let spans = found(&page_with(form, "", "[5 0 R]", &objects));
    let is_same = spans[0].confidence > 0.99;
    assert_eq!(is_same, is_certain, "{spans:?}");
    if is_certain {
        assert_eq!(spans[0].text, shown);
        assert_is_in(&spans[0], [100.0, 600.0, 300.0, 620.0]);
    }
}

/// Somebody marked the text to be removed, or struck it out. It is still on the page, so a person has to see it.
#[rstest]
#[case::redaction("/Subtype /Redact /OverlayText (REMOVED)")]
#[case::struck_out("/Subtype /StrikeOut")]
fn text_that_is_marked_as_removed_goes_to_review(#[case] entries: &str) {
    let content = "BT /F1 10 Tf 102 606 Td (SSN 123-45-6789) Tj ET";
    let bytes = page_with("", content, "[5 0 R]", &[annotation(entries)]);
    assert_eq!(
        read(&found(&bytes)),
        [("SSN 123-45-6789", true), ("\u{FFFD}", false)]
    );
}
