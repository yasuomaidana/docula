use docula_core::{BoundingBox, Point};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Classification of optical 1D and 2D barcode symbols.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OpticalCodeType {
    /// 2D QR Code.
    QrCode,
    /// 2D Data Matrix.
    DataMatrix,
    /// 2D Aztec code.
    Aztec,
    /// 2D / Stacked PDF417 code.
    Pdf417,
    /// 1D Code 128 barcode.
    Code128,
    /// 1D Code 39 barcode.
    Code39,
    /// 1D Code 93 barcode.
    Code93,
    /// 1D EAN-13 European Article Number.
    Ean13,
    /// 1D EAN-8 European Article Number.
    Ean8,
    /// 1D UPC-A Universal Product Code.
    UpcA,
    /// 1D UPC-E Universal Product Code.
    UpcE,
    /// 1D Codabar barcode.
    Codabar,
    /// 1D Interleaved 2 of 5.
    Itf,
    /// Other / unrecognized barcode format.
    Other(String),
}

/// Parsed European Payments Council (EPC) SEPA Quick Response payment payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SepaEpcPayload {
    /// Service tag, standard specifies "BCD".
    pub service_tag: String,
    /// Version code, e.g. "001" or "002".
    pub version: String,
    /// Character set coding, e.g. "1" (UTF-8) or "2" (ISO 8859-1).
    pub character_set: String,
    /// Identification code, standard specifies "SCT" (SEPA Credit Transfer).
    pub identification: String,
    /// Bank Identifier Code (BIC) of the Beneficiary Bank; version "002" may leave it out.
    pub bic: Option<String>,
    /// Name of the Beneficiary.
    pub beneficiary_name: String,
    /// International Bank Account Number (IBAN) of the Beneficiary.
    pub iban: String,
    /// Transfer amount, if the code holds one that can be read.
    pub amount: Option<f64>,
    /// Currency of the amount, "EUR"; `None` without an amount.
    pub currency: Option<String>,
    /// Purpose code (4 characters), if specified.
    pub purpose: Option<String>,
    /// Structured Remittance Reference (e.g. ISO 11649 RF Creditor Reference).
    pub remittance_reference: Option<String>,
    /// Unstructured Remittance Information text.
    pub remittance_text: Option<String>,
}

/// Parsed Swiss QR-bill payment payload (SPC - Swiss Payments Code).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwissQrPayload {
    /// QR-bill specification version (e.g. "0200").
    pub version: String,
    /// Currency code ("CHF" or "EUR").
    pub currency: String,
    /// Payment amount, if the code holds one that can be read. 0.0 marks a bill that is not to be paid.
    pub amount: Option<f64>,
    /// QR-IBAN or standard IBAN of the creditor.
    pub iban: String,
    /// Name of the creditor.
    pub creditor_name: String,
    /// Address of the creditor in one line: street, town and country, as far as the code holds them.
    pub creditor_address: String,
    /// Payment reference (QR reference or Creditor Reference).
    pub reference: Option<String>,
    /// Unstructured message.
    pub message: Option<String>,
}

/// Parsed Mexican SAT CFDI electronic invoice verification QR payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MexicanSatCfdiPayload {
    /// Fiscal Folio UUID (`id` parameter).
    pub uuid: String,
    /// RFC of the issuer (`re` parameter).
    pub rfc_issuer: String,
    /// RFC of the receiver (`rr` parameter).
    pub rfc_receiver: String,
    /// Total invoice amount (`tt` parameter).
    pub total: f64,
    /// Last eight characters of the issuer's digital seal (`fe` parameter), if the code holds them.
    pub fe: Option<String>,
}

/// The standard of a payment code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum PaymentStandard {
    /// EPC069-12, SEPA credit transfer.
    SepaEpc,
    /// SIX Implementation Guidelines QR-bill.
    SwissQr,
    /// Anexo 20 of the SAT, section I.D.
    MexicanSatCfdi,
}

impl fmt::Display for PaymentStandard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SepaEpc => "SEPA payment code",
            Self::SwissQr => "Swiss QR-bill",
            Self::MexicanSatCfdi => "CFDI code of the SAT",
        })
    }
}

/// What is wrong with a field of a payment code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldProblem {
    /// The standard requires the field, and the code does not hold it.
    Missing,
    /// The field has a form that the standard does not allow, or is given twice with different values.
    Unreadable,
}

/// A code that follows a payment standard, and lacks something that the standard requires. It holds no value of the
/// code, so it can be shown to anybody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedPaymentCode {
    /// The standard that the code seems to follow.
    pub standard: PaymentStandard,
    /// The first field that is wrong, named as in the payload of the standard, such as `iban`. Fields that no payload
    /// has are `identification`, `coding`, `address_type`, `reference_type`, `trailer`, and `lines` for a code with
    /// too many lines.
    pub field: String,
    /// What is wrong with it.
    pub problem: FieldProblem,
}

impl fmt::Display for RefusedPaymentCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let problem = match self.problem {
            FieldProblem::Missing => "is missing",
            FieldProblem::Unreadable => "cannot be read",
        };
        write!(
            f,
            "looks like a {}, but its `{}` {problem}",
            self.standard, self.field
        )
    }
}

/// What a payment code holds, or why it was refused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FinancialQrPayload {
    /// European EPC SEPA credit transfer QR.
    SepaEpc(SepaEpcPayload),
    /// Swiss QR-bill payment code.
    SwissQr(SwissQrPayload),
    /// Mexican SAT CFDI electronic invoice verification URL.
    MexicanSatCfdi(MexicanSatCfdiPayload),
    /// A payment code without a field that its standard requires. Nothing of it is given as a value.
    Refused(RefusedPaymentCode),
}

impl FinancialQrPayload {
    /// The standard of a code that was read; `None` for a refused one.
    #[must_use]
    pub fn standard(&self) -> Option<PaymentStandard> {
        match self {
            Self::SepaEpc(_) => Some(PaymentStandard::SepaEpc),
            Self::SwissQr(_) => Some(PaymentStandard::SwissQr),
            Self::MexicanSatCfdi(_) => Some(PaymentStandard::MexicanSatCfdi),
            Self::Refused(_) => None,
        }
    }
}

/// Fully decoded optical code mapped to document coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpticalCodeResult {
    /// Format and symbology of the optical code.
    pub code_type: OpticalCodeType,
    /// Raw decoded string payload.
    pub raw_content: String,
    /// Normalized page bounding box [0.0..1.0]. The whole page when the reader gives no position; `points` is empty
    /// then.
    pub bounding_box: BoundingBox,
    /// Corner/finder pattern vertices in normalized page coordinates.
    pub points: Vec<Point>,
    /// Fields of a payment code, or [`FinancialQrPayload::Refused`] when it lacks a field that its standard requires.
    /// `None` for all other codes, such as links. `raw_content` holds the text in every case.
    pub financial_payload: Option<FinancialQrPayload>,
}
