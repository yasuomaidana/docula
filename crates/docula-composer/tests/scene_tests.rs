//! Every kind of picture that a rule for "what lies within a bright region" once got wrong, in one table. A change of
//! the rule has to pass all of them. They are drawn small: 640 x 480, where a line may be 5 pixels wide.

#[path = "common/scene.rs"]
mod scene;

use rstest::rstest;
use scene::{DARK, PAPER, Rect, Scene, random};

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
#[case::panel_with_two_lines(|scene: &mut Scene| {
    scene.fill((150, 130, 340, 150), DARK);
    scene.fill((170, 160, 300, 60), PAPER);
    scene.print((190, 172), 30);
    scene.print((190, 188), 30);
})]
#[case::panel_with_a_block_of_text(|scene: &mut Scene| {
    scene.fill((150, 110, 340, 200), DARK);
    scene.fill((170, 130, 300, 160), PAPER);
    for line in 0..8 {
        scene.print((190, 140 + 18 * line), 30);
    }
})]
#[case::thick_lines_around_long_text(|scene: &mut Scene| for row in 0..5 {
    scene.rule((150, 130 + 40 * row, 340, 46), 6);
    scene.print((170, 148 + 40 * row), 40);
})]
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

/// Nothing is printed here, but no mat has a stack of flat strips on it.
#[rstest]
#[case::boxes_with_thick_lines(|scene: &mut Scene| for row in 0..5 {
    scene.rule((150, 60 + 70 * row, 340, 50), 7);
})]
#[case::rows_between_dark_bars(|scene: &mut Scene| Table { bars: [22, 0, 22], side: 40, ..ROWS }.draw(scene))]
fn the_rows_of_a_blank_form_belong_to_it(
    #[case] draw: fn(&mut Scene),
    #[values(Setting::Photo, Setting::Scan)] setting: Setting,
) {
    invoice(setting, false, 0.0, draw);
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

/// What a table looks like. The function for each says how bright it is at a place.
#[derive(Clone, Copy, Debug)]
enum Surface {
    /// Long dark streaks.
    Wood,
    /// Dark spots of a few pixels.
    Stone,
    Dots,
    Checks,
    /// Plain, but so dark that the noise of the camera crosses the threshold.
    Dim,
    /// Plain, and the light comes from the left.
    LitFromOneSide,
    /// Boards with grain and dark joints between them.
    Boards,
    StripedCloth,
    /// Wood that is too dark to see but for its front and back edge.
    DarkWood,
}

impl Surface {
    fn at(self, x: u32, y: u32) -> f64 {
        match self {
            Self::Wood if random(x / 25, y / 2) < 0.08 => 40.0,
            Self::Stone if random(x / 3, y / 3) < 0.06 => 40.0,
            Self::Dots if (x % 20).abs_diff(10) + (y % 20).abs_diff(10) < 5 => 40.0,
            Self::Checks if x / 12 % 2 == 1 && y / 12 % 2 == 1 => 40.0,
            Self::Boards if y % 44 < 4 => 30.0,
            Self::StripedCloth if y % 44 < 8 => 40.0,
            Self::DarkWood if (60..420).contains(&y) => 45.0,
            Self::Boards | Self::DarkWood => 120.0 + 30.0 * random(x / 60, y / 3),
            Self::StripedCloth => 215.0,
            Self::Wood => 110.0 + 60.0 * random(x / 60, y / 3),
            Self::Stone => 130.0 + 50.0 * random(x / 5, y / 5),
            Self::Dots | Self::Checks => 215.0,
            Self::Dim | Self::LitFromOneSide => 150.0,
        }
    }

    /// What the light and the camera make of a value.
    fn seen(self, x: u32, y: u32, value: f64) -> f64 {
        let (light, noise) = match self {
            Self::Dim => (0.5, 36.0),
            Self::LitFromOneSide => (1.0 - 0.55 * f64::from(x) / f64::from(scene::WIDTH), 24.0),
            _ => (1.0, 6.0),
        };
        value * light + noise * (random(x + 1000, y) - 0.5)
    }

    fn scene(self, draw: impl Fn(&mut Scene)) -> Scene {
        let mut scene = Scene::new(0);
        scene.paint(|x, y, _| self.at(x, y));
        draw(&mut scene);
        scene.paint(|x, y, value| self.seen(x, y, value));
        scene.dropped.too_large = 1; // The table.
        scene.has_spots = true;
        scene
    }
}

fn mat(scene: &mut Scene) {
    scene.fill((60, 40, 520, 400), DARK);
}

fn folder(scene: &mut Scene) {
    scene.fill_turned((120, 40, 400, 400), 0.05, DARK);
}

fn tray(scene: &mut Scene) {
    scene.fill((90, 30, 460, 420), 150);
    scene.fill((100, 40, 440, 400), DARK);
}

const TWO: [Rect; 2] = [LEFT, RIGHT];
const FOUR: [Rect; 4] = [
    (180, 80, 110, 140),
    (340, 80, 110, 140),
    (180, 250, 110, 140),
    (340, 250, 110, 140),
];

/// The grain of a table is no print, and a table in dim light is no page.
#[rstest]
fn receipts_on_a_mat_on_a_textured_table(
    #[values(
        Surface::Wood,
        Surface::Stone,
        Surface::Dots,
        Surface::Checks,
        Surface::Dim,
        Surface::LitFromOneSide
    )]
    surface: Surface,
    #[values(mat, folder, tray)] ground: fn(&mut Scene),
    #[values(&TWO[..1], &TWO, &FOUR)] receipts: &[Rect],
) {
    let scene = surface.scene(|scene| {
        ground(scene);
        for rect in receipts {
            scene.receipt(*rect);
        }
    });
    scene.check();
}

