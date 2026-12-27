#!/usr/bin/env python3
"""Self-test of scripts/check-oxipix-usage.py. Usage: python3 -I scripts/tests/check_oxipix_usage_test.py"""

import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "check-oxipix-usage.py"
spec = importlib.util.spec_from_file_location("check_oxipix_usage", SCRIPT)
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)

# Each value is a list of (what it is, Rust code).
KERNELS = {
    "per-pixel": [
        ("grey levels, pixel by pixel", """
fn gray(img: &RgbaImage) -> GrayImage {
    let mut out = GrayImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let luma = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
        out.put_pixel(x, y, Luma([luma as u8]));
    }
    out
}"""),
        ("a threshold through coordinates", """
fn binary(gray: &GrayImage, level: u8) -> GrayImage {
    let mut out = GrayImage::new(gray.width(), gray.height());
    for y in 0..gray.height() { for x in 0..gray.width() {
        let v = gray.get_pixel(x, y)[0];
        out.put_pixel(x, y, Luma([if v > level { 255 } else { 0 }]));
    } }
    out
}"""),
        ("a threshold in from_fn", """
fn mask(img: &RgbaImage, t: u8) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let luma = rgb_to_luma_u8(p[0], p[1], p[2]);
        Luma([if luma > t { 255 } else { 0 }])
    })
}"""),
        ("a histogram and its peak", """
fn level(gray: &GrayImage) -> u8 {
    let mut histogram = [0u32; 256];
    for p in gray.pixels() { histogram[p[0] as usize] += 1; }
    peak(&histogram)
}"""),
        ("counting dark pixels", "fn dark(g: &GrayImage, t: u8) -> usize { g.pixels().filter(|p| p[0] <= t).count() }"),
        ("a contrast stretch in place", """
fn stretch(img: &mut RgbaImage, mean: f32, factor: f32) {
    for pixel in img.pixels_mut() { for c in 0..3 {
        let v = pixel[c] as f32;
        pixel[c] = (mean + (v - mean) * factor) as u8;
    } }
}"""),
        ("a sum over the raw buffer", "fn sum(g: &GrayImage) -> u64 { g.as_raw().iter().map(|v| u64::from(*v) * 2).sum() }"),
        ("neighbours in the raw buffer", """
fn blur(g: &GrayImage, w: usize) -> Vec<u8> {
    let raw = g.as_raw().as_slice();
    (1..raw.len() - 1).map(|i| ((raw[i - 1] as u16 + raw[i + 1] as u16) / 2) as u8).collect()
}"""),
        ("bilinear sampling through a closure", """
fn bilinear(image: &RgbImage, x: f32, y: f32) -> [f32; 3] {
    let (x0, y0) = (x as u32, y as u32);
    let pixel = |x, y| image.get_pixel(x, y).0.map(f32::from);
    let (a, b) = (pixel(x0, y0), pixel(x0 + 1, y0));
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * x.fract())
}"""),
        ("a division of colour planes", """
fn level(img: &mut RgbaImage) {
    map_rgb_channels(img, |_c, chan, w, h| {
        let background = box_blur_plane(chan, w, h);
        chan.iter().zip(background.iter()).map(|(&a, &b)| (f64::from(a) / f64::from(b)) as u8).collect()
    });
}"""),
        ("transparency on white", """
fn on_white(image: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image.get_pixel(x, y).0.map(u16::from);
        Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8))
    })
}"""),
        ("the index syntax", """
fn invert(img: &GrayImage) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| Luma([255 - img[(x, y)][0]]))
}"""),
        ("arithmetic by method", """
fn diff(a: &GrayImage, b: &GrayImage) -> Vec<u8> {
    a.pixels().zip(b.pixels()).map(|(p, q)| p[0].abs_diff(q[0])).collect()
}"""),
        ("a tensor for a network", """
fn tensor(img: &RgbImage) -> Tensor {
    Tensor::<f32, 4>::from_fn([1, 3, 8, 8], |[_, c, y, x]| f32::from(img.get_pixel(x as u32, y as u32)[c]) / 255.0)
}"""),
        ("a raw buffer with a name", """
fn sum(g: &GrayImage, w: usize) -> u32 { let r = g.as_raw(); let mut s = 0; for i in 0..w { s += u32::from(r[i]); } s }"""),
        ("a raw buffer that is taken over", """
fn half(g: GrayImage) -> Vec<u8> { let mut r: Vec<u8> = g.into_raw(); for v in &mut r { *v = *v / 2; } r }"""),
        ("a copy of the raw buffer", "fn f(g: &GrayImage) -> Vec<u8> { g.to_vec().iter().map(|v| v / 2).collect() }"),
        ("rows", "fn f(g: &GrayImage) -> Vec<u32> { g.rows().map(|r| r.map(|p| u32::from(p[0])).sum()).collect() }"),
        ("pixels in parallel", "fn f(g: &mut RgbImage) { g.par_pixels_mut().for_each(|p| p[0] = p[0] / 2); }"),
        ("a lookup table", """
fn f(g: &mut GrayImage, lut: &[u8; 256]) { for p in g.pixels_mut() { p[0] = lut[p[0] as usize]; } }"""),
        ("a threshold by match", """
fn f(g: &GrayImage) -> GrayImage {
    GrayImage::from_fn(9, 9, |x, y| match g.get_pixel(x, y)[0] { 0..=127 => BLACK, _ => WHITE })
}"""),
        ("a threshold by a range", """
fn f(g: &GrayImage) -> usize { g.pixels().filter(|p| (0..128).contains(&p[0])).count() }"""),
        ("a helper for each value", "fn f(g: &mut GrayImage) { for p in g.pixels_mut() { p[0] = half(p[0]); } }"),
        ("a closure for each channel", "fn f(g: &mut RgbImage) { for p in g.pixels_mut() { p.apply(|c| c / 2); } }"),
        *[
            (f"a loop over {pattern} of {pixels}", f"""
fn f(g: &mut GrayImage, sums: &mut [u32]) {{ for {pattern} in g.{pixels} {{ if p[0] < 128 {{ sums[0] += 1; }} }} }}""")
            for pattern, pixels in [
                ("(x, _, p)", "enumerate_pixels()"),
                ("(_, y, p)", "enumerate_pixels()"),
                ("(_, _, p)", "enumerate_pixels()"),
                ("(_x, y, p)", "enumerate_pixels()"),
                ("(.., p)", "enumerate_pixels()"),
                ("(x, .., p)", "enumerate_pixels()"),
                ("(_, _, &Luma(p))", "enumerate_pixels()"),
                ("(x, _, p)", "enumerate_pixels_mut()"),
                ("(_, p)", "pixels().enumerate()"),
                ("(_, (x, _, p))", "enumerate_pixels().enumerate()"),
            ]
        ],
        ("a closure that ignores a coordinate", """
fn dark(g: &GrayImage) -> usize { g.enumerate_pixels().filter(|(_, y, p)| *y > 9 && p[0] < 128).count() }"""),
        ("a sum that ignores the coordinates", """
fn sum(g: &GrayImage) -> u32 { g.enumerate_pixels().fold(0, |sum, (_, _, p)| sum + u32::from(p[0])) }"""),
        ("a comparison of two pixels without their coordinates", """
fn f(g: &GrayImage) -> bool { g.enumerate_pixels().is_sorted_by(|(_, _, p), (_, _, q)| p[0] < q[0]) }"""),
    ],
    "imageops": [
        ("a full path", "fn f(i: &RgbImage) -> RgbImage { image::imageops::resize(i, 9, 9, Filter::Nearest) }"),
        ("a name of a group", "use image::imageops::{FilterType, crop_imm, resize};"),
        ("a renamed module", "use image::imageops as ops;\nfn f(i: &RgbImage) -> RgbImage { ops::blur(i, 2.0) }"),
        ("a glob import", "use image::imageops::*;\nfn f(i: &RgbImage) -> RgbImage { resize(i, 9, 9, FILTER) }"),
        ("a method of a parameter", "fn f(d: &DynamicImage) -> DynamicImage { d.rotate90() }"),
        ("a method of a parameter, with a filter", "fn f(d: &DynamicImage) -> DynamicImage { d.resize(9, 9, FILTER) }"),
        ("a method with a filter", "fn f(i: &DynamicImage) { let s = i.resize(9, 9, FilterType::Lanczos3); }"),
        ("a method after loading", "fn f(b: &[u8]) { let g = DynamicImage::ImageRgb8(x).grayscale(); }"),
        ("a method only pictures have", "fn f(i: &Picture) { i.adjust_contrast(2.0); }"),
    ],
    "foreign": [
        ("imageproc", "use imageproc::contrast::threshold;"),
        ("a renamed crate", "use imageproc as ip;"),
        ("the image functions of rten", "fn f() { rten_imageproc::find_contours(mask); }"),
    ],
}

