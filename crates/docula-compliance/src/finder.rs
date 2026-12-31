//! Finds card numbers in every way of writing them that the regular expression of the default pattern cannot see.
//!
//! That expression censors any 13 to 16 digits with blanks or dashes between them. Here a number needs more: it begins
//! like a card and passes the check of card numbers, or it stands in the groups of a card. So the numbers a business
//! needs stay.

use crate::article::names_a_card;
use crate::business::{ibans, is_clabe, names_a_clabe, uuids};
use crate::card::{CARD_LENGTHS, CARD_PREFIX, is_ean, passes_luhn};
use crate::digits::{Edges, Group, Link, groups, is_digit};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// More letters than these are not taken for digits when the number fails the check.
const MAX_MISREAD: usize = 2;

/// The first digits that issuers of cards use, by the length of the number. Below 16 digits only the usual ones of
/// Maestro are in it, because a quantity in front of an article number would look like the others.
static ISSUED: LazyLock<Regex> = LazyLock::new(|| {
    let maestro = "5018|5020|5038|5893|6304|6759|676[1-3]";
    let long = "3[05689]|5[0678]|6";
    let by_length = [
        (13, format!("4|{maestro}")),
        (14, format!("3[0689]|{maestro}")),
        (15, format!("3[47]|{maestro}")),
        (16, format!("4|5|2[2-7]|8[12]|9792|{long}")),
        (17, format!("220[0-4]|{long}")),
        (18, format!("220[0-4]|{long}")),
        (19, format!("4|220[0-4]|{long}")),
    ];
    let ways = by_length.map(|(length, first)| format!("{length}:(?:{first})"));
    Regex::new(&format!("^(?:{})", ways.join("|"))).expect("static regex is valid")
});

/// A number that is a card number, or may be one.
pub(crate) struct Found {
    pub range: Range<usize>,
    /// It is no other number and has no misread digit.
    pub is_sure: bool,
    /// It begins like a card of its length and passes the check of card numbers.
    pub passes: bool,
    /// It stands in one group, in the groups of a card, or each digit on its own.
    pub is_usual: bool,
    /// No other digits stand directly before or behind it.
    pub is_whole: bool,
}

/// Whether the digits begin like a card of their length and pass the check of card numbers.
pub(crate) fn is_card_number(digits: &str) -> bool {
    ISSUED.is_match(&format!("{}:{digits}", digits.len())) && passes_luhn(digits)
}

/// The card numbers in the text, sure and doubtful ones.
pub(crate) fn find(text: &str) -> Vec<Found> {
    find_near(text, false)
}

/// Like [`find`]. `is_card_named` says whether the name of a card stands near the text.
pub(crate) fn find_near(text: &str, is_card_named: bool) -> Vec<Found> {
    // At most half of the digits are read as letters.
    let digits = text.chars().filter(|c| is_digit(*c)).count();
    if 2 * digits < *CARD_LENGTHS.start() {
        return Vec::new();
    }
    let others = [uuids(text), ibans(text)].concat();
    let names = Names {
        card: is_card_named || names_a_card(text),
        clabe: names_a_clabe(text),
    };
    let mut found = Vec::new();
    for edges in [Edges::Letters, Edges::Digits] {
        let groups = groups(text, edges);
        for run in groups.chunk_by(|_, next| next.link.is_some()) {
            find_in_run(run, &names, &mut found);
        }
    }
    found.retain(|number| !others.iter().any(|other| contains(other, &number.range)));
    let sure = found.iter().filter(|number| number.is_sure);
    let sure = in_order(sure.map(|number| number.range.clone()).collect());
    found.retain(|number| number.is_sure || !holds_part_of(&sure, &number.range));
    found
}

