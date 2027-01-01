//! The window of "Check for updates…".

use crate::{
    theme::{Kind, button, colors, footer},
    update::{VERSION, check},
};
use eframe::egui::{self, RichText, Ui, ViewportCommand};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
enum Status {
    Checking,
    /// Bytes so far and the size
    Downloading(u64, u64),
    UpToDate,
    /// The new version. It is downloaded when it can be installed
    Found(String),
    /// Linux: the desktop asks for the password, then dnf works
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Installing,
    Failed(String),
}

struct UpdateWindow {
    status: Arc<Mutex<Status>>,
    /// The update is installed, the icon should restart
    installed: Arc<Mutex<bool>>,
}

const SIZE: [f32; 2] = [440.0, 190.0];

impl UpdateWindow {
    fn check(&self, ctx: &egui::Context) {
        let set = {
            let (status, ctx) = (self.status.clone(), ctx.clone());
            move |s| {
                *status.lock().unwrap() = s;
                ctx.request_repaint();
            }
        };
        set(Status::Checking);
        std::thread::spawn(move || {
            let result = check(&mut |done, size| set(Status::Downloading(done, size)));
            set(match result {
                Ok(Some(version)) => Status::Found(version),
                Ok(None) => Status::UpToDate,
                Err(e) => Status::Failed(format!("{e:#}")),
            });
        });
    }

    /// The main button for a found update.
    #[cfg(windows)]
    fn act(&self, ctx: &egui::Context) {
        let Some((_, file)) = crate::update::downloaded() else { return self.check(ctx) };
        match crate::update::install(&file) {
            Ok(()) => {
                *self.installed.lock().unwrap() = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(e) => *self.status.lock().unwrap() = Status::Failed(format!("{e:#}")),
        }
    }

    #[cfg(not(windows))]
    fn act(&self, ctx: &egui::Context) {
        if crate::update::can_install() {
            let Some((_, file)) = crate::update::downloaded() else { return self.check(ctx) };
            *self.status.lock().unwrap() = Status::Installing;
            let (status, installed, ctx) = (self.status.clone(), self.installed.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = crate::update::install(&file);
                *installed.lock().unwrap() = result.is_ok();
                match result {
                    Ok(()) => {
                        *status.lock().unwrap() = Status::UpToDate;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    Err(e) => *status.lock().unwrap() = Status::Failed(format!("{e:#}")),
                }
                ctx.request_repaint();
            });
            return;
        }
        match std::process::Command::new("xdg-open").arg(crate::update::PAGE).spawn() {
            Ok(_) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => *self.status.lock().unwrap() = Status::Failed(format!("can't open {}: {e}", crate::update::PAGE)),
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        let status = self.status.lock().unwrap().clone();
        let c = colors(ui.ctx());
        let ctx = ui.ctx().clone();
        let can_install = crate::update::can_install();
        let main = match can_install {
            true if cfg!(windows) => "Restart now",
            true => "Install and restart",
            false => "Open download page",
        };
        let frame = |ui: &Ui| egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(20));
        egui::Panel::bottom("buttons").show_separator_line(false).frame(frame(ui)).show(ui, |ui| {
            footer(ui, |ui| {
                let close = match &status {
                    Status::Found(_) => {
                        if button(ui, main, Kind::Main).clicked() {
                            self.act(&ctx);
                        }
                        "Later"
                    }
                    Status::Failed(_) => {
                        if button(ui, "Try again", Kind::Main).clicked() {
                            self.check(&ctx);
                        }
                        "Close"
                    }
                    _ => "Close",
                };
                if button(ui, close, Kind::Normal).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
        egui::CentralPanel::default().frame(frame(ui)).show(ui, |ui| {
            let mb = |bytes: u64| bytes as f64 / 1e6;
            let (title, text) = match &status {
                Status::Checking => ("Looking for updates…".into(), format!("This is version {VERSION}.")),
                Status::Downloading(done, size) => ("Downloading the update…".into(), format!("{:.1} of {:.1} MB", mb(*done), mb(*size))),
                Status::UpToDate => ("Screenshot Taker is up to date".into(), format!("Version {VERSION} is the newest.")),
                Status::Found(v) if cfg!(windows) => (
                    format!("Version {v} is ready"),
                    format!("This is version {VERSION}. The update is installed when you restart or exit Screenshot Taker. Open editors stay open."),
                ),
                Status::Found(v) if can_install => (
                    format!("Version {v} is ready"),
                    format!("This is version {VERSION}. Your password is needed to install the update. Open editors stay open."),
                ),
                Status::Installing => ("Installing the update…".into(), "Enter your password when the desktop asks for it. Screenshot Taker restarts afterwards.".into()),
                Status::Found(v) => (format!("Version {v} is available"), format!("This is version {VERSION}. Download the new package and install it.")),
                Status::Failed(e) => ("The update didn't work".into(), e.clone()),
            };
            ui.label(RichText::new(title).size(19.0).color(c.strong));
            ui.label(RichText::new(text).color(c.muted));
            if let Status::Downloading(done, size) = status {
                ui.add_space(6.0);
                ui.add(egui::ProgressBar::new(done as f32 / size.max(1) as f32).desired_height(8.0).fill(c.accent));
            }
        });
    }
}

impl eframe::App for UpdateWindow {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        UpdateWindow::ui(self, ui);
    }
}

pub fn run() -> anyhow::Result<()> {
    // One is enough
    let Some(_lock) = crate::config::lock("update")? else { return Ok(()) };
    let viewport = egui::ViewportBuilder::default()
        .with_title("Screenshot Taker updates")
        .with_app_id(crate::platform::APP_ID)
        .with_inner_size(SIZE)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(crate::icon(64));
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let installed = Arc::new(Mutex::new(false));
    let status = Arc::new(Mutex::new(Status::Checking));
    let window = UpdateWindow { status: status.clone(), installed: installed.clone() };
    eframe::run_native("ScreenshotTaker", options, Box::new(|cc| {
        crate::theme::apply(&cc.egui_ctx);
        window.check(&cc.egui_ctx);
        Ok(Box::new(crate::curtain::Curtain::new(cc, window)))
    }))
        .map_err(|e| anyhow::anyhow!("can't open the update window: {e}"))?;
    // Closed during the installation: dnf must not lose its output, and the icon should still restart after it
    while matches!(*status.lock().unwrap(), Status::Installing) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if *installed.lock().unwrap() {
        std::process::exit(crate::update::RESTART);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn every_status_fits() {
        for (name, status, label) in [
            ("checking", Status::Checking, "Close"),
            ("downloading", Status::Downloading(5_000_000, 14_000_000), "Close"),
            ("current", Status::UpToDate, "Close"),
            ("found", Status::Found("0.2.0".into()), "Later"),
            ("installing", Status::Installing, "Close"),
            ("failed", Status::Failed("can't install the update: Access is denied. (os error 5)".into()), "Try again"),
        ] {
            let window = UpdateWindow { status: Arc::new(Mutex::new(status)), installed: Default::default() };
            let mut h = Harness::builder().with_size(SIZE).with_context_setup(crate::theme::apply).build_ui_state(|ui, w: &mut UpdateWindow| w.ui(ui), window);
            h.run_steps(3);
            if let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT") {
                h.render().unwrap().save(format!("{out}/update-{name}.png")).unwrap();
            }
            let b = h.get_by_label(label).rect();
            assert!(b.bottom() < SIZE[1] && b.right() < SIZE[0], "{name}: {b:?}");
        }
    }
}
