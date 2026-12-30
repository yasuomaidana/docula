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
#[case::quantity_and_sum("7501055300075 COCA COLA 2 37.00 74.00")]
#[case::quantity_before_the_name("7501055300075 2 COCA COLA 74.00")]
#[case::name_with_a_digit("7501055300075 7UP 600ML 18.00")]
#[case::digit_in_the_middle("7501055300075 H2O 1 L 18.00")]
#[case::short_word("7501055300075 EL PAN 18.00")]
#[case::hyphen("7501055300075 T-SHIRT $199.00")]
#[case::pack("7501055300075 JABON 12/24 37.00")]
#[case::weight("7501055300075 JAMON 0.350 KG 1,137.00")]
#[case::bread("7501055300075 PAN BIMBO 45.50")]
#[case::potatoes("4006381333931 Kartoffeln 2,49")]
#[case::spice("4006381333931 CARDAMOMO 2,49")]
#[case::pan("4006381333931 MASTERCHEF 24,90")]
#[case::toothpaste("7501055300075 COLGATE TOTAL 37.00")]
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
#[case::long_number_next_to_it("7501055300075 123 COCA COLA 74.00")]
#[case::quantity_behind_a_number_like_a_card("4006381333931 2 Textmarker 1,29")]
#[case::another_long_number("7501055300075 COCA COLA 37.00 6011787504551646962")]
#[case::card_with_points("7501055300075 COCA COLA 4111.1111.1111.1111 37.00")]
#[case::card_with_hard_spaces("7501055300075 COCA COLA 4111\u{a0}1111\u{a0}1111\u{a0}1111")]
#[case::card_in_small_groups("7501055300075 COCA COLA 411 111 111 111 111 1 37.00")]
#[case::part_of_a_card("7501055300075 COCA COLA 4111 1111 37.00")]
#[case::card_with_a_letter("7501055300075 COCA COLA 41l1 1111 1111 1111 37.00")]
#[case::name_at_the_digits("7501055300075 COCA COLA VISA4111 37.00")]
#[case::full_date("7501055300075 JOHN SMITH 12/2027 37.00")]
#[case::payment("4006381333931 COMPRA 137.00")]
#[case::sum("4006381333931 TOTAL 37.00")]
#[case::german_amount("4006381333931 BETRAG 37.00")]
#[case::german_sum("4006381333931 SUMME 37.00")]
#[case::german_paid("4006381333931 GEZAHLT 37.00")]
#[case::cash("4006381333931 EFECTIVO 37.00")]
#[case::charge("4006381333931 CARGO 37.00")]
#[case::short_for_credit_card("4006381333931 TDC 37.00")]
#[case::carnet("4006381333931 CARNET 37.00")]
#[case::visa_electron("4006381333931 VISAELECTRON 37.00")]
#[case::expiry_date_of_a_card("4006381333931 JOHN SMITH 12/27 37.00")]
#[case::digits_before("622202 7501055300075 COCA COLA 37.00")]
#[case::in_groups("7501 0553 00075 COCA COLA 37.00")]
#[case::short_word("7501055300075 X 37.00")]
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

/// One in ten article numbers passes the check of card numbers by chance. That says something only about a number that
/// begins like a card.
#[rstest]
#[case::no_card_begins_so("75010", "COCA COLA 37.00", false)]
#[case::without_a_price("75010", "COCA COLA", true)]
#[case::like_a_card("40063", "Textmarker 1,29", true)]
fn a_number_that_passes_both_checks(
    #[case] prefix: &str,
    #[case] name: &str,
    #[case] is_censored: bool,
) {
    let both: Vec<String> = (0..2_000)
        .map(|n| article(&format!("{prefix}{n:07}")))
        .filter(|number| *number == card(&number[..12]))
        .collect();
    assert!((150..250).contains(&both.len()), "{}", both.len());
    for number in both {
        let line = format!("{number} {name}");
        assert_eq!(censors(&line), is_censored, "{line}");
        assert_eq!(is_doubtful(&line), is_censored, "{line}");
    }
}

/// Numbers that look random and are the same in every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 24) % limit as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn digits(&mut self, prefix: &str, length: usize) -> String {
        let mut digits = prefix.to_string();
        while digits.len() < length {
            digits += &self.below(10).to_string();
        }
        digits
    }

    /// A card number of 13 to 19 digits. One in two has a misread digit.
    fn card(&mut self) -> String {
        let prefixes = [
            "4", "34", "37", "30", "36", "38", "51", "55", "2221", "2720", "50", "56", "6011",
            "62", "6304", "65", "67",
        ];
        let (prefix, length) = (self.pick(&prefixes), 12 + self.below(7));
        let mut number = card(&self.digits(prefix, length));
        if self.below(2) == 0 {
            let at = self.below(number.len());
            let other = self.below(10).to_string();
            number.replace_range(at..=at, &other);
        }
        number
    }

    /// The digits in one group, in groups of four or in random groups.
    fn spaced(&mut self, digits: &str) -> String {
        let separators = [
            " ", "-", "  ", ".", "/", "\t", "_", "\u{a0}", "\u{2009}", "\u{2011}", "–",
        ];
        let (separator, form) = (self.pick(&separators), self.below(3));
        let mut text = String::new();
        let mut left = 4;
        for digit in digits.chars() {
            if left == 0 {
                text += separator;
                left = if form == 1 { 4 } else { 1 + self.below(6) };
            }
            text.push(digit);
            left -= usize::from(form != 0);
        }
        text
    }
}

