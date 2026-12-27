//! Widths of the characters of the standard fonts, which a PDF may leave out. From the font metrics of Adobe.
//!
//! Without them the end of a word is not known, and a number whose digits are placed one by one falls apart.

/// A line for each of Helvetica, Helvetica Bold, Times, Times Bold, Times Italic and Times Bold Italic. It has the
/// width of the characters U+0020 to U+007E, then U+00A0 to U+00FF, in thousandths of the font size.
const WIDTHS: &str = include_str!("standard_widths.txt");
/// Number of characters from U+0020 to U+007E.
const ASCII: usize = 95;

/// The widths of one of the standard fonts.
pub(super) enum StandardWidths {
    /// Courier has one width for all characters.
    Same(u16),
    Table(Vec<u16>),
}

impl StandardWidths {
    /// By the name of the font without the tag of a subset. `None` if it is another font.
    pub fn of(name: &str) -> Option<Self> {
        let is = |part: &str| name.contains(part);
        let is_bold = is("Bold");
        let line = if name.starts_with("Courier") {
            return Some(Self::Same(600));
        } else if name.starts_with("Helvetica") || name.starts_with("Arial") {
            let others = [
                "Narrow",
                "Neue",
                "Black",
                "Condensed",
                "Light",
                "Rounded",
                "Unicode",
            ];
            if others.into_iter().any(is) {
                return None;
            }
            usize::from(is_bold)
        } else if name.starts_with("Times") {
            2 + usize::from(is_bold) + 2 * usize::from(is("Italic"))
        } else {
            return None;
        };
        let widths = WIDTHS.lines().nth(line)?.split(' ');
        Some(Self::Table(widths.flat_map(str::parse).collect()))
    }

    /// The width of a character in parts of the font size.
    pub fn get(&self, character: char) -> f32 {
        let thousandths = match self {
            Self::Same(width) => *width,
            Self::Table(widths) => {
                let index = match character {
                    ' '..='~' => character as usize - 0x20,
                    '\u{A0}'..='\u{FF}' => character as usize - 0xA0 + ASCII,
                    // Dashes, quotation marks and the euro sign; the width of a digit is near in all of the fonts.
                    _ => '0' as usize - 0x20,
                };
                widths[index]
            }
        };
        f32::from(thousandths) / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::StandardWidths;
    use rstest::rstest;

    #[rstest]
    #[case::helvetica("Helvetica", 'W', Some(0.944))]
    #[case::arial("ArialMT", '1', Some(0.556))]
    #[case::oblique("Helvetica-BoldOblique", 'b', Some(0.611))]
    #[case::times("Times-Roman", 'e', Some(0.444))]
    #[case::times_bold("TimesNewRomanPS-BoldMT", 'm', Some(0.833))]
    #[case::times_italic("Times-Italic", 'A', Some(0.611))]
    #[case::times_bold_italic("Times-BoldItalic", '\u{FF}', Some(0.444))]
    #[case::accent("Helvetica", '\u{E9}', Some(0.556))]
    #[case::euro("Helvetica", '\u{20AC}', Some(0.556))]
    #[case::courier("Courier-Bold", 'i', Some(0.6))]
    #[case::narrow("ArialNarrow", 'i', None)]
    #[case::other("Verdana", 'i', None)]
    fn standard_fonts_have_widths(
        #[case] name: &str,
        #[case] character: char,
        #[case] expected: Option<f32>,
    ) {
        assert_eq!(
            StandardWidths::of(name).map(|widths| widths.get(character)),
            expected
        );
    }
}
