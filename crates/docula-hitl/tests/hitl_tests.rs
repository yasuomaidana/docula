use chrono::Utc;
use docula_core::{BoundingBox, Doubt, SpatialSpan};
use docula_hitl::{
    ColdArchiveStore, CorrectionTriad, JsonPatchDiff, PromotionPolicy, ThresholdPromotionPolicy,
    TriadMetadata, TriageDecision, TriageGate, TriageItem, TriageQueue,
};
use docula_ocr::SpatialLayoutMap;
use docula_schema::ValidationError;
use rstest::{fixture, rstest};
use tempfile::tempdir;
use uuid::Uuid;

#[fixture]
fn sample_triad(
    #[default(Some("VendorA"))] vendor: Option<&str>,
    #[default(0x1234)] fp: u64,
) -> CorrectionTriad {
    let bbox = BoundingBox::from_coords_clamped(0.1, 0.1, 0.9, 0.3);
    let span = SpatialSpan::new("Test Document".to_string(), bbox, 0, 0.99).unwrap();
    let layout = SpatialLayoutMap::from_spans(vec![span], (1000, 1000));

    let bad_json = serde_json::json!({ "total": 100.0, "tax": 10.0, "subtotal": 80.0 });
    let corrected_json = serde_json::json!({ "total": 100.0, "tax": 10.0, "subtotal": 90.0 });
    let diff = JsonPatchDiff::compute(&bad_json, &corrected_json);

    let meta = TriadMetadata {
        vendor_id: vendor.map(String::from),
        layout_fingerprint: fp,
        user_id: Some("reviewer_alice".to_string()),
        review_latency_ms: 4500,
        captured_at: Utc::now(),
    };

    CorrectionTriad {
        triad_id: Uuid::now_v7(),
        source_artifact_sha256: CorrectionTriad::hash_artifact(b"DUMMY_PDF_BYTES"),
        intermediate_ocr_layout: layout,
        model_output_bad: bad_json,
        gate_errors: vec![ValidationError::new(
            "subtotal",
            "Arithmetic mismatch: subtotal + tax != total",
        )],
        ground_truth_corrected: corrected_json,
        diff,
        metadata: meta,
    }
}

#[rstest]
fn test_triad_serialization_and_hash_integrity(
    #[from(sample_triad)]
    #[with(Some("Acme Inc"), 0xDEADBEEF)]
    triad: CorrectionTriad,
) {
    let hash = triad.compute_record_hash();
    assert_eq!(hash.len(), 64);

    let serialized = serde_json::to_string(&triad).unwrap();
    let deserialized: CorrectionTriad = serde_json::from_str(&serialized).unwrap();
    assert_eq!(triad, deserialized);
}

#[test]
fn test_invoice_math_failure_routes_to_triage() {
    let gate = TriageGate::new(0.85);

    let domain_errors = vec![ValidationError::new(
        "total",
        "Arithmetic error: 10 + 80 != 100",
    )];

    let decision = gate.evaluate(0.95, &domain_errors);
    match decision {
        TriageDecision::NeedsReview { reasons } => {
            assert_eq!(reasons.len(), 1);
            assert!(reasons[0].contains("Arithmetic error"));
        }
        TriageDecision::Pass => panic!("Expected NeedsReview, got Pass"),
    }
}

#[test]
fn test_low_confidence_routes_to_triage() {
    let gate = TriageGate::new(0.85);

    let decision = gate.evaluate(0.70, &[]);
    match decision {
        TriageDecision::NeedsReview { reasons } => {
            assert!(reasons[0].contains("Token confidence"));
        }
        TriageDecision::Pass => panic!("Expected NeedsReview"),
    }
}

