//! Takes the pictures on Linux: from KWin (KDE), with the portal (other desktops with Wayland) or from X11.

use crate::{capture::{Pointer, WindowInfo}, doc::IRect, platform::wayland};
use anyhow::{Context, Result, bail};
use image::RgbaImage;
use std::{collections::HashMap, io::Read, path::PathBuf};
use zbus::wire::{Fd, OwnedVariant, Variant};

type Part = (IRect, RgbaImage);

/// The monitor with the mouse, and the windows if the system tells them (X11 only).
pub fn screen(mouse: bool) -> Result<(Part, Vec<WindowInfo>)> {
    if !wayland() {
        return x11(mouse);
    }
    let image = match kwin("CaptureActiveScreen", None, mouse) {
        Ok(i) => i.context("cancelled")?,
        // Another desktop, or ScreenshotTaker isn't installed: KWin looks for its .desktop file
        Err(e) => {
            eprintln!("ScreenshotTaker: KWin: {e:#}, asking the portal");
            portal()?
        }
    };
    Ok(((IRect::new(0, 0, image.width() as i32, image.height() as i32), image), Vec::new()))
}

/// The picture of the active window, or of one the user clicks. None when the user cancels.
/// Wayland doesn't tell where windows are, so KWin does this. Fails on other desktops.
pub fn window(pick: bool, mouse: bool) -> Result<Option<RgbaImage>> {
    if pick { kwin("CaptureInteractive", Some(0), mouse) } else { kwin("CaptureActiveWindow", None, mouse) }.context("This desktop can't capture single windows")
}

