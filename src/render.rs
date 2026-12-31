//! Draws the document. The editor and the export use the same code, so the file looks like the screen.

use crate::doc::*;
use crate::effects;
use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style as FontStyle, SwashCache, Weight};
use image::RgbaImage;
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::thread::JoinHandle;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, PremultipliedColorU8, Rect,
    Stroke, Transform,
};

/// Loading the system fonts takes a moment, it's done on a thread while the window opens.
enum Fonts {
    Loading(Option<JoinHandle<FontSystem>>),
    Ready(FontSystem),
}

impl Fonts {
    fn get(&mut self) -> &mut FontSystem {
        if let Fonts::Loading(thread) = self {
            let loaded = thread.take().and_then(|t| t.join().ok());
            *self = Fonts::Ready(loaded.unwrap_or_else(FontSystem::new));
        }
        match self {
            Fonts::Ready(f) => f,
            Fonts::Loading(_) => unreachable!(),
        }
    }
}

pub struct Renderer {
    fonts: Fonts,
    cache: SwashCache,
}

impl Default for Renderer {
    fn default() -> Self {
        Self { fonts: Fonts::Loading(Some(std::thread::spawn(FontSystem::new))), cache: SwashCache::new() }
    }
}

struct Canvas {
    map: Pixmap,
    /// Document pixel at the top left of the map
    origin: Pt,
}

impl Renderer {
    /// The whole document with straight alpha, for files and the clipboard.
    pub fn flatten(&mut self, doc: &Document) -> RgbaImage {
        if doc.objects.is_empty() {
            return (*doc.base).clone();
        }
        let map = self.render(doc, doc.bounds()).expect("document is not empty").0;
        let mut out = RgbaImage::new(map.width(), map.height());
        for (o, p) in out.pixels_mut().zip(map.pixels()) {
            let c = p.demultiply();
            *o = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
        }
        out
    }

    /// Draw at least the area. Returns the pixels (premultiplied) and the area they cover, which is larger when
    /// filters need the pixels around it.
    pub fn render(&mut self, doc: &Document, area: IRect) -> Option<(Pixmap, IRect)> {
        let area = expand_for_filters(doc, area.intersect(&doc.bounds()));
        if area.is_empty() {
            return None;
        }
        // Curves which are cut off come out slightly different, so everything that shows in the area is drawn whole.
        // What only reaches into the rest can be wrong there, and is thrown away with it
        let clip = doc
            .objects
            .iter()
            .map(|o| o.draw_bounds())
            .filter(|b| !b.intersect(&area).is_empty())
            .fold(area, |c, b| c.union(&b))
            .intersect(&doc.bounds());
        let mut c = Canvas {
            map: base_pixels(&doc.base, clip)?,
            origin: pt(clip.l as f32, clip.t as f32),
        };
        for o in &doc.objects {
            if o.inverts() || !o.draw_bounds().intersect(&clip).is_empty() {
                self.object(&mut c, doc, o, clip);
            }
        }
        if clip == area {
            return Some((c.map, area));
        }
        let size = tiny_skia::IntSize::from_wh(area.w() as u32, area.h() as u32)?;
        Some((Pixmap::from_vec(c.read(area).into_raw(), size)?, area))
    }

