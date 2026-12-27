//! Recognising the numbers outside the items that are no amounts.
//!
//! Everything else that holds a digit, a currency or a sign beside a cell may be an amount that was misread, whatever
//! it looks like, and a person has to see it.

mod address;
pub(super) mod printed_ids;

use super::amount::is_currency;
use super::labels::{
    Words, is_beside_card, is_heading, names_card, names_money, names_tax, names_total, plain,
};
use super::leftovers::{SIGNS, digit, is_misread_number, is_rate, sign_beside_cell};
use super::rows::Word;
use address::{
    is_town, postcode, street, street_in_quarter, street_with_number_first, town_with_state,
};
use printed_ids::{date_in_words, find_date, is_time};

/// Words before a number that identifies something: `Orden: A-004512`, `Caja | 3`.
const FIELDS: Words = Words(
    "caja cajero mesero turno mesa terminal sucursal suc tienda nota pedido orden order invoice \
    po receipt recibo aprobacion autorizacion aut auth approval referencia ref operacion transaccion transaction \
    trx afiliacion lote cliente serie rech rechnung rechnr rechnungsnr rechnungsnummer bonnr beleg belegnr kasse \
    tisch tafel table register store clerk server aid tid \
    tda check guests personas bomba",
);
/// Codes of Mexican supermarkets, `OP# 00004512 TE# 012`.
const CODES: Words = Words("op te tr");
/// Words before the number of the receipt or invoice.
const FOLIOS: Words = Words("folio factura ticket");
const TAX_IDS: Words =
    Words("rfc nif cif uid stnr ustid ustidnr steuernr steuernummer btwnr mwstnr ein");
const PHONES: Words =
    Words("tel telefono telefon telefoon fax telefax phone cell mobile whatsapp llamenos");
const TIMES: Words = Words("hora horario time tijd zeit uhrzeit heure");
const AFTER_TIMES: Words = Words("am pm h hrs hr uhr");
const ARTICLES: Words = Words("articulos items artikel");
const COUNTED: Words = Words("articulos items piezas productos products artikel");
const MONEY: Words = Words("pesos dolares euros francos");
const CURRENCY: Words = Words("moneda currency waehrung wahrung");
const DAYS: Words = Words("days dias tage tagen dagen jours");
/// Words that announce a number, in front of the name of a field or behind it: `No. de ticket 4512`, `Ticket No. 4512`.
const NUMBERING: Words = Words("no nr num numero number nummer id de del code codigo");
/// Other words between the name of a field and its number: `Folio venta 4512`.
const LINKS: Words = Words("fiscal venta ticket tasa sold vendidos");

/// Recognises something at the start of the words, and says how many of them it takes.
type Recogniser = fn(&[Word]) -> Option<usize>;

/// What has a form of its own, whatever else is on the row.
const BY_FORM: [Recogniser; 9] = [
    web,
    date,
    time,
    phone,
    tax_id,
    days,
    tax_rate,
    cents_in_words,
    town_with_state,
];

/// What a word beside the number shows, wherever it stands: a town or something else may be in front.
const ADDRESSES: [Recogniser; 3] = [postcode, street, street_with_number_first];

/// Labels that explain a number only where nothing unknown stands in front of them.
const LABELS: [Recogniser; 2] = [field, count];

