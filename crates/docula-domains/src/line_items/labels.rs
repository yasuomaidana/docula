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

/// Words in lower case without accents, separated by spaces.
#[derive(Clone, Copy)]
struct Words(&'static str);

impl Words {
    fn iter(self) -> impl Iterator<Item = &'static str> {
        self.0.split_whitespace()
    }

    fn contains(self, word: &str) -> bool {
        self.iter().any(|known| known == word)
    }
}

const SUBTOTAL: Words = Words("subtotal zwischensumme subtotaal");
const TAX: Words = Words(
    "iva ieps tax vat mwst btw tva impuesto impuestos impto igv itbis isr gst hst pst ust \
    umsatzsteuer mehrwertsteuer",
);
/// Words that say a tax is a part of the total: `Total incl. BTW`.
const INCLUDING: Words = Words("incl inkl including incluye");
const TOTAL: Words = Words("total totaal gesamt gesamtbetrag summe");
const PAYMENT: Words = Words(
    "efectivo cash cambio change tarjeta card visa mastercard credito debito pago balance \
    aanbetaald openstaand entspricht bar rueckgeld propina tip",
);
/// Words that may accompany the above without changing the meaning.
const FILLERS: Words = Words(
    "a al amount betrag de del due en euro grand importe in neto pagar sales su trasladado zu \
    zahlen mxn usd eur chf mn",
);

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

/// Units of measure and packaging, which name no article.
const MEASURES: Words = Words(
    "lt lts ltr ml cl gr grs kg kgs kilo kilos oz lb lbs cm mm pz pza pzas pzs pc pcs st stk ea \
    un und uds",
);
/// Words of the heading above the columns of a table.
const HEADINGS: Words = Words(
    "cant cantidad qty quantity menge anzahl aantal description descripcion desc articulo \
    articulos producto concepto item items artikel bezeichnung omschrijving unit unitario unidad \
    price precio prijs preis einzelpreis punit pu p importe amount total betrag bedrag gesamt \
    codigo clave no",
);

/// Words of footer and header cells beside a number that is no price.
const FIELDS: Words = Words(
    "caja cajero turno mesa tel telefono fax llamenos articulos art items piezas puntos ticket \
    folio factura nota sucursal tienda terminal aprobacion autorizacion aut ref referencia operacion \
    transaccion cuenta cliente afiliacion lote rfc cp no nr num numero bon rech rechnung tisch tafel kasse \
    register store order table invoice auth approval phone",
);

/// True when the words say that the number beside them is an identification or a count, as in `Caja | 3`.
pub(super) fn is_field<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
    words.any(|word| word.ends_with([':', '#']) || FIELDS.contains(&plain(word)))
}

/// True for a word such as `kg`, `1.5L` or a single letter.
pub(super) fn is_measure(word: &str) -> bool {
    let word = plain(word);
    word.chars().count() == 1 || MEASURES.contains(&word)
}

/// True for a number with a unit that cannot be a misread digit, as the letter in `6O` or `6l` can.
pub(super) fn is_size(word: &str) -> bool {
    let unit = plain(word);
    unit == "g" || MEASURES.contains(&unit)
}

/// True when some word can be the name of an article.
pub(super) fn names_something<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
    words.any(|word| word.contains(char::is_alphabetic) && !is_measure(word))
}

/// True when all words are those of a table heading.
pub(super) fn is_heading<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let mut plain = words.map(plain).filter(|word| !word.is_empty()).peekable();
    plain.peek().is_some() && plain.all(|word| HEADINGS.contains(&word))
}

/// A word with its look-alike characters made equal: `IMPUEST0` and `lVA`.
fn look(word: &str) -> String {
    let same = |c| match c {
        '0' => 'o',
        '1' | 'l' | '|' => 'i',
        '5' => 's',
        c => c,
    };
    let letters = word.to_lowercase();
    plain(&letters.chars().map(same).collect::<String>())
}

/// True when a word can be a damaged `total`, `subtotal` or `iva`.
fn is_damaged_summary(word: &str) -> bool {
    let seen = look(word);
    let mut known = [SUBTOTAL, TAX, TOTAL].into_iter().flat_map(Words::iter);
    seen.len() > 1 && known.any(|summary| look(summary) == seen)
}

/// The lists that decide the meaning of a label; the first one with a word in it wins.
const KINDS: [(Words, Label); 4] = [
    (SUBTOTAL, Label::Subtotal),
    (PAYMENT, Label::Payment),
    (TOTAL, Label::Total),
    (TAX, Label::Tax),
];

fn is_in(list: Words, words: &[String]) -> bool {
    words.iter().any(|word| list.contains(word))
}

/// Whether the words name two sums at once. "Total IVA" is the sum of the taxes and "Subtotal IVA" may be either,
/// but "Total incl. IVA" is the total.
fn names_two_sums(words: &[String], label: Label) -> bool {
    let tax_included = words
        .windows(2)
        .any(|pair| is_in(INCLUDING, &pair[..1]) && is_in(TAX, &pair[1..]));
    let of_taxes = label != Label::Tax && !(label == Label::Total && tax_included);
    of_taxes && is_in(TAX, words) || is_in(SUBTOTAL, words) && is_in(TOTAL, words)
}

pub(super) fn classify<'a>(words: impl Iterator<Item = &'a str>) -> Label {
    let words: Vec<&str> = words.collect();
    let plain = words.iter().map(|word| plain(word));
    let mut plain: Vec<String> = plain.filter(|word| !word.is_empty()).collect();
    if plain.len() >= 2 && plain[0] == "sub" && plain[1] == "total" {
        plain.splice(..2, ["subtotal".to_string()]);
    }
    let Some((_, label)) = KINDS.into_iter().find(|(list, _)| is_in(*list, &plain)) else {
        let damaged = words.iter().any(|word| is_damaged_summary(word));
        return if damaged {
            Label::Unclear
        } else {
            Label::Other
        };
    };
    let lists = || {
        KINDS
            .map(|(list, _)| list)
            .into_iter()
            .chain([FILLERS, INCLUDING])
    };
    let all_known = plain
        .iter()
        .all(|word| lists().any(|list| list.contains(word)));
    if all_known && !names_two_sums(&plain, label) {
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
    #[case("T0TAL", Label::Unclear)]
    #[case("SUBT0TAL", Label::Unclear)]
    #[case("1VA 16%", Label::Unclear)]
    #[case("TOTAL IVA", Label::Unclear)]
    #[case("Total IVA incluido", Label::Unclear)]
    #[case("Subtotal IVA", Label::Unclear)]
    #[case("Subtotal Total", Label::Unclear)]
    #[case("Pago IVA", Label::Unclear)]
    #[case("I.V.A.", Label::Tax)]
    #[case("taal incl. BTW:", Label::Unclear)]
    #[case("Cereal Total 500 g", Label::Unclear)]
    #[case("2 Leche entera 1 L", Label::Other)]
    #[case("", Label::Other)]
    fn reads_labels(#[case] text: &str, #[case] expected: Label) {
        assert_eq!(classify(text.split_whitespace()), expected);
    }
}
