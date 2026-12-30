//! Verification codes of Mexican invoices: Anexo 20 of the RMF 2022 (DOF, 13 January 2022), section I.D.

use super::{Defect, parse_amount};
use crate::types::{FieldProblem, MexicanSatCfdiPayload};
use percent_encoding::percent_decode_str;

/// `None` when the text does not claim to be such a code.
pub(super) fn parse(content: &str) -> Option<Result<MexicanSatCfdiPayload, Defect>> {
    // Some programs write `&` as in XML.
    let content = content.replace("&amp;", "&");
    let query = content
        .split_once('?')
        .map_or(&*content, |(_, query)| query);
    let parameters = Parameters::of(query);
    is_claim(&content, &parameters).then(|| read(&parameters))
}

/// A code of an invoice has at least two of its parameters at an address of the SAT, or issuer, receiver and total
/// without one, and a UUID or RFC among them: links to other pages of the SAT and to shops use the same letters. A
/// code with `nr`, a receiver abroad, is a retention (section II), which is another kind of document.
fn is_claim(content: &str, parameters: &Parameters) -> bool {
    let has = |key: &&str| parameters.0.iter().any(|(name, _)| name == key);
    let address = content.split('?').next().unwrap_or_default();
    let has_parameters = if address.contains("sat.gob.mx") {
        let known = ["id", "re", "rr", "tt", "fe"];
        known.iter().filter(|key| has(key)).count() >= 2
    } else {
        ["re", "rr", "tt"].iter().all(has)
    };
    let holds = |key, is_valid| parameters.read(key, "", text(is_valid)).is_ok();
    let has_evidence = holds("id", is_uuid) || holds("re", is_rfc) || holds("rr", is_rfc);
    has_parameters && has_evidence && !has(&"nr")
}

/// Takes a value as it is when it has the right form.
fn text(is_valid: fn(&str) -> bool) -> impl Fn(&str) -> Option<String> {
    move |value| Some(value.to_string()).filter(|value| is_valid(value))
}

fn read(parameters: &Parameters) -> Result<MexicanSatCfdiPayload, Defect> {
    Ok(MexicanSatCfdiPayload {
        uuid: parameters.read("id", "uuid", text(is_uuid))?,
        rfc_issuer: parameters.read("re", "rfc_issuer", text(is_rfc))?,
        rfc_receiver: parameters.read("rr", "rfc_receiver", text(is_rfc))?,
        total: parameters.read("tt", "total", |total| parse_amount(total, 6))?,
        fe: parameters
            .read("fe", "fe", text(|fe| fe.chars().count() == 8))
            .ok(),
    })
}

struct Parameters(Vec<(String, String)>);

impl Parameters {
    /// A part without `=` belongs to the value before it, because an RFC may hold an `&`.
    fn of(query: &str) -> Self {
        let mut parameters: Vec<(String, String)> = Vec::new();
        for part in query.split('&') {
            if let Some((key, value)) = part.split_once('=') {
                parameters.push((key.trim().to_string(), value.to_string()));
            } else if let Some((_, value)) = parameters.last_mut() {
                value.push('&');
                value.push_str(part);
            }
        }
        Self(parameters)
    }

    /// The value of a parameter. It cannot be read when it is given more than once with different values, because
    /// nobody knows which one is right.
    fn read<T: PartialEq>(
        &self,
        key: &str,
        field: &'static str,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Result<T, Defect> {
        let mut values = self
            .0
            .iter()
            .filter(|(name, value)| name == key && !value.trim().is_empty())
            .map(|(_, value)| {
                let decoded = percent_decode_str(value.trim()).decode_utf8().ok()?;
                parse(&decoded)
            });
        let first = values.next().ok_or((field, FieldProblem::Missing))?;
        first
            .filter(|first| values.all(|value| value.as_ref() == Some(first)))
            .ok_or((field, FieldProblem::Unreadable))
    }
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Three letters for a company or four for a person, the date as six digits, and three more characters.
fn is_rfc(text: &str) -> bool {
    let characters: Vec<char> = text.chars().collect();
    let Some(letters) = characters.len().checked_sub(9) else {
        return false;
    };
    let (name, rest) = characters.split_at(letters);
    let (date, end) = rest.split_at(6);
    matches!(letters, 3 | 4)
        && name.iter().all(|c| c.is_alphabetic() || *c == '&')
        && date.iter().all(char::is_ascii_digit)
        && end.iter().all(char::is_ascii_alphanumeric)
}