/// Whether nothing on a row without a readable amount can be one that was misread. A postcode in front of its town is
/// only recognised `in_header`, because an article can look the same.
///
/// The label of a number counts only at the start of the row, or directly behind something recognised or a word such as
/// "No.". Behind any other word, `Consumo mesa | 450`, the number may belong to that word. The label of a second column
/// needs the sign `#`: `BILL TO | INVOICE # | US-001`. On a row that names money neither a label nor an address
/// explains a number.
pub(super) fn is_harmless(words: &[Word], in_header: bool) -> bool {
    let tokens: Vec<Word> = words.iter().flat_map(split_label).collect();
    if has_trace_of_amount(words) {
        return false;
    }
    let is_of_money = tokens.iter().any(|word| names_money(word.text));
    let shows_card = shows_card(&tokens);
    let recognise = |at: usize, is_explained: bool| {
        let starts_cell = at == 0 || tokens[at - 1].span != tokens[at].span;
        let rest = &tokens[at..];
        let is_label = is_explained || starts_cell && has_number_sign(rest);
        let by_word = [
            (true, &ADDRESSES[..]),
            (starts_cell, &[street_in_quarter]),
            (is_label, &LABELS),
        ];
        let by_word = by_word
            .into_iter()
            .filter(|(applies, _)| *applies && !is_of_money);
        BY_FORM
            .iter()
            .chain(by_word.flat_map(|(_, recognisers)| recognisers))
            .find_map(|recognise| recognise(rest))
            .or_else(|| card(rest).filter(|_| shows_card))
            .or_else(|| total_count(rest))
    };
    let mut at = usize::from(in_header && is_town(&tokens));
    // Whether nothing unknown stands directly in front.
    let mut is_explained = true;
    while let Some(word) = tokens.get(at) {
        if let Some(taken) = recognise(at, is_explained) {
            at += taken;
            is_explained = true;
        } else if may_be_number(word.text) {
            return false;
        } else {
            at += 1;
            is_explained &= leads_to_label(word, tokens.get(at));
        }
    }
    true
}

/// Whether the first word is followed by `#`, which stands before no amount.
fn has_number_sign(words: &[Word]) -> bool {
    let next = words.get(1).is_some_and(|next| next.text == "#");
    next || words.first().is_some_and(|word| word.text.ends_with('#'))
}

/// Whether a label may follow this word as if it stood at the start: a mark, a word such as "No.", or the place in
/// `Bar | Tisch 7`. In `Bar Kasse | 50` the "Bar" is cash.
fn leads_to_label(word: &Word, next: Option<&Word>) -> bool {
    let name = plain(word.text);
    let is_place = || name == "bar" && next.is_some_and(|next| next.span != word.span);
    name.is_empty() || NUMBERING.contains(&name) || is_place()
}

/// Whether a word holds a digit or a currency sign, or letters where the cents would be: `S.OO`.
pub(super) fn may_be_number(word: &str) -> bool {
    let is_digit = |c: char| c.is_alphanumeric() && digit(c).is_some();
    let cents = |(_, end): (&str, &str)| end.chars().count() == 2 && end.chars().all(is_digit);
    word.contains(char::is_numeric)
        || word.contains(SIGNS)
        || word
            .rsplit_once(|c: char| !c.is_alphanumeric())
            .is_some_and(cents)
}

/// Splits a label from the number joined to it: `Folio:A-004512`, `No.12`, `#40`.
fn split_label<'a>(word: &Word<'a>) -> impl Iterator<Item = Word<'a>> + use<'a> {
    let text = word.text;
    let bytes = text.as_bytes();
    let joins = |&(i, c): &(usize, char)| {
        let after_letter =
            i > 0 && (bytes[i - 1].is_ascii_alphabetic() || c == ':' && bytes[i - 1] == b'.');
        let next = bytes.get(i + 1).copied().unwrap_or_default();
        match c {
            ':' => after_letter && next.is_ascii_alphanumeric(),
            '.' => after_letter && next.is_ascii_digit(),
            '#' => (after_letter || i == 0) && next.is_ascii_digit(),
            _ => false,
        }
    };
    let end = text.char_indices().find(joins).filter(|_| !is_web(text));
    let (label, number) = text.split_at(end.map_or(text.len(), |(i, _)| i + 1));
    let parts = [label, number].into_iter().filter(|part| !part.is_empty());
    let span = word.span;
    parts.map(move |text| Word { text, span })
}

fn is_digits(word: &str, lengths: std::ops::RangeInclusive<usize>) -> bool {
    lengths.contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit())
}

fn count_digits(word: &str) -> usize {
    word.bytes().filter(u8::is_ascii_digit).count()
}

/// The words at the start that stand in one span.
fn first_cell<'s, 'a>(words: &'s [Word<'a>]) -> &'s [Word<'a>] {
    words
        .chunk_by(|a, b| a.span == b.span)
        .next()
        .unwrap_or_default()
}

