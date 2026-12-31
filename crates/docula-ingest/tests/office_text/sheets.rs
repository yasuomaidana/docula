//! Order of the sheets and slides, and the values of cells.

use crate::fixture::{
    ODS, PPTX, XLSX, body_xml, certain_texts, doubts, file_with, first_page, paragraph, read,
    zip_archive,
};
use docula_core::{Doubt, OfficeFormat};
use docula_ingest::SpreadsheetReader;
use rstest::rstest;

const WORKBOOK: &str = r#"<workbook><sheets>
    <sheet name="Sum &amp; tax" sheetId="1" r:id="rId7"/><sheet name="Old" sheetId="2" r:id="rId1"/><sheet name="x" sheetId="3" r:id="rId2"/>
</sheets></workbook>"#;
const WORKBOOK_LINKS: &str = r#"<Relationships>
    <Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/>
    <Relationship Id="rId7" Target="worksheets/sheet10.xml"/>
</Relationships>"#;
const DECK: &str = r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId7"/><p:sldId id="257" r:id="rId1"/><p:sldId id="258" r:id="rId2"/></p:sldIdLst></p:presentation>"#;
const DECK_LINKS: &str = r#"<Relationships>
    <Relationship Id="rId1" Target="slides/slide1.xml"/><Relationship Id="rId2" Target="/ppt/slides/slide2.xml"/>
    <Relationship Id="rId7" Target="slides/slide10.xml"/>
</Relationships>"#;

/// The parts 1, 2 and 10 of a file, each with its number as text.
fn numbered(format: OfficeFormat, folder: &str) -> Vec<(String, String)> {
    let part = |number: u32| {
        let content = paragraph(format, &number.to_string());
        (format!("{folder}{number}.xml"), body_xml(format, &content))
    };
    [1, 10, 2].map(part).to_vec()
}

#[rstest]
#[case::workbook(XLSX, "xl/worksheets/sheet", &[("xl/workbook.xml", WORKBOOK), ("xl/_rels/workbook.xml.rels", WORKBOOK_LINKS)], ["10", "1", "2"])]
#[case::sheets_alone(XLSX, "xl/worksheets/sheet", &[], ["1", "2", "10"])]
#[case::deck(PPTX, "ppt/slides/slide", &[("ppt/presentation.xml", DECK), ("ppt/_rels/presentation.xml.rels", DECK_LINKS)], ["10", "1", "2"])]
#[case::slides_alone(PPTX, "ppt/slides/slide", &[], ["1", "2", "10"])]
fn pages_are_in_the_order_of_the_file(
    #[case] format: OfficeFormat,
    #[case] folder: &str,
    #[case] lists: &[(&str, &str)],
    #[case] expected: [&str; 3],
) {
    let parts = numbered(format, folder);
    let parts = parts
        .iter()
        .map(|(name, xml)| (name.as_str(), xml.as_str()));
    let file = zip_archive(&parts.chain(lists.iter().copied()).collect::<Vec<_>>());
    let pages = read(format, file).expect("the file is read");
    let texts: Vec<_> = pages.iter().map(|page| page[0].text.as_str()).collect();
    assert_eq!(texts, expected);
}

#[test]
fn a_sheet_has_its_name() {
    let parts = numbered(XLSX, "xl/worksheets/sheet");
    let mut parts: Vec<_> = parts
        .iter()
        .map(|(name, xml)| (name.as_str(), xml.as_str()))
        .collect();
    parts.extend([
        ("xl/workbook.xml", WORKBOOK),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_LINKS),
    ]);
    let workbook = SpreadsheetReader::read_xlsx(&zip_archive(&parts)).expect("workbook");
    assert_eq!(workbook.sheets[0].name, "Sum & tax");
}

#[rstest]
#[case::no_link("<Relationships/>")]
#[case::no_part(
    r#"<Relationships><Relationship Id="rId1" Target="worksheets/gone.xml"/></Relationships>"#
)]
fn a_missing_sheet_is_an_error(#[case] links: &str) {
    let list = r#"<workbook><sheets><sheet name="a" r:id="rId1"/></sheets></workbook>"#;
    let others = [
        ("xl/workbook.xml", list),
        ("xl/_rels/workbook.xml.rels", links),
    ];
    read(XLSX, file_with(XLSX, &paragraph(XLSX, "a"), &others)).expect_err("a sheet is missing");
}

