//! Compares extracted values with a payment code of the same document.
//!
//! The values come as JSON, so that this works for any schema. A field is found by its name: at the top of the
//! document or in a part of it such as `totals` or `payment_info`, never in a list, whose rows have totals of
//! their own. Upper case, `_` and `-` make no difference. A field with another name is not compared.

use docula_schema::ValidationError;
use docula_vision_codes::{FinancialQrPayload, PaymentStandard};
use serde_json::Value;

const TOTAL: &[&str] = &[
    "total",
    "totalamount",
    "grandtotal",
    "invoicetotal",
    "amounttotal",
    "importetotal",
    "montototal",
];
/// What is left to pay. SEPA and Swiss codes ask for this, or for the total.
const DUE: &[&str] = &[
    "amountdue",
    "totaldue",
    "balancedue",
    "amountpayable",
    "totalapagar",
];
const CURRENCY: &[&str] = &["currency", "currencycode", "moneda", "divisa"];
const IBAN: &[&str] = &["iban", "creditoriban", "beneficiaryiban", "vendoriban"];
const BIC: &[&str] = &["bic", "swift", "swiftcode", "swiftbic", "bicswift"];
const ISSUER: &[&str] = &[
    "rfcissuer",
    "issuerrfc",
    "rfcemisor",
    "emisorrfc",
    "vendorrfc",
    "vendortaxid",
    "issuertaxid",
    "suppliertaxid",
    "merchanttaxid",
];
const RECEIVER: &[&str] = &[
    "rfcreceiver",
    "receiverrfc",
    "rfcreceptor",
    "receptorrfc",
    "customerrfc",
    "customertaxid",
    "buyertaxid",
];
const FOLIO: &[&str] = &["uuid", "foliofiscal", "fiscalfolio", "cfdiuuid"];
const INVOICE_NUMBER: &[&str] = &["invoicenumber"];

/// Parts of a document whose fields speak for the whole of it, unlike those of `tax` or `shipping`.
const PARTS: &[&str] = &[
    "invoice",
    "receipt",
    "bill",
    "document",
    "factura",
    "comprobante",
    "totals",
    "summary",
    "amounts",
    "payment",
    "paymentinfo",
    "paymentdetails",
];

/// A smaller difference comes from rounding: a code may hold more decimals than the document prints.
pub(crate) const CENT: f64 = 0.009;

/// The fields of `extracted` that say something else than `code`; each message names both values. Neither side is
/// known to be right, so nothing is changed.
///
/// A field that is missing, `null` or empty contradicts nothing. When the currencies differ, the totals are not
/// compared. `docs/17_OPTICAL_CODE_EXTRACTION.md`, section 5, lists the names of the fields.
#[must_use]
pub fn contradictions(extracted: &Value, code: &FinancialQrPayload) -> Vec<ValidationError> {
    let Some(standard) = code.standard() else {
        return Vec::new();
    };
    let mut comparison = Comparison {
        fields: Vec::new(),
        standard,
        found: Vec::new(),
    };
    comparison.collect("", extracted);
    match code {
        FinancialQrPayload::SepaEpc(epc) => {
            comparison.payment(epc.currency.as_deref(), epc.amount, &epc.iban);
            if let Some(bic) = &epc.bic {
                comparison.text(BIC, bic, |read| is_same(main_bic(read), main_bic(bic)));
            }
        }
        FinancialQrPayload::SwissQr(swiss) => {
            // 0.00 marks a bill that is not to be paid; it says nothing about the total.
            let amount = swiss.amount.filter(|amount| *amount != 0.0);
            comparison.payment(Some(&swiss.currency), amount, &swiss.iban);
        }
        FinancialQrPayload::MexicanSatCfdi(cfdi) => {
            comparison.number(TOTAL, cfdi.total);
            comparison.text(ISSUER, &cfdi.rfc_issuer, |rfc| {
                is_same(rfc, &cfdi.rfc_issuer)
            });
            comparison.text(RECEIVER, &cfdi.rfc_receiver, |rfc| {
                is_same(rfc, &cfdi.rfc_receiver)
            });
            comparison.text(FOLIO, &cfdi.uuid, |uuid| is_same(uuid, &cfdi.uuid));
            comparison.text(INVOICE_NUMBER, &cfdi.uuid, |number| {
                !has_form_of_uuid(number) || is_same(number, &cfdi.uuid)
            });
        }
        _ => {}
    }
    comparison.found
}

