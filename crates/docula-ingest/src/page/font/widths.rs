//! How wide the characters of a font are, in parts of the font size.

use super::super::budget::Budget;
use super::super::lookup::{array, dictionary, number, value};
use super::ranges::RangeMap;
use super::standard_widths::StandardWidths;
use lopdf::{Dictionary, Document, Object};

/// Width of a character when the font states none.
const UNKNOWN_WIDTH: f32 = 0.5;
/// The characters of a composite font are numbered up to this.
const LAST_CODE: u32 = 0xFFFF;
/// Width of a blank in Helvetica and Times.
const BLANK_WIDTH: f32 = 0.27;

#[derive(Debug)]
pub(super) struct Widths {
    by_code: RangeMap<f32>,
    /// For the other codes.
    default: f32,
    /// Whether they are stated, or those of a standard font.
    pub are_known: bool,
}

impl Widths {
    pub fn unknown() -> Self {
        Self {
            by_code: RangeMap::default(),
            default: UNKNOWN_WIDTH,
            are_known: false,
        }
    }

    pub fn get(&self, code: u32) -> f32 {
        self.by_code.get(code).copied().unwrap_or(self.default)
    }

    /// The widths of a font with one-byte codes. `name` is that of the font, `table` has the characters of its codes.
    pub fn simple(doc: &Document, font: &Dictionary, name: &str, table: &[Option<String>]) -> Self {
        let mut widths = Self::unknown();
        let matrix = array(doc, font, b"FontMatrix");
        let scale = matrix.and_then(|m| number(m.first())).unwrap_or(0.001);
        let first = number(value(doc, font, b"FirstChar")).unwrap_or(0.0) as u32;
        let stated = array(doc, font, b"Widths").unwrap_or_default();
        for (width, code) in stated.iter().take(256).zip(first..=u32::MAX) {
            if let Some(width) = resolved(doc, width) {
                widths.by_code.insert(code, code, width * scale);
            }
        }
        if widths.by_code.is_empty() {
            return widths.standard(name, table);
        }
        widths.are_known = true;
        let missing = dictionary(doc, font, b"FontDescriptor")
            .and_then(|descriptor| number(value(doc, descriptor, b"MissingWidth")));
        match missing {
            Some(width) => widths.default = width * scale,
            None if widths.by_code.get(32).is_none() => widths.by_code.insert(32, 32, BLANK_WIDTH),
            None => {}
        }
        widths
    }

    /// The widths of a font that states none, which only the standard fonts may do.
    fn standard(mut self, name: &str, table: &[Option<String>]) -> Self {
        self.by_code.insert(32, 32, BLANK_WIDTH);
        let Some(widths) = StandardWidths::of(name) else {
            return self;
        };
        self.are_known = true;
        for (text, code) in table.iter().zip(0..) {
            if let Some(character) = text.as_ref().and_then(|text| text.chars().next()) {
                self.by_code.insert(code, code, widths.get(character));
            }
        }
        self
    }

    /// The widths of a composite font. `/W` holds `first [width width ...]` and `first last width`.
    pub fn composite(doc: &Document, descendant: Option<&Dictionary>, budget: &mut Budget) -> Self {
        let default = descendant.and_then(|font| number(value(doc, font, b"DW")));
        let mut widths = Self {
            default: default.unwrap_or(1000.0) / 1000.0,
            are_known: descendant.is_some(),
            ..Self::unknown()
        };
        let entries = descendant.and_then(|font| array(doc, font, b"W"));
        let mut entries = entries.unwrap_or_default();
        while let [first, second, rest @ ..] = entries {
            let Some(first) = resolved(doc, first).map(|code| code as u32) else {
                break;
            };
            entries = rest;
            let list = doc.dereference(second).ok();
            let list = list.and_then(|(_, list)| list.as_array().ok());
            if !budget.spend(4 + 4 * list.map_or(0, Vec::len)) {
                widths.are_known = false;
                break;
            }
            if let Some(list) = list {
                for (width, code) in list.iter().zip(first..=LAST_CODE) {
                    widths.insert(code, code, resolved(doc, width));
                }
            } else if let ([width, rest @ ..], Some(last)) = (rest, resolved(doc, second)) {
                widths.insert(first, last as u32, resolved(doc, width));
                entries = rest;
            }
        }
        widths
    }

    fn insert(&mut self, first: u32, last: u32, thousandths: Option<f32>) {
        let width = thousandths.unwrap_or(1000.0) / 1000.0;
        self.by_code.insert(first, last, width);
    }
}

/// A number, or the number a reference names. Longer chains of references are not followed: there can be a million
/// entries.
fn resolved(doc: &Document, object: &Object) -> Option<f32> {
    match object {
        Object::Reference(id) => number(doc.objects.get(id)),
        object => number(Some(object)),
    }
}
