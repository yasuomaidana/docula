# Master Technical Specification: `docula`

## 1. Executive Summary & Core Philosophy

`docula` is an industrial-grade, sovereign, pure-Rust multi-modal document intelligence engine. It transforms heterogeneous raw documents (scanned bills, born-digital PDFs, camera photos of multi-page invoices, utility statements) into strongly typed, validated domain models (such as `InvoiceData`) with **zero foreign C/C++ dynamic linkage (Zero-FFI)**, fail0 + Clippy0 rigor, and local-first execution.

`docula` is built upon sovereign open-source technologies alongside **`diesel-cte-ext`** for recursive common table expressions. Note: `oxirag`, `oxillama` and `oxibonsai` were removed due to the 2026-11 BUSL-1.1 licence change; `embedag_rag::VerifiedRagEngine` replaces `oxirag`, and local inference is planned on `candle` and `tract`.

**Status:** no backend of `docula` runs a model yet (DOC-1201, [Module 22](22_FINANCE_DOCUMENT_EXTRACTION_AND_REAL_INFERENCE.md)). What this document says about local inference is the design, not the present state.

### Fundamental System Architecture: The Two-Step Paradigm

Rather than forcing an end-to-end deep learning or multi-modal Vision-Language Model (VLM) to perform OCR, spatial reasoning, tabular layout understanding, and structured extraction simultaneously—which suffers from high latency, massive hallucination rates, and extreme compute overhead—`docula` enforces a **strict, decoupled two-step architecture**:

```mermaid
flowchart TD
    subgraph Step1["Step 1: Ingestion, Preprocessing & Spatial Layout Reconstruction"]
        InputDoc["Raw Document (PDF / Image / Video / Batch)"]
        Ingest["Ingestion & Routing (lopdf / pdf_oxide)"]
        Preprocess["Pure-Rust Preprocessing & CV (oxipix / tiny-skia / image)"]
        OCR["PP-OCRv6 small on rten"]
        Codes["Pure-Rust Optical Code Extraction: QR & 1D Barcodes (rxing)"]
        SpatialAgg["Spatial Layout Map & Reading-Order Aggregator"]
        Crops["Document Screenshots & Region Cropping Engine (oxipix)"]
        Stitch["Multi-Image Keypoint Stitching & Seam Blending (oxipix)"]
        
        InputDoc --> Ingest
        Ingest -->|Born-Digital PDF| SpatialAgg
        Ingest -->|Scanned / Image| Preprocess --> OCR --> SpatialAgg
        Preprocess --> Stitch --> OCR
        Preprocess --> Codes --> SpatialAgg
        Preprocess --> Crops
    end

    subgraph Step2["Step 2: Schema-Driven Structured Extraction & Constrained Decoding"]
        TargetSchema["Target Rust Type #[derive(JsonSchema, Deserialize)]"]
        SchemaCompiler["JSON Schema to DFA Compiler (schemars / typedlm)"]
        LogitsMask["Autoregressive Logits Masking Processor"]
        LocalLLM["Sovereign LLM Engine: candle / tract"]
        RAG4Layer["Verified RAG Engine: embedag_rag::VerifiedRagEngine"]
        DieselCTE["Recursive Document AST & Lineage Trees (diesel-cte-ext)"]
        Deser["Serde Deserialization into Strong Rust Type"]
        SelfRepair["Self-Repair Feedback Loop (DocuValidate Trait)"]
        
        SpatialAgg --> RAG4Layer
        RAG4Layer --> LocalLLM
        SpatialAgg --> LocalLLM
        TargetSchema --> SchemaCompiler --> LogitsMask --> LocalLLM
        LocalLLM --> Deser --> SelfRepair
        SelfRepair --> DieselCTE
    end

    Crops --> Out["Extracted Struct + Visual Crop Artifacts (Signatures, Stamps)"]
    SelfRepair --> Out
    DieselCTE --> Out
```

