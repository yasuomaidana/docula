//! # docula-ocr
//!
//! Optical character recognition and spatial reading-order clustering for the `docula` document
//! intelligence engine.
//!
//! This crate provides:
//! - [`OcrEngine`]: strategy trait for optical character recognition.
//! - `native::NativeOcrEngine` (feature `native-ocr`): real OCR in native Rust, PP-OCRv6 on `rten`.
//! - [`UnconfiguredOcrEngine`]: fails with a clear error; what a pipeline uses when it was given no engine.
//! - [`MockOcrEngine`]: returns the spans it was given, for tests.
//! - `DbNetDetector` (feature `region-detector`): heuristic text region detection. It reads no text.
//! - [`SpatialLayoutMap`]: 2D layout map clustering text spans into lines and tables.
//! - [`TextLine`]: horizontal text line grouping with coordinate bounding box.
//! - [`LanguageAssetManager`]: memory-mapped asset manager for weights and dictionaries.
//! - [`OcrError`]: strongly typed OCR error hierarchy.

pub mod assets;
#[cfg(feature = "region-detector")]
pub mod dbnet;
pub mod engine;
pub mod error;
pub mod layout;
#[cfg(feature = "native-ocr")]
pub mod native;

pub use assets::LanguageAssetManager;
#[cfg(feature = "region-detector")]
pub use dbnet::{DbNetDetector, DetectionBox};
pub use engine::{MockOcrEngine, OcrEngine, UnconfiguredOcrEngine};
pub use error::OcrError;
pub use layout::{SpatialLayoutMap, TextLine};
#[cfg(feature = "native-ocr")]
pub use native::{ModelStore, NativeOcrEngine};
