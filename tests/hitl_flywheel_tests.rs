//! The human-in-the-loop flywheel (DOCULA-51): gates, immutable correction triads, curated promotion.

use docula::hitl::{
    ColdArchiveStore, Curator, ReviewerContext, ThresholdPromotionPolicy, TriageItem,
};
use docula::llm::MockLlmBackend;
use docula::ocr::{MockOcrEngine, SpatialLayoutMap};
use docula::schema::{DocuValidate, ValidationError};
use docula::vision_codes::OpticalCodeDetector;
use docula::{DoculaPipeline, OpticalCodeAction, PipelineConfig, SpatialSpan};
use image::{Rgba, RgbaImage};
use rstest::{fixture, rstest};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

#[path = "common/clear_text.rs"]
mod clear_text;
mod common;
use clear_text::clear_text;
use common::{ocr_spans, page, png};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Invoice {
    invoice_number: String,
    subtotal: f64,
    tax: f64,
    total: f64,
}

impl DocuValidate for Invoice {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        if (self.subtotal + self.tax - self.total).abs() > 0.01 {
            return Err(vec![ValidationError::new(
                "total",
                "subtotal + tax != total",
            )]);
        }
        Ok(())
    }
}

fn is_valid_invoice(value: &serde_json::Value) -> bool {
    serde_json::from_value::<Invoice>(value.clone()).is_ok_and(|i| i.validate_integrity().is_ok())
}

/// A wrong extraction: 100 + 10 is not 999.
const BAD: &str = r#"{"invoice_number":"A-1","subtotal":100.0,"tax":10.0,"total":999.0}"#;

fn corrected(number: &str) -> serde_json::Value {
    serde_json::json!({"invoice_number": number, "subtotal": 100.0, "tax": 10.0, "total": 110.0})
}

/// A document with a QR code (censored) run through a pipeline whose model gets the arithmetic wrong: the
/// item that landed in the review queue.
#[fixture]
async fn queued_item() -> TriageItem {
    let pipeline = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            qr_code_action: OpticalCodeAction::Censor,
            max_repair_attempts: 0,
            ..PipelineConfig::default()
        })
        .with_ocr_engine(Arc::new(MockOcrEngine::with_spans(ocr_spans())))
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response(BAD)))
        .build();
    let result = pipeline
        .process::<Invoice>(&png(&page()))
        .await
        .expect("extraction");
    assert!(result.routed_to_triage);
    assert_eq!(pipeline.triage_queue().pending_count(), 1);
    pipeline.triage_queue().dequeue().expect("queued item")
}

/// `true` when every pixel of the box the detector reports for the QR code on `page()` is opaque black.
fn black_in_qr_box(png_bytes: &[u8]) -> bool {
    let code = OpticalCodeDetector::new()
        .detect(&page())
        .expect("detect")
        .remove(0);
    let rect = code.bounding_box.to_pixel_rect(450, 550);
    let img = image::load_from_memory(png_bytes).expect("png").to_rgba8();
    (rect.y..rect.y + rect.height).all(|y| {
        (rect.x..rect.x + rect.width).all(|x| *img.get_pixel(x, y) == Rgba([0, 0, 0, 255]))
    })
}

#[rstest]
#[tokio::test]
async fn a_failed_arithmetic_gate_sends_the_item_to_the_review_queue(
    #[future] queued_item: TriageItem,
) {
    let item = queued_item.await;
    assert!(item.reasons.iter().any(|r| r.contains("subtotal + tax")));
    assert_eq!(item.model_output["total"], 999.0);
}

#[rstest]
#[tokio::test]
async fn the_reviewer_and_the_archive_only_get_the_redacted_artifact(
    #[future] queued_item: TriageItem,
) {
    let item = queued_item.await;
    let artifact = item.artifact_png.clone().expect("artifact attached");
    assert!(black_in_qr_box(&artifact), "the reviewer sees a black code");

    let dir = tempfile::tempdir().expect("tempdir");
    let archive = ColdArchiveStore::new(dir.path()).expect("archive");
    let triad = archive
        .capture_correction(&item, corrected("A-1"), &ReviewerContext::default())
        .expect("capture");

    let stored = std::fs::read(archive.artifact_path(&triad.source_artifact_sha256)).expect("file");
    assert!(black_in_qr_box(&stored), "the archive keeps a black code");
    let jsonl = std::fs::read_to_string(dir.path().join(format!(
        "{}_triads.jsonl",
        triad.metadata.captured_at.format("%Y-%m-%d")
    )))
    .expect("jsonl");
    assert!(!jsonl.contains("SECRETPAYEE") && !jsonl.contains("QRNOISE"));
    assert!(jsonl.contains("OUTSIDE-TEXT"));
    assert_eq!(triad.diff.patch.len(), 1, "only the total was corrected");
    assert_eq!(archive.read_all().expect("read").len(), 1);
}