fn kwin(method: &str, kind: Option<u32>, mouse: bool) -> Result<Option<RgbaImage>> {
    let (mut pipe, writer) = std::io::pipe()?;
    // It has to be read while KWin writes, the pipe is small
    let data = std::thread::spawn(move || {
        let mut v = Vec::new();
        pipe.read_to_end(&mut v).map(|_| v)
    });
    let reply = zbus::block_on(async {
        let bus = zbus::Connection::session().await?;
        let options: HashMap<&str, Variant> =
            [("native-resolution", Variant::from(true)), ("include-cursor", mouse.into()), ("include-decoration", true.into()), ("include-shadow", false.into())].into();
        let (path, interface) = ("/org/kde/KWin/ScreenShot2", Some("org.kde.KWin.ScreenShot2"));
        let fd = Fd::from(&writer);
        let r = match kind {
            Some(k) => bus.call_method(Some("org.kde.KWin"), path, interface, method, &(k, options, fd)).await,
            None => bus.call_method(Some("org.kde.KWin"), path, interface, method, &(options, fd)).await,
        };
        r?.body().deserialize::<HashMap<String, OwnedVariant>>()
    });
    // Else the reader waits forever
    drop(writer);
    let reply = match reply {
        Ok(r) => r,
        Err(zbus::Error::MethodError(name, ..)) if name.ends_with("Error.Cancelled") => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let number = |k: &str| reply.get(k).and_then(|v| u32::try_from(v).ok()).with_context(|| format!("no {k} in the reply"));
    let data = data.join().map_err(|_| anyhow::anyhow!("can't read the picture"))??;
    Ok(Some(from_qimage(&data, number("width")?, number("height")?, number("stride")?, number("format")?)?))
}

/// The formats of QImage with 8 bits per color.
fn from_qimage(data: &[u8], w: u32, h: u32, stride: u32, format: u32) -> Result<RgbaImage> {
    let (bgr, opaque, premultiplied) = match format {
        4 => (true, true, false),
        5 => (true, false, false),
        6 => (true, false, true),
        16 => (false, true, false),
        17 => (false, false, false),
        18 => (false, false, true),
        f => bail!("unknown picture format {f}"),
    };
    let (row, stride) = (w as usize * 4, stride as usize);
    if w == 0 || h == 0 || stride < row || data.len() < stride * (h as usize - 1) + row {
        bail!("the picture is incomplete");
    }
    let mut out = Vec::with_capacity(row * h as usize);
    for line in data.chunks(stride).take(h as usize) {
        for p in line[..row].chunks_exact(4) {
            let (r, g, b, a) = if bgr { (p[2], p[1], p[0], p[3]) } else { (p[0], p[1], p[2], p[3]) };
            let full = |c: u8| if premultiplied && a > 0 && a < 255 { (c as u32 * 255 / a as u32).min(255) as u8 } else { c };
            out.extend_from_slice(&[full(r), full(g), full(b), if opaque { 255 } else { a }]);
        }
    }
    RgbaImage::from_raw(w, h, out).context("the picture is incomplete")
}

/// All monitors in one picture, without the mouse pointer. The desktop may ask the user the first time.
fn portal() -> Result<RgbaImage> {
    let uri = zbus::block_on(async {
        crate::platform::register().await;
        let r = ashpd::desktop::screenshot::Screenshot::request().interactive(false).modal(false).send().await?;
        anyhow::Ok(r.response()?.uri().as_str().to_string())
    })
    .context("The desktop didn't allow the screenshot")?;
    let path = uri_path(&uri).context("no file in the reply of the desktop")?;
    let image = image::open(&path).with_context(|| format!("can't open {}", path.display()))?.to_rgba8();
    // The desktop made it only for us, some leave it in the pictures of the user
    let _ = std::fs::remove_file(&path);
    Ok(image)
}

fn uri_path(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let text = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let hex = (text[i] == b'%').then(|| text.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok());
        if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(b);
            i += 3;
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    Some(std::ffi::OsString::from_vec(out).into())
}

fn x11(mouse: bool) -> Result<(Part, Vec<WindowInfo>)> {
    use x11rb::{
        connection::Connection,
        protocol::{
            randr::ConnectionExt as _,
            xfixes::ConnectionExt as _,
            xproto::{AtomEnum, ConnectionExt as _, ImageFormat},
        },
    };
    let (c, screen) = x11rb::connect(None).context("can't connect to the screen")?;
    let root = c.setup().roots[screen].root;
    let at = c.query_pointer(root)?.reply()?;
    let monitors: Vec<IRect> = c
        .randr_get_monitors(root, true)?
        .reply()?
        .monitors
        .iter()
        .map(|m| IRect::new(m.x.into(), m.y.into(), m.x as i32 + m.width as i32, m.y as i32 + m.height as i32))
        .collect();
    let r = *monitors.iter().find(|m| m.contains(at.root_x.into(), at.root_y.into())).or(monitors.first()).context("no monitor found")?;

    let atom = |name: &str| anyhow::Ok(c.intern_atom(false, name.as_bytes())?.reply()?.atom);
    let list = |window: u32, name: &str| -> Result<Vec<u32>> {
        let p = c.get_property(false, window, atom(name)?, AtomEnum::ANY, 0, 4096)?.reply()?;
        Ok(p.value32().map(|v| v.collect()).unwrap_or_default())
    };
    let active = list(root, "_NET_ACTIVE_WINDOW").unwrap_or_default().first().copied();
    let mut windows = Vec::new();
    // The top one is last
    for w in list(root, "_NET_CLIENT_LIST_STACKING").unwrap_or_default().into_iter().rev() {
        // A window can close meanwhile
        let info = || -> Result<WindowInfo> {
            let g = c.get_geometry(w)?.reply()?;
            let p = c.translate_coordinates(w, root, 0, 0)?.reply()?;
            if list(w, "_NET_WM_STATE")?.contains(&atom("_NET_WM_STATE_HIDDEN")?) {
                bail!("minimized");
            }
            let frame = list(w, "_NET_FRAME_EXTENTS")?;
            let edge = |i: usize| frame.get(i).copied().unwrap_or(0) as i32;
            let (x, y) = (p.dst_x as i32, p.dst_y as i32);
            let rect = IRect::new(x - edge(0), y - edge(2), x + g.width as i32 + edge(1), y + g.height as i32 + edge(3));
            let title = c.get_property(false, w, atom("_NET_WM_NAME")?, AtomEnum::ANY, 0, 256)?.reply()?.value;
            Ok(WindowInfo { rect, title: String::from_utf8_lossy(&title).into(), focused: Some(w) == active })
        };
        windows.extend(info().ok().filter(|w| !w.rect.intersect(&r).is_empty()));
    }

    let i = c.get_image(ImageFormat::Z_PIXMAP, root, r.l as i16, r.t as i16, r.w() as u16, r.h() as u16, !0)?.reply()?;
    if !matches!(i.depth, 24 | 32) {
        bail!("the screen has {} bits per pixel, only 24 and 32 work", i.depth);
    }
    let mut image = from_qimage(&i.data, r.w() as u32, r.h() as u32, r.w() as u32 * 4, 4)?;
    if mouse {
        c.xfixes_query_version(5, 0)?.reply()?;
        let p = c.xfixes_get_cursor_image()?.reply()?;
        let pixels = p.cursor_image.iter().map(|c| { let [a, r, g, b] = c.to_be_bytes(); [r, g, b, a] }).collect();
        Pointer { x: p.x as i32 - p.xhot as i32, y: p.y as i32 - p.yhot as i32, width: p.width as i32, pixels }.stamp(&mut image, r);
    }
    Ok(((r, image), windows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_of_kwin() {
        // Two pixels per row and 4 bytes of padding
        let data = [1, 2, 3, 0, 4, 5, 6, 0, 9, 9, 9, 9, 7, 8, 9, 0, 10, 11, 12, 0];
        let i = from_qimage(&data, 2, 2, 12, 4).unwrap();
        assert_eq!(i.as_raw(), &[3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]);
        assert_eq!(from_qimage(&[50, 100, 25, 100], 1, 1, 4, 6).unwrap().as_raw(), &[63, 255, 127, 100]);
        assert!(from_qimage(&data[..18], 2, 2, 12, 4).is_err());
        assert!(from_qimage(&data, 2, 2, 12, 30).is_err());
    }

    #[test]
    fn paths_of_the_portal() {
        assert_eq!(uri_path("file:///home/a%20b/%D1%84.png").unwrap(), PathBuf::from("/home/a b/ф.png"));
        assert_eq!(uri_path("file:///a%2").unwrap(), PathBuf::from("/a%2"));
        assert_eq!(uri_path("https://x"), None);
    }
}
