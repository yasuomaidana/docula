use docula_llm::{
    CandleBackend, LlmBackend, LlmBackendKind, LlmError, RemoteLlmBackend, TractBackend,
};
use rstest::rstest;

/// A file that is there, so that a missing model cannot be the reason for an error.
const EXISTING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

fn remote(kind: LlmBackendKind) -> RemoteLlmBackend {
    RemoteLlmBackend::new(kind, "http://localhost").expect("a remote kind")
}

#[rstest]
#[case::candle(CandleBackend::new(EXISTING), "candle-pure-rust-gguf")]
#[case::tract(TractBackend::new(EXISTING), "tract-onnx-pure-rust")]
#[case::ollama(remote(LlmBackendKind::RemoteOllama), "remote-ollama")]
#[case::openai(remote(LlmBackendKind::RemoteOpenAi), "remote-openai")]
#[tokio::test]
async fn a_backend_without_inference_returns_an_error(
    #[case] backend: impl LlmBackend,
    #[case] name: &str,
) {
    let not_ready = backend.check_ready().expect_err("it cannot run");
    assert!(matches!(not_ready, LlmError::NotImplemented(n) if n == name));
    let schema = schemars::json_schema!({"type": "object"});
    let error = backend
        .generate_constrained("System", "User", &schema)
        .await
        .expect_err("no model produced an answer");
    assert!(matches!(error, LlmError::NotImplemented(n) if n == name && n == backend.name()));
    let shown = error.to_string();
    for part in [name, "not implemented yet", "DOC-1201", "`LlmBackend`"] {
        assert!(shown.contains(part), "{shown}");
    }
}

#[test]
fn a_remote_backend_keeps_its_address() {
    let backend = remote(LlmBackendKind::RemoteOllama);
    assert_eq!(backend.endpoint(), "http://localhost");
}

#[test]
fn candle_allocates_on_the_cpu() {
    let backend = CandleBackend::new(EXISTING);
    assert_eq!(backend.check_device().unwrap(), "candle-cpu-pure-rust");
}
