//! Checking the arithmetic of a receipt, and whether a person has to look at it.

use super::amount::{is_added_tax, is_included_tax};
use super::{Money, ParsedReceipt, StatedAmount, UnparsedReason, UnparsedRow};

/// Whether the parsed amounts add up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciliation {
    /// The items add up exactly to the total, or do so with the taxes added to them, and the subtotal and the taxes
    /// agree with that.
    Balanced,
    /// The items add up to the total, but nothing shows that a stated tax is included in it.
    TaxNotProven,
    /// Something was read wrongly or missed: the items add up to `items`.
    Unbalanced { items: Money },
    /// There is no total, or there are no items, to compare. Also when the sums fit but the total is negative, or an
    /// unparsed row anywhere on the receipt may show another amount: a second total, a damaged price after the total,
    /// or a number that was not recognised as something else. Rows with [`UnparsedReason::NoAmount`] do not change the
    /// result; [`ParsedReceipt::needs_review`] reports them.
    Incomplete,
}

impl ParsedReceipt {
    /// Checks the arithmetic. The sums allow no tolerance; a tax compared with its printed rate allows half a cent.
    ///
    /// [`Reconciliation::Balanced`] says that the amounts are right together, not that each stands beside its own name:
    /// on curled or tilted paper a name can have the price of a neighbouring row ([`parse_receipt`](super::parse_receipt)).
    ///
    /// A tax counts as added when the items and the taxes make the total. It counts as included when the items alone
    /// make the total, and one of three things proves it: the subtotal and the taxes make the total too, the printed rate
    /// gives the only tax from the total, or every tax has its printed base and rate and the bases with their taxes are
    /// no more than the total. Without a proof the result is [`Reconciliation::TaxNotProven`].
    #[must_use]
    pub fn reconcile(&self) -> Reconciliation {
        let sums = self.compare_sums();
        // Every other reason leaves an amount out of the sums.
        let amount_left = |row: &UnparsedRow| row.reason != UnparsedReason::NoAmount;
        let is_refund = self
            .total
            .as_ref()
            .is_some_and(|total| total.amount.value() < 0);
        if sums == Reconciliation::Balanced && (is_refund || self.unparsed.iter().any(amount_left))
        {
            return Reconciliation::Incomplete;
        }
        sums
    }

    /// Compares the amounts that were read, without regard to the unparsed rows.
    pub(super) fn compare_sums(&self) -> Reconciliation {
        let items = sum(self.items.iter().map(|item| item.amount));
        match (&self.total, items, self.items.is_empty()) {
            (Some(total), Some(items), false) => self.compare(items, total.amount),
            _ => Reconciliation::Incomplete,
        }
    }

    fn compare(&self, items: Money, total: Money) -> Reconciliation {
        let unbalanced = Reconciliation::Unbalanced { items };
        let Some(taxes) = sum(self.taxes.iter().map(|tax| tax.amount)) else {
            return unbalanced;
        };
        let subtotal = self.subtotal.as_ref().map(|subtotal| subtotal.amount);
        let makes_total = |net: Money| net.checked_add(taxes).ok() == Some(total);
        let subtotal_is_items = subtotal.is_none_or(|subtotal| subtotal == items);
        if items == total && subtotal.is_some_and(makes_total) {
            return Reconciliation::Balanced;
        }
        match (subtotal_is_items, items == total) {
            (true, _) if makes_total(items) => Reconciliation::Balanced,
            (true, true) if self.taxes_fit(total) => Reconciliation::Balanced,
            (true, true) => Reconciliation::TaxNotProven,
            _ => unbalanced,
        }
    }

    /// Whether the taxes are included in the total: the only one at its rate, or each on its own base.
    fn taxes_fit(&self, total: Money) -> bool {
        let taxes = || self.taxes.iter().filter(|tax| tax.amount.value() != 0);
        let at_rate = |tax: &StatedAmount| {
            tax.rate
                .is_some_and(|rate| is_included_tax(total, rate, tax.amount))
        };
        let gross: Option<Vec<Money>> = taxes().map(taxed_part).collect();
        let on_bases = gross.and_then(|parts| sum(parts.into_iter()));
        taxes().count() == 1 && taxes().all(at_rate) || on_bases.is_some_and(|sum| sum <= total)
    }

    /// True when a person should look: rows were not understood, the amounts do not add up, or an amount was
    /// read with less than `min_confidence`.
    ///
    /// `false` means that the numbers fit together, not that each is right. These mistakes go unnoticed:
    ///
    /// - The same misreading in an item and in the total: `10,000` cut to `10,00` in both.
    /// - A payment or change read wrongly with a high confidence, because no sum checks it.
    /// - Names and prices off by a row on curled or tilted paper ([`parse_receipt`](super::parse_receipt)).
    /// - A tax whose label is damaged beyond recognition and has no rate: it becomes an item, and the sum still fits.
    /// - A line above the first item taken for a header, because it holds a date, a time or a receipt number or because
    ///   the item starts with its own quantity. The item's name, or an item without a price, may be missing then.
    /// - A line of the header taken for the name of an item whose price line (`2 x 15.50  31.00`) stands below it.
    /// - A lost price that is written like something harmless: `7:00` after a date, ten digits at the start of a row, a
    ///   postcode before a word at the top (`1250 Laptop`), or an address (`Queso 450 Centro`).
    /// - A lost price behind a label that starts its row or follows something recognised (`14/03/2026  Mesa 450`): an
    ///   order, a table, a customer, a shop, a waiter, a server and the like (`Orden | 120`). `Check | 45` is one of
    ///   them, although in the US a check is also a payment.
    /// - A card payment printed with filler stars that lost its point: `Tarjeta | ****1250` looks like a card ending.
    /// - An article or a discount outside the items of which only words were read.
    /// - A price inside a name: `Pan 0.90 Leche  20.00`.
    /// - A minus read as another character: `_Pan  5.00`.
    /// - A discount without its minus when the total agrees, or a tip that the total leaves out.
    /// - A tax and its base both misread so that the rate still fits.
    /// - A quantity without a printed unit price: `3 x Pan  15.00` confirms the 15.00, not the 3.
    #[must_use]
    pub fn needs_review(&self, min_confidence: f32) -> bool {
        let stated = self.subtotal.iter().chain(&self.taxes).chain(&self.total);
        let mut printed = stated
            .chain(&self.payments)
            .map(|s| &s.printed)
            .chain(self.items.iter().map(|item| &item.printed));
        !self.unparsed.is_empty()
            || self.reconcile() != Reconciliation::Balanced
            || printed.any(|p| p.confidence < min_confidence)
    }
}

/// The part of the total that a tax was calculated on, with the tax. `None` when its base is not printed.
fn taxed_part(tax: &StatedAmount) -> Option<Money> {
    let (base, rate) = tax.base.zip(tax.rate)?;
    if base.value() < 0 {
        return None;
    }
    if is_added_tax(base, rate, tax.amount) {
        base.checked_add(tax.amount).ok()
    } else {
        Some(base)
    }
}

/// The exact sum; `None` on overflow.
fn sum(mut amounts: impl Iterator<Item = Money>) -> Option<Money> {
    let zero = Money::new(0).ok()?;
    amounts.try_fold(zero, |total, next| total.checked_add(next).ok())
}
