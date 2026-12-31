//! Censoring of what reaches the prompt beside the page: optical codes, examples and text of other documents.
//!
//! The page itself is censored span by span before it becomes a layout. These texts are not on it, so they are censored
//! here, by the same patterns: what the page hides is hidden in them too, and nothing else. Only the prompt gets the
//! censored copy: the result and the comparison with the payment codes keep the values.

use super::DoculaPipeline;
use super::reading::counted;
use super::sanitize::{MASK, mask_json};
use docula_compliance::ComplianceRedactor;
use docula_exemplar::{ExemplarMetadata, TemplatePair};
use docula_ocr::{SpatialLayoutMap, TextLine};
use docula_vision_codes::{FinancialQrPayload, OpticalCodeResult, OpticalCodeType};

/// Tells the model about [`MASK`]. It stands in the prompt only when a code or an example was censored.
pub(super) const ABOUT_MASK: &str = "[MASKED] stands for a value that was left out here. Never use it as a value of the document.\n";

/// The censored copies for one prompt.
pub(super) struct PromptCensor<'a> {
    /// `None` when `enable_redaction` is off.
    redactor: Option<&'a ComplianceRedactor>,
    /// Codes and examples with a number that looks like that of a card, but may be another one.
    doubtful: usize,
}

impl DoculaPipeline {
    pub(super) fn prompt_censor(&self) -> PromptCensor<'_> {
        let redactor = Some(&self.compliance_redactor);
        PromptCensor {
            redactor: redactor.filter(|_| self.config.enable_redaction),
            doubtful: 0,
        }
    }
}

impl PromptCensor<'_> {
    /// Copies of the codes for the prompt, and why a person should look at them.
    pub fn codes(
        mut self,
        codes: &[OpticalCodeResult],
    ) -> (Vec<OpticalCodeResult>, Option<String>) {
        let codes = codes.iter().map(|code| self.code(code)).collect();
        let reason = counted(
            self.doubtful,
            "1 optical code holds what looks like a card number, but may be another number",
            "optical codes hold what looks like card numbers, but may be other numbers",
        );
        (codes, reason)
    }

    fn code(&mut self, code: &OpticalCodeResult) -> OpticalCodeResult {
        let mut code = code.clone();
        let Some(redactor) = self.redactor else {
            return code;
        };
        let without_cards = is_article_number(&code.code_type).then(|| redactor.without_cards());
        let redactor = without_cards.as_ref().unwrap_or(redactor);
        let raw = redactor.mask_code(&code.raw_content, MASK);
        self.doubtful += usize::from(raw.is_doubtful);
        code.raw_content = raw.text;
        code.financial_payload = code
            .financial_payload
            .and_then(|payload| without_censored(redactor, &payload));
        code
    }

    /// Copies of the examples for the prompt.
    pub fn examples(mut self, examples: &[TemplatePair]) -> Vec<TemplatePair> {
        examples.iter().map(|pair| self.example(pair)).collect()
    }

    /// Whether an example holds a number that looks like that of a card, but may be another one.
    pub fn doubts(mut self, example: &TemplatePair) -> bool {
        self.example(example);
        self.doubtful > 0
    }

    fn example(&mut self, pair: &TemplatePair) -> TemplatePair {
        let Some(redactor) = self.redactor else {
            return pair.clone();
        };
        let mut is_doubtful = false;
        let mut mask = |name: &str, text: &str| {
            let masked = redactor.mask(name, text, MASK);
            is_doubtful |= masked.is_doubtful;
            masked.text
        };
        let censored = TemplatePair {
            metadata: ExemplarMetadata {
                document_type: mask("", &pair.metadata.document_type),
                ..pair.metadata.clone()
            },
            ground_truth_json: mask_json(&pair.ground_truth_json, &mut mask),
            ..pair.clone()
        };
        let (spatial_layout, is_layout_doubtful) = censored_layout(redactor, &pair.spatial_layout);
        self.doubtful += usize::from(is_doubtful || is_layout_doubtful);
        TemplatePair {
            spatial_layout,
            ..censored
        }
    }

    /// The text of a retrieved chunk. The lines of the page were censored already, those of other documents were not.
    pub fn chunk(&self, text: &str, page: &SpatialLayoutMap) -> String {
        let Some(redactor) = self.redactor else {
            return text.to_string();
        };
        let is_on_page = |line: &str| page.lines.iter().any(|on_page| on_page.text == line);
        let masked = redactor.mask("", text, MASK).text;
        let lines = text.split('\n').zip(masked.split('\n'));
        let lines = lines.map(|(line, masked)| if is_on_page(line) { line } else { masked });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// Why a person should look at an answer in which the model repeats [`MASK`].
pub(super) fn answer_doubt(answer: &str) -> Option<String> {
    let reason = format!("The answer holds {MASK}, which stands for a value that was left out");
    answer.contains(MASK).then_some(reason)
}

/// These symbols hold the number of an article and nothing else.
fn is_article_number(code: &OpticalCodeType) -> bool {
    use OpticalCodeType::{Ean8, Ean13, UpcA, UpcE};
    matches!(code, Ean8 | Ean13 | UpcA | UpcE)
}

/// The payload with its fields censored one by one, because a Swiss QR-bill is a list of numbers.
fn without_censored(
    redactor: &ComplianceRedactor,
    payload: &FinancialQrPayload,
) -> Option<FinancialQrPayload> {
    let fields = serde_json::to_value(payload).ok()?;
    let mut mask = |name: &str, text: &str| redactor.mask(name, text, MASK).text;
    serde_json::from_value(mask_json(&fields, &mut mask)).ok()
}

/// The layout as the pipeline censors a page, but with [`MASK`] in the place of a censored span, so that the example shows
/// where the value stood.
fn censored_layout(
    redactor: &ComplianceRedactor,
    layout: &SpatialLayoutMap,
) -> (SpatialLayoutMap, bool) {
    let mut layout = layout.clone();
    let spans: Vec<_> = layout
        .lines
        .iter()
        .flat_map(|line| line.spans.clone())
        .collect();
    let judged = redactor.judge_page(&spans);
    let mut is_doubtful = judged.iter().any(|judged| judged.is_doubtful);
    let mut judged = judged.into_iter();
    for line in &mut layout.lines {
        let is_made_of_spans =
            TextLine::from_spans(line.spans.clone()).is_some_and(|made| made.text == line.text);
        let mut is_censored = false;
        for (span, judged) in line.spans.iter_mut().zip(&mut judged) {
            if judged.is_censored {
                span.text = MASK.to_string();
                is_censored = true;
            }
        }
        if !is_made_of_spans {
            let masked = redactor.mask("", &line.text, MASK);
            is_doubtful |= masked.is_doubtful;
            line.text = masked.text;
        } else if is_censored && let Some(made) = TextLine::from_spans(line.spans.clone()) {
            line.text = made.text;
        }
    }
    (layout, is_doubtful)
}
