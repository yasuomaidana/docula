//! Verification codes of Mexican invoices: Anexo 20 of the RMF 2022 (DOF, 13 January 2022), section I.D.

use super::parse_amount;
use crate::types::MexicanSatCfdiPayload;
use percent_encoding::percent_decode_str;

pub(super) fn is_candidate(content: &str) -> bool {
    content.contains("sat.gob.mx")
        || (content.contains("re=") && content.contains("rr=") && content.contains("tt="))
}

pub(super) fn parse(content: &str) -> Option<MexicanSatCfdiPayload> {
    // Some programs write `&` as in XML.
    let content = content.replace("&amp;", "&");
    let query = content
        .split_once('?')
        .map_or(&*content, |(_, query)| query);
    let parameters = Parameters::of(query);
    let text = |is_valid: fn(&str) -> bool| {
        move |value: &str| Some(value.to_string()).filter(|value| is_valid(value))
    };
    Some(MexicanSatCfdiPayload {
        uuid: parameters.read("id", text(is_uuid))?,
        rfc_issuer: parameters.read("re", text(is_rfc))?,
        rfc_receiver: parameters.read("rr", text(is_rfc))?,
        total: parameters.read("tt", |total| parse_amount(total, 6))?,
        fe: parameters.read("fe", text(|fe| fe.chars().count() == 8)),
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

    /// The value of a parameter. `None` when it is missing, when it cannot be read, and when it is given more than
    /// once with different values, because nobody knows which one is right.
    fn read<T: PartialEq>(&self, key: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        let mut values = self
            .0
            .iter()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| {
                let decoded = percent_decode_str(value.trim()).decode_utf8().ok()?;
                parse(&decoded)
            });
        let first = values.next()??;
        values
            .all(|value| value.as_ref() == Some(&first))
            .then_some(first)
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
