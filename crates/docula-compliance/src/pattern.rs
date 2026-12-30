use crate::article::is_article_line;
use crate::card;
use crate::directive::ActionDirective;
use crate::error::ComplianceError;
use regex::Regex;
use std::ops::Range;

/// Deterministic regex pattern with associated action directive for automatic PII redaction.
#[derive(Clone, Debug)]
pub struct CensorPattern {
    name: String,
    regex: Regex,
    action: ActionDirective,
    /// Whether the matches are judged as card numbers, see [`CensorPattern::default_credit_card`].
    is_card: bool,
}

impl CensorPattern {
    /// Constructs a new validated `CensorPattern`.
    pub fn new(
        name: impl Into<String>,
        pattern: &str,
        action: ActionDirective,
    ) -> Result<Self, ComplianceError> {
        let regex =
            Regex::new(pattern).map_err(|e| ComplianceError::InvalidPattern(e.to_string()))?;
        Ok(Self {
            name: name.into(),
            regex,
            action,
            is_card: false,
        })
    }

    /// Human-readable pattern name (e.g. "iban", "ssn").
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Compiled regular expression. [`CensorPattern::is_match`] is stricter for the default card pattern.
    #[must_use]
    pub fn regex(&self) -> &Regex {
        &self.regex
    }

    /// Target action directive to execute upon match.
    #[must_use]
    pub fn action(&self) -> ActionDirective {
        self.action
    }

    /// Evaluates if the candidate text matches this pattern.
    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        self.matches(text).next().is_some()
    }

    /// Whether a match in the text may be something else than this pattern looks for. It is censored all the same.
    /// Only [`CensorPattern::default_credit_card`] can tell.
    #[must_use]
    pub fn is_doubtful(&self, text: &str) -> bool {
        self.is_card
            && self
                .matches(text)
                .any(|found| !card::is_sure_card(&text[found.start..]))
    }

    /// Where the pattern matches the text.
    pub(crate) fn matches(&self, text: &str) -> impl Iterator<Item = Range<usize>> {
        let found = self.regex.find_iter(text).map(|found| found.range());
        found.filter(move |_| !(self.is_card && is_article_line(text)))
    }

    /// Standard international bank account number (IBAN) pattern.
    #[must_use]
    pub fn default_iban() -> Self {
        Self::new(
            "iban",
            r"^[A-Z]{2}\d{2}[A-Z0-9]{4}\d{7}([A-Z0-9]?){0,16}$",
            ActionDirective::Censor,
        )
        .expect("static regex is valid")
    }

    /// Standard credit card number pattern (13-16 digits with optional dashes or spaces; of a longer number in
    /// groups, a part).
    ///
    /// It leaves out one thing: a line that begins with a sure article number (EAN-13) and in which quantities, sizes
    /// and prices explain all other digits, such as `7501055300075 COCA COLA 37.00`. `docs/14`, section 4.1, has the
    /// rule. A number that fails the check of card numbers (Luhn) matches, because one misread digit is enough for that.
    /// [`CensorPattern::is_doubtful`] says so.
    #[must_use]
    pub fn default_credit_card() -> Self {
        let digits = r"\b(?:\d[ -]*?){13,16}\b";
        let pattern = Self::new("credit_card", digits, ActionDirective::Censor);
        Self {
            is_card: true,
            ..pattern.expect("static regex is valid")
        }
    }

    /// Standard US Social Security Number pattern (`XXX-XX-XXXX`).
    #[must_use]
    pub fn default_ssn() -> Self {
        Self::new("ssn", r"\b\d{3}-\d{2}-\d{4}\b", ActionDirective::Censor)
            .expect("static regex is valid")
    }
}