/// The change may never let through a line that was censored before and holds a card number. `#` stands for the card,
/// `@` for an article number.
#[test]
fn no_line_with_a_card_number_is_released() {
    let behind_an_article = [
        "@ COCA COLA 37.00 #",
        "@ COCA COLA # 37.00",
        "@ # COCA COLA 37.00",
        "@ 2 COCA COLA # 37.00",
        "@ COCA COLA 600ML 2 37.00 74.00 #",
        "@ COCA COLA #",
        "@ 7UP # 37.00",
        "@ COCA COLA # MARIA LOPEZ 37.00",
        "@ COCA COLA 37.00\n#",
        "@ COCA COLA 37.00 | # | 12/27",
        "# @ COCA COLA 37.00",
    ];
    let alone = [
        "#",
        "# MARIA LOPEZ",
        "# MARIA LOPEZ 37.00",
        "# COCA COLA 37.00",
        "# COMPRA 137.00",
        "# VISA 37.00",
        "PAN # 37.00",
        "2 # COCA COLA 37.00",
        "# 2 COCA COLA 37.00",
        "MARIA LOPEZ # 12/27",
    ];
    let before = Regex::new(r"\b(?:\d[ -]*?){13,16}\b").expect("pattern");
    let mut numbers = Numbers(1);
    let (mut censored, mut misread) = (0, 0);
    for round in 0..60_000 {
        let number = numbers.card();
        let is_alone = round % 2 == 0;
        let form = if is_alone {
            numbers.pick(&alone)
        } else {
            numbers.pick(&behind_an_article)
        };
        let ean = article(&numbers.digits("750", 12));
        let line = form
            .replace('#', &numbers.spaced(&number))
            .replace('@', &ean);
        if !before.is_match(&line) {
            continue;
        }
        if censors(&line) {
            censored += 1;
            continue;
        }
        // The one case that is known: a misread card of 13 digits that is a valid EAN-13 by chance.
        assert!(is_alone && number.len() == 13, "{line}");
        assert_eq!(number, article(&number[..12]), "{line}");
        assert_ne!(number, card(&number[..12]), "{line}");
        misread += 1;
    }
    assert!(censored > 40_000, "{censored}");
    assert!(misread < 60, "{misread}");
}

/// The end of a card number that OCR cut in two can look like an article number.
#[rstest]
#[case::same_row("622202", (0.1, 0.50, 0.2, 0.53), true)]
#[case::same_row_behind_a_word("Tarjeta 6222 02", (0.1, 0.50, 0.2, 0.53), true)]
#[case::row_above("PAN 622-", (0.6, 0.46, 0.9, 0.49), true)]
#[case::label_without_a_blank("PAN:621700", (0.3, 0.46, 0.9, 0.49), true)]
#[case::abbreviation("No.621700", (0.3, 0.46, 0.9, 0.49), true)]
#[case::colon_behind("621700:", (0.3, 0.46, 0.9, 0.49), true)]
#[case::point_behind("PAN 621700.", (0.3, 0.46, 0.9, 0.49), true)]
#[case::bracket_behind("(621700)", (0.3, 0.46, 0.9, 0.49), true)]
#[case::star_behind("621700*", (0.3, 0.46, 0.9, 0.49), true)]
#[case::card_behind("621700 VISA", (0.3, 0.46, 0.9, 0.49), true)]
#[case::points_between("6217.0.0", (0.3, 0.46, 0.9, 0.49), true)]
#[case::name_of_a_card_above("Tarjeta VISA", (0.3, 0.46, 0.9, 0.49), true)]
#[case::wide_rows("621700", (0.3, 0.42, 0.9, 0.45), true)]
#[case::date_above("12/10/2026", (0.3, 0.46, 0.9, 0.49), false)]
#[case::time_above("Hora 12:30", (0.3, 0.46, 0.9, 0.49), false)]
#[case::price_and_currency_above("37.00 MXN", (0.3, 0.46, 0.9, 0.49), false)]
#[case::thousands("1.000", (0.3, 0.46, 0.9, 0.49), false)]
#[case::three_decimals("0.350", (0.3, 0.46, 0.9, 0.49), false)]
#[case::thousands_and_currency("$1.290", (0.3, 0.46, 0.9, 0.49), false)]
#[case::thousands_with_comma("1,290", (0.3, 0.46, 0.9, 0.49), false)]
#[case::thousands_and_cents("12,999.00", (0.3, 0.46, 0.9, 0.49), false)]
#[case::german_thousands_and_cents("1.137,00", (0.3, 0.46, 0.9, 0.49), false)]
#[case::one_decimal("37.0", (0.3, 0.46, 0.9, 0.49), false)]
#[case::year_and_month("2026-12", (0.3, 0.46, 0.9, 0.49), false)]
#[case::dash_before_two_digits("6217-00", (0.3, 0.46, 0.9, 0.49), true)]
#[case::slash_before_two_digits("6217/00", (0.3, 0.46, 0.9, 0.49), true)]
#[case::word_above("PAN BIMBO", (0.3, 0.46, 0.9, 0.49), false)]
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
        CensorPattern::new("card", default.regex().as_str(), default.action()).expect("pattern");
    assert!(custom.is_match(ARTICLE));
    assert!(!default.is_match(ARTICLE));
}