    fn object(&mut self, c: &mut Canvas, doc: &Document, o: &Object, clip: IRect) {
        let s = &o.style;
        // Lines with an odd width are sharp on the middle of a pixel
        let odd = if s.thickness as i32 % 2 == 1 { 0.5 } else { 0.0 };
        let (min, max) = (o.min() + pt(odd, odd), o.max() + pt(odd, odd));
        match &o.shape {
            Shape::Rect => {
                if let Some(p) = rect_path(min, max) {
                    c.shape(&p, s);
                }
            }
            Shape::Ellipse => {
                if let Some(p) = Rect::from_ltrb(min.x, min.y, max.x, max.y).and_then(PathBuilder::from_oval) {
                    c.shape(&p, s);
                }
            }
            Shape::Line => {
                if let Some(p) = polyline(&[o.a, o.b]) {
                    c.shadowed(s.shadow, |c, color, d| c.stroke(&p, color.unwrap_or(s.line), s.thickness, d));
                }
            }
            Shape::Arrow => {
                if let Some((line, heads)) = arrow_paths(o.a, o.b, s) {
                    c.shadowed(s.shadow, |c, color, d| {
                        let color = color.unwrap_or(s.line);
                        if let Some(line) = &line {
                            c.stroke(line, color, s.thickness, d);
                        }
                        heads.iter().for_each(|h| c.fill(h, color, d));
                    });
                }
            }
            Shape::Freehand(points) => {
                if let Some(p) = smooth(points) {
                    c.shadowed(s.shadow, |c, color, d| c.stroke_round(&p, color.unwrap_or(s.line), s.thickness, d));
                }
            }
            Shape::Text(text) => {
                if let Some(p) = rect_path(min, max) {
                    c.shape(&p, &Style { shadow: s.shadow && s.fill[3] > 0, ..*s });
                }
                self.text(c, o, text, s.font_size, s.bold, s.shadow && s.fill[3] == 0);
            }
            Shape::Bubble { text, tail } => {
                c.bubble(o, *tail);
                self.text(c, o, text, s.font_size, s.bold, false);
            }
            Shape::Step => {
                if let Some(p) = Rect::from_ltrb(min.x, min.y, max.x, max.y).and_then(PathBuilder::from_oval) {
                    c.shape(&p, s);
                }
                let n = doc.step_number(o.id).to_string();
                let size = (max.x - min.x).min(max.y - min.y) * [0.68, 0.58, 0.42][n.len().min(3) - 1];
                self.text(c, o, &n, size, true, false);
            }
            Shape::Image(img) => {
                let area = o.area();
                if area.is_empty() || img.width() == 0 || img.height() == 0 {
                    return;
                }
                if let Some(px) = base_pixels(img, IRect::new(0, 0, img.width() as i32, img.height() as i32)) {
                    let t = Transform::from_scale(area.w() as f32 / img.width() as f32, area.h() as f32 / img.height() as f32)
                        .post_translate(area.l as f32 - c.origin.x, area.t as f32 - c.origin.y);
                    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                    c.map.draw_pixmap(0, 0, px.as_ref(), &paint, t, None);
                }
            }
            Shape::Highlight | Shape::Obfuscate { .. } => {
                let area = if o.inverts() { o.area() } else { o.area().intersect(&clip) };
                if !area.is_empty() || o.inverts() {
                    c.filter(o, area, clip);
                }
                if s.thickness > 0.0
                    && let Some(p) = rect_path(min, max)
                {
                    c.shape(&p, &Style { fill: CLEAR, ..*s });
                }
            }
        }
    }

    fn buffer(&mut self, text: &str, size: f32, bold: bool, italic: bool, width: Option<f32>) -> Buffer {
        let mut buffer = Buffer::new(self.fonts.get(), Metrics::relative(size.max(1.0), 1.2));
        buffer.set_size(width, None);
        let attrs = Attrs::new()
            .family(Family::SansSerif)
            .weight(if bold { Weight::BOLD } else { Weight::NORMAL })
            .style(if italic { FontStyle::Italic } else { FontStyle::Normal });
        let align = width.map(|_| Align::Center);
        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(self.fonts.get(), false);
        buffer
    }

    /// Height of the text when wrapped at the width.
    pub fn text_height(&mut self, text: &str, style: &Style, width: f32) -> f32 {
        let b = self.buffer(text, style.font_size, style.bold, style.italic, Some(width));
        b.layout_runs().last().map_or(0.0, |r| r.line_top + r.line_height)
    }

