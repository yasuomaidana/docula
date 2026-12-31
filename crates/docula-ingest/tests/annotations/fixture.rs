//! Pages with annotations and form fields, written as PDF source.
use crate::pdf_fixture::{HELVETICA, assert_have_causes, pdf_with_catalog, stream, text_layer};
use docula_core::SpatialSpan;
use docula_ingest::{DocumentRouter, PageRoute};

/// What the page of every test says itself, in the first span.
pub const TITLE: &str = "Invoice of Acme Corp";

/// The place of [`field`] and of most annotations.
pub const RECT: &str = "/Rect [100 600 300 620]";

/// An appearance of 200 by 20 points that shows `text`. `entries` can replace nothing, only add.
pub fn appearance(text: &str) -> String {
    drawn(&format!("BT /Helv 10 Tf 2 6 Td ({text}) Tj ET"))
}

pub fn drawn(content: &str) -> String {
    let resources = format!("/Resources << /Font << /Helv {HELVETICA} >> >>");
    form_of("/BBox [0 0 200 20]", &resources, content)
}

pub fn form_of(bounds: &str, entries: &str, content: &str) -> String {
    let entries = format!("/Type /XObject /Subtype /Form {bounds} {entries}");
    stream(&entries, content)
}

/// A printed annotation at [`RECT`].
pub fn annotation(entries: &str) -> String {
    format!("<< /Type /Annot /F 4 {RECT} {entries} >>")
}

/// A printed text field at [`RECT`].
pub fn field(entries: &str) -> String {
    annotation(&format!("/Subtype /Widget /FT /Tx /T (f) {entries}"))
}

/// A page that says [`TITLE`] and `content`, with this list of annotations. `objects` have the numbers from 5 on.
pub fn page_with(form: &str, content: &str, annotations: &str, objects: &[String]) -> Vec<u8> {
    let page = format!(
        "/MediaBox [0 0 595 842] /Resources << /Font << /F1 {HELVETICA} >> >> /Annots {annotations}"
    );
    let catalog = format!("/AcroForm << /Fields [] {form} >>");
    let content = format!("BT /F1 10 Tf 72 780 Td ({TITLE}) Tj ET {content}");
    pdf_with_catalog(&catalog, &page, &content, objects)
}

/// A page with one annotation, object 5. Object 6 and the next ones are `objects`.
pub fn page_of(annotation: &str, objects: &[String]) -> Vec<u8> {
    let objects = [&[annotation.to_string()], objects].concat();
    page_with("", "", "[5 0 R]", &objects)
}

/// The spans after that of the page.
pub fn found(bytes: &[u8]) -> Vec<SpatialSpan> {
    let mut spans = text_layer(bytes);
    assert_eq!(spans.remove(0).text, TITLE);
    spans
}

/// The text of spans, and whether each is certain.
pub fn read(spans: &[SpatialSpan]) -> Vec<(&str, bool)> {
    let certain = |span: &SpatialSpan| span.confidence > 0.99;
    assert_have_causes(spans);
    let texts = spans.iter();
    texts
        .map(|span| (span.text.as_str(), certain(span)))
        .collect()
}

/// The text that is missing in the picture of the first page, and whether the page is a digital one.
pub fn undrawn(bytes: &[u8]) -> (Vec<SpatialSpan>, bool) {
    let report = DocumentRouter::new().route_pdf_bytes(bytes).expect("route");
    match report.routes.into_iter().next() {
        Some(PageRoute::NeedsOcr { undrawn_text, .. }) => (undrawn_text, false),
        Some(PageRoute::BornDigital { undrawn_text, .. }) => (undrawn_text, true),
        None => panic!("the file has a page"),
    }
}

/// Checks the left, top, right and bottom edge of a span, in points from the lower left corner of an A4 page.
#[track_caller]
pub fn assert_is_in(span: &SpatialSpan, [left, low, right, high]: [f32; 4]) {
    let (start, end) = (span.bbox.top_left, span.bbox.bottom_right);
    let across = [start.x, end.x].map(|x| x * 595.0);
    let up = [end.y, start.y].map(|y| 842.0 * (1.0 - y));
    let is_in = |[from, to]: [f32; 2], low: f32, high: f32| from >= low - 0.1 && to <= high + 0.1;
    assert!(
        is_in(across, left, right) && is_in(up, low, high),
        "{across:?} {up:?}"
    );
}