ALLOWED = [
    ("encoding a picture", """
fn encode(img: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8);
    JpegEncoder::new_with_quality(&mut bytes, 90).encode(DynamicImage::ImageRgba8(img.clone()).to_rgb8().as_raw());
    bytes
}"""),
    ("checking the size of a buffer", """
fn valid(img: &RgbaImage) -> bool {
    let expected = img.width() as usize * img.height() as usize * 4;
    let found = img.as_raw().len();
    (0..3).all(|_| found >= expected) && img.as_raw().len() < expected * 2
}"""),
    ("a crop", "fn crop(i: &RgbaImage) -> RgbaImage { image::imageops::crop_imm(i, 1, 1, 5, 5).to_image() }"),
    ("a crop by hand", """
fn cut(full: &RgbaImage, top: u32) -> RgbaImage {
    let mut part = RgbaImage::new(full.width(), 80);
    for y in 0..80 { for x in 0..full.width() { part.put_pixel(x, y, *full.get_pixel(x, top + y)); } }
    part
}"""),
    ("a crop after a glob import", "use image::imageops::*;\nfn f(i: &RgbImage) -> RgbImage { crop_imm(i, 1, 1, 5, 5).to_image() }"),
    ("a crop of the raw buffer", """
fn cut(img: &RgbImage, w: usize, n: usize) -> Vec<u8> {
    let raw = img.as_raw();
    let mut part = Vec::with_capacity(n * w);
    for y in 0..n { part.extend_from_slice(&raw[y * w * 3..(y + 1) * w * 3]); }
    part
}"""),
    ("raw buffers for a codec", """
fn encode(img: RgbaImage) -> usize {
    let raw = img.into_raw();
    let mut best = 0;
    for quality in 1..9 { let bytes = jpeg(&raw, quality); if bytes.len() < raw.len() / 4 { best = quality * 2; } }
    best
}"""),
    ("a hash of a named buffer", """
fn id(img: &RgbaImage) -> String { let raw = img.as_raw(); Sha256::digest(raw).iter().map(|b| hex(b >> 4)).collect() }"""),
    ("one channel as a picture", """
fn alpha(i: &RgbaImage) -> GrayImage { GrayImage::from_fn(9, 9, |x, y| Luma([i.get_pixel(x, y)[3]])) }"""),
    ("points from positions", """
fn points(m: &GrayImage, size: u32) -> f32 {
    let points: Vec<(f32, f32)> = m.enumerate_pixels().filter(|(_, _, p)| p[0] == 255).map(|(x, y, _)| (x as f32, y as f32)).collect();
    points.len() as f32 / size as f32
}"""),
    ("pasting a picture", "fn f(a: &mut RgbaImage, b: &RgbaImage) { image::imageops::overlay(a, b, 220, 50); }"),
    ("painting a box", """
fn blackout(img: &mut RgbaImage, r: Rect) {
    for y in r.y..(r.y + r.height).min(img.height()) { for x in r.x..r.x + r.width {
        img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
    } }
}"""),
    ("a drawn gradient", """
fn draw(w: u32) -> RgbaImage { RgbaImage::from_fn(w, w, |x, y| Rgba([(x * 255 / w) as u8, (y % 7) as u8, 0, 255])) }"""),
    ("drawing a code", """
fn qr(matrix: &BitMatrix) -> RgbaImage {
    RgbaImage::from_fn(matrix.width(), matrix.height(), |x, y| if matrix.get(x, y) { BLACK } else { WHITE })
}"""),
    ("looking whether a picture is opaque", "fn f(i: &RgbaImage) -> bool { i.pixels().all(|p| p[3] == u8::MAX) }"),
    ("painting transparent pixels", """
fn f(img: &mut RgbaImage) { for p in img.pixels_mut().filter(|p| p[3] == 0) { *p = Rgba([255; 4]); } }"""),
    ("a hash of the pixels", """
fn id(img: &RgbaImage) -> u64 { let mut h = Sha256::new(); h.update(img.as_raw()); (0..8).map(|i| u64::from(h.at(i)) << i).sum() }"""),
    ("positions of pixels", """
fn box_of(img: &GrayImage) -> (u32, u32) {
    let (mut right, mut bottom) = (0, 0);
    for (x, y, p) in img.enumerate_pixels() { if p[0] == 0 { right = right.max(x); bottom = bottom.max(y + 1); } }
    (right, bottom)
}"""),
    ("numbered pixels", """
fn f(img: &GrayImage, w: usize) -> Vec<usize> {
    img.pixels().enumerate().filter(|(i, p)| i % w == 0 && p[0] == 255).map(|(i, _)| i / w).collect()
}"""),
    ("one coordinate of the pixels", """
fn f(img: &GrayImage, n: u32) -> u32 {
    let mut sum = 0;
    for (x, _, p) in img.enumerate_pixels() { if p[0] == 0 { sum += x * 2; } }
    for (_, y, _) in img.enumerate_pixels() { sum += y / n; }
    for (_x, y, _p) in img.enumerate_pixels() { sum += y / n; }
    for (x, ..) in img.enumerate_pixels() { sum += x / n; }
    for (i, _) in img.pixels().enumerate() { sum += i as u32 % n; }
    for (i, (_, y, _)) in img.enumerate_pixels().enumerate() { sum += i as u32 * y; }
    sum
}"""),
    ("a coordinate in parallel", """
fn f(img: &GrayImage) { img.par_enumerate_pixels().for_each(|(x, _, p)| if p[0] == 0 { mark(x * 2) }); }"""),
    ("the lowest pixel", """
fn low(img: &GrayImage) -> u32 { img.enumerate_pixels().fold(0, |low, (_, y, p)| if p[0] == 0 { low.max(y + 1) } else { low }) }"""),
    ("the box around the pixels", """
fn f(img: &GrayImage) -> (u32, u32, u32) {
    img.enumerate_pixels().fold((9, 0, 0), |(left, low, n), (x, y, _)| (left.min(x), low.max(y), n + 1))
}"""),
    ("copies without a coordinate", """
fn f(img: &GrayImage, out: &mut GrayImage) { for (_, y, p) in img.enumerate_pixels() { out.put_pixel(0, y, *p); } }"""),
    ("a share of equal pixels", """
fn share(img: &RgbaImage) -> f64 {
    let clear = img.pixels().filter(|p| p[3] == 0).count();
    for _ in 0..1 {}
    clear as f64 / 2.0 + clear as f64 * 2.0
}"""),
    ("one pixel, for example the colour of a corner", "fn dark(i: &GrayImage) -> bool { i.get_pixel(0, 0)[0] < 128 }"),
    ("a kernel of oxipix", """
fn f(img: &mut RgbaImage, r: u32) {
    let gray = GrayImage::from_raw(img.width(), img.height(), rgba_to_luma_vec(img));
    map_rgb_channels(img, |_c, chan, w, h| plane_op(chan, w, h, |plane| box_blur(plane, r.min(128))));
}"""),
    ("a loop over text", """
fn sum(text: &str) -> u32 {
    let mut total = 0;
    for (i, c) in text.chars().enumerate() { total += c.to_digit(10).unwrap_or(0) * (i as u32 % 9 + 1); }
    for b in text.as_bytes().iter() { if *b > 32 && *b < 127 { total += u32::from(*b) - 32; } }
    total
}"""),
    ("a vector that grows", "fn f(v: &mut Vec<u8>) { v.resize(v.len() * 2, 0); for x in v.iter_mut() { *x += 1; } }"),
    ("methods with the name of an image method", """
fn f(region: &VisualRegion, matrix: &Matrix) { region.grayscale(); matrix.invert(); region.thumbnail(3); }"""),
    ("bytes that are kept for a while", """
fn f(store: &Store, w: usize) -> usize { for _ in 0..1 {} store.pixels("a").map_or(0, |p| p.bytes / w) }"""),
    ("another as_raw", "fn f(o: Options, n: u32) { let raw = o.as_raw(); for i in 0..n { render(&raw, i * 2); } }"),
    ("comments and strings", """
/// Like `imageops::resize(img)` and `opencv::blur`.
fn f() { /* imageproc::x /* nested */ imageops::blur() */ let s = "imageops::blur(p[0] * 2)"; let r = r#"opencv::"x""#; }"""),
    ("test code", """
#[cfg(test)]
mod tests {
    use imageproc::contrast::threshold;
    fn gray(img: &RgbImage) -> Vec<u8> { img.pixels().map(|p| p[0] / 2).collect() }
}
#[test]
fn halves() { for p in img().pixels() { assert!(p[0] / 2 < 9); } }"""),
]

