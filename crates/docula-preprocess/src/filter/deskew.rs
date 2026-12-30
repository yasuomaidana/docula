use super::ImageFilter;
use super::binarize::rgba_to_grayscale;
use crate::error::PreprocessError;
use image::imageops::crop_imm;
use image::{GrayImage, RgbaImage};
use oxipix::imgproc::canny::canny;
use oxipix::imgproc::hough::{LineError, LineParams, hough_lines_with, hough_sharpness};
use oxipix::imgproc::morph::black_hat;
use oxipix::imgproc::resize::resize_area;
use oxipix::imgproc::threshold::histogram;
use oxipix::imgproc::warp::warp_affine;

/// Longer sides are shrunk to this many pixels before the tilt is looked for: an A4 page at 300 dpi stays as it is.
const LONGEST_SIDE: u32 = 4000;
/// The upper threshold of the edge detector, as a gradient sum of grey levels, for dark print. The lower one is a third of
/// the upper. Only a page that shows no direction with it is searched again for faint print.
const DARK_PRINT_EDGE: f32 = 150.0;
/// In the second search the upper threshold is this many times the contrast of the print, see [`print_contrast`] ...
const EDGE_PER_CONTRAST: f32 = 1.8;
/// ... but never below this one, where the grain of the paper and the traces of JPEG begin.
const FAINTEST_EDGE: f32 = 27.0;
/// Dark spots up to twice this many pixels wide are print. What is wider is the table under a sheet, a shadow or a picture.
const PRINT_RADIUS: u32 = 12;
/// Print covers about one pixel in so many on a page of text. So many of the darkest pixels are taken for print, and the
/// lightest of them tells its contrast.
const DARKEST_SHARE: u32 = 20;
/// Fewer edge pixels than this say nothing: a few grains of the paper lie on one line by chance. A line of print across a
/// page has more, but a cutting with a few words may not when it is less than about 180 pixels wide and high.
const LEAST_EDGES: u32 = 1000;
/// Tilts per degree that are tried.
const STEPS: usize = 10;
/// The first tilt tried is 45 degrees to the left, so this is the place of level among them.
const LEVEL: usize = 45 * STEPS;
/// From 44 degrees on the lines and the columns of a page cannot be told apart.
const MAX_TILT: usize = 44 * STEPS - 1;
/// A tilt up to this one is preferred to any larger one.
const NEAR_LEVEL: usize = 2 * STEPS;
/// No tilt this close to the best one may be better ...
const REACH: usize = 2 * STEPS;
/// ... and at this distance the page must fit worse by this factor.
const SHARPNESS: f64 = 1.2;
/// The same for tilts beyond [`NEAR_LEVEL`]: level pages are safe from them by [`SHOWS`].
const FAR_SHARPNESS: f64 = 1.15;
/// A page that fits level this well, compared with the best tilt, is level.
const LEVEL_SHARE: f64 = 0.97;
/// The rows are looked for in this many upright strips of the page. On a page with columns a slightly slanted line can join
/// a row of one column with the next row of another; it would count more than both, but no strip holds much of it.
const STRIPS: u32 = 3;
/// A page narrower than this many pixels per strip, such as a till receipt, gets fewer of them: a strip that holds only a
/// few letters of each row shows no direction.
const STRIP_WIDTH: u32 = 250;
/// A direction shows when it stands out from the tilts around it by this factor. A tilt beyond [`NEAR_LEVEL`] is not
/// believed when level shows, and that of faint print only when it shows both in the rows and in the columns: the stripes of
/// a table line up in one direction only.
const SHOWS: f64 = 1.02;
/// So many of the longest lines count no more than the next one: the four edges of a sheet on a table, the frame of a
/// photograph or a few slanted edges in it say little about the print.
const LONG_LINES: usize = 4;

/// A page is turned only when that moves the end of a row by this many pixels against its start. Turning resamples every
/// letter, which costs a small picture more than such a tilt does. A letter page at 100 dpi keeps 0.1 degrees at most.
const LEAST_DRIFT: f32 = 2.5;

