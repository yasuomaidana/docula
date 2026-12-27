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
/// the upper.
const DARK_PRINT_EDGE: f32 = 150.0;
/// The upper threshold is never below this one, where the grain of the paper and the traces of JPEG begin.
const FAINTEST_EDGE: f32 = 27.0;
/// Between the two the upper threshold is this many times the contrast of the print, see [`print_contrast`].
const EDGE_PER_CONTRAST: f32 = 1.8;
/// Dark spots up to twice this many pixels wide are print. What is wider is the table under a sheet, a shadow or a picture.
const PRINT_RADIUS: u32 = 12;
/// One in so many pixels is darker than the contrast of the print tells.
const DARKEST_SHARE: u32 = 20;
/// Fewer edge pixels than this say nothing: a few grains of the paper lie on one line by chance. A short line of print has
/// more.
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
/// The same for tilts beyond [`NEAR_LEVEL`]: level pages are safe from them by [`LEVEL_SHOWS`].
const FAR_SHARPNESS: f64 = 1.15;
/// A page that fits level this well, compared with the best tilt, is level.
const LEVEL_SHARE: f64 = 0.97;
/// The rows are looked for in this many upright strips of the page. On a page with columns a slightly slanted line can join
/// a row of one column with the next row of another; it would count more than both, but no strip holds much of it.
const STRIPS: u32 = 3;
/// A page narrower than this many pixels per strip, such as a till receipt, gets fewer of them: a strip that holds only a
/// few letters of each row shows no direction.
const STRIP_WIDTH: u32 = 250;
/// A tilt beyond [`NEAR_LEVEL`] is not believed when level itself stands out from the tilts around it by this factor.
const LEVEL_SHOWS: f64 = 1.02;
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
/// turned only when it has hardly any other print. Under a sheet with faint print, a table with strong stripes can be taken
/// for the print.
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

        // Edges, not ink: the lines through a solid block of ink are longest along its diagonal.
        let gray = working_size(rgba_to_grayscale(img));
        let high =
            (EDGE_PER_CONTRAST * print_contrast(&gray)).clamp(FAINTEST_EDGE, DARK_PRINT_EDGE);
        let edges = canny(&gray, high / 3.0, high);
        let tilt = tilt_of(&edges).map_err(|error| PreprocessError::FilterExecution {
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

/// How many grey levels the print is darker than the paper right beside it. The range of the whole picture would tell more
/// about the table and the light than about faded print.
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

/// The clockwise tilt in degrees of the lines in `edges`, or `None` when it is doubtful.
fn tilt_of(edges: &GrayImage) -> Result<Option<f32>, LineError> {
    if histogram(edges.as_raw())[255] < LEAST_EDGES {
        return Ok(None);
    }
    // Lines are named by their normal: that of a column leans like the page, that of a row by 90 degrees more. A page
    // shows its tilt in both, so their product tells how well a tilt fits.
    let columns = gathering(edges, 0.0)?;
    let rows = gathering_in_strips(edges)?;
    let fit: Vec<f64> = columns
        .iter()
        .zip(&rows)
        .map(|(column, row)| column.1 as f64 * *row as f64)
        .collect();

    // Level first: the axes of a level chart may fit less well than its curves.
    let Some(best) = peak(&fit, NEAR_LEVEL, SHARPNESS).or_else(|| far_peak(&fit)) else {
        return Ok(None);
    };
    // The last test looks at the whole page: it asks whether there is print, not where its rows are.
    let print = |at: usize| -> Result<f64, LineError> {
        let across = columns[at].0;
        let along = across + std::f32::consts::FRAC_PI_2;
        Ok(gathering_of_print(edges, across)? * gathering_of_print(edges, along)?)
    };
    let foot = print(best.saturating_sub(REACH))?.max(print((best + REACH).min(fit.len() - 1))?);
    let at_best = print(best)?;
    let tilt = (best as f32 - LEVEL as f32) / STEPS as f32;
    Ok((at_best > 0.0 && at_best >= SHARPNESS * foot).then_some(tilt))
}

/// For every tilt the squared number of edge pixels on each line, added up: the fewer lines the pixels share, the
/// larger. `level` is the normal of the lines on a level page in degrees; the normals come first in each pair.
fn gathering(edges: &GrayImage, level: f64) -> Result<Vec<(f32, u64)>, LineError> {
    let radians = |steps: usize| (steps as f64 / STEPS as f64).to_radians();
    let level = level.to_radians();
    let params = LineParams {
        rho: 1.0,
        theta: radians(1),
        min_theta: level - radians(LEVEL),
        max_theta: level + radians(LEVEL - 1),
        threshold: 0,
    };
    hough_sharpness(edges, &params)
}

/// [`gathering`] of the rows in each upright strip of the page, added up.
fn gathering_in_strips(edges: &GrayImage) -> Result<Vec<u64>, LineError> {
    let (width, height) = edges.dimensions();
    let strips = (width / STRIP_WIDTH).clamp(1, STRIPS);
    let mut sums = vec![0; 2 * LEVEL];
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
        .filter(|best| best.abs_diff(LEVEL) > NEAR_LEVEL && standing_out(fit, LEVEL) < LEVEL_SHOWS)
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

    /// No picture of the working size is too large for the search. If it ever is, pages must not stay tilted unnoticed.
    #[test]
    fn a_failed_search_is_an_error() {
        let edges = GrayImage::from_pixel(40_000, 1, image::Luma([255]));
        assert_eq!(tilt_of(&edges), Err(LineError::TooFine));
    }

    /// The outlines of a few grains of paper. By chance some of them lie on one line, which is no row of print.
    #[test]
    fn scattered_specks_have_no_direction() {
        let mut state = 7u32;
        let mut random = |most: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % most
        };
        for page in 0..150 {
            let mut edges = GrayImage::new(500, 700);
            for _ in 0..30 {
                let (left, top) = (random(495), random(695));
                for (x, y) in [(1, 0), (2, 0), (0, 1), (3, 1), (1, 2), (2, 2)] {
                    edges.put_pixel(left + x, top + y, image::Luma([255]));
                }
            }
            assert_eq!(tilt_of(&edges), Ok(None), "page {page}");
        }
    }
}