MEMBER = {
    "id": "a", "name": "docula-x", "version": "0.1.0", "repository": None, "source": None,
    "dependencies": [{"name": "image"}, {"name": "oxipix"}, {"name": "rten-imageproc"}],
}


def rules(source):
    return {finding.rule for finding in check.check_source("src/lib.rs", source)[0]}


class Source(unittest.TestCase):
    def test_kernels_are_found(self):
        for rule, cases in KERNELS.items():
            for name, code in cases:
                with self.subTest(name):
                    self.assertEqual(rules(code), {rule})

    def test_other_code_passes(self):
        for name, code in ALLOWED:
            with self.subTest(name):
                self.assertEqual(rules(code), set())

    def test_a_finding_names_the_place(self):
        code = "\n\nfn outer() {\n    fn inner(g: &GrayImage) -> u8 {\n        g.pixels().map(|p| p[0] / 2).max()\n    }\n}\n"
        found = check.check_source("src/a.rs", code)[0]
        self.assertIn(("inner", 5), [(f.item, f.line) for f in found])


class Allowlist(unittest.TestCase):
    ISSUE = "https://github.com/yasuomaidana/oxipix/issues/12"

    def left(self, entry, code=KERNELS["per-pixel"][0][1]):
        found, names = check.check_source("src/a.rs", code)
        entries = [{"path": "src/a.rs", "item": "gray", "issue": self.ISSUE, "reason": "r"} | entry]
        return [str(f) for f in check.apply_allowlist(entries, found, {"src/a.rs": names})]

    def test_entries(self):
        clean = "fn gray() {}"
        cases = [
            ("covers its place", {}, None, None),
            ("a placeholder for an issue to open", {"issue": "OXI-ISSUE-3"}, None, None),
            ("another function", {"item": "other"}, None, "calculates with pixels"),
            ("no issue", {"issue": ""}, None, "cites no issue"),
            ("an issue of another project", {"issue": "https://github.com/a/b/issues/1"}, None, "cites no issue"),
            ("no reason", {"reason": ""}, None, "no reason"),
            ("code that is gone", {}, "fn other() {}", "not in the code"),
            ("code that was mended", {}, clean, "needs no exception"),
            ("a place the check cannot see", {"unseen": True}, clean, None),
            ("unseen, but it is seen", {"unseen": True}, None, "remove `unseen`"),
        ]
        for name, entry, code, expected in cases:
            with self.subTest(name):
                left = self.left(entry, code) if code else self.left(entry)
                if expected is None:
                    self.assertEqual(left, [])
                else:
                    self.assertTrue(any(expected in line for line in left), left)

    def test_issues_must_be_open(self):
        def answer(state, **more):
            response = mock.MagicMock()
            response.__enter__.return_value.read.return_value = json.dumps({"state": state} | more).encode()
            return response

        gone = check.urllib.error.HTTPError("u", 404, "Not Found", None, None)
        busy = check.urllib.error.HTTPError("u", 429, "Too Many Requests", None, None)
        cases = [
            ("open", self.ISSUE, [answer("open")], 0),
            ("closed", self.ISSUE, [answer("closed")], 1),
            ("a pull request", self.ISSUE, [answer("open", pull_request={})], 1),
            ("missing", self.ISSUE, [gone], 1),
            ("no answer", self.ISSUE, [busy], 0),
            ("no network", self.ISSUE, [OSError("offline")], 0),
            ("a placeholder", "OXI-ISSUE-1", [], 1),
        ]
        for name, issue, answers, expected in cases:
            with self.subTest(name), mock.patch.object(check.urllib.request, "urlopen", side_effect=answers):
                with mock.patch.object(check.sys, "stderr"):
                    self.assertEqual(bool(check.issue_problem(issue)), bool(expected))

    def test_only_changed_entries_fail_for_their_issue(self):
        entry = {"path": "src/a.rs", "item": "gray", "issue": self.ISSUE, "reason": "r"}
        cases = [
            ("untouched", [entry], (0, 1)),
            ("added", [], (1, 0)),
            ("edited", [entry | {"reason": "another"}], (1, 0)),
            ("added beside an old one", [entry | {"item": "old"}], (1, 0)),
        ]
        for name, known, expected in cases:
            with self.subTest(name), mock.patch.object(check, "issue_problem", return_value="closed"):
                errors, warnings = check.check_issues([entry], known)
                self.assertEqual((len(errors), len(warnings)), expected)