/// Hough transform based image deskew filter.
///
/// Finds the tilt of a page to a tenth of a degree, up to 43.9 degrees to either side, and turns the page upright.
/// At the right tilt the edges of the letters and rulings gather on few lines along the text and on few across it.
///
/// Whatever is doubtful stays as it is: nearly all photographs, crumpled paper, a page with a few words, print that is
/// hardly darker than the grain of the paper. A tilt that moves the end of a row by less than 2.5 pixels is found, but
/// not corrected.
///
/// Two kinds of tilted page are often turned to the wrong angle: one with a slanted stamp or label and up to about a dozen
/// short lines, and one that holds only a chart with many parallel sloping lines. A level page with a slanted stamp is
/// turned only when it has hardly any other print. A sheet on a table with strong stripes can be turned to them, most of
/// all when its print is fainter than the stripes.
#[derive(Debug, Clone)]
pub struct HoughDeskewFilter {
    /// Maximum skew angle in degrees to correct (default 45.0, of which 43.9 can be told).
    pub max_angle_degrees: f32,
    /// Minimum detected skew magnitude in degrees before applying rotation.
    pub min_angle_threshold: f32,
}

impl Default for HoughDeskewFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl HoughDeskewFilter {
    /// Creates a new `HoughDeskewFilter` with default document settings.
    #[must_use]
    pub fn new() -> Self {
        Self {
            max_angle_degrees: 45.0,
            min_angle_threshold: 0.1,
        }
    }

    /// Sets the maximum allowable skew angle in degrees (clamped to $[0.0, 45.0]$).
    #[must_use]
    pub fn with_max_angle(mut self, max_degrees: f32) -> Self {
        self.max_angle_degrees = max_degrees.clamp(0.0, 45.0);
        self
    }

    /// Sets the minimum angle threshold in degrees before triggering rotation.
    #[must_use]
    pub fn with_min_threshold(mut self, min_degrees: f32) -> Self {
        self.min_angle_threshold = min_degrees.max(0.0);
        self
    }

    /// Estimates the dominant skew angle in degrees of the given image.
    ///
    /// Returns `Ok(Some(angle_degrees))` where positive indicates clockwise tilt,
    /// or `Ok(None)` if no dominant linear orientation was identified.
    ///
    /// # Errors
    /// Returns [`PreprocessError::InvalidDimensions`] if the image is empty and [`PreprocessError::FilterExecution`] if
    /// the search for lines fails.
    pub fn detect_skew_angle(&self, img: &RgbaImage) -> Result<Option<f32>, PreprocessError> {
        let (width, height) = img.dimensions();
        if width == 0 || height == 0 {
            return Err(PreprocessError::InvalidDimensions {
                width,
                height,
                reason: "cannot detect skew on empty image".to_string(),
            });
        }

        let gray = working_size(rgba_to_grayscale(img));
        let tilt = tilt_of_page(&gray).map_err(|error| PreprocessError::FilterExecution {
            filter: self.name(),
            reason: error.to_string(),
        })?;
        Ok(tilt.filter(|tilt| tilt.abs() <= self.max_angle_degrees))
    }
}

/// The picture with its longer side at [`LONGEST_SIDE`] or below.
fn working_size(gray: GrayImage) -> GrayImage {
    let (width, height) = gray.dimensions();
    let longest = width.max(height);
    if longest <= LONGEST_SIDE {
        return gray;
    }
    let shrunk = |side: u32| {
        let side = f64::from(side) * f64::from(LONGEST_SIDE) / f64::from(longest);
        (side.round() as u32).max(1)
    };
    resize_area(&gray, shrunk(width), shrunk(height))
}

