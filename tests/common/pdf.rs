//! Small PDFs made of digital and scanned pages.
#![allow(dead_code)]

use lopdf::{Dictionary, Document, Object, Stream, dictionary};

pub enum Page {
    /// Helvetica text in the page's own text layer.
    Digital(&'static str),
    /// A picture that covers the page, and no text.
    Scanned,
    /// The same picture with invisible text (`3 Tr`) on it, as OCR software writes it.
    SearchableScan(&'static str),
    /// Visible text and a small picture.
    DigitalWithLogo(&'static str),
    /// Visible text, and a drawing in the operators of PDF.
    DigitalWithDrawing(&'static str, String),
}

impl Page {
    /// The text and its rendering mode.
    fn text(&self) -> Option<(&'static str, u8)> {
        match self {
            Self::Digital(text)
            | Self::DigitalWithLogo(text)
            | Self::DigitalWithDrawing(text, _) => Some((text, 0)),
            Self::SearchableScan(text) => Some((text, 3)),
            Self::Scanned => None,
        }
    }

    /// Width and height of the picture in points.
    fn picture(&self) -> Option<(u32, u32)> {
        match self {
            Self::Digital(_) | Self::DigitalWithDrawing(..) => None,
            Self::DigitalWithLogo(_) => Some((60, 40)),
            Self::Scanned | Self::SearchableScan(_) => Some((500, 700)),
        }
    }
}

/// The bytes of a PDF with these pages.
pub fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for page in pages {
        let mut resources = Dictionary::new();
        let mut content = String::new();
        if let Some((width, height)) = page.picture() {
            let image = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => 20, "Height" => 20,
                    "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                },
                vec![200; 20 * 20 * 3],
            ));
            resources.set("XObject", dictionary! { "Im1" => image });
            content += &format!("q {width} 0 0 {height} 50 50 cm /Im1 Do Q ");
        }
        if let Page::DigitalWithDrawing(_, drawing) = page {
            content += &format!("q {drawing} Q ");
        }
        if let Some((text, mode)) = page.text() {
            let font = doc.add_object(dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
                "Encoding" => "WinAnsiEncoding",
            });
            resources.set("Font", dictionary! { "F1" => font });
            content += &format!("BT /F1 12 Tf {mode} Tr 72 700 Td ({text}) Tj ET");
        }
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
