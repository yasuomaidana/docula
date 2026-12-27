//! Image files that hold several pictures, byte by byte, so that their page chains can be damaged.
//!
//! Included with `#[path]` by `image_pages_tests.rs` and the workspace root's `ocr_confidence` tests.
#![allow(dead_code)]

/// Width and height of a TIFF page in pixels.
const SIDE: u16 = 60;
/// Offset of the first page.
pub const FIRST_PAGE: u32 = 8;

/// A TIFF with `pages` white pages. The last one points to the offset `next` as the page after it; 0 ends the file.
pub fn tiff(pages: u32, next: u32) -> Vec<u8> {
    let pixels = u32::from(SIDE) * u32::from(SIDE);
    let directory = 2 + 9 * 12 + 4;
    let mut bytes = b"II\x2a\0\x08\0\0\0".to_vec();
    for page in 0..pages {
        let start = FIRST_PAGE + page * (directory + pixels);
        let side = u32::from(SIDE);
        // Width, height, bits, no compression, black is zero, offset, samples, rows and length of the pixels.
        let tags: [(u16, u32); 9] = [
            (256, side),
            (257, side),
            (258, 8),
            (259, 1),
            (262, 1),
            (273, start + directory),
            (277, 1),
            (278, side),
            (279, pixels),
        ];
        bytes.extend(9u16.to_le_bytes());
        for (tag, value) in tags {
            bytes.extend(tag.to_le_bytes());
            bytes.extend(4u16.to_le_bytes());
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(value.to_le_bytes());
        }
        let is_last = page + 1 == pages;
        let following = if is_last {
            next
        } else {
            start + directory + pixels
        };
        bytes.extend(following.to_le_bytes());
        bytes.extend(std::iter::repeat_n(255, pixels as usize));
    }
    bytes
}

/// A GIF of one pixel with `frames` frames.
pub fn gif(frames: usize) -> Vec<u8> {
    let mut bytes = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    for _ in 0..frames {
        bytes.extend(b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
    }
    bytes.push(0x3b);
    bytes
}
