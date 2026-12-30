use serde::{Deserialize, Serialize};
use std::fmt;

/// Why a text needs a person, although its characters may look right.
///
/// Whatever sets the confidence of a [`SpatialSpan`](crate::SpatialSpan) to 0 says here why. The text of [`fmt::Display`]
/// is what a reviewer reads. A low score of an OCR engine has no such cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Doubt {
    /// The digits look as if some of them were small cents: "890" can be 8,90.
    SmallCents,
    /// An amount without cents, while other amounts on the page have small ones.
    CentsElsewhere,
    /// Digits in two sizes, at two heights or around a blank, which may be one amount: "$1" and a small "99".
    SplitAmount,
    /// The distance between digits of a file fits one number and two.
    UncertainSpacing,
    /// A code without a known character, or text that a file does not show how to read. It has U+FFFD there.
    UnreadableText,
    /// A region of a picture that looks like text and gave no character.
    UnreadableRegion,
    /// The score of the OCR engine is no number between 0 and 1.
    NoConfidence,
    /// A number in a text on its side, which belongs to no row.
    Sideways,
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SmallCents => "small cents may be missing or joined to the amount",
            Self::CentsElsewhere => {
                "other amounts on the page have small cents, which may be missing here or joined to the amount"
            }
            Self::SplitAmount => {
                "digits beside each other may be one amount or several numbers, and a separator may be missing"
            }
            Self::UncertainSpacing => "the digits may be one number or several",
            Self::UnreadableText => "the file has text there that could not be read",
            Self::UnreadableRegion => "something is printed there that could not be read",
            Self::NoConfidence => "the OCR engine gave no valid confidence",
            Self::Sideways => "the text stands on its side and belongs to no row",
        })
    }
}
