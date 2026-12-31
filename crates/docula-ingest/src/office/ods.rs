//! Reads the sheets of OpenDocument Spreadsheets (`.ods`).

use super::spreadsheet::{SpreadsheetCell, SpreadsheetSheet, format_cell_reference};
use super::text::{Gatherer, PageText, note, odf_marks, repeated};
use super::xml::{OfficeXml, Piece};
use crate::error::IngestError;
use docula_core::Doubt;
use quick_xml::events::BytesStart;

/// How many bytes the copies of repeated cells may take, with [`COPY`] for each beside its text.
const MAX_COPIES: usize = 32_000_000;
const COPY: usize = 100;

#[derive(Default)]
struct OdsReader {
    sheets: Vec<SpreadsheetSheet>,
    row: usize,
    /// The first cell of this row in the sheet.
    row_start: usize,
    row_repeats: usize,
    col: usize,
    col_repeats: usize,
    /// Whether the cell has a value, which the file need not repeat as text.
    has_value: bool,
    /// The bytes that the copies took.
    copied: usize,
}

/// The sheets of `content.xml`.
pub(crate) fn read_sheets(xml: &str) -> Result<Vec<SpreadsheetSheet>, IngestError> {
    let mut xml = OfficeXml::new(xml, "content.xml");
    let mut text = Gatherer::new(odf_marks);
    let mut reader = OdsReader::default();
    while let Some(piece) = xml.next()? {
        match &piece {
            Piece::Open(element) => {
                if element.name().as_ref() == "table:table" {
                    let name = xml.attribute(element, "table:name")?;
                    reader.start_sheet(name);
                }
                if is_cell(element.name().as_ref()) {
                    reader.add_beside_cells(&text.take_page());
                    reader.has_value = has_value(element, &xml)?;
                }
                reader.start(element);
            }
            Piece::Close(element) => match element.name().as_ref() {
                name if is_cell(name) => reader.end_cell(&text.take_page(), &xml)?,
                "table:table-row" => reader.end_row(&xml)?,
                "table:table" => reader.add_beside_cells(&text.take_page()),
                _ => {}
            },
            Piece::Text(_) => {}
        }
        text.feed(&mut xml, &piece)?;
    }
    reader.add_beside_cells(&text.take_page());
    Ok(reader.sheets)
}

/// A covered cell lies under a merged one.
fn is_cell(name: &str) -> bool {
    matches!(name, "table:table-cell" | "table:covered-table-cell")
}

/// Whether a cell has a value or a formula. An empty string is no value.
fn has_value(cell: &BytesStart<'_>, xml: &OfficeXml<'_>) -> Result<bool, IngestError> {
    Ok(match xml.attribute(cell, "office:value-type")?.as_deref() {
        Some("string") => {
            let text = xml.attribute(cell, "office:string-value")?;
            text.is_some_and(|text| !text.trim().is_empty())
        }
        Some(_) => true,
        None => xml.attribute(cell, "table:formula")?.is_some(),
    })
}

impl OdsReader {
    fn start_sheet(&mut self, name: Option<String>) {
        let name = name.unwrap_or_else(|| "Sheet".to_string());
        let sheet = SpreadsheetSheet::new(name, self.sheets.len());
        self.sheets.push(sheet);
        (self.row, self.row_start) = (0, 0);
    }

    fn start(&mut self, element: &BytesStart<'_>) {
        match element.name().as_ref() {
            "table:table-row" => {
                self.col = 0;
                self.row_repeats = repeated(element, "table:number-rows-repeated");
                self.row_start = self.sheets.last().map_or(0, |sheet| sheet.cells.len());
            }
            name if is_cell(name) => {
                self.col_repeats = repeated(element, "table:number-columns-repeated");
            }
            _ => {}
        }
    }

    /// Notes what a sheet has beside its cells: pictures, and text in shapes.
    fn add_beside_cells(&mut self, page: &PageText) {
        let Some(sheet) = self.sheets.last_mut() else {
            return;
        };
        let has_text = !page.lines().is_empty();
        let text = has_text.then_some(Doubt::UnreadPart);
        let unread = page.unread.iter().copied().chain(text);
        unread.for_each(|doubt| note(&mut sheet.unread, doubt));
    }

    fn end_cell(&mut self, page: &PageText, xml: &OfficeXml<'_>) -> Result<(), IngestError> {
        let first = self.col;
        self.col = first.saturating_add(self.col_repeats);
        let Some(sheet) = self.sheets.last_mut() else {
            return Ok(());
        };
        let unread = page.unread.iter().copied();
        unread.for_each(|doubt| note(&mut sheet.unread, doubt));
        let mut value = page.lines().join("\n");
        if value.is_empty() && self.has_value {
            value.push('\u{FFFD}');
        }
        if value.is_empty() {
            return Ok(());
        }
        self.copy(self.col_repeats - 1, value.len(), xml)?;
        for col in first..self.col {
            self.add(self.row, col, value.clone());
        }
        Ok(())
    }

    fn end_row(&mut self, xml: &OfficeXml<'_>) -> Result<(), IngestError> {
        let first = self.row;
        self.row = first.saturating_add(self.row_repeats);
        if self.row_repeats == 1 {
            return Ok(());
        }
        let cells = self.sheets.last().map(|sheet| sheet.cells.as_slice());
        let cells = cells
            .unwrap_or_default()
            .get(self.row_start..)
            .map(<[_]>::to_vec);
        let cells = cells.ok_or_else(|| xml.fault("a table stands inside a table"))?;
        if cells.is_empty() {
            return Ok(());
        }
        let bytes = cells.iter().map(|cell| cell.value.len() + COPY).sum();
        self.copy(self.row_repeats - 1, bytes, xml)?;
        for row in first + 1..self.row {
            for cell in &cells {
                self.add(row, cell.col, cell.value.clone());
            }
        }
        Ok(())
    }

    /// Counts copies. A small file can ask for more than the memory holds.
    fn copy(&mut self, times: usize, bytes: usize, xml: &OfficeXml<'_>) -> Result<(), IngestError> {
        let bytes = times.saturating_mul(bytes.saturating_add(COPY));
        self.copied = self.copied.saturating_add(bytes);
        if self.copied > MAX_COPIES {
            return Err(xml.fault("its cells are repeated too often"));
        }
        Ok(())
    }

    fn add(&mut self, row: usize, col: usize, value: String) {
        if let Some(sheet) = self.sheets.last_mut() {
            let reference = format_cell_reference(row, col);
            sheet.add_cell(SpreadsheetCell {
                reference,
                row,
                col,
                value,
            });
        }
    }
}
