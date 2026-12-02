# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Edge compliance: `LlmBackendKind`, `LlmBackend::is_remote` and `RemoteLlmBackend` refuse to run a remote backend (`remote-ollama`, `remote-openai`) while `zero_data_egress` is set; `DoculaPipelineBuilder::try_build` refuses it at build time. `ExemplarSanitizer` masks IBANs, card numbers, SSNs, EU VAT numbers, Mexican RFCs and listed names in an exemplar while keeping bounding boxes and JSON keys, and `DoculaPipeline::export_shareable_exemplars` is the only way out (refused under zero egress). `EphemeralStore` drops pixel buffers after `ephemeral_image_ttl_seconds` and keeps only schema diffs encrypted with ChaCha20-Poly1305. Breaking: `LlmError` has a new `EgressDenied` variant, `ComplianceError` an `Encryption` variant, `PipelineConfig` a `zero_data_egress` field. New dependency: `chacha20poly1305` 0.10.
- Human-in-the-loop flywheel: queued `TriageItem`s now carry the redacted page (`artifact_png`), so reviewers and the archive only see it after optical-code routing and compliance redaction. `ColdArchiveStore::capture_correction` writes the redacted artifact under its hash and appends an immutable `CorrectionTriad`; `Curator::promote_eligible` copies a recurring, validated, de-duplicated correction into the curated examples directory only through a `PromotionPolicy` (`auto_promote = false` by default, so a person approves each run); `CorrectionLineageTracker::record_triad` records triads in the lineage table. Breaking: `TriageItem` has a new public field.
- Optical codes are routed by schema tag: `@decode` passes the payload to the model and blacks out the pixels, `@mask` keeps the region as an image crop (`ExtractionResult::masked_code_regions`) and drops the payload, `@censor` and `@ignore` black out the pixels and pass nothing. Spans inside a code's box are always removed. Untagged codes follow `[compliance] unannotated_qr_code` and `unannotated_1d_barcode` through `PipelineConfig::{qr_code_action, barcode_action}`. New: `pipeline::CodeRouter`, `FieldDirective::Mask`, `DirectiveRegistry::iter`.
- Optional few-shot prompting in `DoculaPipeline`: examples in `[exemplars] pool_directory` (`name.png|jpg|pdf` plus `name.json`) are preprocessed, OCR'd (PDFs rendered by `pdf_oxide`) and shown to the model as instruction, example OCR text, expected JSON, then the new document. With `enabled = false` or no examples the prompt is zero-shot and shorter. `max_injected_exemplars` is capped to 1..=8. New: `PipelineConfig::from_docula_config`, `DoculaPipelineBuilder::with_docula_config`, `DoculaPipeline::{load_exemplar_pool, with_configured_exemplars}`, `FewShotPromptBuilder::examples_section`, `ExemplarPool::{with_max_injected, max_injected, all}`, `MockLlmBackend::{prompts, last_user_prompt}`.

### Security
- Cleared every `cargo audit` advisory: `zip` 8.6 is gone (`candle-core` 0.11.1 and `office_oxide` 0.1.17 use `zip` 9), `docula-ingest` reads office files with `zip` 9, `rustls`, `tokio` and related crates are on patched releases, and Diesel is 2.4 so `libsqlite3-sys` resolves to a fixed release. The repository no longer carries an advisory ignore list.

### Changed
- Documentation no longer describes `oxirs`, `scirs2`, `oxiz` or KitaSan/COOLJAPAN branding as dependencies; docs 00, 01, 02, 04, 06, 07, 09, 10, 11, 12, 18, README and DEV_STATUS match the manifests. Milestone 11 (`oxipix::FrameBuffer`, cancelled) is a superseded note.
- Withdrew `docs/21_SOVEREIGN_PIXMAP_AND_ACCELERATOR_EXTIRPATION.md` and `docs/oxipix/` (DOC-1101..1104 were cancelled).
- `docs/oxipix/` no longer carries the five oxipix design documents; they live in the oxipix repository now and `docs/oxipix/README.md` points to them, to docs.rs and to how docula uses the crate.
- `docula-composer` and `docula-preprocess` depend on the published `oxipix` 0.1 from crates.io instead of a sibling checkout (`../../../oxipix`); CI no longer clones oxipix.
- `docula-rag` builds its `DocumentKnowledgeGraph` on `oxrdf` instead of `oxirs-core`, which pinned vulnerable `oxitls` and `oxrdfxml` versions. SPARQL and persistence remain planned.
- `docula-hitl` uses Diesel 2.4 through a `diesel-cte-ext` whose `sqlite` and `postgres` features no longer pull `diesel-async`.
- CI runs the full `--all-features` test suite on Linux, macOS and Windows; libpq and sqlite3 are installed on the macOS and Windows runners.

### Removed (breaking)
- Removed `oximedia`, `oximedia-core` and `oximedia-cv` (and through them `oxifft` and the `oxiarc*` crates) from `docula-preprocess` and `docula-composer`; the image kernels now come from `oxipix`'s `imgproc` and `mosaic`. `deny.toml` bans the whole family. The filters were renamed: `OxiMediaFilter` is `ContrastFilter`, `OxiMediaClaheFilter` is `ClaheFilter`, `OxiMediaDenoiseFilter` is `DenoiseFilter`, `OxiMediaLensUndistortFilter` is `LensUndistortFilter`, `OxiMediaPerspectiveDewarpFilter` is `PerspectiveDewarpFilter`, `OxiMediaStitcher` is `PageStitcher`, and the module `filter::oximedia` is `filter::enhance`.
- Removed `OxiMediaMotionDeblurFilter`: nothing in the pipeline used it and `oxipix` has no deconvolution.
- Removed the `Cross` and `Ellipse` morphology shapes (`MorphologyShape` is `#[non_exhaustive]` with `Rectangle` only): `oxipix` morphology uses rectangular windows. The unused 32-bit-depth check of `ContrastFilter` was dropped with `oximedia_core::PixelFormat`.
- Behaviour changes that follow from the new kernels: sub-document ids and perceptual hashes (`SubDocumentIdentity`) are different from before, because `oxipix` hashes follow OpenCV's `img_hash`, not `oximedia-cv`'s; `PerspectiveDewarpFilter` now finds and crops a sheet that fills a dark frame, where it used to leave the picture unchanged; `StitchMode::PlanarHomography` stitches the whole panorama with `oxipix::mosaic::stitch_panorama` and reports no pairwise `alignments`.
- Removed `oxirag`, `oxillama` and `oxibonsai` dependencies and backends following their licence change to BUSL-1.1 and repository privatization (2026-11). Use pure-Rust `CandleBackend` (`candle`), `TractBackend` (`tract`), and `embedag_rag::VerifiedRagEngine` (via `EmbedagGraphRetriever`) instead.
