//! Line items and totals of a receipt or simple invoice, read from OCR spans by fixed rules.
//!
//! The parser never guesses: whatever does not fit a rule comes back in [`ParsedReceipt::unparsed`] with the
//! reason, and every span given ends up in exactly one row of the result. Amounts are fixed-point integers
//! ([`Money`]).

mod amount;
mod labels;
mod parser;
mod read_row;
mod reconcile;
mod rows;

pub use amount::Money;
pub use parser::parse_receipt;
pub use reconcile::Reconciliation;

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
