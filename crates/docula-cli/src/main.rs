mod extract;
mod ocr;
#[cfg(test)]
#[path = "../../../tests/common/pdf.rs"]
mod pdf;

use clap::{Parser, Subcommand};
use docula::DocumentSource;
use docula::ingest::DocumentRouter;
use docula::vision_codes::{FinancialQrPayload, OpticalCodeDetector};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
    /// This command line has no LLM backend yet (DOC-1201), so it ends with an error that says how to go on, before
    /// it reads anything. Nothing is printed on stdout then.
    ///
    /// With a backend:
    ///
    /// Only the first page (sheet, slide) is read. The result is JSON on stdout. When a person should check it,
    /// because pages were not read or text was read with doubt, the reasons are on stderr and in the JSON
    /// (`routed_to_triage`, `triage_reasons`); the exit code is still 0.
    Extract(extract::ExtractArgs),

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
        Commands::Extract(args) => {
            let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
            extract::run(args, extract::backend(), out, err).await
        }
        Commands::OcrModels(args) => ocr::handle_models(args),
        Commands::Inspect { input } => handle_inspect(input),
        Commands::Codes { input } => handle_codes(input),
    }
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
        match &code.financial_payload {
            Some(FinancialQrPayload::Refused(refused)) => println!("    Refused: {refused}"),
            Some(payload) => println!("    Financial Payload: {payload:?}"),
            None => {}
        }
    }
    Ok(())
}

fn load_image_from_path(path: &Path) -> Result<image::RgbaImage, Box<dyn std::error::Error>> {
    let dyn_img = image::open(path)?;
    Ok(dyn_img.to_rgba8())
}