fn with_strings(cells: &str, strings: &str) -> Vec<u8> {
    let content = format!("<sheetData>{cells}</sheetData>");
    file_with(XLSX, &content, &[("xl/sharedStrings.xml", strings)])
}

#[rstest]
#[case::references("<sst><si><t>AT&amp;T</t></si><si><t>&#8364;</t></si></sst>", &["AT&T", "€"])]
#[case::runs("<sst><si><r><t>A</t></r><r><t>&amp;B</t></r></si><si><t>c</t></si></sst>", &["A&B", "c"])]
#[case::reading_aid("<sst><si><t>A</t><rPh><t>x</t></rPh></si><si><t>c</t></si></sst>", &["A", "c"])]
#[case::empty_string("<sst><si><t/></si><si><t>c</t></si></sst>", &["c"])]
#[case::prefix("<x:sst><x:si><x:t>A</x:t></x:si><x:si><x:t>c</x:t></x:si></x:sst>", &["A", "c"])]
fn shared_strings_are_whole(#[case] strings: &str, #[case] expected: &[&str]) {
    let cells = r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>"#;
    assert_eq!(certain_texts(XLSX, with_strings(cells, strings)), expected);
}

/// The number of a string is not its text.
#[rstest]
#[case::number_too_high("<sst><si><t>a</t></si></sst>")]
#[case::unknown_reference("<sst><si/><si/><si/><si/><si><t>&euro;</t></si></sst>")]
fn a_string_that_is_not_there_is_in_doubt(#[case] strings: &str) {
    let spans = first_page(
        XLSX,
        with_strings(r#"<row><c t="s"><v>4</v></c></row>"#, strings),
    );
    assert_eq!(spans[0].text, "\u{FFFD}");
    assert_eq!(doubts(&spans), [Doubt::UnreadableText]);
}

#[test]
fn broken_shared_strings_are_an_error() {
    let file = with_strings("<row><c><v>4</v></c></row>", "<sst><si><t>a</t></si>");
    read(XLSX, file).expect_err("the strings are cut off");
}

#[rstest]
#[case::given(r#"<row r="3"><c r="C3"><v>5</v></c></row>"#, &["C3"])]
#[case::counted("<row><c><v>5</v></c><c/><c><v>5</v></c></row><row><c><v>5</v></c></row>", &["A1", "C1", "A2"])]
#[case::mixed(r#"<row r="4"><c r="C4"><v>5</v></c><c><v>5</v></c></row><row><c><v>5</v></c></row>"#, &["C4", "D4", "A5"])]
fn a_cell_has_its_place(#[case] rows: &str, #[case] expected: &[&str]) {
    let file = with_strings(rows, "<sst/>");
    let sheet = SpreadsheetReader::read_xlsx(&file)
        .expect("sheet")
        .sheets
        .remove(0);
    let places: Vec<_> = sheet
        .cells
        .iter()
        .map(|cell| cell.reference.as_str())
        .collect();
    assert_eq!(places, expected);
}

/// Programs that do not calculate leave the result out.
#[rstest]
#[case::no_result("<c><f>A1+1</f></c>", &["\u{FFFD}"])]
#[case::empty_result("<c><f>A1+1</f><v/></c>", &["\u{FFFD}"])]
#[case::result("<c><f>A1+1</f><v>7</v></c>", &["7"])]
#[case::empty_text(r#"<c t="str"><f>B1</f><v></v></c>"#, &[])]
fn a_formula_gives_its_result(#[case] cell: &str, #[case] expected: &[&str]) {
    let spans = first_page(XLSX, with_strings(&format!("<row>{cell}</row>"), "<sst/>"));
    let texts: Vec<_> = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(texts, expected);
    assert_eq!(doubts(&spans).len(), usize::from(expected == ["\u{FFFD}"]));
}

/// XlsxWriter stores 0 for every formula, and asks the program that opens the file to calculate.
#[rstest]
#[case::not_calculated("1", "<c><f>A1+1</f><v>0</v></c>", "\u{FFFD}")]
#[case::not_calculated_true("true", "<c><f>A1+1</f><v>0.0</v></c>", "\u{FFFD}")]
#[case::other_result("1", "<c><f>A1+1</f><v>7</v></c>", "7")]
#[case::no_formula("1", "<c><v>0</v></c>", "0")]
#[case::calculated("0", "<c><f>A1+1</f><v>0</v></c>", "0")]
fn a_result_of_0_can_mean_not_calculated(
    #[case] on_load: &str,
    #[case] cell: &str,
    #[case] expected: &str,
) {
    let list = format!(
        r#"<workbook><sheets><sheet name="a" r:id="rId1"/></sheets><calcPr fullCalcOnLoad="{on_load}"/></workbook>"#
    );
    let others = [
        ("xl/workbook.xml", list.as_str()),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_LINKS),
    ];
    let content = format!("<sheetData><row>{cell}</row></sheetData>");
    let spans = first_page(XLSX, file_with(XLSX, &content, &others));
    assert_eq!(spans[0].text, expected);
    assert_eq!(doubts(&spans).len(), usize::from(expected == "\u{FFFD}"));
}

