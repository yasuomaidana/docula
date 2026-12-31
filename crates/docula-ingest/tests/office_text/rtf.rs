//! Rich text: characters, breaks, and what is not read.

use crate::fixture::{RTF, certain_texts, doubts, first_page, read};
use docula_core::Doubt;
use rstest::rstest;

fn rtf(content: &str) -> Vec<u8> {
    format!(r"{{\rtf1\ansi\ansicpg1252\deff0 {content}}}").into_bytes()
}

#[rstest]
#[case::accent(r"caf\'e9 cr\'e8me", &["café crème"])]
#[case::euro(r"12.50 \'80", &["12.50 €"])]
#[case::unicode(r"12.50 \u8364?", &["12.50 €"])]
#[case::unicode_with_code(r"\u8364\'80 5", &["€ 5"])]
#[case::negative(r"\u-255?", &["！"])]
#[case::pair(r"\u-10179?\u-8704?", &["😀"])]
#[case::no_substitute(r"{\uc0\u8364 5}\u8364?6", &["€5€6"])]
#[case::two_substitutes(r"\uc2\u8364 EU9", &["€9"])]
#[case::no_blank_after_a_word(r"{\b Total}\b0  5", &["Total 5"])]
#[case::signs(r"\{a\}\\b\~c\_d\-e", &["{a}\\b\u{A0}c-de"])]
#[case::quotes(r"\ldblquote A\rdblquote\endash\lquote b\rquote\emdash\bullet", &["“A”–‘b’—•"])]
#[case::lines("a\\par b\\line c\\\nd\r\ne", &["a", "b", "c", "de"])]
#[case::separator(r"12\uc0\u8232 50", &["12", "50"])]
#[case::tab(r"Total\tab 100.00", &["Total\t100.00"])]
#[case::cells(r"\trowd\intbl 12\cell 50\cell\row 7", &["12\t50", "7"])]
#[case::other_code_page(r"{\fonttbl{\f0\fcharset0 Arial;}{\f1\fcharset204 Arial;}}\f0\'e9{\f1\'e9}\'e9", &["éйé"])]
#[case::back_to_the_first_font(r"{\fonttbl{\f0\fcharset0 Arial;}{\f1\fcharset204 Arial;}}\pard\plain\f1 \'e9\par\pard\plain caf\'e9 12.50 \'80\par", &["й", "café 12.50 €"])]
#[case::text_field(r"{\field{\*\fldinst FORMTEXT {\*\formfield{\fftype0}}}{\fldrslt 50}}", &["50"])]
#[case::two_bytes(r"{\fonttbl{\f0\fcharset128 Gothic;}}\f0\'93\'fa\'96\'7b", &["日本"])]
#[case::bullet(r"{\fonttbl{\f0\fcharset0 Arial;}{\f3\fcharset2 Symbol;}}{\listtext\f3\'b7\tab}a", &["•\ta"])]
#[case::settings(r"{\colortbl;\red0;}{\stylesheet{\s1 Heading;}}{\info{\author Ann}}{\*\generator X;}a", &["a"])]
#[case::link(r#"{\field{\*\fldinst HYPERLINK "x"}{\fldrslt here}}"#, &["here"])]
#[case::file_in_utf8("né", &["né"])]
fn text_is_whole(#[case] content: &str, #[case] expected: &[&str]) {
    assert_eq!(certain_texts(RTF, rtf(content)), expected);
}

#[rstest]
#[case::symbol(r"{\fonttbl{\f3\fcharset2 Wingdings;}}5\f3\'fc", "5\u{FFFD}")]
#[case::private_use(r"5\u-4048?", "5\u{F030}")]
#[case::half_a_pair(r"5\u-10179?", "5\u{FFFD}")]
#[case::half_a_pair_then_text(r"\u-10179?5", "\u{FFFD}5")]
#[case::not_a_code(r"5\'zz", "5\u{FFFD}zz")]
fn a_code_without_a_character_is_in_doubt(#[case] content: &str, #[case] expected: &str) {
    let spans = first_page(RTF, rtf(content));
    assert_eq!(spans[0].text, expected);
    assert_eq!(doubts(&spans), [Doubt::UnreadableText]);
}

#[test]
fn a_code_page_that_is_not_known_is_in_doubt() {
    let spans = first_page(RTF, br"{\rtf1\pc a\'82}".to_vec());
    assert_eq!(spans[0].text, "a\u{FFFD}");
    assert_eq!(doubts(&spans), [Doubt::UnreadableText]);
}

#[rstest]
#[case::header(r"{\header Page}a", &[Doubt::UnreadPart])]
#[case::footer(r"{\footerf \u8364?}a", &[Doubt::UnreadPart])]
#[case::footnote(r"a{\footnote net}", &[Doubt::UnreadPart])]
#[case::comment(r"a{\*\annotation why}", &[Doubt::UnreadPart])]
#[case::text_box(r"a{\shp{\*\shpinst{\sp{\sn x}}{\shptxt 50}}}", &[Doubt::UnreadPart])]
#[case::deleted(r"a{\deleted 50}", &[Doubt::UnreadPart])]
#[case::formula(r"a{\mmath{\*\moMath{\*\moMathPr x}{\mr x=50}}}", &[Doubt::UnreadPart])]
#[case::check_box(r"a{\field{\*\fldinst FORMCHECKBOX {\*\formfield{\fftype1\ffres1}}}{\fldrslt}}", &[Doubt::UnreadPart])]
#[case::list_to_choose_from(r"a{\field{\*\fldinst FORMDROPDOWN {\*\formfield{\fftype2}}}{\fldrslt}}", &[Doubt::UnreadPart])]
#[case::picture(r"a{\*\shppict{\pict\pngblip 8950}}", &[Doubt::UnreadPicture])]
#[case::both(r"a{\pict 8950}{\pict 8950}{\header b}", &[Doubt::UnreadPicture, Doubt::UnreadPart])]
#[case::empty_header(r"{\header\pard\par}a", &[])]
fn what_is_not_read_is_named(#[case] content: &str, #[case] expected: &[Doubt]) {
    let spans = first_page(RTF, rtf(content));
    assert_eq!(spans[0].text, "a");
    assert_eq!(doubts(&spans), expected);
}

/// Only the text between the two words is deleted.
#[rstest]
#[case::deleted0(r"a \deleted 50\deleted0  60\par\pard\plain Total 70\par", &["a  60", "Total 70"])]
#[case::plain(r"a \deleted 50\plain  60", &["a  60"])]
#[case::group(r"a{\deleted 50} 60", &["a 60"])]
fn text_after_deleted_text_is_read(#[case] content: &str, #[case] expected: &[&str]) {
    let spans = first_page(RTF, rtf(content));
    let texts: Vec<_> = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(texts, [expected, &["\u{FFFD}"]].concat());
    assert_eq!(doubts(&spans), [Doubt::UnreadPart]);
}

#[rstest]
#[case::cut_off(r"{\rtf1 a{\b b}")]
#[case::other_file("a, b")]
#[case::binary_cut_off(r"{\rtf1 a{\pict\bin900 b}}")]
fn a_broken_file_is_an_error(#[case] content: &str) {
    read(RTF, content.into()).expect_err("broken");
}
