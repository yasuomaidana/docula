//! Small PDFs made of digital and scanned pages.

use lopdf::{Dictionary, Document, Object, Stream, dictionary};

pub enum Page {
    /// Helvetica text in the page's own text layer.
    Digital(&'static str),
    /// A picture that covers the page, and no text.
    Scanned,
}

/// The bytes of a PDF with these pages.
pub fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for page in pages {
        let (resources, content): (Dictionary, String) = match page {
            Page::Digital(text) => {
                let font = doc.add_object(dictionary! {
                    "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
                    "Encoding" => "WinAnsiEncoding",
                });
                (
                    dictionary! { "Font" => dictionary! { "F1" => font } },
                    format!("BT /F1 12 Tf 72 700 Td ({text}) Tj ET"),
                )
            }
            Page::Scanned => {
                let image = doc.add_object(Stream::new(
                    dictionary! {
                        "Type" => "XObject", "Subtype" => "Image", "Width" => 20, "Height" => 20,
                        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                    },
                    vec![200; 20 * 20 * 3],
                ));
                (
                    dictionary! { "XObject" => dictionary! { "Im1" => image } },
                    "q 500 0 0 700 50 50 cm /Im1 Do Q".to_string(),
                )
            }
        };
        let resources = doc.add_object(resources);
        let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => content, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        kids.push(page.into());
    }
    let count = kids.len() as i64;
    let tree = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    doc.set_object(pages_id, tree);
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("pdf");
    bytes
}
