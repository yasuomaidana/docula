//! Censoring inside a longer text, such as the content of an optical code or the example of a prompt.
//!
//! The text of a page is censored span by span: what stands beside a card number is lost with it. Here only the value
//! itself is replaced, because a code or an example is one long text. The patterns are the same.

use crate::article::names_a_card;
use crate::business::names_a_clabe;
use crate::digits::is_digit;
use crate::finder::in_order;
use crate::redactor::ComplianceRedactor;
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
    /// Replaces every value in `text` that this redactor censors on a page by `mask`. Each line is judged alone.
    ///
    /// `name` is what the text is called, such as the key of a value in JSON, or "". It counts like a label in front of the
    /// text when it speaks of a card or a CLABE.
    #[must_use]
    pub fn mask(&self, name: &str, text: &str, mask: &str) -> Masked {
        let name = in_words(name);
        let is_label = names_a_card(&name) || names_a_clabe(&name);
        let label = if is_label { name + ": " } else { String::new() };
        let mut is_doubtful = false;
        let text = by_line(text, |line| {
            let (values, is_line_doubtful) = self.values(&label, line);
            is_doubtful |= is_line_doubtful;
            replace(line, values, mask, |field| {
                !self.values(&label, field).0.is_empty()
            })
        });
        Masked { text, is_doubtful }
    }

    /// This redactor without the default pattern of card numbers, for a text that is known to be no card number.
    #[must_use]
    pub fn without_cards(&self) -> Self {
        let others = self.censoring().filter(|pattern| !pattern.is_card());
        Self::new(others.cloned().collect())
    }

    /// Where the patterns match the line behind its label, and whether a number may be no card number. A pattern for a whole
    /// text is also tried on each part of the line.
    fn values(&self, label: &str, line: &str) -> (Vec<Range<usize>>, bool) {
        let mut values = Vec::new();
        let mut is_doubtful = false;
        for pattern in self.censoring() {
            if pattern.is_card() {
                let labelled = format!("{label}{line}");
                let cards = pattern.matches(&labelled);
                let cards = cards
                    .filter(|card| card.end > label.len())
                    .map(|card| card.start.saturating_sub(label.len())..card.end - label.len());
                values.extend(cards.map(|card| with_all_digits(line, card)));
                is_doubtful |= pattern.is_doubtful(&labelled);
                continue;
            }
            for part in parts(line) {
                let found = pattern.matches(&line[part.clone()]);
                values.extend(found.map(|found| part.start + found.start..part.start + found.end));
            }
        }
        (values, is_doubtful)
    }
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
        at..at + field.trim_end_matches(is_end).len()
    });
    std::iter::once(whole).chain(fields).collect()
}

fn by_line(text: &str, mut change: impl FnMut(&str) -> String) -> String {
    let lines = text.split_inclusive(['\n', '\r']).map(|line| {
        let content = line.trim_end_matches(['\n', '\r']);
        change(content) + &line[content.len()..]
    });
    lines.collect()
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
        if plain != field && is_censored(&plain) {
            values.push(start..start + field.len());
        }
        start += field.len() + 1;
    }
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
