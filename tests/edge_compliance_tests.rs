//! Edge compliance (DOCULA-52): zero data egress, PII masking before sharing, and a time limit on pixels.

use docula::compliance::EphemeralStore;
use docula::exemplar::{ExemplarMetadata, ExemplarPool, TemplatePair};
use docula::llm::{LlmBackend, LlmBackendKind, LlmError, MockLlmBackend, RemoteLlmBackend};
use docula::ocr::{MockOcrEngine, SpatialLayoutMap};
use docula::pipeline::sanitize::MASK;
use docula::pipeline::{DoculaPipelineError, ExemplarSanitizer};
use docula::{BoundingBox, DoculaPipeline, PipelineConfig, SpatialSpan};
use rstest::{fixture, rstest};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

mod common;
use common::{Doc, page, png};

#[rstest]
#[case::mock(LlmBackendKind::Mock, false)]
#[case::candle(LlmBackendKind::Candle, false)]
#[case::tract(LlmBackendKind::Tract, false)]
#[case::ollama(LlmBackendKind::RemoteOllama, true)]
#[case::openai(LlmBackendKind::RemoteOpenAi, true)]
fn only_the_remote_kinds_are_remote(#[case] kind: LlmBackendKind, #[case] remote: bool) {
    assert_eq!(kind.is_remote(), remote);
}

/// A remote backend that could run, unlike [`RemoteLlmBackend`], and counts how often it was asked.
#[derive(Default)]
struct WorkingRemote {
    asked: AtomicUsize,
}

#[async_trait::async_trait]
impl LlmBackend for WorkingRemote {
    fn name(&self) -> &'static str {
        "working-remote"
    }

    fn is_remote(&self) -> bool {
        true
    }

    async fn generate_constrained(
        &self,
        _system_prompt: &str,
        _user_prompt: &str,
        _schema: &schemars::Schema,
    ) -> Result<String, LlmError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(r#"{"vendor":"canned"}"#.to_string())
    }
}

#[fixture]
fn remote() -> Arc<WorkingRemote> {
    Arc::default()
}

fn scaffold() -> RemoteLlmBackend {
    RemoteLlmBackend::new(LlmBackendKind::RemoteOllama, "http://ollama.example:11434")
        .expect("a remote kind")
}

fn config(zero_data_egress: bool) -> PipelineConfig {
    PipelineConfig {
        zero_data_egress,
        ..PipelineConfig::default()
    }
}

#[rstest]
#[case::blocked(true, false)]
#[case::allowed(false, true)]
fn the_builder_refuses_a_remote_backend_under_zero_egress(
    #[case] zero_data_egress: bool,
    #[case] built: bool,
) {
    let result = DoculaPipeline::builder()
        .with_config(config(zero_data_egress))
        .with_llm_backend(remote())
        .try_build();
    match result {
        Ok(_) => assert!(built),
        Err(DoculaPipelineError::Llm(LlmError::EgressDenied(why))) => {
            assert!(!built && why.contains("working-remote"), "{why}");
        }
        Err(other) => panic!("unexpected error: {other}"),
    }
}

#[test]
fn a_local_backend_is_never_refused() {
    let pipeline = DoculaPipeline::builder()
        .with_llm_backend(Arc::new(MockLlmBackend::with_canned_response("{}")))
        .try_build();
    assert!(pipeline.is_ok());
}

/// Whoever is told first that egress is denied switches the protection off, and gains nothing.
#[rstest]
#[case::zero_egress(true)]
#[case::egress_allowed(false)]
fn a_remote_backend_that_cannot_run_says_so_before_egress_is_denied(
    #[case] zero_data_egress: bool,
) {
    let built = DoculaPipeline::builder()
        .with_config(config(zero_data_egress))
        .with_llm_backend(Arc::new(scaffold()))
        .try_build();
    let error = built.map(|_| ()).expect_err("it cannot run");
    assert!(
        matches!(
            error,
            DoculaPipelineError::Llm(LlmError::NotImplemented("remote-ollama"))
        ),
        "{error}"
    );
}

#[tokio::test]
async fn a_remote_backend_has_no_http_client_yet() {
    let schema = schemars::schema_for!(Doc);
    let err = scaffold()
        .generate_constrained("system", "user", &schema)
        .await
        .unwrap_err();
    assert!(matches!(err, LlmError::NotImplemented("remote-ollama")));
}

const IBAN: &str = "ES1234567890123456789012";
const TAX_ID: &str = "XAXX010101000";