/// Whether a sign, a currency or letters that look like digits stand where an amount or a part of it would, although the
/// row holds no digit there: `Descuento | -`, `Queso | MXN`, `Queso | lO`.
pub(super) fn has_trace_of_amount(words: &[Word]) -> bool {
    sign_beside_cell(words) || currency_beside_cell(words) || look_alike_ends_cell(words)
}

/// Whether a currency code stands at the edge of a cell. In a table heading it has no number to belong to.
fn currency_beside_cell(words: &[Word]) -> bool {
    let code = |word: &Word| is_currency(word.text.trim_matches(['(', ')']));
    let is_edge = |cell: &[Word]| cell.first().is_some_and(code) || cell.last().is_some_and(code);
    let is_explained = |word: &Word| {
        let word = plain(word.text);
        MONEY.contains(&word) || CURRENCY.contains(&word)
    };
    let is_heading = is_heading(words.iter().map(|word| word.text))
        && !words.iter().any(|word| count_digits(word.text) > 0);
    words.chunk_by(|a, b| a.span == b.span).any(is_edge)
        && !words.iter().any(is_explained)
        && !is_heading
}

/// Whether a cell ends in a word made only of letters that look like digits, with something else on the row. Small
/// letters other than `l` make it a word, as in "Mercado Sol".
fn look_alike_ends_cell(words: &[Word]) -> bool {
    let mut cells = words.chunk_by(|a, b| a.span == b.span);
    let is_number =
        |word: &Word| is_misread_number(word.text) && !word.text.contains(['o', 'i', 's', 'z']);
    let ends_so = |cell: &[Word]| cell.last().is_some_and(is_number);
    words.len() > 1 && cells.any(ends_so)
}

/// How many words such as "No." or a colon stand at the start.
fn count_links(words: &[Word]) -> usize {
    let is_link = |word: &&Word| {
        let name = plain(word.text);
        let is_known = NUMBERING.contains(&name) || LINKS.contains(&name);
        is_known && count_digits(word.text) == 0 || matches!(word.text, ":" | "#")
    };
    words.iter().take_while(is_link).count()
}

/// Where the number after a label from `labels` stands: behind words such as "No." and a colon.
fn labelled(words: &[Word], labels: Words) -> Option<usize> {
    let (label, rest) = words.split_first()?;
    let links = count_links(rest);
    (labels.contains(&plain(label.text)) && links < rest.len()).then_some(1 + links)
}

fn web(words: &[Word]) -> Option<usize> {
    is_web(words.first()?.text).then_some(1)
}

fn is_web(word: &str) -> bool {
    const ENDINGS: Words = Words("com mx net org ch de at nl es eu info shop us uk fr");
    let after_at = word.split_once('@').map(|(_, domain)| domain);
    let host = word.split('/').next().unwrap_or(word);
    let known = host
        .rsplit_once('.')
        .is_some_and(|(_, end)| ENDINGS.contains(&end.to_lowercase()));
    let starts_with_letter = |text: &str| text.starts_with(char::is_alphabetic);
    match after_at {
        // The name of an account, `@tienda24`, or a mail address.
        Some(domain) if word.starts_with('@') => {
            domain.chars().take_while(|c| c.is_alphabetic()).count() > 2
        }
        Some(domain) => starts_with_letter(domain) && known,
        None => {
            starts_with_letter(word) && (known || word.contains("://") || word.starts_with("www."))
        }
    }
}

/// A date, and the time printed beside it.
fn date(words: &[Word]) -> Option<usize> {
    let first = words.first()?.text;
    let (taken, joined) = match find_date(first) {
        Some(date) => (
            1,
            first[date.len()..].trim_start_matches(['/', ',', 'T', '-']),
        ),
        None => (date_in_words(words.iter().map(|word| word.text))?, ""),
    };
    if !joined.is_empty() {
        return is_time(joined).then_some(taken);
    }
    Some(taken + clock(&words[taken..]).unwrap_or(0))
}

/// A time with the word behind it: `12:37 pm`.
fn clock(words: &[Word]) -> Option<usize> {
    let first = words.first().filter(|word| is_time(word.text))?;
    let unit = words.get(1).filter(|unit| unit.span == first.span);
    let has_unit = unit.is_some_and(|unit| AFTER_TIMES.contains(&plain(unit.text)));
    Some(1 + usize::from(has_unit))
}

