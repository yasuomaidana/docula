//! Verification codes of Mexican invoices: Anexo 20 of the RMF 2022 (DOF, 13 January 2022), section I.D.

use super::parse_amount;
use crate::types::MexicanSatCfdiPayload;
use percent_encoding::percent_decode_str;

pub(super) fn is_candidate(content: &str) -> bool {
    content.contains("sat.gob.mx")
        || (content.contains("re=") && content.contains("rr=") && content.contains("tt="))
}

pub(super) fn parse(content: &str) -> Option<MexicanSatCfdiPayload> {
    let query = content.split_once('?').map_or(content, |(_, query)| query);
    let parameters = parameters(query);
    let get = |key: &str| {
        let (_, value) = parameters.iter().find(|(name, _)| name == key)?;
        let decoded = percent_decode_str(value.trim()).decode_utf8().ok()?;
        Some(decoded.into_owned()).filter(|value| !value.is_empty())
    };
    Some(MexicanSatCfdiPayload {
        uuid: get("id").filter(|uuid| is_uuid(uuid))?,
        rfc_issuer: get("re").filter(|rfc| is_rfc(rfc))?,
        rfc_receiver: get("rr").filter(|rfc| is_rfc(rfc))?,
        total: get("tt").and_then(|total| parse_amount(&total, 6))?,
        fe: get("fe").filter(|fe| fe.chars().count() == 8),
    })
}

/// The parameters by name. A part without `=` belongs to the value before it, because an RFC may hold an `&`.
fn parameters(query: &str) -> Vec<(String, String)> {
    let mut parameters: Vec<(String, String)> = Vec::new();
    for part in query.split('&') {
        if let Some((key, value)) = part.split_once('=') {
            parameters.push((key.trim().to_string(), value.to_string()));
        } else if let Some((_, value)) = parameters.last_mut() {
            value.push('&');
            value.push_str(part);
        }
    }
    parameters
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
