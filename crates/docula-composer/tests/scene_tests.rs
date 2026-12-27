//! Every kind of picture that a rule for "what lies within a bright region" once got wrong, in one table. A change of
//! the rule has to pass all of them. They are drawn small: 640 x 480, where a line may be 5 pixels wide.

#[path = "common/scene.rs"]
mod scene;

use rstest::rstest;
use scene::{DARK, PAPER, Rect, Scene};

/// The table of an invoice, from (150, 130) on, 340 wide.
#[derive(Clone, Copy)]
struct Table {
    rows: u32,
    columns: &'static [u32],
    /// Height of the dark bar above, in the middle and below; 0 for none.
    bars: [u32; 3],
    /// Width of the dark column on the left.
    side: u32,
    line: u32,
}

const ROWS: Table = Table {
    rows: 5,
    columns: &[340],
    bars: [0; 3],
    side: 0,
    line: 2,
};
const CELLS: Table = Table {
    columns: &[140, 100, 100],
    ..ROWS
};

impl Table {
    fn draw(self, scene: &mut Scene) {
        let (left, mut y) = (150, 130);
        let width: u32 = self.columns.iter().sum();
        for row in 0..=self.rows {
            let bar = match row {
                0 => self.bars[0],
                row if row == self.rows => self.bars[2],
                row if row == self.rows / 2 => self.bars[1],
                _ => 0,
            };
            scene.fill((left, y, width, bar), DARK);
            y += bar;
            if row == self.rows {
                break;
            }
            let mut x = left;
            for column in self.columns {
                scene.rule((x, y, *column, 40), self.line);
                scene.print((x + 12, y + 14), 6);
                x += column;
            }
            scene.fill((left, y, self.side, 40), DARK);
            y += 40;
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Setting {
    /// Paper on a dark ground.
    Photo,
    /// The paper is the whole picture.
    Scan,
}

fn invoice(setting: Setting, is_printed: bool, slope: f64, draw: impl Fn(&mut Scene)) {
    let mut scene = match setting {
        Setting::Photo => {
            let mut scene = Scene::new(DARK);
            scene.document((110, 20, 420, 440));
            scene
        }
        Setting::Scan => {
            let mut scene = Scene::new(PAPER);
            scene.expect_whole();
            scene
        }
    };
    if is_printed {
        for line in 0..4 {
            scene.print((150, 40 + 14 * line), 16);
        }
        scene.print((150, 436), 24);
    }
    draw(&mut scene);
    scene.turn(slope);
    scene.check();
}

/// What is printed on an invoice is a part of it, and the invoice is never left out in favour of its parts.
#[rstest]
#[case::ruled_rows(ROWS)]
#[case::ruled_cells(CELLS)]
#[case::dark_head(Table { bars: [22, 0, 0], ..CELLS })]
#[case::dark_foot(Table { bars: [0, 0, 22], ..ROWS })]
#[case::head_and_foot(Table { bars: [22, 0, 22], ..ROWS })]
#[case::head_and_foot_with_cells(Table { bars: [22, 0, 22], ..CELLS })]
#[case::thin_head_and_foot(Table { bars: [10, 0, 10], ..ROWS })]
#[case::a_bar_in_the_middle_too(Table { bars: [22, 22, 22], ..CELLS })]
#[case::one_body_between_bars(Table { rows: 1, bars: [22, 0, 22], ..ROWS })]
#[case::dark_head_and_side(Table { bars: [22, 0, 0], side: 60, ..CELLS })]
fn a_table_belongs_to_its_invoice(
    #[case] table: Table,
    #[values(Setting::Photo, Setting::Scan)] setting: Setting,
    #[values(true, false)] is_printed: bool,
    #[values(0.0, 0.04)] slope: f64,
) {
    invoice(setting, is_printed, slope, |scene| table.draw(scene));
}

/// Without the print around them they look like receipts on a mat.
#[rstest]
#[case::thick_lines(|scene: &mut Scene| Table { line: 5, columns: &[170, 170], ..CELLS }.draw(scene))]
#[case::thick_frame(|scene: &mut Scene| scene.rule((300, 380, 190, 50), 8))]
#[case::panel_with_a_white_field(|scene: &mut Scene| {
    scene.fill((150, 130, 340, 150), DARK);
    scene.fill((190, 160, 160, 60), PAPER);
})]
#[case::dark_head_side_and_foot(|scene: &mut Scene| Table { bars: [22, 0, 22], side: 60, ..CELLS }.draw(scene))]
#[case::panel_beside_a_table(|scene: &mut Scene| {
    ROWS.draw(scene);
    scene.fill((150, 330, 340, 90), DARK);
    scene.fill((190, 350, 160, 50), PAPER);
})]
fn a_dark_box_belongs_to_a_printed_page(
    #[case] draw: fn(&mut Scene),
    #[values(Setting::Photo, Setting::Scan)] setting: Setting,
) {
    invoice(setting, true, 0.0, draw);
}

