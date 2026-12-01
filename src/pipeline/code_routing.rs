//! Routing of detected optical codes by schema tag.
//!
//! Each code found on the page gets one of four actions. `@decode` keeps the payload for the prompt and
//! removes the pixels; `@mask` keeps the pixels as an image crop and drops the payload; `@censor` and
//! `@ignore` black out the pixels and drop everything, so nothing about the code reaches the model. A code
//! is matched to a tag by the field path: a tagged field whose path contains `qr` sets the action for 2-D
//! codes, one containing `barcode` or `1d` sets it for 1-D barcodes, and a tagged field naming neither sets
//! both. Codes without a tag follow `[compliance] unannotated_qr_code` and `unannotated_1d_barcode`.

use super::DoculaPipelineError;
use docula_compliance::ComplianceRedactor;
use docula_core::{ComplianceConfig, CropFormat, ImageCrop, OpticalCodeAction, SpatialSpan};
use docula_preprocess::PageRasterBuffer;
use docula_schema::{DirectiveRegistry, FieldDirective};
use docula_vision_codes::{OpticalCodeResult, OpticalCodeType};

/// What is left of the detected codes after routing.
#[derive(Clone, Debug, Default)]
pub struct RoutedCodes {
    /// Codes whose payload may reach the prompt (`@decode`).
    pub for_prompt: Vec<OpticalCodeResult>,
    /// Image crops of `@mask` codes; their payload is dropped.
    pub masked: Vec<ImageCrop>,
}

/// Chooses and applies the action for each detected optical code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeRouter {
    two_dimensional: OpticalCodeAction,
    one_dimensional: OpticalCodeAction,
}

fn is_one_dimensional(code: &OpticalCodeType) -> bool {
    !matches!(
        code,
        OpticalCodeType::QrCode
            | OpticalCodeType::DataMatrix
            | OpticalCodeType::Aztec
            | OpticalCodeType::Pdf417
    )
}

fn action_of(directives: &[FieldDirective]) -> Option<OpticalCodeAction> {
    directives.iter().find_map(|d| match d {
        FieldDirective::Decode => Some(OpticalCodeAction::Decode),
        FieldDirective::Mask => Some(OpticalCodeAction::Mask),
        FieldDirective::Censor => Some(OpticalCodeAction::Censor),
        FieldDirective::Ignore => Some(OpticalCodeAction::Ignore),
        _ => None,
    })
}

impl CodeRouter {
    /// A router with the given defaults for 2-D codes and 1-D barcodes.
    #[must_use]
    pub fn new(two_dimensional: OpticalCodeAction, one_dimensional: OpticalCodeAction) -> Self {
        Self {
            two_dimensional,
            one_dimensional,
        }
    }

    /// A router with the defaults of `[compliance]`.
    #[must_use]
    pub fn from_compliance(config: &ComplianceConfig) -> Self {
        Self::new(config.unannotated_qr_code, config.unannotated_1d_barcode)
    }

    /// The router after the tags of a JSON schema have overridden the defaults.
    #[must_use]
    pub fn with_schema(mut self, schema: &serde_json::Value) -> Self {
        for (path, directives) in DirectiveRegistry::from_json_schema(schema).iter() {
            let Some(action) = action_of(directives) else {
                continue;
            };
            let path = path.to_ascii_lowercase();
            let names_2d = path.contains("qr");
            let names_1d = path.contains("barcode") || path.contains("1d");
            if names_2d || !names_1d {
                self.two_dimensional = action;
            }
            if names_1d || !names_2d {
                self.one_dimensional = action;
            }
        }
        self
    }

    /// The action for a code of this type.
    #[must_use]
    pub fn action_for(&self, code: &OpticalCodeType) -> OpticalCodeAction {
        if is_one_dimensional(code) {
            self.one_dimensional
        } else {
            self.two_dimensional
        }
    }

    /// Applies the action of each code to the page and its OCR spans, and returns what may be shown to the
    /// model. Pixels of `@decode`, `@censor` and `@ignore` codes become `[0, 0, 0, 255]` and the spans
    /// inside every code's box are removed, so neither can leak a payload.
    ///
    /// # Errors
    /// Returns the preprocessing error if a `@mask` crop cannot be encoded.
    pub fn route(
        &self,
        buffer: &mut PageRasterBuffer,
        spans: &mut Vec<SpatialSpan>,
        codes: Vec<OpticalCodeResult>,
    ) -> Result<RoutedCodes, DoculaPipelineError> {
        let mut routed = RoutedCodes::default();
        for code in codes {
            let bbox = code.bounding_box;
            match self.action_for(&code.code_type) {
                OpticalCodeAction::Decode => {
                    ComplianceRedactor::redact_region(&mut buffer.image, spans, &bbox);
                    routed.for_prompt.push(code);
                }
                OpticalCodeAction::Mask => {
                    routed
                        .masked
                        .push(buffer.crop_to_image_crop(&bbox, CropFormat::Png)?);
                    ComplianceRedactor::purge_text_spans(spans, &bbox);
                }
                OpticalCodeAction::Censor | OpticalCodeAction::Ignore => {
                    ComplianceRedactor::redact_region(&mut buffer.image, spans, &bbox);
                }
            }
        }
        Ok(routed)
    }
}
