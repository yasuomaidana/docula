//! Reads the `/ToUnicode` map of a font.
//!
//! `lopdf` has a reader for it too, but that one builds a table backwards with an entry for every code: a map of 1 KB
//! with a range of four-byte codes would take gigabytes. This one keeps ranges.

use super::ranges::RangeMap;
use std::rc::Rc;

/// Longer texts for one code are not accepted. The longest ligature of Unicode has 18 characters.
const MAX_UNITS: usize = 24;

/// The characters of the codes of one to four bytes, by length: `<00>` and `<0000>` are different codes.
#[derive(Debug, Default)]
pub(in crate::page) struct CodeMap {
    by_length: [RangeMap<Target>; 4],
}

#[derive(Clone, Debug)]
struct Target {
    /// The code that stands for `units`; from there on the last unit counts up.
    first: u32,
    units: Rc<[u16]>,
}

/// A part of the map that matters here.
enum Token<'a> {
    Hex(Vec<u8>),
    Open,
    Close,
    Word(&'a [u8]),
}

impl CodeMap {
    /// Whether this is a map at all.
    pub fn is_map(data: &[u8]) -> bool {
        let words: [&[u8]; 5] = [
            b"begincmap",
            b"beginCMap",
            b"beginbfchar",
            b"beginbfrange",
            b"CIDInit",
        ];
        words
            .iter()
            .any(|word| data.windows(word.len()).any(|part| part == *word))
    }

    pub fn parse(data: &[u8]) -> Self {
        let mut map = Self::default();
        let mut tokens = Tokens(data);
        while let Some(token) = tokens.next() {
            match token {
                Token::Word(b"beginbfchar") => map.read_characters(&mut tokens),
                Token::Word(b"beginbfrange") => map.read_ranges(&mut tokens),
                _ => {}
            }
        }
        map
    }

    /// Lines of `<code> <characters>`.
    fn read_characters(&mut self, tokens: &mut Tokens) {
        while let Some(Token::Hex(code)) = tokens.next() {
            let Some(Token::Hex(target)) = tokens.next() else {
                return;
            };
            self.insert(&code, &code, &target);
        }
    }

    /// Lines of `<first> <last> <characters>` or `<first> <last> [<characters> ...]`.
    fn read_ranges(&mut self, tokens: &mut Tokens) {
        while let Some(Token::Hex(first)) = tokens.next() {
            let Some(Token::Hex(last)) = tokens.next() else {
                return;
            };
            match tokens.next() {
                Some(Token::Hex(target)) => self.insert(&first, &last, &target),
                Some(Token::Open) => {
                    let mut code = Some(number_of(&first));
                    while let Some(Token::Hex(target)) = tokens.next() {
                        if let Some(code) = code.filter(|code| *code <= number_of(&last)) {
                            self.insert_codes(first.len(), code, code, &target);
                        }
                        code = code.and_then(|code| code.checked_add(1));
                    }
                }
                _ => return,
            }
        }
    }

    fn insert(&mut self, first: &[u8], last: &[u8], target: &[u8]) {
        self.insert_codes(first.len(), number_of(first), number_of(last), target);
    }

    fn insert_codes(&mut self, length: usize, first: u32, last: u32, target: &[u8]) {
        let units: Vec<_> = target
            .chunks(2)
            .map(|unit| number_of(unit) as u16)
            .collect();
        if (1..=4).contains(&length) && (1..=MAX_UNITS).contains(&units.len()) {
            let units = units.into();
            self.by_length[length - 1].insert(first, last, Target { first, units });
        }
    }

    /// The characters of a code, if the map has any for it.
    pub fn get(&self, code: &[u8]) -> Option<String> {
        let map = self.by_length.get(code.len().checked_sub(1)?)?;
        let code = number_of(code);
        let target = map.get(code)?;
        let (last, before) = target.units.split_last()?;
        let last = u16::try_from(u32::from(*last).checked_add(code - target.first)?).ok()?;
        String::from_utf16(&[before, &[last]].concat()).ok()
    }
}

/// The number a code stands for, the first byte being the highest. Codes have up to four bytes.
pub(super) fn number_of(code: &[u8]) -> u32 {
    code.iter()
        .fold(0, |number, byte| (number << 8) | u32::from(*byte))
}

/// What is left to read of the map.
struct Tokens<'a>(&'a [u8]);

