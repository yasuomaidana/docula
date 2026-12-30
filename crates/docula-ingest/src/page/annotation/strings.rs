//! Text that stands in a dictionary of the file and not on the page.

use super::super::reader::PageReader;
use super::evidence::UNREAD;
use lopdf::{Object, StringFormat, decode_text_string};
use unicode_normalization::UnicodeNormalization;

/// Begins and ends the name of a language.
const ESCAPE: &str = "\u{1B}";
/// What a byte of text costs.
pub(super) const BYTE_COST: usize = 4;

impl PageReader<'_, '_> {
    /// The text of a value, with U+FFFD for what cannot be read. `None` if there is no value.
    pub(super) fn stated_text(&mut self, value: &Object) -> Option<String> {
        let unpacked;
        let bytes = match value {
            Object::Null => return None,
            Object::Integer(number) => return Some(number.to_string()),
            Object::String(bytes, _) | Object::Name(bytes) => bytes,
            Object::Stream(stream) => {
                unpacked = self.known.budget.unpack(stream);
                match &unpacked {
                    Some(bytes) => bytes,
                    None => return Some(UNREAD.to_string()),
                }
            }
            // `lopdf` keeps a real number with seven digits only, so an amount could come out wrong.
            _ => return Some(UNREAD.to_string()),
        };
        let is_affordable = self.can_do(BYTE_COST.saturating_mul(bytes.len()));
        Some(if is_affordable {
            decode(bytes)
        } else {
            UNREAD.to_string()
        })
    }
}

/// Decodes a text string: UTF-16 or UTF-8 with a mark at the start, else PDFDocEncoding. `lopdf` does that too, but
/// leaves out in silence what has no character.
pub(super) fn decode(bytes: &[u8]) -> String {
    let text = match bytes {
        [0xFE, 0xFF, units @ ..] => utf16(units, u16::from_be_bytes),
        [0xFF, 0xFE, units @ ..] => utf16(units, u16::from_le_bytes),
        [0xEF, 0xBB, 0xBF, text @ ..] => String::from_utf8_lossy(text).into_owned(),
        _ => bytes.iter().map(|byte| character(*byte)).collect(),
    };
    let text = text.replace("\r\n", "\n").replace('\0', "");
    without_languages(&text).chars().map(plain).nfc().collect()
}

/// Leaves out the names of languages, which stand between two escape characters: a language and maybe a country, of two
/// letters each (ISO 32000, 7.9.2.2).
fn without_languages(text: &str) -> String {
    let mut parts = text.split(ESCAPE).peekable();
    let mut plain = parts.next().unwrap_or_default().to_string();
    while let Some(part) = parts.next() {
        let is_name = matches!(part.len(), 2 | 4) && part.bytes().all(|b| b.is_ascii_alphabetic());
        match parts.next_if(|_| is_name) {
            Some(rest) => plain += rest,
            None => {
                plain += ESCAPE;
                plain += part;
            }
        }
    }
    plain
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (pairs, rest) = bytes.as_chunks();
    let units = pairs.iter().map(|pair| unit(*pair));
    let text = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER));
    let cut_off = (!rest.is_empty()).then_some(char::REPLACEMENT_CHARACTER);
    text.chain(cut_off).collect()
}

/// The character of a byte in PDFDocEncoding.
fn character(byte: u8) -> char {
    if byte.is_ascii() && byte != 0x7F && !(0x18..0x20).contains(&byte) {
        return char::from(byte);
    }
    let text = decode_text_string(&Object::String(vec![byte], StringFormat::Literal));
    let character = text.ok().and_then(|text| text.chars().next());
    character.unwrap_or(char::REPLACEMENT_CHARACTER)
}

fn plain(c: char) -> char {
    match c {
        '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => '\n',
        '\t' => ' ',
        '\u{E000}'..='\u{F8FF}' => char::REPLACEMENT_CHARACTER,
        c if c.is_control() => char::REPLACEMENT_CHARACTER,
        c => c,
    }
}
