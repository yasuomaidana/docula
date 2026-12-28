use assert_cmd::Command;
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

/// Runs `docula codes` on a picture of a QR code with this text.
fn codes(payload: &str) -> assert_cmd::assert::Assert {
    let bitmatrix = MultiFormatWriter
        .encode(payload, &BarcodeFormat::QR_CODE, 200, 200)
        .expect("QR encode");
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let picture = temp_dir.path().join("code.png");
    bitmatrix_to_rgba(&bitmatrix)
        .save(&picture)
        .expect("write picture");
    Command::cargo_bin("docula")
        .expect("binary must exist")
        .args(["codes", "--input"])
        .arg(&picture)
        .assert()
        .success()
        .stdout(predicate::str::contains("Detected 1 optical code(s)"))
        .stdout(predicate::str::contains("QrCode"))
}

const EPC: &str = "BCD\n001\n1\nSCT\nTESTBICX\nAcme Corp\nES1234567890123456789012";

#[test]
fn test_cli_codes() {
    codes(&format!(
        "{EPC}\nEUR450.75\n\nRF18539007547034\nInvoice 1234"
    ))
    .stdout(predicate::str::contains("SepaEpc"))
    .stdout(predicate::str::contains("amount: Some(450.75)"));
}

#[test]
fn codes_shows_a_missing_field_as_missing() {
    codes(EPC)
        .stdout(predicate::str::contains("Acme Corp"))
        .stdout(predicate::str::contains("amount: None, currency: None"));
}

#[test]
fn codes_shows_only_the_text_of_a_cfdi_code_without_a_total() {
    let uuid = "5803EB8D-81CD-4557-8719-26632D2FA434";
    codes(&format!(
        "https://sat.gob.mx/?id={uuid}&re=VISM990101474&rr=XAXX010101000&fe=rH8/bw=="
    ))
    .stdout(predicate::str::contains(uuid))
    .stdout(predicate::str::contains("Financial Payload").not());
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
