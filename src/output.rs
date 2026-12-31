//! Where a finished picture goes: file, save dialog or clipboard.

use crate::config::Config;
use anyhow::{Context, Result, bail};
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::{
    borrow::Cow,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const FORMATS: [&str; 6] = ["png", "jpg", "bmp", "webp", "gif", "tiff"];

/// Characters Windows doesn't allow in names are replaced on Linux too, screenshots get shared.
fn clean(name: &str, max: usize) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(max)
        .collect();
    s.trim().trim_end_matches('.').to_string()
}

pub fn file_name(cfg: &Config, title: &str, now: chrono::DateTime<chrono::Local>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    // Fails on an unknown field like %!
    if write!(out, "{}", now.format(&cfg.filename)).is_err() {
        out = format!("{}-{{title}}", now.format("%Y-%m-%d %H_%M_%S"));
    }
    let title = clean(title, 80);
    let out = clean(&out.replace("{title}", &title), 200);
    let out = out.trim_end_matches(['-', '_', ' ']);
    if out.is_empty() { "screenshot".into() } else { out.into() }
}

pub fn encode(img: &RgbaImage, format: ImageFormat, quality: u8) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            // JPEG has no transparency, put it on white
            let mut rgb = image::RgbImage::new(img.width(), img.height());
            for (o, p) in rgb.pixels_mut().zip(img.pixels()) {
                let a = p[3] as u32;
                *o = image::Rgb([0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8));
            }
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
            rgb.write_with_encoder(enc)?;
        }
        _ if img.pixels().all(|p| p[3] == 255) => {
            DynamicImage::ImageRgba8(img.clone()).to_rgb8().write_to(&mut out, format)?;
        }
        _ => img.write_to(&mut out, format)?,
    }
    Ok(out.into_inner())
}

/// Save in the output folder under a new name.
pub fn save(img: &RgbaImage, cfg: &Config, title: &str) -> Result<PathBuf> {
    fs::create_dir_all(&cfg.output_dir).with_context(|| format!("can't create {}", cfg.output_dir.display()))?;
    let format = ImageFormat::from_extension(&cfg.format).with_context(|| format!("unknown format {}", cfg.format))?;
    let data = encode(img, format, cfg.jpeg_quality)?;
    let name = file_name(cfg, title, chrono::Local::now());
    for n in 1..10_000 {
        let suffix = if n == 1 { String::new() } else { format!(" ({n})") };
        let path = cfg.output_dir.join(format!("{name}{suffix}.{}", cfg.format));
        // create_new never replaces a file, also not one which appears just now
        match fs::File::create_new(&path) {
            Ok(mut f) => {
                f.write_all(&data).with_context(|| format!("can't write {}", path.display()))?;
                if cfg.copy_path_after_save {
                    copy_text(&path.display().to_string())?;
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("can't write {}", path.display())),
        }
    }
    bail!("too many files named {name}")
}

pub fn save_to(img: &RgbaImage, path: &Path, quality: u8) -> Result<()> {
    let format = ImageFormat::from_path(path).context("unknown file type")?;
    fs::write(path, encode(img, format, quality)?).with_context(|| format!("can't write {}", path.display()))
}

/// None when the user cancels.
pub fn save_as(img: &RgbaImage, cfg: &Config, title: &str) -> Result<Option<PathBuf>> {
    let mut dialog = rfd::FileDialog::new()
        .set_directory(&cfg.output_dir)
        .set_file_name(format!("{}.{}", file_name(cfg, title, chrono::Local::now()), cfg.format));
    let mut formats = FORMATS.to_vec();
    formats.sort_by_key(|f| *f != cfg.format);
    for f in formats {
        dialog = dialog.add_filter(f.to_uppercase(), &[f]);
    }
    let Some(mut path) = dialog.save_file() else { return Ok(None) };
    if ImageFormat::from_path(&path).is_err() {
        let mut name = path.into_os_string();
        name.push(format!(".{}", cfg.format));
        path = name.into();
    }
    save_to(img, &path, cfg.jpeg_quality)?;
    Ok(Some(path))
}

/// On Linux the clipboard has only what a running program offers. So a process of its own stays until something else is copied.
#[cfg(target_os = "linux")]
fn offer(kind: &str, data: &[u8]) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe()?).args(["offer", kind]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    child.stdin.take().context("can't copy")?.write_all(data)?;
    // It ends at once only when it fails
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if child.try_wait()?.is_some_and(|s| !s.success()) {
            bail!("can't use the clipboard");
        }
    }
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The process of its own.
#[cfg(target_os = "linux")]
pub fn offer_stdin(kind: &str) -> Result<()> {
    use arboard::SetExtLinux;
    use std::io::Read;
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data)?;
    let mut clipboard = arboard::Clipboard::new()?;
    let set = clipboard.set().wait();
    if kind == "text" {
        return Ok(set.text(String::from_utf8(data)?)?);
    }
    let size = |i: usize| data.get(i..i + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes).context("no picture");
    let (width, height) = (size(0)? as usize, size(4)? as usize);
    Ok(set.image(arboard::ImageData { width, height, bytes: Cow::Borrowed(&data[8..]) })?)
}

