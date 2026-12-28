//! Completes a document from the fields of a payment code; used by the macro `docula_invoice!`.

use docula_schema::ValidationError;

/// A smaller difference comes from rounding: a code may hold more decimals than the document prints.
const CENT: f64 = 0.009;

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
        let values: Vec<&String> = values.into_iter().collect();
        let Some(first) = values.first() else {
            return;
        };
        match field.as_deref().filter(|read| !read.trim().is_empty()) {
            None => *field = Some(first.to_string()),
            Some(read) if values.iter().any(|value| is_same(read, value)) => {}
            Some(read) => self.note(field_path, read, first),
        }
    }

    /// The folio of a CFDI. A printed number of another form is the number of the vendor, a different thing.
    pub fn folio(&mut self, field_path: &str, field: &mut Option<String>, uuid: &String) {
        let has_form_of_uuid = |text: &str| {
            let groups = text.trim().split('-').map(str::len);
            groups.eq([8, 4, 4, 4, 12])
        };
        let printed = field.as_deref().unwrap_or_default();
        if printed.trim().is_empty() || has_form_of_uuid(printed) {
            self.text(field_path, field, [uuid]);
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
            } else if !is_same(currency, value) {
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

/// Spaces and upper or lower case make no difference in names, IBANs and references.
fn is_same(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    plain(a) == plain(b)
}
