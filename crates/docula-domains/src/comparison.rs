//! Compares extracted values with a payment code of the same document.
//!
//! The values come as JSON, so that this works for any schema. A field is found by its name: at the top of the
//! document or in a part of it such as `totals` or `payment_info`, never in a list, whose rows have totals of
//! their own. A field with another name is not compared.

mod names;
mod values;

pub(crate) use values::{CENT, is_other_currency, is_same, is_same_id, is_same_rfc, masked_pair};
pub(crate) use values::{has_form_of_uuid, is_same_bic};

use docula_schema::ValidationError;
use docula_vision_codes::{
    FinancialQrPayload, MexicanSatCfdiPayload, PaymentStandard, SepaEpcPayload, SwissQrPayload,
};
use names::{
    BIC, CREDITOR_IBAN, CURRENCY, DUE, FOLIO, IBAN, INVOICE_NUMBER, ISSUER, PARTS, RECEIVER, TOTAL,
};
use serde_json::Value;

/// The fields of `extracted` that say something else than `code`; each message names both values, IBANs and RFCs only
/// in part. Neither side is known to be right, so nothing is changed.
///
/// A field that is missing, `null` or empty contradicts nothing. When the currencies differ, the totals are not
/// compared. `docs/17_OPTICAL_CODE_EXTRACTION.md`, section 5.2, lists the names of the fields.
#[must_use]
pub fn contradictions(extracted: &Value, code: &FinancialQrPayload) -> Vec<ValidationError> {
    let mut comparison = Comparison {
        fields: Vec::new(),
        ibans: Vec::new(),
        standard: code.standard(),
        found: Vec::new(),
    };
    comparison.collect(("", ""), 0, extracted);
    collect_ibans(extracted, false, &mut comparison.ibans);
    match code {
        FinancialQrPayload::SepaEpc(epc) => comparison.sepa(epc),
        FinancialQrPayload::SwissQr(swiss) => comparison.swiss(swiss),
        FinancialQrPayload::MexicanSatCfdi(cfdi) => comparison.cfdi(cfdi),
        _ => {}
    }
    comparison.found
}

struct Field<'a> {
    path: String,
    /// Its own name, unless only the name together with that of its part is known.
    name: Option<String>,
    name_in_part: String,
    depth: usize,
    value: &'a Value,
}

struct Comparison<'a> {
    fields: Vec<Field<'a>>,
    /// What stands in the fields for an IBAN, wherever they are and whosoever it is.
    ibans: Vec<&'a str>,
    standard: PaymentStandard,
    found: Vec<ValidationError>,
}

/// How a message shows the two values.
type Show = fn(&str, &str) -> (String, String);

fn in_full(read: &str, code: &str) -> (String, String) {
    (one_line(read), code.to_string())
}

/// The text without line breaks and control characters, whatever the model wrote.
fn one_line(text: &str) -> String {
    let escaped = |c: char| match c {
        '\'' | '"' => c.to_string(),
        _ => c.escape_debug().to_string(),
    };
    text.chars().map(escaped).collect()
}

impl<'a> Comparison<'a> {
    /// `part` is the plain name of the part that stands at `parent`; empty for the document itself.
    fn collect(&mut self, (parent, part): (&str, &str), depth: usize, value: &'a Value) {
        let is_part = part.is_empty() || PARTS.contains(&part);
        for (key, value) in value.as_object().into_iter().flatten() {
            let name = names::plain(key);
            let path = format!("{parent}{}", one_line(key));
            if !value.is_object() {
                self.fields.push(Field {
                    path,
                    name_in_part: format!("{part}{name}"),
                    name: is_part.then_some(name),
                    depth,
                    value,
                });
            } else if is_part {
                self.collect((&format!("{path}."), &name), depth + 1, value);
            }
        }
    }

    fn sepa(&mut self, epc: &SepaEpcPayload) {
        let is_payee = self.payment(epc.currency.as_deref(), epc.amount, &epc.iban);
        if let Some(bic) = epc.bic.as_deref().filter(|_| is_payee) {
            self.text(BIC, bic, is_same_bic, in_full);
        }
    }

    fn swiss(&mut self, swiss: &SwissQrPayload) {
        // 0.00 marks a bill that is not to be paid; it says nothing about the total.
        let amount = swiss.amount.filter(|amount| *amount != 0.0);
        self.payment(Some(&swiss.currency), amount, &swiss.iban);
    }

    fn cfdi(&mut self, cfdi: &MexicanSatCfdiPayload) {
        // The code of a payment receipt says 0, while the document shows what was paid.
        if cfdi.total != 0.0 {
            self.number(&[TOTAL], cfdi.total);
        }
        self.text(ISSUER, &cfdi.rfc_issuer, is_same_rfc, masked_pair);
        self.text(RECEIVER, &cfdi.rfc_receiver, is_same_rfc, masked_pair);
        self.text(FOLIO, &cfdi.uuid, is_same_id, in_full);
        let is_same_folio = |number: &str, uuid: &str| {
            // Any other number is the vendor's own.
            !has_form_of_uuid(number) || is_same_id(number, uuid)
        };
        self.text(INVOICE_NUMBER, &cfdi.uuid, is_same_folio, in_full);
    }