#[test]
fn doubtful_lines_name_the_row_and_the_part_in_doubt() {
    let span = |text: &str, x: f32, y: f32, confidence: f32| {
        let bbox = BoundingBox::from_coords_clamped(x, y, x + 0.2, y + 0.03);
        SpatialSpan::with_clamped_confidence(text, bbox, 0, confidence)
    };
    let spans = vec![
        span("Milk", 0.1, 0.1, 0.99),
        span("1.00", 0.6, 0.1, 0.80),
        span("Total", 0.1, 0.3, 0.85),
        span("7.00", 0.6, 0.3, 0.40),
        span("Thank you", 0.1, 0.5, 0.85),
    ];
    let layout = SpatialLayoutMap::from_spans(spans, (100, 100));
    assert_eq!(
        TriageGate::new(0.85).doubtful_lines(&layout),
        [
            r#"Low OCR confidence on line "Total 7.00": "7.00" read at 0.40, required 0.85"#,
            r#"Low OCR confidence on line "Milk 1.00": "1.00" read at 0.80, required 0.85"#,
        ]
    );
    assert!(TriageGate::new(0.4).doubtful_lines(&layout).is_empty());
}

/// What the person reads. A score of 0.00 alone looks like a false alarm when the digits are the same as on the paper.
#[rstest]
#[case::joined_price(
    Doubt::SmallCents,
    "small cents may be missing or joined to the amount"
)]
#[case::whole_amount(
    Doubt::CentsElsewhere,
    "other amounts on the page have small cents, which may be missing here or joined to the amount"
)]
#[case::split_price(
    Doubt::SplitAmount,
    "digits beside each other may be one amount or several numbers, and a separator may be missing"
)]
#[case::spacing(Doubt::UncertainSpacing, "the digits may be one number or several")]
#[case::character(
    Doubt::UnreadableText,
    "the file has text there that could not be read"
)]
#[case::region(
    Doubt::UnreadableRegion,
    "something is printed there that could not be read"
)]
#[case::score(Doubt::NoConfidence, "the OCR engine gave no valid confidence")]
#[case::sideways(Doubt::Sideways, "the text stands on its side and belongs to no row")]
#[case::parts(Doubt::AmountInParts, "these may be parts of one amount")]
#[case::other_value(
    Doubt::DisputedValue,
    "the value in the form field or note and what the page shows differ, or could not be compared"
)]
#[case::removal(
    Doubt::MarkedForRemoval,
    "somebody struck out the text there or wants it removed"
)]
#[case::comment(Doubt::Comment, "it is a comment, which is not printed on the page")]
#[case::hidden(
    Doubt::HiddenText,
    "the text is in a form field or note, but cannot be seen"
)]
#[case::one_medium(
    Doubt::OneMedium,
    "the form field or note is seen only on the screen or only on paper"
)]
#[case::other_text(
    Doubt::OtherTextThere,
    "the page has other text at the place of this form field or note"
)]
#[case::not_in_picture(
    Doubt::NotInPicture,
    "the form field or note is not in the picture of the page that was read"
)]
#[case::unread_picture(
    Doubt::UnreadPicture,
    "the file has a picture, chart or drawing that was not read"
)]
#[case::unread_part(
    Doubt::UnreadPart,
    "the file has text beside the body that was not read, such as a header, footer, note, comment or change"
)]
#[case::newer(
    Doubt::Unknown,
    "a newer version marked it for a reason that this version does not know"
)]
fn the_reason_says_why_a_line_is_in_doubt(#[case] doubt: Doubt, #[case] cause: &str) {
    let layout = doubtful_layout(doubt);
    let expected = format!(r#"Check "890" on line "Yogur 890": {cause}"#);
    assert_eq!(TriageGate::new(0.85).doubtful_lines(&layout), [expected]);
}

/// A line can hold a score of 0 as well. The cause tells the person more.
#[rstest]
fn a_cause_goes_before_a_score_of_zero(#[from(doubtful_layout)] mut layout: SpatialLayoutMap) {
    layout.lines[0].spans[0].confidence = 0.0;
    let reasons = TriageGate::new(0.85).doubtful_lines(&layout);
    assert!(reasons[0].starts_with(r#"Check "890""#), "{reasons:?}");
}

/// "Yogur" and a doubtful "890" in one row.
#[fixture]
fn doubtful_layout(#[default(Doubt::SmallCents)] doubt: Doubt) -> SpatialLayoutMap {
    let span = |text: &str, x: f32| {
        let bbox = BoundingBox::from_coords_clamped(x, 0.1, x + 0.2, 0.13);
        SpatialSpan::with_clamped_confidence(text, bbox, 0, 0.99)
    };
    let mut amount = span("890", 0.6);
    amount.distrust(doubt);
    SpatialLayoutMap::from_spans(vec![span("Yogur", 0.1), amount], (100, 100))
}

fn item(spatial_layout: SpatialLayoutMap) -> TriageItem {
    TriageItem {
        id: Uuid::now_v7(),
        model_output: serde_json::json!({"error": true}),
        reasons: vec!["Low confidence".to_string()],
        spatial_layout,
        confidence: 0.65,
        artifact_png: None,
    }
}

#[rstest]
fn a_stored_item_keeps_the_cause(doubtful_layout: SpatialLayoutMap) {
    let stored = serde_json::to_string(&item(doubtful_layout)).expect("json");
    assert!(stored.contains(r#""doubt":"small_cents""#), "{stored}");
    let loaded: TriageItem = serde_json::from_str(&stored).expect("item");
    let amount = &loaded.spatial_layout.lines[0].spans[1];
    assert_eq!(
        (amount.confidence, amount.doubt),
        (0.0, Some(Doubt::SmallCents))
    );
}

/// The queue may hold items of a newer version, which knows more causes.
#[rstest]
fn a_stored_item_with_an_unknown_cause_loads(doubtful_layout: SpatialLayoutMap) {
    let stored = serde_json::to_string(&item(doubtful_layout)).expect("json");
    let newer = stored.replace("small_cents", "coffee_stain");
    assert_ne!(newer, stored);
    let loaded: TriageItem = serde_json::from_str(&newer).expect("item");
    let amount = &loaded.spatial_layout.lines[0].spans[1];
    assert_eq!(
        (amount.confidence, amount.doubt),
        (0.0, Some(Doubt::Unknown))
    );
}

/// Lines with a known cause and lines with a low score are counted together.
#[rstest]
#[case::none(5, None)]
#[case::one(6, Some("1 more line needs a check"))]
#[case::several(8, Some("3 more lines need a check"))]
fn a_long_list_ends_with_the_number_of_lines_left_out(
    #[case] lines: usize,
    #[case] expected: Option<&str>,
) {
    let spans = (0..lines).map(|i| {
        let y = 0.1 * i as f32;
        let bbox = BoundingBox::from_coords_clamped(0.1, y, 0.3, y + 0.03);
        let mut span = SpatialSpan::with_clamped_confidence("890", bbox, 0, 0.5);
        if i % 2 == 0 {
            span.distrust(Doubt::SmallCents);
        }
        span
    });
    let layout = SpatialLayoutMap::from_spans(spans.collect(), (100, 100));
    let reasons = TriageGate::new(0.85).doubtful_lines(&layout);
    assert_eq!(reasons.get(5).map(String::as_str), expected);
}

/// An item stored before the cause existed. One without a doubt is still stored the same way.
#[test]
fn an_old_stored_item_loads() {
    let span = r#"{"text":"890","bbox":{"top_left":{"x":0.5,"y":0.25},"bottom_right":{"x":0.75,"y":0.5}},"page_index":0,"confidence":0.0}"#;
    let corners = r#"{"top_left":{"x":0.5,"y":0.25},"bottom_right":{"x":0.75,"y":0.5}}"#;
    let line = format!(r#"{{"spans":[{span}],"bbox":{corners},"text":"890"}}"#);
    let old = format!(
        r#"{{"id":"0190b7a0-0000-7000-8000-000000000000","model_output":null,"reasons":["Low"],"spatial_layout":{{"lines":[{line}],"page_dimensions":[100,100]}},"confidence":0.0,"artifact_png":null}}"#
    );
    let loaded: TriageItem = serde_json::from_str(&old).expect("old item");
    assert_eq!(loaded.spatial_layout.lines[0].spans[0].doubt, None);
    assert_eq!(serde_json::to_string(&loaded).expect("json"), old);
}

/// `f32` comparisons with NaN are false, so a gate that asks "is it too low?" would let it pass.
#[test]
fn a_confidence_that_is_not_a_number_never_passes() {
    let bbox = |y: f32| BoundingBox::from_coords_clamped(0.1, y, 0.3, y + 0.03);
    let nan = SpatialSpan {
        text: "7.00".to_string(),
        bbox: bbox(0.1),
        page_index: 0,
        confidence: f32::NAN,
        doubt: None,
    };
    let low = SpatialSpan::with_clamped_confidence("Milk", bbox(0.5), 0, 0.5);
    let layout = SpatialLayoutMap::from_spans(vec![low, nan], (100, 100));
    let gate = TriageGate::new(0.85);
    let reasons = gate.doubtful_lines(&layout);
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert!(reasons[0].contains("7.00"), "the weakest comes first");
    assert_eq!(layout.weakest_confidence(), Some(0.0));
    assert!(matches!(
        gate.evaluate(f32::NAN, &[]),
        TriageDecision::NeedsReview { .. }
    ));
}

#[test]
fn test_triage_queue_fifo() {
    let queue = TriageQueue::new();
    assert_eq!(queue.pending_count(), 0);

    let item = item(SpatialLayoutMap::from_spans(Vec::new(), (100, 100)));

    queue.enqueue(item.clone());
    assert_eq!(queue.pending_count(), 1);

    let popped = queue.dequeue().expect("item in queue");
    assert_eq!(popped.id, item.id);
    assert_eq!(queue.pending_count(), 0);
}

#[rstest]
fn test_promotion_policy_blocks_single_occurrence(
    #[from(sample_triad)]
    #[with(Some("VendorA"), 0x1234)]
    triad: CorrectionTriad,
) {
    let policy = ThresholdPromotionPolicy::new(3);

    // Recurrence count 1 should be blocked (< 3)
    let qualified = policy.evaluate_promotion(&triad, 1, &[]);
    assert!(!qualified, "Single occurrence must not be promoted");
}

#[rstest]
fn test_promotion_policy_accepts_recurring_triad(
    #[from(sample_triad)]
    #[with(Some("VendorA"), 0x1234)]
    triad: CorrectionTriad,
) {
    let policy = ThresholdPromotionPolicy::new(3);

    // Recurrence count 3 qualifies
    let qualified = policy.evaluate_promotion(&triad, 3, &[]);
    assert!(qualified, "Recurring pattern must qualify for promotion");

    let promoted = policy.promote(&triad, "invoice").unwrap();
    assert_eq!(promoted.metadata.document_type, "invoice");
    assert_eq!(
        promoted.metadata.layout_fingerprint,
        triad.metadata.layout_fingerprint
    );
}

#[rstest]
fn test_cold_archive_append_and_read_back(
    #[from(sample_triad)]
    #[with(Some("Vendor 1"), 0x1111)]
    triad1: CorrectionTriad,
    #[from(sample_triad)]
    #[with(Some("Vendor 2"), 0x2222)]
    triad2: CorrectionTriad,
) {
    let dir = tempdir().unwrap();
    let store = ColdArchiveStore::new(dir.path()).unwrap();

    store.append(&triad1).unwrap();
    store.append(&triad2).unwrap();

    let all = store.read_all().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].triad_id, triad1.triad_id);
    assert_eq!(all[1].triad_id, triad2.triad_id);

    let count = store.count_by_fingerprint(0x1111).unwrap();
    assert_eq!(count, 1);
}
