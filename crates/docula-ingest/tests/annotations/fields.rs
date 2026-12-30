//! The values of form fields: what the page shows, compared with what the file says.

use crate::fixture::{
    RECT, annotation, appearance, assert_is_in, drawn, field, form_of, found, page_of, page_with,
    read,
};
use crate::pdf_fixture::{HELVETICA, picture, stream};
use rstest::rstest;

const AP: &str = "/AP << /N 6 0 R >>";
const REDRAWN: &str = "/NeedAppearances true";

/// The page shows the appearance, so that is read. `NeedAppearances` tells viewers to show the value instead.
#[rstest]
#[case::same("", "/V (72.50)", appearance("72.50"), &[("72.50", true)])]
#[case::no_value("", "", appearance("72.50"), &[("72.50", true)])]
#[case::other_value("", "/V (99.90)", appearance("72.50"), &[("72.50", false)])]
#[case::other_format("", "/V (1234.5)", appearance("1,234.50"), &[("1,234.50", true)])]
#[case::cleared_value("", "/V ()", appearance("72.50"), &[("72.50", false)])]
#[case::empty_appearance("", "/V (72.50)", drawn("/Tx BMC EMC"), &[("72.50", false)])]
#[case::appearance_that_is_null("", "/V (72.50)", "null".to_string(), &[("72.50", true)])]
#[case::appearance_that_is_no_form("", "/V (72.50)", "(x)".to_string(), &[("72.50", false)])]
#[case::redrawn(REDRAWN, "/V (72.50)", drawn("/Tx BMC EMC"), &[("72.50", true)])]
#[case::redrawn_with_another_value(REDRAWN, "/V (99.90)", appearance("72.50"), &[("99.90", false)])]
#[case::redrawn_without_a_value(REDRAWN, "", appearance("72.50"), &[("72.50", false)])]
#[case::empty("", "/V ()", drawn(""), &[])]
#[case::never_filled("", "", drawn(""), &[])]
#[case::value_that_is_no_text("", "/V 72.5", drawn(""), &[("\u{FFFD}", false)])]
#[case::whole_number("", "/V 72", appearance("72"), &[("72", true)])]
#[case::formatted_value_alone("", "/RV (<p>72</p>)", "null".to_string(), &[("\u{FFFD}", false)])]
fn a_text_field(
    #[case] form: &str,
    #[case] entries: &str,
    #[case] shown: String,
    #[case] expected: &[(&str, bool)],
) {
    let objects = [field(&format!("{entries} {AP}")), shown];
    let spans = found(&page_with(form, "", "[5 0 R]", &objects));
    assert_eq!(read(&spans), expected);
}

/// The digits in the cells of a form are far apart. The value says that they are one number.
#[test]
fn digits_in_cells_are_one_number() {
    let cells = "BT /Helv 10 Tf 7 6 Td (1) Tj 20 0 Td (2) Tj 20 0 Td (5) Tj 20 0 Td (0) Tj ET";
    let entries = format!("/Ff 16777216 /MaxLen 10 /V (1250) {AP}");
    let spans = found(&page_of(&field(&entries), &[drawn(cells)]));
    assert_eq!(read(&spans), [("1250", true)]);
    assert_is_in(&spans[0], [107.0, 600.0, 175.0, 620.0]);
}

/// The page paints an accent on its letter, or a letter with its accent.
#[test]
fn an_accent_of_its_own_is_the_same_letter() {
    let objects = [
        field(&format!("/V <FEFF00650301> {AP}")),
        appearance("\\351"),
    ];
    let spans = found(&page_with("", "", "[5 0 R]", &objects));
    assert_eq!(read(&spans), [("\u{E9}", true)]);
}

/// Each line keeps its place. A number that is cut in two by the end of a line is in doubt.
#[rstest]
#[case::lines("/V (Main Street 5\\nBerlin)", "(Main Street 5) Tj 0 -9 Td (Berlin) Tj", &[("Main Street 5", true), ("Berlin", true)])]
#[case::cut_in_two("/V (1250)", "(12) Tj 0 -9 Td (50) Tj", &[("12", false), ("50", false)])]
fn a_field_with_several_lines(
    #[case] value: &str,
    #[case] show: &str,
    #[case] expected: &[(&str, bool)],
) {
    let form = drawn(&format!("BT /Helv 8 Tf 2 12 Td {show} ET"));
    let spans = found(&page_of(&field(&format!("/Ff 4096 {value} {AP}")), &[form]));
    assert_eq!(read(&spans), expected);
    assert!(spans[0].bbox.top_left.y < spans[1].bbox.top_left.y);
}

