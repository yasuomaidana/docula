//! `docula extract`: the first page of a document as JSON.

use crate::ocr;
use docula::llm::LlmBackend;
use docula::pipeline::PipelineConfig;
use docula::schema::{DocuValidate, ValidationError};
use docula::{DoculaConfig, DoculaPipeline, DocumentSource};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(clap::Args, Debug)]
pub struct ExtractArgs {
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

/// The model that fills in the fields: none until DOC-1201.
pub fn backend() -> Option<Arc<dyn LlmBackend>> {
    None
}

const NO_BACKEND: &str =
    "`docula extract` needs an LLM backend, and this command line has none yet (DOC-1201). \
Nothing was read or extracted.
To go on:
- In Rust, implement `docula::llm::LlmBackend` for your model and pass it with \
`DoculaPipeline::builder().with_llm_backend(..)`.
- For the items and totals of a receipt without a model, use `docula::domains::parse_receipt`.
- `docula inspect` and `docula codes` work without a backend.";

/// Writes the result as JSON to `out`, and warnings and the reasons for a review to `err`.
///
/// A missing backend is reported first, before the document, the examples or the OCR models are looked at:
/// otherwise the user would install models for a command that cannot succeed.
pub async fn run(
    args: ExtractArgs,
    backend: Option<Arc<dyn LlmBackend>>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let backend = backend.ok_or(NO_BACKEND)?;
    let file = args.config.map(DoculaConfig::from_file).transpose()?;
    let base = file
        .as_ref()
        .map_or_else(PipelineConfig::default, PipelineConfig::from_docula_config);
    let config = PipelineConfig {
        dpi: args.dpi.unwrap_or(base.dpi),
        enable_redaction: !args.no_redaction,
        enable_vision_codes: !args.no_codes,
        ..base
    };
    let models = ocr::store(args.ocr_models, &file.unwrap_or_default())?;
    if !args.input.exists() {
        return Err(format!("Input file not found: {}", args.input.display()).into());
    }

    let pipeline = DoculaPipeline::builder()
        .with_config(config)
        .with_ocr_engine(Arc::new(ocr::LazyOcrEngine::new(models)))
        .with_llm_backend(backend)
        .build()
        .with_configured_exemplars()?;
    for doubt in pipeline.exemplar_doubts() {
        writeln!(err, "Warning: {doubt}")?;
    }
    let source = DocumentSource::from(args.input);
    let result = pipeline.process::<GenericDocumentOutput>(&source).await?;

    writeln!(out, "{}", serde_json::to_string_pretty(&result)?)?;
    if result.routed_to_triage {
        writeln!(err, "This document needs review by a person:")?;
        for reason in &result.triage_reasons {
            writeln!(err, "- {reason}")?;
        }
    }
    Ok(())
}

/// With a canned backend, because the command line has none of its own.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Page, pdf};
    use clap::Parser;
    use docula::llm::MockLlmBackend;
    use rstest::rstest;
    use rxing::{BarcodeFormat, MultiFormatWriter, Writer};
    use std::path::Path;

