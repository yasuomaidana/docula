//! The groups of digits in a text, as a person would read them: with any usual separator between them, with letters
//! directly at them, and with letters that OCR took for digits.

use crate::article::{is_amount, is_price, names_a_card};
use crate::card::is_date;
use std::ops::Range;

/// Blanks of any width and characters that nobody sees, but not the end of a line.
pub(crate) const BLANKS: &str = r"\p{Zs}\t\p{Cf}";
/// The hyphen, dashes of any length, the soft hyphen and the minus sign.
pub(crate) const DASHES: &str = r"\p{Pd}\x{AD}\x{2212}";

/// What stands between two groups that may belong together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Link {
    Blank,
    Dash,
    /// A point, comma, slash, underscore or the side of a box.
    Sign(char),
    /// Another sign, which stands between numbers that have nothing to do with each other too: `12:30`, `4500 + 1200`.
    Weak(char),
}

/// A group of digits.
#[derive(Clone)]
pub(crate) struct Group {
    pub range: Range<usize>,
    pub digits: String,
    /// How many of the digits stand in the text as a letter.
    pub misread: usize,
    /// Letters directly before or behind the digits that are no digits.
    pub is_glued: bool,
    /// What stands between the group before and this one. `None` when they do not belong together.
    pub link: Option<Link>,
    /// The name of a card stands between the group before and this one.
    pub is_behind_name: bool,
}

/// Whether letters at the edge of a group are read as digits where they look like some: `S555`, `411l`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edges {
    Letters,
    Digits,
}

/// One part of a text.
enum Token {
    Group(Group, Edge),
    /// The name of a card. It may stand between the parts of a number.
    CardName,
    /// A word, an amount or a date, which no card number goes across.
    Wall,
}

/// Whether letters stand directly before or behind a group.
#[derive(Clone, Copy, Default)]
struct Edge {
    before: bool,
    behind: bool,
}

/// The zeros of other scripts, each followed by its other digits: full-width, Arabic, Persian, Devanagari, Bengali,
/// Thai.
const ZEROS: [char; 6] = [
    '\u{FF10}', '\u{660}', '\u{6F0}', '\u{966}', '\u{9E6}', '\u{E50}',
];

/// The digit from 0 to 9 that this character is in any script.
fn digit(c: char) -> Option<char> {
    let of_script = |zero: &char| {
        let value = u32::from(c).checked_sub(u32::from(*zero))?;
        char::from_digit(value, 10)
    };
    if c.is_ascii() {
        c.is_ascii_digit().then_some(c)
    } else {
        ZEROS.iter().find_map(of_script)
    }
}

pub(crate) fn is_digit(c: char) -> bool {
    digit(c).is_some()
}

/// The digit that this character is, or that OCR takes for this letter.
fn look_alike(letter: char) -> Option<char> {
    if let Some(digit) = digit(letter) {
        return Some(digit);
    }
    Some(match letter {
        'O' | 'o' | 'Q' | 'D' => '0',
        'l' | 'I' | 'i' => '1',
        'Z' | 'z' => '2',
        'S' | 's' => '5',
        'G' | 'b' => '6',
        'B' => '8',
        'g' | 'q' => '9',
        _ => return None,
    })
}

/// All groups of digits in the text.
pub(crate) fn groups(text: &str, edges: Edges) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    // Where the text before the next group ends, when that group may belong to it.
    let mut open: Option<usize> = None;
    let mut signs = String::new();
    let mut is_behind_name = false;
    for (range, token) in tokens(text, edges) {
        let Some(end) = open else {
            open = follow(&mut groups, token, None, range.end);
            signs.clear();
            is_behind_name = false;
            continue;
        };
        signs += &text[end..range.start];
        if matches!(token, Token::CardName) {
            open = Some(range.end);
            is_behind_name = true;
            continue;
        }
        let link = link(&signs);
        signs.clear();
        let count = groups.len();
        open = follow(&mut groups, token, link, range.end);
        if let Some(group) = groups.get_mut(count) {
            group.is_behind_name = is_behind_name;
        }
        is_behind_name = false;
    }
    groups
}

