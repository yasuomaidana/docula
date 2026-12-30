# docula-vision-codes

Pure-Rust optical code detection (QR and 1D barcodes via `rxing`) and parsing of financial payloads: SEPA EPC, Swiss QR and Mexican SAT CFDI.

A field that the code does not hold is `None`, and a code without a field that its standard requires is `Refused`, with the name of the field. Nothing is filled in.

## Key types

`OpticalCodeDetector`, `OpticalCodeType`, `FinancialQrPayload`, `RefusedPaymentCode`, `SepaEpcPayload`, `SwissQrPayload`, `MexicanSatCfdiPayload`, `parse_financial_payload`

## Specification

- [Module 17: Pure-Rust Optical Code Extraction (QR & Barcodes)](../../docs/17_OPTICAL_CODE_EXTRACTION.md)

## Internal dependencies

`docula-core`

Part of the [docula](../../README.md) workspace. Licensed under MIT OR Apache-2.0.