/// Thermal paper fades, and small letters are grey in a photo.
#[rstest]
fn receipts_with_faint_print_are_documents(
    #[values(Surface::Wood, Surface::LitFromOneSide)] surface: Surface,
    #[values(80, 120, 150)] ink: u8,
) {
    let scene = surface.scene(|scene| {
        mat(scene);
        scene.ink = ink;
        for rect in TWO {
            scene.receipt(rect);
        }
    });
    scene.check();
}

const LONG: [Rect; 2] = [(120, 60, 50, 360), (500, 65, 40, 350)];

/// A table can fall apart into long strips. They have no lines of text, and a long receipt has.
#[rstest]
fn boards_and_stripes_are_no_receipts(
    #[values(Surface::Boards, Surface::StripedCloth, Surface::DarkWood)] surface: Surface,
    #[values(&TWO, &LONG, &[LONG[0], LEFT, RIGHT, LONG[1]])] receipts: &[Rect],
    #[values(DARK, 120)] ink: u8,
) {
    let mut scene = surface.scene(|scene| {
        scene.fill((0, 50, 640, 380), DARK); // From edge to edge, so that all pieces of the table are long.
        scene.ink = ink;
        for rect in receipts {
            scene.receipt(*rect);
        }
    });
    scene.is_table_in_strips = true;
    scene.check();
}

#[rstest]
#[case::three_lines(3, 0.0)]
#[case::five_lines(5, 0.0)]
#[case::tilted(9, 0.02)]
fn a_long_receipt_with_few_lines_is_kept(#[case] lines: u32, #[case] slope: f64) {
    let mut scene = Scene::new(DARK);
    scene.document((200, 20, 50, 440));
    for line in 0..lines {
        scene.print((210, 40 + 20 * line), 3);
    }
    scene.receipt((330, 60, 150, 300));
    scene.turn(slope);
    // The light falls off from the top to the bottom.
    scene.paint(|_, y, value| value * (1.0 - 0.4 * f64::from(y) / f64::from(scene::HEIGHT)));
    scene.check();
}

#[test]
fn a_receipt_at_the_edge_of_a_mat_on_a_wooden_table_is_kept() {
    let scene = Surface::Wood.scene(|scene| {
        scene.fill((100, 60, 440, 360), DARK);
        scene.receipt((104, 120, 120, 220));
        scene.receipt((300, 120, 120, 220));
    });
    scene.check();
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
#[case::partly_on_the_bright_table(PAPER, 1, |scene: &mut Scene| {
    scene.fill((60, 40, 420, 400), DARK);
    scene.receipt((120, 100, 140, 260));
    // Nothing separates this one from the table, so it is left out with the table and counted.
    scene.fill((400, 100, 140, 260), PAPER);
    for line in 0..6 {
        scene.print((420, 120 + 30 * line), 10);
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
