//! Line items and totals of a receipt or simple invoice, read from OCR spans by fixed rules.
//!
//! Whatever does not fit a rule comes back in [`ParsedReceipt::unparsed`] with the reason, and every span given ends
//! up in exactly one row of the result. Amounts are fixed-point integers ([`Money`]).
//!
//! One thing the parser has to assume: that a name and a price at the same height belong together. On curled or
//! tilted paper they may not, see [`parse_receipt`].

mod amount;
mod clarity;
mod filing;
mod harmless;
mod labels;
mod leftovers;
mod parser;
mod quantity;
mod read_row;
mod reconcile;
mod rows;

use docula_core::Doubt;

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
    /// Why a person has to compare the row with the paper, if it is not only a low score.
    pub doubt: Option<Doubt>,
    /// Indices of the row's spans in the slice given to [`parse_receipt`].
    pub spans: Vec<usize>,
}

/// A purchased item. When the quantity and the unit price were both read, they multiply to the amount within half a
/// cent.
///
/// Only a quantity other than one confirms the pairing of name and price that way. With one piece, or without a
/// quantity, the unit price merely repeats the amount and nothing shows that the price is that of this name.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedItem {
    pub description: String,
    /// The number in front of the description, when a times sign (`2 x Pan`) or the unit price shows that it is a
    /// quantity. Otherwise it is `None` and the number stays in the description: "7 Up", "2X4 Madera".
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
    /// The amount a tax was calculated on, with or without the tax, when it is printed beside it and the rate proves
    /// it.
    pub base: Option<Money>,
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
    /// Without a trace of an amount, but between the items or directly above the first: a line of a description
    /// printed on several, an item whose price was not read, or the last line of a header. Also a total, tax or
    /// payment without its amount.
    NoAmount,
    /// An amount with no name in front of it. A size such as `1.5 L` or a table heading is no name.
    NoDescription,
    /// More amounts than an item or a summary row has. A tax may stand beside its base when the printed rate
    /// shows which is which.
    TooManyAmounts,
    /// The row shows an amount that cannot be read with certainty, because something that may be a part of it stands
    /// beside it, such as a group of digits, a sign, or a times sign that makes it a unit price, or because it has not
    /// exactly two decimals. Or the row has no readable amount, but a number, a sign or a currency that is not
    /// recognised as something else, such as `Queso | 7. 00` and also `Unidad 4`.
    UnclearAmount,
    /// The amounts do not multiply out, so which one is the price is unknown.
    AmountsDisagree,
    /// A price without a name stands among the items, so names and prices may be off by a row, and
    /// nothing confirms that this pair belongs together: a quantity other than one, printed with the name and on no
    /// other row, that multiplies out.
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
///
/// An item can carry the price of a neighbouring row when the paper was curled or tilted, even if the sums balance.
/// [`parse_receipt`] says when that goes unnoticed.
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
    /// Header, footer, table heading and separator rows, whose numbers were all recognised as something else than an
    /// amount: a date, a phone, a receipt number, an address and the like. Also rows that repeat a total or a tax.
    pub other: Vec<Printed>,
    /// Rows a person or a model has to look at.
    pub unparsed: Vec<UnparsedRow>,
}

impl ParsedReceipt {
    /// Everything that says where it was printed.
    fn printed_mut(&mut self) -> impl Iterator<Item = &mut Printed> {
        let single = self.subtotal.iter_mut().chain(&mut self.total);
        let stated = single.chain(&mut self.taxes).chain(&mut self.payments);
        let texts = self.folio.iter_mut().chain(&mut self.date);
        let items = self.items.iter_mut().map(|item| &mut item.printed);
        items
            .chain(stated.map(|stated| &mut stated.printed))
            .chain(texts.map(|text| &mut text.printed))
            .chain(self.unparsed.iter_mut().map(|row| &mut row.printed))
            .chain(&mut self.other)
    }
}
