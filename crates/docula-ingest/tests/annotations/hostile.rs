//! Annotations that ask for endless work, or lead nowhere. What is not read is marked.

use crate::fixture::{TITLE, annotation, field, found, page_of, page_with, read};
use crate::pdf_fixture::{HELVETICA, form, pdf_with_catalog, text_layer};
use rstest::rstest;

const UNREAD: (&str, bool) = ("\u{FFFD}", false);

/// The value is not given, because a field further up can say that it is a password.
#[rstest]
#[case::own_parent("/Parent 5 0 R /V (72.50)", "null", &[UNREAD])]
#[case::parents_in_a_circle("/Parent 6 0 R", "<< /Parent 5 0 R /Kids [5 0 R 6 0 R] >>", &[UNREAD])]
fn fields_above_each_other_in_a_circle(
    #[case] entries: &str,
    #[case] parent: &str,
    #[case] expected: &[(&str, bool)],
) {
    let spans = found(&page_of(&field(entries), &[parent.to_string()]));
    assert_eq!(read(&spans), expected);
}

#[test]
fn a_value_far_above_its_field_is_marked() {
    let mut objects: Vec<_> = (6..100)
        .map(|next| format!("<< /Parent {next} 0 R >>"))
        .collect();
    objects[0] = annotation("/Subtype /Widget /Parent 6 0 R");
    objects.push("<< /FT /Tx /V (72.50) >>".to_string());
    assert_eq!(
        read(&found(&page_with("", "", "[5 0 R]", &objects))),
        [UNREAD]
    );
}

#[rstest]
#[case::no_list("(x)", &[UNREAD])]
#[case::missing_list("99 0 R", &[UNREAD])]
#[case::missing_entry("[99 0 R 5 0 R]", &[("72.50", true), UNREAD])]
#[case::entry_that_is_none("[null 5 0 R]", &[("72.50", true)])]
#[case::entry_that_is_no_annotation("[7 5 0 R]", &[("72.50", true), UNREAD])]
#[case::the_same_twice("[5 0 R 5 0 R]", &[("72.50", true)])]
#[case::list_in_its_own_object("6 0 R", &[("72.50", true)])]
fn a_damaged_list(#[case] list: &str, #[case] expected: &[(&str, bool)]) {
    let objects = [field("/V (72.50)"), "[5 0 R]".to_string()];
    assert_eq!(read(&found(&page_with("", "", list, &objects))), expected);
}

/// The text that was read, and whether the page says that something is missing.
fn length_and_mark(bytes: &[u8]) -> (usize, bool) {
    let spans = text_layer(bytes);
    assert_eq!(spans[0].text, TITLE);
    let length = spans.iter().map(|span| span.text.len()).sum();
    (length, spans.iter().any(|span| span.text == UNREAD.0))
}

/// 200,000 characters that many annotations show, or have as their value.
fn long_text() -> String {
    "A".repeat(200_000)
}

fn many(count: usize, entries: &str) -> String {
    let one = |i: usize| {
        let y = i % 800;
        format!(
            "<< /Subtype /FreeText /F 4 /Rect [9 {y} 99 {}] {entries} >>",
            y + 1
        )
    };
    let all: String = (0..count).map(one).collect();
    format!("[{all}]")
}

#[rstest]
#[case::entries(format!("[{}]", "5 0 R ".repeat(500_000)), "null".to_string())]
#[case::short_notes(many(40_000, "/Contents (a)"), "null".to_string())]
#[case::one_long_appearance(
    many(2_000, "/AP << /N 5 0 R >>"),
    form("", &format!("BT /F1 1 Tf ({}) Tj ET", long_text())),
)]
#[case::one_long_text(many(2_000, "/Contents 5 0 R"), format!("({})", long_text()))]
#[case::forms_in_forms(
    many(2_000, "/AP << /N 5 0 R >>"),
    form("/Resources << /XObject << /X 5 0 R /Y 6 0 R >> >>", &"/X Do /Y Do ".repeat(1_000)),
)]
fn work_that_multiplies_ends_soon_and_is_marked(#[case] list: String, #[case] object: String) {
    let next = form(
        "/Resources << /XObject << /Y 5 0 R >> >>",
        &"/Y Do ".repeat(1_000),
    );
    let (length, is_marked) = length_and_mark(&page_with("", "", &list, &[object, next]));
    assert!(is_marked);
    assert!(length < 5_000_000, "{length}");
}

/// Notes that cover the middle of the page, with these entries.
fn over_the_middle(count: usize, entries: &str) -> String {
    let one = |i: usize| format!("<< /F 4 /Rect [0 {} 595 842] {entries} >>", i % 100);
    let all: String = (0..count).map(one).collect();
    format!("[{all}]")
}

/// Print in the middle of the page, too small to reach its edges.
fn tiny(text: &str) -> String {
    format!("BT /F1 0.001 Tf 297 421 Td ({text}) Tj ET")
}

const NOTE: &str = "/Subtype /FreeText /Contents (z)";

/// One annotation needs little work, but each of very many looks at the same long line or list of layers.
#[rstest]
#[case::one_long_line(tiny(&"ab ".repeat(300_000)), over_the_middle(3_000, NOTE))]
#[case::one_long_word(tiny(&"a".repeat(1_000_000)), over_the_middle(3_000, NOTE))]
#[case::layers(String::new(), over_the_middle(10_000, &format!("{NOTE} /OC 6 0 R")))]
#[case::layers_of_appearances(
    String::new(),
    over_the_middle(10_000, "/Subtype /FreeText /AP << /N 7 0 R >>")
)]
#[case::long_list_of_choices(
    String::new(),
    over_the_middle(1, "/Subtype /Widget /FT /Ch /V 8 0 R /AP << /N 9 0 R >>")
)]
fn work_that_annotations_share_is_counted(#[case] content: String, #[case] list: String) {
    let page = format!(
        "/MediaBox [0 0 595 842] /Resources << /Font << /F1 {HELVETICA} >> >> /Annots {list}"
    );
    let objects = [
        "<< /Type /OCG >>".to_string(),
        format!("<< /Type /OCMD /OCGs [{}] >>", "5 0 R ".repeat(300_000)),
        form("/OC 6 0 R", "BT ET"),
        format!("({})", "ab\\n".repeat(100_000)),
        form("", &tiny(&format!("{}b", "a".repeat(500_000)))),
    ];
    let content = format!("BT /F1 10 Tf 72 780 Td ({TITLE}) Tj ET {content}");
    let layers = "/OCProperties << /OCGs [5 0 R] /D << /OFF [5 0 R] >> >>";
    let bytes = pdf_with_catalog(layers, &page, &content, &objects);
    assert!(length_and_mark(&bytes).1);
}

/// Many lines in one value are many spans.
#[test]
fn a_value_with_very_many_lines_is_bounded() {
    let value = "a\\n".repeat(100_000);
    let spans = text_layer(&page_of(&field(&format!("/Ff 4096 /V ({value})")), &[]));
    assert!(spans.len() <= 20_002, "{}", spans.len());
    assert!(spans.iter().any(|span| span.text == UNREAD.0));
}

/// Links are cheap, so a long document full of them is read to its end.
#[test]
fn links_do_not_use_up_the_work() {
    let link = "<< /Type /Annot /Subtype /Link /Rect [9 9 99 99] /Contents (Home) >>";
    let list = format!("[{}]", link.repeat(20_000));
    assert_eq!(found(&page_with("", "", &list, &[])), []);
}
