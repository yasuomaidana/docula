//! Reads the sheets of Excel files (`.xlsx`).

use super::parts::{is_page_number, ordered_parts};
use super::spreadsheet::{SpreadsheetCell, SpreadsheetSheet, format_cell_reference};
use super::text::{Mark, note, read_page};
use super::xml::{OfficeXml, Piece};
use super::zipio::{OfficeArchive, open_archive, read_entry};
use crate::error::IngestError;
use docula_core::Doubt;
use quick_xml::events::BytesStart;

const WORKBOOK: &str = "xl/workbook.xml";
const SHARED_STRINGS: &str = "xl/sharedStrings.xml";

pub(crate) fn read_sheets(bytes: &[u8]) -> Result<Vec<SpreadsheetSheet>, IngestError> {
    let mut archive = open_archive(bytes, "XLSX")?;
    let strings = shared_strings(&mut archive)?;
    let parts = ordered_parts(
        &mut archive,
        ["xl", "workbook", "sheet", "worksheets/sheet"],
    )?;
    if parts.is_empty() {
        return Err(IngestError::OfficeFormat(
            "No worksheets found in XLSX".into(),
        ));
    }
    let is_calculated = !asks_to_calculate(&mut archive)?;
    let mut sheets = Vec::with_capacity(parts.len());
    for (index, part) in parts.into_iter().enumerate() {
        let xml = read_entry(&mut archive, &part.path, "XLSX")?;
        let name = part.name.unwrap_or_else(|| format!("Sheet{}", index + 1));
        let sheet = SpreadsheetSheet::new(name, index);
        sheets.push(
            SheetReader::new(sheet, &strings, is_calculated)
                .read(OfficeXml::new(&xml, &part.path))?,
        );
    }
    Ok(sheets)
}

/// The texts that cells refer to by their number.
fn shared_strings(archive: &mut OfficeArchive<'_>) -> Result<Vec<String>, IngestError> {
    fn marks(element: &BytesStart<'_>) -> Mark {
        match element.local_name().as_ref() {
            "si" => Mark::Paragraph,
            "t" => Mark::Text,
            // How a Japanese text is spoken
            "rPh" => Mark::Skip(None),
            _ => Mark::Other,
        }
    }
    if archive.index_for_name(SHARED_STRINGS).is_none() {
        return Ok(Vec::new());
    }
    let xml = read_entry(archive, SHARED_STRINGS, "XLSX")?;
    Ok(read_page(&xml, SHARED_STRINGS, marks)?.into_paragraphs())
}

/// Whether the workbook asks the program that opens it to calculate all formulas. XlsxWriter does, and stores 0 as the
/// result of each one.
fn asks_to_calculate(archive: &mut OfficeArchive<'_>) -> Result<bool, IngestError> {
    if archive.index_for_name(WORKBOOK).is_none() {
        return Ok(false);
    }
    let xml = read_entry(archive, WORKBOOK, "XLSX")?;
    let mut xml = OfficeXml::new(&xml, WORKBOOK);
    while let Some(piece) = xml.next()? {
        if let Piece::Open(element) = piece
            && element.local_name().as_ref() == "calcPr"
        {
            let on_load = xml.attribute(&element, "fullCalcOnLoad")?;
            return Ok(matches!(on_load.as_deref(), Some("1" | "true")));
        }
    }
    Ok(false)
}

/// The cell that is being read.
#[derive(Default)]
struct Cell {
    kind: String,
    value: String,
    has_formula: bool,
}

struct SheetReader<'s> {
    sheet: SpreadsheetSheet,
    strings: &'s [String],
    /// Whether a formula with the result 0 was calculated.
    is_calculated: bool,
    /// The place of the cell, or of the next one when a cell does not say its place.
    row: usize,
    col: usize,
    cell: Cell,
    /// Whether the text belongs to the value of the cell.
    in_value: bool,
    /// Whether it belongs to a header or footer.
    in_header: bool,
    header: String,
}

impl<'s> SheetReader<'s> {
    fn new(sheet: SpreadsheetSheet, strings: &'s [String], is_calculated: bool) -> Self {
        Self {
            sheet,
            strings,
            is_calculated,
            row: 0,
            col: 0,
            cell: Cell::default(),
            in_value: false,
            in_header: false,
            header: String::new(),
        }
    }