/// OpenDocument does not ask for a text beside the value.
#[rstest]
#[case::value(r#"office:value-type="float" office:value="1250.5""#, &["\u{FFFD}"])]
#[case::formula(r#"table:formula="of:=1+1""#, &["\u{FFFD}"])]
#[case::string(r#"office:value-type="string" office:string-value="AB""#, &["\u{FFFD}"])]
#[case::empty_string(r#"table:formula="of:=B1" office:value-type="string" office:string-value="""#, &[])]
#[case::format_only(r#"table:style-name="ce1""#, &[])]
fn an_ods_value_without_text_is_named(#[case] attributes: &str, #[case] expected: &[&str]) {
    let row = format!("<table:table-row><table:table-cell {attributes}/></table:table-row>");
    let spans = first_page(ODS, file_with(ODS, &row, &[]));
    let texts: Vec<_> = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(texts, expected);
    assert_eq!(doubts(&spans), vec![Doubt::UnreadableText; expected.len()]);
}

/// The highest column that a number of 64 bits can hold.
#[test]
fn a_cell_far_to_the_right_does_not_overflow() {
    let cells = r#"<row><c r="GKGWBYLWRXTLPO1"><v>5</v></c><c><v>6</v></c></row>"#;
    assert_eq!(first_page(XLSX, with_strings(cells, "<sst/>")).len(), 2);
}

#[rstest]
#[case::columns(r#"<table:table-row><table:table-cell table:number-columns-repeated="3"><text:p>5</text:p></table:table-cell></table:table-row>"#, &["A1", "B1", "C1"])]
#[case::rows(r#"<table:table-row table:number-rows-repeated="2"><table:table-cell/><table:table-cell><text:p>5</text:p></table:table-cell></table:table-row>"#, &["B1", "B2"])]
#[case::empty_cells(r#"<table:table-row table:number-rows-repeated="1000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row><table:table-row><table:table-cell table:number-columns-repeated="150"/><table:table-cell><text:p>5</text:p></table:table-cell></table:table-row>"#, &["EU1001"])]
#[case::merged(r#"<table:table-row><table:table-cell><text:p>5</text:p></table:table-cell><table:covered-table-cell/><table:table-cell><text:p>5</text:p></table:table-cell></table:table-row>"#, &["A1", "C1"])]
fn repeated_cells_are_all_there(#[case] rows: &str, #[case] expected: &[&str]) {
    let file = file_with(ODS, rows, &[]);
    let sheet = SpreadsheetReader::read_ods(&file)
        .expect("sheet")
        .sheets
        .remove(0);
    let places: Vec<_> = sheet
        .cells
        .iter()
        .map(|cell| cell.reference.as_str())
        .collect();
    assert_eq!(places, expected);
    assert!(sheet.cells.iter().all(|cell| cell.value == "5"));
}

/// A file of a few bytes must not fill the memory.
#[test]
fn too_many_repeated_cells_are_an_error() {
    let rows = r#"<table:table-row table:number-rows-repeated="1000000"><table:table-cell table:number-columns-repeated="16000"><text:p>5</text:p></table:table-cell></table:table-row>"#;
    read(ODS, file_with(ODS, rows, &[])).expect_err("16 thousand million cells");
}
