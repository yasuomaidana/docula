//! Receipts that are not told apart are one document, and the result has to say so. A page with boxes, and one
//! receipt, must not be reported.

use super::{FOUR, LEFT, RIGHT, Setting, Surface, TWO, folder, invoice, mat, tray};
use crate::scene::{DARK, PAPER, Rect, Scene};
use docula_composer::{JoinReason, JoinedDocument};
use rstest::rstest;

/// A table with what `draw` puts on it, all of which is expected to be one document. Without a surface it is plain
/// and bright.
fn table(surface: Option<Surface>, draw: impl Fn(&mut Scene)) -> Scene {
    let mut scene = match surface {
        Some(surface) => surface.scene(draw),
        None => {
            let mut scene = Scene::new(PAPER);
            draw(&mut scene);
            scene
        }
    };
    scene.dropped.too_large = 0; // The table is in the document.
    scene
}

/// Receipts whose print is too faint, small or blurred to see.
fn blank(scene: &mut Scene, receipts: &[Rect]) {
    for rect in receipts {
        scene.fill(*rect, PAPER);
    }
}

/// A receipt with text on a mat that is seen around it by `margin` pixels. A printed line may be 5 wide here.
fn on_a_mat_of_its_own(scene: &mut Scene, (x, y, width, height): Rect, margin: u32) {
    scene.fill(
        (
            x - margin,
            y - margin,
            width + 2 * margin,
            height + 2 * margin,
        ),
        DARK,
    );
    scene.fill((x, y, width, height), PAPER);
    scene.lines((x, y, width, height));
}

/// The grain of the table looks like print, and nothing on the folder like a receipt.
#[rstest]
fn receipts_without_legible_text_on_a_table_that_is_not_plain_are_reported(
    #[values(
        Surface::Wood,
        Surface::Stone,
        Surface::Dots,
        Surface::Checks,
        Surface::Dim
    )]
    surface: Surface,
    #[values(mat, folder, tray)] ground: fn(&mut Scene),
    #[values(&TWO, &FOUR)] receipts: &[Rect],
) {
    let mut scene = table(Some(surface), |scene| {
        ground(scene);
        blank(scene, receipts);
    });
    scene.expect_joined(JoinReason::NoLegibleText);
    scene.check();
}

/// One receipt and the table around it are one document, and no rows of another receipt get into it.
#[rstest]
fn one_receipt_without_legible_text_is_not_reported(
    #[values(Surface::Wood, Surface::Stone, Surface::Dots)] surface: Surface,
    #[values(mat, folder)] ground: fn(&mut Scene),
) {
    let mut scene = table(Some(surface), |scene| {
        ground(scene);
        blank(scene, &TWO[..1]);
    });
    scene.expect_whole();
    scene.check();
}

/// The text of one receipt shows that the dark ground is a mat.
#[rstest]
fn one_legible_receipt_tells_the_others_apart(
    #[values(Surface::Wood, Surface::Stone, Surface::Dots)] surface: Surface,
) {
    let scene = surface.scene(|scene| {
        mat(scene);
        scene.receipt(LEFT);
        scene.document(RIGHT);
    });
    scene.check();
}

/// Nothing on a plain table looks like print, so it is no page.
#[test]
fn receipts_without_legible_text_on_a_plain_table_are_told_apart() {
    let mut scene = Scene::new(PAPER);
    mat(&mut scene);
    scene.document(LEFT);
    scene.document(RIGHT);
    scene.dropped.too_large = 1; // The table.
    scene.check();
}

const FIELDS: [Rect; 2] = [(170, 160, 140, 90), (330, 160, 140, 90)];

fn panel(scene: &mut Scene, fields: u8) {
    scene.fill((150, 130, 340, 150), DARK);
    for field in FIELDS {
        scene.fill(field, fields);
    }
}

/// The fields are the paper of the invoice, and that is smooth.
#[rstest]
fn white_fields_in_a_dark_panel_of_an_invoice_are_not_reported(
    #[values(Setting::Photo, Setting::Scan)] setting: Setting,
    #[values(0.0, 0.04)] slope: f64,
) {
    invoice(setting, true, slope, |scene| panel(scene, PAPER));
}

