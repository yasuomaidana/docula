//! Reading printed amounts as fixed-point integers. Nothing here goes through floating point.

use fair_split::Scaled;

/// An amount or a quantity in ten-thousandths, held in an `i64`.
pub type Money = Scaled<10_000>;

/// One, and half a cent, in ten-thousandths.
const ONE: i128 = 10_000;
const HALF_CENT: i128 = 50;

/// The character that separates the decimals in a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecimalMark {
    Point,
    Comma,
}

impl DecimalMark {
    const fn of(separator: char) -> Self {
        if separator == ',' {
            Self::Comma
        } else {
            Self::Point
        }
    }

    /// The mark every unmistakable number agrees on, or `None` when they are absent or disagree.
    ///
    /// Give it the words where amounts stand, at the right end of the rows. A number below one can object but
    /// not decide, because `0,75` is as likely the size of a bottle.
    pub(super) fn agreed<'a>(words: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut seen = None;
        let mut decided = false;
        for word in words {
            let number = strip_currency(word);
            let Some(mark) = evident_mark(number) else {
                continue;
            };
            if seen.is_some_and(|seen| seen != mark) {
                return None;
            }
            seen = Some(mark);
            decided |= !number.trim_start_matches('-').starts_with('0');
        }
        seen.filter(|_| decided)
    }
}

/// Currency signs and codes that may stand next to an amount.
const CURRENCIES: [&str; 12] = [
    "$", "€", "£", "MXN", "USD", "EUR", "CHF", "GBP", "M.N.", "MN", "US$", "MX$",
];

/// True for a word that only names a currency, such as `CHF` or `CHF:`.
pub(super) fn is_currency(word: &str) -> bool {
    let word = word.trim_end_matches(':');
    CURRENCIES
        .iter()
        .any(|known| word.eq_ignore_ascii_case(known))
}

/// Whether a word directly in front of an amount may be a part of it, so that the amount alone would be wrong:
/// a group of digits (`1 234.50`), a minus or a currency sign.
pub(super) fn may_belong_to(amount: &str, before: &str) -> bool {
    if before.contains(['$', '€', '£']) || before.ends_with(['-', '–', '—', '−', '~']) {
        return true;
    }
    if before.contains(char::is_alphabetic) {
        // `TOTAL:1 234.50` or `l 234.50`: only a group of three digits can continue a number.
        let digits = strip_currency(amount)
            .bytes()
            .take_while(u8::is_ascii_digit);
        let may_be_group =
            before.ends_with(|c: char| c.is_ascii_digit()) || before.chars().count() == 1;
        return may_be_group && digits.count() == 3;
    }
    let rate = before.trim_end_matches([')', ':']).ends_with('%');
    !rate
}

/// Marks that only fill the space between a label and its amount: `:` or `....`. A single point may be a part of
/// the amount.
pub(super) fn is_leader(word: &str) -> bool {
    word != "." && word.chars().all(|c| ".:=_·…*".contains(c))
}

/// True for a number printed with exactly two decimals. With more it is a unit price or a misread thousand, with
/// fewer it may have lost its last digit.
pub(super) fn has_cents(word: &str) -> bool {
    let number = strip_currency(word).trim_end_matches('-');
    number
        .rfind(['.', ','])
        .is_some_and(|mark| number.len() - mark == 3)
}

fn strip_currency(word: &str) -> &str {
    let word = word.trim_end_matches(':');
    let word = CURRENCIES
        .iter()
        .find_map(|sign| word.strip_prefix(sign))
        .unwrap_or(word);
    CURRENCIES
        .iter()
        .find_map(|sign| word.strip_suffix(sign))
        .unwrap_or(word)
}

/// The decimal mark of a number that can only be read one way: two different separators, or exactly two
/// digits after a single one.
fn evident_mark(number: &str) -> Option<DecimalMark> {
    let number = number.trim_matches('-');
    if !number
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    let last = number.rfind(['.', ','])?;
    let mark = number[last..].chars().next()?;
    let other = if mark == ',' { '.' } else { ',' };
    let single = number.matches(mark).count() == 1;
    let two_digits = number.len() - last == 3;
    (single && last > 0 && (two_digits || number.contains(other))).then(|| DecimalMark::of(mark))
}

