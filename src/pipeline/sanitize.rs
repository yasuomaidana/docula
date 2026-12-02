//! PII masking for exemplars that leave the machine.
//!
//! An exemplar is a document layout plus the JSON read from it, so it carries what the document carries:
//! IBANs, tax IDs, names. [`ExemplarSanitizer`] replaces those values with `[MASKED]` and keeps everything
//! that makes the example useful: the bounding boxes, the page size, and every JSON key. The vendor name and
//! tax id of the metadata are masked and the path of the source file is dropped.

use docula_compliance::CensorPattern;
use docula_core::SpatialSpan;
use docula_exemplar::{ExemplarMetadata, TemplatePair};
use docula_ocr::SpatialLayoutMap;
use serde_json::Value;

/// What a masked value becomes.
pub const MASK: &str = "[MASKED]";

/// Masks IBANs, credit card numbers, US SSNs, EU VAT numbers, Mexican RFCs and a list of names.
#[derive(Clone, Debug)]
pub struct ExemplarSanitizer {
    patterns: Vec<CensorPattern>,
    names: Vec<String>,
}

impl Default for ExemplarSanitizer {
    fn default() -> Self {
        let extra = |name, pattern| {
            CensorPattern::new(name, pattern, docula_compliance::ActionDirective::Censor)
                .expect("static regex is valid")
        };
        Self {
            patterns: vec![
                CensorPattern::default_iban(),
                CensorPattern::default_credit_card(),
                CensorPattern::default_ssn(),
                extra("eu_vat", r"^[A-Z]{2}\d{8,12}$"),
                extra("mx_rfc", r"^[A-ZÑ&]{3,4}\d{6}[A-Z0-9]{3}$"),
            ],
            names: Vec::new(),
        }
    }
}

impl ExemplarSanitizer {
    /// Also masks every occurrence (any case) of these names, such as the vendor and customer.
    #[must_use]
    pub fn with_names(mut self, names: impl IntoIterator<Item = String>) -> Self {
        self.names
            .extend(names.into_iter().filter(|n| !n.is_empty()));
        self
    }

    fn is_pii(&self, token: &str) -> bool {
        let compact: String = token.chars().filter(|c| !c.is_whitespace()).collect();
        self.patterns
            .iter()
            .any(|p| p.is_match(token) || p.is_match(&compact))
    }

    fn mask_text(&self, text: &str) -> String {
        if self.is_pii(text.trim()) {
            return MASK.to_string();
        }
        let masked = text
            .split(' ')
            .map(|token| if self.is_pii(token) { MASK } else { token })
            .collect::<Vec<_>>()
            .join(" ");
        self.names
            .iter()
            .fold(masked, |text, name| mask_name(&text, name))
    }

    fn mask_json(&self, value: &Value) -> Value {
        match value {
            Value::String(s) => Value::String(self.mask_text(s)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.mask_json(v)).collect()),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), self.mask_json(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn mask_span(&self, span: &SpatialSpan) -> SpatialSpan {
        SpatialSpan {
            text: self.mask_text(&span.text),
            ..span.clone()
        }
    }

    /// A copy of `pair` that is safe to share: layout text and JSON values masked, geometry and keys intact.
    #[must_use]
    pub fn sanitize(&self, pair: &TemplatePair) -> TemplatePair {
        let mut layout: SpatialLayoutMap = pair.spatial_layout.clone();
        for line in &mut layout.lines {
            line.text = self.mask_text(&line.text);
            line.spans = line.spans.iter().map(|s| self.mask_span(s)).collect();
        }
        let masked = |value: &Option<String>| value.as_ref().map(|_| MASK.to_string());
        TemplatePair {
            metadata: ExemplarMetadata {
                exemplar_id: self.mask_text(&pair.metadata.exemplar_id),
                vendor_name: masked(&pair.metadata.vendor_name),
                vendor_tax_id: masked(&pair.metadata.vendor_tax_id),
                ..pair.metadata.clone()
            },
            // A path on this machine says who the customer is and is of no use anywhere else.
            source_artifact_path: None,
            spatial_layout: layout,
            ground_truth_json: self.mask_json(&pair.ground_truth_json),
        }
    }
}

/// `text` with every occurrence of `name` replaced by [`MASK`], matching without regard to case.
///
/// The match runs over the characters of the original text and compares their lowercase forms with the
/// lowercase form of `name`. It never assumes the lowercase text has the same length in bytes as the
/// original (`İ`, the Kelvin sign and the Ohm sign do not), so such characters cannot hide a name.
fn mask_name(text: &str, name: &str) -> String {
    let needle: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        if let Some(len) = matched_len(&text[at..], &needle) {
            out.push_str(MASK);
            at += len;
        } else {
            out.push(next);
            at += next.len_utf8();
        }
    }
    out
}

/// Length in bytes of the start of `text` whose lowercase form is exactly `needle`, if there is one. A
/// character whose lowercase form would end past the end of `needle` does not match.
fn matched_len(text: &str, needle: &[char]) -> Option<usize> {
    let mut matched = 0;
    for (index, c) in text.char_indices() {
        for lower in c.to_lowercase() {
            if needle.get(matched) != Some(&lower) {
                return None;
            }
            matched += 1;
        }
        if matched == needle.len() {
            return Some(index + c.len_utf8());
        }
    }
    None
}