#[fixture]
fn exemplar() -> TemplatePair {
    exemplar_with_vendor("Acme Corp GmbH")
}

/// The exemplar of [`exemplar`] with `vendor` as its first line of text and as the JSON vendor.
fn exemplar_with_vendor(vendor: &str) -> TemplatePair {
    let span = |text: &str, y: f32| {
        let bbox = BoundingBox::from_coords(0.1, y, 0.9, y + 0.05).expect("box");
        SpatialSpan::new(text.to_string(), bbox, 0, 1.0).expect("span")
    };
    let spans = vec![
        span(vendor, 0.1),
        span(IBAN, 0.2),
        span(&format!("RFC {TAX_ID}"), 0.3),
        span("TOTAL 110", 0.4),
    ];
    TemplatePair {
        metadata: ExemplarMetadata {
            exemplar_id: "ex-1".to_string(),
            vendor_name: None,
            vendor_tax_id: None,
            document_type: "invoice".to_string(),
            layout_fingerprint: 7,
            created_at_unix: 0,
            is_searchable_scan: false,
        },
        source_artifact_path: None,
        spatial_layout: SpatialLayoutMap::from_spans(spans, (100, 100)),
        ground_truth_json: serde_json::json!({
            "vendor": vendor,
            "iban": IBAN,
            "tax_id": TAX_ID,
            "total": 110.0,
            "items": [{"name": "Widget", "owner": "ACME CORP"}],
        }),
    }
}

fn keys(value: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => map.iter().for_each(|(k, v)| {
            out.push(format!("{prefix}/{k}"));
            keys(v, &format!("{prefix}/{k}"), out);
        }),
        serde_json::Value::Array(items) => items
            .iter()
            .for_each(|v| keys(v, &format!("{prefix}[]"), out)),
        _ => {}
    }
}

#[rstest]
fn pii_is_masked_while_boxes_and_keys_stay(exemplar: TemplatePair) {
    let original = exemplar;
    let masked = ExemplarSanitizer::default()
        .with_names(["Acme Corp".to_string()])
        .sanitize(&original);

    let shown = serde_json::to_string(&masked).expect("json");
    for secret in [IBAN, TAX_ID, "Acme Corp", "ACME CORP"] {
        assert!(!shown.contains(secret), "`{secret}` survived: {shown}");
    }
    assert!(shown.contains("TOTAL 110") && shown.contains("Widget"));
    assert_eq!(masked.ground_truth_json["total"], 110.0);

    let boxes = |p: &TemplatePair| -> Vec<_> {
        p.spatial_layout
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.bbox))
            .collect()
    };
    assert_eq!(boxes(&masked), boxes(&original));
    assert_eq!(
        masked.spatial_layout.page_dimensions,
        original.spatial_layout.page_dimensions
    );
    let (mut before, mut after) = (Vec::new(), Vec::new());
    keys(&original.ground_truth_json, "", &mut before);
    keys(&masked.ground_truth_json, "", &mut after);
    assert_eq!(before, after);
    assert!(
        serde_json::to_string(&original)
            .expect("json")
            .contains(IBAN),
        "input untouched"
    );
}

/// Lowercasing these characters changes the length of the text in bytes ('İ' and the Ohm sign become
/// shorter or longer), which must not stop a name next to them from being masked.
#[rstest]
#[case::dotted_capital_i("\u{130} Acme Corp GmbH", "Acme Corp")]
#[case::kelvin_sign("\u{212A} Acme Corp GmbH", "Acme Corp")]
#[case::ohm_sign("\u{2126} Acme Corp GmbH", "Acme Corp")]
#[case::name_with_dotted_i("\u{130}STANBUL LTD GmbH", "\u{130}stanbul Ltd")]
#[case::plain_other_case("ACME CORP GmbH", "Acme Corp")]
fn a_name_is_masked_whatever_the_length_of_its_lowercase_neighbours(
    #[case] vendor: &str,
    #[case] name: &str,
) {
    let masked = ExemplarSanitizer::default()
        .with_names([name.to_string()])
        .sanitize(&exemplar_with_vendor(vendor));
    let shown = serde_json::to_string(&masked).expect("json");
    assert!(
        !shown.to_lowercase().contains(&name.to_lowercase()),
        "`{name}` survived: {shown}"
    );
    assert!(shown.contains(MASK));
    assert!(
        shown.contains("GmbH"),
        "the rest of the text stays: {shown}"
    );
}

