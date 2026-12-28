use docula::llm::{
    CandleBackend, LlmBackend, LlmBackendKind, LlmError, MockLlmBackend, RemoteLlmBackend,
    TractBackend,
};
use docula::ocr::MockOcrEngine;
use docula::pipeline::DoculaPipelineError;
use docula::schema::{DocuValidate, ValidationError, ValidationMode};
use docula::vision_codes::OpticalCodeType;
use docula::{DoculaPipeline, DocumentSource, OfficeFormat, PipelineConfig, SpreadsheetSubtype};
use image::{ImageEncoder, Rgba, RgbaImage};
use rstest::{fixture, rstest};
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[path = "../crates/docula-vision-codes/tests/common/qr_image.rs"]
mod qr_image;
use qr_image::bitmatrix_to_rgba;

#[path = "common/clear_text.rs"]
mod clear_text;
use clear_text::clear_text;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct LineItem {
    description: String,
    amount: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct TestInvoice {
    invoice_number: String,
    items: Vec<LineItem>,
    total: f64,
}

impl DocuValidate for TestInvoice {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        let sum: f64 = self.items.iter().map(|item| item.amount).sum();
        if (sum - self.total).abs() > 0.01 {
            return Err(vec![ValidationError::new(
                "total",
                format!("Sum of items ({sum}) does not match total ({})", self.total),
            )]);
        }
        Ok(())
    }
}

#[fixture]
fn create_test_image_source() -> DocumentSource {
    let mut img = RgbaImage::new(200, 200);
    for pixel in img.pixels_mut() {
        *pixel = Rgba([255, 255, 255, 255]);
    }
    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("PNG encoding");

    DocumentSource::from_image_bytes(bytes, Some("png"))
}

#[rstest]
#[tokio::test]
async fn a_scan_without_an_ocr_engine_is_an_error(create_test_image_source: DocumentSource) {
    let llm = Arc::new(MockLlmBackend::with_canned_response("{}"));
    let pipeline = DoculaPipeline::builder().with_llm_backend(llm).build();
    let result = pipeline
        .process_document::<TestInvoice>("doc", &create_test_image_source)
        .await;
    let error = result.map(|_| ()).unwrap_err().to_string();
    assert!(error.contains("No OCR engine is configured"), "{error}");
}

#[rstest]
#[tokio::test]
async fn test_pipeline_end_to_end_mock_success(create_test_image_source: DocumentSource) {
    let invoice = TestInvoice {
        invoice_number: "INV-2026-001".to_string(),
        items: vec![
            LineItem {
                description: "Product A".to_string(),
                amount: 100.0,
            },
            LineItem {
                description: "Product B".to_string(),
                amount: 50.0,
            },
        ],
        total: 150.0,
    };
    let canned_json = serde_json::to_string(&invoice).unwrap();

    let mock_llm = Arc::new(MockLlmBackend::with_canned_response(canned_json));
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(clear_text("Invoice INV-2026-001 Total 150.00"))
        .with_llm_backend(mock_llm)
        .build();

    let source = create_test_image_source;
    let result = pipeline
        .process_document::<TestInvoice>("doc-test-1", &source)
        .await
        .expect("pipeline execution must succeed");

    assert_eq!(result.document_id, "doc-test-1");
    assert_eq!(result.data, Some(invoice));
    assert!(result.confidence >= 0.85);
    assert!(!result.routed_to_triage);
    assert!(result.triage_reasons.is_empty());
    assert_eq!(result.repair_attempts, 0);
}

#[rstest]
#[tokio::test]
async fn test_pipeline_self_repair_and_triage_on_failure(create_test_image_source: DocumentSource) {
    // Arithmetic mismatch: items sum to 100.0, but total is 999.0
    let invalid_invoice = TestInvoice {
        invoice_number: "INV-FAIL".to_string(),
        items: vec![LineItem {
            description: "Widget".to_string(),
            amount: 100.0,
        }],
        total: 999.0,
    };
    let canned_json = serde_json::to_string(&invalid_invoice).unwrap();

    let mock_llm = Arc::new(MockLlmBackend::with_canned_response(canned_json));
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(MockOcrEngine::new()))
        .with_llm_backend(mock_llm)
        .build();

    let source = create_test_image_source;
    let result = pipeline
        .process_document::<TestInvoice>("doc-fail-1", &source)
        .await
        .expect("pipeline must succeed and route to triage");

    // The default allows two repairs after the first answer
    assert_eq!(result.repair_attempts, 2);
    assert!(result.data.is_none());
    assert!(result.routed_to_triage);
    assert_eq!(pipeline.triage_queue().pending_count(), 1);
    assert!(!result.triage_reasons.is_empty());
    assert!(
        result
            .triage_reasons
            .iter()
            .any(|r| r.contains("Domain validation error")),
        "Expected domain validation reason, got: {:?}",
        result.triage_reasons
    );
}

