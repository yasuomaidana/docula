//! A number stays one number however its digits are placed, and two numbers stay two. What can be both is marked.

#[path = "common/pdf_fixture.rs"]
mod pdf_fixture;

use docula_core::{Doubt, SpatialSpan};
use pdf_fixture::{HELVETICA, form, helvetica, pdf, text_layer, texts};
use rstest::rstest;

/// Width of a digit in Helvetica, in parts of the font size.
const DIGIT: f32 = 0.556;
const SIZES: [f32; 3] = [4.0, 10.0, 60.0];

fn is_certain(spans: &[SpatialSpan]) -> bool {
    spans.iter().all(|span| span.confidence > 0.99)
}

fn causes(spans: &[SpatialSpan]) -> Vec<Doubt> {
    spans.iter().filter_map(|span| span.doubt).collect()
}

/// "Total amount" and, on the next line, `parts` with these gaps before each of them, in parts of the font size. The
/// operators come from `place`, which gets the way from the last start and from the start of the line, in points.
fn placed(parts: &[(f32, &str)], size: f32, place: fn(f32, f32) -> String) -> Vec<SpatialSpan> {
    let width = |text: &str| -> f32 {
        let of = |c| {
            if matches!(c, '.' | ',' | ' ') {
                0.278
            } else {
                DIGIT
            }
        };
        text.chars().map(of).sum()
    };
    let mut content = format!("BT /F1 {size} Tf 20 700 Td (Total amount) Tj 0 -100 Td ");
    let (mut from_start, mut last_width) = (0.0, 0.0);
    for (gap, text) in parts {
        let step = (last_width + gap) * size;
        from_start += step;
        content += &format!("{} ({text}) Tj ", place(step, from_start));
        last_width = width(text);
    }
    let mut spans = helvetica(&(content + "ET"));
    assert_eq!(spans.remove(0).text, "Total amount");
    spans
}

fn by_td(step: f32, _: f32) -> String {
    format!("{step} 0 Td")
}

fn by_td_and_back(step: f32, _: f32) -> String {
    format!("{step} 7 TD 0 -7 TD")
}

fn by_tm(_: f32, x: f32) -> String {
    format!("1 0 0 1 {} 600 Tm", 20.0 + x)
}

fn by_new_text_object(_: f32, x: f32) -> String {
    format!("ET BT {} 600 Td", 20.0 + x)
}

fn by_current_matrix(_: f32, x: f32) -> String {
    format!("ET Q q 1 0 0 1 {} 500 cm BT 0 100 Td", 20.0 + x)
}

type Place = fn(f32, f32) -> String;

/// Chrome moves back by 0.074 between two ones in Arial, and places every digit on its own in other fonts.
#[rstest]
#[case::kerned(&[(0.0, "$2,41"), (-0.074, "1.17")], "$2,411.17")]
#[case::each_digit(&[(0.0, "1"), (-0.074, "1"), (0.0, "0"), (0.01, "."), (0.0, "0"), (0.0, "0")], "110.00")]
#[case::moved_a_little(&[(0.0, "72"), (0.09, ".50")], "72.50")]
fn a_number_in_parts_is_one_number(
    #[case] parts: &[(f32, &str)],
    #[case] expected: &str,
    #[values(by_td, by_td_and_back, by_tm, by_new_text_object, by_current_matrix)] place: Place,
) {
    for size in SIZES {
        let spans = placed(parts, size, place);
        assert_eq!(texts(&spans), [expected], "size {size}");
        assert!(is_certain(&spans), "size {size}");
    }
}