    const CANNED: &str = r#"{"summary":"canned","fields":{}}"#;

    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        args: ExtractArgs,
    }

    /// Runs the command in `dir` on `document`; what it wrote to stdout and stderr.
    async fn extract(
        dir: &Path,
        document: &[u8],
        options: &[&str],
    ) -> Result<(String, String), String> {
        extract_with(CANNED, dir, document, options).await
    }

    /// The same with this answer of the model.
    async fn extract_with(
        answer: &str,
        dir: &Path,
        document: &[u8],
        options: &[&str],
    ) -> Result<(String, String), String> {
        let input = dir.join("document.pdf");
        std::fs::write(&input, document).expect("write document");
        // Few pixels, because these tests are about the output.
        let given = [
            "extract",
            "--dpi",
            "40",
            "--input",
            input.to_str().expect("utf-8"),
        ];
        let Command { args } = Command::parse_from(given.iter().chain(options));
        let backend = Arc::new(MockLlmBackend::with_canned_response(answer));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        run(args, Some(backend), &mut out, &mut err)
            .await
            .map_err(|error| error.to_string())?;
        let text = |bytes| String::from_utf8(bytes).expect("utf-8");
        Ok((text(out), text(err)))
    }

    #[tokio::test]
    async fn stdout_holds_the_json_alone_and_stderr_the_reasons_for_a_review() {
        let dir = tempfile::tempdir().expect("tempdir");
        let two_pages = pdf(&[
            Page::Digital("Acme invoice, page one"),
            Page::Digital("Acme invoice, page two"),
        ]);
        let (out, err) = extract(dir.path(), &two_pages, &[]).await.expect("result");
        let json: serde_json::Value = serde_json::from_str(&out).expect("JSON alone");
        assert_eq!(json["data"]["summary"], "canned");
        assert_eq!(
            err,
            "This document needs review by a person:\n- 1 page was not read: page 2\n"
        );
    }

    #[tokio::test]
    async fn stderr_stays_empty_when_nothing_needs_a_review() {
        let dir = tempfile::tempdir().expect("tempdir");
        let one_page = pdf(&[Page::Digital("Acme invoice")]);
        let (_, err) = extract(dir.path(), &one_page, &[]).await.expect("result");
        assert_eq!(err, "");
    }

    /// A QR code of black squares in the operators of PDF.
    fn drawn_code(payload: &str) -> String {
        const SIDE: u32 = 9;
        let code = MultiFormatWriter
            .encode(payload, &BarcodeFormat::QR_CODE, 1, 1)
            .expect("QR encode");
        let (width, height) = (code.getWidth(), code.getHeight());
        let squares = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let squares = squares.filter(|(x, y)| code.get(*x, *y)).map(|(x, y)| {
            let (left, bottom) = (x * SIDE, (height - y) * SIDE);
            format!("{left} {bottom} {SIDE} {SIDE} re ")
        });
        squares.collect::<String>() + "f"
    }

    /// The values of this command are texts in the map `fields`.
    #[rstest]
    #[case::the_same("1,160.00", "")]
    #[case::another(
        "11,600.00",
        "This document needs review by a person:\n\
         - The extracted `fields.total` is 11,600.00, but a SEPA payment code says 1160\n"
    )]
    #[tokio::test]
    async fn the_fields_are_compared_with_the_payment_code_of_the_page(
        #[case] total: &str,
        #[case] expected: &str,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let epc = "BCD\n002\n1\nSCT\n\nAcme\nCH6431961000004421557\nEUR1160.00";
        let page = pdf(&[Page::DigitalWithDrawing("Acme invoice", drawn_code(epc))]);
        let fields = serde_json::json!({"total": total, "currency": "EUR"});
        let answer = serde_json::json!({"summary": "canned", "fields": fields}).to_string();
        let (out, err) = extract_with(&answer, dir.path(), &page, &[])
            .await
            .expect("result");
        assert!(out.contains("SepaEpc"), "the code was read: {out}");
        assert_eq!(err, expected);
    }

    /// With a backend a scan needs the OCR models; the error names the directory that was looked in.
    #[rstest]
    #[case::from_the_file(&[], "from-file")]
    #[case::from_the_option(&["--ocr-models", "from-option"], "from-option")]
    #[tokio::test]
    async fn the_ocr_models_come_from_the_option_then_the_file(
        #[case] options: &[&str],
        #[case] directory: &str,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("settings.toml");
        std::fs::write(&file, "[ocr]\nmodel_dir = \"from-file\"\n").expect("write settings");
        let config = ["--config", file.to_str().expect("utf-8")];
        let error = extract(
            dir.path(),
            &pdf(&[Page::Scanned]),
            &[&config, options].concat(),
        )
        .await
        .expect_err("no models there");
        assert!(error.contains(&format!("'{directory}")), "{error}");
    }
}
