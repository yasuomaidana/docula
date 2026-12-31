# docula

Sovereign document intelligence in Rust: turn PDFs, scans, photos and office files into strongly typed, validated Rust structs.

You describe the data you want as a Rust type (`#[derive(JsonSchema, Deserialize)]`). `docula` reads the document, reconstructs its layout, and has the model you supply fill in only what that schema allows; `docula` has no model backend of its own yet. Nothing links against `tesseract`, `poppler`, `opencv`, `zbar` or `mupdf`. It is not free of C altogether: the correction history uses SQLite and libpq through `diesel` ([docs/05](docs/05_OCR_AND_SPATIAL_EXTRACTION.md) section 2).

Version 0.1.0-beta.1, a beta: the API can still change, and there are [known limits](#known-limits-of-this-beta). It needs Rust 1.94 or newer. The pipeline, schema DFA, validation, routing, rasterization and domain schemas are real, and so is OCR with the feature `native-ocr`; the LLM inference stage is still a scaffold (see [Implemented vs planned](#implemented-vs-planned)). See [DEV_STATUS.md](DEV_STATUS.md) and [CHANGELOG.md](CHANGELOG.md) for exactly what is and is not implemented.

## How it works

```mermaid
flowchart LR
    Doc["PDF / image / office file"] --> S1
    subgraph S1["Step 1: read the page"]
        direction TB
        Route["ingest: route born-digital vs scanned"] --> Raster["preprocess: rasterize and clean"]
        Raster --> OCR["ocr: PP-OCRv6 detect + recognise"]
        Raster --> Codes["vision-codes: QR and barcodes"]
        OCR --> Layout["spatial layout map"]
        Codes --> Layout
    end
    S1 --> S2
    subgraph S2["Step 2: extract the data"]
        direction TB
        Schema["schema: JSON Schema to DFA"] --> LLM["llm: your LlmBackend (candle / tract planned)"]
        RAG["rag: retrieve relevant chunks"] --> LLM
        LLM --> Valid["serde + DocuValidate"]
    end
    S2 --> Out["typed Rust value"]
```

1. **Read.** Route and rasterize the document, run neural OCR and optical-code detection, and build a spatial layout map. Compliance tags (`@censor`, `@ignore`, `@non-storing`) are applied here.
2. **Extract.** Compile your type's JSON Schema into a DFA, mask the LLM's logits so it can only emit valid JSON for that schema, deserialize with Serde, then check business rules with `DocuValidate` (for example, line items must sum to the invoice total).

The full design is in [docs/00_MASTER_SPECIFICATION.md](docs/00_MASTER_SPECIFICATION.md).

## Crates

| Crate | Layer | Responsibility |
|---|---|---|
| [`docula`](.) | Facade | Re-exports every crate below and provides `DoculaPipeline` / `DoculaPipelineBuilder` |
| [`docula-core`](crates/docula-core/README.md) | Kernel | Normalized geometry, `DocumentSource`, `DoculaConfig` (TOML + env layering), `NonStored<T>`, `ImageCrop` |
| [`docula-ingest`](crates/docula-ingest/README.md) | Step 1 | PDF object-tree inspection, font `ToUnicode` checks, born-digital vs scanned routing |
| [`docula-preprocess`](crates/docula-preprocess/README.md) | Step 1 | `tiny-skia` PDF rasterization, office-suite rasterization, deskew/binarize filters, stitching |
| [`docula-composer`](crates/docula-composer/README.md) | Step 1 | Multi-shot document reconstruction and single-shot multi-document segmentation |
| [`docula-ocr`](crates/docula-ocr/README.md) | Step 1 | `OcrEngine` trait, native OCR (`native-ocr`: PP-OCRv6 small on `rten`), language assets, reading-order clustering |
| [`docula-vision-codes`](crates/docula-vision-codes/README.md) | Step 1 | QR / 1D barcode detection (`rxing`) and SEPA, Swiss QR and CFDI payload parsing |
| [`docula-compliance`](crates/docula-compliance/README.md) | Cross-cutting | Action tags, spatial pixel blackout, deterministic PII sanitization |
| [`docula-schema`](crates/docula-schema/README.md) | Step 2 | JSON Schema to DFA compiler, logits masking, the `DocuValidate` trait |
| [`docula-llm`](crates/docula-llm/README.md) | Step 2 | `LlmBackend` trait for your own model; `CandleBackend`, `TractBackend` and `RemoteLlmBackend` are scaffolds that return an error |
| [`docula-rag`](crates/docula-rag/README.md) | Step 2 | Table-aware chunking, hybrid BM25 + dense retrieval, `EmbedagGraphRetriever` |
| [`docula-exemplar`](crates/docula-exemplar/README.md) | Step 2 | Few-shot exemplar pool and layout-fingerprint retrieval |
| [`docula-hitl`](crates/docula-hitl/README.md) | Feedback | Human-in-the-loop triage, correction triads, promotion policies, lineage tracking |
| [`docula-domains`](crates/docula-domains/README.md) | Verticals | Invoice, receipt, bank statement and bill-of-lading schemas, validation rules and `docula_*!` macros |
| [`docula-cli`](crates/docula-cli/README.md) | Binary | `docula extract`, `inspect` and `codes` commands |

## Quick start

docula links against **libpq** and **SQLite**, also when you do not use the correction history. Install their development files first:

| System | Command |
|---|---|
| Debian, Ubuntu | `sudo apt install libpq-dev libsqlite3-dev` |
| macOS | `brew install libpq`, then set `PQ_LIB_DIR="$(brew --prefix libpq)/lib"` |
| Windows | `vcpkg install libpq:x64-windows sqlite3:x64-windows`, then set `VCPKG_ROOT` and `VCPKGRS_DYNAMIC=1`, and add `installed\x64-windows\bin` of vcpkg to `PATH` |

```toml
[dependencies]
docula = { version = "0.1.0-beta.1", features = ["native-ocr"] }
schemars = "1.0"
serde = { version = "1.0", features = ["derive"] }
tokio = { version = "1.43", features = ["rt-multi-thread", "macros"] }
```

```rust,ignore
use docula::ocr::{ModelStore, NativeOcrEngine};
use docula::schema::{DocuValidate, ValidationError};
use docula::{DoculaPipeline, DocumentSource};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
struct Receipt {
    merchant: String,
    total: f64,
}

impl DocuValidate for Receipt {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        if self.total < 0.0 {
            return Err(vec![ValidationError::new("total", "Total cannot be negative")]);
        }
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Reads pictures and scans. The models come from `docula ocr-models download`, see "Command line" below.
    let ocr = NativeOcrEngine::load(&ModelStore::default_dir()?)?;
    // docula has no backend with real inference yet: `MyBackend` is your own `LlmBackend`.
    // Without one, `process` returns the error `LlmError::NotConfigured`.
    let pipeline = DoculaPipeline::builder()
        .with_ocr_engine(Arc::new(ocr))
        .with_llm_backend(Arc::new(MyBackend::new()))
        .build();
    let source = DocumentSource::from_image_path("receipt.png");

    let result = pipeline.process::<Receipt>(&source).await?;
    println!("{:?} (confidence {:.2})", result.data, result.confidence);
    Ok(())
}
```

The pipeline reads the **first page** (or slide, or sheet) of a document only. `result.routed_to_triage` is true, with the reasons in `result.triage_reasons`, when a person should check the result: text read with doubt, no text at all, or pages that were not read. Details: [docs/13](docs/13_HUMAN_IN_THE_LOOP_AND_ACTIVE_LEARNING.md) section 3.1.

Extraction needs a model; reading does not. Without a backend you can still render, stitch and split documents, read text and optical codes, and take the items of a receipt with `docula::domains::parse_receipt`.

Tests can use `docula::llm::MockLlmBackend::with_canned_response(json)`, which answers with the given text and reads nothing. It needs the feature `mock` of `docula-llm`: add that crate with `features = ["mock"]` to your `[dev-dependencies]`, from the same source as `docula`. See [`tests/ergonomic_pipeline_tests.rs`](tests/ergonomic_pipeline_tests.rs).

### Command line

```bash
cargo install docula-cli --version 0.1.0-beta.1 --locked

docula ocr-models download            # the OCR models, 31 MB, once; uses `curl`
docula inspect --input invoice.pdf    # born-digital or scanned?
docula codes   --input invoice.png    # QR codes and barcodes
docula extract --input invoice.pdf    # an error for now: the CLI has no LLM backend yet (DOC-1201)
```

In a clone, `cargo run -p docula-cli --` takes the place of `docula`.

### Ready-made domains

`docula-domains` ships `InvoiceData`, `ReceiptData`, `BankStatementData` and `BillOfLadingData` with arithmetic validation, plus macros (`docula_invoice!`, `docula_receipt!`, `docula_bank_statement!`, `docula_bill_of_lading!`) to extend them with your own fields. Worked examples are in [docs/08_INVOICE_AND_GENERIC_SCHEMA_EXAMPLE.md](docs/08_INVOICE_AND_GENERIC_SCHEMA_EXAMPLE.md) and [docs/23_LINE_ITEM_SCHEMAS_AND_EXTRACT_ONLY_PROFILE.md](docs/23_LINE_ITEM_SCHEMAS_AND_EXTRACT_ONLY_PROFILE.md).

## Configuration

Every setting has an in-memory default. Override them with a TOML file, a string, or environment variables; unknown keys are rejected so typos fail fast. Start from the commented template [`Docula.toml`](Docula.toml) and load it with `DoculaConfig::from_file`. Details: [docs/15_CONSUMER_CONFIGURATION_AND_TOML.md](docs/15_CONSUMER_CONFIGURATION_AND_TOML.md).

## Implemented vs planned

| Capability | Status | Notes |
|---|---|---|
| Core geometry, config loader, `NonStored<T>` | **Implemented** | `docula-core` |
| PDF routing, `tiny-skia` rasterization, filters, stitching | **Implemented** | Pure Rust; acceleration optional via `oxipix` |
| Office suite ingestion (`.xlsx`, `.csv`, `.docx`, `.pptx`, `.odt`, `.ods`, `.odp`, `.rtf`, `.txt`) | **Implemented** | [docs/19](docs/19_OFIMATIC_OFFICE_SUITE_INGESTION.md) |
| OCR detection, recognition and language assets | **Implemented** for Latin script | Feature `native-ocr`: PP-OCRv6 small on `rten`; run `docula ocr-models download` once. The engine alone (`docula-ocr --no-default-features --features native-ocr`) has no C or C++ in its dependency tree; the `docula` crate has ([docs/05](docs/05_OCR_AND_SPATIAL_EXTRACTION.md) section 2). Accuracy and limits: [docs/05](docs/05_OCR_AND_SPATIAL_EXTRACTION.md). Per-script models ([docs/16](docs/16_MULTI_LINGUAL_OCR_AND_ASSET_MANAGEMENT.md)) are planned |
| Receipt line items without a model | **Implemented** | `docula_domains::parse_receipt`, fixed-point amounts, unknown rows returned |
| Optical codes (QR, 1D, SEPA, Swiss QR, CFDI) | **Implemented** | `rxing` |
| Schema DFA, logits masking, `DocuValidate` | **Implemented** | `docula-schema` |
| LLM backends | **Scaffolded** | No backend runs a model yet: `CandleBackend`, `TractBackend` and `RemoteLlmBackend` return `LlmError::NotImplemented`, and a pipeline without a backend returns `LlmError::NotConfigured`. Supply your own `LlmBackend`; real inference is DOC-1201 in [docs/22](docs/22_FINANCE_DOCUMENT_EXTRACTION_AND_REAL_INFERENCE.md). `oxillama`, `oxibonsai` removed |
| Hybrid RAG and knowledge graph | **Implemented** | `embedag_rag::VerifiedRagEngine` replaces the removed `oxirag` |
| Few-shot exemplars, HITL, lineage | **Implemented** | `docula-exemplar`, `docula-hitl` |
| Domain verticals (invoice, receipt, bank, logistics) | **Implemented** | `docula-domains` |
| Multi-shot reconstruction, multi-document segmentation | **Implemented** | `docula-composer` |
| Sovereign pixmap (zero `image` crate) | **Superseded** | Real `image` + `rxing` are used; DOC-1101..1104 were cancelled, see [DEV_STATUS.md](DEV_STATUS.md) |
| Measured coverage floor in CI | **In progress** | DOCULA-45; 77% line coverage today |
| Whole-repo clone and `rstest` gate cleanup | **Planned** | Pre-existing debt, tracked separately |

The `oxirag`, `oxillama` and `oxibonsai` dependencies were removed after their 2026-11 relicense to BUSL-1.1 (DOCULA-46); see the [CHANGELOG](CHANGELOG.md).

## Known limits of this beta

These cases can lose or mix text without a warning. Have a person check the result where they matter:

- **PDF pages with digital text:** text inside a picture on such a page, and text drawn as shapes instead of letters, is not read, and the result does not say so.
- **Neighbouring columns of a digital PDF** that nearly touch can be joined: "2" and "100.00" become "2100.00".
- **Several photos of one document:** the stitch modes `Auto`, `VerticalStrip` and `HorizontalStrip` join pictures even when they do not belong together, and `Auto` can join along the wrong side. `PlanarHomography` refuses most wrong pairs, but not all ([docs/10](docs/10_IMAGE_STITCHING_AND_DEDUPLICATION.md)).
- **Several documents in one photo** can come out as one document when the table is light or patterned.
- **OCR** can miss faint print, or read a wrong character with high confidence.
- **Office files:** cells of `.xlsx` have the stored value without its format: a date is a number of days, 16 % is 0.16, and currency signs and leading zeros of the format are missing. Raised digits stand directly beside the others (12 and a raised 50 are 1250), and text that is struck out or hidden is read like the rest. `.csv` files must have commas between the fields; with semicolons, `100,50` is cut in two. Numbers of lists and texts of `.odp` master pages are not read. Headers, footers, notes, comments and pictures are not read either, but they send the document to review, so most Word files with a logo or a page number in the footer need a person ([docs/19](docs/19_OFIMATIC_OFFICE_SUITE_INGESTION.md) section 3.4).
- **Office files from strangers:** limit the memory of the process, because a small file can unpack to a very large one.

## Documentation

Start with the [Master Architecture Specification](docs/00_MASTER_SPECIFICATION.md), then follow your interest.

**Design and planning**
- [01. Development Plan & Engineering Roadmap](docs/01_DEVELOPMENT_PLAN.md)
- [02. Design Patterns & Architecture Blueprint](docs/02_DESIGN_PATTERNS_AND_ARCHITECTURE.md)
- [09. Benchmark & Crate Comparison](docs/09_BENCHMARK_AND_COMPARISON.md)

**Step 1: reading the page**
- [03. Ingestion & Intelligent Routing](docs/03_INGESTION_AND_ROUTING.md)
- [04. Rasterization & Preprocessing](docs/04_RASTERIZATION_AND_PREPROCESSING.md)
- [05. OCR & Spatial Extraction](docs/05_OCR_AND_SPATIAL_EXTRACTION.md)
- [10. Image Stitching & Overlap Deduplication](docs/10_IMAGE_STITCHING_AND_DEDUPLICATION.md)
- [16. Multi-Lingual OCR & Language Asset Management](docs/16_MULTI_LINGUAL_OCR_AND_ASSET_MANAGEMENT.md)
- [17. Pure-Rust Optical Code Extraction](docs/17_OPTICAL_CODE_EXTRACTION.md)
- [18. Document Screenshots & Region Cropping](docs/18_DOCUMENT_SCREENSHOTS_AND_REGION_CROPPING.md)
- [19. Ofimatic & Office Suite Ingestion](docs/19_OFIMATIC_OFFICE_SUITE_INGESTION.md)

**Step 2: structured extraction**
- [06. LLM & Local/Embedded Backends](docs/06_LLM_AND_LOCAL_EMBEDDED_BACKENDS.md)
- [07. Structured Extraction & Constrained Decoding](docs/07_STRUCTURED_EXTRACTION_AND_CONSTRAINED_DECODING.md)
- [08. End-to-End Invoice & Generic Schema Examples](docs/08_INVOICE_AND_GENERIC_SCHEMA_EXAMPLE.md)
- [11. RAG & Large Document Retrieval](docs/11_RAG_AND_LARGE_DOCUMENT_RETRIEVAL.md)
- [12. Few-Shot & Exemplar Management](docs/12_FEW_SHOT_AND_EXEMPLAR_MANAGEMENT.md)
- [20. Pipeline Ergonomics & Document Identifier Inference](docs/20_ERGONOMIC_EXTRACTION_AND_ID_INFERENCE.md)
- [22. Finance Document Extraction & Real Inference](docs/22_FINANCE_DOCUMENT_EXTRACTION_AND_REAL_INFERENCE.md)
- [23. Line-Item Schemas & Extract-Only Profile](docs/23_LINE_ITEM_SCHEMAS_AND_EXTRACT_ONLY_PROFILE.md)

**Operations**
- [13. Human-in-the-Loop & Active Learning](docs/13_HUMAN_IN_THE_LOOP_AND_ACTIVE_LEARNING.md)
- [14. Edge Compliance & Non-Storing Directives](docs/14_COMPLIANCE_AND_NON_STORING.md)
- [15. Consumer Configuration & TOML Strategy](docs/15_CONSUMER_CONFIGURATION_AND_TOML.md)

**Related:** the [`oxipix` documentation](https://docs.rs/oxipix), [AGENTS.md](AGENTS.md) for contributor agents, and [DEV_STATUS.md](DEV_STATUS.md) for milestone status.

## Build and verify

```bash
cargo build --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

The PostgreSQL test runs by default only on Linux. On macOS or Windows with Docker, run it too:

```bash
cargo test -p docula-hitl --test lineage_postgres_tests -- --ignored
```

CI (`.github/workflows/ci.yml`) runs formatting, clippy, complexity metrics, the 500-line and zero-duplication hygiene gate, a security audit with no ignored advisories, and the full test suite on Linux, macOS and Windows (stable and beta). The `quality gates` workflow (`.github/workflows/quality.yml`) runs `loom-gate` against the limits in [`.github/dendrite/directives.toml`](.github/dendrite/directives.toml): line count, clones, complexity, structure, `rstest` usage and coverage.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