/// What leaves the machine holds no number that could be that of a card, not even a sure article number.
#[rstest]
#[case::card("4111 1111 1111 1111", "4111 1111")]
#[case::article("7501055300075 COCA COLA 37.00", "7501055300075")]
#[case::long_number("6222020200112345679", "6222020200112345679")]
#[case::points("Pago 4111.1111.1111.1111", "4111.1111")]
#[case::hard_spaces("4111\u{a0}1111\u{a0}1111\u{a0}1111", "1111")]
#[case::name_at_the_number("VISA4111111111111111", "4111")]
#[case::two_lines("4111 1111\n1111 1111", "1111")]
#[case::misread_digit("41l1 1111 1111 1111", "41l1")]
fn numbers_that_look_like_cards_do_not_leave_with_a_shared_exemplar(
    #[case] line: &str,
    #[case] number: &str,
) {
    let masked = ExemplarSanitizer::default().sanitize(&exemplar_with_vendor(line));
    let shown = serde_json::to_string(&masked).expect("json");
    assert!(!shown.contains(number), "{shown}");
}

/// A number of the answer is masked too, but not an amount.
#[rstest]
fn a_card_number_that_json_holds_as_a_number_is_masked(#[from(exemplar)] mut pair: TemplatePair) {
    pair.ground_truth_json = serde_json::json!({
        "card": 4_111_111_111_111_111_u64, "total": 1234.0 / 7.0, "folio": 4521
    });
    let masked = ExemplarSanitizer::default().sanitize(&pair);
    let expected = serde_json::json!({"card": MASK, "total": 1234.0 / 7.0, "folio": 4521});
    assert_eq!(masked.ground_truth_json, expected);
}

/// The numbers and amounts that make an example useful stay.
#[rstest]
#[case::uuid("Folio fiscal 5f0c1a2b-4111-4111-8111-111111111111")]
#[case::clabe("CLABE 646180111800000059")]
#[case::amounts("450.00 72.00 4522.00 13.00")]
fn numbers_of_a_business_stay_in_a_shared_exemplar(#[case] line: &str) {
    let masked = ExemplarSanitizer::default().sanitize(&exemplar_with_vendor(line));
    assert_eq!(masked.spatial_layout.lines[0].text, line);
    assert_eq!(masked.ground_truth_json["vendor"], line);
}

/// The parts of one card number, side by side and below each other.
#[rstest]
#[case::boxes(&[(0.1, 0.3), (0.3, 0.3), (0.5, 0.3), (0.7, 0.3)])]
#[case::rows(&[(0.1, 0.3), (0.1, 0.33), (0.1, 0.36), (0.1, 0.39)])]
fn a_card_number_in_several_spans_is_masked(
    #[from(exemplar)] mut pair: TemplatePair,
    #[case] places: &[(f32, f32)],
) {
    let span = |text: &str, x: f32, y: f32| {
        let bbox = BoundingBox::from_coords_clamped(x, y, x + 0.1, y + 0.02);
        SpatialSpan::new(text.to_string(), bbox, 0, 1.0).expect("span")
    };
    let parts = places.iter().zip(["4111", "1111", "1111", "1111"]);
    let mut spans: Vec<_> = parts.map(|(&(x, y), text)| span(text, x, y)).collect();
    spans.push(span("TOTAL 110", 0.1, 0.8));
    pair.spatial_layout = SpatialLayoutMap::from_spans(spans, (100, 100));

    let layout = ExemplarSanitizer::default().sanitize(&pair).spatial_layout;

    let shown = serde_json::to_string(&layout.lines).expect("json");
    assert!(
        !shown.contains("1111") && shown.contains("TOTAL 110"),
        "{shown}"
    );
}

#[rstest]
fn vendor_identity_and_the_local_path_do_not_leave_with_a_shared_exemplar(
    #[from(exemplar)] mut pair: TemplatePair,
) {
    pair.metadata.vendor_name = Some("Acme Corp GmbH".to_string());
    pair.metadata.vendor_tax_id = Some(TAX_ID.to_string());
    pair.source_artifact_path = Some("/home/jane/invoices/acme-corp-2026.pdf".into());

    let masked = ExemplarSanitizer::default().sanitize(&pair);

    assert_eq!(masked.metadata.vendor_name.as_deref(), Some(MASK));
    assert_eq!(masked.metadata.vendor_tax_id.as_deref(), Some(MASK));
    assert_eq!(masked.source_artifact_path, None);
    let shown = serde_json::to_string(&masked.metadata).expect("json");
    assert!(
        shown.contains("invoice") && shown.contains('7'),
        "the useful metadata stays: {shown}"
    );
    assert_eq!(masked.metadata.exemplar_id, pair.metadata.exemplar_id);
    assert_eq!(
        masked.metadata.layout_fingerprint,
        pair.metadata.layout_fingerprint
    );
}

