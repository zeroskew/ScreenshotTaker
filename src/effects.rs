//! Effects on the whole image. Each returns the new image and where the old image starts in it.

use crate::doc::{IRect, Pt, pt};
use image::{Rgba, RgbaImage};
use rand::{RngExt, SeedableRng, rngs::StdRng};

/// Box blur, three passes come close to a gaussian. Works on premultiplied or opaque pixels.
pub fn blur(img: &mut RgbaImage, radius: u32) {
    let r = radius as usize;
    if r == 0 || img.width() == 0 || img.height() == 0 {
        return;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut line = vec![[0u8; 4]; w.max(h)];
    let data: &mut [u8] = img;
    for _ in 0..3 {
        for y in 0..h {
            blur_line(data, y * w * 4, 4, w, r, &mut line);
        }
        for x in 0..w {
            blur_line(data, x * 4, w * 4, h, r, &mut line);
        }
    }
}

fn blur_line(data: &mut [u8], start: usize, stride: usize, n: usize, r: usize, line: &mut [[u8; 4]]) {
    for (i, px) in line[..n].iter_mut().enumerate() {
        let o = start + i * stride;
        px.copy_from_slice(&data[o..o + 4]);
    }
    let mut sum = [0u32; 4];
    let at = |i: isize| line[i.clamp(0, n as isize - 1) as usize];
    let ri = r as isize;
    for i in -ri..=ri {
        let p = at(i);
        (0..4).for_each(|c| sum[c] += p[c] as u32);
    }
    let count = (2 * r + 1) as u32;
    for i in 0..n {
        let o = start + i * stride;
        (0..4).for_each(|c| data[o + c] = ((sum[c] + count / 2) / count) as u8);
        let (add, sub) = (at(i as isize + ri + 1), at(i as isize - ri));
        (0..4).for_each(|c| sum[c] = sum[c] + add[c] as u32 - sub[c] as u32);
    }
}

pub fn grayscale(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let l = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000;
        *p = Rgba([l as u8, l as u8, l as u8, p[3]]);
    }
}

pub fn invert(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        *p = Rgba([255 - p[0], 255 - p[1], 255 - p[2], p[3]]);
    }
}

/// Larger (or with negative margins smaller) canvas, new parts are transparent.
pub fn resize_canvas(img: &RgbaImage, margin: i32) -> Option<(RgbaImage, Pt)> {
    let w = img.width() as i32 + 2 * margin;
    let h = img.height() as i32 + 2 * margin;
    if w < 1 || h < 1 {
        return None;
    }
    let mut out = RgbaImage::new(w as u32, h as u32);
    image::imageops::replace(&mut out, img, margin as i64, margin as i64);
    Some((out, pt(margin as f32, margin as f32)))
}

pub fn border(img: &RgbaImage, width: u32, color: [u8; 4]) -> (RgbaImage, Pt) {
    let mut out = RgbaImage::from_pixel(img.width() + 2 * width, img.height() + 2 * width, Rgba(color));
    image::imageops::replace(&mut out, img, width as i64, width as i64);
    (out, pt(width as f32, width as f32))
}

/// Greenshot's drop shadow: size 7, darkness 0.6.
pub fn drop_shadow(img: &RgbaImage) -> (RgbaImage, Pt) {
    const SIZE: u32 = 7;
    const DARKNESS: f32 = 0.6;
    let margin = SIZE * 2;
    let mut out = RgbaImage::new(img.width() + 2 * margin, img.height() + 2 * margin);
    for (x, y, p) in img.enumerate_pixels() {
        out.put_pixel(x + margin, y + margin, Rgba([0, 0, 0, (p[3] as f32 * DARKNESS) as u8]));
    }
    // three passes of a box blur reach three radii
    blur(&mut out, SIZE / 2 + 1);
    image::imageops::overlay(&mut out, img, margin as i64, margin as i64);
    (out, pt(margin as f32, margin as f32))
}

