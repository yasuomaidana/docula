//! Test numbers of cards and articles.
#![allow(dead_code, reason = "each test file uses a part of it")]

use docula_compliance::ComplianceRedactor;
use std::sync::LazyLock;

/// `digits` in groups of these sizes, such as `4-6-5`.
pub fn grouped(digits: &str, sizes: &str, separator: &str) -> String {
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
pub fn card(body: &str) -> String {
    let digits = body.chars().rev().filter_map(|c| c.to_digit(10));
    let sum: u32 = digits
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { doubles_to(d) } else { d })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

/// Appends the check digit of an article number.
pub fn article(body: &str) -> String {
    let digits = body.chars().filter_map(|c| c.to_digit(10));
    let sum: u32 = digits
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { d } else { 3 * d })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

/// Building one compiles its patterns, which takes long in a test build.
pub static REDACTOR: LazyLock<ComplianceRedactor> = LazyLock::new(ComplianceRedactor::default);

/// Numbers that look random and are the same in every run.
pub struct Numbers(pub u64);

impl Numbers {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 24) % limit as u64) as usize
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    pub fn digits(&mut self, prefix: &str, length: usize) -> String {
        let mut digits = prefix.to_string();
        while digits.len() < length {
            digits += &self.below(10).to_string();
        }
        digits
    }

    /// A card number of 13 to 19 digits. One in two has a misread digit.
    pub fn card(&mut self) -> String {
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
    pub fn spaced(&mut self, digits: &str) -> String {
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
