//! Optical codes are routed by schema tag (DOCULA-50): `@decode`, `@mask`, `@censor` and `@ignore`.

use docula::llm::MockLlmBackend;
use docula::ocr::MockOcrEngine;
use docula::pipeline::CodeRouter;
use docula::preprocess::PageRasterBuffer;
use docula::schema::{DocuValidate, ValidationError};
use docula::vision_codes::{OpticalCodeDetector, OpticalCodeType};
use docula::{BoundingBox, DoculaPipeline, DocumentSource, OpticalCodeAction, PipelineConfig};
use docula::{PixelRect, SpatialSpan};
use image::{Rgba, RgbaImage};
use rstest::rstest;
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[path = "../crates/docula-vision-codes/tests/common/qr_image.rs"]
mod qr_image;
use qr_image::bitmatrix_to_rgba;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Doc {
    vendor: String,
}

impl DocuValidate for Doc {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }
}

const PAYLOAD: &str = "BCD\n001\n1\nSCT\nTESTBIC\nSECRETPAYEE Corp\nES1234567890123456789012\nEUR450.75\n\nRF18539007547034\nInvoice 1\n";

/// A white 450x550 page with a QR code at (220, 50).
fn page() -> RgbaImage {
    let matrix = MultiFormatWriter
        .encode(PAYLOAD, &BarcodeFormat::QR_CODE, 200, 200)
        .expect("QR encode");
    let qr = bitmatrix_to_rgba(&matrix);
    let mut img = RgbaImage::from_pixel(450, 550, Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut img, &qr, 220, 50);
    img
}

fn ocr_spans() -> Vec<SpatialSpan> {
    let span = |text: &str, b: (f32, f32, f32, f32)| {
        let bbox = BoundingBox::from_coords(b.0, b.1, b.2, b.3).expect("box");
        SpatialSpan::new(text.to_string(), bbox, 0, 1.0).expect("span")
    };
    vec![
        span("QRNOISE-INSIDE", (0.55, 0.15, 0.85, 0.2)),
        span("OUTSIDE-TEXT", (0.05, 0.6, 0.4, 0.65)),
    ]
}

fn png(img: &RgbaImage) -> DocumentSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)
        .expect("png");
    DocumentSource::from_image_bytes(bytes.into_inner(), Some("png"))
}

#[rstest]
#[case::decode(OpticalCodeAction::Decode, true, 0, 1)]
#[case::mask(OpticalCodeAction::Mask, false, 1, 0)]
#[case::censor(OpticalCodeAction::Censor, false, 0, 0)]
#[case::ignore(OpticalCodeAction::Ignore, false, 0, 0)]
#[tokio::test]
async fn the_action_decides_what_the_model_and_the_result_get(
    #[case] action: OpticalCodeAction,
    #[case] payload_in_prompt: bool,
    #[case] masked_regions: usize,
    #[case] codes_in_result: usize,
) {
    let backend = MockLlmBackend::with_canned_response(r#"{"vendor":"x"}"#);
    let pipeline = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            qr_code_action: action,
            ..PipelineConfig::default()
        })
        .with_ocr_engine(Arc::new(MockOcrEngine::with_spans(ocr_spans())))
        .with_llm_backend(Arc::new(backend.clone()))
        .build();
    let result = pipeline
        .process::<Doc>(&png(&page()))
        .await
        .expect("extraction");
    let prompt = backend.last_user_prompt().expect("prompt");

    assert_eq!(prompt.contains("SECRETPAYEE"), payload_in_prompt);
    assert!(prompt.contains("OUTSIDE-TEXT"));
    assert!(!prompt.contains("QRNOISE-INSIDE"), "span inside the code");
    assert_eq!(result.masked_code_regions.len(), masked_regions);
    assert_eq!(result.optical_codes.len(), codes_in_result);
    assert!(!result.formatted_text.contains("QRNOISE-INSIDE"));
}

fn in_box(img: &RgbaImage, rect: &PixelRect) -> Vec<Rgba<u8>> {
    (rect.y..rect.y + rect.height)
        .flat_map(|y| (rect.x..rect.x + rect.width).map(move |x| (x, y)))
        .map(|(x, y)| *img.get_pixel(x, y))
        .collect()
}

