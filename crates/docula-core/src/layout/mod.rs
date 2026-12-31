//! What the places and sizes of spans say about the text, before they are put into lines.

mod amount_text;
mod place;
mod sideways;
mod split_amounts;
mod tall;

pub use amount_text::CURRENCIES;
pub use sideways::find_sideways;
pub use split_amounts::{JoinedSpan, join_split_amounts};
pub use tall::find_tall;
