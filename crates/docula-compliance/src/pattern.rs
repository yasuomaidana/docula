use crate::article::is_article_line;
use crate::business::uuids;
use crate::card;
use crate::digits::{BLANKS, DASHES};
use crate::directive::ActionDirective;
use crate::error::ComplianceError;
use crate::finder::{self, contains};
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

    /// Compiled regular expression. For the default card pattern [`CensorPattern::is_match`] decides by more than it.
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
        self.find(text).iter().any(|found| found.is_doubtful)
    }

    /// Where the pattern matches the text.
    pub(crate) fn matches(&self, text: &str) -> impl Iterator<Item = Range<usize>> {
        self.find(text).into_iter().map(|found| found.range)
    }

    fn find(&self, text: &str) -> Vec<Match> {
        let found = self.regex.find_iter(text).map(|found| found.range());
        if self.is_card {
            find_cards(text, found.collect())
        } else {
            let certain = |range| Match {
                range,
                is_doubtful: false,
            };
            found.map(certain).collect()
        }
    }

    /// Whether this is the default card pattern, which also sees numbers that are cut into several spans.
    pub(crate) fn is_card(&self) -> bool {
        self.is_card
    }

    /// Standard international bank account number (IBAN) pattern. `RF` is no country: it begins the reference of a payment
    /// (ISO 11649).
    #[must_use]
    pub fn default_iban() -> Self {
        Self::new(
            "iban",
            r"^(?:[A-QS-Z][A-Z]|R[A-EG-Z])\d{2}[A-Z0-9]{4}\d{7}([A-Z0-9]?){0,16}$",
            ActionDirective::Censor,
        )
        .expect("static regex is valid")
    }

    /// Standard pattern for the numbers of payment cards.
    ///
    /// It matches 13 to 16 digits with any blanks or dashes between them (of a longer number in groups, a part). It also
    /// matches numbers of 13 to 19 digits in all other usual forms when they begin like a card and pass its check
    /// (Luhn), or stand in the groups of a card: without separators, with points, slashes, underscores or boxes, with
    /// letters directly at them, and with letters that OCR took for digits.
    ///
    /// It leaves out a line that begins with a sure article number (EAN-13) and in which quantities, sizes and prices
    /// explain all other digits, such as `7501055300075 COCA COLA 37.00`, and a UUID. `docs/14`, section 4.1, has the
    /// rules. A number that fails the check matches too when it has the form of a card, because one misread digit is
    /// enough for that. [`CensorPattern::is_doubtful`] says so.
    #[must_use]
    pub fn default_credit_card() -> Self {
        let digits = format!(r"\b(?:\d[{BLANKS}{DASHES}]*?){{13,16}}\b");
        let pattern = Self::new("credit_card", &digits, ActionDirective::Censor);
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

/// A part of the text that a pattern matches.
struct Match {
    range: Range<usize>,
    is_doubtful: bool,
}

/// What the regular expression found, except for the line of an article and a UUID, and what only [`finder`] sees.
fn find_cards(text: &str, mut long_numbers: Vec<Range<usize>>) -> Vec<Match> {
    let uuids = uuids(text);
    long_numbers.retain(|number| !uuids.iter().any(|uuid| contains(uuid, number)));
    if is_article_line(text) {
        long_numbers.clear();
    }
    let others = finder::find(text);
    let sure = others.iter().filter(|number| number.is_sure);
    let sure: Vec<_> = sure
        .map(|number| number.range.clone())
        .chain(long_numbers.iter().filter_map(|number| {
            let card = card::sure_card(&text[number.start..])?;
            Some(number.start + card.start..number.start + card.end)
        }))
        .collect();
    let judged = |range: Range<usize>| Match {
        is_doubtful: !sure.iter().any(|sure| sure.contains(&range.start)),
        range,
    };
    let others = others.into_iter().map(|number| number.range);
    long_numbers.into_iter().chain(others).map(judged).collect()
}
