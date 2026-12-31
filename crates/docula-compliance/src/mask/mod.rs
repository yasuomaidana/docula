//! Censoring inside a longer text, such as the content of an optical code or the example of a prompt.
//!
//! The text of a page is censored span by span: what stands beside a card number is lost with it. Here only the value
//! itself is replaced, because a code or an example is one long text. The patterns are the same.

mod links;
mod rows;

use crate::article::names_a_card;
use crate::business::names_a_clabe;
use crate::digits::is_digit;
use crate::finder::{contains, in_order};
use crate::pattern::CensorPattern;
use crate::redactor::ComplianceRedactor;
use std::borrow::Cow;
use std::ops::Range;

/// What stands between the values of a code, such as `?re=…&rr=…`.
const FIELD_ENDS: [char; 20] = [
    '&', '?', '=', ';', ',', '|', '*', ':', '/', '+', '"', '\'', '<', '>', '(', ')', '[', ']', '{',
    '}',
];
/// The billing information of a Swiss QR-bill begins so. It is a list of numbers with `/` between them.
const BILLING_INFORMATION: &str = "//S1/";
/// The digits of the longest card number.
const LONGEST_CARD: usize = 19;

/// A text in which every censored value is replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Masked {
    /// The text with the mask in the place of each value.
    pub text: String,
    /// A value looks like a card number, but may be another number.
    pub is_doubtful: bool,
}

impl ComplianceRedactor {
    /// Replaces every value in `text` that this redactor censors on a page by `mask`. Each line is judged alone, and a card
    /// number that is cut into rows like on a page: a line that holds a part of one is replaced as a whole.
    ///
    /// `name` is what the text is called, such as the key of a value in JSON, or "". It counts like a label in front of the
    /// text when it speaks of a card or a CLABE.
    #[must_use]
    pub fn mask(&self, name: &str, text: &str, mask: &str) -> Masked {
        self.mask_seen(name, text, text, mask)
    }

    /// Like [`mask`](Self::mask) for the content of an optical code. That is read without a mistake, so a number in one
    /// piece in a link, such as a time in milliseconds, stays when it fails the check of card numbers.
    #[must_use]
    pub fn mask_code(&self, text: &str, mask: &str) -> Masked {
        self.mask_seen("", text, &links::hide_numbers(text), mask)
    }

    /// `seen` is the text for the pattern of card numbers, with other letters in the place of what is none for sure. It is as
    /// long as the text.
    fn mask_seen(&self, name: &str, text: &str, seen: &str, mask: &str) -> Masked {
        let name = in_words(name);
        let is_label = names_a_card(&name) || names_a_clabe(&name);
        let label = if is_label { name + ": " } else { String::new() };
        let lines = lines(seen);
        let mut masked = Vec::new();
        let mut is_doubtful = false;
        let mut others = Vec::new();
        for line in &lines {
            let (values, is_line_doubtful) =
                self.values_of_line(&label, &text[line.clone()], &seen[line.clone()]);
            is_doubtful |= is_line_doubtful;
            if values.is_empty() {
                others.push(line);
            }
            masked.extend(values.into_iter().map(|value| shift(&value, line.start)));
        }
        if self.censoring().any(CensorPattern::is_card) {
            let rows = rows::rows(&label, seen, &lines);
            let spans: Vec<_> = rows.iter().map(|row| row.span.clone()).collect();
            let judged = rows.iter().zip(self.judge_page(&spans));
            for (row, judged) in judged {
                let is_other =
                    !row.range.is_empty() && others.iter().any(|line| contains(line, &row.range));
                if judged.is_censored && is_other {
                    is_doubtful |= judged.is_doubtful;
                    masked.push(row.range.clone());
                }
            }
        }
        Masked {
            text: replace(text, masked, mask),
            is_doubtful,
        }
    }

    /// This redactor without the default pattern of card numbers, for a text that is known to be no card number.
    #[must_use]
    pub fn without_cards(&self) -> Self {
        let others = self.censoring().filter(|pattern| !pattern.is_card());
        Self::new(others.cloned().collect())
    }

    /// The [`values`](Self::values) of the line. A field that shows a value only when it is decoded, such as `a%40b.com`, is
    /// a value as a whole.
    fn values_of_line(&self, label: &str, line: &str, seen: &str) -> (Vec<Range<usize>>, bool) {
        let (mut values, is_doubtful) = self.values(label, line, seen);
        let mut start = 0;
        let is_end = |c| matches!(c, '&' | '?' | '|');
        for (field, seen) in line.split(is_end).zip(seen.split(is_end)) {
            let decoded = plain(field);
            if decoded != field && !self.values(label, &decoded, &plain(seen)).0.is_empty() {
                values.push(start..start + field.len());
            }
            start += field.len() + 1;
        }
        (values, is_doubtful)
    }