/// Reads a printed amount: digits with a decimal part, optionally with thousands separators, a sign, and a
/// currency attached. Whole numbers are not amounts, because item numbers and postcodes look the same.
///
/// A number such as `1,234`, which is either a thousand or a bit more than one, is read with the
/// document's `mark`, and not at all when that is unknown.
pub(super) fn parse_amount(word: &str, mark: Option<DecimalMark>) -> Option<Money> {
    let word = strip_currency(word);
    let (negative, number) = match (word.strip_prefix('-'), word.strip_suffix('-')) {
        (Some(rest), None) => (true, strip_currency(rest)),
        (None, Some(rest)) => (true, rest),
        (None, None) => (false, word),
        (Some(_), Some(_)) => return None,
    };
    let mark = evident_mark(number).or(mark)?;
    let (point, group) = match mark {
        DecimalMark::Point => ('.', ','),
        DecimalMark::Comma => (',', '.'),
    };
    let (whole, decimals) = number.split_once(point)?;
    let value = fixed_point(&ungroup(whole, group)?, decimals)?;
    if negative {
        value.checked_neg().ok()
    } else {
        Some(value)
    }
}

/// Reads a quantity: a whole number, or a decimal such as a weight.
pub(super) fn parse_quantity(word: &str, mark: Option<DecimalMark>) -> Option<Money> {
    let digits = !word.is_empty() && word.len() <= 4 && word.bytes().all(|b| b.is_ascii_digit());
    let value = if digits {
        fixed_point(word, "")
    } else {
        parse_amount(word, mark)
    };
    value.filter(|quantity| quantity.value() > 0)
}

/// Whether a unit price fits the amount within half a cent, because some tills round 31.465 up and others down.
/// Without a quantity only a single piece can be checked.
pub(super) fn multiplies(quantity: Option<Money>, unit: Money, amount: Money) -> bool {
    let Some(quantity) = quantity else {
        return unit == amount;
    };
    let exact = i128::from(quantity.value()) * i128::from(unit.value());
    let printed = i128::from(amount.value()) * ONE;
    (exact - printed).abs() <= HALF_CENT * ONE
}

/// Whether `tax` is `percent` of `base` within half a cent, when it is added to `base`.
pub(super) fn is_added_tax(base: Money, percent: Money, tax: Money) -> bool {
    is_share(base, percent, 100 * ONE, tax)
}

/// Whether `tax` is `percent` of what is left of `gross` without it, within half a cent.
pub(super) fn is_included_tax(gross: Money, percent: Money, tax: Money) -> bool {
    is_share(gross, percent, 100 * ONE + i128::from(percent.value()), tax)
}

/// Whether `part / whole` of `amount` is `share` within half a cent.
fn is_share(amount: Money, part: Money, whole: i128, share: Money) -> bool {
    let exact = i128::from(amount.value()) * i128::from(part.value());
    let printed = i128::from(share.value()) * whole;
    (exact - printed).abs() <= HALF_CENT * whole
}

/// Removes thousands separators, which must split the number into groups of three.
fn ungroup(whole: &str, group: char) -> Option<String> {
    let mut parts = whole.split(group);
    let first = parts.next()?;
    let mut digits = first.to_string();
    let grouped = whole.contains(group);
    for part in parts {
        if part.len() != 3 {
            return None;
        }
        digits.push_str(part);
    }
    (!grouped || (1..=3).contains(&first.len())).then_some(digits)
}

fn fixed_point(whole: &str, decimals: &str) -> Option<Money> {
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(decimals) || decimals.len() > 4 {
        return None;
    }
    let value: i64 = format!("{whole}{decimals:0<4}").parse().ok()?;
    Money::new(value).ok()
}

