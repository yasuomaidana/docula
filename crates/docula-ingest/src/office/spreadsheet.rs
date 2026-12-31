use super::parts::{odf_header_marks, unread_parts};
use super::text::note;
use super::zipio::{open_archive, read_entry};
use super::{born_digital_routes, ods, text_span, unread_span, xlsx};
use crate::error::IngestError;
use crate::types::PageRoute;
use docula_core::{BoundingBox, Doubt, SpatialSpan, SpreadsheetSubtype};
use std::io::Cursor;

/// Extracted tabular cell containing text, grid coordinates, and cell reference.
#[derive(Clone, Debug, PartialEq)]
pub struct SpreadsheetCell {
    /// Excel-style alphanumeric coordinate (e.g., "A1", "C14").
    pub reference: String,
    /// 0-indexed row index.
    pub row: usize,
    /// 0-indexed column index.
    pub col: usize,
    /// Raw textual value.
    pub value: String,
}

/// Extracted worksheet containing cells and grid boundaries.
#[derive(Clone, Debug, PartialEq)]
pub struct SpreadsheetSheet {
    /// Worksheet name or title.
    pub name: String,
    /// 0-indexed sheet order.
    pub index: usize,
    /// Ordered list of populated cells.
    pub cells: Vec<SpreadsheetCell>,
    /// Highest row index encountered.
    pub max_row: usize,
    /// Highest column index encountered.
    pub max_col: usize,
    /// What the file has on this sheet, or in its headers and footers, that is not in `cells`.
    pub unread: Vec<Doubt>,
}

impl SpreadsheetSheet {
    /// Creates a new worksheet container.
    #[must_use]
    pub fn new(name: impl Into<String>, index: usize) -> Self {
        Self {
            name: name.into(),
            index,
            cells: Vec::new(),
            max_row: 0,
            max_col: 0,
            unread: Vec::new(),
        }
    }

    /// Adds a cell to the worksheet, tracking maximum dimensions.
    pub fn add_cell(&mut self, cell: SpreadsheetCell) {
        if cell.row > self.max_row {
            self.max_row = cell.row;
        }
        if cell.col > self.max_col {
            self.max_col = cell.col;
        }
        self.cells.push(cell);
    }

    /// Projects tabular cells into normalized $[0.0, 1.0]$ spatial spans. Each cause in `unread` has a row of its own below
    /// them: a span with U+FFFD and confidence 0.
    #[must_use]
    pub fn to_spatial_spans(&self) -> Vec<SpatialSpan> {
        let total_rows = self.max_row as f32 + 1.0 + self.unread.len() as f32;
        let total_cols = (self.max_col + 1).max(1) as f32;

        let row_height = 1.0 / total_rows;
        let col_width = 1.0 / total_cols;

        let place = |row: usize, col: usize| {
            let x0 = (col as f32 * col_width).clamp(0.0, 1.0);
            let y0 = (row as f32 * row_height).clamp(0.0, 1.0);
            let x1 = (x0 + col_width * 0.95).clamp(0.0, 1.0);
            let y1 = (y0 + row_height * 0.90).clamp(0.0, 1.0);
            BoundingBox::from_coords_clamped(x0, y0, x1, y1)
        };

        let cells = self.cells.iter();
        let cells =
            cells.map(|cell| text_span(cell.value.clone(), place(cell.row, cell.col), self.index));
        let unread = (self.max_row.saturating_add(1)..).zip(&self.unread);
        let unread = unread.map(|(row, &doubt)| unread_span(doubt, place(row, 0), self.index));
        cells.chain(unread).collect()
    }
}

/// Extracted spreadsheet workbook containing multiple sheets.
#[derive(Clone, Debug, PartialEq)]
pub struct SpreadsheetWorkbook {
    /// Sheets in the workbook.
    pub sheets: Vec<SpreadsheetSheet>,
}