impl<'a> Tokens<'a> {
    /// Takes the bytes up to the first one that `ends`.
    fn take_until(&mut self, ends: impl Fn(u8) -> bool) -> &'a [u8] {
        let length = self.0.iter().position(|byte| ends(*byte));
        let (taken, rest) = self.0.split_at(length.unwrap_or(self.0.len()));
        self.0 = rest;
        taken
    }

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            self.take_until(|byte| !byte.is_ascii_whitespace() && byte != 0);
            let (first, rest) = self.0.split_first()?;
            match first {
                b'%' => {
                    self.take_until(|byte| matches!(byte, b'\n' | b'\r'));
                }
                b'<' if rest.first() != Some(&b'<') => {
                    self.0 = rest;
                    return Some(Token::Hex(hex(self.take_until(|byte| byte == b'>'))));
                }
                b'[' | b']' => {
                    self.0 = rest;
                    let is_open = *first == b'[';
                    return Some(if is_open { Token::Open } else { Token::Close });
                }
                b'>' | b'<' | b'/' | b'(' | b')' | b'{' | b'}' => self.0 = rest,
                _ => {
                    let ends =
                        |byte: u8| byte.is_ascii_whitespace() || b"<>[]/(){}%\0".contains(&byte);
                    return Some(Token::Word(self.take_until(ends)));
                }
            }
        }
    }
}

/// The bytes of a hexadecimal string; a missing last digit is 0.
fn hex(digits: &[u8]) -> Vec<u8> {
    let digits = digits
        .iter()
        .filter_map(|digit| char::from(*digit).to_digit(16));
    let digits: Vec<_> = digits.map(|digit| digit as u8).collect();
    let byte = |pair: &[u8]| (pair[0] << 4) | pair.get(1).unwrap_or(&0);
    digits.chunks(2).map(byte).collect()
}

#[cfg(test)]
mod tests {
    use super::CodeMap;
    use rstest::rstest;

    #[rstest]
    #[case::character("1 beginbfchar <0003> <0041> endbfchar", &[0, 3], Some("A"))]
    #[case::length_counts("1 beginbfchar <0003> <0041> endbfchar", &[3], None)]
    #[case::ligature("beginbfchar\n<03><00660069>\nendbfchar", &[3], Some("fi"))]
    #[case::outside_the_basic_plane("beginbfchar <03> <D83DDE00> endbfchar", &[3], Some("\u{1F600}"))]
    #[case::range("1 beginbfrange <10> <19> <0030> endbfrange", &[0x15], Some("5"))]
    #[case::range_of_ligatures("beginbfrange <10> <12> <00660069> endbfrange", &[0x11], Some("fj"))]
    #[case::list("beginbfrange <10> <12> [<0041> <0042> <0043>] <13> <13> <0044> endbfrange", &[0x13], Some("D"))]
    #[case::in_a_list("beginbfrange <10> <12> [<0041> <0042> <0043>] endbfrange", &[0x11], Some("B"))]
    #[case::list_longer_than_its_range("beginbfrange <10> <10> [<0041> <0042>] endbfrange", &[0x11], None)]
    #[case::comment_and_names("/A (x) << /B 1 >> % beginbfchar <03> <0042>\nbeginbfchar <03> <0041>", &[3], Some("A"))]
    #[case::blanks_in_a_number("beginbfchar <0 3> <00 41> endbfchar", &[3], Some("A"))]
    #[case::second_section("beginbfchar <03> <0041> endbfchar beginbfchar <04> <0042> endbfchar", &[4], Some("B"))]
    #[case::character_in_a_range("beginbfrange <00> <0F> <0041> endbfrange beginbfchar <03> <0031> endbfchar", &[4], Some("E"))]
    #[case::no_target("beginbfchar <03> <> endbfchar", &[3], None)]
    #[case::half_a_pair("beginbfchar <03> <D83D> endbfchar", &[3], None)]
    #[case::beyond_the_last_unit("beginbfrange <00> <FF> <FFF0> endbfrange", &[0x20], None)]
    #[case::code_too_long("beginbfchar <0000000003> <0041> endbfchar", &[3], None)]
    #[case::cut_off("beginbfrange <00> <FF", &[3], None)]
    fn a_code_has_the_character_of_the_map(
        #[case] map: &str,
        #[case] code: &[u8],
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(
            CodeMap::parse(map.as_bytes()).get(code).as_deref(),
            expected
        );
    }

    #[test]
    fn a_text_of_many_characters_for_one_code_is_not_accepted() {
        let map = |count| format!("beginbfchar <03> <{}> endbfchar", "0041".repeat(count));
        assert_eq!(
            CodeMap::parse(map(24).as_bytes()).get(&[3]),
            Some("A".repeat(24))
        );
        assert_eq!(CodeMap::parse(map(25).as_bytes()).get(&[3]), None);
    }
}
