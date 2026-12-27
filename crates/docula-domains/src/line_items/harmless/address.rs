//! Streets and towns with their numbers.

use super::{NUMBERING, count_digits, first_cell, is_digits, is_id, labelled, may_be_number};
use crate::line_items::labels::{Words, plain};
use crate::line_items::rows::Word;

/// Street words in front of the number, and behind it.
const STREETS: Words =
    Words("av avenida avda calle calz calzada blvd boulevard carretera prol paseo");
const STREETS_BEHIND: Words =
    Words("street st road rd avenue ave lane ln drive dr square sq boulevard blvd court ct way");
/// Parts of a town, behind the number of the house.
const QUARTERS: Words = Words("col nte sur pte ote centro");
const POSTCODES: Words = Words("cp plz zip");
/// Endings of street names: `Hauptstraße 12`.
const STREET_ENDINGS: Words = Words("strasse straße str straat gasse allee platz weg laan");

/// `120`, `120,` or `12a`, not `07`.
fn is_house_number(word: &str) -> bool {
    let number = word.trim_end_matches(',');
    let number = number
        .strip_suffix(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(number);
    is_digits(number, 1..=5) && !number.starts_with('0')
}

/// A street in front of its number, with what follows in the cell: `Av. Benito Juárez 120, Col. Centro`.
pub(super) fn street(words: &[Word]) -> Option<usize> {
    let name = plain(words.first()?.text);
    if STREETS.contains(&name) {
        // Words stand between two numbers, "Calle 5 de Mayo 12", or the second may be a price.
        let cell = first_cell(words);
        let belongs = |(i, word): &(usize, &Word)| {
            let after_word = *i > 0 && cell[i - 1].text.contains(char::is_alphabetic);
            !may_be_number(word.text) || after_word && is_house_number(word.text)
        };
        return Some(cell.iter().enumerate().take_while(belongs).count());
    }
    // "Einweg 25" is a bottle, not a street.
    let is_street = !matches!(name.as_str(), "einweg" | "mehrweg")
        && STREET_ENDINGS.iter().any(|ending| name.ends_with(ending));
    let number = first_cell(words).get(1)?;
    (is_street && is_house_number(number.text)).then_some(2)
}

/// A cell with a street known by the quarter directly behind its number: `EDISON 1235 NTE COL TALLERES` or
/// `Hidalgo No. 45 Centro`. Without "No." the number needs three digits, because `Queso 45 Centro` may be an article.
/// `Queso 450 Centro` cannot be told from an address.
pub(super) fn street_in_quarter(words: &[Word]) -> Option<usize> {
    let cell = first_cell(words);
    let number = cell.iter().position(|word| may_be_number(word.text))?;
    let before = cell[..number].last()?;
    let is_number = is_house_number(cell[number].text)
        && (count_digits(cell[number].text) > 2 || NUMBERING.contains(&plain(before.text)));
    let quarter = plain(cell.get(number + 1)?.text);
    (is_number && QUARTERS.contains(&quarter)).then_some(number + 2)
}

/// `C.P. 76000`. A town stands in front of it, so it counts anywhere on a row.
pub(super) fn postcode(words: &[Word]) -> Option<usize> {
    let at = labelled(words, POSTCODES)?;
    let code = words[at].text;
    (is_id(code) && count_digits(code) >= 4).then_some(at + 1)
}

/// `1912 Harvest Lane`, also with the number joined to the name.
pub(super) fn street_with_number_first(words: &[Word]) -> Option<usize> {
    let cell = first_cell(words);
    let first = cell.first()?.text;
    let digits = first.bytes().take_while(u8::is_ascii_digit).count();
    let (number, joined) = first.split_at(digits);
    let is_joined = joined.len() > 2 && joined.chars().all(char::is_alphabetic);
    // One word of the name stands between the number and "Lane".
    let name = if is_joined { 1 } else { 2 };
    let is_street = |word: &Word| STREETS_BEHIND.contains(&plain(word.text));
    let end = cell.iter().skip(name).position(is_street)? + name + 1;
    let ends_there = end == cell.len() || cell[end - 1].text.ends_with(',');
    let is_name = !cell[1..end].iter().any(|word| may_be_number(word.text));
    let has_number = is_house_number(if is_joined { number } else { first });
    (has_number && is_name && ends_there).then_some(end)
}

/// `York, NY 12210`
pub(super) fn town_with_state(words: &[Word]) -> Option<usize> {
    let [town, state, code, ..] = first_cell(words) else {
        return None;
    };
    let is_state = state.text.len() == 2 && state.text.bytes().all(|b| b.is_ascii_uppercase());
    let has_comma = town.text.ends_with(',') && !may_be_number(town.text);
    (has_comma && is_state && is_digits(code.text, 5..=5)).then_some(3)
}

/// `3818 Grindelwald`, alone on its row.
pub(super) fn is_town(words: &[Word]) -> bool {
    let [code, town, ..] = first_cell(words) else {
        return false;
    };
    first_cell(words).len() == words.len()
        && is_digits(code.text, 4..=5)
        && town.text.starts_with(char::is_uppercase)
}