const LEFT: Rect = (220, 130, 90, 220);
const RIGHT: Rect = (330, 130, 90, 220);

fn receipts_on_a_mat(mat: Rect, slope: f64) -> Scene {
    let mut scene = Scene::new(PAPER);
    scene.fill_turned(mat, slope, DARK);
    scene.receipt(LEFT);
    scene.receipt(RIGHT);
    scene.dropped.too_large = 1; // The table around the mat, so that somebody looks.
    scene
}

/// The bright table around the mat is not their paper.
#[rstest]
#[case::nearly_all((10, 10, 620, 460), 0.0)]
#[case::large((60, 40, 520, 400), 0.0)]
#[case::tilted((60, 40, 520, 400), 0.05)]
#[case::tilted_more((120, 60, 400, 360), -0.2)]
#[case::folder((195, 90, 250, 300), 0.0)]
#[case::narrow((208, 118, 224, 244), 0.0)]
#[case::up_to_the_edge((60, 40, 580, 400), 0.0)]
#[case::over_a_corner((60, 40, 580, 440), 0.0)]
fn receipts_on_a_mat_are_documents(#[case] mat: Rect, #[case] slope: f64) {
    receipts_on_a_mat(mat, slope).check();
}

fn grid(scene: &mut Scene, (columns, rows): (u32, u32), gap: u32) {
    for column in 0..columns {
        for row in 0..rows {
            scene.receipt((150 + (100 + gap) * column, 80 + (90 + gap) * row, 100, 90));
        }
    }
}

