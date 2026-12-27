//! From the codes in a string to characters and their widths.
//!
//! A code is looked up in the `/ToUnicode` map of the font first, then in its encoding. A code that is in neither has
//! no known character; it is never left out or guessed.

use super::lookup::{array, dictionary, number, value};
use lopdf::{Dictionary, Document, Encoding, Object, dictionary};
use std::collections::BTreeMap;

/// Width of a character, in parts of the font size, when the font states none.
const UNKNOWN_WIDTH: f32 = 0.5;
/// Width of a blank in Helvetica and Times.
const BLANK_WIDTH: f32 = 0.27;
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
    to_unicode: Option<Encoding<'static>>,
    /// The characters of the 256 codes of a simple font.
    table: Vec<Option<String>>,
    is_utf16: bool,
    /// First code of a range, with its last code and width.
    widths: BTreeMap<u32, (u32, f32)>,
    default_width: f32,
}

impl Font {
    /// Stands in for a font that is not there.
    pub fn unknown() -> Self {
        Self {
            codes: Codes::OneByte,
            to_unicode: None,
            table: vec![None; 256],
            is_utf16: false,
            widths: BTreeMap::new(),
            default_width: UNKNOWN_WIDTH,
        }
    }

    pub fn load(doc: &Document, font: &Dictionary) -> Self {
        let common = Self {
            to_unicode: to_unicode(doc, font),
            ..Self::unknown()
        };
        if value(doc, font, b"Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type0") {
            return common.composite(doc, font);
        }
        let (widths, default_width) = simple_widths(doc, font);
        Self {
            table: simple_table(doc, font),
            widths,
            default_width,
            ..common
        }
    }

    fn composite(self, doc: &Document, font: &Dictionary) -> Self {
        let encoding = value(doc, font, b"Encoding").and_then(|e| e.as_name().ok());
        let encoding = encoding.unwrap_or_default();
        let is_utf16 = encoding.starts_with(b"Uni")
            && encoding.windows(4).any(|w| w == b"UCS2" || w == b"UTF1")
            && !encoding.windows(4).any(|w| w == b"UTF8" || w == b"UTF3");
        let descendant = array(doc, font, b"DescendantFonts")
            .and_then(|fonts| doc.dereference(fonts.first()?).ok()?.1.as_dict().ok());
        let default = descendant.and_then(|font| number(value(doc, font, b"DW")));
        let widths = descendant.and_then(|font| array(doc, font, b"W"));
        Self {
            codes: if is_utf16 || encoding.starts_with(b"Identity") {
                Codes::TwoBytes
            } else {
                Codes::Mixed
            },
            is_utf16,
            widths: composite_widths(doc, widths.unwrap_or_default()),
            default_width: default.unwrap_or(1000.0) / 1000.0,
            ..self
        }
    }

    /// The codes of a string, in order.
    pub fn glyphs(&self, mut bytes: &[u8]) -> Vec<Glyph> {
        let mut glyphs = Vec::with_capacity(bytes.len());
        while !bytes.is_empty() {
            let (length, text) = self.next(bytes);
            let (code, rest) = bytes.split_at(length);
            glyphs.push(Glyph {
                text,
                width: self.width(number_of(code)),
                is_word_space: code == b" ",
            });
            bytes = rest;
        }
        glyphs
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
                (length, text.ok().filter(|text| is_known(text)))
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
        let Some(Encoding::UnicodeMapEncoding(map)) = &self.to_unicode else {
            return None;
        };
        let units = map.get(number_of(code), code.len() as u8)?;
        String::from_utf16(&units)
            .ok()
            .filter(|text| is_known(text))
    }

    fn width(&self, code: u32) -> f32 {
        let range = self.widths.range(..=code).next_back();
        range
            .filter(|(_, (last, _))| code <= *last)
            .map_or(self.default_width, |(_, (_, width))| *width)
    }
}

fn number_of(code: &[u8]) -> u32 {
    code.iter()
        .fold(0, |number, byte| (number << 8) | u32::from(*byte))
}

/// Whether a map gives characters with a meaning: not "replacement", nothing, or a private code.
fn is_known(text: &str) -> bool {
    let has_no_meaning = |c| matches!(c, '\0' | '\u{FFFD}' | '\u{E000}'..='\u{F8FF}');
    !text.is_empty() && !text.contains(has_no_meaning)
}

