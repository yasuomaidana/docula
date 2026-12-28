mod ocr;

use clap::{Parser, Subcommand};
use docula::ingest::DocumentRouter;
use docula::llm::LlmError;
use docula::ocr::ModelStore;
use docula::pipeline::{DoculaPipelineError, PipelineConfig};
use docula::schema::{DocuValidate, ValidationError};
use docula::vision_codes::OpticalCodeDetector;
use docula::{DoculaConfig, DoculaPipeline, DocumentSource};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(name = "docula")]
#[command(about = "Sovereign pure-Rust document intelligence CLI", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Extracts structured entities from the first page of a document (needs an LLM backend; none is included yet)
    ///
    /// This command line has no LLM backend yet (DOC-1201), so after reading the page it ends with an error that
    /// says how to go on. Nothing is printed on stdout then.
    ///
    /// Only the first page (sheet, slide) is read. The result is JSON on stdout. When a person should check it,
    /// because pages were not read or text was read with doubt, the reasons are on stderr and in the JSON
    /// (`routed_to_triage`, `triage_reasons`); the exit code is still 0.
    Extract {
        /// Path to the input PDF or image document
        #[arg(short, long)]
        input: PathBuf,

        /// Configuration file (TOML); the other options win over it
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,

        /// Resolution in DPI for rasterization (default: `[ocr] dpi` of --config, or 150 without one)
        #[arg(long)]
        dpi: Option<u32>,

        /// Disables compliance redaction
        #[arg(long)]
        no_redaction: bool,

        /// Disables optical code scanning
        #[arg(long)]
        no_codes: bool,

        /// Directory of the OCR models used for scanned pages (default: see `ocr-models --help`)
        #[arg(long)]
        ocr_models: Option<PathBuf>,
    },

    /// Installs or checks the OCR models
    OcrModels(ocr::ModelsArgs),

    /// Inspects PDF object trees and routing heuristics (born-digital vs scanned)
    Inspect {
        /// Path to the PDF document
        #[arg(short, long)]
        input: PathBuf,
    },

    /// Scans document for 1D/2D barcodes, QR codes, and financial metadata
    Codes {
        /// Path to the document
        #[arg(short, long)]
        input: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct GenericDocumentOutput {
    summary: String,
    fields: std::collections::HashMap<String, String>,
}

impl DocuValidate for GenericDocumentOutput {
    fn validate_integrity(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Commands::Extract {
            input,
            config,
            dpi,
            no_redaction,
            no_codes,
            ocr_models,
        } => {
            let file = config.map(DoculaConfig::from_file).transpose()?;
            let base = file
                .as_ref()
                .map_or_else(PipelineConfig::default, PipelineConfig::from_docula_config);
            let config = PipelineConfig {
                dpi: dpi.unwrap_or(base.dpi),
                enable_redaction: !no_redaction,
                enable_vision_codes: !no_codes,
                ..base
            };
            let models = ocr::store(ocr_models, &file.unwrap_or_default())?;
            handle_extract(input, config, models).await
        }
        Commands::OcrModels(args) => ocr::handle_models(args),
        Commands::Inspect { input } => handle_inspect(input),
        Commands::Codes { input } => handle_codes(input),
    }
}

async fn handle_extract(
    input: PathBuf,
    config: PipelineConfig,
    models: ModelStore,
) -> Result<(), Box<dyn std::error::Error>> {
    if !input.exists() {
        return Err(format!("Input file not found: {}", input.display()).into());
    }

    let engine = ocr::LazyOcrEngine::new(models);
    let pipeline = DoculaPipeline::builder()
        .with_config(config)
        .with_ocr_engine(Arc::new(engine))
        .build()
        .with_configured_exemplars()?;
    for doubt in pipeline.exemplar_doubts() {
        eprintln!("Warning: {doubt}");
    }
    let source = DocumentSource::from(input);
    let result = pipeline
        .process::<GenericDocumentOutput>(&source)
        .await
        .map_err(explain)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    eprint!("{}", review_notice(&result.triage_reasons));
    Ok(())
}

/// The error for the user of the command line, who cannot pass a backend as the error of the library says.
fn explain(error: DoculaPipelineError) -> Box<dyn std::error::Error> {
    match error {
        DoculaPipelineError::Llm(LlmError::NotConfigured) => NO_BACKEND.into(),
        other => other.into(),
    }
}

const NO_BACKEND: &str =
    "`docula extract` needs an LLM backend, and this command line has none yet (DOC-1201). \
Nothing was extracted.
To go on:
- In Rust, implement `docula::llm::LlmBackend` for your model and pass it with \
`DoculaPipeline::builder().with_llm_backend(..)`.
- For the items and totals of a receipt without a model, use `docula::domains::parse_receipt`.
- `docula inspect` and `docula codes` work without a backend.";

/// What stderr says about a result that a person should check; empty when there is no reason.
fn review_notice(reasons: &[String]) -> String {
    if reasons.is_empty() {
        return String::new();
    }
    let lines: String = reasons.iter().map(|r| format!("- {r}\n")).collect();
    format!("This document needs review by a person:\n{lines}")
}

fn handle_inspect(input: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    if !input.exists() {
        return Err(format!("Input file not found: {}", input.display()).into());
    }

    let router = DocumentRouter::new();
    let source = DocumentSource::from(input);
    let report = router.route_source(&source)?;

    println!("Document Ingestion Routing Report:");
    println!("- Total Pages: {}", report.total_pages);
    println!("- Scanned Pages Count: {}", report.needs_ocr_count());
    println!(
        "- Born Digital Pages Count: {}",
        report.born_digital_count()
    );
    println!("- Is Entirely Digital: {}", report.is_entirely_digital());
    println!("- Requires OCR: {}", report.requires_ocr());
    Ok(())
}

fn handle_codes(input: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    if !input.exists() {
        return Err(format!("Input file not found: {}", input.display()).into());
    }

    let img = load_image_from_path(&input)?;
    let detector = OpticalCodeDetector::new();
    let results = detector.detect(&img)?;

    println!("Detected {} optical code(s):", results.len());
    for (i, code) in results.iter().enumerate() {
        println!("[{}] Type: {:?}", i + 1, code.code_type);
        println!("    Raw Content: {}", code.raw_content);
        println!(
            "    Bounding Box: ({:.3}, {:.3}) -> ({:.3}, {:.3})",
            code.bounding_box.top_left.x,
            code.bounding_box.top_left.y,
            code.bounding_box.bottom_right.x,
            code.bounding_box.bottom_right.y
        );
        if let Some(ref fin) = code.financial_payload {
            println!("    Financial Payload: {fin:?}");
        }
    }
    Ok(())
}

fn load_image_from_path(path: &Path) -> Result<image::RgbaImage, Box<dyn std::error::Error>> {
    let dyn_img = image::open(path)?;
    Ok(dyn_img.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::nothing_to_check(&[], "")]
    #[case::two_reasons(&["one", "two"], "This document needs review by a person:\n- one\n- two\n")]
    fn the_review_notice_lists_the_reasons(#[case] reasons: &[&str], #[case] notice: &str) {
        let reasons: Vec<_> = reasons.iter().map(ToString::to_string).collect();
        assert_eq!(review_notice(&reasons), notice);
    }

    #[rstest]
    #[case::no_backend(LlmError::NotConfigured, "docula inspect")]
    #[case::other(LlmError::EgressDenied("remote".to_string()), "Zero data egress: remote")]
    fn only_the_missing_backend_has_its_own_message(#[case] error: LlmError, #[case] part: &str) {
        let shown = explain(error.into()).to_string();
        assert!(shown.contains(part), "{shown}");
    }
}
