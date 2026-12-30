//! From the codes in a string to characters.
//!
//! A code is looked up in the `/ToUnicode` map of the font first, then in its encoding. A code that is in neither has
//! no known character; it is never left out or guessed.

mod code_map;
mod ranges;
mod standard_widths;
mod widths;

use super::budget::Budget;
use super::lookup::{array, dictionary, value};
use code_map::number_of;
use lopdf::{Dictionary, Document, Object, dictionary};
use std::rc::Rc;
use widths::Widths;

pub(super) use code_map::CodeMap;

/// What reading a font costs, without its tables.
const FONT_COST: usize = 2_000;
/// What looking up the name of a glyph costs.
const NAME_COST: usize = 20;
/// A glyph whose name stands for more characters is not known.
const MAX_CHARACTERS: usize = 64;
/// `/Flags` of a font whose characters are not (only) those of the standard Latin set.
const SYMBOLIC: i64 = 4;
const BULLET: &str = "\u{2022}";
/// A code no standard encoding uses.
const FREE_CODE: u8 = 1;

/// One code of a string.
pub(super) struct Glyph {
    /// `None` when the font does not tell.
    pub text: Option<String>,
    /// In parts of the font size.
    pub width: f32,
    /// The single byte 32, which word spacing applies to.
    pub is_word_space: bool,
}

/// How a string is cut into codes.
enum Codes {
    OneByte,
    TwoBytes,
    /// One to four bytes, whatever the map knows.
    Mixed,
}

pub(super) struct Font {
    codes: Codes,
    to_unicode: Option<Rc<CodeMap>>,
    /// The characters of the 256 codes of a simple font, or of a symbol font.
    table: Vec<Option<String>>,
    is_utf16: bool,
    widths: Widths,
    /// It has an entry `/ToUnicode` that is no map, so its characters may be wrong.
    pub has_damaged_map: bool,
}

impl Font {
    /// Stands in for a font that is not there.
    pub fn unknown() -> Self {
        Self {
            codes: Codes::OneByte,
            to_unicode: None,
            table: vec![None; 256],
            is_utf16: false,
            widths: Widths::unknown(),
            has_damaged_map: false,
        }
    }

    pub fn load(
        doc: &Document,
        font: &Dictionary,
        to_unicode: Option<Rc<CodeMap>>,
        budget: &mut Budget,
    ) -> Self {
        if !budget.spend(FONT_COST) {
            return Self::unknown();
        }
        let name = value(doc, font, b"BaseFont").and_then(|name| name.as_name().ok());
        let name = String::from_utf8_lossy(name.unwrap_or_default());
        // A subset has a tag of six letters before its name.
        let name = name.split_once('+').map_or(&*name, |(_, name)| name);
        let symbols = symbol_table(name);
        let common = Self {
            has_damaged_map: font.has(b"ToUnicode") && to_unicode.is_none(),
            to_unicode,
            ..Self::unknown()
        };
        if value(doc, font, b"Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type0") {
            let table = symbols.unwrap_or_default();
            return Self { table, ..common }.composite(doc, font, budget);
        }
        let table = symbols.unwrap_or_else(|| simple_table(doc, font, budget));
        Self {
            widths: Widths::simple(doc, font, name, &table),
            table,
            ..common
        }
    }

    fn composite(self, doc: &Document, font: &Dictionary, budget: &mut Budget) -> Self {
        let encoding = value(doc, font, b"Encoding").and_then(|e| e.as_name().ok());
        let encoding = encoding.unwrap_or_default();
        let is_utf16 = encoding.starts_with(b"Uni")
            && encoding.windows(4).any(|w| w == b"UCS2" || w == b"UTF1")
            && !encoding.windows(4).any(|w| w == b"UTF8" || w == b"UTF3");
        let descendant = array(doc, font, b"DescendantFonts")
            .and_then(|fonts| doc.dereference(fonts.first()?).ok()?.1.as_dict().ok());
        Self {
            codes: if is_utf16 || encoding.starts_with(b"Identity") {
                Codes::TwoBytes
            } else {
                Codes::Mixed
            },
            is_utf16,
            widths: Widths::composite(doc, descendant, budget),
            ..self
        }
    }

