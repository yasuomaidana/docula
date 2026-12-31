# docula-cli

Terminal front end for the engine.

## Install

```bash
cargo install docula-cli --version 0.1.0-beta.1 --locked
```

It links against **libpq** and **SQLite**: install their development files first
([commands for each system](../../README.md#quick-start)). It needs Rust 1.94 or newer. `docula ocr-models download` uses `curl`.

## Commands

```bash
docula ocr-models download
docula inspect --input invoice.pdf
docula codes   --input invoice.png
docula extract --input invoice.pdf --dpi 150
```

In a clone, `cargo run -p docula-cli --` takes the place of `docula`.

- `extract` **ends with an error for now**: it needs an LLM backend and this command line has none yet (DOC-1201). The
  message says how to go on. It comes before the file is read or OCR models are needed, and nothing is printed on stdout. With a backend it runs the full pipeline (flags: `--config`, `--dpi`, `--no-redaction`, `--no-codes`, `--ocr-models`) and prints JSON on stdout. It reads the **first page**
  (slide, sheet) only. When a person should check the result, for example because there are more pages or text was read with
  doubt, it says so on stderr with the reasons; the exit code is still 0.
- `ocr-models download` and `ocr-models verify` fetch and check the OCR models that `extract` needs for scanned pages.
- `inspect` reports PDF structure and whether each page is born-digital or scanned.
- `codes` lists the QR codes and barcodes found, including financial payloads.

`--config <FILE>` takes a TOML file ([Module 15](../../docs/15_CONSUMER_CONFIGURATION_AND_TOML.md)). No file is looked for
without it. The directory of the OCR models is that of `--ocr-models` (`extract`) or `--dir` (`ocr-models`), else
`[ocr] model_dir` of the file, else `$DOCULA_OCR_MODELS`, else `docula/ocr` in the user's cache directory.

## Specification

- [Module 01: Ingestion & Intelligent Routing](../../docs/03_INGESTION_AND_ROUTING.md)
- [Module 17: Pure-Rust Optical Code Extraction (QR & Barcodes)](../../docs/17_OPTICAL_CODE_EXTRACTION.md)

## Internal dependencies

`docula` (facade)

Part of the [docula](../../README.md) workspace. Licensed under MIT OR Apache-2.0.