/// An item whose layout has one line of text at `y`, with a small picture.
fn item_with_layout(y: f32, shade: u8) -> TriageItem {
    let bbox = docula::BoundingBox::from_coords(0.1, y, 0.9, y + 0.05).expect("box");
    let spans = vec![SpatialSpan::new("TOTAL 110".to_string(), bbox, 0, 1.0).expect("span")];
    let mut png = std::io::Cursor::new(Vec::new());
    RgbaImage::from_pixel(8, 8, Rgba([shade, shade, shade, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    TriageItem {
        id: uuid_v7(),
        model_output: serde_json::from_str(BAD).expect("json"),
        reasons: vec!["Domain validation error: total".to_string()],
        spatial_layout: SpatialLayoutMap::from_spans(spans, (100, 100)),
        confidence: 0.2,
        artifact_png: Some(png.into_inner()),
    }
}

fn uuid_v7() -> docula::hitl::Uuid {
    docula::hitl::Uuid::now_v7()
}

fn capture(archive: &ColdArchiveStore, item: &TriageItem, number: &str) {
    archive
        .capture_correction(item, corrected(number), &ReviewerContext::default())
        .expect("capture");
}

fn promoted_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[rstest]
#[case::two_do_not_promote(2, false, 0)]
#[case::three_promote_with_approval(3, true, 2)]
#[case::three_without_approval_do_not(3, false, 0)]
fn promotion_needs_three_recurrences_and_an_approval(
    #[case] recurrences: usize,
    #[case] approved: bool,
    #[case] files: usize,
) {
    let (archive_dir, examples) = (
        tempfile::tempdir().expect("dir"),
        tempfile::tempdir().expect("dir"),
    );
    let archive = ColdArchiveStore::new(archive_dir.path()).expect("archive");
    let item = item_with_layout(0.2, 10);
    for n in 0..recurrences {
        capture(&archive, &item, &format!("A-{n}"));
    }
    let curator = Curator::new(ThresholdPromotionPolicy::new(3), false);
    let promoted = curator
        .promote_eligible(
            &archive,
            examples.path(),
            "invoice",
            approved,
            &is_valid_invoice,
        )
        .expect("promote");
    assert_eq!(promoted_files(examples.path()).len(), files);
    assert_eq!(promoted.len(), files / 2, "one example per layout");
}

#[test]
fn auto_promote_needs_no_approval_and_a_recurring_invalid_correction_is_not_promoted() {
    let (archive_dir, examples) = (
        tempfile::tempdir().expect("dir"),
        tempfile::tempdir().expect("dir"),
    );
    let archive = ColdArchiveStore::new(archive_dir.path()).expect("archive");
    let item = item_with_layout(0.2, 10);
    for _ in 0..3 {
        archive
            .capture_correction(
                &item,
                serde_json::json!({"total": "not a number"}),
                &ReviewerContext::default(),
            )
            .expect("capture");
    }
    let curator = Curator::new(ThresholdPromotionPolicy::new(3), true);
    let none = curator
        .promote_eligible(
            &archive,
            examples.path(),
            "invoice",
            false,
            &is_valid_invoice,
        )
        .expect("promote");
    assert!(none.is_empty(), "invalid ground truth stays in the archive");

    for n in 0..3 {
        capture(&archive, &item_with_layout(0.6, 90), &format!("B-{n}"));
    }
    let promoted = curator
        .promote_eligible(
            &archive,
            examples.path(),
            "invoice",
            false,
            &is_valid_invoice,
        )
        .expect("promote");
    assert_eq!(promoted.len(), 1, "auto_promote promoted without approval");
}

#[tokio::test]
async fn a_poisoned_one_off_is_never_retrieved_but_the_recurring_layout_is() {
    let (archive_dir, examples) = (
        tempfile::tempdir().expect("dir"),
        tempfile::tempdir().expect("dir"),
    );
    let archive = ColdArchiveStore::new(archive_dir.path()).expect("archive");
    let (good, poisoned) = (item_with_layout(0.2, 10), item_with_layout(0.7, 200));
    for _ in 0..3 {
        capture(&archive, &good, "GOOD-LAYOUT");
    }
    capture(&archive, &poisoned, "POISONED-ONE-OFF");

    let curator = Curator::new(ThresholdPromotionPolicy::new(3), false);
    curator
        .promote_eligible(
            &archive,
            examples.path(),
            "invoice",
            true,
            &is_valid_invoice,
        )
        .expect("promote");
    assert_eq!(
        archive.read_all().expect("read").len(),
        4,
        "everything stays archived"
    );

    let backend = MockLlmBackend::with_canned_response(BAD);
    let pipeline = DoculaPipeline::builder()
        .with_config(PipelineConfig {
            exemplar_directory: Some(examples.path().to_path_buf()),
            max_repair_attempts: 0,
            ..PipelineConfig::default()
        })
        .with_ocr_engine(clear_text("Invoice"))
        .with_llm_backend(Arc::new(backend.clone()))
        .build()
        .with_configured_exemplars()
        .expect("exemplars");
    pipeline
        .process::<Invoice>(&png(&page()))
        .await
        .expect("extraction");
    let prompt = backend.last_user_prompt().expect("prompt");
    assert!(prompt.contains("GOOD-LAYOUT"));
    assert!(!prompt.contains("POISONED-ONE-OFF"));
}
