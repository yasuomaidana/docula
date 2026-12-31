# docula-ocr

Text recognition with boxes and confidences, language asset management and spatial reading-order clustering.

## Features

- `native-ocr`: `NativeOcrEngine`, PP-OCRv6 small on the `rten` runtime. With `--no-default-features --features native-ocr`
  no C or C++ is in the dependency tree. The default feature `region-detector` brings the crate `cc`, a build dependency for
  the Haiku operating system only ([details](../../docs/05_OCR_AND_SPATIAL_EXTRACTION.md)).
- `region-detector` (default): `DbNetDetector`, which finds dark regions with a threshold and reads no text.
- `ocr-latin` (default), `ocr-multilingual`: language profiles of `LanguageAssetManager`.

Without a configured engine a pipeline fails on scanned pages (`UnconfiguredOcrEngine`). `MockOcrEngine` returns
the spans a test gives it.

## Use

```sh
cargo install docula-cli --version 0.1.0-beta.1 --locked   # needs libpq and SQLite
docula ocr-models download                                 # once, 31 MB, pinned SHA-256
```

```rust,ignore
let engine = NativeOcrEngine::load(&ModelStore::default_dir()?)?;
let page = engine.read(&image::open("receipt.png")?.to_rgb8())?;
for line in &page.lines {
    println!("{:.2} {}", line.confidence, line.text);
}
```

The models are by the PaddleOCR authors (PaddlePaddle), Apache License 2.0. Origin, accuracy and limits:
[Module 03](../../docs/05_OCR_AND_SPATIAL_EXTRACTION.md).

## Specification

- [Module 03: Multi-Lingual OCR & Spatial Extraction](../../docs/05_OCR_AND_SPATIAL_EXTRACTION.md)
- [Module 16: Multi-Lingual OCR & Language Asset Management](../../docs/16_MULTI_LINGUAL_OCR_AND_ASSET_MANAGEMENT.md)

## Internal dependencies

`docula-core`, `docula-preprocess` (feature `region-detector`)

Part of the [docula](../../README.md) workspace. Licensed under MIT OR Apache-2.0.