    fn read(mut self, mut xml: OfficeXml<'_>) -> Result<SpreadsheetSheet, IngestError> {
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Open(element) if element.local_name().as_ref() == "rPh" => {
                    xml.skip()?;
                }
                Piece::Open(element) => self.open(&element, &xml)?,
                Piece::Close(element) => self.close(element.local_name().as_ref()),
                Piece::Text(text) if self.in_value => self.cell.value.push_str(&text),
                Piece::Text(text) if self.in_header => self.header.push_str(&text),
                Piece::Text(_) => {}
            }
        }
        Ok(self.sheet)
    }

    fn open(&mut self, element: &BytesStart<'_>, xml: &OfficeXml<'_>) -> Result<(), IngestError> {
        match element.local_name().as_ref() {
            "row" => {
                self.col = 0;
                if let Some(number) = xml.attribute(element, "r")? {
                    let number: usize = number.parse().map_err(|e| xml.fault(e))?;
                    self.row = number.saturating_sub(1);
                }
            }
            "c" => {
                if let Some(place) = xml.attribute(element, "r")? {
                    let place = parse_cell_reference(&place);
                    (self.row, self.col) = place.ok_or_else(|| xml.fault("a cell has no place"))?;
                }
                self.cell = Cell {
                    kind: xml.attribute(element, "t")?.unwrap_or_default(),
                    ..Cell::default()
                };
            }
            "v" | "t" => self.in_value = true,
            "f" => self.cell.has_formula = true,
            name if is_header(name) => self.in_header = true,
            "drawing" | "picture" | "oleObject" | "legacyDrawingHF" => {
                note(&mut self.sheet.unread, Doubt::UnreadPicture);
            }
            // Comments, and buttons with a text
            "legacyDrawing" | "control" => note(&mut self.sheet.unread, Doubt::UnreadPart),
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, name: &str) {
        match name {
            "row" => self.row = self.row.saturating_add(1),
            "c" => self.end_cell(),
            "v" | "t" => self.in_value = false,
            name if is_header(name) => {
                self.in_header = false;
                if !is_page_number(&without_codes(&std::mem::take(&mut self.header))) {
                    note(&mut self.sheet.unread, Doubt::UnreadPart);
                }
            }
            _ => {}
        }
    }

    fn end_cell(&mut self) {
        let cell = std::mem::take(&mut self.cell);
        let value = cell.value.trim();
        let is_zero = value.parse::<f64>() == Ok(0.0);
        let has_result = !value.is_empty() && (self.is_calculated || !is_zero);
        let value = match cell.kind.as_str() {
            "s" if !value.is_empty() => {
                let text = value
                    .parse()
                    .ok()
                    .and_then(|at: usize| self.strings.get(at));
                text.map_or("\u{FFFD}", String::as_str)
            }
            "str" => value,
            // The program that wrote the file did not calculate the result
            _ if cell.has_formula && !has_result => "\u{FFFD}",
            _ => value,
        };
        if !value.trim().is_empty() {
            self.sheet.add_cell(SpreadsheetCell {
                reference: format_cell_reference(self.row, self.col),
                row: self.row,
                col: self.col,
                value: value.to_string(),
            });
        }
        self.col = self.col.saturating_add(1);
    }
}

fn is_header(name: &str) -> bool {
    [
        "oddHeader",
        "oddFooter",
        "evenHeader",
        "evenFooter",
        "firstHeader",
        "firstFooter",
    ]
    .contains(&name)
}

/// The text of a header or footer without its codes, such as `&P` for the number of the page, `&12` for the size of the
/// font, `&"Arial"` for its name and `&K00FF00` for its colour.
fn without_codes(header: &str) -> String {
    let mut text = String::new();
    let mut chars = header.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '&' {
            text.push(character);
            continue;
        }
        match chars.next() {
            Some('&') => text.push('&'),
            Some('"') => chars.by_ref().take_while(|&c| c != '"').for_each(drop),
            Some('K') => chars.by_ref().take(6).for_each(drop),
            Some(c) if c.is_ascii_digit() => while chars.next_if(char::is_ascii_digit).is_some() {},
            _ => text.push(' '),
        }
    }
    text
}

/// The row and column of a cell such as "B12", both from 0.
fn parse_cell_reference(reference: &str) -> Option<(usize, usize)> {
    let digits = reference.find(|c: char| c.is_ascii_digit())?;
    let (letters, row) = reference.split_at(digits);
    let mut col: usize = 0;
    for letter in letters.chars() {
        let value = letter.to_digit(36).filter(|value| *value >= 10)? as usize - 9;
        col = col.checked_mul(26)?.checked_add(value)?;
    }
    Some((
        row.parse::<usize>().ok()?.checked_sub(1)?,
        col.checked_sub(1)?,
    ))
}