#[rstest]
#[case::pdf_doc_encoding("(M\\374ller \\240 5)", "Müller € 5")]
#[case::utf16("<FEFF004D00FC006C006C00650072>", "Müller")]
#[case::utf16_low_byte_first("<FFFE4D00FC00>", "Mü")]
#[case::utf8("<EFBBBF4DC3BC>", "Mü")]
#[case::byte_without_a_character("(7\\2372)", "7\u{FFFD}2")]
#[case::cut_off("<FEFF00370032 35>", "72\u{FFFD}")]
#[case::stream("6 0 R", "from a stream")]
#[case::language("<FEFF001B0065006E001B00410042>", "AB")]
#[case::language_and_country("<FEFF0041001B0065006E00550053001B0042>", "AB")]
#[case::mark_that_names_no_language("<FEFF0041001B0042>", "A\u{FFFD}B")]
#[case::accent_of_its_own("<FEFF00650301>", "\u{E9}")]
fn a_value_is_decoded(#[case] value: &str, #[case] expected: &str) {
    let bytes = page_of(
        &field(&format!("/V {value}")),
        &[stream("", "from a stream")],
    );
    let is_certain = !expected.contains('\u{FFFD}');
    assert_eq!(read(&found(&bytes)), [(expected, is_certain)]);
}

/// Text without an appearance stands in a line of its own height, not in all of a high field. Else it would be put into
/// a line with what is printed beside the field.
#[rstest]
#[case::one_line("/V (Ann)", &[[592.0, 608.0]])]
#[case::several_lines("/Ff 4096 /V (Ann\\nBerlin)", &[[685.0, 700.0], [670.0, 686.0]])]
#[case::same_line_twice("/Ff 4096 /V (5\\n5)", &[[685.0, 700.0], [670.0, 686.0]])]
#[case::font_size("/Ff 4096 /DA (0 g /Helv 20 Tf) /V (Ann)", &[[676.0, 700.0]])]
#[case::size_of_the_form("/Ff 4096 /V (Ann)", &[[685.0, 700.0]])]
#[case::size_left_to_the_viewer("/Ff 4096 /DA (/Helv 0 Tf) /V (Ann)", &[[685.0, 700.0]])]
#[case::style_that_is_too_long("/Ff 4096 /DA (LONG /Helv 20 Tf) /V (Ann)", &[[685.0, 700.0]])]
#[case::size_beyond_the_field("/Ff 4096 /DA (/Helv 9999 Tf) /V (Ann)", &[[500.0, 700.0]])]
#[case::password("/Ff 8192 /V (secret)", &[[592.0, 608.0]])]
#[case::check_box("/FT /Btn /V /Yes", &[[592.0, 608.0]])]
fn text_in_a_high_field_has_the_height_of_a_line(
    #[case] entries: &str,
    #[case] expected: &[[f32; 2]],
) {
    let entries = entries.replace("LONG", &"0 g ".repeat(250));
    let field = field(&entries).replace(RECT, "/Rect [100 500 300 700]");
    let spans = found(&page_with("/DA (/Helv 12 Tf)", "", "[5 0 R]", &[field]));
    assert_eq!(spans.len(), expected.len());
    for (span, [low, high]) in spans.iter().zip(expected) {
        assert_is_in(span, [100.0, *low, 300.0, *high]);
        assert!(span.bbox.height() * 842.0 > 14.0);
    }
}

/// The place of the text is an estimate, so a value that was flattened is looked for in all of the field. A word of
/// other text there is not the value.
#[rstest]
#[case::flattened("(5) Tj", &[("5", true)])]
#[case::other_text("(max 5 items) Tj", &[("max 5 items", true), ("5", true)])]
fn a_high_field_and_the_text_of_the_page(#[case] show: &str, #[case] expected: &[(&str, bool)]) {
    let content = format!("BT /F1 10 Tf 102 520 Td {show} ET");
    let field = field("/Ff 4096 /V (5)").replace(RECT, "/Rect [100 500 300 700]");
    let spans = found(&page_with("", &content, "[5 0 R]", &[field]));
    assert_eq!(read(&spans), expected);
}