/// The clockwise tilt in degrees of the page, or `None` when it is doubtful. Dark print is looked for first, because lower
/// thresholds also show the stripes of a table and the grain of the paper.
fn tilt_of_page(gray: &GrayImage) -> Result<Option<f32>, LineError> {
    // Edges, not ink: the lines through a solid block of ink are longest along its diagonal.
    let edges = |high: f32| canny(gray, high / 3.0, high);
    let tilt = tilt_of(&edges(DARK_PRINT_EDGE), Print::Dark)?;
    let high = faint_print_edge(gray);
    if tilt.is_some() || high >= DARK_PRINT_EDGE {
        return Ok(tilt);
    }
    tilt_of(&edges(high), Print::Faint)
}

/// The upper threshold of the edge detector for the second search.
fn faint_print_edge(gray: &GrayImage) -> f32 {
    (EDGE_PER_CONTRAST * print_contrast(gray)).max(FAINTEST_EDGE)
}

/// How many grey levels the print is darker than the paper right beside it. The range of the whole picture would tell more
/// about the table and the light than about faded print. When little of the picture is print, this is the contrast of the
/// stripes of the table or of the grain of the paper instead.
fn print_contrast(gray: &GrayImage) -> f32 {
    let levels = histogram(black_hat(gray, PRINT_RADIUS, PRINT_RADIUS).as_raw());
    let mut darker = gray.width() * gray.height() / DARKEST_SHARE;
    let contrast = levels.iter().rposition(|pixels| {
        let within = *pixels <= darker;
        darker = darker.saturating_sub(*pixels);
        !within
    });
    contrast.unwrap_or(0) as f32
}

/// What is looked for. Edges that only show at the thresholds for faint print can also be those of other things.
#[derive(Clone, Copy, PartialEq)]
enum Print {
    Dark,
    Faint,
}

/// The clockwise tilt in degrees of the lines in `edges`, or `None` when it is doubtful.
fn tilt_of(edges: &GrayImage, print: Print) -> Result<Option<f32>, LineError> {
    if histogram(edges.as_raw())[255] < LEAST_EDGES {
        return Ok(None);
    }
    // Lines are named by their normal: that of a column leans like the page, that of a row by 90 degrees more. A page
    // shows its tilt in both, so their product tells how well a tilt fits.
    let (normals, columns): (Vec<f32>, Vec<f64>) = gathering(edges, 0.0)?.into_iter().unzip();
    let rows = gathering_in_strips(edges)?;
    let fit: Vec<f64> = columns.iter().zip(&rows).map(|(a, b)| a * b).collect();

    // Level first: the axes of a level chart may fit less well than its curves.
    let Some(best) = peak(&fit, NEAR_LEVEL, SHARPNESS).or_else(|| far_peak(&fit)) else {
        return Ok(None);
    };
    // Not asked of dark print: ruled lines and small type show in their rows only, just like stripes.
    if print == Print::Faint
        && [&columns, &rows]
            .iter()
            .any(|one| standing_out(one, best) < SHOWS)
    {
        return Ok(None);
    }
    // The last test looks at the whole page: it asks whether there is print, not where its rows are.
    let weight = |at: usize| -> Result<f64, LineError> {
        let across = normals[at];
        let along = across + std::f32::consts::FRAC_PI_2;
        Ok(gathering_of_print(edges, across)? * gathering_of_print(edges, along)?)
    };
    let foot = weight(best.saturating_sub(REACH))?.max(weight((best + REACH).min(fit.len() - 1))?);
    let at_best = weight(best)?;
    let tilt = (best as f32 - LEVEL as f32) / STEPS as f32;
    Ok((at_best > 0.0 && at_best >= SHARPNESS * foot).then_some(tilt))
}

/// For every tilt the squared number of edge pixels on each line, added up: the fewer lines the pixels share, the
/// larger. `level` is the normal of the lines on a level page in degrees; the normals come first in each pair.
fn gathering(edges: &GrayImage, level: f64) -> Result<Vec<(f32, f64)>, LineError> {
    let radians = |steps: usize| (steps as f64 / STEPS as f64).to_radians();
    let level = level.to_radians();
    let params = LineParams {
        rho: 1.0,
        theta: radians(1),
        min_theta: level - radians(LEVEL),
        max_theta: level + radians(LEVEL - 1),
        threshold: 0,
    };
    let sums = hough_sharpness(edges, &params)?;
    Ok(sums
        .into_iter()
        .map(|(normal, sum)| (normal, sum as f64))
        .collect())
}

