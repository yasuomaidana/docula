//! What the words in front of an amount say it is.

use super::amount::is_currency;
use super::harmless::is_masked_card;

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
pub(super) struct Words(pub &'static str);

impl Words {
    pub fn iter(self) -> impl Iterator<Item = &'static str> {
        self.0.split_whitespace()
    }

    pub fn contains(self, word: &str) -> bool {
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
    "efectivo cash cambio change tarjeta card visa mastercard credito debito debit pago balance \
    aanbetaald openstaand entspricht bar geg gegeben ruckgeld rueckgeld propina tip",
);
const CARDS: Words =
    Words("tarjeta card visa mastercard amex credito credit debito debit maestro girocard");
/// Words that may stand beside the ending of a card number: `Forma de pago: Tarjeta bancaria ****1234`.
const BESIDE_CARDS: Words = Words(
    "pago pagado paid payment forma metodo method type con with por su your bancaria no nr num numero number de \
    euro mn",
);
/// Words of an amount that may stand beside an address or behind a label: `Flete 150 Centro`, `Mesa | 45 | Servicio`.
/// In front of a label no such word is needed, see [`is_harmless`](super::harmless::is_harmless).
const MONEY_ROWS: Words = Words(
    "envio entrega flete delivery servicio service descuento discount rabatt recargo vale importe amount betrag monto \
    precio price preis",
);
/// Words that may accompany the above without changing the meaning.
const FILLERS: Words = Words(
    "al amount betrag de del due en euro gran grand importe in neto pagar sales su trasladado zu \
    zahlen mxn usd eur chf mn",
);

/// Lower-case letters of a word without accents; anything else is dropped.
pub(super) fn plain(word: &str) -> String {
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

/// True when all words are those of a table heading, or a currency above the prices.
pub(super) fn is_heading<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let has_letters = |word: &&str| word.contains(char::is_alphabetic);
    let mut words = words.filter(has_letters).peekable();
    words.peek().is_some() && words.all(|word| is_currency(word) || HEADINGS.contains(&plain(word)))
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

/// Whether a word is the name of a payment card.
pub(super) fn names_card(word: &str) -> bool {
    CARDS.contains(&plain(word))
}

pub(super) fn names_total(word: &str) -> bool {
    TOTAL.contains(&plain(word))
}

/// Whether a word may stand on the row of a card number.
pub(super) fn is_beside_card(word: &str) -> bool {
    names_card(word) || is_currency(word) || BESIDE_CARDS.contains(&plain(word))
}

/// Whether a word says that a number on its row may be money. "Bar" is as often the place as cash.
pub(super) fn names_money(word: &str) -> bool {
    let word = plain(word);
    let mut lists = [SUBTOTAL, TAX, TOTAL, PAYMENT, CARDS, MONEY_ROWS].into_iter();
    word != "bar" && lists.any(|list| list.contains(&word))
}

/// The names of taxes in a text: "iva" for `IVA 16%`, nothing for `16%`.
pub(super) fn tax_name(text: &str) -> String {
    let names = text.split_whitespace().filter(|word| names_tax(word));
    names.map(plain).collect()
}

/// Whether a word is the name of a tax.
pub(super) fn names_tax(word: &str) -> bool {
    TAX.contains(&plain(word))
}

pub(super) fn classify<'a>(words: impl Iterator<Item = &'a str>) -> Label {
    let words: Vec<&str> = words.filter(|word| !is_masked_card(word)).collect();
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
    // Alone, the "a" of "a pagar" may be a digit.
    let in_phrase =
        |i: usize| plain[i] == "a" && plain.get(i + 1).is_some_and(|next| next == "pagar");
    let all_known =
        (0..plain.len()).all(|i| in_phrase(i) || lists().any(|list| list.contains(&plain[i])));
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
    #[case("TOTAL A", Label::Unclear)]
    #[case("GRAN TOTAL", Label::Total)]
    #[case("Total incl. BTW:", Label::Total)]
    #[case("Tarjeta de Crédito", Label::Payment)]
    #[case("Balance Due", Label::Payment)]
    #[case("VISA XXXXXXXX1234", Label::Payment)]
    #[case("Rückgeld BAR EUR", Label::Payment)]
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