#[rstest]
#[case::one_on_a_mat(PAPER, 1, |scene: &mut Scene| {
    scene.fill((100, 60, 440, 360), DARK);
    scene.receipt((250, 120, 120, 220));
})]
#[case::with_narrow_shadows_between_them(PAPER, 1, |scene: &mut Scene| {
    scene.fill((100, 40, 440, 400), DARK);
    grid(scene, (3, 3), 3);
})]
#[case::near_one_edge_of_the_mat(PAPER, 1, |scene: &mut Scene| {
    scene.fill((100, 60, 440, 360), DARK);
    scene.receipt((104, 120, 120, 220));
    scene.receipt((300, 120, 120, 220));
})]
#[case::two_mats_one_of_them_narrow(PAPER, 1, |scene: &mut Scene| {
    scene.fill((56, 96, 168, 248), DARK);
    scene.receipt((60, 100, 160, 240));
    scene.fill((300, 60, 300, 360), DARK);
    scene.receipt((360, 100, 160, 240));
})]
#[case::on_a_dark_table(DARK, 0, |scene: &mut Scene| grid(scene, (3, 3), 12))]
#[case::on_a_dark_table_with_narrow_gaps(DARK, 0, |scene: &mut Scene| grid(scene, (3, 3), 3))]
#[case::beside_an_invoice(DARK, 0, |scene: &mut Scene| {
    scene.document((20, 20, 380, 440));
    scene.rule((50, 200, 320, 60), 2);
    scene.receipt((440, 60, 120, 300));
})]
#[case::in_a_bright_frame(PAPER, 1, |scene: &mut Scene| {
    scene.fill((5, 5, 630, 470), DARK);
    scene.receipt(LEFT);
    scene.receipt(RIGHT);
})]
#[case::with_boxed_totals(DARK, 0, |scene: &mut Scene| {
    for x in [60, 340] {
        scene.receipt((x, 30, 240, 420));
        scene.rule((x + 15, 370, 210, 40), 2);
        scene.rule((x + 19, 374, 202, 32), 1);
    }
})]
#[case::touching(DARK, 0, |scene: &mut Scene| {
    scene.document((120, 60, 400, 360));
    scene.print((140, 90), 10);
    scene.print((340, 90), 10);
})]
#[case::touching_with_a_dark_edge(DARK, 0, |scene: &mut Scene| {
    scene.receipt((120, 60, 199, 360));
    scene.receipt((321, 60, 199, 360));
})]
#[case::on_a_sheet_with_dark_edges(DARK, 0, |scene: &mut Scene| {
    scene.document((60, 20, 520, 440));
    for rect in [(100, 60, 190, 360), (340, 60, 190, 360)] {
        scene.rule(rect, 2);
        scene.print((rect.0 + 20, 100), 12);
    }
})]
#[case::on_a_sheet_that_fills_the_picture(PAPER, 0, |scene: &mut Scene| {
    scene.expect_whole();
    for rect in [(100, 60, 190, 360), (340, 60, 190, 360)] {
        scene.rule(rect, 2);
        scene.print((rect.0 + 20, 100), 12);
    }
})]
#[case::on_a_bright_table(PAPER, 0, |scene: &mut Scene| {
    scene.expect_whole();
    for x in [120, 340] {
        for line in 0..8 {
            scene.print((x, 80 + 30 * line), 16);
        }
    }
})]
#[case::partly_on_the_bright_table(PAPER, 0, |scene: &mut Scene| {
    // The print of the right one is on the table then, and the picture is one document.
    scene.expect_whole();
    scene.fill((60, 40, 420, 400), DARK);
    for x in [120, 400] {
        scene.fill((x, 100, 140, 260), PAPER);
        for line in 0..6 {
            scene.print((x + 20, 120 + 30 * line), 10);
        }
    }
})]
#[case::on_a_mat_on_a_table_that_is_seen(DARK, 0, |scene: &mut Scene| {
    // The table can be a page with a dark field, so it is kept too.
    scene.document((40, 30, 560, 420));
    scene.fill((100, 60, 440, 360), DARK);
    scene.receipt(LEFT);
    scene.receipt(RIGHT);
})]
#[case::on_a_mat_on_a_table_with_a_ragged_edge(DARK, 0, |scene: &mut Scene| {
    scene.document((40, 30, 560, 420));
    for notch in 0..40 {
        scene.fill((50 + 13 * notch, 30, 4, 2), DARK); // It is no print.
    }
    scene.fill((100, 60, 440, 360), DARK);
    scene.receipt(LEFT);
    scene.receipt(RIGHT);
})]
fn receipts(#[case] ground: u8, #[case] too_large: usize, #[case] draw: fn(&mut Scene)) {
    let mut scene = Scene::new(ground);
    scene.dropped.too_large = too_large;
    draw(&mut scene);
    scene.check();
}

/// The box around the large one holds the small one, but its paper is not around it.
#[test]
fn a_receipt_beside_a_tilted_one_is_kept() {
    let mut scene = Scene::new(DARK);
    scene.receipt((210, 60, 160, 360));
    scene.turn(-0.6);
    scene.receipt((90, 20, 60, 90));
    scene.check();
}
