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

/// The error for a missing model names the directory that was looked in.
#[rstest]
#[case::models_from_the_file(&["ocr-models", "verify", "--config", "{file}"], "from-file")]
#[case::models_from_the_option(&["ocr-models", "verify", "--config", "{file}", "--dir", "from-option"], "from-option")]
#[case::models_from_the_environment(&["ocr-models", "verify"], "from-environment")]
#[case::extract_from_the_file(&["extract", "--input", "{scan}", "--config", "{file}"], "from-file")]
#[case::extract_from_the_option(&["extract", "--input", "{scan}", "--config", "{file}", "--ocr-models", "from-option"], "from-option")]
fn the_model_directory_comes_from_the_option_then_the_file_then_the_environment(
    #[case] args: &[&str],
    #[case] directory: &str,
) {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file = temp_dir.path().join("settings.toml");
    std::fs::write(&file, "[ocr]\nmodel_dir = \"from-file\"\n").expect("write settings");
    let scan = temp_dir.path().join("scan.png");
    image::RgbaImage::from_pixel(60, 60, image::Rgba([255; 4]))
        .save(&scan)
        .expect("write scan");
    let args = args.iter().map(|arg| match *arg {
        "{file}" => file.clone().into_os_string(),
        "{scan}" => scan.clone().into_os_string(),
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

#[test]
fn extract_says_on_stderr_when_a_document_needs_review() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file = temp_dir.path().join("two-pages.pdf");
    std::fs::write(
        &file,
        pdf(&[
            Page::Digital("Acme invoice, page one"),
            Page::Digital("Acme invoice, page two"),
        ]),
    )
    .expect("write pdf");
    let output = Command::cargo_bin("docula")
        .expect("binary must exist")
        .args(["extract", "--input", file.to_str().expect("utf-8")])
        .assert()
        .success()
        .stderr(predicate::str::contains("needs review"))
        .stderr(predicate::str::contains("1 page was not read: page 2"))
        .get_output()
        .stdout
        .clone();
    serde_json::from_slice::<serde_json::Value>(&output).expect("stdout holds the JSON alone");
}
