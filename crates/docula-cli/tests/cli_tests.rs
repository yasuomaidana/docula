use assert_cmd::Command;
use image::ImageEncoder;
use pdf_oxide::api::Pdf;
use predicates::prelude::*;
use rstest::rstest;
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};

#[path = "../../docula-vision-codes/tests/common/qr_image.rs"]
mod qr_image;
use qr_image::bitmatrix_to_rgba;

#[path = "../../../tests/common/pdf.rs"]
mod pdf;
use pdf::{Page, pdf};

#[test]
fn test_cli_help() {
    let mut cmd = Command::cargo_bin("docula").expect("binary must exist");
    cmd.arg("--help");
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("Sovereign pure-Rust"));
}

#[test]
fn test_cli_missing_file() {
    let mut cmd = Command::cargo_bin("docula").expect("binary must exist");
    cmd.args(["inspect", "--input", "non_existent_file.pdf"]);
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("Input file not found"));
}

#[test]
fn test_cli_inspect() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let pdf_path = temp_dir.path().join("sample.pdf");

    let mut pdf = Pdf::from_html("<h1>Inspection Test</h1><p>Born digital content</p>").unwrap();
    pdf.save(&pdf_path).unwrap();

    let mut cmd = Command::cargo_bin("docula").expect("binary must exist");
    cmd.args(["inspect", "--input", pdf_path.to_str().unwrap()]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains(
            "Document Ingestion Routing Report",
        ))
        .stdout(predicate::str::contains("Total Pages: 1"));
}

#[test]
fn test_cli_codes() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let img_path = temp_dir.path().join("qr.png");

    let epc_payload = "BCD\n001\n1\nSCT\nTESTBIC\nAcme Corp\nES1234567890123456789012\nEUR450.75\n\nRF18539007547034\nInvoice 1234\n";
    let bitmatrix = MultiFormatWriter
        .encode(epc_payload, &BarcodeFormat::QR_CODE, 200, 200)
        .expect("QR encode");

    let img = bitmatrix_to_rgba(&bitmatrix);

    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("PNG encoding");

    std::fs::write(&img_path, bytes).unwrap();

    let mut cmd = Command::cargo_bin("docula").expect("binary must exist");
    cmd.args(["codes", "--input", img_path.to_str().unwrap()]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("Detected 1 optical code(s)"))
        .stdout(predicate::str::contains("QrCode"))
        .stdout(predicate::str::contains("SepaEpc"));
}

fn white_png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(60, 60, image::Rgba([255; 4]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("PNG encoding");
    bytes.into_inner()
}

/// The error for a missing model names the directory that was looked in.
#[rstest]
#[case::models_from_the_file(&["ocr-models", "verify", "--config", "{file}"], "from-file")]
#[case::models_from_the_option(&["ocr-models", "verify", "--config", "{file}", "--dir", "from-option"], "from-option")]
#[case::models_from_the_environment(&["ocr-models", "verify"], "from-environment")]
fn the_model_directory_comes_from_the_option_then_the_file_then_the_environment(
    #[case] args: &[&str],
    #[case] directory: &str,
) {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file = temp_dir.path().join("settings.toml");
    std::fs::write(&file, "[ocr]\nmodel_dir = \"from-file\"\n").expect("write settings");
    let args = args.iter().map(|arg| match *arg {
        "{file}" => file.clone().into_os_string(),
        other => other.into(),
    });
    Command::cargo_bin("docula")
        .expect("binary must exist")
        .current_dir(temp_dir.path())
        .env("DOCULA_OCR_MODELS", "from-environment")
        .args(args)
        .assert()
        .failure()
        .stderr(predicate::str::contains(format!("'{directory}")));
}

#[test]
fn a_bad_configuration_file_is_an_error() {
    Command::cargo_bin("docula")
        .expect("binary must exist")
        .args(["ocr-models", "verify", "--config", "no-such-file.toml"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("no-such-file.toml"));
}

/// No backend with real inference exists yet, so there is nothing `extract` could print as a reading. It says so
/// before anything else, or the user would download OCR models for nothing.
#[rstest]
#[case::digital("invoice.pdf", pdf(&[Page::Digital("Acme invoice, total 72.50")]))]
#[case::scanned("scan.pdf", pdf(&[Page::Scanned]))]
#[case::photo("photo.png", white_png())]
fn extract_without_a_backend_prints_no_values_and_says_how_to_go_on(
    #[case] name: &str,
    #[case] content: Vec<u8>,
) {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file = temp_dir.path().join(name);
    std::fs::write(&file, content).expect("write document");
    Command::cargo_bin("docula")
        .expect("binary must exist")
        .env("DOCULA_OCR_MODELS", temp_dir.path().join("no-models"))
        .args(["extract", "--input", file.to_str().expect("utf-8")])
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("needs an LLM backend"))
        .stderr(predicate::str::contains("DOC-1201"))
        .stderr(predicate::str::contains("with_llm_backend"))
        .stderr(predicate::str::contains("docula inspect"))
        .stderr(predicate::str::contains("ocr-models").not());
}