#[cfg(test)]
mod tests {
    use super::DecimalMark::{Comma, Point};
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::plain("12.50", None, Some(125_000))]
    #[case::comma("7,50", None, Some(75_000))]
    #[case::currency("$615.96", None, Some(6_159_600))]
    #[case::code_after("18.50CHF:", None, Some(185_000))]
    #[case::grouped("1,234.56", None, Some(12_345_600))]
    #[case::grouped_comma("1.234.567,8", None, Some(12_345_678_000))]
    #[case::leading_minus("-$5.00", None, Some(-50_000))]
    #[case::trailing_minus("5.00-", None, Some(-50_000))]
    #[case::weight("0.535", Some(Point), Some(5_350))]
    #[case::thousand_or_one("1,234", None, None)]
    #[case::one_and_a_bit("1,234", Some(Comma), Some(12_340))]
    #[case::thousand_without_decimals("1,234", Some(Point), None)]
    #[case::bad_groups("12,34.56", None, None)]
    #[case::ungrouped_head("1234,567.89", None, None)]
    #[case::letter_for_digit("6,0I", None, None)]
    #[case::percent("16.00%", None, None)]
    #[case::whole("76000", Some(Point), None)]
    #[case::date("30.07.2007", Some(Point), None)]
    #[case::no_whole_part(".50", Some(Point), None)]
    #[case::too_large("99999999999999999.00", None, None)]
    fn reads_amounts(
        #[case] word: &str,
        #[case] mark: Option<DecimalMark>,
        #[case] expected: Option<i64>,
    ) {
        assert_eq!(parse_amount(word, mark).map(Money::value), expected);
    }

    #[rstest]
    #[case("2", Some(20_000))]
    #[case("0", None)]
    #[case("0.535", Some(5_350))]
    #[case("750105", None)]
    #[case("", None)]
    fn reads_quantities(#[case] word: &str, #[case] expected: Option<i64>) {
        assert_eq!(
            parse_quantity(word, Some(Point)).map(Money::value),
            expected
        );
    }

    #[rstest]
    #[case(&["12.50", "1,234"], Some(Point))]
    #[case(&["7,50", "14,00"], Some(Comma))]
    #[case(&["7,50", "0.00"], None)]
    #[case(&["1,234", "tel. 033"], None)]
    #[case::a_size(&["0,75"], None)]
    #[case::a_size_among_prices(&["0,75", "7,00"], Some(Comma))]
    fn finds_the_mark_of_a_document(#[case] words: &[&str], #[case] expected: Option<DecimalMark>) {
        assert_eq!(DecimalMark::agreed(words.iter().copied()), expected);
    }

    #[rstest]
    #[case::group("234.50", "1", true)]
    #[case::signed_group("234.50", "$1", true)]
    #[case::apostrophe("234.50", "1'", true)]
    #[case::group_joined_to_the_label("234.50", "TOTAL:1", true)]
    #[case::name_with_a_number("34.50", "nr.2", false)]
    #[case::minus("5.00", "-", true)]
    #[case::rate("16.00", "(16%):", false)]
    #[case::lone_point("50.00", ".", true)]
    #[case::name("234.50", "Laptop", false)]
    fn finds_parts_of_an_amount(
        #[case] amount: &str,
        #[case] before: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(may_belong_to(amount, before), expected);
    }

    #[rstest]
    #[case::added(1_000_000, 160_000, 160_000, [true, false])]
    #[case::included(1_000_000, 160_000, 137_900, [false, true])]
    #[case::a_cent_off(1_000_000, 160_000, 138_000, [false, false])]
    fn checks_a_tax(
        #[case] base: i64,
        #[case] percent: i64,
        #[case] tax: i64,
        #[case] fits: [bool; 2],
    ) {
        let [base, percent, tax] = [base, percent, tax].map(|v| Money::new(v).unwrap());
        let added = is_added_tax(base, percent, tax);
        assert_eq!([added, is_included_tax(base, percent, tax)], fits);
    }
}