/// [`gathering`] of the rows in each upright strip of the page, added up.
fn gathering_in_strips(edges: &GrayImage) -> Result<Vec<f64>, LineError> {
    let (width, height) = edges.dimensions();
    let strips = (width / STRIP_WIDTH).clamp(1, STRIPS);
    let mut sums = vec![0.0; 2 * LEVEL];
    for strip in 0..strips {
        let (left, right) = (width * strip / strips, width * (strip + 1) / strips);
        let part = crop_imm(edges, left, 0, right - left, height).to_image();
        for (sum, (_, more)) in sums.iter_mut().zip(gathering(&part, 90.0)?) {
            *sum += more;
        }
    }
    Ok(sums)
}

/// The place in `fit` of the best tilt up to `most` steps from level, if it stands out from the tilts around it by the
/// factor `sharpness`.
fn peak(fit: &[f64], most: usize, sharpness: f64) -> Option<usize> {
    let best = (LEVEL - most..=LEVEL + most).max_by(|a, b| fit[*a].total_cmp(&fit[*b]))?;
    let (best, share) = if fit[LEVEL] >= LEVEL_SHARE * fit[best] {
        (LEVEL, LEVEL_SHARE)
    } else {
        (best, 1.0)
    };
    let around = &fit[best.saturating_sub(REACH)..=(best + REACH).min(fit.len() - 1)];
    let highest = around.iter().all(|other| share * other <= fit[best]);
    (highest && standing_out(fit, best) >= sharpness).then_some(best)
}

/// The best of all tilts, if it lies beyond [`NEAR_LEVEL`] and stands out, and level does not: a level page with a slanted
/// stamp shows both.
fn far_peak(fit: &[f64]) -> Option<usize> {
    peak(fit, MAX_TILT, FAR_SHARPNESS)
        .filter(|best| best.abs_diff(LEVEL) > NEAR_LEVEL && standing_out(fit, LEVEL) < SHOWS)
}

/// How many times better the tilt at `at` fits than those [`REACH`] steps away.
fn standing_out(fit: &[f64], at: usize) -> f64 {
    fit[at] / fit[at.saturating_sub(REACH)].max(fit[(at + REACH).min(fit.len() - 1)])
}

/// The squared lengths of the lines with the normal `theta`, added up, with the [`LONG_LINES`] longest ones cut to the
/// length of the next.
fn gathering_of_print(edges: &GrayImage, theta: f32) -> Result<f64, LineError> {
    let theta = f64::from(theta);
    let params = LineParams {
        rho: 1.0,
        theta: 1.0,
        min_theta: theta,
        max_theta: theta,
        threshold: 0,
    };
    // Longest first.
    let lines = hough_lines_with(edges, &params)?;
    let most = lines.get(LONG_LINES).map_or(0, |line| line.votes);
    let squares = lines
        .iter()
        .map(|line| f64::from(line.votes.min(most)).powi(2));
    Ok(squares.sum())
}

impl ImageFilter for HoughDeskewFilter {
    fn name(&self) -> &'static str {
        "HoughDeskewFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let skew_opt = self.detect_skew_angle(img)?;
        let (width, height) = img.dimensions();

        if let Some(skew) = skew_opt
            && skew.abs() >= self.min_angle_threshold
            && width as f32 * skew.to_radians().sin().abs() >= LEAST_DRIFT
        {
            // The correction rotates by `-skew` around the centre; `warp_affine` takes the map from the
            // corrected picture back to the source, which is the rotation by `+skew`.
            let (sin, cos) = skew.to_radians().sin_cos();
            let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
            let inverse = [
                cos,
                -sin,
                cx - cos * cx + sin * cy,
                sin,
                cos,
                cy - sin * cx - cos * cy,
            ];
            let mut warped = warp_affine(img, &inverse, (width, height));

            // Fill transparent border with white (255, 255, 255, 255)
            for pixel in warped.pixels_mut().filter(|p| p[3] == 0) {
                *pixel = image::Rgba([255, 255, 255, 255]);
            }
            *img = warped;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;
    use rstest::rstest;

    fn random_numbers() -> impl FnMut(u32) -> u32 {
        let mut state = 7u32;
        move |most| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % most
        }
    }

