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
    /// Parts of an amount that a file places with a blank between them: "12." and "50".
    AmountInParts,
    /// A form field or note whose value in the file is not what the page shows, or cannot be compared with it.
    DisputedValue,
    /// Text that an annotation strikes out or marks to be removed. It is still on the page.
    MarkedForRemoval,
    /// What somebody wrote about the page: the comment of a mark, a stamp or a note.
    Comment,
    /// Text of a form field or note that nobody sees.
    HiddenText,
    /// A form field or note that is only on the screen or only on paper.
    OneMedium,
    /// A form field or note at a place where the page has other text.
    OtherTextThere,
    /// A form field or note that the picture of the page does not show.
    NotInPicture,
    /// A picture, chart or drawing in an office file, which is not read, or a picture beside the digital text of a PDF that
    /// was not read, or not all of it.
    UnreadPicture,
    /// Text of an office file that is not in its body, such as a header, footer, footnote or comment, and is not read.
    UnreadPart,
    /// A cause that a newer version stored.
    #[serde(other)]
    Unknown,
}

impl Doubt {
    /// The text of the five causes that only form fields and notes have; the last one is [`Doubt::NotInPicture`].
    const fn of_field_or_note(self) -> &'static str {
        match self {
            Self::DisputedValue => {
                "the value in the form field or note and what the page shows differ, or could not be compared"
            }
            Self::HiddenText => "the text is in a form field or note, but cannot be seen",
            Self::OneMedium => "the form field or note is seen only on the screen or only on paper",
            Self::OtherTextThere => {
                "the page has other text at the place of this form field or note"
            }
            _ => "the form field or note is not in the picture of the page that was read",
        }
    }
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
            Self::AmountInParts => "these may be parts of one amount",
            Self::MarkedForRemoval => "somebody struck out the text there or wants it removed",
            Self::Comment => "it is a comment, which is not printed on the page",
            Self::DisputedValue
            | Self::HiddenText
            | Self::OneMedium
            | Self::OtherTextThere
            | Self::NotInPicture => self.of_field_or_note(),
            Self::UnreadPicture => "the file has a picture, chart or drawing that was not read",
            Self::UnreadPart => {
                "the file has text beside the body that was not read, such as a header, footer, note, comment or change"
            }
            Self::Unknown => "a newer version marked it for a reason that this version does not know",
        })
    }
}