impl SpreadsheetWorkbook {
    /// Converts workbook sheets into born-digital page routes.
    #[must_use]
    pub fn to_page_routes(&self) -> Vec<PageRoute> {
        born_digital_routes(self.sheets.iter().map(SpreadsheetSheet::to_spatial_spans))
    }
}

/// Pure-Rust parser for spreadsheet and tabular file formats.
pub struct SpreadsheetReader;

impl SpreadsheetReader {
    /// Ingests spreadsheet bytes based on subtype into a [`SpreadsheetWorkbook`].
    pub fn read_bytes(
        subtype: SpreadsheetSubtype,
        bytes: &[u8],
    ) -> Result<SpreadsheetWorkbook, IngestError> {
        dispatch_subtype!(subtype, bytes;
            SpreadsheetSubtype::Csv => Self::read_csv,
            SpreadsheetSubtype::Tsv => Self::read_tsv,
            SpreadsheetSubtype::Xlsx => Self::read_xlsx,
            SpreadsheetSubtype::Ods => Self::read_ods;
        SpreadsheetSubtype::Xls => "Legacy binary .xls format is deprecated; please convert to .xlsx or .csv")
    }

    /// Parses RFC 4180 CSV byte streams.
    pub fn read_csv(bytes: &[u8]) -> Result<SpreadsheetWorkbook, IngestError> {
        Self::read_delimited(bytes, b',')
    }

    /// Parses tab-separated value (TSV) byte streams.
    pub fn read_tsv(bytes: &[u8]) -> Result<SpreadsheetWorkbook, IngestError> {
        Self::read_delimited(bytes, b'\t')
    }

    fn read_delimited(bytes: &[u8], delimiter: u8) -> Result<SpreadsheetWorkbook, IngestError> {
        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(Cursor::new(bytes));

        let mut sheet = SpreadsheetSheet::new("Sheet1", 0);

        for (row_idx, result) in rdr.records().enumerate() {
            let record = result.map_err(|e| IngestError::OfficeFormat(e.to_string()))?;
            for (col_idx, field) in record.iter().enumerate() {
                let trimmed = field.trim();
                if !trimmed.is_empty() {
                    let cell_ref = format_cell_reference(row_idx, col_idx);
                    sheet.add_cell(SpreadsheetCell {
                        reference: cell_ref,
                        row: row_idx,
                        col: col_idx,
                        value: trimmed.to_string(),
                    });
                }
            }
        }

        Ok(SpreadsheetWorkbook {
            sheets: vec![sheet],
        })
    }

    /// Parses Microsoft Excel OpenXML (`.xlsx`) ZIP streams. The sheets are in the order of the workbook.
    pub fn read_xlsx(bytes: &[u8]) -> Result<SpreadsheetWorkbook, IngestError> {
        let sheets = xlsx::read_sheets(bytes)?;
        Ok(SpreadsheetWorkbook { sheets })
    }

    /// Parses OpenDocument Spreadsheet (`.ods`) ZIP streams.
    pub fn read_ods(bytes: &[u8]) -> Result<SpreadsheetWorkbook, IngestError> {
        let mut archive = open_archive(bytes, "ODS")?;
        let mut sheets = ods::read_sheets(&read_entry(&mut archive, "content.xml", "ODS")?)?;
        if sheets.is_empty() {
            sheets.push(SpreadsheetSheet::new("Sheet1", 0));
        }
        let headers = unread_parts(&mut archive, &["styles.xml"], odf_header_marks)?;
        for doubt in headers {
            note(&mut sheets[0].unread, doubt);
        }
        Ok(SpreadsheetWorkbook { sheets })
    }
}

/// Formats 0-indexed row and column into Excel-style cell coordinates (e.g. `(0, 0) -> "A1"`).
pub(crate) fn format_cell_reference(row: usize, mut col: usize) -> String {
    let mut col_str = String::new();
    loop {
        let rem = (col % 26) as u8;
        col_str.insert(0, (b'A' + rem) as char);
        if col < 26 {
            break;
        }
        col = (col / 26) - 1;
    }
    format!("{}{}", col_str, row.saturating_add(1))
}
