# Module 17: Pure-Rust Optical Code Extraction (QR & Barcodes)

## 1. Overview & Purpose

Modern transactional documents\u2014such as European SEPA utility bills, Swiss QR-bills, Mexican SAT CFDI invoices, retail cash register receipts, and logistics shipping manifests\u2014frequently rely on machine-readable optical codes:
- **2D Matrix Codes**: EPC QR Code (SEPA credit transfer), Swiss QR-bill (SPC), Mexican CFDI QR, GiroCode, Aztec, Data Matrix, PDF417.
- **1D Linear Barcodes**: Code 128, EAN-13, UPC-A, Code 39, ITF-14 (packaging & shipping container tracking).

Attempting to read these codes using standard OCR produces gibberish or character errors. Conversely, sending optical codes as raw visual patches to general-purpose LLMs introduces hallucinations in critical numeric transaction IDs or bank IBANs.

The **Optical Code Extraction** module provides a pure-Rust, zero-FFI detection and decoding pipeline implemented in `docula-vision-codes` powered by `rxing`:
1. **Zero Dynamic C FFI**: Eliminates dependencies on `libzbar`, `zxing-cpp`, or OpenCV.
2. **Unified Spatial Coordinate Mapping**: Maps detected optical code corner points directly into the normalized $[0.0, 1.0]$ page coordinate system.
3. **Payload Fusion**: Integrates decoded payloads into the `SpatialLayoutMap` alongside OCR text spans or binds them to target struct fields via the `/// @decode` directive.
4. **Deferred Feature Gating**: Optical code extraction is isolated behind `feature = "vision-codes"` in the workspace to keep the core binary footprint minimal.

```mermaid
flowchart TD
    subgraph InputRaster["1. Rasterized Page Pixmap"]
        PagePixmap[In-Memory RGBA Pixmap from tiny-skia]
    end

    subgraph OpticalScanner["2. Pure-Rust Optical Code Scanner (rxing)"]
        PagePixmap --> Luminance[BufferedImageLuminanceSource]
        Luminance --> Binarizer[HybridBinarizer / GlobalHistogramBinarizer]
        Binarizer --> MultiReader[GenericMultipleBarcodeReader]
        
        MultiReader --> DecodeResults[Decoded Payloads & Corner Points]
    end

    subgraph GeometryMapping["3. Spatial Coordinate Normalization"]
        DecodeResults --> PolygonNorm[Transform RXing Points to Normalized BoundingBox]
        PolygonNorm --> CodeResult[OpticalCodeResult: Type, Payload, BoundingBox]
    end

    subgraph DownstreamIntegration["4. Downstream Fusion & Schema Binding"]
        CodeResult --> MapMerge[Inject Payload into SpatialLayoutMap]
        CodeResult --> SchemaBind[Bind to Struct Field via /// @decode]
    end
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate | Version Target | Purpose |
|:---|:---|:---|
| `rxing` | `^0.6` | 100% pure safe Rust barcode and QR scanner/decoder (multi-format, zero C++ FFI). |
| `image` | `^0.25` | RGBA pixel buffer representation and luminance conversion. |
| `schemars` | `^1.0` | Reflection for detecting `/// @decode` doc annotations on target struct fields. |
| `serde` | `^1.0` | Serialization and deserialization of detected optical code payloads. |

---

## 3. Supported Optical Code Symbologies

`docula-vision-codes` decodes all common linear and matrix symbologies found in enterprise documents:

| Symbology Type | Standards & Formats | Typical Document Applications |
|:---|:---|:---|
| **QR Code / Micro QR** | ISO/IEC 18004 | EPC QR (SEPA payments), Swiss QR-bill, Mexican CFDI SAT invoice verification. |
| **Data Matrix** | ISO/IEC 16022 | Pharmaceutical packaging, electronic component invoices, aerospace parts. |
| **PDF417** | ISO/IEC 15438 | Airline boarding passes, customs declarations, postal shipping labels. |
| **Aztec Code** | ISO/IEC 24778 | Rail tickets, transit bills, compact document validation stamps. |
| **Code 128 / GS1-128** | ISO/IEC 15417 | Supply chain tracking, utility meter barcodes, warehouse shipment manifests. |
| **EAN-13 / UPC-A** | ISO/IEC 15420 | Supermarket receipts, retail point-of-sale invoices. |

