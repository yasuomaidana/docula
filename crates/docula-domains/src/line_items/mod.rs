//! Line items and totals of a receipt or simple invoice, read from OCR spans by fixed rules.
//!
//! The parser never guesses: whatever does not fit a rule comes back in [`ParsedReceipt::unparsed`] with the
//! reason, and every span given ends up in exactly one row of the result. Amounts are fixed-point integers
//! ([`Money`]).

mod amount;
mod labels;
mod parser;
mod read_row;
mod rows;

pub use amount::Money;
pub use parser::parse_receipt;

/// Where a value was printed.
#[derive(Clone, Debug, PartialEq)]
pub struct Printed {
    /// The whole row as read.
    pub text: String,
    /// Confidence of the least certain span of the row.
    pub confidence: f32,
    /// Indices of the row's spans in the slice given to [`parse_receipt`].
    pub spans: Vec<usize>,
}

/// A purchased item. When the quantity and the unit price were both read, they multiply to the amount.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedItem {
    pub description: String,
    /// The number in front of the description; `None` when there is none. Without a unit price nothing confirms
    /// it: "7 Up" is read as seven pieces of "Up".
    pub quantity: Option<Money>,
    /// `None` when the row shows none.
    pub unit_price: Option<Money>,
    pub amount: Money,
    pub printed: Printed,
}

/// An amount with a known meaning: subtotal, tax or total.
#[derive(Clone, Debug, PartialEq)]
pub struct StatedAmount {
    pub amount: Money,
    /// The percentage printed with a tax: 16 for `IVA 16%`.
    pub rate: Option<Money>,
    pub printed: Printed,
}

/// A text value kept as printed, because a date such as 03/04/2026 can be read two ways.
#[derive(Clone, Debug, PartialEq)]
pub struct StatedText {
    pub value: String,
    pub printed: Printed,
}

/// Why a row was not understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnparsedReason {
    /// Between the items, but without a readable amount: a second line of a description, or a damaged price.
    NoAmount,
    /// An amount with nothing in front of it.
    NoDescription,
    /// More amounts than an item or a summary row has. A tax may stand beside its base when the printed rate
    /// shows which is which.
    TooManyAmounts,
    /// Something that may be a part of an amount stands directly before it: a group of digits, a sign, or a times
    /// sign that makes it a unit price. Also an amount printed with thousandths.
    UnclearAmount,
    /// The amounts do not multiply out, so which one is the price is unknown.
    AmountsDisagree,
    /// A price without a name stands among the items, so names and prices may be off by a row, and no
    /// quantity and unit price confirm that this pair belongs together.
    RowsSlipped,
    /// The label may or may not be that of a total.
    UnclearLabel,
    /// An amount after the items, with a label that is not known.
    UnknownLabel,
    /// A second subtotal or total that differs from the first.
    Contradiction,
}

/// A row that was not understood.
#[derive(Clone, Debug, PartialEq)]
pub struct UnparsedRow {
    pub reason: UnparsedReason,
    pub printed: Printed,
}

/// Whether the parsed amounts add up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciliation {
    /// The items add up exactly to the subtotal, if there is one, and to the total, with taxes included in the
    /// prices or added to them.
    Balanced,
    /// Something was read wrongly or missed: the items add up to `items`.
    Unbalanced { items: Money },
    /// There is no total, or there are no items, to compare.
    Incomplete,
}

/// Result of [`parse_receipt`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedReceipt {
    pub items: Vec<ParsedItem>,
    pub subtotal: Option<StatedAmount>,
    pub taxes: Vec<StatedAmount>,
    pub total: Option<StatedAmount>,
    /// Receipt or invoice number.
    pub folio: Option<StatedText>,
    pub date: Option<StatedText>,
    /// Payment, change and similar rows.
    pub payments: Vec<StatedAmount>,
    /// Header, footer, table heading and separator rows, which hold no amount, and repeated totals. A *first* item
    /// whose price was not read looks like a heading and ends up here too; the sums do not reconcile then.
    pub other: Vec<Printed>,
    /// Rows a person or a model has to look at.
    pub unparsed: Vec<UnparsedRow>,
}

impl ParsedReceipt {
    /// Checks the arithmetic without any tolerance.
    #[must_use]
    pub fn reconcile(&self) -> Reconciliation {
        let Some(total) = &self.total else {
            return Reconciliation::Incomplete;
        };
        let Some(items) = sum(self.items.iter().map(|item| item.amount)) else {
            return Reconciliation::Incomplete;
        };
        let taxes = sum(self.taxes.iter().map(|tax| tax.amount));
        let with_taxes = taxes.and_then(|taxes| items.checked_add(taxes).ok());
        let subtotal_fits = self.subtotal.as_ref().is_none_or(|s| s.amount == items);
        if subtotal_fits && (items == total.amount || with_taxes == Some(total.amount)) {
            Reconciliation::Balanced
        } else {
            Reconciliation::Unbalanced { items }
        }
    }

    /// True when a person should look: rows were not understood, the amounts do not add up, or an amount was
    /// read with less than `min_confidence`.
    #[must_use]
    pub fn needs_review(&self, min_confidence: f32) -> bool {
        let stated = self.subtotal.iter().chain(&self.taxes).chain(&self.total);
        let mut printed = stated
            .map(|s| &s.printed)
            .chain(self.items.iter().map(|item| &item.printed));
        !self.unparsed.is_empty()
            || self.reconcile() != Reconciliation::Balanced
            || printed.any(|p| p.confidence < min_confidence)
    }
}

/// The exact sum; `None` for no amounts or on overflow.
fn sum(mut amounts: impl Iterator<Item = Money>) -> Option<Money> {
    let first = amounts.next()?;
    amounts.try_fold(first, |total, next| total.checked_add(next).ok())
}
