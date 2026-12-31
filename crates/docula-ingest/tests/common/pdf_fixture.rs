//! PDFs of one page, written as PDF source, so that a test shows exactly what the reader gets.
#![allow(dead_code)]

/// A font of the PDF standard, with a named encoding.
pub const HELVETICA: &str =
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

/// A stream object with these dictionary entries.
pub fn stream(entries: &str, data: &str) -> String {
    let length = data.len();
    format!("<< {entries} /Length {length} >>\nstream\n{data}\nendstream")
}

/// Like [`stream`], packed as small as the data allows. It is written in hexadecimal digits to stay text.
pub fn packed_stream(entries: &str, data: &str) -> String {
    let mut stream = lopdf::Stream::new(lopdf::Dictionary::new(), data.as_bytes().to_vec());
    stream.compress().expect("packed");
    if !stream.is_compressed() {
        return self::stream(entries, data); // It would get longer.
    }
    let digits: String = stream
        .content
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let filters = "/Filter [/ASCIIHexDecode /FlateDecode]";
    self::stream(&format!("{entries} {filters}"), &format!("{digits}>"))
}

/// A grey picture of one pixel, with more dictionary entries.
pub fn picture(entries: &str) -> String {
    picture_of(1, 1, entries)
}

/// A picture of grey stripes with this size in pixels, and with more dictionary entries.
pub fn picture_of(width: usize, height: usize, entries: &str) -> String {
    let data: String = "x ".chars().cycle().take(width * height).collect();
    grey_picture(width, height, entries, &data)
}

/// A picture with a character for each pixel: a blank is dark and `~` is light.
pub fn grey_picture(width: usize, height: usize, entries: &str, data: &str) -> String {
    let form = format!("/Type /XObject /Subtype /Image /Width {width} /Height {height}");
    stream(
        &format!("{form} /ColorSpace /DeviceGray /BitsPerComponent 8 {entries}"),
        data,
    )
}

/// A form XObject that draws `content`.
pub fn form(entries: &str, content: &str) -> String {
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 595 842]";
    stream(&format!("{form} {entries}"), content)
}

/// An A4 page with this content. `extra` holds the objects from number 5 on, which `resources` refers to.
pub fn pdf(resources: &str, content: &str, extra: &[String]) -> Vec<u8> {
    pdf_with_page(
        &format!("/MediaBox [0 0 595 842] /Resources << {resources} >>"),
        content,
        extra,
    )
}

/// Like [`pdf`], with the entries of the page dictionary.
pub fn pdf_with_page(page: &str, content: &str, extra: &[String]) -> Vec<u8> {
    pdf_with_catalog("", page, content, extra)
}

/// Like [`pdf`], with a packed content stream. The other streams come packed.
pub fn packed_pdf(resources: &str, content: &str, extra: &[String]) -> Vec<u8> {
    let page = format!("/MediaBox [0 0 595 842] /Resources << {resources} >>");
    pdf_of("", &page, packed_stream("", content), extra)
}

/// Like [`pdf_with_page`], with more entries of the catalog.
pub fn pdf_with_catalog(catalog: &str, page: &str, content: &str, extra: &[String]) -> Vec<u8> {
    pdf_of(catalog, page, stream("", content), extra)
}

fn pdf_of(catalog: &str, page: &str, content: String, extra: &[String]) -> Vec<u8> {
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R {page} >>"),
        content,
    ];
    objects.extend_from_slice(extra);
    let mut file = "%PDF-1.5\n".to_string();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", file.len());
        file += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let (start, size) = (file.len(), objects.len() + 1);
    file += &format!("{table}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
    file.into_bytes()
}

/// The text layer of the first page, which has to be digital.
pub fn text_layer(bytes: &[u8]) -> Vec<docula_core::SpatialSpan> {
    use docula_ingest::{DocumentRouter, PageRoute};
    let report = DocumentRouter::new().route_pdf_bytes(bytes).expect("route");
    match report.routes.into_iter().next() {
        Some(PageRoute::BornDigital { text_layer, .. }) => {
            assert_have_causes(&text_layer);
            text_layer
        }
        route => panic!("the page has a text layer: {route:?}"),
    }
}

/// Whatever sets a confidence to 0 has to say why, because the reader of a file gives no scores.
#[track_caller]
pub fn assert_have_causes(spans: &[docula_core::SpatialSpan]) {
    for span in spans {
        let is_certain = span.confidence > 0.99;
        assert_eq!(span.doubt.is_none(), is_certain, "{span:?}");
    }
}

/// The text layer of a page that writes with Helvetica, `/F1`.
pub fn helvetica(content: &str) -> Vec<docula_core::SpatialSpan> {
    text_layer(&pdf(&format!("/Font << /F1 {HELVETICA} >>"), content, &[]))
}

pub fn texts(spans: &[docula_core::SpatialSpan]) -> Vec<&str> {
    spans.iter().map(|span| span.text.as_str()).collect()
}