    /// Whether the end of a string can be computed. If not, what follows it can only be placed by guess.
    pub fn has_widths(&self) -> bool {
        self.widths.are_known
    }

    /// The codes of a string, in order.
    pub fn glyphs<'a>(&'a self, mut bytes: &'a [u8]) -> impl Iterator<Item = Glyph> + 'a {
        std::iter::from_fn(move || {
            if bytes.is_empty() {
                return None;
            }
            let (length, text) = self.next(bytes);
            let (code, rest) = bytes.split_at(length);
            bytes = rest;
            Some(Glyph {
                text,
                width: self.widths.get(number_of(code)),
                is_word_space: code == b" ",
            })
        })
    }

    /// The length of the first code of `bytes`, and its character.
    fn next(&self, bytes: &[u8]) -> (usize, Option<String>) {
        let mapped = |length: usize| self.map(bytes.get(..length)?);
        match self.codes {
            Codes::OneByte => (1, self.simple_character(bytes[0])),
            Codes::TwoBytes if self.is_utf16 && self.to_unicode.is_none() => {
                // A character outside the basic plane takes two units.
                let is_pair = bytes.len() >= 4 && (0xD8..0xDC).contains(&bytes[0]);
                let length = bytes.len().min(if is_pair { 4 } else { 2 });
                let units = bytes[..length].chunks(2).map(|unit| number_of(unit) as u16);
                let text = char::decode_utf16(units).collect::<Result<String, _>>();
                (length, text.ok().and_then(|text| known(&text)))
            }
            Codes::TwoBytes => (bytes.len().min(2), mapped(2)),
            Codes::Mixed => (1..=4)
                .find_map(|length| Some((length, Some(mapped(length)?))))
                .unwrap_or((bytes.len().min(2), None)),
        }
    }

    fn simple_character(&self, code: u8) -> Option<String> {
        // Some writers put two-byte codes in the map of a font with one-byte codes.
        self.map(&[code])
            .or_else(|| self.map(&[0, code]))
            .or_else(|| self.table[usize::from(code)].clone())
    }

    /// Looks a code up in the `/ToUnicode` map.
    fn map(&self, code: &[u8]) -> Option<String> {
        let text = self.to_unicode.as_ref()?.get(code)?;
        if let Some(text) = known(&text) {
            return Some(text);
        }
        if matches!(self.codes, Codes::OneByte) {
            return None; // The code itself is looked up in the table next.
        }
        // Symbol fonts keep their signs at the private codes U+F000 to U+F0FF, in the order of their own table.
        let sign = u32::from(text.chars().next()?).checked_sub(0xF000)?;
        self.table.get(sign as usize)?.clone()
    }
}

