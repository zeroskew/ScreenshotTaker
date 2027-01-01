// No console window. Started from a terminal, errors still show in a message box
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod capture;
#[cfg(target_os = "linux")]
mod capture_linux;
mod config;
mod curtain;
#[cfg_attr(target_os = "linux", path = "daemon_linux.rs")]
mod daemon;
mod doc;
mod editor;
mod effects;
mod feedback;
mod hotkeys;
mod http;
mod output;
mod overlay;
mod platform;
mod render;
mod settings;
mod theme;
mod tiles;
mod update;
mod update_window;
mod widgets;

use anyhow::{Context, Result, bail};
use capture::Desktop;
use config::{Config, Destination, State};
use overlay::{Done, Job, Mode, Outcome};
use image::RgbaImage;
use std::{path::Path, process, time::Duration};

const HELP: &str = "ScreenshotTaker [command]

  (none)       Show the icon in the tray and listen to the hotkeys
  region       Select a region
  pick-window  Select a window
  window       Capture the active window
  full         Capture the monitor with the mouse
  last         Capture the last area again
  clipboard    Edit the image on the clipboard
  open [file]  Edit an image file
  settings     Change the settings";

/// Start another ScreenshotTaker process.
pub fn spawn(args: &[&str]) -> Result<process::Child> {
    process::Command::new(std::env::current_exe()?).args(args).spawn().context("can't start ScreenshotTaker")
}

