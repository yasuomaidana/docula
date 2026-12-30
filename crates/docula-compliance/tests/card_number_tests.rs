//! Card numbers are censored in every usual form. Only a sure article number (EAN-13) in front of its article is not.

use docula_compliance::{CensorPattern, ComplianceRedactor};
use docula_core::{BoundingBox, SpatialSpan};
use image::RgbaImage;
use regex::Regex;
use rstest::rstest;
use std::sync::LazyLock;

const ARTICLE: &str = "7501055300075 COCA COLA 600ML 37.00";

/// `digits` in groups of these sizes, such as `4-6-5`.
fn grouped(digits: &str, sizes: &str, separator: &str) -> String {
    let mut rest = digits;
    let mut groups = Vec::new();
    for size in sizes.split('-').map(|size| size.parse().expect("size")) {
        let (group, tail) = rest.split_at(size);
        groups.push(group);
        rest = tail;
    }
    assert!(rest.is_empty(), "sizes do not cover {digits}");
    groups.join(separator)
}

fn doubles_to(digit: u32) -> u32 {
    let doubled = digit * 2;
    doubled / 10 + doubled % 10
}

/// Appends the check digit of a card number.
fn card(body: &str) -> String {
    let digits = body.chars().rev().filter_map(|c| c.to_digit(10));
    let sum: u32 = digits
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { doubles_to(d) } else { d })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

/// Appends the check digit of an article number.
fn article(body: &str) -> String {
    let digits = body.chars().filter_map(|c| c.to_digit(10));
    let sum: u32 = digits
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { d } else { 3 * d })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

/// Building one compiles its patterns, which takes long in a test build.
static REDACTOR: LazyLock<ComplianceRedactor> = LazyLock::new(ComplianceRedactor::default);

fn censors(text: &str) -> bool {
    REDACTOR.censors(text)
}

fn is_doubtful(text: &str) -> bool {
    REDACTOR.is_doubtful(text)
}

#[rstest]
#[case::visa_13("422222222222", &["13", "4-3-3-3", "4-4-5"])]
#[case::diners_14("3056930902590", &["14", "4-6-4", "4-4-4-2"])]
#[case::amex_15("37828224631000", &["15", "4-6-5", "4-4-4-3"])]
#[case::visa_16("411111111111111", &["16", "4-4-4-4", "8-8", "6-10", "13-3", "3-13"])]
#[case::mastercard_16("555555555555444", &["16", "4-4-4-4"])]
#[case::maestro_17("6304123456789012", &["4-4-4-5", "4-4-4-4-1"])]
#[case::maestro_18("63041234567890123", &["4-4-4-4-2", "4-14"])]
#[case::unionpay_19("622202020011234567", &["6-13", "4-4-4-4-3"])]
fn card_numbers_are_censored_in_every_usual_form(
    #[case] body: &str,
    #[case] groupings: &[&str],
    #[values(" ", "-", "  ", " - ")] separator: &str,
    #[values(
        "{}",
        "Card {}",
        "Tarjeta: {} VISA",
        "{} JOHN SMITH 12/27",
        "{} COCA COLA 37.00",
        "({})",
        "No.{}.",
        "{} 37.00",
        "7501055300075 COCA COLA {}",
        "7501055300075 COCA COLA 37.00\n{}"
    )]
    line: &str,
) {
    for sizes in groupings {
        let text = line.replace("{}", &grouped(&card(body), sizes, separator));
        assert!(censors(&text), "{text}");
    }
}

#[rstest]
#[case::price_in_the_line(ARTICLE)]
#[case::blanks_around("  7501055300075   COCA COLA 37.00 ")]
#[case::without_price("7501055300075 COCA COLA")]
#[case::like_a_card_but_with_a_price("4006381333931 Textmarker gelb 1,29")]
#[case::price_and_tax_letter("4006381333931 Textmarker 1,29 A")]
fn an_article_number_in_front_of_its_article_is_not_censored(#[case] line: &str) {
    assert!(!censors(line));
    assert!(!is_doubtful(line));
    assert!(REDACTOR.has_text_beside_matches(line));
}