#[rstest]
#[case::mock(LlmBackendKind::Mock)]
#[case::candle(LlmBackendKind::Candle)]
#[case::tract(LlmBackendKind::Tract)]
fn a_remote_backend_cannot_be_built_from_a_local_kind(#[case] kind: LlmBackendKind) {
    let err = RemoteLlmBackend::new(kind, "http://localhost").unwrap_err();
    assert!(matches!(err, LlmError::InferenceFailure(m) if m.contains("not a remote backend")));
}

/// `build()` skips the check that `try_build()` makes, so the pipeline asks again before every generation:
/// under zero egress the run is refused, and otherwise the pipeline's permission is not overruled by anything.
#[rstest]
#[case::refused(true)]
#[case::permitted(false)]
#[tokio::test]
async fn the_pipeline_setting_alone_decides_even_through_the_unchecked_build(
    #[case] zero_data_egress: bool,
    remote: Arc<WorkingRemote>,
) {
    let pipeline = DoculaPipeline::builder()
        .with_config(config(zero_data_egress))
        .with_ocr_engine(Arc::new(MockOcrEngine::new()))
        .with_llm_backend(remote.clone())
        .build();
    let result = pipeline.process::<Doc>(&png(&page())).await;
    match result {
        Err(DoculaPipelineError::Llm(LlmError::EgressDenied(_))) => assert!(zero_data_egress),
        Ok(_) => assert!(!zero_data_egress),
        Err(other) => panic!("unexpected error: {other}"),
    }
    let asked = remote.asked.load(Ordering::SeqCst);
    assert_eq!(asked, usize::from(!zero_data_egress));
}

#[rstest]
#[case::zero_egress(true, false)]
#[case::egress_allowed(false, true)]
fn exemplars_can_only_be_exported_masked_and_only_when_egress_is_allowed(
    #[case] zero_data_egress: bool,
    #[case] exported: bool,
) {
    let mut pool = ExemplarPool::new();
    pool.register(exemplar(), None);
    let pipeline = DoculaPipeline::builder()
        .with_config(config(zero_data_egress))
        .with_exemplar_pool(pool)
        .build();
    let result = pipeline.export_shareable_exemplars(&ExemplarSanitizer::default());
    match (result, exported) {
        (Ok(list), true) => {
            assert_eq!(list.len(), 1);
            assert!(!serde_json::to_string(&list).expect("json").contains(IBAN));
        }
        (Err(DoculaPipelineError::Llm(LlmError::EgressDenied(_))), false) => {}
        (other, _) => panic!("unexpected: {:?}", other.map(|l| l.len())),
    }
}

const KEY: [u8; 32] = [7; 32];

fn diff() -> serde_json::Value {
    serde_json::json!([{"op": "replace", "path": "/total", "value": 110.0, "old_value": 999.0}])
}

#[test]
fn after_the_ttl_the_pixels_are_gone_and_only_the_encrypted_diff_remains() {
    let mut store = EphemeralStore::new(&KEY, 100);
    store
        .put("a", vec![1, 2, 3, 4], &diff(), 1_000)
        .expect("put");

    assert_eq!(store.purge_expired(1_099), 0, "one second early");
    assert_eq!(store.pixels("a"), Some(&[1, 2, 3, 4][..]));

    assert_eq!(store.purge_expired(1_100), 1);
    assert_eq!(store.pixels("a"), None);
    assert_eq!(store.purge_expired(5_000), 0, "already purged");

    assert_eq!(store.schema_diff("a").expect("decrypt"), diff());
    let stored = store.ciphertext("a").expect("ciphertext");
    let plain = serde_json::to_vec(&diff()).expect("json");
    assert!(!stored.windows(8).any(|w| plain.windows(8).any(|p| p == w)));
}

#[test]
fn a_diff_is_stored_as_random_ciphertext_and_an_unknown_id_is_an_error() {
    let mut store = EphemeralStore::new(&KEY, 10);
    store.put("a", vec![], &diff(), 0).expect("put");
    let bytes = store.ciphertext("a").expect("ciphertext").to_vec();
    assert!(store.schema_diff("missing").is_err());

    let mut other = EphemeralStore::new(&[9; 32], 10);
    other.put("a", vec![], &diff(), 0).expect("put");
    assert_ne!(other.ciphertext("a").expect("ciphertext"), bytes.as_slice());
}