/// The ranges from first to last, those that overlap as one.
pub(crate) fn in_order(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if overlaps(last, &range) => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

/// Whether one of these ranges, which are [`in_order`], overlaps `range`.
fn holds_part_of(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    let next = ranges.partition_point(|other| other.end <= range.start);
    ranges.get(next).is_some_and(|other| overlaps(other, range))
}

pub(crate) fn contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

pub(crate) fn overlaps(one: &Range<usize>, other: &Range<usize>) -> bool {
    one.start < other.end && other.start < one.end
}

/// What the text speaks of.
struct Names {
    card: bool,
    clabe: bool,
}

/// Looks at all groups side by side that have the length of a card number together.
fn find_in_run(run: &[Group], names: &Names, found: &mut Vec<Found>) {
    for first in 0..run.len() {
        let mut digits = String::new();
        for last in first..run.len() {
            digits += &run[last].digits;
            if digits.len() > *CARD_LENGTHS.end() {
                break;
            }
            if CARD_LENGTHS.contains(&digits.len())
                && let Some(number) = judge(&run[first..=last], &digits, names)
            {
                found.push(Found {
                    is_whole: !is_joined(run.get(first)) && !is_joined(run.get(last + 1)),
                    ..number
                });
            }
        }
    }
}

/// Whether this group belongs to the one before it. Behind the name of a card, or of its code, another number begins.
fn is_joined(group: Option<&Group>) -> bool {
    let group = group.filter(|group| !group.is_behind_name);
    !matches!(
        group.and_then(|group| group.link),
        None | Some(Link::Weak(_))
    )
}

fn judge(groups: &[Group], digits: &str, names: &Names) -> Option<Found> {
    let form = Form::of(groups);
    let is_account = (form.is_solid || form.is_in_boxes) && is_clabe(digits);
    let passes = is_card_number(digits);
    let is_named_account = is_account && names.clabe && !(passes && names.card);
    let is_card = if passes {
        form.is_of_a_number(digits.len())
    } else {
        form.is_of_a_misread_card(names) && CARD_PREFIX.is_match(digits)
    };
    if is_named_account || !is_card {
        return None;
    }
    let is_other = is_account || form.is_solid && is_ean(digits);
    Some(Found {
        range: groups[0].range.start..groups[groups.len() - 1].range.end,
        is_sure: passes && form.is_clear(names) && !is_other,
        passes,
        is_usual: form.is_usual(),
        is_whole: false,
    })
}

/// How the digits are written.
struct Form {
    /// In one piece.
    is_solid: bool,
    is_in_card_groups: bool,
    /// Each digit on its own.
    is_in_boxes: bool,
    has_one_separator: bool,
    misread: usize,
    is_glued: bool,
    /// With signs that stand between other numbers too.
    is_weak: bool,
}

impl Form {
    fn of(groups: &[Group]) -> Self {
        Self {
            is_solid: groups.len() == 1,
            is_in_card_groups: has_card_groups(groups),
            is_in_boxes: groups.len() > 1 && groups.iter().all(|group| group.digits.len() == 1),
            has_one_separator: has_one_separator(groups),
            misread: groups.iter().map(|group| group.misread).sum(),
            is_glued: groups.iter().any(|group| group.is_glued),
            is_weak: links(groups).any(|link| matches!(link, Some(Link::Weak(_)))),
        }
    }

    fn is_usual(&self) -> bool {
        self.is_solid || self.is_in_card_groups || self.is_in_boxes
    }

    /// Whether a number that passes the check of card numbers can be one in this form.
    fn is_of_a_number(&self, length: usize) -> bool {
        2 * self.misread <= length
            && (self.is_usual() || self.misread == 0 && self.has_one_separator)
    }

    /// Whether a number that fails the check may be a card number all the same.
    fn is_of_a_misread_card(&self, names: &Names) -> bool {
        let is_named = names.card && (self.is_solid || self.is_in_boxes);
        self.misread <= MAX_MISREAD && (is_named || self.is_in_card_groups && !self.is_weak)
    }

    /// Whether nothing in the form speaks for another number.
    fn is_clear(&self, names: &Names) -> bool {
        self.is_usual() && self.misread == 0 && (!self.is_glued || names.card)
    }
}

/// The groups that are printed on cards: 4-4-4-4 and a shorter or longer end, 4-6-5 and 4-6-4.
fn has_card_groups(groups: &[Group]) -> bool {
    let sizes: Vec<usize> = groups.iter().map(|group| group.digits.len()).collect();
    matches!(
        sizes[..],
        [4, 4, 4, 1..=4] | [4, 4, 4, 4, 1..=3] | [4, 6, 4 | 5]
    )
}

fn links(groups: &[Group]) -> impl Iterator<Item = Option<Link>> {
    groups.iter().skip(1).map(|group| group.link)
}

/// A list of amounts has commas between its groups too, so they do not count, and neither do weak signs.
fn has_one_separator(groups: &[Group]) -> bool {
    let mut links = links(groups);
    let first = links.next().flatten();
    let is_strong = !matches!(first, Some(Link::Sign(',') | Link::Weak(_)));
    is_strong && links.all(|link| link == first)
}
