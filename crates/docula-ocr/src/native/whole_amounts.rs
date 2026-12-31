//! Whole amounts on a page whose other amounts have small cents.
//!
//! The network can read "8" and a small raised "90" as "890", and be sure of it. Where the print is blurred, or the font
//! has figures of several heights, the sizes of the digits do not always show it. The other rows of the page do.

use super::geometry::Quad;
use super::page::OcrPage;
use docula_core::BoundingBox;
use docula_core::layout::CURRENCIES;

/// So many other rows with small cents make a whole amount doubtful.
const MIN_ROWS: usize = 2;
/// Two lines with a smaller gap than this, in parts of the height of the second, have no blank between them.
const TOUCHING: f32 = 0.2;
/// "0" and small cents have three digits. A longer number that starts with a zero is no amount.
const MAX_DIGITS_BEHIND_ZERO: usize = 3;
/// An amount on a receipt has no more digits than this. A phone number has.
const MAX_DIGITS: usize = 7;

/// The lines that end their row with an amount without cents, on a page where at least two other rows have small
/// cents. `has_small_cents` says it for each line of the page, also when it is not certain.
pub(super) fn doubtful(page: &OcrPage, has_small_cents: &[bool]) -> Vec<usize> {
    let boxes: Vec<BoundingBox> = page.level_spans().iter().map(|span| span.bbox).collect();
    let is_beside = |a: usize, b: usize| are_beside(&boxes[a], &boxes[b]);
    // Sideways text runs beside many rows and is in none.
    let upright: Vec<usize> = (0..boxes.len())
        .filter(|line| !page.lines[*line].quad.is_sideways())
        .collect();
    let mut rows: Vec<usize> = Vec::new();
    for line in upright
        .iter()
        .copied()
        .filter(|line| has_small_cents[*line])
    {
        if !rows.iter().any(|row| is_beside(*row, line)) {
            rows.push(line);
        }
    }
    if rows.len() < MIN_ROWS {
        return Vec::new();
    }
    let x = |line: usize| boxes[line].centroid().x;
    let is_currency = |line: usize| without_currency(&page.lines[line].text) == ("", true);
    let stands_as_amount = |line: usize, has_currency: bool| {
        let others = upright.iter().copied();
        let mut row = others.filter(|other| *other != line && is_beside(*other, line));
        let is_last = row
            .clone()
            .all(|other| x(other) < x(line) || is_currency(other));
        let has_whole = row.clone().any(|other| touches_cents(page, other, line));
        let has_currency = has_currency || row.clone().any(is_currency);
        let can_be_amount = has_currency || !is_other_number(&page.lines[line].text);
        is_last && !has_whole && can_be_amount && (has_currency || row.next().is_some())
    };
    let has_other_rows = |line: usize| {
        let others = rows.iter().filter(|row| !is_beside(**row, line));
        others.count() >= MIN_ROWS
    };
    let is_doubtful = |line: &usize| {
        !has_small_cents[*line]
            && whole_amount(&page.lines[*line].text)
                .is_some_and(|has_currency| stands_as_amount(*line, has_currency))
            && has_other_rows(*line)
    };
    upright.iter().copied().filter(is_doubtful).collect()
}

/// Whether a line ends with a digit right before two digits, as an amount does before its small cents.
fn touches_cents(page: &OcrPage, line: usize, next: usize) -> bool {
    let (line, next) = (&page.lines[line], &page.lines[next]);
    let left = |quad: &Quad| quad.center().0 - quad.width() / 2.0;
    let gap = left(&next.quad) - left(&line.quad) - line.quad.width();
    let digits = |text: &str| text.chars().filter(char::is_ascii_digit).count();
    line.text.ends_with(|c: char| c.is_ascii_digit())
        && digits(&next.text) == 2
        && gap.abs() < TOUCHING * next.quad.height()
}

/// Whether the middle of one box is within the height of the other.
fn are_beside(a: &BoundingBox, b: &BoundingBox) -> bool {
    let holds = |a: &BoundingBox, b: &BoundingBox| {
        (a.top_left.y..=a.bottom_right.y).contains(&b.centroid().y)
    };
    holds(a, b) || holds(b, a)
}

/// Whether a text ends with a number without cents that is no part of a date, a time or a code, and if so, whether a
/// currency stands beside the number. One character may be something else, because the network can read a small
/// digit as a letter or a sign: "I96" for "1" and "96".
fn whole_amount(text: &str) -> Option<bool> {
    let (text, is_before_currency) = without_currency(text.trim());
    let word = text.split_whitespace().next_back()?;
    let sign = CURRENCIES.iter().find_map(|sign| word.strip_prefix(sign));
    let number = sign.unwrap_or(word);
    let is_of_number = |c: &char| c.is_ascii_digit() || matches!(c, '.' | ',' | '\'');
    let others: Vec<char> = number.chars().filter(|c| !is_of_number(c)).collect();
    let is_number = number.contains(|c: char| c.is_ascii_digit())
        && matches!(others[..], [] | [_])
        && !number.contains(['-', '/', ':', '#', 'x', '×']);
    // The network can put a blank into "8, 90".
    let mut end = text.chars().rev().filter(is_of_number);
    let end = [end.next(), end.next(), end.next()];
    let has_cents = matches!(end, [Some('0'..='9'), Some('0'..='9'), Some('.' | ',')]);
    let is_behind_currency = sign.is_some()
        || text
            .strip_suffix(word)
            .is_some_and(|before| without_currency(before.trim_end()).1);
    (is_number && !has_cents).then_some(is_before_currency || is_behind_currency)
}