    /// Where the patterns match the line behind its label, and whether a number may be no card number. A pattern for a whole
    /// text is also tried on each part of the line. Only the pattern for cards looks at `seen`, all others at the line itself.
    fn values(&self, label: &str, line: &str, seen: &str) -> (Vec<Range<usize>>, bool) {
        let mut values = Vec::new();
        let mut is_doubtful = false;
        for pattern in self.censoring() {
            if pattern.is_card() {
                for field in card_fields(seen) {
                    let (cards, are_doubtful) = cards(pattern, label, &seen[field.clone()]);
                    values.extend(cards.iter().map(|card| shift(card, field.start)));
                    is_doubtful |= are_doubtful;
                }
                continue;
            }
            for part in parts(line) {
                let found = pattern.matches(&line[part.clone()]);
                values.extend(found.map(|found| shift(&found, part.start)));
            }
        }
        (values, is_doubtful)
    }
}

fn shift(range: &Range<usize>, by: usize) -> Range<usize> {
    range.start + by..range.end + by
}

/// The card numbers in the text behind its label, and whether one may be another number.
fn cards(pattern: &CensorPattern, label: &str, text: &str) -> (Vec<Range<usize>>, bool) {
    let labelled = format!("{label}{text}");
    let cards = pattern
        .matches(&labelled)
        .filter(|card| card.end > label.len())
        .map(|card| card.start.saturating_sub(label.len())..card.end - label.len())
        .map(|card| with_all_digits(text, card));
    (cards.collect(), pattern.is_doubtful(&labelled))
}

fn is_billing_information(line: &str) -> bool {
    line.trim_start().starts_with(BILLING_INFORMATION)
}

/// The parts of the line that are searched for card numbers one by one.
fn card_fields(line: &str) -> Vec<Range<usize>> {
    let is_list = is_billing_information(line);
    let mut start = 0;
    let fields = line.split(|c| is_list && c == '/').map(|field| {
        let range = start..start + field.len();
        start = range.end + 1;
        range
    });
    fields.collect()
}

/// The whole line, and each value in it, both without the blanks around them.
fn parts(line: &str) -> Vec<Range<usize>> {
    let bare = line.trim();
    let start = line.len() - line.trim_start().len();
    let whole = start..start + bare.len();
    let is_end = |c: char| c.is_whitespace() || FIELD_ENDS.contains(&c);
    let mut start = 0;
    let fields = line.split_inclusive(is_end).map(|field| {
        let at = start;
        start += field.len();
        at..at + field.trim_end_matches(|c| is_end(c) || c == '.').len()
    });
    std::iter::once(whole).chain(fields).collect()
}

/// The lines of the text without what ends them.
fn lines(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    let mut lines = Vec::new();
    for line in text.split_inclusive(['\n', '\r']) {
        // A line feed behind a carriage return ends no line of its own.
        if line != "\n" || !text[..start].ends_with('\r') {
            lines.push(start..start + line.trim_end_matches(['\n', '\r']).len());
        }
        start += line.len();
    }
    lines
}

/// `visa_cardNumber` as `visa card Number`.
fn in_words(name: &str) -> String {
    let mut words = String::new();
    let mut was_small = false;
    for c in name.chars() {
        if was_small && c.is_uppercase() {
            words.push(' ');
        }
        was_small = c.is_lowercase();
        words.push(if c == '_' { ' ' } else { c });
    }
    words
}

/// The card number with the digits that follow directly behind it: the expression sees 16 of 19 digits in groups.
fn with_all_digits(line: &str, card: Range<usize>) -> Range<usize> {
    let mut count = line[card.clone()].chars().filter(|c| is_digit(*c)).count();
    let mut end = card.end;
    let mut has_gap = false;
    for (at, c) in line[card.end..].char_indices() {
        if is_digit(c) && count < LONGEST_CARD {
            count += 1;
            has_gap = false;
            end = card.end + at + c.len_utf8();
        } else if has_gap || is_digit(c) || c.is_alphanumeric() {
            break;
        } else {
            has_gap = true;
        }
    }
    card.start..end
}

/// The text with the mask in the place of these values.
fn replace(text: &str, values: Vec<Range<usize>>, mask: &str) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut done = 0;
    for value in in_order(values) {
        masked += &text[done..value.start];
        masked += mask;
        done = value.end;
    }
    masked + &text[done..]
}

/// The text without characters that nobody sees, and with `%40` as `@`.
fn plain(text: &str) -> Cow<'_, str> {
    let is_hidden = |c: char| matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}');
    if !text.contains('%') && !text.contains(is_hidden) {
        return Cow::Borrowed(text);
    }
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let code = rest.strip_prefix('%').and_then(|code| code.get(..2));
        if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            bytes.push(byte);
            rest = &rest[3..];
        } else {
            bytes.extend(rest[..c.len_utf8()].bytes());
            rest = &rest[c.len_utf8()..];
        }
    }
    let decoded = String::from_utf8_lossy(&bytes);
    Cow::Owned(decoded.replace(is_hidden, ""))
}
