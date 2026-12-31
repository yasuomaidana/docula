//! Small office files, made in the test, and what the router reads of them.

use docula_core::{
    DocumentSource, Doubt, OfficeFormat, PresentationSubtype, SpatialSpan, SpreadsheetSubtype,
    WordSubtype,
};
use docula_ingest::{DocumentRouter, IngestError, PageRoute};

#[path = "../common/zip_fixture.rs"]
mod zip_fixture;
pub use zip_fixture::zip_archive;

pub const DOCX: OfficeFormat = OfficeFormat::WordProcessing(WordSubtype::Docx);
pub const ODT: OfficeFormat = OfficeFormat::WordProcessing(WordSubtype::Odt);
pub const RTF: OfficeFormat = OfficeFormat::WordProcessing(WordSubtype::Rtf);
pub const PPTX: OfficeFormat = OfficeFormat::Presentation(PresentationSubtype::Pptx);
pub const ODP: OfficeFormat = OfficeFormat::Presentation(PresentationSubtype::Odp);
pub const XLSX: OfficeFormat = OfficeFormat::Spreadsheet(SpreadsheetSubtype::Xlsx);
pub const ODS: OfficeFormat = OfficeFormat::Spreadsheet(SpreadsheetSubtype::Ods);

/// The name of the part with the text of the first page.
pub fn body_part(format: OfficeFormat) -> &'static str {
    match format {
        DOCX => "word/document.xml",
        PPTX => "ppt/slides/slide1.xml",
        XLSX => "xl/worksheets/sheet1.xml",
        _ => "content.xml",
    }
}

/// The XML of that part. `content` stands in the body, on the slide or in the sheet.
pub fn body_xml(format: OfficeFormat, content: &str) -> String {
    match format {
        DOCX => format!("<w:document><w:body>{content}</w:body></w:document>"),
        PPTX => format!("<p:sld><p:cSld><p:spTree>{content}</p:spTree></p:cSld></p:sld>"),
        XLSX => format!("<worksheet>{content}</worksheet>"),
        ODP => format!("<office:body><draw:page>{content}</draw:page></office:body>"),
        ODS => format!(
            r#"<office:body><table:table table:name="A">{content}</table:table></office:body>"#
        ),
        _ => format!("<office:body><office:text>{content}</office:text></office:body>"),
    }
}

/// `content`, which is the inside of a run of text, in a paragraph or a cell.
pub fn paragraph(format: OfficeFormat, content: &str) -> String {
    match format {
        DOCX => format!("<w:p><w:r><w:t>{content}</w:t></w:r></w:p>"),
        PPTX => {
            format!("<p:sp><p:txBody><a:p><a:r><a:t>{content}</a:t></a:r></a:p></p:txBody></p:sp>")
        }
        XLSX => format!(
            r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>{content}</t></is></c></row></sheetData>"#
        ),
        ODS => format!(
            "<table:table-row><table:table-cell><text:p>{content}</text:p></table:table-cell></table:table-row>"
        ),
        _ => format!("<text:p>{content}</text:p>"),
    }
}

/// A file whose body holds `content`, with the parts `others`.
pub fn file_with(format: OfficeFormat, content: &str, others: &[(&str, &str)]) -> Vec<u8> {
    let xml = body_xml(format, content);
    zip_archive(&[&[(body_part(format), xml.as_str())], others].concat())
}

pub fn read(format: OfficeFormat, bytes: Vec<u8>) -> Result<Vec<Vec<SpatialSpan>>, IngestError> {
    let source = DocumentSource::from_office_bytes(bytes, format);
    let report = DocumentRouter::new().route_source(&source)?;
    let layers = report.routes.into_iter().map(|route| match route {
        PageRoute::BornDigital { text_layer, .. } => text_layer,
        PageRoute::NeedsOcr { .. } => panic!("an office file needs no OCR"),
    });
    Ok(layers.collect())
}

/// The spans of the first page.
pub fn first_page(format: OfficeFormat, bytes: Vec<u8>) -> Vec<SpatialSpan> {
    read(format, bytes)
        .expect("the file is read")
        .swap_remove(0)
}

/// The texts of the first page. Each one is certain.
pub fn certain_texts(format: OfficeFormat, bytes: Vec<u8>) -> Vec<String> {
    let spans = first_page(format, bytes);
    assert_eq!(doubts(&spans), [], "{spans:?}");
    spans.into_iter().map(|span| span.text).collect()
}

/// The causes of all spans with confidence 0. The others have none.
pub fn doubts(spans: &[SpatialSpan]) -> Vec<Doubt> {
    let doubtful = spans.iter().filter(|span| span.confidence < 1.0);
    doubtful
        .map(|span| span.doubt.expect("a confidence of 0 has a cause"))
        .collect()
}