/// Tear all four edges, the teeth are up to 12 pixels deep and about 20 wide.
pub fn torn_edge(img: &RgbaImage, seed: u64) -> (RgbaImage, Pt) {
    const HEIGHT: f32 = 12.0;
    const RANGE: f32 = 20.0;
    let mut rng = StdRng::seed_from_u64(seed);
    let mut edge = |len: u32| -> Vec<f32> {
        let mut depth = Vec::with_capacity(len as usize + RANGE as usize);
        let mut from = rng.random_range(1.0..HEIGHT);
        while depth.len() < len as usize {
            let steps = rng.random_range(RANGE / 4.0..RANGE) as usize;
            let to = rng.random_range(1.0..HEIGHT);
            depth.extend((0..steps).map(|i| from + (to - from) * i as f32 / steps as f32));
            from = to;
        }
        depth
    };
    let (w, h) = img.dimensions();
    let (top, bottom, left, right) = (edge(w), edge(w), edge(h), edge(h));
    let mut out = img.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32, y as f32);
        let inside = (fy + 1.0 - top[x as usize])
            .min(h as f32 - fy - bottom[x as usize])
            .min(fx + 1.0 - left[y as usize])
            .min(w as f32 - fx - right[y as usize]);
        p[3] = (p[3] as f32 * inside.clamp(0.0, 1.0)) as u8;
    }
    drop_shadow(&out)
}

/// The area without the borders of one color, None when there is nothing to crop.
pub fn auto_crop(img: &RgbaImage, difference: u8) -> Option<IRect> {
    let (w, h) = img.dimensions();
    let mut best: Option<IRect> = None;
    // Like Greenshot: try the color of each corner, the one which crops most wins
    for (cx, cy) in [(0, 0), (w.checked_sub(1)?, 0), (0, h.checked_sub(1)?), (w - 1, h - 1)] {
        let c = *img.get_pixel(cx, cy);
        let mut r = IRect::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (x, y, p) in img.enumerate_pixels() {
            if (0..4).any(|i| p[i].abs_diff(c[i]) > difference) {
                let (x, y) = (x as i32, y as i32);
                r = IRect::new(r.l.min(x), r.t.min(y), r.r.max(x + 1), r.b.max(y + 1));
            }
        }
        if !r.is_empty() && best.is_none_or(|b| (r.w() as i64 * r.h() as i64) < b.w() as i64 * b.h() as i64) {
            best = Some(r);
        }
    }
    best.filter(|r| *r != IRect::new(0, 0, w as i32, h as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255; 4]))
    }

    #[test]
    fn auto_crop_finds_the_content() {
        let mut i = white(50, 40);
        assert_eq!(auto_crop(&i, 10), None);
        i.put_pixel(10, 12, Rgba([0, 0, 0, 255]));
        i.put_pixel(20, 30, Rgba([0, 0, 0, 255]));
        // within the tolerance
        i.put_pixel(45, 35, Rgba([250, 250, 250, 255]));
        assert_eq!(auto_crop(&i, 10), Some(IRect::new(10, 12, 21, 31)));
    }

    #[test]
    fn blur_keeps_flat_color_and_spreads_edges() {
        let mut i = white(20, 20);
        blur(&mut i, 4);
        assert!(i.pixels().all(|p| p.0 == [255; 4]));
        i.put_pixel(10, 10, Rgba([0, 0, 0, 255]));
        blur(&mut i, 2);
        assert!(i.get_pixel(10, 10)[0] > 200 && i.get_pixel(11, 10)[0] < 255);
    }

    #[test]
    fn frames_report_where_the_old_image_is() {
        let mut i = white(30, 30);
        i.put_pixel(3, 4, Rgba([1, 2, 3, 255]));
        for (out, o) in [drop_shadow(&i), border(&i, 2, [0, 0, 0, 255]), resize_canvas(&i, 25).unwrap()] {
            assert_eq!(out.get_pixel(3 + o.x as u32, 4 + o.y as u32).0, [1, 2, 3, 255]);
        }
        assert!(resize_canvas(&i, -15).is_none());
        let (torn, o) = torn_edge(&white(60, 60), 1);
        assert_eq!(torn.get_pixel(30 + o.x as u32, 30 + o.y as u32).0, [255; 4]);
        assert!(torn.get_pixel(o.x as u32, o.y as u32)[3] < 255);
    }
}
