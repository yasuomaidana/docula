//! Four-cornered text regions in image pixels, and the crop that straightens one.

use docula_core::BoundingBox;
use image::{Rgb, RgbImage};

/// A point in image pixels, `(x, y)`.
pub type PixelPoint = (f32, f32);

/// Corners of a text region in reading order: top-left, top-right, bottom-right, bottom-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad(pub [PixelPoint; 4]);

fn distance(a: PixelPoint, b: PixelPoint) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn between(a: PixelPoint, b: PixelPoint, t: f32) -> PixelPoint {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

impl Quad {
    /// Puts the corners of a rectangle in reading order, for text tilted by less than 45 degrees whatever the
    /// shape of the region. Text beyond that comes out as a region taller than wide, on its side.
    #[must_use]
    pub fn from_corners(mut corners: [PixelPoint; 4]) -> Self {
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        let [a, b, c, d] = corners;
        let (top_left, bottom_left) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let (top_right, bottom_right) = if c.1 <= d.1 { (c, d) } else { (d, c) };
        // Sorting by x takes the long side of a narrow region for its top as soon as it leans a little.
        let quad = Self([top_left, top_right, bottom_right, bottom_left]);
        let (run, rise) = (top_right.0 - top_left.0, top_right.1 - top_left.1);
        if rise.abs() <= run.abs() {
            quad
        } else if rise > 0.0 {
            quad.turned()
        } else {
            quad.turned_down()
        }
    }

    /// Length along the text.
    #[must_use]
    pub fn width(&self) -> f32 {
        let [tl, tr, br, bl] = self.0;
        distance(tl, tr).max(distance(bl, br))
    }

    /// Length across the text.
    #[must_use]
    pub fn height(&self) -> f32 {
        let [tl, tr, br, bl] = self.0;
        distance(tl, bl).max(distance(tr, br))
    }

    #[must_use]
    pub fn center(&self) -> PixelPoint {
        let (x, y) = self
            .0
            .iter()
            .fold((0.0, 0.0), |sum, p| (sum.0 + p.0, sum.1 + p.1));
        (x / 4.0, y / 4.0)
    }

    /// Rise over run of the text direction; positive when the text goes down to the right.
    #[must_use]
    pub fn slope(&self) -> f32 {
        let [tl, tr, br, bl] = self.0;
        let run = (tr.0 - tl.0) + (br.0 - bl.0);
        if run.abs() < f32::EPSILON {
            return 0.0;
        }
        ((tr.1 - tl.1) + (br.1 - bl.1)) / run
    }

    /// The part of the quad between two fractions of its width.
    #[must_use]
    pub fn slice(&self, from: f32, to: f32) -> Self {
        let [tl, tr, br, bl] = self.0;
        Self([
            between(tl, tr, from),
            between(tl, tr, to),
            between(bl, br, to),
            between(bl, br, from),
        ])
    }

    /// The part of the quad between two fractions of its height.
    #[must_use]
    pub fn slice_across(&self, from: f32, to: f32) -> Self {
        self.turned_down().slice(from, to).turned()
    }

    /// Whether the text runs more up or down than to the right.
    #[must_use]
    pub fn is_sideways(&self) -> bool {
        let [tl, tr, ..] = self.0;
        (tr.1 - tl.1).abs() > (tr.0 - tl.0).abs()
    }

    /// The same region read bottom to top.
    #[must_use]
    pub fn turned(&self) -> Self {
        let [tl, tr, br, bl] = self.0;
        Self([bl, tl, tr, br])
    }

    /// The same region read top to bottom.
    #[must_use]
    pub fn turned_down(&self) -> Self {
        let [tl, tr, br, bl] = self.0;
        Self([tr, br, bl, tl])
    }

    /// The enclosing upright box, normalised by the image size.
    #[must_use]
    pub fn bounding_box(&self, width: u32, height: u32) -> BoundingBox {
        let (mut min, mut max) = (self.0[0], self.0[0]);
        for p in &self.0[1..] {
            min = (min.0.min(p.0), min.1.min(p.1));
            max = (max.0.max(p.0), max.1.max(p.1));
        }
        let (w, h) = (width as f32, height as f32);
        BoundingBox::from_coords_clamped(min.0 / w, min.1 / h, max.0 / w, max.1 / h)
    }

    /// Resamples the quad into an upright strip. A target pixel averages up to 4x4 source samples, so
    /// shrinking a large photograph does not alias thin strokes.
    #[must_use]
    pub fn crop(&self, image: &RgbImage, width: u32, height: u32) -> RgbImage {
        let [tl, tr, br, bl] = self.0;
        let shrink = (self.height() / height as f32).max(self.width() / width as f32);
        let samples = (shrink.ceil() as u32).clamp(1, 4);
        let offsets: Vec<f32> = (0..samples)
            .map(|i| (i as f32 + 0.5) / samples as f32)
            .collect();
        RgbImage::from_fn(width, height, |x, y| {
            let mut sum = [0.0f32; 3];
            for dy in &offsets {
                let v = (y as f32 + dy) / height as f32;
                let (left, right) = (between(tl, bl, v), between(tr, br, v));
                for dx in &offsets {
                    let p = between(left, right, (x as f32 + dx) / width as f32);
                    let sample = bilinear(image, p.0 - 0.5, p.1 - 0.5);
                    for (total, channel) in sum.iter_mut().zip(sample) {
                        *total += channel;
                    }
                }
            }
            Rgb(sum.map(|total| (total / (samples * samples) as f32).round() as u8))
        })
    }
}

/// Colour at a fractional pixel position; positions outside the image take the nearest edge pixel.
fn bilinear(image: &RgbImage, x: f32, y: f32) -> [f32; 3] {
    let (width, height) = image.dimensions();
    let x = x.clamp(0.0, (width - 1) as f32);
    let y = y.clamp(0.0, (height - 1) as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let pixel = |x, y| image.get_pixel(x, y).0.map(f32::from);
    let (a, b, c, d) = (pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1));
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        top + (bottom - top) * fy
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const LEVEL: [PixelPoint; 4] = [(10.0, 10.0), (50.0, 10.0), (50.0, 20.0), (10.0, 20.0)];

    #[rstest]
    #[case::already_ordered([0, 1, 2, 3])]
    #[case::reversed([3, 2, 1, 0])]
    #[case::shuffled([2, 0, 3, 1])]
    fn corners_are_put_in_reading_order(#[case] order: [usize; 4]) {
        assert_eq!(Quad::from_corners(order.map(|i| LEVEL[i])).0, LEVEL);
    }

    /// The corners of a `width` x `height` region at (100, 100) whose text goes down to the right by `degrees`.
    fn tilted(width: f32, height: f32, degrees: f32) -> [PixelPoint; 4] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(x, y)| {
            let (x, y) = (x * width, y * height);
            (100.0 + x * cos - y * sin, 100.0 + x * sin + y * cos)
        })
    }

    #[rstest]
    fn reading_order_does_not_depend_on_the_shape(
        #[values((10.0, 30.0), (15.0, 30.0), (30.0, 30.0), (30.0, 10.0), (300.0, 10.0))] size: (
            f32,
            f32,
        ),
        #[values(-44.0, -30.0, -20.0, 0.0, 20.0, 30.0, 44.0)] degrees: f32,
        #[values([0, 1, 2, 3], [2, 0, 3, 1])] order: [usize; 4],
    ) {
        let corners = tilted(size.0, size.1, degrees);
        assert_eq!(Quad::from_corners(order.map(|i| corners[i])).0, corners);
    }

    #[test]
    fn measures_a_tilted_quad() {
        let quad = Quad([(0.0, 0.0), (40.0, 10.0), (38.0, 18.0), (-2.0, 8.0)]);
        assert!((quad.slope() - 0.25).abs() < 1e-5);
        assert!((quad.width() - 40.0f32.hypot(10.0)).abs() < 1e-3);
        assert!((quad.height() - 2.0f32.hypot(8.0)).abs() < 1e-3);
        assert_eq!(quad.center(), (19.0, 9.0));
        assert_eq!(quad.turned().0[0], (-2.0, 8.0));
        assert_eq!(quad.turned().turned_down(), quad);
    }

    #[test]
    fn slice_and_box_follow_the_text() {
        let half = Quad(LEVEL).slice(0.5, 1.0);
        assert_eq!(half.0[0], (30.0, 10.0));
        let bbox = half.bounding_box(100, 40);
        assert!((bbox.top_left.x - 0.3).abs() < 1e-6 && (bbox.bottom_right.y - 0.5).abs() < 1e-6);
    }

    #[rstest]
    #[case::same_size(8, 8)]
    #[case::shrunk(4, 4)]
    fn crop_straightens_and_keeps_colours(#[case] width: u32, #[case] height: u32) {
        // Left half black, right half white, read through a quad covering the middle of the image.
        let image = RgbImage::from_fn(16, 16, |x, _| Rgb([if x < 8 { 0 } else { 255 }; 3]));
        let quad = Quad([(4.0, 4.0), (12.0, 4.0), (12.0, 12.0), (4.0, 12.0)]);
        let strip = quad.crop(&image, width, height);
        assert_eq!(strip.dimensions(), (width, height));
        assert_eq!(strip.get_pixel(0, 0).0, [0; 3]);
        assert_eq!(strip.get_pixel(width - 1, height - 1).0, [255; 3]);
    }
}
