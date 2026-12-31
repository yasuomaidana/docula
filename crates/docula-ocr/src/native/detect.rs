//! Text detection: the PP-OCRv6 network gives a probability per pixel, and every blob becomes a [`Quad`].

use super::geometry::Quad;
use super::inference_error;
use crate::error::OcrError;
use image::{GrayImage, Luma, RgbImage};
use oxipix::imgproc::contours::{Retrieval, find_contours};
use oxipix::imgproc::resize::{ResizeCompat, resize, resize_area};
use rten::Model;
use rten_imageproc::{
    BoundingRect, IMAGENET_MEAN, IMAGENET_STD_DEV, Point, RotatedRect, min_area_rect,
};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

/// Probability above which a pixel is text, from the model's `inference.yml`.
const PIXEL_THRESHOLD: f32 = 0.2;
/// Mean probability a region needs, from the model's `inference.yml`.
const REGION_THRESHOLD: f32 = 0.45;
/// How far regions grow, from the model's `inference.yml`: the network marks a shrunken core of each line.
const UNCLIP_RATIO: f32 = 1.4;
/// Regions thinner than this many pixels are noise.
const MIN_THICKNESS: f32 = 3.0;
/// The network halves its input five times, so both sides must be multiples of 32.
const STRIDE: u32 = 32;

/// The network does not see the letters of a small picture that is enlarged more. A picture of one line would grow until the
/// line is higher than any print on a page.
const MAX_ENLARGEMENT: f32 = 1.5;
/// The same for a picture that is lower or narrower than [`STRIP`]: it holds a line or two, often in large letters.
const MAX_STRIP_ENLARGEMENT: f32 = 1.25;
/// Two inches at 150 dots per inch.
const STRIP: u32 = 300;

/// Sizes an image is brought to before detection.
#[derive(Clone, Copy, Debug)]
pub(super) struct SideLimits {
    /// Images with a shorter side below this are enlarged, by up to [`MAX_ENLARGEMENT`] or [`MAX_STRIP_ENLARGEMENT`].
    pub min_short: u32,
    /// Images with a longer side above this are shrunk. Text is still read from the original pixels.
    pub max_long: u32,
}

impl SideLimits {
    fn input_size(self, width: u32, height: u32) -> (u32, u32) {
        let long = width.max(height) as f32;
        let short = width.min(height);
        let most = if short < STRIP {
            MAX_STRIP_ENLARGEMENT
        } else {
            MAX_ENLARGEMENT
        };
        let enlarged = (self.min_short as f32 / short as f32).clamp(1.0, most);
        let scale = enlarged.min(self.max_long as f32 / long);
        let fit =
            |side: u32| ((side as f32 * scale / STRIDE as f32).round() as u32).max(1) * STRIDE;
        (fit(width), fit(height))
    }
}

/// Scales each axis by itself, like `SimdResizeFilter`: one that shrinks averages the pixels it replaces, one that
/// grows is bilinear. A thin strip grows across while it shrinks along.
fn scale_to(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    let small = resize_area(image, width.min(image.width()), height.min(image.height()));
    if small.dimensions() == (width, height) {
        return small;
    }
    resize(&small, width, height, ResizeCompat::Portable)
}

/// Finds the text regions of an image.
pub(super) fn detect(
    model: &Model,
    image: &RgbImage,
    limits: SideLimits,
) -> Result<Vec<Quad>, OcrError> {
    let (width, height) = image.dimensions();
    let (in_width, in_height) = limits.input_size(width, height);
    let resized = scale_to(image, in_width, in_height);
    let shape = [1, 3, in_height as usize, in_width as usize];
    let input = NdTensor::<f32, 4>::from_fn(shape, |[_, c, y, x]| {
        // The network was trained on BGR images normalised with the RGB constants in this order.
        let value = f32::from(resized.get_pixel(x as u32, y as u32)[2 - c]) / 255.0;
        (value - IMAGENET_MEAN[c]) / IMAGENET_STD_DEV[c]
    });
    let output: NdTensor<f32, 4> = model
        .run_one(input.view().into(), None)
        .map_err(inference_error)?
        .try_into()
        .map_err(inference_error)?;
    let scale = (
        width as f32 / in_width as f32,
        height as f32 / in_height as f32,
    );
    Ok(regions(output.slice([0, 0]), scale))
}

