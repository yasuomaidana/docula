//! The names of the fields that are compared, without `_`, `-` and spaces and in lower case. A field in a part of the
//! document is also known by both names together: `vendor.iban` is `vendoriban`.

pub(super) const TOTAL: &[&str] = &[
    "total",
    "totalamount",
    "grandtotal",
    "invoicetotal",
    "amounttotal",
    "importetotal",
    "montototal",
];
/// What is left to pay. SEPA and Swiss codes ask for this, or for the total.
pub(super) const DUE: &[&str] = &[
    "amountdue",
    "totaldue",
    "balancedue",
    "amountpayable",
    "totalapagar",
];
pub(super) const CURRENCY: &[&str] = &["currency", "currencycode", "moneda", "divisa"];
/// The account that a code asks to pay to.
pub(super) const CREDITOR_IBAN: &[&str] = &[
    "creditoriban",
    "beneficiaryiban",
    "vendoriban",
    "selleriban",
    "supplieriban",
];
/// May also be the account of the payer.
pub(super) const IBAN: &[&str] = &["iban"];
pub(super) const BIC: &[&str] = &["bic", "swift", "swiftcode", "swiftbic", "bicswift"];
pub(super) const ISSUER: &[&str] = &[
    "rfcissuer",
    "issuerrfc",
    "rfcemisor",
    "emisorrfc",
    "vendorrfc",
    "vendortaxid",
    "issuertaxid",
    "suppliertaxid",
    "merchanttaxid",
];
pub(super) const RECEIVER: &[&str] = &[
    "rfcreceiver",
    "receiverrfc",
    "rfcreceptor",
    "receptorrfc",
    "customerrfc",
    "customertaxid",
    "buyertaxid",
];
/// A bare `uuid` can be any number of the user's own system, so it counts only in a `factura` or `comprobante`.
pub(super) const FOLIO: &[&str] = &[
    "foliofiscal",
    "fiscalfolio",
    "cfdiuuid",
    "facturauuid",
    "comprobanteuuid",
];
pub(super) const INVOICE_NUMBER: &[&str] = &["invoicenumber"];

/// Parts of a document whose fields speak for the whole of it, unlike those of `tax` or `shipping`.
pub(super) const PARTS: &[&str] = &[
    "invoice",
    "receipt",
    "bill",
    "document",
    "factura",
    "comprobante",
    "totals",
    "summary",
    "amounts",
    "payment",
    "paymentinfo",
    "paymentdetails",
    "fields",
    "data",
];

/// Upper case, `_`, `-` and spaces make no difference in a name.
pub(super) fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}