#[cfg(target_os = "linux")]
pub fn copy_image(img: &RgbaImage) -> Result<()> {
    let mut data = Vec::with_capacity(img.as_raw().len() + 8);
    data.extend(img.width().to_le_bytes());
    data.extend(img.height().to_le_bytes());
    data.extend_from_slice(img.as_raw());
    offer("image", &data)
}

#[cfg(target_os = "linux")]
fn copy_text(text: &str) -> Result<()> {
    offer("text", text.as_bytes())
}

#[cfg(not(target_os = "linux"))]
pub fn copy_image(img: &RgbaImage) -> Result<()> {
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: Cow::Borrowed(img.as_raw()),
    })?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn copy_text(text: &str) -> Result<()> {
    Ok(arboard::Clipboard::new()?.set_text(text)?)
}

pub fn paste_image() -> Result<RgbaImage> {
    let i = arboard::Clipboard::new()?.get_image().context("there is no image on the clipboard")?;
    RgbaImage::from_raw(i.width as u32, i.height as u32, i.bytes.into_owned()).context("the clipboard image is damaged")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn time() -> chrono::DateTime<chrono::Local> {
        chrono::Local.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()
    }

    #[test]
    fn names_are_safe() {
        let c = Config::default();
        assert_eq!(file_name(&c, "a/b: c?", time()), "2026-01-02 03_04_05-a_b_ c");
        assert_eq!(file_name(&c, "", time()), "2026-01-02 03_04_05");
        assert_eq!(file_name(&c, "..\\..\\x%Y", time()), "2026-01-02 03_04_05-.._.._x%Y");
        let bad = Config { filename: "%!".into(), ..c };
        assert_eq!(file_name(&bad, "t", time()), "2026-01-02 03_04_05-t");
    }

    #[test]
    fn saves_every_format_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("ScreenshotTaker-test-{}", std::process::id()));
        let img = crate::render::tests::sample(20, 10);
        for f in FORMATS {
            let cfg = Config { output_dir: dir.clone(), filename: "same".into(), format: f.into(), ..Default::default() };
            let a = save(&img, &cfg, "").unwrap();
            let b = save(&img, &cfg, "").unwrap();
            assert_ne!(a, b);
            assert_eq!(image::open(&b).unwrap().to_rgba8().dimensions(), (20, 10), "{f}");
        }
        assert_eq!(image::open(dir.join("same.png")).unwrap().to_rgba8(), img);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn jpeg_puts_transparency_on_white() {
        let data = encode(&RgbaImage::new(8, 8), ImageFormat::Jpeg, 90).unwrap();
        assert!(image::load_from_memory(&data).unwrap().to_rgb8().get_pixel(4, 4)[0] > 250);
    }
}