#[tokio::test]
async fn test_pipeline_optical_code_enrichment() {
    let epc_payload = "BCD\n001\n1\nSCT\nTESTBICX\nAcme Corp\nES1234567890123456789012\nEUR450.75\n\nRF18539007547034\nInvoice 1234\n";
    let bitmatrix = MultiFormatWriter
        .encode(epc_payload, &BarcodeFormat::QR_CODE, 200, 200)
        .expect("QR encode");

    let img = bitmatrix_to_rgba(&bitmatrix);

    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("PNG encoding");
    let source = DocumentSource::from_image_bytes(bytes, Some("png"));

    let empty_invoice = TestInvoice {
        invoice_number: "EPC-001".to_string(),
        items: vec![],
        total: 0.0,
    };
    let canned_json = serde_json::to_string(&empty_invoice).unwrap();

    let mock_llm = Arc::new(MockLlmBackend::with_canned_response(canned_json));
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(MockOcrEngine::new()))
        .with_llm_backend(mock_llm)
        .build();

    let result = pipeline
        .process_document::<TestInvoice>("doc-qr-1", &source)
        .await
        .expect("pipeline execution must succeed");

    assert_eq!(result.optical_codes.len(), 1);
    assert_eq!(result.optical_codes[0].code_type, OpticalCodeType::QrCode);
    assert!(result.optical_codes[0].financial_payload.is_some());
}

#[rstest]
#[tokio::test]
async fn test_pipeline_rag_retrieval_enrichment_detected(create_test_image_source: DocumentSource) {
    let invoice = TestInvoice {
        invoice_number: "INV-RAG-2026".to_string(),
        items: vec![LineItem {
            description: "Cloud Compute Dedicated Host".to_string(),
            amount: 750.0,
        }],
        total: 750.0,
    };
    let canned_json = serde_json::to_string(&invoice).unwrap();
    let mock_llm = Arc::new(MockLlmBackend::with_canned_response(canned_json));

    // Provide mock OCR engine with spatial spans so layout_map contains lines
    let spans = vec![docula::SpatialSpan::with_clamped_confidence(
        "INV-RAG-2026 Cloud Compute Dedicated Host Total 750.00",
        docula::BoundingBox::from_coords_clamped(0.1, 0.1, 0.9, 0.2),
        0,
        0.99,
    )];
    let mock_ocr = Arc::new(docula::ocr::MockOcrEngine::with_spans(spans));

    let config = docula::PipelineConfig {
        enable_rag: true,
        ..Default::default()
    };

    let pipeline = DoculaPipeline::builder()
        .with_config(config)
        .with_ocr_engine(mock_ocr)
        .with_llm_backend(mock_llm)
        .build();

    let source = create_test_image_source;
    let result = pipeline
        .process_document::<TestInvoice>("INV-RAG-2026", &source)
        .await
        .expect("pipeline execution with RAG enabled must succeed");

    // Detect and verify RAG grounding usage
    assert!(
        result.rag_applied,
        "RAG retrieval must be detected as applied"
    );
    assert!(
        !result.rag_retrieved_chunks.is_empty(),
        "Retrieved chunks must not be empty"
    );
    assert!(
        result.rag_retrieved_chunks[0]
            .text
            .contains("Cloud Compute Dedicated Host"),
        "Retrieved chunk must contain document terms"
    );
    assert_eq!(result.data, Some(invoice));
}

/// What an extraction asks for. Its fields have the types that an invented answer would most easily fit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct NamedTotal {
    name: String,
    total: f64,
}

impl DocuValidate for NamedTotal {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }
}

#[fixture]
fn sheet() -> DocumentSource {
    DocumentSource::from_office_bytes(
        b"name,total\nAcme,72.50\n".to_vec(),
        OfficeFormat::Spreadsheet(SpreadsheetSubtype::Csv),
    )
}

