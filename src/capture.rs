//! Takes the pictures.

use crate::doc::IRect;
use anyhow::Result;
#[cfg(windows)]
use anyhow::{Context, bail};
use image::RgbaImage;

/// One picture of all screens.
pub struct Desktop {
    pub image: RgbaImage,
    /// Screen coordinates of the picture, in pixels. The left and top are negative with a monitor left of the main one.
    pub bounds: IRect,
    pub monitors: Vec<IRect>,
    /// Top window first
    pub windows: Vec<WindowInfo>,
}

/// The picture of the mouse pointer.
pub struct Pointer {
    /// Of its top left corner, in screen coordinates
    pub x: i32,
    pub y: i32,
    pub width: i32,
    /// Premultiplied RGBA. Transparent but not black pixels invert what is below, some text cursors have them
    pub pixels: Vec<[u8; 4]>,
}

impl Pointer {
    pub fn stamp(&self, image: &mut RgbaImage, bounds: IRect) {
        for (i, c) in self.pixels.iter().enumerate() {
            let (x, y) = (self.x + i as i32 % self.width - bounds.l, self.y + i as i32 / self.width - bounds.t);
            let Some(p) = image.get_pixel_mut_checked(x.max(-1) as u32, y.max(-1) as u32) else { continue };
            for k in 0..3 {
                p[k] = if c[3] == 0 {
                    p[k] ^ c[k]
                } else {
                    (c[k] as u32 + (p[k] as u32 * (255 - c[3] as u32) + 127) / 255).min(255) as u8
                };
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub rect: IRect,
    pub title: String,
    pub focused: bool,
}

#[cfg(windows)]
fn window(w: &xcap::Window) -> Option<WindowInfo> {
    if w.is_minimized().unwrap_or(false) {
        return None;
    }
    let (x, y) = (w.x().ok()?, w.y().ok()?);
    let rect = IRect::new(x, y, x + w.width().ok()? as i32, y + w.height().ok()? as i32);
    if rect.w() < 5 || rect.h() < 5 {
        return None;
    }
    Some(WindowInfo {
        rect,
        title: w.title().unwrap_or_default(),
        focused: w.is_focused().unwrap_or(false),
    })
}

impl Desktop {
    /// The monitor with the mouse: a window can't cover several monitors on Wayland.
    #[cfg(target_os = "linux")]
    pub fn capture(mouse: bool) -> Result<Desktop> {
        let (part, windows) = crate::capture_linux::screen(mouse)?;
        Ok(Self::assemble(vec![part], windows))
    }

    /// Only a picture, for example of one window.
    #[cfg(any(test, target_os = "linux"))]
    pub fn from_image(image: RgbaImage, windows: Vec<WindowInfo>) -> Desktop {
        let bounds = IRect::new(0, 0, image.width() as i32, image.height() as i32);
        Self::assemble(vec![(bounds, image)], windows)
    }

    #[cfg(windows)]
    pub fn capture(mouse: bool) -> Result<Desktop> {
        let pointer = mouse.then(crate::platform::pointer).flatten();
        // The windows first: they should match the picture, and listing them is quick
        let windows = xcap::Window::all().map(|l| l.iter().filter_map(window).collect()).unwrap_or_default();
        let mut parts = Vec::new();
        for m in xcap::Monitor::all().context("can't list the monitors")? {
            let img = m.capture_image().context("can't capture the screen")?;
            let (x, y) = (m.x()?, m.y()?);
            parts.push((IRect::new(x, y, x + img.width() as i32, y + img.height() as i32), img));
        }
        if parts.is_empty() {
            bail!("no monitor found");
        }
        let mut desktop = Self::assemble(parts, windows);
        if let Some(p) = pointer {
            p.stamp(&mut desktop.image, desktop.bounds);
        }
        Ok(desktop)
    }

    fn assemble(mut parts: Vec<(IRect, RgbaImage)>, windows: Vec<WindowInfo>) -> Desktop {
        let monitors: Vec<IRect> = parts.iter().map(|p| p.0).collect();
        let bounds = monitors.iter().fold(IRect::default(), |a, m| a.union(m));
        let mut image = if parts.len() == 1 {
            parts.pop().unwrap().1
        } else {
            let mut all = RgbaImage::from_pixel(bounds.w() as u32, bounds.h() as u32, image::Rgba([0, 0, 0, 255]));
            for (r, img) in &parts {
                image::imageops::replace(&mut all, img, (r.l - bounds.l) as i64, (r.t - bounds.t) as i64);
            }
            all
        };
        image.pixels_mut().for_each(|p| p[3] = 255);
        Desktop { image, bounds, monitors, windows }
    }

    /// Cut out an area given in screen coordinates.
    pub fn cut(&self, r: IRect) -> Option<RgbaImage> {
        let r = r.intersect(&self.bounds).offset(-self.bounds.l, -self.bounds.t);
        if r.is_empty() {
            return None;
        }
        Some(image::imageops::crop_imm(&self.image, r.l as u32, r.t as u32, r.w() as u32, r.h() as u32).to_image())
    }

    pub fn window_at(&self, x: i32, y: i32) -> Option<&WindowInfo> {
        self.windows.iter().find(|w| w.rect.contains(x, y))
    }

    pub fn active_window(&self) -> Option<&WindowInfo> {
        self.windows.iter().find(|w| w.focused)
    }

    pub fn monitor_at(&self, x: i32, y: i32) -> IRect {
        self.monitors.iter().copied().find(|m| m.contains(x, y)).unwrap_or(self.monitors[0])
    }

    /// The title of the window which covers the middle of the area, for the file name.
    pub fn title_for(&self, r: IRect) -> String {
        self.window_at((r.l + r.r) / 2, (r.t + r.b) / 2).map(|w| w.title.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_left_of_the_main_one() {
        let px = |c| image::Rgba([c, c, c, 0]);
        let d = Desktop::assemble(
            vec![
                (IRect::new(0, 0, 10, 10), RgbaImage::from_pixel(10, 10, px(1))),
                (IRect::new(-6, 2, 0, 8), RgbaImage::from_pixel(6, 6, px(2))),
            ],
            vec![],
        );
        assert_eq!(d.bounds, IRect::new(-6, 0, 10, 10));
        let cut = d.cut(IRect::new(-1, 3, 1, 4)).unwrap();
        assert_eq!((cut.get_pixel(0, 0).0, cut.get_pixel(1, 0).0), ([2, 2, 2, 255], [1, 1, 1, 255]));
        assert!(d.cut(IRect::new(50, 50, 60, 60)).is_none());
        assert_eq!(d.monitor_at(-3, 5), IRect::new(-6, 2, 0, 8));
    }

    #[test]
    fn pointer_over_the_edge() {
        let mut img = RgbaImage::from_pixel(3, 2, image::Rgba([200, 100, 0, 255]));
        // Black, half white, inverted, nothing
        let pixels = vec![[0, 0, 0, 255], [128, 128, 128, 128], [255, 255, 255, 0], [0, 0, 0, 0]];
        Pointer { x: 11, y: 20, width: 2, pixels }.stamp(&mut img, IRect::new(10, 20, 13, 22));
        let at = |x, y| img.get_pixel(x, y).0;
        assert_eq!([at(1, 0), at(2, 0), at(1, 1), at(2, 1)], [[0, 0, 0, 255], [228, 178, 128, 255], [55, 155, 255, 255], [200, 100, 0, 255]]);
        Pointer { x: 9, y: 19, width: 1, pixels: vec![[0, 0, 0, 255]] }.stamp(&mut img, IRect::new(10, 20, 13, 22));
        assert_eq!(img.get_pixel(0, 0).0, [200, 100, 0, 255]);
    }
}