/// Whether the number at the end of a text is no amount with lost cents, given that no currency stands beside it: a
/// receipt number or postcode ("004711"), a phone number, a date with points, a percentage, a card, a count of one
/// digit or a code.
fn is_other_number(text: &str) -> bool {
    let text = text.trim();
    let number = text.split_whitespace().next_back().unwrap_or(text);
    let digits = |text: &str| text.chars().filter(char::is_ascii_digit).count();
    let is_in_groups = |c: &char| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '.' | ',');
    let groups: String = text.chars().rev().take_while(is_in_groups).collect();
    let parts: Vec<usize> = number.split('.').map(str::len).collect();
    // Letters that the network reads for a digit: 1, 0, 5 and 8.
    let is_code = |c: char| c.is_alphabetic() && !matches!(c, 'I' | 'l' | 'O' | 'o' | 'S' | 'B');
    let has_leading_zero = number.starts_with('0') && !number.contains(['.', ',']);
    has_leading_zero && digits(number) > MAX_DIGITS_BEHIND_ZERO
        || digits(&groups) > MAX_DIGITS
        || matches!(parts[..], [1 | 2, 1 | 2, 2 | 4])
        || number.ends_with('%')
        || text[..text.len() - number.len()].trim_end().ends_with('*')
        || number.starts_with(|c: char| c == '*' || is_code(c))
        || number.len() == 1
}

/// The text without a currency at its end, and whether there was one.
fn without_currency(text: &str) -> (&str, bool) {
    let rest = CURRENCIES.iter().find_map(|sign| text.strip_suffix(sign));
    rest.map_or((text, false), |rest| (rest.trim_end(), true))
}

#[cfg(test)]
mod tests {
    use super::super::page::tests::line;
    use super::*;
    use docula_core::Doubt;
    use rstest::rstest;

    /// Rows 30 pixels apart, on a page that is tilted by `slope`. "+" stands before a line with small cents.
    fn page(rows: &[&[&str]], slope: f32) -> OcrPage {
        let mut lines = Vec::new();
        for (row, texts) in rows.iter().enumerate() {
            for (column, text) in texts.iter().enumerate() {
                let x = 80.0 + 150.0 * column as f32;
                let y = 100.0 + 30.0 * row as f32 + slope * x;
                let read = text.trim_start_matches('+');
                let width = 12.0 * read.chars().count() as f32;
                lines.push((line(read, x, y, width, slope), text.starts_with('+')));
            }
        }
        OcrPage::new(lines, (400, 400))
    }

    fn marked(page: &OcrPage) -> Vec<&str> {
        let zero = page.lines.iter().filter(|line| line.confidence == 0.0);
        zero.map(|line| line.text.as_str()).collect()
    }

    const TEA: &[&str] = &["Tea", "+3,50"];
    const MILK: &[&str] = &["Milk", "+12,25"];

    #[rstest]
    #[case::whole_amount(&["Bread", "890"], &["890"])]
    #[case::currency_in_front(&["Bread", "$254"], &["$254"])]
    #[case::currency_behind(&["Bread", "890 €"], &["890 €"])]
    #[case::currency_alone(&["$1,250"], &["$1,250"])]
    #[case::digit_read_as_a_letter(&["Bread", "I4 2 €"], &["I4 2 €"])]
    #[case::letter_in_front(&["Bread", "I96"], &["I96"])]
    #[case::letter_within(&["Bread", "2I9 €"], &["2I9 €"])]
    #[case::sign_behind(&["Bread", "6π"], &["6π"])]
    #[case::cents_before_a_letter(&["Bread", "8,90C"], &[])]
    #[case::multiplied(&["Bread", "x2"], &[])]
    #[case::code(&["Bread", "MX204"], &[])]
    #[case::last_number_of_the_row(&["Bread", "4", "890"], &["890"])]
    #[case::currency_apart(&["Bread", "890", "€"], &["890"])]
    #[case::printed_cents(&["Bread", "8,90"], &[])]
    #[case::printed_cents_behind_a_blank(&["Bread", "8, 90 €"], &[])]
    #[case::quantity_before_a_price(&["Bread", "4", "8,90"], &[])]
    #[case::words(&["Bread", "fresh"], &[])]
    #[case::weight(&["Bread", "500 g"], &[])]
    #[case::date(&["Date", "2026-12-24"], &[])]
    #[case::time(&["Time", "14:35"], &[])]
    #[case::number_in_a_heading(&["Table 12"], &[])]
    #[case::receipt_number(&["Folio", "004711"], &[])]
    #[case::postcode(&["C.P.", "06600"], &[])]
    #[case::cents_behind_a_zero(&["Bread", "099"], &["099"])]
    #[case::zero_with_a_currency(&["Bread", "$0990"], &["$0990"])]
    #[case::phone(&["Phone", "55 5432 1987"], &[])]
    #[case::phone_without_blanks(&["Phone", "5554321987"], &[])]
    #[case::product_code_in_one_region(&["1", "7501234567890 Bread 890"], &["7501234567890 Bread 890"])]
    #[case::date_with_points(&["Date", "24.12.2026"], &[])]
    #[case::thousands(&["Bread", "1.250"], &["1.250"])]
    #[case::percent(&["VAT", "16%"], &[])]
    #[case::percent_for_a_digit(&["Bread", "4%€"], &["4%€"])]
    #[case::card(&["Card", "**** 4821"], &[])]
    #[case::card_without_a_blank(&["Card", "*4821"], &[])]
    #[case::sign_behind_a_price(&["Bread", "890*"], &["890*"])]
    #[case::count(&["Articles", "4"], &[])]
    #[case::digit_with_a_currency(&["Bread", "$4"], &["$4"])]
    #[case::digit_with_a_currency_apart(&["Bread", "$", "4"], &["4"])]
    #[case::letter_for_the_cents(&["Bread", "2C"], &["2C"])]
    #[case::code_with_a_letter_in_front(&["No.", "A48213"], &[])]
    // Known limits: these could be amounts too.
    #[case::table(&["Table", "12"], &["12"])]
    #[case::year(&["Year", "2026"], &["2026"])]
    fn on_a_page_with_small_cents(#[case] row: &[&str], #[case] expected: &[&str]) {
        assert_eq!(marked(&page(&[TEA, row, MILK], 0.0)), expected);
        assert_eq!(marked(&page(&[TEA, row, MILK], -0.2)), expected);
    }