/// A field inherits its kind, its value and its flags.
#[rstest]
#[case::value("/FT /Tx /V (72.50)", &[("72.50", true)])]
#[case::password("/FT /Tx /Ff 8192 /V (secret)", &[("\u{FFFD}", false)])]
#[case::password_of_no_kind("/Ff 8192 /V (secret)", &[("\u{FFFD}", false)])]
#[case::grandparent("/Parent 8 0 R", &[("72.50", true)])]
#[case::null_on_the_way("/V null /Parent 8 0 R", &[("72.50", true)])]
fn a_field_inherits(#[case] parent: &str, #[case] expected: &[(&str, bool)]) {
    let kid = annotation("/Subtype /Widget /V null /Parent 7 0 R");
    let above = "<< /FT /Tx /V (72.50) >>".to_string();
    let objects = ["null".to_string(), format!("<< {parent} >>"), above];
    assert_eq!(read(&found(&page_of(&kid, &objects))), expected);
}

#[rstest]
#[case::value("/V (secret)", "null".to_string())]
#[case::shown_in_clear("", appearance("secret"))]
#[case::both("/V (secret)", appearance("******"))]
fn a_password_is_never_given(#[case] value: &str, #[case] form: String) {
    let bytes = page_of(&field(&format!("/Ff 8192 {value} {AP}")), &[form]);
    assert_eq!(read(&found(&bytes)), [("\u{FFFD}", false)]);
}

#[test]
fn an_empty_password_is_nothing() {
    let bytes = page_of(&field(&format!("/Ff 8192 /V () {AP}")), &[drawn("")]);
    assert_eq!(read(&found(&bytes)), []);
}

const OPTIONS: &str = "/Opt [[(de) (Germany)] [(fr) (France)] (Spain)]";

/// The value is the name of an option in the file; the page shows its text. A list shows all of its options.
#[rstest]
#[case::menu(1 << 17, "/V (de)", appearance("Germany"), &[("Germany", true)])]
#[case::menu_without_an_appearance(1 << 17, "/V (de)", "null".to_string(), &[("Germany", true)])]
#[case::name_in_another_encoding(1 << 17, "/V <FEFF00640065>", "null".to_string(), &[("Germany", true)])]
#[case::list_with_a_broken_appearance(0, "", "(x)".to_string(), &[("\u{FFFD}", false)])]
#[case::menu_with_another_text(1 << 17, "/V (fr)", appearance("Germany"), &[("Germany", false)])]
#[case::list(0, "/V (fr)", appearance("Germany France Spain"), &[("France", true)])]
#[case::two_of_a_list(0, "/V [(de) (Spain)]", appearance("Germany France Spain"), &[("Germany", true), ("Spain", true)])]
#[case::list_that_does_not_show_it(0, "/V (fr)", appearance("Germany"), &[("France", false)])]
#[case::nothing_chosen(0, "", appearance("Germany France Spain"), &[])]
#[case::chosen_by_place_only(0, "/I [1]", appearance("Germany France Spain"), &[("\u{FFFD}", false)])]
fn a_choice(
    #[case] flags: u32,
    #[case] value: &str,
    #[case] form: String,
    #[case] expected: &[(&str, bool)],
) {
    let entries = format!("/Subtype /Widget /FT /Ch /Ff {flags} {OPTIONS} {value} {AP}");
    assert_eq!(
        read(&found(&page_of(&annotation(&entries), &[form]))),
        expected
    );
}

const STATES: &str = "/AP << /N << /Yes 6 0 R /Off 7 0 R >> >>";
const ON: &str = "\u{2612}";
const OFF: &str = "\u{2610}";

/// The sign of a box can be a drawing, so it is always given as one of two characters.
#[rstest]
#[case::on("/V /Yes /AS /Yes", STATES, ON, true)]
#[case::off("/V /Off /AS /Off", STATES, OFF, true)]
#[case::never_touched("/AS /Off", STATES, OFF, true)]
#[case::state_alone("/AS /Yes", STATES, ON, true)]
#[case::value_says_off("/V /Off /AS /Yes", STATES, ON, false)]
#[case::value_says_on("/V /Yes /AS /Off", STATES, OFF, false)]
#[case::no_state("/V /Yes", STATES, ON, false)]
#[case::no_appearance("/V /Yes", "", ON, true)]
#[case::state_without_an_appearance("/V /Yes /AS /Yes", "/AP << /N << /Off 7 0 R >> >>", ON, false)]
#[case::one_appearance_for_all("", AP, OFF, false)]
fn a_check_box(
    #[case] state: &str,
    #[case] appearances: &str,
    #[case] sign: &str,
    #[case] is_certain: bool,
) {
    let entries = format!("/Subtype /Widget /FT /Btn {state} {appearances}");
    let objects = [drawn("1 1 m 19 19 l S"), drawn("")];
    let spans = found(&page_of(&annotation(&entries), &objects));
    assert_eq!(read(&spans), [(sign, is_certain)]);
    assert_is_in(&spans[0], [100.0, 600.0, 300.0, 620.0]);
}