    /// Text centered in the bounds of the object.
    fn text(&mut self, c: &mut Canvas, o: &Object, text: &str, size: f32, bold: bool, shadow: bool) {
        let (min, max) = (o.min(), o.max());
        if text.is_empty() || max.x - min.x < 1.0 {
            return;
        }
        let mut b = self.buffer(text, size, bold, o.style.italic, Some(max.x - min.x));
        let height = b.layout_runs().last().map_or(0.0, |r| r.line_top + r.line_height);
        let top = min.y + (max.y - min.y - height) / 2.0;
        // Room for glyphs which reach over their line
        let pad = size.ceil() as i32;
        let (w, h) = ((max.x - min.x).ceil() as i32 + 2 * pad, height.ceil() as i32 + 2 * pad);
        let Some(mut layer) = Pixmap::new(w as u32, h as u32) else { return };
        let l = o.style.line;
        let color = cosmic_text::Color::rgba(l[0], l[1], l[2], l[3]);
        {
            let px = layer.pixels_mut();
            b.draw(self.fonts.get(), &mut self.cache, color, |x, y, gw, gh, col| {
                for y in y + pad..y + pad + gh as i32 {
                    for x in x + pad..x + pad + gw as i32 {
                        if x < 0 || y < 0 || x >= w || y >= h || col.a() == 0 {
                            continue;
                        }
                        let dst = &mut px[(y * w + x) as usize];
                        *dst = over(*dst, tiny_skia::ColorU8::from_rgba(col.r(), col.g(), col.b(), col.a()).premultiply());
                    }
                }
            });
        }
        let (x, y) = ((min.x - c.origin.x).round() as i32 - pad, (top - c.origin.y).round() as i32 - pad);
        if shadow {
            let mut dark = layer.clone();
            for p in dark.pixels_mut() {
                *p = PremultipliedColorU8::from_rgba(0, 0, 0, p.alpha()).unwrap();
            }
            for step in 1..=2 {
                let paint = PixmapPaint { opacity: 0.4 / step as f32, ..Default::default() };
                c.map.draw_pixmap(x + step, y + step, dark.as_ref(), &paint, Transform::identity(), None);
            }
        }
        c.map.draw_pixmap(x, y, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
}

fn over(dst: PremultipliedColorU8, src: PremultipliedColorU8) -> PremultipliedColorU8 {
    let k = 255 - src.alpha() as u32;
    let f = |d: u8, s: u8| (s as u32 + (d as u32 * k + 127) / 255).min(255) as u8;
    let a = f(dst.alpha(), src.alpha());
    PremultipliedColorU8::from_rgba(
        f(dst.red(), src.red()).min(a),
        f(dst.green(), src.green()).min(a),
        f(dst.blue(), src.blue()).min(a),
        a,
    )
    .unwrap()
}

fn expand_for_filters(doc: &Document, mut clip: IRect) -> IRect {
    if clip.is_empty() {
        return clip;
    }
    loop {
        let mut next = clip;
        for o in doc.objects.iter().filter(|o| o.is_filter()) {
            if o.inverts() {
                return doc.bounds();
            }
            let area = o.area().intersect(&doc.bounds());
            if !area.is_empty() && !area.intersect(&next).is_empty() {
                next = next.union(&area);
            }
        }
        if next == clip {
            return clip;
        }
        clip = next;
    }
}

fn base_pixels(img: &RgbaImage, r: IRect) -> Option<Pixmap> {
    let mut map = Pixmap::new(r.w() as u32, r.h() as u32)?;
    let (stride, row) = (img.width() as usize * 4, r.w() as usize * 4);
    for (y, dst) in map.data_mut().chunks_exact_mut(row).enumerate() {
        let start = (r.t as usize + y) * stride + r.l as usize * 4;
        dst.copy_from_slice(&img.as_raw()[start..start + row]);
        for p in dst.chunks_exact_mut(4).filter(|p| p[3] != 255) {
            let a = p[3] as u32;
            p[..3].iter_mut().for_each(|v| *v = ((*v as u32 * a + 127) / 255) as u8);
        }
    }
    Some(map)
}

fn rect_path(min: Pt, max: Pt) -> Option<Path> {
    Rect::from_ltrb(min.x, min.y, max.x, max.y).map(PathBuilder::from_rect)
}

fn polyline(points: &[Pt]) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(points[0].x, points[0].y);
    points[1..].iter().for_each(|p| b.line_to(p.x, p.y));
    b.finish()
}

fn smooth(points: &[Pt]) -> Option<Path> {
    let first = *points.first()?;
    let mut b = PathBuilder::new();
    b.move_to(first.x, first.y);
    if points.len() < 3 {
        let last = points[points.len() - 1];
        // A dot, the round caps make it visible
        b.line_to(last.x + if last == first { 0.01 } else { 0.0 }, last.y);
        return b.finish();
    }
    for w in points[1..].windows(2) {
        let mid = pt((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
        b.quad_to(w[0].x, w[0].y, mid.x, mid.y);
    }
    let last = points[points.len() - 1];
    b.line_to(last.x, last.y);
    b.finish()
}

/// Heads are 4 line widths wide and 6 long, like Greenshot's.
fn arrow_paths(a: Pt, b: Pt, s: &Style) -> Option<(Option<Path>, Vec<Path>)> {
    let len = (b - a).len();
    if len < 0.5 || s.thickness <= 0.0 {
        return None;
    }
    let u = pt((b.x - a.x) / len, (b.y - a.y) / len);
    let count = match s.heads {
        Heads::None => 0.0,
        Heads::Both => 2.0,
        _ => 1.0,
    };
    // Short arrows get smaller heads
    let head = if count > 0.0 { (s.thickness * 6.0).min(len / count) } else { 0.0 };
    let half = head / 3.0;
    let mut heads = Vec::new();
    let (mut from, mut to) = (a, b);
    let mut add = |tip: Pt, u: Pt| {
        let back = pt(tip.x - u.x * head, tip.y - u.y * head);
        let mut p = PathBuilder::new();
        p.move_to(tip.x, tip.y);
        p.line_to(back.x - u.y * half, back.y + u.x * half);
        p.line_to(back.x + u.y * half, back.y - u.x * half);
        p.close();
        heads.extend(p.finish());
        // The line reaches a bit into the head, so there's no gap
        pt(back.x + u.x * 0.5, back.y + u.y * 0.5)
    };
    if matches!(s.heads, Heads::End | Heads::Both) {
        to = add(b, u);
    }
    if matches!(s.heads, Heads::Start | Heads::Both) {
        from = add(a, pt(-u.x, -u.y));
    }
    let visible = (to.x - from.x) * u.x + (to.y - from.y) * u.y > 0.0;
    Some((if visible { polyline(&[from, to]) } else { None }, heads))
}

fn round_rect(min: Pt, max: Pt, r: f32) -> Option<Path> {
    if r <= 0.5 {
        return rect_path(min, max);
    }
    const K: f32 = 0.447_715; // 1 - 4/3 * (sqrt(2) - 1)
    let k = r * K;
    let mut b = PathBuilder::new();
    b.move_to(min.x + r, min.y);
    b.line_to(max.x - r, min.y);
    b.cubic_to(max.x - k, min.y, max.x, min.y + k, max.x, min.y + r);
    b.line_to(max.x, max.y - r);
    b.cubic_to(max.x, max.y - k, max.x - k, max.y, max.x - r, max.y);
    b.line_to(min.x + r, max.y);
    b.cubic_to(min.x + k, max.y, min.x, max.y - k, min.x, max.y - r);
    b.line_to(min.x, min.y + r);
    b.cubic_to(min.x, min.y + k, min.x + k, min.y, min.x + r, min.y);
    b.close();
    b.finish()
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
    p
}

impl Canvas {
    fn transform(&self, d: f32) -> Transform {
        Transform::from_translate(d - self.origin.x, d - self.origin.y)
    }

    fn stroke_with(&mut self, p: &Path, c: Rgba, width: f32, d: f32, cap: LineCap, join: LineJoin, mask: Option<&Mask>) {
        if width > 0.0 && c[3] > 0 {
            let stroke = Stroke { width, line_cap: cap, line_join: join, ..Default::default() };
            self.map.stroke_path(p, &paint(c), &stroke, self.transform(d), mask);
        }
    }
    fn stroke(&mut self, p: &Path, c: Rgba, width: f32, d: f32) {
        self.stroke_with(p, c, width, d, LineCap::Butt, LineJoin::Miter, None);
    }
    fn stroke_round(&mut self, p: &Path, c: Rgba, width: f32, d: f32) {
        self.stroke_with(p, c, width, d, LineCap::Round, LineJoin::Round, None);
    }
    fn fill(&mut self, p: &Path, c: Rgba, d: f32) {
        if c[3] > 0 {
            self.map.fill_path(p, &paint(c), FillRule::Winding, self.transform(d), None);
        }
    }

    /// Greenshot's shadow: five fading copies, each a pixel further. Then the shape itself, with None as color.
    fn shadowed(&mut self, shadow: bool, mut draw: impl FnMut(&mut Canvas, Option<Rgba>, f32)) {
        if shadow {
            for step in 0..5u8 {
                draw(self, Some([0, 0, 0, 100 - 20 * step]), step as f32);
            }
        }
        draw(self, None, 0.0);
    }

    fn shape(&mut self, p: &Path, s: &Style) {
        self.shadowed(s.shadow, |c, color, d| {
            if s.fill[3] > 0 {
                c.fill(p, color.unwrap_or(s.fill), d);
            }
            c.stroke(p, color.unwrap_or(s.line), s.thickness, d);
        });
    }

    fn mask_without(&self, p: &Path) -> Option<Mask> {
        let mut m = Mask::new(self.map.width(), self.map.height())?;
        m.fill_path(p, FillRule::Winding, true, self.transform(0.0));
        m.invert();
        Some(m)
    }

    fn bubble(&mut self, o: &Object, tip: Pt) {
        let s = &o.style;
        let (min, max) = (o.min(), o.max());
        let (w, h) = (max.x - min.x, max.y - min.y);
        // Greenshot passes its corner size of up to 30 as the diameter of the arcs
        let r = (w.min(h) / 2.0 - s.thickness).clamp(0.0, 30.0) / 2.0;
        let Some(body) = round_rect(min, max, r) else { return };
        let center = o.center();
        let d = tip - center;
        let len = d.len();
        let half = ((w + h) / 20.0).min(w / 2.0).min(h / 2.0);
        let mut tail = None;
        if len > 1.0 && half > 0.0 {
            let n = pt(-d.y / len * half, d.x / len * half);
            let mut b = PathBuilder::new();
            b.move_to(center.x + n.x, center.y + n.y);
            b.line_to(center.x - n.x, center.y - n.y);
            b.line_to(tip.x, tip.y);
            b.close();
            tail = b.finish();
        }
        let outside_body = self.mask_without(&body);
        let outside_tail = tail.as_ref().and_then(|t| self.mask_without(t));
        self.shadowed(s.shadow, |c, color, d| {
            // Shadows are drawn where the bubble itself is not, else a clear fill would show them
            let shadow = color.is_some();
            let line = color.unwrap_or(s.line);
            if !shadow {
                c.fill(&body, s.fill, d);
                if let (Some(t), Some(m)) = (&tail, &outside_body)
                    && s.fill[3] > 0
                {
                    let tr = c.transform(d);
                    c.map.fill_path(t, &paint(s.fill), FillRule::Winding, tr, Some(m));
                }
            }
            if let Some(t) = &tail {
                c.stroke_with(t, line, s.thickness, d, LineCap::Butt, LineJoin::Miter, outside_body.as_ref());
            }
            c.stroke_with(&body, line, s.thickness, d, LineCap::Butt, LineJoin::Miter, outside_tail.as_ref());
        });
    }

    fn read(&self, r: IRect) -> RgbaImage {
        let (ox, oy) = (self.origin.x as i32, self.origin.y as i32);
        let stride = self.map.width() as usize * 4;
        let row = r.w() as usize * 4;
        let mut out = Vec::with_capacity(row * r.h() as usize);
        for y in r.t..r.b {
            let start = (y - oy) as usize * stride + (r.l - ox) as usize * 4;
            out.extend_from_slice(&self.map.data()[start..start + row]);
        }
        RgbaImage::from_raw(r.w() as u32, r.h() as u32, out).expect("size matches")
    }

    /// Write the image back, except for the pixels in `keep`.
    fn write(&mut self, img: &RgbaImage, r: IRect, keep: Option<IRect>) {
        let (ox, oy) = (self.origin.x as i32, self.origin.y as i32);
        let w = self.map.width() as i32;
        let data = self.map.data_mut();
        for (x, y, p) in img.enumerate_pixels() {
            let (x, y) = (x as i32 + r.l, y as i32 + r.t);
            if keep.is_some_and(|k| k.contains(x, y)) {
                continue;
            }
            let i = (((y - oy) * w + x - ox) * 4) as usize;
            data[i..i + 4].copy_from_slice(&p.0);
        }
    }

    fn filter(&mut self, o: &Object, area: IRect, clip: IRect) {
        let s = &o.style;
        match o.shape {
            Shape::Obfuscate { seed } => {
                let mut img = self.read(area);
                match s.obfuscate {
                    Obfuscate::Pixelize => pixelize(&mut img, s.strength, seed),
                    Obfuscate::Blur => effects::blur(&mut img, s.strength),
                }
                self.write(&img, area, None);
            }
            Shape::Highlight => match s.highlight {
                Highlight::Text => {
                    let mut img = self.read(area);
                    for p in img.pixels_mut() {
                        let a = p[3] as u32;
                        (0..3).for_each(|i| p[i] = p[i].min((s.fill[i] as u32 * a / 255) as u8));
                    }
                    self.write(&img, area, None);
                }
                Highlight::Area => {
                    let mut img = self.read(clip);
                    effects::blur(&mut img, 3);
                    img.pixels_mut().for_each(|p| (0..3).for_each(|i| p[i] = (p[i] as u32 * 9 / 10) as u8));
                    self.write(&img, clip, Some(area));
                }
                Highlight::Grayscale => {
                    let mut img = self.read(clip);
                    effects::grayscale(&mut img);
                    self.write(&img, clip, Some(area));
                }
                Highlight::Magnify => {
                    let img = self.read(area);
                    let (w, h) = img.dimensions();
                    let part = image::imageops::crop_imm(&img, w / 4, h / 4, w.div_ceil(2), h.div_ceil(2)).to_image();
                    let big = image::imageops::resize(&part, w, h, image::imageops::FilterType::CatmullRom);
                    self.write(&clamp_premultiplied(big), area, None);
                }
            },
            _ => {}
        }
    }
}

fn clamp_premultiplied(mut img: RgbaImage) -> RgbaImage {
    for p in img.pixels_mut() {
        (0..3).for_each(|i| p[i] = p[i].min(p[3]));
    }
    img
}

/// Greenshot's pixelize: blocks of random size with random noise, so the original can't be found by pixelizing
/// candidate texts and comparing the blocks.
fn pixelize(img: &mut RgbaImage, size: u32, seed: u64) {
    let (w, h) = img.dimensions();
    let size = size.min(w).min(h) as i32;
    if size <= 1 {
        return;
    }
    let mut rng = StdRng::seed_from_u64(seed);
    let jitter = (size / 3).max(1);
    let cuts = |rng: &mut StdRng, len: u32| {
        let mut v = vec![0u32];
        let mut at = 0;
        while at < len {
            at = (at + (size + rng.random_range(-jitter..=jitter)).max(2) as u32).min(len);
            v.push(at);
        }
        v
    };
    for ys in cuts(&mut rng, h).windows(2) {
        for xs in cuts(&mut rng, w).windows(2) {
            let (mut sum, mut lo, mut hi) = ([0u32; 4], [255u8; 3], [0u8; 3]);
            for y in ys[0]..ys[1] {
                for x in xs[0]..xs[1] {
                    let p = img.get_pixel(x, y).0;
                    (0..4).for_each(|i| sum[i] += p[i] as u32);
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
            }
            let count = (ys[1] - ys[0]) * (xs[1] - xs[0]);
            let avg = sum.map(|s| (s / count) as i32);
            // Flat areas stay flat
            let spread = (0..3).map(|i| hi[i] - lo[i]).max().unwrap_or(0);
            let scale = (spread as f32 / 32.0).min(1.0);
            let (bn, pn) = ((12.0 * scale).round() as i32, (3.0 * scale).round() as i32);
            let block: [i32; 3] = std::array::from_fn(|_| rng.random_range(-bn..=bn));
            for y in ys[0]..ys[1] {
                for x in xs[0]..xs[1] {
                    let p = img.get_pixel_mut(x, y);
                    for i in 0..3 {
                        p[i] = (avg[i] + block[i] + rng.random_range(-pn..=pn)).clamp(0, avg[3]) as u8;
                    }
                    p[3] = avg[3] as u8;
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Stripes, so filters have something to change
    pub fn sample(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            if y % 24 < 12 && (x / 3 + y / 5) % 2 == 0 {
                image::Rgba([30, 60, 90, 255])
            } else {
                image::Rgba([240, 240, 235, 255])
            }
        })
    }

    pub fn demo() -> Document {
        let mut d = Document::new(sample(640, 400));
        let mut add = |tool: Tool, a: Pt, b: Pt, f: &dyn Fn(&mut Object)| {
            let id = d.new_id();
            let mut o = Object::new(id, tool, a, Style::for_tool(tool)).unwrap();
            if tool != Tool::Step {
                o.b = b;
            }
            f(&mut o);
            d.objects.push(o);
        };
        add(Tool::Rect, pt(20.0, 20.0), pt(140.0, 90.0), &|_| {});
        add(Tool::Ellipse, pt(160.0, 20.0), pt(280.0, 90.0), &|o| o.style.fill = [0, 160, 0, 120]);
        add(Tool::Arrow, pt(300.0, 90.0), pt(400.0, 30.0), &|o| o.style.thickness = 4.0);
        add(Tool::Line, pt(420.0, 30.0), pt(500.0, 90.0), &|_| {});
        add(Tool::Freehand, pt(520.0, 60.0), pt(520.0, 60.0), &|o| {
            (0..60).for_each(|i| o.push_point(pt(520.0 + i as f32 * 1.6, 60.0 + 20.0 * (i as f32 / 5.0).sin())))
        });
        add(Tool::Text, pt(20.0, 110.0), pt(220.0, 160.0), &|o| {
            o.style.font_size = 24.0;
            *o.text_mut().unwrap() = "Text, Текст 日本".into();
        });
        add(Tool::Bubble, pt(260.0, 120.0), pt(420.0, 180.0), &|o| {
            o.shape = Shape::Bubble { text: "Look here".into(), tail: pt(240.0, 230.0) }
        });
        (0..12).for_each(|i| add(Tool::Step, pt(460.0 + (i % 5) as f32 * 36.0, 120.0 + (i / 5) as f32 * 36.0), pt(0.0, 0.0), &|_| {}));
        add(Tool::Highlight, pt(20.0, 250.0), pt(160.0, 290.0), &|_| {});
        add(Tool::Obfuscate, pt(180.0, 250.0), pt(320.0, 310.0), &|_| {});
        add(Tool::Obfuscate, pt(340.0, 250.0), pt(480.0, 310.0), &|o| o.style.obfuscate = Obfuscate::Blur);
        add(Tool::Highlight, pt(500.0, 250.0), pt(620.0, 330.0), &|o| o.style.highlight = Highlight::Magnify);
        d
    }

    #[test]
    fn partial_render_equals_the_full_one() {
        let d = demo();
        let mut r = Renderer::default();
        let (full, _) = r.render(&d, d.bounds()).unwrap();
        for area in [IRect::new(30, 30, 90, 80), IRect::new(200, 140, 420, 260), IRect::new(300, 280, 520, 390)] {
            let (part, at) = r.render(&d, area).unwrap();
            assert_eq!(at.intersect(&area), area);
            for y in area.t..area.b {
                for x in area.l..area.r {
                    let a = full.pixel(x as u32, y as u32).unwrap();
                    let b = part.pixel((x - at.l) as u32, (y - at.t) as u32).unwrap();
                    let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
                    assert!(near(a.red(), b.red()) && near(a.green(), b.green()) && near(a.blue(), b.blue()), "{area:?} {x},{y}: {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn draws_everything_inside_its_bounds() {
        let mut r = Renderer::default();
        let demo = demo();
        for o in demo.objects.iter().filter(|o| !o.inverts()) {
            let mut d = Document::new(sample(640, 400));
            d.objects.push(o.clone());
            let out = r.flatten(&d);
            let b = o.draw_bounds();
            let mut changed = 0;
            for (x, y, p) in out.enumerate_pixels() {
                if p != d.base.get_pixel(x, y) {
                    assert!(b.contains(x as i32, y as i32), "{:?} drew at {x},{y} outside {b:?}", o.tool());
                    changed += 1;
                }
            }
            assert!(changed > 50, "{:?} drew nothing", o.tool());
        }
    }

    #[test]
    fn area_highlight_leaves_the_area_alone() {
        let mut d = Document::new(sample(100, 100));
        let id = d.new_id();
        let mut o = Object::new(id, Tool::Highlight, pt(20.0, 20.0), Style::for_tool(Tool::Highlight)).unwrap();
        o.b = pt(60.0, 60.0);
        o.style.highlight = Highlight::Area;
        d.objects.push(o);
        let out = Renderer::default().flatten(&d);
        assert_eq!(out.get_pixel(40, 40), d.base.get_pixel(40, 40));
        assert_ne!(out.get_pixel(80, 80), d.base.get_pixel(80, 80));
    }

    /// Writes a picture to look at: cargo test demo_picture -- --ignored
    #[test]
    #[ignore]
    fn demo_picture() {
        let out = std::env::var("SCREENSHOTTAKER_TEST_OUT").expect("SCREENSHOTTAKER_TEST_OUT is a folder");
        Renderer::default().flatten(&demo()).save(format!("{out}/demo.png")).unwrap();
    }
}
