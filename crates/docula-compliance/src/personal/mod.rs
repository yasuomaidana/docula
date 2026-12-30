//! Personal data inside a longer text, such as the content of an optical code or the example of a prompt.
//!
//! The text of a page is censored span by span: what stands beside a card number is lost with it. Here only the value
//! itself is replaced, because a code or an example is one long text.

mod kinds;

use crate::business::uuids;
use crate::digits::is_digit;
use crate::finder::{contains, in_order};
use crate::redactor::ComplianceRedactor;
use kinds::{is_creditor_reference, personal_data};
use std::borrow::Cow;
use std::ops::Range;

/// What stands between the values of a code, such as `?re=…&rr=…`.
const FIELD_ENDS: [char; 8] = ['&', '?', '=', ';', ',', '|', '*', ':'];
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
    /// Replaces everything in `text` that this redactor censors on a page, and also tax numbers, account numbers, phone
    /// numbers and e-mail addresses, by `mask`. Each line is judged alone.
    ///
    /// `name` is what the text is called, such as the key of a value in JSON, or "". Some numbers show only by their name
    /// what they are: `5512345678` is masked when it is called `phone`.
    #[must_use]
    pub fn mask(&self, name: &str, text: &str, mask: &str) -> Masked {
        let mut is_doubtful = false;
        let text = by_line(text, |line| {
            let (own, is_line_doubtful) = self.own_values(line);
            is_doubtful |= is_line_doubtful;
            let values = [own, named(name, line)].concat();
            replace(line, values, mask, |field| {
                !self.own_values(field).0.is_empty()
            })
        });
        Masked { text, is_doubtful }
    }

    /// Where the patterns of this redactor match the line. A pattern for a whole text is also tried on each part of it.
    fn own_values(&self, line: &str) -> (Vec<Range<usize>>, bool) {
        let mut values = Vec::new();
        for pattern in self.censoring() {
            let found = pattern.matches(line);
            if pattern.is_card() {
                values.extend(found.map(|card| with_all_digits(line, card)));
                continue;
            }
            values.extend(found);
            let is_end = |c: char| c.is_whitespace() || FIELD_ENDS.contains(&c);
            let mut start = 0;
            for field in line.split_inclusive(is_end) {
                let found = pattern.matches(field.trim_end_matches(is_end));
                values.extend(found.map(|at| start + at.start..start + at.end));
                start += field.len();
            }
        }
        values.retain(|value| !is_creditor_reference(&line[value.clone()]));
        (values, self.is_doubtful(line))
    }
}

/// Like [`ComplianceRedactor::mask`], for a text whose card numbers are judged already, such as the line of a page. Only
/// tax numbers, account numbers, phone numbers and e-mail addresses are replaced.
#[must_use]
pub fn mask_personal_data(name: &str, text: &str, mask: &str) -> String {
    by_line(text, |line| {
        replace(line, named(name, line), mask, |_| false)
    })
}

fn by_line(text: &str, mut change: impl FnMut(&str) -> String) -> String {
    let lines = text.split_inclusive(['\n', '\r']).map(|line| {
        let content = line.trim_end_matches(['\n', '\r']);
        change(content) + &line[content.len()..]
    });
    lines.collect()
}

/// Where personal data stands in the line, which is called `name`.
fn named(name: &str, line: &str) -> Vec<Range<usize>> {
    let name = if name.is_empty() {
        String::new()
    } else {
        format!("{}: ", in_words(name))
    };
    let found = personal_data(&format!("{name}{line}")).into_iter();
    found
        .filter(|value| value.end > name.len())
        .map(|value| value.start.saturating_sub(name.len())..value.end - name.len())
        .collect()
}

/// `customerPhone` as `customer Phone`.
fn in_words(name: &str) -> String {
    let mut words = String::new();
    let mut was_small = false;
    for c in name.chars() {
        if was_small && c.is_uppercase() {
            words.push(' ');
        }
        was_small = c.is_lowercase();
        words.push(c);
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

/// The line with the mask in the place of these values. A field that shows a value only when it is decoded, such as
/// `a%40b.com`, is replaced as a whole.
fn replace(
    line: &str,
    mut values: Vec<Range<usize>>,
    mask: &str,
    is_censored: impl Fn(&str) -> bool,
) -> String {
    let mut start = 0;
    for field in line.split(['&', '?', '|']) {
        let plain = plain(field);
        if plain != field && (is_censored(&plain) || !personal_data(&plain).is_empty()) {
            values.push(start..start + field.len());
        }
        start += field.len() + 1;
    }
    let uuids = uuids(line);
    values.retain(|value| !uuids.iter().any(|uuid| contains(uuid, value)));
    let mut text = String::with_capacity(line.len());
    let mut done = 0;
    for value in in_order(values) {
        text += &line[done..value.start];
        text += mask;
        done = value.end;
    }
    text + &line[done..]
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
