//! What the words in front of an amount say it is.

/// Meaning of a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Label {
    Subtotal,
    Tax,
    Total,
    /// How it was paid, what was given back, or the total in another currency.
    Payment,
    /// It holds a word of a summary line among others, so it may be one or not.
    Unclear,
    /// Nothing known: a description.
    Other,
}

const SUBTOTAL: &[&str] = &["subtotal", "zwischensumme", "subtotaal"];
const TAX: &[&str] = &[
    "iva",
    "ieps",
    "tax",
    "vat",
    "mwst",
    "btw",
    "tva",
    "impuesto",
    "impuestos",
];
const TOTAL: &[&str] = &["total", "totaal", "gesamt", "gesamtbetrag", "summe"];
const PAYMENT: &[&str] = &[
    "efectivo",
    "cash",
    "cambio",
    "change",
    "tarjeta",
    "card",
    "visa",
    "mastercard",
    "credito",
    "debito",
    "pago",
    "balance",
    "aanbetaald",
    "openstaand",
    "entspricht",
    "bar",
    "rueckgeld",
    "propina",
    "tip",
];
/// Words that may accompany the above without changing the meaning.
const FILLERS: &[&str] = &[
    "a",
    "al",
    "amount",
    "betrag",
    "de",
    "del",
    "due",
    "en",
    "euro",
    "grand",
    "importe",
    "in",
    "incl",
    "neto",
    "pagar",
    "sales",
    "su",
    "trasladado",
    "zu",
    "zahlen",
    "mxn",
    "usd",
    "eur",
    "chf",
    "mn",
];

/// Lower-case letters of a word without accents; anything else is dropped.
fn plain(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            'á' | 'à' | 'ä' => Some('a'),
            'é' | 'è' | 'ë' => Some('e'),
            'í' | 'ì' | 'ï' => Some('i'),
            'ó' | 'ò' | 'ö' => Some('o'),
            'ú' | 'ù' | 'ü' => Some('u'),
            c if c.is_alphabetic() => Some(c),
            _ => None,
        })
        .collect()
}

pub(super) fn classify<'a>(words: impl Iterator<Item = &'a str>) -> Label {
    let mut plain: Vec<String> = words.map(plain).filter(|word| !word.is_empty()).collect();
    if plain.len() >= 2 && plain[0] == "sub" && plain[1] == "total" {
        plain.splice(..2, ["subtotal".to_string()]);
    }
    let has = |list: &[&str]| plain.iter().any(|word| list.contains(&word.as_str()));
    let kinds = [
        (SUBTOTAL, Label::Subtotal),
        (PAYMENT, Label::Payment),
        (TOTAL, Label::Total),
        (TAX, Label::Tax),
    ];
    let Some((_, label)) = kinds.into_iter().find(|(list, _)| has(list)) else {
        return Label::Other;
    };
    let known = |word: &String| {
        kinds.iter().any(|(list, _)| list.contains(&word.as_str()))
            || FILLERS.contains(&word.as_str())
    };
    if plain.iter().all(known) {
        label
    } else {
        Label::Unclear
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("SUBTOTAL", Label::Subtotal)]
    #[case("Sub Total:", Label::Subtotal)]
    #[case("IVA 16%", Label::Tax)]
    #[case("Incl. 7.6% MwSt", Label::Tax)]
    #[case("TOTAL A PAGAR", Label::Total)]
    #[case("Total incl. BTW:", Label::Total)]
    #[case("Tarjeta de Crédito", Label::Payment)]
    #[case("Balance Due", Label::Payment)]
    #[case("taal incl. BTW:", Label::Unclear)]
    #[case("Cereal Total 500 g", Label::Unclear)]
    #[case("2 Leche entera 1 L", Label::Other)]
    #[case("", Label::Other)]
    fn reads_labels(#[case] text: &str, #[case] expected: Label) {
        assert_eq!(classify(text.split_whitespace()), expected);
    }
}