/// Also numbers one blank apart that cannot be one number.
#[rstest]
#[case::near(&[(0.0, "100.00"), (0.22, "25.00")])]
#[case::a_blank_apart(&[(0.0, "100.00"), (0.278, "25.00")])]
#[case::far(&[(0.0, "100.00"), (6.0, "25.00")])]
#[case::right_edge_of_a_column(&[(0.0, "2"), (0.5, "100.00")])]
#[case::list(&[(0.0, "1."), (0.25, "12.50")])]
#[case::date(&[(0.0, "5,"), (0.25, "2026")])]
#[case::date_with_points(&[(0.0, "31."), (0.25, "12."), (0.25, "2026")])]
#[case::date_with_points_in_two_parts(&[(0.0, "31."), (0.3, "12. 2026")])]
#[case::quantity_and_price(&[(0.0, "3"), (0.25, "1,160.00")])]
#[case::quantity_and_small_price(&[(0.0, "3"), (0.25, "12.50")])]
#[case::columns(&[(0.0, "1"), (0.45, "160.00")])]
#[case::list_in_columns(&[(0.0, "1."), (1.2, "160.00")])]
#[case::long_number_before(&[(0.0, "2026"), (0.25, "160.00")])]
#[case::number_with_cents_before(&[(0.0, "12.50"), (0.25, "160.00")])]
fn neighbouring_columns_are_not_glued(
    #[case] parts: &[(f32, &str)],
    #[values(by_td, by_td_and_back, by_tm, by_new_text_object, by_current_matrix)] place: Place,
) {
    for size in SIZES {
        let spans = placed(parts, size, place);
        let expected: Vec<_> = parts.iter().map(|(_, text)| *text).collect();
        assert_eq!(texts(&spans), expected, "size {size}");
        assert!(is_certain(&spans), "size {size}");
    }
}

/// Neither kerning nor a blank, or digits that stand apart like the letters of a headline.
#[rstest]
#[case::wide_kerning(&[(0.0, "100"), (0.14, "25.00")])]
#[case::narrow_blank(&[(0.0, "100"), (0.19, "25.00")])]
#[case::overlap(&[(0.0, "100.00"), (-0.2, "25.00")])]
#[case::spaced_out(&[(0.0, "7"), (0.3, "2"), (0.3, "."), (0.3, "5"), (0.3, "0")])]
#[case::spaced_out_without_a_point(&[(0.0, "1"), (0.25, "7"), (0.25, "2")])]
#[case::point_on_its_own(&[(0.0, "72"), (0.4, "."), (0.0, "50")])]
fn digits_that_can_be_one_number_or_two_are_marked(
    #[case] parts: &[(f32, &str)],
    #[values(by_td, by_tm)] place: Place,
) {
    for size in SIZES {
        let spans = placed(parts, size, place);
        assert!(!is_certain(&spans), "size {size}: {spans:?}");
        let causes = causes(&spans);
        assert!(causes.contains(&Doubt::UncertainSpacing), "{causes:?}");
    }
}

/// A blank is seen, but nothing except the rest of the number goes on like this. The parts are not joined.
#[rstest]
#[case::cents_behind_a_point(&[(0.0, "12."), (0.25, "50")])]
#[case::cents_behind_a_comma(&[(0.0, "1.160,"), (0.6, "00")])]
#[case::cents_before_a_full_stop(&[(0.0, "12."), (0.3, "50.")])]
#[case::cents_before_a_full_stop_and_a_number(&[(0.0, "12."), (0.3, "10."), (0.3, "300")])]
#[case::position_and_quantity(&[(0.0, "1."), (0.3, "50")])]
#[case::point_of_the_second_part(&[(0.0, "12"), (0.25, ".50")])]
#[case::group_behind_a_comma(&[(0.0, "$1,"), (0.3, "160.00")])]
#[case::group_behind_a_point(&[(0.0, "1."), (0.8, "160,00")])]
#[case::whole_group(&[(0.0, "12,"), (0.25, "160")])]
#[case::group_behind_a_blank(&[(0.0, "1"), (0.25, "160.00")])]
#[case::two_groups_behind_a_blank(&[(0.0, "1"), (0.3, "160,250.00")])]
#[case::each_digit(&[(0.0, "1"), (0.0, "2"), (0.0, "."), (0.3, "5"), (0.0, "0")])]
#[case::each_digit_of_a_group(&[(0.0, "1"), (0.3, "1"), (0.0, "6"), (0.0, "0"), (0.0, "."), (0.0, "0"), (0.0, "0")])]
fn parts_that_need_each_other_are_marked(
    #[case] parts: &[(f32, &str)],
    #[values(by_td, by_td_and_back, by_tm, by_new_text_object, by_current_matrix)] place: Place,
) {
    for size in SIZES {
        let spans = placed(parts, size, place);
        assert!(spans.len() > 1, "size {size}: {spans:?}");
        assert!(!is_certain(&spans), "size {size}: {spans:?}");
        // A point so far behind its digits is unclear spacing already, and the first cause stays.
        let is_loose_point = parts[1].1.starts_with('.');
        let expected = if is_loose_point {
            Doubt::UncertainSpacing
        } else {
            Doubt::AmountInParts
        };
        let causes = causes(&spans);
        assert!(causes.contains(&expected), "{causes:?}");
    }
}