/// A time that something shows to be one, because `7:00` may be a price: a label, seconds, a unit or a date.
fn time(words: &[Word]) -> Option<usize> {
    if let Some(at) = labelled(words, TIMES) {
        return Some(at + clock(&words[at..])?);
    }
    let taken = clock(words)?;
    let has_seconds = words[0].text.matches(':').count() == 2;
    let has_date = || date(&words[taken..]).is_some();
    (taken == 2 || has_seconds || has_date()).then_some(taken)
}

/// The last digits of a card number: `****1234` or `XXXX XXXX 1234`.
fn card(words: &[Word]) -> Option<usize> {
    let cell = first_cell(words);
    let masks = cell.iter().take_while(|word| is_mask(word.text)).count();
    if masks == 0 {
        return is_masked_card(cell.first()?.text).then_some(1);
    }
    let ending = cell.get(masks)?.text;
    (is_digits(ending, 4..=4) || is_masked_card(ending)).then_some(masks + 1)
}

/// Whether a masked number on this row is that of a card: every other word may stand beside one, and the row names a
/// card or shows the number in groups, `XXXX XXXX XXXX 1234`.
pub(super) fn shows_card(words: &[Word]) -> bool {
    let is_masked = |word: &Word| is_mask(word.text) || is_masked_card(word.text);
    let is_known = |word: &Word| {
        is_masked(word) || !word.text.contains(char::is_alphabetic) || is_beside_card(word.text)
    };
    let groups = words.iter().filter(|word| is_masked(word));
    let has_groups = groups.clone().count() > 1
        && groups.map(|word| word.text.chars().count()).sum::<usize>() >= 8;
    words.iter().all(is_known) && (has_groups || words.iter().any(|word| names_card(word.text)))
}

fn is_mask(word: &str) -> bool {
    word.len() > 1 && word.chars().all(|c| "*xX•#".contains(c))
}

pub(super) fn is_masked_card(word: &str) -> bool {
    word.char_indices()
        .rev()
        .nth(3)
        .is_some_and(|(at, _)| is_mask(&word[..at]) && is_digits(&word[at..], 4..=4))
}

/// A phone number behind its label, or one with the form of an American or an international number.
fn phone(words: &[Word]) -> Option<usize> {
    let at = labelled(words, PHONES);
    let number = first_cell(&words[at.unwrap_or(0)..]);
    let is_part = |word: &&Word| {
        word.text
            .chars()
            .all(|c| c.is_ascii_digit() || "+()-./".contains(c))
    };
    // A number with ten digits is whole, or with eleven after a country code.
    let whole = if number.first()?.text.starts_with('+') {
        11
    } else {
        10
    };
    let mut digits = 0;
    let is_open = |word: &&Word| {
        let was_open = digits < whole;
        digits += count_digits(word.text);
        was_open
    };
    let length = number
        .iter()
        .take_while(is_part)
        .take_while(is_open)
        .count();
    let text: Vec<&str> = number[..length].iter().map(|word| word.text).collect();
    let text = text.join(" ");
    let groups = text.split(|c: char| !c.is_ascii_digit());
    let groups: Vec<usize> = groups.map(str::len).filter(|&length| length > 0).collect();
    let digits: usize = groups.iter().sum();
    let has_form =
        text.starts_with('+') && digits >= 10 || matches!(*groups, [3, 3, 4] | [1, 3, 3, 4]);
    let fits = (7..=15).contains(&digits) && !text.starts_with('-') && (at.is_some() || has_form);
    fits.then_some(at.unwrap_or(0) + length)
}

/// A tax number, `RFC: XAXX010101000` or `MwSt Nr.: 430 234`. The name of a tax needs a word such as "No." behind it.
fn tax_id(words: &[Word]) -> Option<usize> {
    let after_tax = || {
        let links = count_links(&words[1..]);
        (names_tax(words[0].text) && links > 0).then_some(1 + links)
    };
    let at = labelled(words, TAX_IDS).or_else(after_tax)?;
    let (first, more) = first_cell(words.get(at..)?).split_first()?;
    let groups = more.iter().take_while(|word| is_digits(word.text, 3..=3));
    let taken = 1 + groups.count();
    let digits: usize = words[at..at + taken]
        .iter()
        .map(|word| count_digits(word.text))
        .sum();
    (is_id(first.text) && digits >= 6).then_some(at + taken)
}