    /// Paper with a grain of up to 8 levels, and upright strokes `level` levels darker and `wide` pixels wide on one pixel
    /// in `share`.
    fn strokes(level: u8, wide: u32, share: u32) -> GrayImage {
        let mut random = random_numbers();
        GrayImage::from_fn(1200, 400, |x, _| {
            let ink = if x % (wide * share) < wide { level } else { 0 };
            Luma([220 - ink - random(9) as u8])
        })
    }

    /// No picture of the working size is too large for the search. If it ever is, pages must not stay tilted unnoticed.
    #[test]
    fn a_failed_search_is_an_error() {
        let edges = GrayImage::from_pixel(40_000, 1, Luma([255]));
        assert_eq!(tilt_of(&edges, Print::Dark), Err(LineError::TooFine));
    }

    #[rstest]
    #[case::thin_strokes(60, 3, 15, 60)]
    #[case::strokes_of_a_heading(60, 18, 15, 60)]
    #[case::a_picture_is_no_print(60, 40, 8, 8)]
    #[case::little_print_does_not_tell(60, 3, 40, 8)]
    fn the_contrast_is_that_of_the_print(
        #[case] level: u8,
        #[case] wide: u32,
        #[case] share: u32,
        #[case] expected: u8,
    ) {
        let found = print_contrast(&strokes(level, wide, share));
        assert!((found - f32::from(expected)).abs() < 9.0, "found {found}");
    }

    /// The edges of the strokes, two for each, are all there, and those of the grain are not.
    #[rstest]
    #[case::faint(25, 0)]
    #[case::rather_faint(45, 0)]
    #[case::shaded(60, 25)]
    fn the_second_search_sees_the_print_and_not_the_grain(#[case] level: u8, #[case] shade: u8) {
        let mut page = strokes(level, 3, 15);
        // Faint show-through between the strokes.
        for (x, _, pixel) in page.enumerate_pixels_mut() {
            if (20..26).contains(&(x % 45)) {
                pixel.0[0] -= shade;
            }
        }
        let high = faint_print_edge(&page);
        let edges = canny(&page, high / 3.0, high);
        let share = f64::from(histogram(edges.as_raw())[255]) / (400.0 * 2.0 * 27.0);
        assert!(
            (0.9..1.1).contains(&share),
            "{share} of the edges at {high}"
        );
    }

    /// Strokes 6 levels darker than paper with a grain of 8 are a stain or show-through, not print.
    #[test]
    fn marks_weaker_than_the_grain_have_no_edges() {
        let page = strokes(6, 3, 15);
        let high = faint_print_edge(&page);
        let edges = histogram(canny(&page, high / 3.0, high).as_raw())[255];
        assert!(edges < LEAST_EDGES, "{edges} edge pixels at {high}");
    }

    /// The outlines of grains of paper. By chance some of them lie on one line, which is no row of print.
    #[rstest]
    fn scattered_specks_have_no_direction(#[values(30, 90, 150)] specks: u32) {
        let mut random = random_numbers();
        for page in 0..150 {
            let mut edges = GrayImage::new(500, 700);
            for _ in 0..specks {
                let (left, top) = (random(495), random(695));
                for (x, y) in [(1, 0), (2, 0), (0, 1), (3, 1), (1, 2), (2, 2)] {
                    edges.put_pixel(left + x, top + y, Luma([255]));
                }
            }
            assert_eq!(tilt_of(&edges, Print::Dark), Ok(None), "page {page}");
        }
    }
}