/// The page can have the label and the box in one piece of text.
#[test]
fn a_check_box_stands_in_the_text_of_the_page() {
    let content = "BT /F1 10 Tf 150 606 Td (Goods were paid in cash) Tj ET";
    let entries = format!("/Subtype /Widget /FT /Btn /V /Yes /AS /Yes {STATES}");
    let objects = [annotation(&entries), drawn("1 1 m 19 19 l S")];
    let spans = found(&page_with("", content, "[5 0 R]", &objects));
    assert_eq!(
        read(&spans),
        [("Goods were paid in cash", true), (ON, true)]
    );
}

/// The value of the group names the button that is on.
#[test]
fn radio_buttons_belong_to_a_group() {
    let button = |x: u32, name: &str, state: &str| {
        format!(
            "<< /Type /Annot /Subtype /Widget /F 4 /Rect [{x} 600 {} 610] /Parent 8 0 R /AS /{state} \
             /AP << /N << /{name} 9 0 R >> >> >>",
            x + 10
        )
    };
    let objects = [
        button(100, "cash", "Off"),
        button(200, "card", "card"),
        button(300, "bill", "Off"),
        "<< /FT /Btn /Ff 32768 /V /card /Kids [5 0 R 6 0 R 7 0 R] >>".to_string(),
        drawn("BT /Helv 10 Tf 2 2 Td (l) Tj ET"),
    ];
    let spans = found(&page_with("", "", "[5 0 R 6 0 R 7 0 R]", &objects));
    assert_eq!(read(&spans), [(OFF, true), (ON, true), (OFF, true)]);
}

/// A label in the appearance is text of the page; a push button is no value.
#[rstest]
#[case::label("/AS /Yes", &[(ON, true), ("Paid", true)])]
#[case::push_button("/AS /Yes /Ff 65536", &[])]
fn text_in_a_button(#[case] entries: &str, #[case] expected: &[(&str, bool)]) {
    let entries = format!("/Subtype /Widget /FT /Btn {entries} {STATES}");
    let bytes = page_of(&annotation(&entries), &[appearance("Paid"), drawn("")]);
    assert_eq!(read(&found(&bytes)), expected);
}

/// The text of a signature is read. Its picture is not, as with a signature on a page, and is not marked.
#[rstest]
#[case::seen(RECT, &[("Signed by Ann", true)])]
#[case::not_seen("/Rect [0 0 0 0]", &[])]
fn a_signature(#[case] rect: &str, #[case] expected: &[(&str, bool)]) {
    let entries = format!("<< /Subtype /Widget /FT /Sig /F 132 {rect} /V 8 0 R {AP} >>");
    let resources =
        format!("/Resources << /Font << /Helv {HELVETICA} >> /XObject << /X 7 0 R >> >>");
    let content = "BT /Helv 10 Tf 2 6 Td (Signed by Ann) Tj ET q 20 0 0 20 90 0 cm /X Do Q";
    let form = form_of("/BBox [0 0 200 20]", &resources, content);
    let signature = "<< /Type /Sig /Name (Ann) >>".to_string();
    let bytes = page_of(&entries, &[form, picture(""), signature]);
    assert_eq!(read(&found(&bytes)), expected);
}

/// An appearance without resources of its own uses those of the form.
#[test]
fn an_appearance_uses_the_fonts_of_the_form() {
    let form = form_of(
        "/BBox [0 0 200 20]",
        "",
        "BT /Helv 10 Tf 2 6 Td (72.50) Tj ET",
    );
    let fonts = format!("/DR << /Font << /Helv {HELVETICA} >> >>");
    let bytes = page_with(
        &fonts,
        "",
        "[5 0 R]",
        &[field(&format!("/V (72.50) {AP}")), form],
    );
    assert_eq!(read(&found(&bytes)), [("72.50", true)]);
}

/// A form that only the viewer builds (XFA) holds a page that says "please wait".
#[test]
fn a_form_that_the_viewer_builds_is_marked() {
    let page = format!("/MediaBox [0 0 595 842] /Resources << /Font << /F1 {HELVETICA} >> >>");
    let content = "BT /F1 10 Tf 72 780 Td (Invoice of Acme Corp) Tj ET";
    let bytes = crate::pdf_fixture::pdf_with_catalog("/NeedsRendering true", &page, content, &[]);
    assert_eq!(read(&found(&bytes)), [("\u{FFFD}", false)]);
}