/// The parts of a row are painted one after the other, but not from left to right, and "12" stands a little lower.
#[test]
fn a_number_that_is_not_quite_level_is_one_number() {
    let spans = helvetica(
        "BT /F1 10 Tf 200 700 Td (99.00) Tj 1 0 0 1 111.12 700 Tm (.50) Tj 1 0 0 1 20 700 Tm (Total amount) Tj \
         1 0 0 1 100 699.4 Tm (12) Tj ET",
    );
    assert_eq!(texts(&spans), ["99.00", "12.50", "Total amount"]);
    assert!(is_certain(&spans));
}

/// `/X` holds the second part of the amount.
#[test]
fn a_number_is_joined_across_a_form() {
    let resources = format!("/Font << /F1 {HELVETICA} >> /XObject << /X 5 0 R >>");
    let content = "BT /F1 10 Tf 20 700 Td (Total amount 41) Tj ET /X Do";
    let x = 20.0 + 10.0 * (0.611 + 0.222 + 0.833 + 4.0 * 0.278 + 8.0 * DIGIT);
    for (gap, expected) in [
        (0.0, vec!["Total amount 411.17"]),
        (3.0, vec!["Total amount 41", "1.17"]),
    ] {
        let amount = format!("BT /F1 10 Tf {} 700 Td (1.17) Tj ET", x + gap);
        let spans = text_layer(&pdf(&resources, content, &[form("", &amount)]));
        assert_eq!(texts(&spans), expected);
    }
}

/// The parts are not painted from left to right.
#[test]
fn the_order_of_painting_does_not_matter() {
    let spans = helvetica(
        "BT /F1 10 Tf 200 700 Td (.17) Tj 1 0 0 1 183.32 700 Tm (411) Tj 1 0 0 1 20 700 Tm (Total amount) Tj ET",
    );
    assert_eq!(texts(&spans), ["411.17", "Total amount"]);
    assert!(is_certain(&spans));
}

#[rstest]
#[case::another_line("0 -3 Td", &["12", "50"])]
#[case::raised("6.12 0 Td 4 Ts", &["12", "50"])]
#[case::turned("0 1 -1 0 31.12 600 Tm", &["12", "50"])]
fn text_that_is_not_on_one_line_is_not_joined(#[case] place: &str, #[case] expected: &[&str]) {
    let spans = helvetica(&format!(
        "BT /F1 10 Tf 20 700 Td (Total amount) Tj 0 -100 Td (12) Tj {place} (50) Tj ET"
    ));
    assert_eq!(texts(&spans)[1..], *expected);
}

/// The smaller cents of a price stand on the same line.
#[test]
fn a_change_of_the_font_size_does_not_split_a_number() {
    let spans = helvetica("BT /F1 20 Tf 20 700 Td (Total amount 12) Tj /F1 10 Tf (.50) Tj ET");
    assert_eq!(texts(&spans), ["Total amount 12.50"]);
}

#[rstest]
#[case::narrow_blank("-2 Tw (Item 2 100.00) Tj", "Item 2 100.00", false)]
#[case::less_narrow("-1.5 Tw (Item 2 100.00) Tj", "Item 2 100.00", true)]
#[case::blank_without_width(
    "(Total amount 7) Tj -2.6 Tw (2. 5) Tj 0 Tw (0) Tj",
    "Total amount 72.50",
    true
)]
#[case::spaced_words("3 Tc (Total 72.50) Tj", "Total 72.50", true)]
#[case::pair_of_letters("(Total amount) Tj 3 Tc (ab) Tj 0 Tc (c) Tj", "Total amounta bc", true)]
#[case::pair_of_digits("(Total amount: ) Tj 3 Tc (12) Tj", "Total amount: 1 2", false)]
#[case::pair_then_the_rest(
    "3 Tc (Total amount: ) Tj [(72) 20 (.50)] TJ",
    "Total amount: 72.50",
    false
)]
#[case::gap_before_cents("[(Total 12.) -300 (50)] TJ", "Total 12. 50", false)]
#[case::gap_before_a_group("[(Total 1) -300 (160.00)] TJ", "Total 1 160.00", false)]
#[case::gap_in_a_group_of_two_strings(
    "[(Total 1) -300 (160)] TJ (.00) Tj",
    "Total 1 160.00",
    false
)]
#[case::gap_in_a_date("[(Total of May 5,) -300 (2026)] TJ", "Total of May 5, 2026", true)]
#[case::gaps_in_a_date_with_points(
    "[(Praha, 31.) -300 (12.) -300 (2026)] TJ",
    "Praha, 31. 12. 2026",
    true
)]
#[case::written_blank_before_a_group("(Item 1 160.00) Tj", "Item 1 160.00", true)]
fn spacing_does_not_change_a_number_in_silence(
    #[case] shows: &str,
    #[case] expected: &str,
    #[case] certain: bool,
) {
    let spans = helvetica(&format!("BT /F1 10 Tf 20 700 Td {shows} ET"));
    assert_eq!(texts(&spans), [expected]);
    assert_eq!(is_certain(&spans), certain);
}

