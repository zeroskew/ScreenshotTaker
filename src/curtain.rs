//! Around the content of each window: shows it only when it is drawn, and keeps its theme up to date.

use crate::{
    config::{Config, Theme},
    platform::{self, Window},
    theme::{self, Palette},
};
use eframe::{egui, glow::HasContext};

/// Windows paints a window white until its first picture arrives, which looks like a flash. This keeps it invisible until then.
pub struct Curtain<A> {
    app: A,
    window: Option<Window>,
    frames: u8,
    frame: Option<Window>,
    /// The colors which the title bar has
    colored: Option<Palette>,
    /// From the settings file
    theme: Theme,
    focused: bool,
}

impl<A> Curtain<A> {
    pub fn new(cc: &eframe::CreationContext<'_>, app: A) -> Self {
        let window = Window::new(cc);
        if let Some(w) = window {
            platform::cloak(w);
        }
        Self { app, window, frames: 0, frame: window, colored: None, theme: theme::theme(&cc.egui_ctx), focused: true }
    }
}

impl<A> Curtain<A> {
    fn follow_theme(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            // Maybe it comes back from the settings window. That one shows a theme before it's saved, which must stay
            let saved = Config::load().theme;
            if saved != self.theme {
                self.theme = saved;
                theme::set_theme(ctx, saved);
            }
        }
        self.focused = focused;
        let p = theme::colors(ctx);
        if let Some(w) = self.frame
            && self.colored != Some(p)
        {
            self.colored = Some(p);
            let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
            platform::color_frame(w, rgb(p.title), rgb(theme::text_on(p.title)), rgb(p.edge));
        }
    }
}

impl<A: eframe::App> eframe::App for Curtain<A> {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.follow_theme(ui.ctx());
        if let Some(w) = self.window {
            self.frames += 1;
            // The first picture is drawn before the window exists for the screen, the second one counts
            if self.frames > 2 {
                if let Some(gl) = frame.gl() {
                    unsafe { gl.finish() };
                }
                platform::uncloak(w);
                self.window = None;
            }
            ui.ctx().request_repaint();
        }
        self.app.ui(ui, frame);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
    }
}