class Packages(unittest.TestCase):
    def test_packages(self):
        other = {"id": "b", "name": "b", "version": "1.0.0", "source": None, "dependencies": []}
        cases = [
            ("clean", MEMBER, other | {"repository": "https://github.com/image-rs/image"}, set()),
            ("imageproc", MEMBER | {"dependencies": [{"name": "imageproc"}]}, other, {"dependency"}),
            ("opencv", MEMBER | {"dependencies": [{"name": "opencv"}]}, other, {"dependency"}),
            ("imageproc of a dependency", MEMBER, other | {"dependencies": [{"name": "imageproc"}]}, set()),
            ("cool-japan", MEMBER, other | {"repository": "https://github.com/cool-japan/oxifft"}, {"cool-japan"}),
            ("in capitals, from git", MEMBER, other | {"source": "git+https://github.com/COOL-Japan/x?rev=1#1"}, {"cool-japan"}),
            ("a name that is alike", MEMBER, other | {"repository": "https://github.com/cool-japan-fan/x"}, set()),
        ]
        for name, member, package, expected in cases:
            with self.subTest(name):
                found = check.check_packages({"workspace_members": ["a"], "packages": [member, package]})
                self.assertEqual({finding.rule for finding in found}, expected)


class Command(unittest.TestCase):
    """The whole script on a small project."""

    def run_on(self, files):
        with tempfile.TemporaryDirectory() as root:
            for name, content in files.items():
                path = pathlib.Path(root, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8")
            command = [sys.executable, "-I", SCRIPT, "--root", root, "--metadata", f"{root}/metadata.json"]
            return subprocess.run(command, capture_output=True, text=True)

    def test_an_entry_is_compared_with_the_base_commit(self):
        entry = '[[allow]]\npath = "src/lib.rs"\nitem = "f"\nissue = "OXI-ISSUE-1"\nreason = "r"\nunseen = true\n'
        with tempfile.TemporaryDirectory() as root:

            def run(*command):
                return subprocess.run(command, cwd=root, capture_output=True, text=True)

            def commit():
                run("git", "add", ".")
                identity = ("-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false")
                self.assertEqual(run("git", *identity, "commit", "-m", "c").returncode, 0)

            path = pathlib.Path(root)
            (path / "src").mkdir()
            (path / "scripts").mkdir()
            (path / "src/lib.rs").write_text("fn f() {}\n", encoding="utf-8")
            run("git", "init", "-q")
            commit()
            (path / "scripts/oxipix-allowlist.toml").write_text(entry, encoding="utf-8")
            commit()
            command = [sys.executable, "-I", SCRIPT, "--root", root, "--metadata", "none", "--check-issues"]
            for base, expected in [((), 0), (("--base", "HEAD"), 0), (("--base", "HEAD~1"), 1)]:
                with self.subTest(base):
                    result = run(*command, *base)
                    self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
                    self.assertEqual("::warning" in result.stdout, not expected, result.stdout)
            self.assertNotEqual(run(*command, "--base", "no-such-commit").returncode, 0)

    def test_exit_status(self):
        metadata = {"metadata.json": json.dumps({"workspace_members": ["a"], "packages": [MEMBER]})}
        kernel = KERNELS["per-pixel"][0][1]
        clean = metadata | {"crates/x/src/lib.rs": "pub fn f() {}"}
        entry = (
            '[[allow]]\npath = "crates/x/src/deep/a.rs"\nitem = "gray"\n'
            f'issue = "{Allowlist.ISSUE}"\nreason = "r"\n'
        )
        with_kernel = clean | {"crates/x/src/deep/a.rs": kernel}
        cases = [
            ("clean", clean, 0),
            ("a kernel in a crate", with_kernel, 1),
            ("a kernel in the root crate", clean | {"src/lib.rs": kernel}, 1),
            ("a kernel on the allowlist", with_kernel | {"scripts/oxipix-allowlist.toml": entry}, 0),
            ("a kernel in a test and a bench", clean | {"crates/x/tests/a.rs": kernel, "benches/b.rs": kernel}, 0),
            ("no source at all", metadata, 1),
        ]
        for name, files, expected in cases:
            with self.subTest(name):
                result = self.run_on(files)
                self.assertEqual(result.returncode, expected, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