fn to_unicode(doc: &Document, font: &Dictionary) -> Option<Encoding<'static>> {
    let map = font.get(b"ToUnicode").ok()?.clone();
    // Without an /Encoding, `lopdf` reads the map; with one it would leave the map out.
    let only_map = dictionary! { "Type" => "Font", "ToUnicode" => map };
    match only_map.get_font_encoding(doc).ok()? {
        Encoding::UnicodeMapEncoding(map) => Some(Encoding::UnicodeMapEncoding(map)),
        _ => None,
    }
}

/// What `lopdf` reads for one code of a font with this `/Encoding`.
fn decode(doc: &Document, encoding: &Dictionary, code: u8) -> Option<String> {
    let encoding = encoding.get_font_encoding(doc).ok()?;
    let text = Document::decode_text(&encoding, &[code]).ok()?;
    Some(text).filter(|text| is_known(text))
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

/// The characters of a simple font by its `/Encoding`, or by its name if it is one of the symbol fonts.
fn simple_table(doc: &Document, font: &Dictionary) -> Vec<Option<String>> {
    if let Some(table) = symbol_table(doc, font) {
        return table;
    }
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
            apply_differences(doc, &mut table, differences);
            table
        }
        _ => own_encoding(),
    }
}

/// Dingbats are signs, not text, and stand as bullets. Of the font Symbol only its bullet is known here.
fn symbol_table(doc: &Document, font: &Dictionary) -> Option<Vec<Option<String>>> {
    let name = value(doc, font, b"BaseFont")?.as_name().ok()?;
    let name = String::from_utf8_lossy(name);
    let name = name.split_once('+').map_or(&*name, |(_, name)| name);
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
fn apply_differences(doc: &Document, table: &mut [Option<String>], differences: &[Object]) {
    let mut code = 0;
    for entry in differences {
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
    base.split('_').map(|part| glyph_part(doc, part)).collect()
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
        Some(character.to_string()).filter(|text| digits.len() >= 4 && is_known(text))
    })
}

/// The widths of a simple font, and the width of its other codes.
fn simple_widths(doc: &Document, font: &Dictionary) -> (BTreeMap<u32, (u32, f32)>, f32) {
    let matrix = array(doc, font, b"FontMatrix");
    let scale = matrix.and_then(|m| number(m.first())).unwrap_or(0.001);
    let first = number(value(doc, font, b"FirstChar")).unwrap_or(0.0) as u32;
    let mut widths: BTreeMap<_, _> = array(doc, font, b"Widths")
        .unwrap_or_default()
        .iter()
        .take(256)
        .zip(first..)
        .filter_map(|(width, code)| Some((code, (code, resolved(doc, width)? * scale))))
        .collect();
    let missing = dictionary(doc, font, b"FontDescriptor")
        .filter(|_| !widths.is_empty())
        .and_then(|descriptor| number(value(doc, descriptor, b"MissingWidth")));
    if missing.is_none() {
        widths.entry(32).or_insert((32, BLANK_WIDTH));
    }
    (widths, missing.map_or(UNKNOWN_WIDTH, |width| width * scale))
}

fn resolved(doc: &Document, object: &Object) -> Option<f32> {
    number(doc.dereference(object).ok().map(|(_, object)| object))
}

/// `/W` holds `first [width width ...]` and `first last width`.
fn composite_widths(doc: &Document, mut entries: &[Object]) -> BTreeMap<u32, (u32, f32)> {
    let mut widths = BTreeMap::new();
    while let [first, second, rest @ ..] = entries {
        let Some(first) = resolved(doc, first).map(|code| code as u32) else {
            break;
        };
        entries = rest;
        if let Ok((_, Object::Array(list))) = doc.dereference(second) {
            for (width, code) in list.iter().zip(first..) {
                widths.insert(
                    code,
                    (code, resolved(doc, width).unwrap_or(1000.0) / 1000.0),
                );
            }
        } else if let ([width, rest @ ..], Some(last)) = (rest, resolved(doc, second)) {
            let width = resolved(doc, width).unwrap_or(1000.0) / 1000.0;
            widths.insert(first, (last as u32, width));
            entries = rest;
        }
    }
    widths
}
