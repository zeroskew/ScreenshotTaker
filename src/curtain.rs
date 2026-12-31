//! Shows a window only with its content.

use crate::platform::{self, Window};
use eframe::{egui, glow::HasContext};

/// Windows paints a window white until its first picture arrives, which looks like a flash. This keeps it invisible until then.
pub struct Curtain<A> {
    app: A,
    window: Option<Window>,
    frames: u8,
}

impl<A> Curtain<A> {
    pub fn new(cc: &eframe::CreationContext<'_>, app: A) -> Self {
        let window = Window::new(cc);
        if let Some(w) = window {
            platform::cloak(w);
        }
        Self { app, window, frames: 0 }
    }
}

impl<A: eframe::App> eframe::App for Curtain<A> {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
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