/// Turns the probability map into quads in the coordinates of the original image.
fn regions(probability: NdTensorView<f32, 2>, scale: (f32, f32)) -> Vec<Quad> {
    let [height, width] = probability.shape();
    let mask = GrayImage::from_fn(width as u32, height as u32, |x, y| {
        let is_text = probability[[y as usize, x as usize]] > PIXEL_THRESHOLD;
        Luma([if is_text { u8::MAX } else { 0 }])
    });
    find_contours(&mask, Retrieval::External)
        .iter()
        .filter_map(|contour| {
            let points: Vec<_> = contour
                .points
                .iter()
                .map(|&(x, y)| Point::from_yx(y as f32, x as f32))
                .collect();
            let core = min_area_rect(&points)?;
            // Contour points are pixel centres, so the region is one pixel larger than their hull.
            let (w, h) = (core.width() + 1.0, core.height() + 1.0);
            if w.min(h) < MIN_THICKNESS || mean_inside(&core, probability) < REGION_THRESHOLD {
                return None;
            }
            let growth = 1.0 + w * h * UNCLIP_RATIO / (w + h);
            let corners = core.expanded(growth, growth).corners();
            Some(Quad::from_corners(
                corners.map(|p| ((p.x + 0.5) * scale.0, (p.y + 0.5) * scale.1)),
            ))
        })
        .collect()
}

fn mean_inside(region: &RotatedRect, probability: NdTensorView<f32, 2>) -> f32 {
    let bounds = region.bounding_rect();
    let [height, width] = probability.shape();
    let span = |from: f32, to: f32, size: usize| {
        from.max(0.0) as usize..(to.ceil() as usize + 1).min(size)
    };
    let (mut sum, mut count) = (0.0, 0u32);
    for y in span(bounds.top(), bounds.bottom(), height) {
        for x in span(bounds.left(), bounds.right(), width) {
            if region.contains(Point::from_yx(y as f32, x as f32)) {
                sum += probability[[y, x]];
                count += 1;
            }
        }
    }
    if count == 0 { 0.0 } else { sum / count as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::small_is_enlarged((600, 800), (736, 992))]
    #[case::very_small_is_not_enlarged_as_much((387, 516), (576, 768))]
    #[case::one_line_keeps_its_size((483, 70), (608, 96))]
    #[case::large_is_shrunk((3000, 4000), (1920, 2560))]
    #[case::long_strip_keeps_the_long_limit((200, 4000), (128, 2560))]
    #[case::fitting_is_only_rounded((750, 1061), (736, 1056))]
    fn input_size_is_bounded_and_aligned(#[case] image: (u32, u32), #[case] expected: (u32, u32)) {
        let limits = SideLimits {
            min_short: 736,
            max_long: 2560,
        };
        assert_eq!(limits.input_size(image.0, image.1), expected);
    }

    #[rstest]
    #[case::long_strip((20, 400), (32, 100))]
    #[case::wide_strip((400, 20), (100, 32))]
    fn the_axis_that_shrinks_is_averaged(#[case] size: (u32, u32), #[case] target: (u32, u32)) {
        // One dark line in four across the long side: every pixel of the result covers exactly one.
        let image = RgbImage::from_fn(size.0, size.1, |x, y| {
            let along = if size.0 > size.1 { x } else { y };
            image::Rgb([if along % 4 == 0 { 0 } else { 200 }; 3])
        });
        let scaled = scale_to(&image, target.0, target.1);
        assert_eq!(scaled.dimensions(), target);
        assert!(scaled.pixels().all(|pixel| pixel.0 == [150; 3]));
    }

    #[test]
    fn a_picture_that_grows_is_only_interpolated() {
        let image = RgbImage::from_fn(30, 20, |x, y| image::Rgb([(x * 7 + y * 5) as u8; 3]));
        assert_eq!(scale_to(&image, 30, 20), image);
        assert_eq!(
            scale_to(&image, 64, 32),
            resize(&image, 64, 32, ResizeCompat::Portable)
        );
    }

    /// A 40x100 probability map with one level bar of the given probability and thickness.
    fn bar(value: f32, thickness: usize) -> NdTensor<f32, 2> {
        NdTensor::from_fn([40, 100], |[y, x]| {
            if (10..10 + thickness).contains(&y) && (20..80).contains(&x) {
                value
            } else {
                0.0
            }
        })
    }

    #[test]
    fn a_blob_becomes_a_grown_quad_in_image_coordinates() {
        let quads = regions(bar(0.9, 8).view(), (2.0, 2.0));
        assert_eq!(quads.len(), 1);
        let [tl, _, br, _] = quads[0].0;
        // The bar covers x 40..160 and y 20..36 of the image; the quad grows by the same margin on all sides.
        let margin = 40.0 - tl.0;
        assert!(margin > 5.0 && margin < 14.0, "margin {margin}");
        assert!((20.0 - tl.1 - margin).abs() < 0.1 && (br.0 - 160.0 - margin).abs() < 0.1);
    }

    #[rstest]
    #[case::faint(bar(0.3, 8))]
    #[case::thin(bar(0.9, 1))]
    #[case::blank(bar(0.0, 8))]
    fn noise_is_not_text(#[case] map: NdTensor<f32, 2>) {
        assert!(regions(map.view(), (1.0, 1.0)).is_empty());
    }
}
