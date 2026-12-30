//! Fixtures shared by the pipeline test targets: a page with a QR code and the OCR text around it.
#![allow(dead_code)]

use docula::schema::{DocuValidate, ValidationError};
use docula::{BoundingBox, DocumentSource, SpatialSpan};
use image::{Rgba, RgbaImage};
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[path = "../../crates/docula-vision-codes/tests/common/qr_image.rs"]
mod qr_image;
use qr_image::bitmatrix_to_rgba;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Doc {
    pub vendor: String,
}

impl DocuValidate for Doc {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }
}

pub const PAYLOAD: &str = "BCD\n001\n1\nSCT\nTESTBICX\nSECRETPAYEE Corp\nES1234567890123456789012\nEUR450.75\n\nRF18539007547034\nInvoice 1\n";

fn qr(payload: &str) -> RgbaImage {
    let matrix = MultiFormatWriter
        .encode(payload, &BarcodeFormat::QR_CODE, 200, 200)
        .expect("QR encode");
    bitmatrix_to_rgba(&matrix)
}

/// A white 450x550 page with a QR code at (220, 50).
pub fn page() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(450, 550, Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut img, &qr(PAYLOAD), 220, 50);
    img
}

/// A white page with these QR codes one below the other, on its right half.
pub fn page_with(payloads: &[&str]) -> RgbaImage {
    let height = 250 * payloads.len().max(1) as u32;
    let mut img = RgbaImage::from_pixel(550, height, Rgba([255, 255, 255, 255]));
    for (payload, top) in payloads.iter().zip((25..).step_by(250)) {
        image::imageops::overlay(&mut img, &qr(payload), 325, top);
    }
    img
}

pub fn ocr_spans() -> Vec<SpatialSpan> {
    let span = |text: &str, b: (f32, f32, f32, f32)| {
        let bbox = BoundingBox::from_coords(b.0, b.1, b.2, b.3).expect("box");
        SpatialSpan::new(text.to_string(), bbox, 0, 1.0).expect("span")
    };
    vec![
        span("QRNOISE-INSIDE", (0.55, 0.15, 0.85, 0.2)),
        span("OUTSIDE-TEXT", (0.05, 0.6, 0.4, 0.65)),
    ]
}

pub fn png(img: &RgbaImage) -> DocumentSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)
        .expect("png");
    DocumentSource::from_image_bytes(bytes.into_inner(), Some("png"))
}