pub fn icon() -> eframe::egui::IconData {
    use tiny_skia::*;
    const N: u32 = 32;
    let mut map = Pixmap::new(N, N).expect("size is fine");
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(20, 120, 90, 255);
    let disc = PathBuilder::from_circle(16.0, 16.0, 16.0).expect("valid circle");
    map.fill_path(&disc, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color_rgba8(255, 255, 255, 255);
    // Corners of a selection
    let mut b = PathBuilder::new();
    for (x, y, dx, dy) in [(8.0, 8.0, 1.0, 1.0), (24.0, 8.0, -1.0, 1.0), (24.0, 24.0, -1.0, -1.0), (8.0, 24.0, 1.0, -1.0)] {
        b.move_to(x + dx * 5.0, y);
        b.line_to(x, y);
        b.line_to(x, y + dy * 5.0);
    }
    let stroke = Stroke { width: 2.5, ..Default::default() };
    if let Some(p) = b.finish() {
        map.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
    if let Some(p) = PathBuilder::from_circle(16.0, 16.0, 3.0) {
        map.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
    let rgba = map.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect();
    eframe::egui::IconData { rgba, width: N, height: N }
}

/// Take the picture. None when another capture is going on.
fn prepare(command: &str) -> Result<Option<Job>> {
    let cfg = Config::load();
    // A second capture screen would capture the first
    let Some(lock) = config::lock("capture")? else { return Ok(None) };
    std::thread::sleep(Duration::from_millis(cfg.delay_ms));
    #[cfg(target_os = "linux")]
    if platform::wayland() && matches!(command, "window" | "pick-window") {
        return Ok(capture_linux::window(command == "pick-window", cfg.capture_mouse)?.map(|image| {
            let mut desktop = Desktop::from_image(RgbaImage::new(image.width(), image.height()), Vec::new());
            // As it is: the corners are transparent
            desktop.image = image;
            let chosen = Some((desktop.bounds, "Window".to_string()));
            // The picker needs a place on the screen, the editor offers the same
            Job { desktop, cfg, mode: Mode::Window, chosen, direct: true, lock, remember: false }
        }));
    }
    let desktop = Desktop::capture(cfg.capture_mouse)?;
    let chosen = match command {
        "full" => {
            let (x, y) = platform::cursor().unwrap_or((0, 0));
            Some((desktop.monitor_at(x, y), "Screen".to_string()))
        }
        "window" => match desktop.active_window() {
            Some(w) => Some((w.rect, w.title.clone())),
            None => bail!("There is no active window to capture."),
        },
        // Without a last region the user selects one
        "last" => State::load().last_region.map(|r| (r, desktop.title_for(r))),
        _ => None,
    };
    let direct = chosen.is_some() && cfg.destination != Destination::Picker;
    let mode = if command == "pick-window" { Mode::Window } else { Mode::Region };
    Ok(Some(Job { desktop, cfg, mode, chosen, direct, lock, remember: true }))
}

fn capture(command: &str) -> Result<()> {
    let Some(job) = prepare(command)? else { return Ok(()) };
    let place = eframe::egui::pos2(job.desktop.bounds.l as f32, job.desktop.bounds.t as f32);
    let done = if job.direct { Some(overlay::finish(job)) } else { overlay::run(place, || Ok(Some(job)))? };
    done.map_or(Ok(()), deliver)
}

/// Get everything ready, then wait for the command on the standard input: the capture screen shows much faster this way.
#[cfg(windows)]
fn standby() -> Result<()> {
    let done = overlay::run(Default::default(), || {
        let mut command = String::new();
        if std::io::stdin().read_line(&mut command).unwrap_or(0) == 0 {
            process::exit(0); // ScreenshotTaker was closed
        }
        prepare(command.trim())
    })?;
    done.map_or(Ok(()), deliver)
}

fn deliver(done: Done) -> Result<()> {
    let Done { desktop, cfg, outcome, lock, remember } = done;
    let Some(Outcome { rect, title, destination }) = outcome.take() else { return Ok(()) };
    let image = desktop.cut(rect).context("The area is outside of the screen.")?;
    drop(desktop);
    if remember {
        State::update(|s| s.last_region = Some(rect));
    }
    drop(lock);

    let sound = cfg.sound.then(feedback::sound);
    let result = export(image, title, destination, cfg);
    if let Some(s) = sound {
        let _ = s.join();
    }
    result
}

fn export(image: RgbaImage, title: String, destination: Destination, cfg: Config) -> Result<()> {
    let mut news = Vec::new();
    // The clipboard can be in use by another program. That must not lose the picture
    let mut copied = Ok(());
    if cfg.also_copy || destination == Destination::Clipboard {
        copied = output::copy_image(&image).context("Can't copy the screenshot");
        if copied.is_ok() {
            news.push("Copied to the clipboard".to_string());
        }
    }
    let saved = match destination {
        Destination::Save => Some(output::save(&image, &cfg, &title)?),
        Destination::SaveAs => output::save_as(&image, &cfg, &title)?,
        _ => None,
    };
    news.extend(saved.map(|p| format!("Saved {}", p.display())));
    if cfg.notifications && !news.is_empty() {
        platform::notify(&news.join("\n"));
    }
    if matches!(destination, Destination::Editor | Destination::Picker) {
        if let Err(e) = copied {
            let text = format!("{e:#}");
            std::thread::spawn(move || platform::error_box(&text));
        }
        return editor::run(image, title, cfg);
    }
    copied
}

fn open(path: &Path) -> Result<()> {
    let image = image::open(path).with_context(|| format!("can't open {}", path.display()))?.to_rgba8();
    let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    editor::run(image, title, Config::load())
}

fn run(args: &[String]) -> Result<()> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => daemon::run(),
        #[cfg(target_os = "linux")]
        ["offer", kind] => output::offer_stdin(kind),
        #[cfg(windows)]
        ["standby"] => standby(),
        [c @ ("region" | "pick-window" | "window" | "full" | "last")] => capture(c),
        ["clipboard"] => editor::run(output::paste_image()?, "Clipboard".into(), Config::load()),
        ["open"] => match rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "gif", "tiff", "tif"]).pick_file() {
            Some(p) => open(&p),
            None => Ok(()),
        },
        ["open", path] => open(Path::new(path)),
        ["settings"] => settings::run(),
        // Not in the help: only the icon can restart after it
        ["update"] => update_window::run(),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn main() {
    platform::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("ScreenshotTaker: {e:#}");
        platform::error_box(&format!("{e:#}"));
        process::exit(1);
    }
}
