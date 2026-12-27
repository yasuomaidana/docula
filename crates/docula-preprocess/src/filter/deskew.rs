use super::ImageFilter;
use super::binarize::rgba_to_grayscale;
use crate::error::PreprocessError;
use image::RgbaImage;
use oxipix::imgproc::canny::canny;
use oxipix::imgproc::hough::hough_lines;
use oxipix::imgproc::warp::warp_affine;
use std::collections::HashMap;

/// Thresholds of the edge detector, as gradient sums of grey levels.
const EDGE_THRESHOLDS: (f32, f32) = (50.0, 150.0);
/// How many of the strongest lines decide the direction.
const VOTING_LINES: usize = 100;
/// Lines within this many degrees of each other count as one direction.
const SAME_DIRECTION: i32 = 2;
/// The direction needs one line in this many of the strongest ones.
const MIN_SHARE: usize = 5;
/// From this tilt on the lines and the columns of a page cannot be told apart.
const MAX_TILT: i32 = 44;

/// Hough transform based image deskew filter.
///
/// Finds the direction of text lines and rulings between -43 and +43 degrees from the edges of the picture and turns
/// the page upright. A page whose lines do not agree on a direction stays as it is: many photographs, and very dense
/// print that is tilted by a fraction of a degree more or less than a whole one.
#[derive(Debug, Clone)]
pub struct HoughDeskewFilter {
    /// Minimum vote threshold in Hough accumulator. If `None`, dynamically sized.
    pub vote_threshold: Option<u32>,
    /// Non-maxima suppression radius in the Hough accumulator.
    pub suppression_radius: u32,
    /// Maximum skew angle in degrees to detect and correct (default 45.0, of which 43 can be told).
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
            vote_threshold: None,
            suppression_radius: 8,
            max_angle_degrees: 45.0,
            min_angle_threshold: 0.1,
        }
    }

    /// Sets an explicit vote threshold for line detection.
    #[must_use]
    pub fn with_vote_threshold(mut self, threshold: u32) -> Self {
        self.vote_threshold = Some(threshold);
        self
    }

    /// Sets the suppression radius for line non-maxima suppression.
    #[must_use]
    pub fn with_suppression_radius(mut self, radius: u32) -> Self {
        self.suppression_radius = radius;
        self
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
    /// Returns [`PreprocessError::InvalidDimensions`] if the image is empty.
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
        let edges = canny(
            &rgba_to_grayscale(img),
            EDGE_THRESHOLDS.0,
            EDGE_THRESHOLDS.1,
        );
        let points: Vec<(f32, f32)> = edges
            .enumerate_pixels()
            .filter(|(_, _, p)| p[0] == u8::MAX)
            .map(|(x, y, _)| (x as f32, y as f32))
            .collect();
        if points.len() < 20 {
            return Ok(None);
        }

        // Calculate Hough vote threshold
        let vote_thresh = self
            .vote_threshold
            .unwrap_or_else(|| (width.min(height) / 8).clamp(30, 150));

        // The normals of the strongest lines, in whole degrees.
        let strongest = |threshold| -> Vec<i32> {
            hough_lines(&edges, threshold)
                .into_iter()
                .take(VOTING_LINES)
                .map(|(_rho, theta)| theta.to_degrees().round() as i32)
                .collect()
        };

        let mut lines = strongest(vote_thresh);
        // Fallback: if no lines found and dynamic threshold was used, try lower threshold
        if lines.is_empty() && self.vote_threshold.is_none() && vote_thresh > 30 {
            lines = strongest(30);
        }

        // A level line has its normal at 90 degrees; clockwise tilt adds to that.
        Ok(self
            .common_tilt(&lines)
            .map(|tilt| Self::refine_subdegree_angle(&points, tilt as f32)))
    }

    /// The tilt most of the lines share, or `None` when they do not agree or it is out of range.
    fn common_tilt(&self, normals: &[i32]) -> Option<i32> {
        let lines_near = |tilt: i32, reach: i32| {
            normals
                .iter()
                .filter(|normal| (*normal - 90 - tilt).abs() <= reach)
                .count()
        };
        let limit = self.max_angle_degrees as i32;
        let tilt = (-limit..=limit)
            .max_by_key(|tilt| (lines_near(*tilt, 0) + lines_near(*tilt, 1), -tilt.abs()))?;
        let agreeing = lines_near(tilt, SAME_DIRECTION);
        (agreeing > 0 && agreeing * MIN_SHARE >= normals.len() && tilt.abs() < MAX_TILT)
            .then_some(tilt)
    }

    /// Performs fine-grained Hough projection around `coarse_angle` to achieve sub-degree accuracy.
    fn refine_subdegree_angle(points: &[(f32, f32)], coarse_angle: f32) -> f32 {
        // Subsample up to 4000 points if image is very dense for sub-millisecond execution
        let step = (points.len() / 4000).max(1);
        let sampled_points: Vec<(f32, f32)> = points.iter().step_by(step).copied().collect();

        let mut best_angle = coarse_angle;
        let mut best_sharpness = 0u64;

        // From the coarse angle outwards to 1.0° on both sides in steps of 0.1°, so that of equally good angles the
        // nearest one wins: on a small level page a tenth of a degree moves no point to another line.
        let mut steps: Vec<i32> = (-10..=10).collect();
        steps.sort_by_key(|step| step.abs());
        for step in steps {
            let cand_skew = coarse_angle + step as f32 * 0.1;
            let normal_rad = (90.0 + cand_skew).to_radians();
            let (sin_t, cos_t) = normal_rad.sin_cos();

            // Accumulate projection onto normal: rho = x * cos_t + y * sin_t
            let mut histogram: HashMap<i32, u64> = HashMap::new();
            for &(x, y) in &sampled_points {
                let rho = (x * cos_t + y * sin_t).round() as i32;
                *histogram.entry(rho).or_insert(0) += 1;
            }

            // Along the text the points fall on few lines, so the squares add up to more. The single longest
            // line would follow whichever ruling or block is most solid.
            let sharpness = histogram.values().map(|count| count * count).sum();
            if sharpness > best_sharpness {
                best_sharpness = sharpness;
                best_angle = cand_skew;
            }
        }

        best_angle
    }
}

impl ImageFilter for HoughDeskewFilter {
    fn name(&self) -> &'static str {
        "HoughDeskewFilter"
    }

    fn apply(&self, img: &mut RgbaImage) -> Result<(), PreprocessError> {
        let skew_opt = self.detect_skew_angle(img)?;

        if let Some(skew) = skew_opt
            && skew.abs() >= self.min_angle_threshold
        {
            let (width, height) = img.dimensions();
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
