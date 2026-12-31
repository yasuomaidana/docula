//! Optional few-shot prompting end to end (DOCULA-49): examples declared in `Docula.toml [exemplars]` are
//! shown to the model only when they are enabled and present; otherwise the prompt is zero-shot.

mod common;
#[path = "common/pdf.rs"]
mod pdf;
#[path = "common/remote.rs"]
mod remote;

use docula::compliance::{ActionDirective, CensorPattern, ComplianceRedactor};
use docula::exemplar::{ExemplarMetadata, ExemplarPool, TemplatePair};
use docula::llm::MockLlmBackend;
use docula::ocr::{MockOcrEngine, OcrEngine, OcrError, SpatialLayoutMap};
use docula::rag::{RagConfig, RagRetriever};
use docula::schema::{DocuValidate, ValidationError};
use docula::{BoundingBox, SpatialSpan};
use docula::{DoculaConfig, DoculaPipeline, DocumentSource, PipelineConfig};
use image::RgbaImage;
use pdf::{Page, pdf};
use remote::RecordingRemote;
use rstest::rstest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Receipt {
    invoice_number: String,
    total: f64,
}

impl DocuValidate for Receipt {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }
}

const CANNED: &str = r#"{"invoice_number":"NEW-1","total":10.0}"#;

/// OCR that reads the first `examples` pictures as `EXAMPLE-TEXT-<n>` and every later one as the new document.
struct ScriptedOcr {
    calls: AtomicUsize,
    examples: usize,
}

impl OcrEngine for ScriptedOcr {
    fn extract_spans(&self, _image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let text = if call < self.examples {
            format!("EXAMPLE-TEXT-{call}")
        } else {
            "NEW-DOCUMENT-TEXT".to_string()
        };
        let bbox = BoundingBox::from_coords(0.1, 0.1, 0.9, 0.2).expect("box");
        Ok(vec![SpatialSpan::new(text, bbox, 0, 1.0).expect("span")])
    }
}

