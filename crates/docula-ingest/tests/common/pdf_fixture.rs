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

/// A grey picture of one pixel, with more dictionary entries.
pub fn picture(entries: &str) -> String {
    let form = "/Type /XObject /Subtype /Image /Width 1 /Height 1";
    stream(
        &format!("{form} /ColorSpace /DeviceGray /BitsPerComponent 8 {entries}"),
        "x",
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
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R {page} >>"),
        stream("", content),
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