struct Comparison<'a> {
    /// Path, plain name and value.
    fields: Vec<(String, String, &'a Value)>,
    standard: PaymentStandard,
    found: Vec<ValidationError>,
}

impl<'a> Comparison<'a> {
    fn collect(&mut self, parent: &str, value: &'a Value) {
        let Value::Object(fields) = value else {
            return;
        };
        for (key, value) in fields {
            let name = key.replace(['_', '-'], "").to_lowercase();
            let path = format!("{parent}{key}");
            if !value.is_object() {
                self.fields.push((path, name, value));
            } else if PARTS.contains(&name.as_str()) {
                self.collect(&format!("{path}."), value);
            }
        }
    }

    fn payment(&mut self, currency: Option<&str>, amount: Option<f64>, iban: &str) {
        let same_currency = currency.is_none_or(|code| {
            self.text(CURRENCY, code, |read| {
                is_same(currency_code(read), currency_code(code))
            })
        });
        if let Some(amount) = amount.filter(|_| same_currency) {
            self.number(&[DUE, TOTAL].concat(), amount);
        }
        self.text(IBAN, iban, |read| is_same(read, iban));
    }

    fn number(&mut self, names: &[&str], code: f64) {
        let read = |value: &Value| match value {
            Value::String(text) => text.trim().parse::<f64>().ok(),
            number => number.as_f64(),
        };
        let is_equal = |read: &f64| (read - code).abs() <= CENT;
        self.compare(names, read, is_equal, &code.to_string());
    }

    fn text(&mut self, names: &[&str], code: &str, is_equal: impl Fn(&str) -> bool) -> bool {
        let read = |value: &Value| {
            let text = value.as_str()?.trim();
            // One line, whatever the model wrote.
            (!text.is_empty()).then(|| text.escape_debug().to_string())
        };
        self.compare(names, read, |text| is_equal(text), code)
    }

    /// Whether one of the named fields agrees with the code, or none of them holds a value. Otherwise the first
    /// field in the order of `names` is noted.
    fn compare<T: std::fmt::Display>(
        &mut self,
        names: &[&str],
        read: impl Fn(&Value) -> Option<T>,
        is_equal: impl Fn(&T) -> bool,
        code: &str,
    ) -> bool {
        let values: Vec<_> = names
            .iter()
            .flat_map(|wanted| {
                self.fields
                    .iter()
                    .filter(move |(_, name, _)| name == wanted)
            })
            .filter_map(|(path, _, value)| Some((path, read(value)?)))
            .collect();
        let Some((path, first)) = values.first() else {
            return true;
        };
        if values.iter().any(|(_, value)| is_equal(value)) {
            return true;
        }
        let message = format!(
            "The extracted `{path}` is {first}, but a {} says {code}",
            self.standard
        );
        self.found.push(ValidationError::new(*path, message));
        false
    }
}

/// Spaces and upper or lower case make no difference in names, IBANs and references.
pub(crate) fn is_same(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    plain(a) == plain(b)
}

pub(crate) fn has_form_of_uuid(text: &str) -> bool {
    let groups = text.trim().split('-').map(str::len);
    groups.eq([8, 4, 4, 4, 12])
}

/// `XXX` stands for the main office of a bank, the same as no branch.
fn main_bic(bic: &str) -> &str {
    bic.strip_suffix("XXX").unwrap_or(bic)
}

/// The code for a currency that is written in another way; only for the two that payment codes hold.
fn currency_code(currency: &str) -> &str {
    match currency.to_lowercase().as_str() {
        "€" | "euro" | "euros" => "EUR",
        "fr." | "fr" | "sfr." | "sfr" => "CHF",
        _ => currency,
    }
}
