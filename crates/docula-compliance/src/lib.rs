//! # docula-compliance
//!
//! Compliance action tags (`@censor`, `@ignore`, `@non-storing`), spatial pixel blackout,
//! and deterministic PII sanitization for docula.

mod article;
mod business;
mod card;
mod digits;
pub mod directive;
pub mod ephemeral;
pub mod error;
mod finder;
mod page;
pub mod pattern;
mod personal;
pub mod redactor;

pub use directive::ActionDirective;
pub use ephemeral::EphemeralStore;
pub use error::ComplianceError;
pub use pattern::CensorPattern;
pub use personal::{Masked, mask_personal_data};
pub use redactor::{ComplianceRedactor, Judgement};
