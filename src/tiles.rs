//! A picture of any size as textures: graphics cards limit how large one texture can be.

use crate::doc::IRect;
use eframe::egui::{
    self, Color32, ColorImage, Context, Painter, Pos2, Rect, TextureFilter, TextureHandle, TextureOptions, pos2,
};

pub struct Tiles {
    tiles: Vec<(IRect, TextureHandle)>,
    options: TextureOptions,
}

impl Tiles {
    pub fn new(ctx: &Context, size: (u32, u32), smooth: bool) -> Tiles {
        let options = TextureOptions {
            magnification: TextureFilter::Nearest,
            minification: if smooth { TextureFilter::Linear } else { TextureFilter::Nearest },
            mipmap_mode: smooth.then_some(TextureFilter::Linear),
            ..Default::default()
        };
        let max = ctx.input(|i| i.max_texture_side).clamp(1024, 16384) as u32;
        let mut tiles = Vec::new();
        for t in (0..size.1).step_by(max as usize) {
            for l in (0..size.0).step_by(max as usize) {
                let r = IRect::new(l as i32, t as i32, (l + max).min(size.0) as i32, (t + max).min(size.1) as i32);
                let empty = ColorImage::filled([r.w() as usize, r.h() as usize], Color32::TRANSPARENT);
                tiles.push((r, ctx.load_texture("tile", empty, options)));
            }
        }
        Tiles { tiles, options }
    }

    /// Replace a part. The pixels are premultiplied RGBA and cover the area.
    pub fn update(&mut self, pixels: &[u8], area: IRect) {
        for (r, tex) in &mut self.tiles {
            let part = r.intersect(&area);
            if part.is_empty() {
                continue;
            }
            let size = [part.w() as usize, part.h() as usize];
            let image = if part == area {
                ColorImage::from_rgba_premultiplied(size, pixels)
            } else {
                let stride = area.w() as usize * 4;
                let mut data = Vec::with_capacity(size[0] * size[1] * 4);
                for y in part.t..part.b {
                    let start = (y - area.t) as usize * stride + (part.l - area.l) as usize * 4;
                    data.extend_from_slice(&pixels[start..start + size[0] * 4]);
                }
                ColorImage::from_rgba_premultiplied(size, &data)
            };
            if part == *r {
                tex.set(image, self.options);
            } else {
                tex.set_partial([(part.l - r.l) as usize, (part.t - r.t) as usize], image, self.options);
            }
        }
    }

    pub fn paint(&self, painter: &Painter, to_screen: impl Fn(f32, f32) -> Pos2) {
        for (r, tex) in &self.tiles {
            let rect = Rect::from_two_pos(to_screen(r.l as f32, r.t as f32), to_screen(r.r as f32, r.b as f32));
            if rect.intersects(painter.clip_rect()) {
                painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
        }
    }
}