/// A false alarm that is known: nothing tells such fields from cards on a dark folder.
#[test]
fn fields_of_another_colour_in_a_dark_panel_are_reported_too() {
    let mut scene = table(None, |scene| {
        for line in 0..4 {
            scene.print((150, 40 + 14 * line), 16);
        }
        panel(scene, 190);
    });
    scene.expect_joined(JoinReason::NoLegibleText);
    scene.check();
}

/// The mat looks like the lines of boxes that are printed on a page.
#[rstest]
#[case::each_on_its_own_mat(|scene: &mut Scene| for rect in TWO {
    on_a_mat_of_its_own(scene, rect, 4);
})]
#[case::on_one_mat(|scene: &mut Scene| {
    scene.fill((216, 126, 208, 228), DARK);
    for rect in TWO {
        on_a_mat_of_its_own(scene, rect, 0);
    }
})]
fn receipts_on_a_mat_with_a_narrow_margin_are_reported(
    #[case] draw: fn(&mut Scene),
    #[values(None, Some(Surface::Wood), Some(Surface::Stone), Some(Surface::Dots))] surface: Option<
        Surface,
    >,
) {
    let mut scene = table(surface, draw);
    scene.expect_joined(JoinReason::NarrowMargin);
    scene.check();
}

/// More than 1 % of the picture, which are 5 pixels here.
#[test]
fn receipts_on_mats_with_a_wider_margin_are_told_apart() {
    let mut scene = Scene::new(PAPER);
    for rect in TWO {
        on_a_mat_of_its_own(&mut scene, rect, 8);
        scene.document(rect);
        scene.lines(rect);
    }
    scene.dropped.too_large = 1; // The table.
    scene.check();
}

#[rstest]
fn one_receipt_on_a_mat_with_a_narrow_margin_is_not_reported(
    #[values(None, Some(Surface::Wood))] surface: Option<Surface>,
) {
    let mut scene = table(surface, |scene| on_a_mat_of_its_own(scene, LEFT, 4));
    scene.expect_whole();
    scene.check();
}

const PARAGRAPHS: [Rect; 2] = [(150, 130, 160, 200), (330, 130, 160, 200)];

fn framed_paragraphs(scene: &mut Scene) {
    for rect in PARAGRAPHS {
        scene.rule(rect, 2);
        scene.lines(rect);
    }
}

/// The page has print of its own, and the paragraphs are on its paper.
#[rstest]
fn framed_paragraphs_on_a_printed_page_are_not_reported(
    #[values(Setting::Photo, Setting::Scan)] setting: Setting,
    #[values(0.0, 0.04)] slope: f64,
) {
    invoice(setting, true, slope, framed_paragraphs);
}

/// A false alarm that is known: a sheet with nothing but two framed blocks of text is what two receipts on narrow
/// mats on a white table look like.
#[test]
fn framed_blocks_of_text_on_a_blank_sheet_are_reported_too() {
    let mut scene = table(None, framed_paragraphs);
    scene.expect_joined(JoinReason::NarrowMargin);
    scene.check();
}

/// The table does not fill the picture, and another receipt comes before it in reading order.
#[test]
fn the_report_names_the_place_of_the_document() {
    let mut scene = Scene::new(DARK);
    scene.receipt((20, 30, 80, 200));
    scene.document((120, 30, 480, 420));
    for rect in [(200, 130, 120, 220), (400, 130, 120, 220)] {
        on_a_mat_of_its_own(&mut scene, rect, 4);
    }
    let reason = JoinReason::NarrowMargin;
    scene.joined.push(JoinedDocument { index: 1, reason });
    scene.check();
}

#[rstest]
#[case(
    JoinReason::NoLegibleText,
    "none of them has a few lines of legible text"
)]
#[case(JoinReason::NarrowMargin, "narrower than 1 % of the picture")]
fn each_reason_has_a_sentence(#[case] reason: JoinReason, #[case] part: &str) {
    assert!(
        reason
            .sentence()
            .starts_with("this may be several receipts: ")
    );
    assert!(reason.sentence().contains(part));
}
