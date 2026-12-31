# docula-llm

One trait, `LlmBackend`, for the model that fills in the fields of a document, and scaffolds of local (`candle`, `tract`) and remote backends. (`oxillama` and `oxibonsai` were removed in DOCULA-46.)

## Status

No backend here runs a model yet. `CandleBackend`, `TractBackend` and `RemoteLlmBackend` return
`LlmError::NotImplemented`; real inference is specified as DOC-1201 in docs/22. Until then, implement `LlmBackend` for
your own model. A pipeline without a backend returns `LlmError::NotConfigured` when it has to extract something.

## Tests

`MockLlmBackend` answers with the text it was made with and reads nothing. It is behind the feature `mock`, which no other
feature turns on. Turn it on for your tests only:

```toml
[dev-dependencies]
docula-llm = { version = "0.1.0-beta.1", features = ["mock"] }
```

## Key types

`LlmBackend`, `CandleBackend`, `TractBackend`, `RemoteLlmBackend`, `LlmError`, `MockLlmBackend` (feature `mock`)

## Specification

- [Module 04: LLM & Local/Embedded Backends](../../docs/06_LLM_AND_LOCAL_EMBEDDED_BACKENDS.md)
- [Module 22: Finance Document Extraction & Real Inference Backends](../../docs/22_FINANCE_DOCUMENT_EXTRACTION_AND_REAL_INFERENCE.md)

## Internal dependencies

`docula-schema`

Part of the [docula](../../README.md) workspace. Licensed under MIT OR Apache-2.0.