---

## 4. Architecture & Extraction Pipeline

### 4.1 Pure-Rust Optical Code Detector
`OpticalCodeDetector` scans the in-memory RGBA pixmap generated during rasterization. Detection coordinates are converted from image pixels $(w, h)$ into normalized $[0.0, 1.0]$ bounding boxes:

```rust
use image::RgbaImage;
use rxing::{
    common::HybridBinarizer,
    multi::GenericMultipleBarcodeReader,
    BarcodeFormat, BufferedImageLuminanceSource, DecodeOptions, MultiFormatReader,
};
use docula_core::{BoundingBox, Point, DoculaError};

#[derive(Clone, Debug, PartialEq)]
pub struct OpticalCodeResult {
    pub format: BarcodeFormat,
    pub payload: String,
    pub bbox: BoundingBox,
    pub raw_points: Vec<Point>,
}

pub struct OpticalCodeDetector;

impl OpticalCodeDetector {
    /// Detects and decodes all 1D and 2D optical codes across an in-memory RGBA pixmap.
    pub fn scan_image(image: &RgbaImage) -> Result<Vec<OpticalCodeResult>, DoculaError> {
        let (width, height) = image.dimensions();
        let luminance = BufferedImageLuminanceSource::new(image.clone());
        let mut binarizer = HybridBinarizer::new(luminance);
        
        let mut reader = GenericMultipleBarcodeReader::new(MultiFormatReader::default());
        let mut hints = DecodeOptions::default();
        hints.set_try_harder(true);

        let rxing_results = reader
            .decode_multiple_with_hints(&mut binarizer, &hints)
            .unwrap_or_default();

        let mut results = Vec::with_capacity(rxing_results.len());
        for res in rxing_results {
            let points: Vec<Point> = res
                .getPoints()
                .iter()
                .map(|p| Point {
                    x: (p.getX() / width as f32).clamp(0.0, 1.0),
                    y: (p.getY() / height as f32).clamp(0.0, 1.0),
                })
                .collect();

            let bbox = BoundingBox::from_points(&points);
            results.push(OpticalCodeResult {
                format: res.getBarcodeFormat(),
                payload: res.getText().to_string(),
                bbox,
                raw_points: points,
            });
        }

        Ok(results)
    }
}
```

### 4.2 Schema Directive Integration (`/// @decode`)
When a struct field is annotated with `/// @decode`, the pipeline automatically binds the decoded string payload directly to the field without passing raw pixels or intermediate text tokens to the LLM:

```rust
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(JsonSchema, Serialize, Deserialize, Debug)]
pub struct SwissQrInvoice {
    /// Beneficiary IBAN extracted from the Swiss QR-bill.
    pub creditor_iban: String,

    /// Total invoice amount in CHF.
    pub amount: f64,

    /// @decode
    /// Raw payload string decoded from the Swiss QR code block.
    pub raw_qr_payload: Option<String>,
}
```

---

## 5. Standard Financial QR Code Parsers

`parse_financial_payload` reads three payment codes into `FinancialQrPayload`: `SepaEpc`, `SwissQr` and `MexicanSatCfdi`.
1D barcodes and all other codes have no payment fields, only `raw_content`.

No field is ever filled in:

- A field that the standard allows to be missing is `None` when it is missing or cannot be read.
- A code that lacks a field its standard requires, or holds one that cannot be read, is refused:
  `financial_payload` is `None`. `raw_content` still holds the text of the code.