    #[rstest]
    #[case::no_small_cents(&[&["Tea", "3,50"] as &[_], &["Milk", "12"], &["Bread", "890"]])]
    #[case::one_row_with_small_cents(&[TEA, &["Milk", "12"], &["Bread", "890"]])]
    #[case::two_in_one_row(&[&["Tea", "+3,50", "+7,00"] as &[_], &["Bread", "890"]])]
    #[case::its_own_row_does_not_count(&[TEA, &["Milk", "+1,25", "890"]])]
    #[case::parts_of_a_cut_amount(&[TEA, &["Milk", "+12", "+25"], &["Rice", "+7", "+10"]])]
    fn nothing_changes(#[case] rows: &[&[&str]]) {
        assert_eq!(marked(&page(rows, 0.0)), [""; 0]);
    }

    /// The detector can find small cents as a region of their own. They are joined to their amount later.
    #[rstest]
    #[case::touching("72", 1.0, &[])]
    #[case::behind_a_blank("72", 8.0, &["72"])]
    #[case::one_digit("2 €", 1.0, &["2 €"])]
    fn cents_of_their_own_are_no_whole_amount(
        #[case] cents: &str,
        #[case] gap: f32,
        #[case] expected: &[&str],
    ) {
        let mut lines = Vec::new();
        for (y, price) in [(100.0, "3,50"), (160.0, "7,10")] {
            lines.push((line("Tea", 80.0, y, 40.0, 0.0), false));
            lines.push((line(price, 230.0, y, 40.0, 0.0), true));
        }
        lines.push((line("Bread", 80.0, 130.0, 60.0, 0.0), false));
        lines.push((line("9", 230.0, 130.0, 12.0, 0.0), false));
        lines.push((line(cents, 246.0 + gap, 126.0, 20.0, 0.0), false));
        assert_eq!(marked(&OcrPage::new(lines, (400, 400))), expected);
    }

    /// Text that runs up beside all rows is in none of them.
    #[test]
    fn sideways_text_is_not_the_end_of_a_row() {
        let mut lines = Vec::new();
        for (y, price, has_small_cents) in [
            (100.0, "3,50", true),
            (130.0, "890", false),
            (160.0, "7,10", true),
        ] {
            lines.push((line("Tea", 80.0, y, 40.0, 0.0), false));
            lines.push((line(price, 230.0, y, 40.0, 0.0), has_small_cents));
        }
        let mut side = line("No 77", 350.0, 130.0, 120.0, 0.0);
        side.quad = Quad([(342.0, 190.0), (342.0, 70.0), (358.0, 70.0), (358.0, 190.0)]);
        lines.push((side, false));
        assert_eq!(marked(&OcrPage::new(lines, (400, 400))), ["890"]);
    }

    #[test]
    fn every_score_of_a_doubtful_line_is_zero() {
        let page = page(&[TEA, &["Bread", "890"], MILK], 0.0);
        let line = page.lines.iter().find(|line| line.text == "890");
        let line = line.expect("line");
        assert_eq!((line.mean_confidence, line.words[0].confidence), (0.0, 0.0));
        let of_page = [page.spans(), page.level_spans(), page.word_spans()].concat();
        let causes = of_page.iter().filter(|span| span.text == "890");
        let causes: Vec<_> = causes.map(|span| span.doubt).collect();
        assert_eq!(causes, [Some(Doubt::CentsElsewhere); 3]);
    }
}