/// Appends a group. Returns where it ends, when the next group may belong to it.
fn follow(groups: &mut Vec<Group>, token: Token, link: Option<Link>, end: usize) -> Option<usize> {
    let Token::Group(group, edge) = token else {
        return None;
    };
    let link = link.filter(|_| !edge.before);
    groups.push(Group { link, ..group });
    (!edge.behind).then_some(end)
}

/// How the text between two groups joins them.
fn link(between: &str) -> Option<Link> {
    let mut signs = between.chars().filter(|&c| !is_blank(c));
    let Some(first) = signs.next() else {
        return Some(Link::Blank);
    };
    if is_dash(first) {
        signs.all(is_dash).then_some(Link::Dash)
    } else {
        let is_bracket = |c: char| matches!(c, '(' | ')' | '[' | ']');
        let link = match first {
            '.' | ',' | '/' | '_' | '|' | '·' | '•' | '∙' => Link::Sign(first),
            ':' | ';' | '*' | '~' | '=' | '+' | '\'' | '’' | '\\' => Link::Weak(first),
            _ if is_bracket(first) => Link::Weak('('),
            _ => return None,
        };
        let is_same = |c| c == first || is_bracket(first) && is_bracket(c);
        signs.all(is_same).then_some(link)
    }
}

fn is_blank(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        )
}

fn is_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{AD}' | '\u{2010}'
            ..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

fn tokens(text: &str, edges: Edges) -> Vec<(Range<usize>, Token)> {
    let mut tokens = Vec::new();
    for word in runs(text, 0..text.len(), |c| !is_blank(c)) {
        let bare = text[word.clone()].trim_matches(|c: char| !c.is_alphanumeric());
        if is_price(&text[word.clone()]) || is_amount(bare) || is_price(bare) || is_date(bare) {
            tokens.push((word, Token::Wall));
            continue;
        }
        for part in runs(text, word, |c| c.is_alphanumeric()) {
            let token = token(text, part.clone(), edges);
            tokens.push((part, token));
        }
    }
    tokens
}

/// The longest parts of `text[within]` whose characters are all wanted.
fn runs(text: &str, within: Range<usize>, wanted: impl Fn(char) -> bool) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    let start = within.start;
    for (at, c) in text[within].char_indices().filter(|&(_, c)| wanted(c)) {
        let (at, end) = (start + at, start + at + c.len_utf8());
        match runs.last_mut() {
            Some(run) if run.end == at => run.end = end,
            _ => runs.push(at..end),
        }
    }
    runs
}

fn token(text: &str, range: Range<usize>, edges: Edges) -> Token {
    let word = &text[range.clone()];
    let Some(digits) = place_of_digits(word, edges) else {
        return if names_a_card(word) {
            Token::CardName
        } else {
            Token::Wall
        };
    };
    let letters = word[digits.clone()].chars();
    let Some(read) = letters.map(look_alike).collect::<Option<String>>() else {
        return Token::Wall;
    };
    let edge = Edge {
        before: digits.start > 0,
        behind: digits.end < word.len(),
    };
    let is_letter = |c: &char| !is_digit(*c);
    let group = Group {
        misread: word[digits.clone()].chars().filter(is_letter).count(),
        range: range.start + digits.start..range.start + digits.end,
        digits: read,
        is_glued: edge.before || edge.behind,
        link: None,
        is_behind_name: false,
    };
    Token::Group(group, edge)
}

/// From the first to the last digit of the word, with the letters beside them that look like digits when the edges are
/// read so. A word of zeros or ones only can be all letters.
fn place_of_digits(word: &str, edges: Edges) -> Option<Range<usize>> {
    let is_read = edges == Edges::Digits;
    let (Some(first), Some(last)) = (word.find(is_digit), word.rfind(is_digit)) else {
        let is_row = word.len() > 2 && word.chars().all(|c| matches!(c, 'O' | 'o' | 'l' | 'I'));
        return (is_read && is_row).then_some(0..word.len());
    };
    let last = last + word[last..].chars().next().map_or(0, char::len_utf8);
    let (before, behind) = (&word[..first], &word[last..]);
    let is_other = |c: char| look_alike(c).is_none();
    if is_read {
        let start = before.char_indices().rfind(|&(_, c)| is_other(c));
        let start = start.map_or(0, |(at, c)| at + c.len_utf8());
        let end = behind.find(is_other).unwrap_or(behind.len());
        Some(start..last + end)
    } else {
        Some(first..last)
    }
}