- A code is also refused when an optional field has a form that points to lines out of place: the BIC, the purpose and the
  remittance fields of a SEPA code (see "lost lines"), and a street or building number of a Swiss code that is too long.

| Code | Standard | The code is refused without | `None` when missing or not readable |
|---|---|---|---|
| SEPA | EPC069-12 version 3.1 (19 March 2024), section 2.2 | service tag `BCD`, version `001` or `002`, character set 1 to 8, `SCT`, name, IBAN, and the BIC in version `001` | BIC in version `002`, amount with its currency, purpose, both remittance fields |
| Swiss QR-bill | SIX Implementation Guidelines QR-bill version 2.4 (24 February 2026), chapter 4.2.2, table 8 | `SPC`, version `0200`, coding 1, IBAN of 21 characters from CH or LI, creditor with address type, name, town and country, currency `CHF` or `EUR`, reference type, the reference for `QRR` and `SCOR`, trailer `EPD` | amount, message; the reference for `NON` |
| CFDI | Anexo 20 of the RMF 2022 (DOF, 13 January 2022), section I.D | UUID, RFC of issuer and receiver, total | the end of the seal (`fe`) |

- **SEPA, lost lines.** A program that leaves out an empty line moves all later fields. The code is refused when the amount
  line does not begin with `EUR`, when the purpose is not 1 to 4 letters or digits, when the BIC does not have
  8 or 11, when another line is longer than the standard allows, or when there are more than 12 lines. A short text in the
  place of the reference cannot be noticed. An amount after `EUR` that is not a number from 0.01 to 999999999.99 is only missing.
- **Swiss address.** Version 2.4 allows only the structured address (`S`). Bills from before may have two free lines (`K`,
  version 2.2 of the guidelines) and are still read. An amount of 0.00 marks a bill that is not to be paid (chapter 4.4).
- **CFDI.** A field that is given twice with different values cannot be read. `&` in an RFC may be written as `&`, `%26` or
  `&amp;`. The standard asks for `fe` too. It only serves to query the invoice at the SAT and changes none of the other fields,
  so a code without it is read, and says that it is missing.
- **Amounts** are digits with an optional decimal point. They are `f64`, like the totals of the invoice schemas. A number with
  more than 15 digits, which `f64` would round, is not read.
- **Form.** The length of the fields, and the letters and digits of codes, IBANs, RFCs and references, are checked.
- **Not checked:** check digits (IBAN, RFC, references), whether a BIC or country exists, whether both remittance fields of a
  SEPA code are filled (the standard allows one), whether the Swiss reference type fits the IBAN, the Swiss fields that are
  not read (debtor, billing information), and the web address of a CFDI code.

The adapters of `docula_invoice!` (`apply_sepa_epc`, `apply_swiss_qr`, `apply_sat_cfdi`) complete an invoice from these fields.
They set only what the invoice does not hold. When both exist and differ, the value of the invoice stays, and the adapter
returns the contradiction as a `ValidationError` for a person to review: neither source is known to be right. A total of 0.0
counts as not read, because `total_amount` is not optional.

**The pipeline does not call these adapters.** `DoculaPipeline` does not compare a code with the extracted fields yet, and it does
not report a payment code that was refused (DOCULA-81).

---

## 6. Testing & Verification

1. **Pure-Rust EPC QR Code Detection**:
   - `test_decode_sepa_epc_qr()`: Ingests an EPC QR code; validates that decoded IBAN, BIC, and amount match expected values.
2. **High-Density PDF417 Boarding Pass**:
   - `test_decode_pdf417_boarding_pass()`: Validates detection of dense 2D PDF417 barcodes.
3. **1D Shipping Code 128**:
   - `test_decode_code128_barcode()`: Ingests a warehouse shipping label; verifies bounding box spatial normalization and payload string.
4. **Resilience to Blurred or Angled Codes**:
   - `test_decode_rotated_qr()`: Verifies that QR codes tilted up to $45^\circ$ decode accurately under `try_harder = true`.
