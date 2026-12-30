//! Documents that are not brighter than what they lie on, and things that are no documents.

#[path = "common/scene.rs"]
mod scene;

use rstest::rstest;
use scene::{DARK, HEIGHT, PAPER, Rect, Scene, WIDTH, random};

const LEFT: Rect = (40, 60, 160, 340);
const MIDDLE: Rect = (240, 80, 160, 320);
const RIGHT: Rect = (440, 50, 160, 360);
const BRIGHT: (u8, u8) = (PAPER, DARK);
const GREY: u8 = 110;
const WHITE: u8 = 205;

/// A table, and what is counted as left out when it is not dark: the table itself.
fn table(ground: u8) -> Scene {
    let mut scene = Scene::new(ground);
    scene.dropped.too_large = usize::from(ground != DARK);
    scene
}

#[rstest]
#[case::bright(BRIGHT)]
#[case::in_the_shade((60, 15))]
#[case::brown((80, 20))]
#[case::white_on_dark((60, 220))]
fn receipts_are_found_whatever_they_lie_on(
    #[case] middle: (u8, u8),
    #[values(DARK, GREY, WHITE)] ground: u8,
    #[values(0.0, 0.05)] slope: f64,
) {
    let mut scene = table(ground);
    scene.sheet(LEFT, BRIGHT);
    scene.sheet(MIDDLE, middle);
    scene.sheet(RIGHT, BRIGHT);
    scene.turn(slope);
    scene.check();
}

/// Two receipts on a dark mat, and one beside it on the bright table.
#[test]
fn a_receipt_beside_the_mat_is_found() {
    let mut scene = table(WHITE);
    scene.fill((20, 30, 390, 420), DARK);
    scene.sheet(LEFT, BRIGHT);
    scene.sheet((230, 80, 160, 320), BRIGHT);
    scene.sheet(RIGHT, BRIGHT);
    scene.check();
}

/// Half of a receipt lies in a deep shadow: the other half alone is no complete document.
#[test]
fn text_in_a_deep_shadow_is_reported() {
    let mut scene = Scene::new(DARK);
    scene.sheet((40, 60, 160, 340), BRIGHT);
    scene.fill((440, 50, 160, 180), PAPER);
    scene.fill((440, 230, 160, 180), 50);
    scene.write((452, 64, 136, 160), DARK);
    scene.write((452, 236, 136, 160), 10);
    scene.expect((440, 50, 160, 180));
    scene.text_left = Some("not read, on the right:");
    scene.check();
}

/// Nothing tells where the paper beside the mat ends.
#[test]
fn text_on_paper_without_an_edge_is_reported() {
    let mut scene = table(PAPER);
    scene.fill((20, 30, 390, 420), DARK);
    scene.sheet(LEFT, BRIGHT);
    scene.write((452, 64, 136, 300), DARK);
    scene.text_left = Some("not read, on the right:");
    scene.check();
}

#[derive(Clone, Copy, Debug)]
enum Thing {
    Shadow,
    Border,
    Phone,
    Dots,
    Stripes,
    Grain,
    Stone,
}

impl Thing {
    fn paint(self, scene: &mut Scene) {
        match self {
            Self::Shadow => scene.fill((0, 0, 210, HEIGHT), 12),
            Self::Border => {
                scene.fill((0, 0, WIDTH, 14), 5);
                scene.fill((0, HEIGHT - 14, WIDTH, 14), 5);
            }
            Self::Phone => {
                scene.fill((60, 120, 90, 200), 12);
                scene.fill((66, 130, 78, 170), 50);
            }
            Self::Dots => scene.paint(|x, y, value| {
                let is_dot = x % 20 < 9 && y % 20 < 9;
                if is_dot { 55.0 } else { value }
            }),
            Self::Stripes => {
                scene.paint(|_, y, value| if y % 24 < 10 { 50.0 } else { value });
            }
            Self::Grain => scene.paint(|x, y, value| value + 25.0 * random(x / 30, y / 3)),
            Self::Stone => scene.paint(|x, y, value| value + 25.0 * random(x / 5, y / 5)),
        }
    }
}

/// None of them has text, so nobody needs to look for a document there.
#[rstest]
fn things_on_the_table_are_not_reported(
    #[values(
        Thing::Shadow,
        Thing::Border,
        Thing::Phone,
        Thing::Dots,
        Thing::Stripes,
        Thing::Grain,
        Thing::Stone
    )]
    thing: Thing,
) {
    let mut scene = Scene::new(DARK);
    thing.paint(&mut scene);
    scene.sheet((230, 80, 160, 320), BRIGHT);
    scene.sheet(RIGHT, BRIGHT);
    scene.check();
}

/// Shaded fields with text belong to the page.
#[rstest]
#[case::light((205, DARK))]
#[case::dark((60, 220))]
fn shaded_fields_of_an_invoice_are_no_documents(#[case] (field, ink): (u8, u8)) {
    let mut scene = Scene::new(PAPER);
    scene.expect_whole();
    scene.write((60, 30, 500, 220), DARK);
    for left in [60, 340] {
        scene.fill((left, 290, 230, 120), field);
        scene.write((left + 12, 300, 200, 100), ink);
    }
    scene.check();
}

const FIELDS: [Rect; 2] = [(60, 110, 230, 230), (340, 110, 230, 230)];

/// A page whose cards hold nearly all of its text. What stands beside them, often the total, is read only when the page
/// stays whole.
#[rstest]
#[case::white((250, DARK))]
#[case::shaded((190, DARK))]
#[case::dark((60, 220))]
fn a_page_with_cards_stays_whole(
    #[case] (field, ink): (u8, u8),
    #[values(Some((470, 380, 100, 14)), Some((60, 50, 130, 14)), None)] line: Option<Rect>,
    #[values(0.0, 0.03)] slope: f64,
) {
    let mut scene = Scene::new(PAPER - 15);
    // On a turned page the cards are not always seen, and then nothing is in doubt.
    scene.may_be_several = (slope == 0.0).then_some(true);
    for rect in FIELDS {
        scene.fill(rect, field);
        scene.write((rect.0 + 12, rect.1 + 14, 206, 202), ink);
    }
    if let Some(line) = line {
        scene.write(line, DARK);
    }
    scene.turn(slope);
    scene.expect_whole();
    scene.check();
}