1. **Step 1: Deterministic Spatial Reconstruction & Visual Extraction**
   - Ingests raw multi-modal inputs without external C/C++ libraries.
   - Deconstructs born-digital PDFs or rasterizes scanned documents via pure-Rust engines (`pdf_oxide`, `tiny-skia`).
   - Normalizes images using **`oxipix`** (pure-Rust OpenCV and FFmpeg alternative): Hough deskewing, Otsu/Bradley-Roth adaptive binarization, morphological filtering, and SIMD resizing.
   - Multi-photo camera captures are seamlessly stitched using `oxipix` pure-Rust ORB features and a block-by-block comparison of the pictures.
   - Detects and recognizes text tokens in Latin and CJK scripts using PP-OCRv6 small on `rten`.
   - Slices full-page screenshots and spatial region-of-interest (ROI) image crops (`ImageCrop` for signatures, seals, logos, stamps) via `oxipix`.
   - Scans 1D and 2D optical barcodes/QR codes (`rxing`).
   - Clusters reading order into a unified 2D-aligned `SpatialLayoutMap` using the in-tree spatial clustering in `docula-ocr`.

2. **Step 2: Schema-Driven Structured Extraction**
   - Ingests the spatial layout representation and the user-specified Rust struct.
   - For complex, multi-page document bundles (10–100+ pages), activates **`embedag_rag::VerifiedRagEngine`** via `EmbedagGraphRetriever` featuring cited and verified retrieval, and an in-memory RDF knowledge graph on `oxrdf` (GraphRAG).
   - Ingests entities into a Document Knowledge Graph (DocKG) as `oxrdf` RDF triples (SPARQL querying and persistence are planned).
   - Manages hierarchical document structures, reading order trees, and active learning audit DAGs through recursive Common Table Expressions powered by **`diesel-cte-ext`**.
   - Dynamically compiles a strict JSON schema via `schemars`.
   - Planned (DOC-1201): runs local sovereign LLM inference with grammar-based constrained decoding (DFA logits masking) powered by **`candle`** and **`tract`**.
   - Deserializes into the user's Rust type via `serde`.
   - Executes validation and optional self-repair loops for domain constraints.

---

## 2. Open Source Stack & Diesel CTE Foundation

