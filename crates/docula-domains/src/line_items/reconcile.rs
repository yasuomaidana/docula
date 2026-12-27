//! Checking the arithmetic of a receipt, and whether a person has to look at it.

use super::amount::is_included_tax;
use super::{Money, ParsedReceipt, StatedAmount, UnparsedReason};

/// Whether the parsed amounts add up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciliation {
    /// The items add up exactly to the total, or do so with the taxes added to them, and the subtotal and the taxes
    /// agree with that.
    Balanced,
    /// Something was read wrongly or missed, or nothing proves a stated tax: the items add up to `items`.
    Unbalanced { items: Money },
    /// There is no total, or there are no items, to compare. Also when the sums fit but another amount of the
    /// receipt was not understood, such as a second total or an amount after the total, and when the total is
    /// negative.
    Incomplete,
}

impl ParsedReceipt {
    /// Checks the arithmetic. The sums allow no tolerance; a tax compared with its printed rate allows half a cent.
    ///
    /// [`Reconciliation::Balanced`] says that the amounts are right together, not that each stands beside its own name:
    /// on curled or tilted paper a name can have the price of a neighbouring row ([`parse_receipt`](super::parse_receipt)).
    ///
    /// A tax counts as added when the items and the taxes make the total. It counts as included when the items alone
    /// make the total, and either the subtotal and the taxes make it too or the printed rate gives the tax. An
    /// included tax without either proof, such as one on only a part of the items, does not balance.
    #[must_use]
    pub fn reconcile(&self) -> Reconciliation {
        let items = sum(self.items.iter().map(|item| item.amount));
        let (Some(total), Some(items), false) = (&self.total, items, self.items.is_empty()) else {
            return Reconciliation::Incomplete;
        };
        if !self.adds_up(items, total.amount) {
            return Reconciliation::Unbalanced { items };
        }
        // Every other reason leaves an amount out of the sums.
        let amount_left = |reason| reason != UnparsedReason::NoAmount;
        if total.amount.value() < 0 || self.unparsed.iter().any(|row| amount_left(row.reason)) {
            return Reconciliation::Incomplete;
        }
        Reconciliation::Balanced
    }

    fn adds_up(&self, items: Money, total: Money) -> bool {
        let Some(taxes) = sum(self.taxes.iter().map(|tax| tax.amount)) else {
            return false;
        };
        let subtotal = self.subtotal.as_ref().map(|subtotal| subtotal.amount);
        let makes_total = |net: Money| net.checked_add(taxes).ok() == Some(total);
        let subtotal_is_items = subtotal.is_none_or(|subtotal| subtotal == items);
        let added = subtotal_is_items && makes_total(items);
        let net_subtotal = subtotal.is_some_and(makes_total);
        let included =
            items == total && (net_subtotal || subtotal_is_items && self.tax_fits(total));
        added || included
    }

    /// Whether the only tax is included in the total at the rate printed with it.
    fn tax_fits(&self, total: Money) -> bool {
        let mut taxes = self.taxes.iter().filter(|tax| tax.amount.value() != 0);
        let fits = |tax: &StatedAmount| {
            tax.rate
                .is_some_and(|rate| is_included_tax(total, rate, tax.amount))
        };
        taxes.next().is_none_or(fits) && taxes.next().is_none()
    }

    /// True when a person should look: rows were not understood, the amounts do not add up, or an amount was
    /// read with less than `min_confidence`.
    ///
    /// `false` does not rule out that names and prices are off by a row on curled or tilted paper
    /// ([`parse_receipt`](super::parse_receipt)), nor that a payment, which no sum checks, was read wrongly with a high
    /// confidence.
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

/// The exact sum; `None` on overflow.
fn sum(mut amounts: impl Iterator<Item = Money>) -> Option<Money> {
    let zero = Money::new(0).ok()?;
    amounts.try_fold(zero, |total, next| total.checked_add(next).ok())
}