    /// `false` when the bare `iban` seems to be the account of somebody else than the one who is paid.
    fn payment(&mut self, currency: Option<&str>, amount: Option<f64>, iban: &str) -> bool {
        let is_same = |read: &str, code: &str| !is_other_currency(read, code);
        let same_currency = currency.is_none_or(|code| self.text(CURRENCY, code, is_same, in_full));
        if let Some(amount) = amount.filter(|_| same_currency) {
            self.number(&[DUE, TOTAL], amount);
        }
        let names = if self.values(CREDITOR_IBAN, text_of).is_empty() {
            // The code asks to pay to another account that the document names, so this one may be that of the payer.
            let is_paid = |read: &str| is_same_id(read, iban);
            let bare = self.values(IBAN, text_of);
            let is_bare_paid = bare.is_empty() || bare.iter().any(|(_, read)| is_paid(read));
            if !is_bare_paid && self.ibans.iter().any(|other| is_paid(other)) {
                return false;
            }
            IBAN
        } else {
            CREDITOR_IBAN
        };
        self.text(names, iban, is_same_id, masked_pair);
        true
    }

    /// The fields with one of these names that hold a value, in the order of the names. When they stand in different
    /// depths, only those that are nearest to the top.
    fn values<T>(&self, names: &[&str], read: impl Fn(&'a Value) -> Option<T>) -> Vec<(String, T)> {
        let named = names.iter().flat_map(|wanted| {
            let is_named = move |field: &&Field| {
                field.name.as_deref() == Some(*wanted) || field.name_in_part == *wanted
            };
            self.fields.iter().filter(is_named)
        });
        let mut values: Vec<_> = named
            .filter_map(|field| Some((field, read(field.value)?)))
            .collect();
        let top = values.iter().map(|(field, _)| field.depth).min();
        values.retain(|(field, _)| Some(field.depth) == top);
        let with_path = values.into_iter().map(|(field, v)| (field.path.clone(), v));
        with_path.collect()
    }

    /// It is enough when the fields of one meaning agree with the code.
    fn number(&mut self, meanings: &[&[&str]], code: f64) {
        let values = meanings
            .iter()
            .flat_map(|names| self.values(names, number_of));
        let values: Vec<_> = values.collect();
        let is_equal = |read: &f64| (read - code).abs() <= CENT;
        if values
            .iter()
            .any(|(_, (_, read))| read.iter().any(is_equal))
        {
            return;
        }
        if let Some((path, (shown, _))) = values.into_iter().next() {
            self.note(path, in_full(&shown, &code.to_string()));
        }
    }

    /// Whether one of the named fields agrees with the code, or none of them holds a value.
    fn text(
        &mut self,
        names: &[&str],
        code: &str,
        is_equal: impl Fn(&str, &str) -> bool,
        show: Show,
    ) -> bool {
        let values = self.values(names, text_of);
        let is_same = values.iter().any(|(_, read)| is_equal(read, code));
        match values.into_iter().next() {
            Some((path, read)) if !is_same => {
                self.note(path, show(read, code));
                false
            }
            _ => true,
        }
    }

    fn note(&mut self, path: String, (read, code): (String, String)) {
        let standard = self.standard;
        let message = format!("The extracted `{path}` is {read}, but a {standard} says {code}");
        self.found.push(ValidationError::new(path, message));
    }
}

/// A text that holds a letter, a digit or a sign of a currency.
fn text_of(value: &Value) -> Option<&str> {
    let is_visible = |c: char| c.is_alphanumeric() || values::currency_of_sign(c).is_some();
    let text = value.as_str()?.trim();
    text.contains(is_visible).then_some(text)
}

/// The amount as it was extracted, and what it can mean.
fn number_of(value: &Value) -> Option<(String, Vec<f64>)> {
    match value {
        Value::String(text) => Some((text.trim().to_string(), values::amounts(text)))
            .filter(|(_, amounts)| !amounts.is_empty()),
        number => number.as_f64().map(|n| (n.to_string(), vec![n])),
    }
}

/// The texts of all fields whose name speaks of an IBAN, also in lists and in parts that are not compared. A field for
/// the payment code itself, such as `qr_iban`, is left out: the model may have filled it from the code.
fn collect_ibans<'a>(value: &'a Value, is_iban: bool, ibans: &mut Vec<&'a str>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                let name = names::plain(key);
                if !name.contains("qr") && !name.contains("code") {
                    collect_ibans(value, is_iban || name.contains("iban"), ibans);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_ibans(item, is_iban, ibans);
            }
        }
        value if is_iban => ibans.extend(text_of(value)),
        _ => {}
    }
}