`docula` standardizes on permissive open-source software and `diesel-cte-ext` ([github.com/leynos/diesel-cte-ext](https://github.com/leynos/diesel-cte-ext)):

| Component / Crate | Upstream Repository | Architectural Role in `docula` | Zero-FFI Guarantee |
|:---|:---|:---|:---|
| **`oxipix`** | [`oxipix`](https://github.com/yasuomaidana/oxipix) (git, after 0.2.1) | Current image preprocessing backend (deskew, binarization, lens correction, stitching, region cropping). | 100% Pure Rust |
| **`candle`** | [`huggingface/candle`](https://github.com/huggingface/candle) | Pure-Rust Hugging Face tensor and LLM inference engine. | 100% Pure Rust |
| **`tract`** | [`sonos/tract`](https://github.com/sonos/tract) | Pure-Rust neural runtime engine. | 100% Pure Rust |
| **`embedag_rag`** | [`embedag`](https://github.com/yasuomaidana/embedag) | Pure-Rust verified retrieval engine. | 100% Pure Rust |
| **`oxrdf`** | [`oxigraph/oxrdf`](https://github.com/oxigraph/oxigraph/tree/main/lib/oxrdf) | RDF data model used by the in-memory Document Knowledge Graph. | 100% Pure Rust |
| **`oxixml`** | [`cool-japan/oxixml`](https://github.com/cool-japan/oxixml) | Pure-Rust XML / XSD / Schematron / JSON-LD / SVG library for validating structured e-invoicing standards (Factur-X, ZUGFeRD, UBL 2.1). | 100% Pure Rust (`fail0 + Clippy0`) |
| **`diesel-cte-ext`** | [`leynos/diesel-cte-ext`](https://github.com/leynos/diesel-cte-ext) | Recursive Common Table Expressions (CTEs) for Diesel (`RecursiveCTEExt`, `RecursiveParts`, `with_recursive`). Drives hierarchical document ASTs and HITL correction lineage DAGs. | 100% Pure Rust (`PostgreSQL`, `SQLite`, `diesel_async`) |

---

## 3. Specification Index

The technical specification is organized into the following single-responsibility documents:

| Document | Focus & Component | Primary Crates & Technologies |
|:---|:---|:---|
| **[01. Development Plan & Roadmap](01_DEVELOPMENT_PLAN.md)** | Phased monorepo roadmap, single-responsibility tickets, acceptance criteria & test scenarios | Engineering execution roadmap |
| **[02. Design Patterns & Architecture](02_DESIGN_PATTERNS_AND_ARCHITECTURE.md)** | Rust design patterns evaluation, crate topology, consumer integration & justification | docula monorepo design, diesel-cte-ext |
| **[03. Ingestion and Intelligent Routing](03_INGESTION_AND_ROUTING.md)** | PDF parsing, text-vs-image routing, multi-file and multi-page batch handling | pdf_oxide, lopdf, image, rayon |
| **[04. Rasterization and Preprocessing](04_RASTERIZATION_AND_PREPROCESSING.md)** | Pure-Rust PDF rendering (tiny-skia), image normalization, deskew, binarization, resizing | oxipix, pdf_oxide, image, tiny-skia |
| **[05. OCR and Spatial Text Extraction](05_OCR_AND_SPATIAL_EXTRACTION.md)** | Text detection & recognition, spatial mapping, line items without a model | rten, PP-OCRv6 small |
| **[06. LLM and Local/Embedded Backends](06_LLM_AND_LOCAL_EMBEDDED_BACKENDS.md)** | Modular LLM backend design, Cargo feature flags, local-first inference (`candle`, `tract`) | candle, tract, rig-core |
| **[07. Structured Extraction and Constrained Decoding](07_STRUCTURED_EXTRACTION_AND_CONSTRAINED_DECODING.md)** | Compile-time schema extraction, logits processors, DFA token masking, self-repair loops | schemars, typedlm, serde, serde_json |
| **[08. End-to-End Invoice Example](08_INVOICE_AND_GENERIC_SCHEMA_EXAMPLE.md)** | Complete Rust code walkthrough using InvoiceData, custom schemas, and multi-image processing | End-to-end integration and API consumption |
| **[09. Benchmark & Crate Comparison](09_BENCHMARK_AND_COMPARISON.md)** | Deep-dive crate review, zero-FFI audit, latency profiles, and comparison vs. Python/C++ stacks | oxipix, candle, tract, embedag_rag, oxrdf, diesel-cte-ext |
| **[10. Image Stitching & Overlap Deduplication](10_IMAGE_STITCHING_AND_DEDUPLICATION.md)** | Pure-Rust visual keypoint stitching (FAST/RANSAC) and fuzzy spatial text overlap reconciliation | oxipix, imageproc, strsim, rayon |
| **[11. RAG & Large Document Retrieval](11_RAG_AND_LARGE_DOCUMENT_RETRIEVAL.md)** | Verified RAG (`embedag_rag::VerifiedRagEngine`) and Document Knowledge Graphs | embedag-rag, oxrdf, candle-core, hnsw_rs |
| **[12. Few-Shot & Exemplar Management](12_FEW_SHOT_AND_EXEMPLAR_MANAGEMENT.md)** | Dual-stage exemplar retrieval, recursive template lineage trees via diesel-cte-ext | docula-exemplar, diesel-cte-ext, hnsw_rs |
| **[13. Human-in-the-Loop & Active Learning](13_HUMAN_IN_THE_LOOP_AND_ACTIVE_LEARNING.md)** | Triage gates, immutable correction triad capture, recursive version DAGs via diesel-cte-ext | docula-hitl, diesel-cte-ext, testcontainers |
| **[14. Edge Compliance & Non-Storing Directives](14_COMPLIANCE_AND_NON_STORING.md)** | Struct-level doc annotations (/// @censor, @ignore, @non-storing), PII regex redaction, NonStored smart pointer | docula-compliance, zeroize, regex |
| **[15. Consumer Configuration & TOML Strategy](15_CONSUMER_CONFIGURATION_AND_TOML.md)** | In-memory safe defaults, DoculaConfig builder, custom TOML paths, embedded app configuration | docula-core, toml, serde |
| **[16. Multi-Lingual OCR & Language Asset Management](16_MULTI_LINGUAL_OCR_AND_ASSET_MANAGEMENT.md)** | 50+ script handling, ocr-latin vs ocr-multilingual feature gating, mmap2 zero-copy memory mapping | docula-ocr, rusto-rs, ocrs, memmap2 |
| **[17. Pure-Rust Optical Code Extraction](17_OPTICAL_CODE_EXTRACTION.md)** | Zero-FFI QR & 1D barcode detection (rxing), financial QR standards (EPC, Swiss QR), /// @decode directive | docula-vision-codes, rxing, image |
| **[18. Document Screenshots & Region Cropping](18_DOCUMENT_SCREENSHOTS_AND_REGION_CROPPING.md)** | Full-page raster captures, BoundingBox ROI cropping (ImageCrop), sub-image slicing with oxipix | docula-preprocess, oxipix, tiny-skia |
| **[19. Ofimatic & Office Suite Ingestion](19_OFIMATIC_OFFICE_SUITE_INGESTION.md)** | Pure-Rust office document ingestion (.xlsx, .docx, .pptx, .ods, .odt, .csv, .tsv) | docula-ingest, zip, quick-xml, csv |
| **[20. Pipeline Ergonomics & Document Identifier Inference](20_ERGONOMIC_EXTRACTION_AND_ID_INFERENCE.md)** | Dual ingestion workflows, deterministic document ID inference | docula-core, docula |

---

## 4. Cargo Feature Matrix

The crate architecture is fully configurable via Cargo feature flags.

```toml
[features]
default = ["local-embedded", "ocr-multilingual"]

# Sovereign LLM Engines
local-embedded   = []                                 # Local inference
local-candle     = ["dep:candle-core", "dep:candle-transformers"] # Hugging Face pure-Rust engine
local-onnx       = ["dep:tract-core", "dep:tract-onnx"] # Pure-Rust ONNX execution

# Computer Vision & Preprocessing
cv-oxipix      = ["dep:oxipix"]                   # Pure-Rust OpenCV/FFmpeg vision filters & stitching

# Optional Advanced Vision (Milestone 7)
vision-codes     = ["dep:docula-vision-codes"]        # Pure-Rust QR and 1D barcode scanning (rxing)
vision-crops     = ["dep:oxipix", "image/png"]      # Full-page screenshots & sub-image ROI cropping

# Optional Retrieval, Knowledge Graphs & Active Learning
rag              = ["dep:docula-rag", "dep:oxrdf"]    # Verified RAG & Document Knowledge Graph
exemplars        = ["dep:docula-exemplar", "dep:diesel-cte-ext"] # Few-shot exemplar retrieval & template DAGs
hitl             = ["dep:docula-hitl", "dep:diesel-cte-ext"]     # Active learning triage & recursive lineage trees

# Cloud & Gateway Fallbacks (Optional)
remote-openai    = ["rig-core/openai"]
remote-ollama    = ["rig-core/ollama"]

# OCR Engines
native-ocr       = ["docula-ocr/native-ocr"]          # PP-OCRv6 small on rten (what is free of C and C++: docs/05 section 2)
```

---

## 5. Architectural Guarantees

1. **Pure Rust Sovereignty (Zero-FFI):** No C/C++ compilation steps, no `libtesseract`, `libleptonica`, `libpoppler`, `libzbar`, `opencv`, or `llama.cpp` dynamic linking. Built on pure-Rust ecosystems (`fail0 + Clippy0` enforced).
2. **Memory Safety & Parallelism:** Concurrency via `rayon` and `tokio`, avoiding unsafe foreign pointer manipulations.
3. **Deterministic Type Safety & Compliance:** Output is mathematically guaranteed to deserialize into the target Rust structure with deterministic PII sanitization.
4. **Visual & Region Extraction Fidelity:** Native zero-copy sub-image views and full-page raster snapshots via `oxipix` with strict compliance precedence over censored pixels.
5. **Recursive Relational Integrity:** Hierarchical document ASTs and active learning correction lineage graphs are queried deterministically using recursive Common Table Expressions via `diesel-cte-ext`.
6. **Mandatory Containerized Persistence Verification:** All persistent storage layers (cold archives, databases, vector indices, external storage engines) are verified with real throwaway containers using [Testcontainers for Rust](https://rust.testcontainers.org). Mocking persistence in integration tests without real containerized verification is strictly prohibited.

---

## 6. Testing & Quality Verification Stack

Docula enforces deterministic testing standards across all architectural components:
- **Unit & Property Testing**: Pure-Rust unit tests and proptest invariants in `#[cfg(test)]`.
- **Formatting & Static Analysis**: Zero Clippy warnings (`-D warnings`) and standard formatting (`cargo fmt --check`).
- **Complexity Guardrails**: Cyclomatic complexity $\le 15$ and cognitive complexity $\le 20$ via `rust-code-analysis-cli`.
- **Persistent Layer Testing Mandate ([Testcontainers](https://rust.testcontainers.org))**: All persistence layers, storage engines, database adapters, and cold archival tiers (e.g. `docula-hitl` correction repositories, vector persistence) **MUST** use [Testcontainers for Rust](https://rust.testcontainers.org) (`testcontainers`) for integration testing. Real container lifecycle management guarantees isolation, eliminates mock drift, and is strictly validated in CI.