#[rstest]
#[case::check_digit_of_neither("7501055300076 COCA COLA 37.00")]
#[case::alone("7501055300075")]
#[case::behind_its_article("COCA COLA 7501055300075 37.00")]
#[case::price_next_to_it("7501055300075 37.00")]
#[case::quantity_next_to_it("7501055300075 2 COCA COLA 74.00")]
#[case::digits_before("622202 7501055300075 COCA COLA 37.00")]
#[case::in_groups("7501 0553 00075 COCA COLA 37.00")]
#[case::short_word("7501055300075 MX 37.00")]
#[case::names_a_card("7501055300075 VISA 37.00")]
#[case::names_a_card_later("7501055300075 PAGO CON TARJETA 37.00")]
#[case::expiry_date("7501055300075 JOHN SMITH 12/27")]
#[case::like_a_card_without_a_price("4006381333931 Textmarker gelb")]
#[case::misread_card("4111 1111 1111 1112")]
#[case::other_digits("７５０１０５５３０００７５ COCA COLA 37.00")]
fn a_number_in_doubt_is_censored_and_named_doubtful(#[case] line: &str) {
    assert!(censors(line));
    assert!(is_doubtful(line));
}

#[rstest]
#[case::card("4111 1111 1111 1111")]
#[case::card_and_amount("3782 822463 10005 5.00")]
#[case::longer_than_the_pattern("6304 1234 5678 9012 8")]
#[case::iban("ES9121000418450200051332")]
#[case::no_match("Total 37.00")]
fn a_clear_case_is_not_doubtful(#[case] line: &str) {
    assert!(!is_doubtful(line));
}

/// One in ten article numbers passes the check of card numbers by chance.
#[test]
fn a_number_that_passes_both_checks_is_censored_and_doubtful() {
    let both: Vec<String> = (0..2_000)
        .map(|n| article(&format!("75010{n:07}")))
        .filter(|number| *number == card(&number[..12]))
        .collect();
    assert!((150..250).contains(&both.len()), "{}", both.len());
    for number in both {
        let line = format!("{number} COCA COLA 37.00");
        assert!(censors(&line) && is_doubtful(&line), "{line}");
    }
}

/// Everything that the pattern matched before is censored, except for sure article numbers.
#[test]
fn nothing_else_is_released() {
    let before = Regex::new(r"\b(?:\d[ -]*?){13,16}\b").expect("pattern");
    let mut state = 1_u64;
    let mut released = 0;
    for _ in 0..5_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let digits = format!("{:013}", (state >> 16) % 10_000_000_000_000);
        for line in ["{}", "{} COCA COLA 37.00", "{} 111 JOHN", "12 {} JOHN 1.00"] {
            let line = line.replace("{}", &digits);
            assert!(before.is_match(&line));
            if !censors(&line) {
                released += 1;
                assert!(line.ends_with(" COCA COLA 37.00"), "{line}");
                assert_eq!(digits, article(&digits[..12]));
                assert_ne!(digits, card(&digits[..12]));
            }
        }
    }
    assert!((350..550).contains(&released), "{released}");
}

/// The end of a card number that OCR cut in two can look like an article number.
#[rstest]
#[case::same_row("622202", (0.1, 0.50, 0.2, 0.53), true)]
#[case::same_row_behind_a_word("Tarjeta 6222 02", (0.1, 0.50, 0.2, 0.53), true)]
#[case::row_above("PAN 622-", (0.6, 0.46, 0.9, 0.49), true)]
#[case::price_above("COCA COLA 137.00", (0.3, 0.46, 0.9, 0.49), false)]
#[case::quantity_on_the_row("12", (0.1, 0.50, 0.2, 0.53), false)]
#[case::far_above("Folio 622202", (0.1, 0.10, 0.3, 0.13), false)]
#[case::row_below("622202", (0.3, 0.54, 0.4, 0.57), false)]
#[case::right_of_it("622202", (0.92, 0.50, 0.98, 0.53), false)]
fn digits_in_front_of_an_article_number_keep_it_censored(
    #[case] text: &str,
    #[case] (x0, y0, x1, y1): (f32, f32, f32, f32),
    #[case] is_censored: bool,
    #[values(false, true)] reversed: bool,
) {
    let span = |text: &str, bbox| SpatialSpan::new(text.to_string(), bbox, 0, 0.99).expect("span");
    let line = span(
        ARTICLE,
        BoundingBox::from_coords_clamped(0.3, 0.50, 0.9, 0.53),
    );
    let other = span(text, BoundingBox::from_coords_clamped(x0, y0, x1, y1));
    let mut spans = vec![other, line.clone()];
    if reversed {
        spans.reverse();
    }
    assert_eq!(REDACTOR.censors_span(&line, &spans), is_censored);
    REDACTOR.auto_censor(&mut RgbaImage::new(100, 100), &mut spans);
    assert_eq!(!spans.contains(&line), is_censored);
}

/// A pattern of the user matches as it is written.
#[test]
fn a_custom_pattern_knows_no_article_numbers() {
    let default = CensorPattern::default_credit_card();
    let custom =
        CensorPattern::new("card", default.regex.as_str(), default.action).expect("pattern");
    assert!(custom.is_match(ARTICLE));
    assert!(!default.is_match(ARTICLE));
}