/// Writes `name.<ext>` (a white picture, or a scanned PDF) and `name.json` into `dir`.
fn write_example(dir: &Path, name: &str, ext: &str) {
    let artifact = dir.join(format!("{name}.{ext}"));
    if ext == "pdf" {
        std::fs::write(artifact, pdf(&[Page::Scanned])).expect("write pdf");
    } else {
        RgbaImage::from_pixel(120, 90, image::Rgba([255, 255, 255, 255]))
            .save(artifact)
            .expect("write png");
    }
    std::fs::write(
        dir.join(format!("{name}.json")),
        format!(r#"{{"invoice_number":"EXPECTED-{name}","total":150.0}}"#),
    )
    .expect("write json");
}

fn new_document() -> DocumentSource {
    let mut bytes = std::io::Cursor::new(Vec::new());
    RgbaImage::from_pixel(200, 200, image::Rgba([255, 255, 255, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("png");
    DocumentSource::from_image_bytes(bytes.into_inner(), Some("png"))
}

/// Runs the pipeline over a new document with `examples` example files in `dir`, and returns the user
/// prompt the model received.
async fn prompt_for(dir: &Path, config: PipelineConfig, examples: usize) -> String {
    let backend = MockLlmBackend::with_canned_response(CANNED);
    let pipeline = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            exemplar_directory: Some(dir.to_path_buf()),
            ..config
        })
        .with_ocr_engine(Arc::new(ScriptedOcr {
            calls: AtomicUsize::new(0),
            examples,
        }))
        .with_llm_backend(Arc::new(backend.clone()))
        .build()
        .with_configured_exemplars()
        .expect("load exemplars");
    pipeline
        .process::<Receipt>(&new_document())
        .await
        .expect("extraction");
    backend.last_user_prompt().expect("the model was called")
}

fn position(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` is missing from the prompt:\n{haystack}"))
}

#[tokio::test]
async fn few_shot_prompt_has_example_text_then_expected_json_then_the_new_document() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_example(dir.path(), "a_invoice", "png");
    let prompt = prompt_for(dir.path(), PipelineConfig::default(), 1).await;

    let order = [
        "### REFERENCE DOCUMENT EXAMPLES",
        "EXAMPLE-TEXT-0",
        "EXPECTED-a_invoice",
        "### TARGET DOCUMENT FOR EXTRACTION",
        "DOCUMENT SPATIAL LAYOUT",
        "NEW-DOCUMENT-TEXT",
    ];
    let at: Vec<usize> = order.iter().map(|n| position(&prompt, n)).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "wrong order: {at:?}");
}

#[tokio::test]
async fn a_pdf_example_is_rendered_and_used() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_example(dir.path(), "b_scan", "pdf");
    let prompt = prompt_for(dir.path(), PipelineConfig::default(), 1).await;
    assert!(prompt.contains("EXAMPLE-TEXT-0") && prompt.contains("EXPECTED-b_scan"));
}

/// The page would come out as `NEW-DOCUMENT-TEXT` if it went through OCR.
#[tokio::test]
async fn a_pdf_example_with_a_text_layer_is_not_read_by_ocr() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_example(dir.path(), "c_digital", "pdf");
    let digital = pdf(&[Page::Digital("Acme invoice, total 150.00")]);
    std::fs::write(dir.path().join("c_digital.pdf"), digital).expect("write pdf");
    let prompt = prompt_for(dir.path(), PipelineConfig::default(), 0).await;
    let example = position(&prompt, "Acme invoice, total 150.00");
    assert!(example < position(&prompt, "EXPECTED-c_digital"));
    assert_eq!(prompt.matches("NEW-DOCUMENT-TEXT").count(), 1);
}

#[rstest]
#[case::disabled_in_config(false, 2)]
#[case::no_examples_declared(true, 0)]
#[tokio::test]
async fn without_examples_the_prompt_is_zero_shot_and_shorter(
    #[case] enabled: bool,
    #[case] examples: usize,
) {
    let with = tempfile::tempdir().expect("tempdir");
    write_example(with.path(), "a_invoice", "png");
    let few_shot = prompt_for(with.path(), PipelineConfig::default(), 1).await;

    let dir = tempfile::tempdir().expect("tempdir");
    for n in 0..examples {
        write_example(dir.path(), &format!("ex{n}"), "png");
    }
    let config = PipelineConfig {
        enable_exemplars: enabled,
        ..PipelineConfig::default()
    };
    let zero_shot = prompt_for(dir.path(), config, examples).await;

    assert!(!zero_shot.contains("REFERENCE DOCUMENT EXAMPLES"));
    assert!(!zero_shot.contains("EXAMPLE-TEXT"));
    assert!(zero_shot.starts_with("DOCUMENT SPATIAL LAYOUT"));
    assert!(zero_shot.len() < few_shot.len());
}

#[rstest]
#[case::one(1, 4, 1)]
#[case::default_two(2, 4, 2)]
#[case::all_when_fewer(3, 2, 2)]
#[case::clamped_to_eight(50, 10, 8)]
#[case::zero_means_one(0, 3, 1)]
#[tokio::test]
async fn the_number_of_injected_examples_is_capped(
    #[case] max_injected: usize,
    #[case] available: usize,
    #[case] expected: usize,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    for n in 0..available {
        write_example(dir.path(), &format!("ex{n:02}"), "png");
    }
    let config = PipelineConfig {
        max_injected_exemplars: max_injected,
        ..PipelineConfig::default()
    };
    let prompt = prompt_for(dir.path(), config, available).await;
    assert_eq!(prompt.matches("] Document Type:").count(), expected);
}

#[test]
fn docula_toml_settings_reach_the_pipeline_config() {
    let toml = r#"
        [exemplars]
        enabled = false
        pool_directory = "./data/examples"
        max_injected_exemplars = 5
        [hitl]
        min_token_confidence = 0.9
        [ocr]
        dpi = 200
    "#;
    let config =
        PipelineConfig::from_docula_config(&DoculaConfig::from_toml_str(toml).expect("toml"));
    assert!(!config.enable_exemplars);
    assert_eq!(config.max_injected_exemplars, 5);
    assert_eq!((config.dpi, config.min_token_confidence), (200, 0.9));
    assert_eq!(
        config.exemplar_directory.as_deref(),
        Some(Path::new("./data/examples"))
    );
}

#[test]
fn an_example_json_without_a_document_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("orphan.json"), "{}").expect("json");
    let pipeline = DoculaPipeline::new();
    let err = pipeline.load_exemplar_pool(dir.path()).unwrap_err();
    assert!(err.to_string().contains("orphan.json"));
}

#[test]
fn a_missing_pool_directory_leaves_the_pipeline_zero_shot() {
    let pipeline = DoculaPipeline::new();
    let pool = pipeline
        .load_exemplar_pool(Path::new("/definitely/not/here"))
        .expect("empty pool");
    assert!(pool.is_empty());
}

/// An example whose rows have these cells, side by side.
fn example(rows: &[&[&str]], answer: serde_json::Value) -> TemplatePair {
    let mut spans = Vec::new();
    for (row, y) in rows.iter().zip((1u8..).map(|y| f32::from(y) * 0.05)) {
        for (text, x) in row.iter().zip([0.1, 0.4, 0.7]) {
            let bbox = BoundingBox::from_coords(x, y, x + 0.2, y + 0.02).expect("box");
            spans.push(SpatialSpan::new((*text).to_string(), bbox, 0, 1.0).expect("span"));
        }
    }
    let layout = SpatialLayoutMap::from_spans(spans, (100, 100));
    TemplatePair {
        metadata: ExemplarMetadata {
            exemplar_id: "a".to_string(),
            vendor_name: None,
            vendor_tax_id: None,
            document_type: "example".to_string(),
            layout_fingerprint: docula::exemplar::compute_layout_fingerprint(&layout),
            created_at_unix: 0,
            is_searchable_scan: false,
        },
        source_artifact_path: None,
        spatial_layout: layout,
        ground_truth_json: answer,
    }
}

/// What a remote model is sent for a new document.
async fn send(pool: ExemplarPool, retriever: Option<RagRetriever>) -> (String, DoculaPipeline) {
    let remote = Arc::new(RecordingRemote {
        answer: CANNED.to_string(),
        ..RecordingRemote::default()
    });
    let mut builder = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            zero_data_egress: false,
            enable_rag: retriever.is_some(),
            ..PipelineConfig::default()
        })
        .with_ocr_engine(Arc::new(ScriptedOcr {
            calls: AtomicUsize::new(0),
            examples: 0,
        }))
        .with_exemplar_pool(pool)
        .with_llm_backend(remote.clone());
    if let Some(retriever) = retriever {
        builder = builder.with_rag_retriever(retriever);
    }
    let pipeline = builder.build();
    let result = pipeline.process::<Receipt>(&new_document()).await;
    result.expect("extraction");
    (remote.sent(), pipeline)
}

fn pool_of(pair: TemplatePair) -> ExemplarPool {
    let mut pool = ExemplarPool::new();
    pool.register(pair, None);
    pool
}

#[tokio::test]
async fn what_a_page_hides_is_not_sent_from_an_example() {
    let rows: [&[&str]; 5] = [
        &["Acme", "RFC: AAA010101AAA", "Tel. 5512345678"],
        &["4000 0566", "5566 5556"],
        &["Tarjeta 4111 1111 1111 1111"],
        &["DE89370400440532013000"],
        &["7501055300075 COCA COLA", "37.00"],
    ];
    let answer = serde_json::json!({
        "vendor": {"name": "Acme", "rfc": "AAA010101AAA", "phone": 5_512_345_678_u64},
        "payments": [{"card": "4111111111111111"}, {"card": 4_111_111_111_111_111_u64}],
        "iban": "DE89370400440532013000",
        "visaCard": {"value": "6304123456789012341"},
        "total": 37.0
    });
    let (sent, _) = send(pool_of(example(&rows, answer)), None).await;
    for secret in ["4000", "5566", "4111", "DE89", "6304"] {
        assert!(!sent.contains(secret), "{secret} was sent: {sent}");
    }
    for rest in [
        "Acme    RFC: AAA010101AAA    Tel. 5512345678",
        "7501055300075 COCA COLA    37.00",
        r#""rfc": "AAA010101AAA""#,
        r#""phone": 5512345678"#,
        r#""card": "[MASKED]""#,
        r#""total": 37.0"#,
        "[MASKED] stands for a value",
        "NEW-DOCUMENT-TEXT",
    ] {
        assert!(sent.contains(rest), "{rest} is missing: {sent}");
    }
}

/// One set of rules for the page, a code, an example and a document of the index: by default all of them show a tax
/// number to the model, and with a pattern of the user none does.
#[rstest]
#[case::default(None)]
#[case::pattern(Some(r"\b[A-Z]{4}\d{6}[A-Z0-9]{3}\b"))]
#[case::pattern_for_a_whole_text(Some(r"^[A-Z]{4}\d{6}[A-Z0-9]{3}$"))]
#[tokio::test]
async fn a_pattern_of_the_user_holds_for_all_ways_to_the_model(#[case] rfc: Option<&str>) {
    let mut redactor = ComplianceRedactor::default();
    if let Some(rfc) = rfc {
        let pattern = CensorPattern::new("rfc", rfc, ActionDirective::Censor);
        redactor.add_pattern(pattern.expect("pattern"));
    }
    let page_text = example(
        &[&["Invoice of Acme", "PAGE010101AAA"]],
        serde_json::json!({}),
    );
    let pair = example(
        &[&["Acme", "TEXT010101AAA"]],
        serde_json::json!({"rfc": "JSON010101AAA"}),
    );
    let other = example(
        &[&["Invoice of Acme", "RAGS010101AAA"]],
        serde_json::json!({}),
    );
    let mut retriever = RagRetriever::new(RagConfig::default());
    retriever.index_page(7, &other.spatial_layout);
    let spans = page_text.spatial_layout.lines[0].spans.clone();
    let remote = Arc::new(RecordingRemote {
        answer: CANNED.to_string(),
        ..RecordingRemote::default()
    });
    let pipeline = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            zero_data_egress: false,
            enable_rag: true,
            ..PipelineConfig::default()
        })
        .with_ocr_engine(Arc::new(MockOcrEngine::with_spans(spans)))
        .with_compliance_redactor(redactor)
        .with_exemplar_pool(pool_of(pair))
        .with_rag_retriever(retriever)
        .with_llm_backend(remote.clone())
        .build();
    let page = common::png(&common::page_with(&[
        "https://x.example/?re=CODE010101AAA&n=1",
    ]));
    pipeline
        .process::<Receipt>(&page)
        .await
        .expect("extraction");
    let sent = remote.sent();
    assert!(sent.matches("Invoice of Acme").count() >= 2, "{sent}");
    for way in ["PAGE", "CODE", "TEXT", "JSON", "RAGS"] {
        let is_sent = sent.contains(&format!("{way}010101AAA"));
        assert_eq!(is_sent, rfc.is_none(), "{way}: {sent}");
    }
}

#[tokio::test]
async fn an_example_that_holds_nothing_censored_is_sent_as_it_is() {
    let rows: [&[&str]; 3] = [
        &["Acme", "Folio 4521"],
        &["4500", "1200", "3400"],
        &["Total", "37.00"],
    ];
    let pair = example(
        &rows,
        serde_json::json!({"folio": 4521, "total": 37.0, "when": "2026-12-30"}),
    );
    let section =
        docula::exemplar::FewShotPromptBuilder::examples_section(std::slice::from_ref(&pair));
    let (sent, pipeline) = send(pool_of(pair), None).await;
    assert!(sent.contains(&section), "{sent}");
    assert!(!sent.contains("[MASKED]"), "{sent}");
    assert_eq!(pipeline.exemplar_doubts(), Vec::<String>::new());
}

/// Nobody reviews an example when it is used, so its number is reported with the other doubts about examples.
#[tokio::test]
async fn an_example_with_a_number_that_may_be_no_card_is_reported() {
    let pair = example(&[&["Folio", "1234567890123456"]], serde_json::json!({}));
    let (sent, pipeline) = send(pool_of(pair), None).await;
    assert!(!sent.contains("1234567890123456"));
    let doubts = pipeline.exemplar_doubts();
    assert_eq!(doubts.len(), 1, "{doubts:?}");
    assert!(doubts[0].starts_with("Example a: ") && !doubts[0].contains("1234"));
}

/// The caller fills the index with other documents, which nobody has censored.
#[tokio::test]
async fn what_a_page_hides_is_not_sent_from_an_indexed_document() {
    let other = example(
        &[
            &["NEW-DOCUMENT-TEXT of Acme"],
            &["Tel. 5512345678"],
            &["4111 1111 1111 1111"],
            &["Kunde"],
            &["4000 0566"],
            &["5566 5556"],
        ],
        serde_json::json!({}),
    );
    let mut retriever = RagRetriever::new(RagConfig::default());
    retriever.index_page(7, &other.spatial_layout);
    let (sent, _) = send(ExemplarPool::new(), Some(retriever)).await;
    assert!(sent.contains("NEW-DOCUMENT-TEXT of Acme"), "{sent}");
    assert!(sent.contains("Tel. 5512345678"), "{sent}");
    for secret in ["4111", "4000", "5566"] {
        assert!(!sent.contains(secret), "{secret} was sent: {sent}");
    }
}
