use docula_llm::{CandleBackend, LlmBackend, MockLlmBackend, TractBackend};
use rstest::rstest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(JsonSchema, Serialize, Deserialize, Debug, PartialEq)]
struct SimpleRecord {
    id: u32,
    name: String,
    total: f64,
}

#[tokio::test]
async fn test_mock_llm_backend() {
    let canned = r#"{"id": 1, "name": "Acme Invoice", "total": 450.0}"#;
    let backend = MockLlmBackend::with_canned_response(canned);

    let schema = schemars::schema_for!(SimpleRecord);
    let result = backend
        .generate_constrained("System prompt", "User document", &schema)
        .await
        .expect("generation succeeds");

    assert_eq!(result, canned);

    let parsed: SimpleRecord = serde_json::from_str(&result).unwrap();
    assert_eq!(parsed.id, 1);
    assert_eq!(parsed.name, "Acme Invoice");
    assert_eq!(parsed.total, 450.0);
}

#[tokio::test]
async fn test_logits_processor_called_per_token() {
    let backend = MockLlmBackend::new();
    let schema = schemars::schema_for!(SimpleRecord);

    let result = backend
        .generate_constrained("Extract invoice", "Invoice text", &schema)
        .await
        .expect("generation succeeds");

    // Must have evaluated logits mask per token
    assert!(
        backend.logits_mask_evaluations() > 0,
        "Logits mask must be evaluated on every token generation step"
    );
    assert!(
        backend.tokens_generated_count() > 0,
        "Tokens must have been generated"
    );

    // Result should be valid JSON
    let val: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert!(val.is_object());
}

#[tokio::test]
async fn test_mock_llm_canned_invalid_schema_rejected() {
    let invalid_canned = r#"{"wrong_field": 123}"#;
    let backend = MockLlmBackend::with_canned_response(invalid_canned);

    let schema = schemars::schema_for!(SimpleRecord);
    let result = backend
        .generate_constrained("System", "User", &schema)
        .await;

    assert!(result.is_err());
}

#[test]
fn test_backend_names() {
    let mock = MockLlmBackend::new();
    assert_eq!(mock.name(), "mock-deterministic-backend");

    let candle = CandleBackend::new("/models/llama.gguf");
    assert_eq!(candle.name(), "candle-pure-rust-gguf");

    let tract = TractBackend::new("/models/model.onnx");
    assert_eq!(tract.name(), "tract-onnx-pure-rust");
}

#[tokio::test]
async fn test_candle_backend_generation_and_device_check() {
    let canned = r#"{"id": 10, "name": "Candle Pure Rust Invoice", "total": 99.5}"#;
    let backend = CandleBackend::in_memory().with_canned_response(canned);

    assert_eq!(backend.check_device().unwrap(), "candle-cpu-pure-rust");

    let schema = schemars::schema_for!(SimpleRecord);
    let result = backend
        .generate_constrained("System", "Document text", &schema)
        .await
        .expect("Candle generation succeeds");

    assert_eq!(result, canned);
    let parsed: SimpleRecord = serde_json::from_str(&result).unwrap();
    assert_eq!(parsed.id, 10);
    assert_eq!(parsed.name, "Candle Pure Rust Invoice");
}

/// A file that is there, so that a missing model cannot be the reason for an error.
const EXISTING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

#[rstest]
#[case::candle(CandleBackend::new(EXISTING))]
#[case::tract(TractBackend::new(EXISTING))]
#[tokio::test]
async fn a_backend_without_inference_returns_an_error(#[case] backend: impl LlmBackend) {
    let schema = schemars::schema_for!(SimpleRecord);
    let error = backend
        .generate_constrained("System", "User", &schema)
        .await
        .expect_err("no model produced an answer")
        .to_string();
    assert!(error.contains("not implemented yet"), "{error}");
    assert!(error.contains(backend.name()), "{error}");
    assert!(error.contains("DOC-1201"), "{error}");
}
