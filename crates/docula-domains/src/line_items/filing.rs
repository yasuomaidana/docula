//! Sorting the rows of a receipt into its parts.

use super::amount::DecimalMark;
use super::clarity::Clarity;
use super::harmless::find_folio;
use super::harmless::printed_ids::find_date;
use super::labels::{Label, tax_name};
use super::read_row::ReadRow;
use super::{
    ParsedItem, ParsedReceipt, Printed, Reconciliation, StatedAmount, StatedText, UnparsedReason,
    UnparsedRow,
};

/// Where a row stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The line above the items that may be the start of the first one.
    AboveItems,
    Items,
    /// Among items whose names and prices may be off by a row.
    SlippedUnlessConfirmed,
    Slipped,
    AfterItems,
    Elsewhere,
}

impl Place {
    /// Whether an item read here has the price of its own name.
    fn trusts(self, row: &ReadRow, item: &ParsedItem) -> bool {
        match self {
            Self::Slipped => false,
            Self::SlippedUnlessConfirmed => row.is_confirmed(item),
            _ => true,
        }
    }
}

/// A receipt whose doubtful rows wait for the sums.
#[derive(Default)]
pub(super) struct Draft {
    receipt: ParsedReceipt,
    /// Items that stay only when the sums agree.
    doubtful: Vec<Waiting<usize>>,
    /// The line above the items.
    above: Option<Waiting<Printed>>,
    /// Whether the first item starts with its own quantity and multiplies out.
    first_is_whole: bool,
}

/// Something that may still have to go to the unparsed rows, at the place it was printed.
struct Waiting<T> {
    what: T,
    unparsed_before: usize,
}

impl Draft {
    fn wait<T>(&self, what: T) -> Waiting<T> {
        let unparsed_before = self.receipt.unparsed.len();
        Waiting {
            what,
            unparsed_before,
        }
    }

    fn reject(&mut self, reason: UnparsedReason, printed: Printed) {
        self.receipt.unparsed.push(UnparsedRow { reason, printed });
    }

    /// Decides about the doubtful rows.
    pub fn finish(mut self) -> ParsedReceipt {
        self.join_repeated_taxes();
        let balanced = self.receipt.reconcile() == Reconciliation::Balanced;
        // Neither a tax that is not proven nor an unknown row elsewhere changes that the items make the total.
        let are_proven = matches!(
            self.receipt.compare_sums(),
            Reconciliation::Balanced | Reconciliation::TaxNotProven
        );
        if !are_proven {
            for Waiting {
                what: item,
                unparsed_before,
            } in self.doubtful.into_iter().rev()
            {
                let row = UnparsedRow {
                    reason: UnparsedReason::UnclearAmount,
                    printed: self.receipt.items.remove(item).printed,
                };
                self.receipt.unparsed.insert(unparsed_before, row);
            }
        }
        // It stands above all items, so its place is not moved by theirs.
        if let Some(above) = self.above {
            if balanced && self.first_is_whole {
                self.receipt.other.push(above.what);
            } else {
                let row = UnparsedRow {
                    reason: UnparsedReason::NoAmount,
                    printed: above.what,
                };
                self.receipt.unparsed.insert(above.unparsed_before, row);
            }
        }
        self.receipt
    }

    /// Files a row where it belongs.
    pub fn take(&mut self, row: ReadRow, place: Place, mark: Option<DecimalMark>) {
        if row.amounts.is_empty() {
            self.take_text(row, place);
            return;
        }
        let reason = match row.kind {
            _ if row.clarity == Clarity::Unclear => UnparsedReason::UnclearAmount,
            Label::Subtotal | Label::Total | Label::Tax | Label::Payment => {
                match row.stated(mark) {
                    Ok(stated) => return self.take_stated(row.kind, stated),
                    Err(reason) => reason,
                }
            }
            Label::Unclear => UnparsedReason::UnclearLabel,
            Label::Other if place == Place::AfterItems => UnparsedReason::UnknownLabel,
            Label::Other if row.is_rated() => UnparsedReason::UnclearLabel,
            Label::Other => match row.item(mark) {
                Ok(item) if place.trusts(&row, &item) => return self.take_item(&row, item),
                Ok(_) => UnparsedReason::RowsSlipped,
                Err(reason) => reason,
            },
        };
        self.reject(reason, row.printed);
    }

    fn take_item(&mut self, row: &ReadRow, item: ParsedItem) {
        if self.receipt.items.is_empty() {
            self.first_is_whole = row.is_confirmed(&item);
        }
        if row.clarity == Clarity::IfSumsAgree {
            self.doubtful.push(self.wait(self.receipt.items.len()));
        }
        self.receipt.items.push(item);
    }

    /// Joins each row of a tax table with the tax it repeats, `IVA 16% | 0.69` and `16% | 4.31 | 0.69`. Only one
    /// other tax may have its rate and amount, and the table has to name the same tax or none.
    fn join_repeated_taxes(&mut self) {
        let taxes = &mut self.receipt.taxes;
        let mut at = 0;
        while let Some(row) = taxes.get(at) {
            let name = tax_name(&row.printed.text);
            let is_same = |known: &StatedAmount| {
                let its_name = tax_name(&known.printed.text);
                known.amount == row.amount
                    && known.rate == row.rate
                    && (name.is_empty() || its_name == name)
            };
            let others = taxes.iter().enumerate();
            let mut same = others.filter(|(i, known)| *i != at && is_same(known));
            let only = same.next().filter(|_| same.next().is_none());
            let base = row.base;
            match only.map(|(i, known)| (i, known.base)) {
                Some((repeated, None)) if base.is_some() => {
                    taxes[repeated].base = base;
                    self.receipt.other.push(taxes.remove(at).printed);
                }
                _ => at += 1,
            }
        }
    }

    /// Files the amount of a summary row.
    fn take_stated(&mut self, kind: Label, stated: StatedAmount) {
        let slot = match kind {
            Label::Tax => return self.receipt.taxes.push(stated),
            Label::Payment => return self.receipt.payments.push(stated),
            Label::Total => &mut self.receipt.total,
            _ => &mut self.receipt.subtotal,
        };
        match slot {
            None => *slot = Some(stated),
            Some(first) if first.amount == stated.amount => self.receipt.other.push(stated.printed),
            Some(_) => self.reject(UnparsedReason::Contradiction, stated.printed),
        }
    }

    /// Files a row without an amount.
    fn take_text(&mut self, row: ReadRow, place: Place) {
        if row.may_hide_amount(place == Place::Elsewhere) {
            return self.reject(UnparsedReason::UnclearAmount, row.printed);
        }
        if place == Place::AboveItems {
            self.above = Some(self.wait(row.printed));
            return;
        }
        // The label of a total or tax whose amount was not read is worth a look anywhere.
        let lost_summary = matches!(row.kind, Label::Subtotal | Label::Tax | Label::Total)
            || place == Place::AfterItems && row.lost_payment();
        let lost_item = !matches!(place, Place::AfterItems | Place::Elsewhere)
            && row.printed.text.contains(char::is_alphanumeric);
        if lost_item || lost_summary {
            return self.reject(UnparsedReason::NoAmount, row.printed);
        }
        let stated = |value: &str| StatedText {
            value: value.to_string(),
            printed: row.printed.clone(),
        };
        if self.receipt.date.is_none() {
            self.receipt.date = row
                .label
                .iter()
                .find_map(|word| find_date(word.text))
                .map(stated);
        }
        if self.receipt.folio.is_none() {
            self.receipt.folio = find_folio(&row.label).map(stated);
        }
        self.receipt.other.push(row.printed);
    }
}