#[rstest]
#[case::decode(OpticalCodeAction::Decode, true)]
#[case::censor(OpticalCodeAction::Censor, true)]
#[case::ignore(OpticalCodeAction::Ignore, true)]
#[case::mask(OpticalCodeAction::Mask, false)]
fn pixels_are_black_exactly_when_the_pixels_are_discarded(
    #[case] action: OpticalCodeAction,
    #[case] blacked_out: bool,
) {
    let original = page();
    let mut buffer = PageRasterBuffer::new(0, original.clone(), 150).expect("buffer");
    let codes = OpticalCodeDetector::new()
        .detect(&buffer.image)
        .expect("detect");
    assert_eq!(codes.len(), 1);
    let rect = codes[0].bounding_box.to_pixel_rect(450, 550);
    let mut spans = ocr_spans();

    CodeRouter::new(action, action)
        .route(&mut buffer, &mut spans, codes)
        .expect("route");

    let black = Rgba([0, 0, 0, 255]);
    let pixels = in_box(&buffer.image, &rect);
    assert_eq!(pixels.iter().all(|p| *p == black), blacked_out);
    if !blacked_out {
        assert_eq!(pixels, in_box(&original, &rect));
    }
    let left: Vec<&str> = spans.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(left, ["OUTSIDE-TEXT"], "no span inside the code remains");
}

#[test]
fn schema_tags_override_the_defaults_by_code_kind() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {
            "payment_qr": {"type": "string", "description": "EPC payment @censor"},
            "shipping_barcode": {"type": "string", "description": "label @mask"},
            "total": {"type": "number"}
        }
    });
    let router =
        CodeRouter::new(OpticalCodeAction::Decode, OpticalCodeAction::Decode).with_schema(&schema);
    assert_eq!(
        router.action_for(&OpticalCodeType::QrCode),
        OpticalCodeAction::Censor
    );
    assert_eq!(
        router.action_for(&OpticalCodeType::Code128),
        OpticalCodeAction::Mask
    );
}

#[rstest]
#[case::only_2d(
    r#"{"properties":{"qr_link":{"description":"@ignore"}}}"#,
    OpticalCodeAction::Ignore,
    OpticalCodeAction::Decode
)]
#[case::only_1d(
    r#"{"properties":{"sku_1d":{"description":"@censor"}}}"#,
    OpticalCodeAction::Decode,
    OpticalCodeAction::Censor
)]
#[case::both(
    r#"{"properties":{"code":{"description":"@mask"}}}"#,
    OpticalCodeAction::Mask,
    OpticalCodeAction::Mask
)]
#[case::no_tag(
    r#"{"properties":{"qr_link":{"description":"plain text"}}}"#,
    OpticalCodeAction::Decode,
    OpticalCodeAction::Decode
)]
fn a_tag_applies_to_the_kinds_its_field_names(
    #[case] schema: &str,
    #[case] two_d: OpticalCodeAction,
    #[case] one_d: OpticalCodeAction,
) {
    let schema: serde_json::Value = serde_json::from_str(schema).expect("json");
    let router =
        CodeRouter::new(OpticalCodeAction::Decode, OpticalCodeAction::Decode).with_schema(&schema);
    assert_eq!(router.action_for(&OpticalCodeType::QrCode), two_d);
    assert_eq!(router.action_for(&OpticalCodeType::Ean13), one_d);
}

#[test]
fn untagged_codes_follow_the_compliance_defaults() {
    let config = docula::DoculaConfig::from_toml_str(
        "[compliance]\nunannotated_qr_code = \"mask\"\nunannotated_1d_barcode = \"ignore\"\n",
    )
    .expect("toml");
    let pipeline = PipelineConfig::from_docula_config(&config);
    assert_eq!(pipeline.qr_code_action, OpticalCodeAction::Mask);
    assert_eq!(pipeline.barcode_action, OpticalCodeAction::Ignore);
    let router = CodeRouter::from_compliance(&config.compliance);
    assert_eq!(
        router.action_for(&OpticalCodeType::Pdf417),
        OpticalCodeAction::Mask
    );
}