/// The characters a map gives, if they have a meaning: not "replacement", nothing, a control code or a private code.
/// Line ends become blanks: the lines of a page come from the places of its characters.
fn known(text: &str) -> Option<String> {
    let plain = |c: char| {
        let is_line_end =
            c.is_whitespace() && (c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
        if is_line_end { ' ' } else { c }
    };
    let text: String = text.chars().map(plain).collect();
    let has_no_meaning =
        |c: char| matches!(c, '\u{FFFD}' | '\u{E000}'..='\u{F8FF}') || c.is_control();
    (!text.is_empty() && !text.contains(has_no_meaning)).then_some(text)
}

/// What `lopdf` reads for one code of a font with this `/Encoding`.
fn decode(doc: &Document, encoding: &Dictionary, code: u8) -> Option<String> {
    let encoding = encoding.get_font_encoding(doc).ok()?;
    let text = Document::decode_text(&encoding, &[code]).ok()?;
    known(&text)
}

/// The 256 characters of a named encoding.
fn named_table(doc: &Document, name: &[u8]) -> Vec<Option<String>> {
    let font = dictionary! { "Type" => "Font", "Encoding" => Object::Name(name.to_vec()) };
    let mut table: Vec<_> = (0..=255).map(|code| decode(doc, &font, code)).collect();
    // Some writers leave line ends in strings; they show nothing.
    for code in [0, 9, 10, 13] {
        table[code].get_or_insert_with(|| " ".to_string());
    }
    table
}

/// The characters of a simple font by its `/Encoding`.
fn simple_table(doc: &Document, font: &Dictionary, budget: &mut Budget) -> Vec<Option<String>> {
    let descriptor = dictionary(doc, font, b"FontDescriptor");
    let flags = descriptor.and_then(|d| value(doc, d, b"Flags")?.as_i64().ok());
    let is_embedded = descriptor.is_some_and(|d| {
        let files: [&[u8]; 3] = [b"FontFile", b"FontFile2", b"FontFile3"];
        files.iter().any(|file| d.has(file))
    });
    let own_encoding = || {
        // Only the font program knows what the codes of such a font show.
        if is_embedded && flags.is_some_and(|flags| flags & SYMBOLIC != 0) {
            vec![None; 256]
        } else {
            named_table(doc, b"StandardEncoding")
        }
    };
    match value(doc, font, b"Encoding") {
        Some(Object::Name(name)) => named_table(doc, name),
        Some(Object::Dictionary(encoding)) => {
            let base = value(doc, encoding, b"BaseEncoding").and_then(|b| b.as_name().ok());
            let mut table = base.map_or_else(own_encoding, |name| named_table(doc, name));
            let differences = array(doc, encoding, b"Differences").unwrap_or_default();
            apply_differences(doc, &mut table, differences, budget);
            table
        }
        _ => own_encoding(),
    }
}

/// Dingbats are signs, not text, and stand as bullets. Of the font Symbol only its bullet is known here.
fn symbol_table(name: &str) -> Option<Vec<Option<String>>> {
    let is_signs = ["ZapfDingbats", "Wingdings", "Webdings"]
        .iter()
        .any(|signs| name.starts_with(signs));
    if !is_signs && !name.starts_with("Symbol") {
        return None;
    }
    let mut table = vec![is_signs.then(|| BULLET.to_string()); 256];
    table[usize::from(b' ')] = Some(" ".to_string());
    table[0xB7] = Some(BULLET.to_string());
    Some(table)
}

/// `/Differences` holds a code, then the names of the glyphs from that code on.
fn apply_differences(
    doc: &Document,
    table: &mut [Option<String>],
    differences: &[Object],
    budget: &mut Budget,
) {
    let mut code = 0;
    for entry in differences {
        if !budget.spend(
            entry
                .as_name()
                .map_or(1, |name| NAME_COST * (1 + name.len())),
        ) {
            // What the remaining names would change is not known.
            table.fill(None);
            return;
        }
        match entry {
            Object::Integer(first) => code = usize::try_from(*first).unwrap_or(usize::MAX),
            Object::Name(name) => {
                if let Some(entry) = table.get_mut(code) {
                    *entry = named_glyph(doc, &String::from_utf8_lossy(name));
                }
                code = code.saturating_add(1);
            }
            _ => {}
        }
    }
}

/// The characters of a glyph name: `eight`, `eight.tnum`, `f_i`, `uni20AC` or `u20AC`.
fn named_glyph(doc: &Document, name: &str) -> Option<String> {
    let base = name.split('.').next().filter(|base| !base.is_empty())?;
    let text: String = base
        .split('_')
        .map(|part| glyph_part(doc, part))
        .collect::<Option<_>>()?;
    (text.len() <= MAX_CHARACTERS).then_some(text)
}

fn glyph_part(doc: &Document, name: &str) -> Option<String> {
    let differences = vec![
        Object::from(i64::from(FREE_CODE)),
        Object::Name(name.as_bytes().to_vec()),
    ];
    let encoding = dictionary! { "Type" => "Encoding", "Differences" => differences };
    let font = dictionary! { "Type" => "Font", "Encoding" => encoding };
    decode(doc, &font, FREE_CODE).or_else(|| {
        let digits = name.strip_prefix("uni").or(name.strip_prefix('u'))?;
        let character = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
        known(&character.to_string()).filter(|_| digits.len() >= 4)
    })
}
