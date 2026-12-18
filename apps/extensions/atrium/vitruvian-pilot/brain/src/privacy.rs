// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The frame privacy check (Freefall's `privacy.py`, the part the pointer
//! lane uses): how much of a frame is lit outside a box around the target
//! app. With `pointer_guard_box` set, a frame more than 2% lit outside the
//! box never leaves the brain. A heuristic on each frame, not proof; the
//! enforcement is the client's per-frame window mask.
//!
//! Gray levels are Pillow's (`convert("L")`, ITU-R 601-2 in fixed point), so
//! on a lossless frame the share matches Python's exactly. On a JPEG, the
//! two decoders differ by a level or two at sharp edges.

use image::RgbImage;

/// Gray level above which a pixel counts as content.
pub const LIT: u8 = 24;
/// The share of lit pixels outside the box a frame may have.
pub const MAX_LIT_OUTSIDE: f64 = 0.02;

/// Pillow's RGB to L: `(R*19595 + G*38470 + B*7471 + 0x8000) >> 16`.
pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

/// Whether a pixel counts as content.
pub fn lit(p: &image::Rgb<u8>) -> bool {
    luma(p[0], p[1], p[2]) > LIT
}

/// Any image format Pillow would open, as RGB.
pub fn decode(data: &[u8]) -> Result<RgbImage, String> {
    image::load_from_memory(data)
        .map(|i| i.to_rgb8())
        .map_err(|e| format!("cannot identify image file ({e})"))
}

/// `lit_outside` on decoded pixels: the share of lit pixels outside `box`
/// (x0, y0, x1, y1, inclusive, clipped to the frame). An inverted box is
/// Pillow's `ValueError`, word for word.
pub fn lit_outside_image(img: &RgbImage, b: (i64, i64, i64, i64)) -> Result<f64, String> {
    let (x0, y0, x1, y1) = b;
    if x1 < x0 {
        return Err("x1 must be greater than or equal to x0".into());
    }
    if y1 < y0 {
        return Err("y1 must be greater than or equal to y0".into());
    }
    let (w, h) = (img.width() as i64, img.height() as i64);
    let inside_box = |x: i64, y: i64| x >= x0 && x <= x1 && y >= y0 && y <= y1;
    let mut outside_lit = 0u64;
    for (x, y, p) in img.enumerate_pixels() {
        if lit(p) && !inside_box(x as i64, y as i64) {
            outside_lit += 1;
        }
    }
    let inside = 0.max(x1.min(w - 1) - x0.max(0) + 1) * 0.max(y1.min(h - 1) - y0.max(0) + 1);
    Ok(outside_lit as f64 / 1.max(w * h - inside) as f64)
}

/// `lit_outside`: the same, from an encoded frame.
pub fn lit_outside(data: &[u8], b: (i64, i64, i64, i64)) -> Result<f64, String> {
    lit_outside_image(&decode(data)?, b)
}

/// `check`: refuse a frame lit outside the box by more than `limit`.
pub fn check(data: &[u8], b: (i64, i64, i64, i64), limit: f64) -> Result<(), String> {
    let frac = lit_outside(data, b)?;
    if frac > limit {
        return Err(format!(
            "frame shows content outside the target app ({:.1}% lit); refusing to continue",
            frac * 100.0
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luma_is_pillows_fixed_point() {
        assert_eq!(luma(255, 255, 255), 255);
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(81, 0, 0), 24);
        assert_eq!(luma(82, 0, 0), 25);
        assert_eq!(luma(0, 41, 0), 24);
        assert_eq!(luma(0, 42, 0), 25);
        assert_eq!(luma(0, 0, 214), 24);
        assert_eq!(luma(0, 0, 215), 25);
    }

    #[test]
    fn an_inverted_box_is_pillows_error() {
        let img = RgbImage::new(4, 4);
        assert_eq!(
            lit_outside_image(&img, (3, 0, 2, 3)).unwrap_err(),
            "x1 must be greater than or equal to x0"
        );
        assert_eq!(
            lit_outside_image(&img, (0, 3, 2, 2)).unwrap_err(),
            "y1 must be greater than or equal to y0"
        );
    }
}
