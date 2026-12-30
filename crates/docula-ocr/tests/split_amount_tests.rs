//! An amount in two sizes reads right or is marked. It never reads as two numbers, or as another one, with full
//! confidence.

#[path = "../../docula-core/tests/common/print.rs"]
mod print;

use docula_core::{BoundingBox, Doubt, SpatialSpan};
use docula_ocr::SpatialLayoutMap;
use print::{SIZE, parts, right, text};
use rstest::rstest;

type Part = (&'static str, f32, f32);

fn read(spans: Vec<SpatialSpan>) -> (Vec<String>, bool) {
    let layout = SpatialLayoutMap::from_spans(spans, (600, 800));
    let is_certain = layout.weakest_confidence() == Some(1.0);
    let lines = layout.lines.into_iter().map(|line| line.text).collect();
    (lines, is_certain)
}

const UP: f32 = 0.32;

fn assert_certain(printed: &[Part], expected: &str) {
    let read = read(parts(300.0, 100.0, printed));
    assert_eq!(read, (vec![expected.to_string()], true));
}

#[rstest]
#[case::raised(&[("$1", 1.0, 0.0), ("99", 0.55, UP)], "$1.99")]
#[case::a_little_apart(&[("$1", 1.0, 0.0), ("_", 0.1, 0.0), ("99", 0.55, UP)], "$1.99")]
#[case::html_sup(&[("$1", 1.0, 0.0), ("99", 0.833, 0.33)], "$1.99")]
#[case::small_currency_before(&[("$", 0.55, UP), ("12", 1.0, 0.0), ("50", 0.55, UP)], "$ 12.50")]
#[case::currency_behind(&[("1", 1.0, 0.0), ("99", 0.55, UP), ("€", 0.55, 0.0)], "1,99 €")]
#[case::currency_with_the_cents(&[("1", 1.0, 0.0), ("99 €", 0.55, UP)], "1,99 €")]
#[case::currency_below_the_cents(&[("1", 1.0, 0.0), ("99", 0.5, 0.4), ("_", -0.556, 0.0), ("EUR", 0.4, -0.1)], "1.99 EUR")]
#[case::thousands(&[("$1,234", 1.0, 0.0), ("56", 0.55, UP)], "$1,234.56")]
#[case::thousands_with_points(&[("1.234", 1.0, 0.0), ("56", 0.55, UP), ("€", 0.55, 0.0)], "1.234,56 €")]
#[case::thousands_with_apostrophe(&[("CHF 1'234", 1.0, 0.0), ("50", 0.55, UP)], "CHF 1'234.50")]
#[case::printed_point(&[("12", 1.0, 0.0), (".50", 0.7, 0.0)], "12.50")]
#[case::printed_point_raised(&[("12", 1.0, 0.0), (".50", 0.55, UP)], "12.50")]
#[case::printed_comma(&[("1.234", 1.0, 0.0), (",50", 0.55, UP)], "1.234,50")]
#[case::large_point(&[("$12.", 1.0, 0.0), ("50", 0.55, UP)], "$12.50")]
#[case::same_baseline(&[("$3", 1.0, 0.0), ("75", 0.6, 0.0)], "$3.75")]
#[case::lowered(&[("$4", 1.0, 0.0), ("25", 0.6, -0.15)], "$4.25")]
#[case::label_in_the_span(&[("Total $4", 1.0, 0.0), ("25", 0.6, UP)], "Total $4.25")]
#[case::unit_behind(&[("$1", 1.0, 0.0), ("99", 0.55, UP), ("/kg", 0.55, 0.0)], "$1.99 /kg")]
#[case::tax_class_behind(&[("$1", 1.0, 0.0), ("99", 0.55, UP), ("_", 0.3, 0.0), ("A", 1.0, 0.0)], "$1.99 A")]
#[case::each_behind(&[("$1", 1.0, 0.0), ("99", 0.55, UP), ("_", 0.28, 0.0), ("each", 1.0, 0.0)], "$1.99 each")]
#[case::yuan(&[("¥12", 1.0, 0.0), ("98", 0.6, 0.0)], "¥12.98")]
#[case::small_half(&[("$1", 1.0, 0.0), ("99", 0.45, 0.4)], "$1.99")]
#[case::negative(&[("-$1", 1.0, 0.0), ("99", 0.55, UP)], "-$1.99")]
fn cents_in_another_size_belong_to_the_amount(#[case] printed: &[Part], #[case] expected: &str) {
    assert_certain(printed, expected);
}

#[rstest]
#[case::no_currency(&[("7", 1.0, 0.0), ("49", 0.55, UP)])]
#[case::footnote(&[("12.50", 1.0, 0.0), ("1", 0.6, UP)])]
#[case::footnote_of_two_digits(&[("$12.50", 1.0, 0.0), ("12", 0.6, UP)])]
#[case::footnote_on_whole_dollars(&[("$25", 1.0, 0.0), ("1", 0.6, UP)])]
#[case::footnote_before(&[("1", 0.6, UP), ("12.50", 1.0, 0.0)])]
#[case::third_decimal(&[("$3.45", 1.0, 0.0), ("9", 0.6, UP)])]
#[case::three_digits(&[("$3", 1.0, 0.0), ("999", 0.6, UP)])]
#[case::exponent(&[("10", 1.0, 0.0), ("12", 0.6, UP)])]
#[case::prose_goes_on(&[("$25", 1.0, 0.0), ("12", 0.6, UP), ("_", 0.28, 0.0), ("million", 1.0, 0.0)])]
#[case::prose_before(&[("The yearly fee for this is $25", 1.0, 0.0), ("12", 0.6, UP)])]
#[case::footnote_after_a_sentence(&[("The yearly fee for this is $25.", 1.0, 0.0), ("12", 0.6, UP)])]
#[case::fraction(&[("$10", 1.0, 0.0), ("15", 0.6, UP), ("/16", 0.6, 0.0)])]
#[case::stacked_fraction(&[("$10", 1.0, 0.0), ("99", 0.5, 0.45), ("_", -0.556, 0.0), ("100", 0.5, -0.1)])]
#[case::digits_go_on(&[("$1", 1.0, 0.0), ("99", 0.55, UP), ("5", 1.0, 0.0)])]
#[case::currency_between(&[("1", 1.0, 0.0), ("€", 0.55, 0.0), ("99", 0.55, UP)])]
#[case::currency_glued_between(&[("1€", 1.0, 0.0), ("99", 0.55, UP)])]
#[case::blank_in_the_number(&[("Qty 1 234", 1.0, 0.0), ("50 €", 0.55, UP)])]
#[case::hardly_smaller(&[("$1", 1.0, 0.0), ("99", 0.85, 0.0)])]
#[case::same_size_raised(&[("$1", 1.0, 0.0), ("99", 1.0, 0.3)])]
#[case::further_apart(&[("$1", 1.0, 0.0), ("_", 0.3, 0.0), ("99", 0.55, UP)])]
#[case::raised_point_behind_a_gap(&[("$12", 1.0, 0.0), ("_", 0.22, 0.0), (".50", 0.55, UP)])]
#[case::small_point_behind_a_wide_gap(&[("$12", 1.0, 0.0), ("_", 0.33, 0.0), (".50", 0.6, 0.0)])]
#[case::comma_behind_a_gap(&[("1.234", 1.0, 0.0), ("_", 0.22, 0.0), (",50", 0.55, UP)])]
#[case::large_point_before_a_gap(&[("$12.", 1.0, 0.0), ("_", 0.22, 0.0), ("50", 0.55, UP)])]
#[case::damaged_grouping(&[("$1,23", 1.0, 0.0), ("56", 0.55, UP)])]
#[case::letters_behind(&[("$1", 1.0, 0.0), ("99 million", 0.55, UP)])]
#[case::quantity_and_price_touch(&[("Milk 2", 1.0, 0.0), ("12.50", 0.8, 0.0)])]
#[case::dollars_and_price_touch(&[("$2", 1.0, 0.0), ("12.50", 0.8, 0.0)])]
#[case::number_before_a_small_price(&[("3", 1.0, 0.0), ("50 €", 0.8, 0.0)])]
fn what_cannot_be_told_is_marked(#[case] printed: &[Part]) {
    let (lines, is_certain) = read(parts(300.0, 100.0, printed));
    assert!(!is_certain, "{lines:?}");
}

#[rstest]
#[case::square(&[("80 m", 1.0, 0.0), ("2", 0.6, UP)], "80 m 2")]
#[case::ordinal(&[("1", 1.0, 0.0), ("st", 0.6, UP)], "1 st")]
#[case::formula(&[("H", 1.0, 0.0), ("2", 0.6, -0.15), ("O", 1.0, 0.0)], "H 2 O")]
#[case::footnote_on_a_code(&[("Model A4", 1.0, 0.0), ("1", 0.6, UP)], "Model A4 1")]
#[case::footnote_on_a_date(&[("2025-12-24", 1.0, 0.0), ("1", 0.6, UP)], "2025-12-24 1")]
#[case::quantity_and_price(&[("Milk 2", 1.0, 0.0), ("_", 0.222, 0.0), ("12.50", 0.8, 0.0)], "Milk 2 12.50")]
#[case::table_and_price(&[("Table 4", 1.0, 0.0), ("_", 0.2, 0.0), ("12.50", 0.7, 0.0)], "Table 4 12.50")]
#[case::number_and_price(&[("No. 3", 1.0, 0.0), ("_", 0.25, 0.0), ("1,250.00", 0.85, 0.0)], "No. 3 1,250.00")]
#[case::year_and_price(&[("Total 2025", 1.0, 0.0), ("_", 0.2, 0.0), ("99.00", 0.7, 0.0)], "Total 2025 99.00")]
#[case::tax_class(&[("12.50", 1.0, 0.0), ("_", 0.2, 0.0), ("1", 0.7, 0.0)], "12.50 1")]
#[case::list_number(&[("1.", 1.0, 0.0), ("_", 0.22, 0.0), ("12.50", 0.7, 0.0)], "1. 12.50")]
#[case::small_columns(&[("2", 1.0, 0.0), ("_", 0.8, 0.0), ("50", 0.6, 0.0)], "2 50")]
#[case::columns_of_one_size(&[("$2", 1.0, 0.0), ("_", 0.2, 0.0), ("50", 1.0, 0.0)], "$2 50")]
fn other_text_stays_as_it_is(#[case] printed: &[Part], #[case] expected: &str) {
    assert_certain(printed, expected);
}

/// A price without a currency, right-aligned at 300, below others.
fn column(above: &[&str], whole: &str) -> Vec<SpatialSpan> {
    let cents = 2.0 * 0.556 * 0.55 * SIZE;
    let whole_width = whole.len() as f32 * 0.556 * SIZE;
    let mut spans = parts(
        300.0 - cents - whole_width,
        300.0,
        &[(whole, 1.0, 0.0), ("99", 0.55, UP)],
    );
    let rows = above.iter().zip([100.0, 130.0, 160.0]);
    spans.extend(rows.map(|(price, y)| right(price, 300.0, y)));
    spans
}

#[rstest]
#[case::prices(&["12.50", "3.20"], "4", Some("4.99"))]
#[case::prices_with_commas(&["12,50", "3,20"], "4", Some("4,99"))]
#[case::one_price(&["12.50"], "4", None)]
#[case::whole_numbers(&["12", "3", "7"], "4", None)]
#[case::power_of_ten(&["12.50", "3.20"], "10", None)]
fn a_price_column_shows_that_digits_are_cents(
    #[case] above: &[&str],
    #[case] whole: &str,
    #[case] expected: Option<&str>,
) {
    let (lines, is_certain) = read(column(above, whole));
    assert_eq!(
        is_certain.then(|| lines[lines.len() - 1].as_str()),
        expected
    );
}

/// "$1,250" with the footnote 12 in a table of whole amounts.
#[rstest]
#[case::whole_amounts(&["$980", "$2,100"], false)]
#[case::other_raised_cents(&[], true)]
fn a_column_of_whole_amounts_has_footnotes(#[case] above: &[&str], #[case] is_certain: bool) {
    let mut spans = parts(300.0, 100.0, &[("$1,250", 1.0, 0.0), ("12", 0.55, UP)]);
    let end = 600.0 * spans[0].bbox.bottom_right.x;
    spans.extend(
        above
            .iter()
            .zip([130.0, 160.0])
            .map(|(text, y)| right(text, end, y)),
    );
    let more = parts(300.0, 190.0, &[("$1,111", 1.0, 0.0), ("50", 0.55, UP)]);
    spans.extend(more.into_iter().filter(|_| above.is_empty()));
    assert_eq!(read(spans).1, is_certain);
}

/// Boxes that fit the ink, on a page that leans by one degree: the box of a longer word is higher.
#[test]
fn words_of_a_tilted_page_are_no_amounts() {
    let word = |text: &str, corners: [f32; 4]| {
        let [left, top, right, bottom] = corners;
        let bbox = BoundingBox::from_coords_clamped(
            left / 760.0,
            top / 620.0,
            right / 760.0,
            bottom / 620.0,
        );
        SpatialSpan::new(text, bbox, 0, 1.0).expect("span")
    };
    let spans = vec![
        word("2026-12-24", [37.0, 98.0, 148.0, 116.0]),
        word("14:35", [157.0, 97.0, 208.0, 114.0]),
        word("No.", [215.0, 96.0, 249.0, 113.0]),
        word("004711", [257.0, 95.0, 325.0, 112.0]),
        word("555", [37.0, 198.0, 75.0, 216.0]),
        word("1234", [84.0, 197.0, 135.0, 212.0]),
    ];
    assert!(read(spans).1);
}

#[test]
fn only_the_doubtful_amount_is_marked() {
    let mut spans = parts(300.0, 100.0, &[("7", 1.0, 0.0), ("49", 0.55, UP)]);
    spans.push(text("Coffee", 50.0, 100.0, SIZE));
    let layout = SpatialLayoutMap::from_spans(spans, (600, 800));
    let spans = &layout.lines[0].spans;
    let doubts: Vec<_> = spans
        .iter()
        .map(|s| (s.text.as_str(), s.confidence, s.doubt))
        .collect();
    let split = Some(Doubt::SplitAmount);
    assert_eq!(
        doubts,
        [("Coffee", 1.0, None), ("7", 0.0, split), ("49", 0.0, split)]
    );
}

/// The parts can come with a doubt of the engine. It is more exact than what the layout finds.
#[rstest]
#[case::joined("$1", 0)]
#[case::joined_with_doubtful_cents("$1", 1)]
#[case::not_joined("1", 0)]
fn the_cause_of_a_part_stays(#[case] whole: &'static str, #[case] doubtful: usize) {
    let mut spans = parts(300.0, 100.0, &[(whole, 1.0, 0.0), ("99", 0.55, UP)]);
    spans[doubtful].distrust(Doubt::SmallCents);
    let layout = SpatialLayoutMap::from_spans(spans, (600, 800));
    let weakest = layout.lines[0].weakest_span().expect("span");
    assert_eq!(
        (weakest.confidence, weakest.doubt),
        (0.0, Some(Doubt::SmallCents))
    );
}
