//! The icon of the program: a camera between two corners of a selection.
//! `packaging/linux/local.ScreenshotTaker.camera.svg` is the same drawing, change both. Then write the icon of the exe again:
//! `cargo test write_ico -- --ignored`

use eframe::egui::IconData;
use tiny_skia::*;

pub fn icon(size: u32) -> IconData {
    let mut map = Pixmap::new(size, size).expect("size is fine");
    // Drawn on 32 x 32
    let scale = Transform::from_scale(size as f32 / 32.0, size as f32 / 32.0);
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let stops = vec![
        GradientStop::new(0.0, Color::from_rgba8(0x3d, 0x8b, 0xff, 255)),
        GradientStop::new(1.0, Color::from_rgba8(0x14, 0x50, 0xd8, 255)),
    ];
    let (from, to) = (Point::from_xy(16.0, 0.0), Point::from_xy(16.0, 32.0));
    let blue = LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()).expect("valid gradient");
    let white = Shader::SolidColor(Color::WHITE);

    paint.shader = blue.clone();
    map.fill_path(&rounded(0.0, 0.0, 32.0, 32.0, 7.0), &paint, FillRule::Winding, scale, None);

    paint.shader = white;
    let mut b = PathBuilder::new();
    // Top left, and the same turned around the center
    for (o, d) in [(0.0, 1.0), (32.0, -1.0)] {
        let at = |v: f32| o + d * v;
        b.move_to(at(5.5), at(12.5));
        b.line_to(at(5.5), at(8.5));
        b.quad_to(at(5.5), at(5.5), at(8.5), at(5.5));
        b.line_to(at(12.5), at(5.5));
    }
    let stroke = Stroke { width: 2.5, line_cap: LineCap::Round, ..Default::default() };
    map.stroke_path(&b.finish().expect("valid path"), &paint, &stroke, scale, None);
    for path in [rounded(8.5, 11.5, 15.0, 11.0, 2.0), rounded(12.5, 9.5, 7.0, 5.0, 1.5)] {
        map.fill_path(&path, &paint, FillRule::Winding, scale, None);
    }

    paint.shader = blue;
    let lens = PathBuilder::from_circle(16.0, 16.75, 3.25).expect("valid circle");
    map.fill_path(&lens, &paint, FillRule::Winding, scale, None);

    let rgba = map.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect();
    IconData { rgba, width: size, height: size }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    // Distance of the control points from the corner, for a quarter of a circle
    let c = r * 0.4477;
    let (x2, y2) = (x + w, y + h);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x2 - r, y);
    b.cubic_to(x2 - c, y, x2, y + c, x2, y + r);
    b.line_to(x2, y2 - r);
    b.cubic_to(x2, y2 - c, x2 - c, y2, x2 - r, y2);
    b.line_to(x + r, y2);
    b.cubic_to(x + c, y2, x, y2 - c, x, y2 - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + c, x + c, y, x + r, y);
    b.close();
    b.finish().expect("valid path")
}

#[cfg(test)]
mod tests {
    use image::{ExtendedColorType, codecs::ico::{IcoEncoder, IcoFrame}};

    /// Not a check: writes the icon of the exe.
    #[test]
    #[ignore]
    fn write_ico() {
        let frames: Vec<_> = [16, 20, 24, 32, 40, 48, 64, 128, 256]
            .map(|n| IcoFrame::as_png(&super::icon(n).rgba, n, n, ExtendedColorType::Rgba8).unwrap())
            .into();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/windows/ScreenshotTaker.ico");
        IcoEncoder::new(std::fs::File::create(path).unwrap()).encode_images(&frames).unwrap();
    }
}