/// Without widths the end of "2" is a guess, so what follows is not joined.
#[test]
fn a_font_that_states_no_widths_is_not_trusted() {
    let font = "<< /Type /Font /Subtype /TrueType /BaseFont /Unknown /Encoding /WinAnsiEncoding >>";
    let content = "BT /F1 10 Tf 20 700 Td (Total amount 41) Tj 76 0 Td (1.17) Tj ET";
    let spans = text_layer(&pdf(&format!("/Font << /F1 {font} >>"), content, &[]));
    assert_eq!(texts(&spans), ["Total amount 41", "1.17"]);
    assert!(!is_certain(&spans));
}

/// Shows each character of `text` once for each `(x, y)` in `offsets`, `advance` apart. The font size is 10.
fn show_each(text: &str, advance: f32, offsets: &[(f32, f32)]) -> Vec<docula_core::SpatialSpan> {
    let mut content = "BT /F1 10 Tf 20 750 Td (Acme invoice) Tj ".to_string();
    for (character, i) in text.chars().zip(0_u8..) {
        for (x, y) in offsets {
            let x = 20.0 + f32::from(i) * advance + x;
            content += &format!("1 0 0 1 {x} {} Tm ({character}) Tj ", 700.0 + y);
        }
    }
    helvetica(&(content + "ET"))
}

/// Some writers make bold text by painting each character again, a little beside itself.
#[rstest]
#[case::to_the_right(&[(0.0, 0.0), (0.3, 0.0)])]
#[case::to_the_left(&[(0.0, 0.0), (-0.3, 0.0)])]
#[case::on_the_same_place(&[(0.0, 0.0), (0.0, 0.0)])]
#[case::down(&[(0.0, 0.0), (0.2, -0.2)])]
#[case::four_times(&[(0.0, 0.0), (0.3, 0.0), (0.0, 0.3), (0.3, 0.3)])]
fn a_character_painted_twice_is_one(
    #[case] offsets: &[(f32, f32)],
    #[values("4411755", "noon")] text: &str,
) {
    let spans = show_each(text, 5.6, offsets);
    assert_eq!(texts(&spans), ["Acme invoice", text]);
    assert!(is_certain(&spans));
}

/// The digits of Helvetica are 5.56 wide.
#[rstest]
#[case::set_tightly(4.6, true)]
#[case::overlapping(3.4, false)]
#[case::half_over_each_other(2.0, false)]
#[case::nearly_on_top(1.2, false)]
fn equal_digits_side_by_side_are_not_lost(#[case] advance: f32, #[case] certain: bool) {
    let spans = show_each("11", advance, &[(0.0, 0.0)]);
    assert_eq!(texts(&spans)[1..].concat(), "11");
    assert_eq!(is_certain(&spans), certain);
}

/// One of them may have replaced the other.
#[test]
fn different_digits_on_one_place_are_marked() {
    let content = "BT /F1 10 Tf 20 700 Td (Acme invoice) Tj 0 -20 Td (1) Tj 0.2 0 Td (2) Tj ET";
    let spans = helvetica(content);
    assert!(!is_certain(&spans), "{spans:?}");
}

/// Where the second "1" stands is not known if the font does not say how wide the first one is.
#[test]
fn equal_digits_of_a_font_without_widths_are_not_lost() {
    let font = "<< /Type /Font /Subtype /TrueType /BaseFont /Unknown /Encoding /WinAnsiEncoding >>";
    let content = "BT /F1 10 Tf 20 700 Td (Total amount 411) Tj ET";
    let spans = text_layer(&pdf(&format!("/Font << /F1 {font} >>"), content, &[]));
    assert_eq!(texts(&spans), ["Total amount 411"]);
}
