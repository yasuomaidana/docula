//! Completes a document from the fields of a payment code; used by the macro `docula_invoice!`.

use crate::comparison::{
    CENT, has_form_of_uuid, is_other_currency, is_same, is_same_bic, is_same_id, is_same_rfc,
    masked_pair,
};
use docula_schema::ValidationError;

/// Sets what the document does not say. What it does say is kept, and a code that says something else is noted for
/// a person to review: neither of the two is known to be right.
#[derive(Debug, Default)]
pub struct Completion {
    contradictions: Vec<ValidationError>,
}

impl Completion {
    pub fn into_contradictions(self) -> Vec<ValidationError> {
        self.contradictions
    }

    /// `values` are all the values of the code that fit the field, the preferred one first.
    pub fn text<'a>(
        &mut self,
        field_path: &str,
        field: &mut Option<String>,
        values: impl IntoIterator<Item = &'a String>,
    ) {
        self.complete(field_path, field, values, is_same, in_full);
    }

    pub fn iban(&mut self, field_path: &str, field: &mut Option<String>, iban: &String) {
        self.complete(field_path, field, [iban], is_same_id, masked_pair);
    }

    pub fn rfc(&mut self, field_path: &str, field: &mut Option<String>, rfc: &String) {
        self.complete(field_path, field, [rfc], is_same_rfc, masked_pair);
    }

    pub fn bic(&mut self, field_path: &str, field: &mut Option<String>, bic: &Option<String>) {
        self.complete(field_path, field, bic, is_same_bic, in_full);
    }

    fn complete<'a>(
        &mut self,
        field_path: &str,
        field: &mut Option<String>,
        values: impl IntoIterator<Item = &'a String>,
        is_same: impl Fn(&str, &str) -> bool,
        show: impl Fn(&str, &str) -> (String, String),
    ) {
        let values: Vec<&String> = values.into_iter().collect();
        let Some(first) = values.first() else {
            return;
        };
        match field.as_deref().filter(|read| !read.trim().is_empty()) {
            None => *field = Some(first.to_string()),
            Some(read) if values.iter().any(|value| is_same(read, value)) => {}
            Some(read) => {
                let (read, code) = show(read, first);
                self.note(field_path, read, code);
            }
        }
    }

    /// The folio of a CFDI. A printed number of another form is the number of the vendor, a different thing.
    pub fn folio(&mut self, field_path: &str, field: &mut Option<String>, uuid: &String) {
        let printed = field.as_deref().unwrap_or_default();
        if printed.trim().is_empty() || has_form_of_uuid(printed) {
            self.complete(field_path, field, [uuid], is_same_id, in_full);
        }
    }

    /// The currency and the total go together: an amount in another currency says nothing about the total.
    /// A total of 0.0 counts as not read.
    pub fn total(
        &mut self,
        (currency, total): (&mut String, &mut f64),
        code_currency: Option<&str>,
        code_total: Option<f64>,
    ) {
        if let Some(value) = code_currency {
            if currency.trim().is_empty() {
                *currency = value.to_string();
            } else if is_other_currency(currency, value) {
                return self.note("currency", currency, value);
            }
        }
        match code_total {
            Some(value) if *total == 0.0 => *total = value,
            Some(value) if (*total - value).abs() > CENT => self.note("total_amount", total, value),
            _ => {}
        }
    }

    fn note(
        &mut self,
        field_path: &str,
        read: impl std::fmt::Display,
        code: impl std::fmt::Display,
    ) {
        self.contradictions.push(ValidationError::new(
            field_path,
            format!("The invoice already holds {read}, and an optical code says {code}"),
        ));
    }
}

fn in_full(read: &str, code: &str) -> (String, String) {
    (read.to_string(), code.to_string())
}