/// A file that is there, so that a missing model cannot be the reason for an error.
const EXISTING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

fn repairs(max_repair_attempts: usize) -> PipelineConfig {
    PipelineConfig {
        max_repair_attempts,
        ..PipelineConfig::default()
    }
}

fn without_repairs() -> DoculaPipeline {
    DoculaPipeline::builder().with_config(repairs(0)).build()
}

#[rstest]
#[case::new(DoculaPipeline::new())]
#[case::default(DoculaPipeline::default())]
#[case::built(DoculaPipeline::builder().build())]
#[case::try_built(DoculaPipeline::builder().try_build().expect("a pipeline without a backend"))]
#[case::without_repairs(without_repairs())]
#[tokio::test]
async fn an_extraction_without_a_backend_is_an_error_and_not_a_value(
    #[case] pipeline: DoculaPipeline,
    sheet: DocumentSource,
) {
    let error = pipeline
        .process::<NamedTotal>(&sheet)
        .await
        .expect_err("nothing read these values");
    let is_own_variant = matches!(&error, DoculaPipelineError::Llm(LlmError::NotConfigured));
    assert!(is_own_variant, "{error}");
    let shown = error.to_string();
    assert!(shown.contains("No LLM backend is configured"), "{shown}");
    assert!(shown.contains("with_llm_backend"), "{shown}");
}

#[rstest]
#[case::candle(Arc::new(CandleBackend::new(EXISTING)))]
#[case::tract(Arc::new(TractBackend::new(EXISTING)))]
#[case::remote_under_zero_egress(Arc::new(RemoteLlmBackend::new(
    LlmBackendKind::RemoteOllama,
    "http://ollama.example:11434",
).expect("a remote kind")))]
#[tokio::test]
async fn a_backend_without_inference_is_an_error_and_not_a_value(
    #[case] backend: Arc<dyn LlmBackend>,
    #[values(0, 2)] max_repair_attempts: usize,
    sheet: DocumentSource,
) {
    let error = DoculaPipeline::builder()
        .with_config(repairs(max_repair_attempts))
        .with_llm_backend(backend)
        .build()
        .process::<NamedTotal>(&sheet)
        .await
        .expect_err("nothing read these values");
    let is_own_variant = matches!(
        &error,
        DoculaPipelineError::Llm(LlmError::NotImplemented(_))
    );
    assert!(is_own_variant, "{error}");
}

#[rstest]
fn pages_are_rendered_and_split_without_a_backend(
    sheet: DocumentSource,
    create_test_image_source: DocumentSource,
) {
    let pipeline = DoculaPipeline::new();
    let page = pipeline.render_or_load_source(&sheet).expect("page");
    assert!(page.dimensions().0 > 0);
    let photo = pipeline.segment_multi_document_source(&create_test_image_source, None);
    assert!(photo.is_ok());
}

/// The model is asked once, and then once more for each repair that is allowed and needed.
#[rstest]
#[case::good_answer_no_repairs(repairs(0), GOOD, 0)]
#[case::good_answer_repairs_not_needed(repairs(5), GOOD, 0)]
#[case::bad_answer_no_repairs(repairs(0), BAD, 0)]
#[case::bad_answer_one_repair(repairs(1), BAD, 1)]
#[case::bad_answer_default(PipelineConfig::default(), BAD, 2)]
#[tokio::test]
async fn the_model_is_asked_once_and_again_for_each_repair(
    #[case] config: PipelineConfig,
    #[case] answer: &str,
    #[case] expected_repairs: usize,
    #[values(ValidationMode::Strict, ValidationMode::Permissive)] validation_mode: ValidationMode,
    sheet: DocumentSource,
) {
    let backend = MockLlmBackend::with_raw_response(answer);
    let result = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            validation_mode,
            ..config
        })
        .with_llm_backend(Arc::new(backend.clone()))
        .build()
        .process::<NamedTotal>(&sheet)
        .await
        .expect("an answer, good or bad");
    assert_eq!(backend.prompts().len(), expected_repairs + 1);
    assert_eq!(result.repair_attempts, expected_repairs);
    assert_eq!(result.raw_json, answer);
    assert_eq!(result.data.is_some(), answer == GOOD);
}

const GOOD: &str = r#"{"name":"Acme","total":72.5}"#;
const BAD: &str = "not JSON";
