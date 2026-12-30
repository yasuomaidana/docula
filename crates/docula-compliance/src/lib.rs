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
mod mask;
mod page;
pub mod pattern;
pub mod redactor;

pub use directive::ActionDirective;
pub use ephemeral::EphemeralStore;
pub use error::ComplianceError;
pub use mask::Masked;
pub use pattern::CensorPattern;
pub use redactor::{ComplianceRedactor, Judgement};