/// A number that identifies something, by its label, or because no price has ten digits.
fn field(words: &[Word]) -> Option<usize> {
    if is_digits(words.first()?.text, 10..=40) {
        return Some(1);
    }
    // Without the mark, "Té | 45" is a drink.
    let has_mark = words[0].text.ends_with(['#', ':']);
    let at = labelled(words, FIELDS)
        .or_else(|| labelled(words, FOLIOS))
        .or_else(|| labelled(words, CODES).filter(|_| has_mark))?;
    is_id(words[at].text).then_some(at + 1)
}

/// The number of the receipt or invoice.
pub(super) fn find_folio<'a>(label: &[Word<'a>]) -> Option<&'a str> {
    let tokens: Vec<Word<'a>> = label.iter().flat_map(split_label).collect();
    let numbers = (0..tokens.len()).filter_map(|i| Some(i + labelled(&tokens[i..], FOLIOS)?));
    let mut numbers = numbers.map(|at| tokens[at].text);
    numbers.find(|number| is_id(number))
}

/// Letters, digits, dashes and slashes. Points only in a long number, `25.14788`, that does not end in cents.
fn is_id(word: &str) -> bool {
    let is_alphanumeric = |c: char| c.is_ascii_alphanumeric();
    let has_points = word.contains('.');
    let ends_in_cents = word.rsplit('.').next().is_some_and(|end| end.len() < 3);
    count_digits(word) > 0
        && word.starts_with(is_alphanumeric)
        && word.ends_with(is_alphanumeric)
        && word
            .chars()
            .all(|c| is_alphanumeric(c) || "-/.".contains(c))
        && (!has_points || count_digits(word) >= 7 && !ends_in_cents)
}

/// The number of articles: `Artículos | 3` or `3 artículos`.
fn count(words: &[Word]) -> Option<usize> {
    let is_count = |word: &Word| is_digits(word.text, 1..=3);
    if let Some(at) = labelled(words, COUNTED) {
        return is_count(&words[at]).then_some(at + 1);
    }
    let [number, counted, ..] = words else {
        return None;
    };
    (is_count(number) && COUNTED.contains(&plain(counted.text))).then_some(2)
}

/// `TOTAL ARTICULOS 3`: the one count on a row that names money.
fn total_count(words: &[Word]) -> Option<usize> {
    let counted = words.get(1)?;
    let is_total = names_total(words[0].text) && ARTICLES.contains(&plain(counted.text));
    is_total.then(|| Some(1 + count(&words[1..])?)).flatten()
}

/// `15 days`.
fn days(words: &[Word]) -> Option<usize> {
    let [number, unit, ..] = words else {
        return None;
    };
    (is_digits(number.text, 1..=3) && DAYS.contains(&plain(unit.text))).then_some(2)
}

/// The rate beside the name of a tax: `IVA 16%`, `7.6 % MwSt`.
fn tax_rate(words: &[Word]) -> Option<usize> {
    let rate = |words: &[Word]| match words {
        [rate, ..] if is_rate(rate.text) && count_digits(rate.text) > 0 => {
            let core = rate
                .text
                .trim_start_matches('(')
                .trim_end_matches([')', ':', '%']);
            core.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
                .then_some(1)
        }
        [number, sign, ..] if sign.text.starts_with('%') => {
            is_digits(number.text, 1..=2).then_some(2)
        }
        _ => None,
    };
    if names_tax(words.first()?.text) {
        let links = count_links(&words[1..]);
        return Some(1 + links + rate(&words[1 + links..])?);
    }
    let taken = rate(words)?;
    names_tax(words.get(taken)?.text).then_some(taken + 1)
}

/// The cents of an amount in words: `CINCO PESOS 00/100 M.N.`
fn cents_in_words(words: &[Word]) -> Option<usize> {
    let [money, cents, ..] = words else {
        return None;
    };
    let (number, _) = cents.text.split_once("/100")?;
    (MONEY.contains(&plain(money.text)) && is_digits(number, 2..=2)).then_some(2)
}
