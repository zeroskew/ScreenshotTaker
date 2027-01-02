//! The settings window.

use crate::{
    config::{Config, Destination, Dimensions, Theme},
    output::FORMATS,
    recorder::recorder,
    theme::{Kind, button, colors, footer},
    widgets::{Icon, combo, line, page_button, rgb_button, row, rows, switch, theme_button},
};
use eframe::egui::{self, RichText, Ui, ViewportCommand};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Capture,
    Selection,
    Files,
    Hotkeys,
    Appearance,
    About,
}

pub struct Settings {
    cfg: Config,
    dir: String,
    error: String,
    page: Page,
    /// The setting before this window changed it
    autostart: bool,
    /// A hotkey field waits for keys
    recording: bool,
    #[cfg(windows)]
    hook: Option<crate::recorder::hook::Hook>,
}

const FIELD: f32 = 250.0;
const SIZE: [f32; 2] = [700.0, 690.0];

impl Settings {
    pub fn new(cfg: Config) -> Self {
        Self {
            dir: cfg.output_dir.display().to_string(),
            autostart: cfg.autostart,
            cfg,
            error: String::new(),
            page: Page::Capture,
            recording: false,
            #[cfg(windows)]
            hook: None,
        }
    }

    fn save(&mut self) -> anyhow::Result<()> {
        self.cfg.output_dir = self.dir.trim().into();
        if let Err(e) = crate::hotkeys::parse_hotkeys(&self.cfg) {
            // Show the fields it is about
            self.page = Page::Hotkeys;
            return Err(e);
        }
        // First, so that the setting stays as it was when this fails
        crate::platform::autostart(self.cfg.autostart, self.cfg.autostart != self.autostart)?;
        self.autostart = self.cfg.autostart;
        self.cfg.save()
    }

    fn capture(&mut self, ui: &mut Ui) {
        let c = &mut self.cfg;
        rows(ui, "After a capture", |ui| {
            row(ui, "What to do", "", |ui, label| {
                let name = |d| match d {
                    Destination::Picker => "Ask every time",
                    Destination::Editor => "Open in editor",
                    Destination::Save => "Save",
                    Destination::SaveAs => "Save as…",
                    Destination::Clipboard => "Copy to clipboard",
                };
                combo("destination", name(c.destination)).width(170.0).show_ui(ui, |ui| {
                    for d in [Destination::Picker, Destination::Editor, Destination::Save, Destination::SaveAs, Destination::Clipboard] {
                        ui.selectable_value(&mut c.destination, d, name(d));
                    }
                }).response.labelled_by(label);
            });
            line(ui);
            // Copying twice makes no sense
            let copies = c.destination == Destination::Clipboard;
            row(ui, "Also copy to the clipboard", "In addition to the above, for example to open the editor and copy", |ui, _| {
                ui.add_enabled_ui(!copies, |ui| switch(ui, &mut c.also_copy, "Also copy to the clipboard"));
            });
            line(ui);
            row(ui, "Show notifications", "When a screenshot was saved or copied", |ui, _| drop(switch(ui, &mut c.notifications, "Show notifications")));
            line(ui);
            row(ui, "Play a camera sound", "", |ui, _| drop(switch(ui, &mut c.sound, "Play a camera sound")));
        });
        rows(ui, "While capturing", |ui| {
            row(ui, "Capture the mouse pointer", "", |ui, _| drop(switch(ui, &mut c.capture_mouse, "Capture the mouse pointer")));
            line(ui);
            row(ui, "Wait before capturing", "Time to open a menu first", |ui, label| {
                ui.add_sized([90.0, 28.0], egui::DragValue::new(&mut c.delay_ms).range(0..=60_000).speed(50).suffix(" ms")).labelled_by(label);
            });
        });
        rows(ui, "Startup and updates", |ui| {
            let hint = if cfg!(windows) { "As administrator, if you allow it when Windows asks" } else { "Shows the icon next to the clock" };
            row(ui, "Start at logon", hint, |ui, _| drop(switch(ui, &mut c.autostart, "Start at logon")));
            line(ui);
            let hint = if cfg!(windows) { "Downloads new versions, a restart or exit installs them" } else { "Downloads new versions and tells you about them" };
            row(ui, "Look for updates", hint, |ui, _| drop(switch(ui, &mut c.auto_update, "Look for updates")));
        });
    }

    fn selection(&mut self, ui: &mut Ui) {
        let c = &mut self.cfg;
        rows(ui, "While selecting", |ui| {
            row(ui, "Color", "Of the selected area", |ui, _| rgb_button(ui, &mut c.selection_color, "Selection color"));
            line(ui);
            row(ui, "Show dimensions", "Width and height of the selected area, in pixels", |ui, label| {
                let name = |d| match d {
                    Dimensions::None => "None",
                    Dimensions::Center => "At the center",
                    Dimensions::Sides => "At the sides",
                };
                combo("dimensions", name(c.dimensions)).width(170.0).show_ui(ui, |ui| {
                    for d in [Dimensions::None, Dimensions::Center, Dimensions::Sides] {
                        ui.selectable_value(&mut c.dimensions, d, name(d));
                    }
                }).response.labelled_by(label);
            });
            line(ui);
            row(ui, "Show the magnifier", "Enlarges the pixels around the mouse. Z switches it too", |ui, _| {
                switch(ui, &mut c.show_magnifier, "Show the magnifier");
            });
        });
    }

    fn files(&mut self, ui: &mut Ui) {
        let c = &mut self.cfg;
        rows(ui, "Saved screenshots", |ui| {
            row(ui, "Folder", "", |ui, label| {
                if ui.button("Browse…").clicked()
                    && let Some(d) = rfd::FileDialog::new().set_directory(&self.dir).pick_folder()
                {
                    self.dir = d.display().to_string();
                }
                ui.add(field(&mut self.dir, FIELD)).labelled_by(label);
            });
            line(ui);
            let example = format!("{}.{}", crate::output::file_name(c, "Window title", chrono::Local::now()), c.format);
            row(ui, "File name", &example, |ui, label| {
                ui.add(field(&mut c.filename, 200.0)).labelled_by(label);
            });
            line(ui);
            row(ui, "Format", "", |ui, label| {
                combo("format", &c.format.to_uppercase()).width(90.0).show_ui(ui, |ui| {
                    for f in FORMATS {
                        ui.selectable_value(&mut c.format, f.into(), f.to_uppercase());
                    }
                }).response.labelled_by(label);
            });
            if c.format == "jpg" {
                line(ui);
                row(ui, "JPG quality", "Higher looks better and makes larger files", |ui, label| {
                    ui.add(egui::Slider::new(&mut c.jpeg_quality, 1..=100)).labelled_by(label);
                });
            }
            line(ui);
            row(ui, "Copy the path after saving", "To paste where the file is", |ui, _| {
                switch(ui, &mut c.copy_path_after_save, "Copy the path after saving");
            });
        });
    }

    fn hotkeys(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "linux")]
        {
            use crate::platform::{HotkeysBy, hotkeys_by};
            if hotkeys_by() != HotkeysBy::ScreenshotTaker {
                rows(ui, "Hotkeys", |ui| {
                    row(ui, "Managed by the desktop", "Look for Screenshot Taker in its keyboard shortcuts", |ui, _| {
                        if hotkeys_by() == HotkeysBy::Kde && ui.button("Open…").clicked() {
                            let _ = std::process::Command::new("systemsettings").arg("kcm_keys").spawn();
                        }
                    });
                });
                return;
            }
        }
        let c = &mut self.cfg;
        let recording = &mut self.recording;
        rows(ui, "Hotkeys", |ui| {
            for (i, (name, key)) in [
                ("Capture region", &mut c.hotkey_region),
                ("Capture active window", &mut c.hotkey_window),
                ("Capture full screen", &mut c.hotkey_fullscreen),
                ("Capture last region", &mut c.hotkey_last_region),
            ].into_iter().enumerate() {
                if i > 0 {
                    line(ui);
                }
                row(ui, name, "", |ui, label| {
                    *recording |= recorder(ui, key, name, label);
                });
            }
        });
        ui.label(RichText::new("Click a field and press the keys, like PrintScreen or Ctrl+Shift+F9. Backspace removes the hotkey.").size(12.0).color(colors(ui.ctx()).muted));
    }

    fn appearance(&mut self, ui: &mut Ui) {
        for (title, themes) in Theme::GROUPS {
            rows(ui, title, |ui| {
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                let width = (ui.available_width() - 24.0) / 4.0;
                for themes in themes.chunks(4) {
                    ui.horizontal(|ui| {
                        for &t in themes {
                            if theme_button(ui, t, width, self.cfg.theme == t).clicked() {
                                self.cfg.theme = t;
                                // This window shows how it looks
                                crate::theme::set_theme(ui.ctx(), t);
                            }
                        }
                    });
                }
                ui.add_space(6.0);
            });
        }
        let hint = "Open editors change when you go back to them.";
        ui.label(RichText::new(hint).size(12.0).color(colors(ui.ctx()).muted));
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.recording = false;
        let panel = |ui: &Ui, x, y| egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(x, y));
        egui::Panel::left("pages").resizable(false).exact_size(168.0).frame(panel(ui, 10, 14)).show(ui, |ui| {
            for (page, icon, name) in [(Page::Capture, Icon::Camera, "Capture"), (Page::Selection, Icon::Fit, "Selection"), (Page::Files, Icon::Folder, "Files"), (Page::Hotkeys, Icon::Keyboard, "Hotkeys"), (Page::Appearance, Icon::Contrast, "Appearance"), (Page::About, Icon::Info, "About")] {
                if page_button(ui, icon, name, self.page == page).clicked() {
                    self.page = page;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.label(RichText::new(concat!("Screenshot Taker ", env!("CARGO_PKG_VERSION"))).size(12.0).color(colors(ui.ctx()).muted));
            });
        });
        egui::Panel::bottom("buttons").frame(panel(ui, 20, 12)).show(ui, |ui| {
            footer(ui, |ui| {
                if button(ui, "Save settings", Kind::Main).clicked() {
                    match self.save() {
                        Ok(()) => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                        Err(e) => self.error = format!("{e:#}"),
                    }
                }
                if button(ui, "Cancel", Kind::Normal).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.error).color(ui.visuals().error_fg_color)).truncate());
                });
            });
        });
        egui::CentralPanel::default().frame(panel(ui, 20, 16)).show(ui, |ui| {
            // For small screens
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.page {
                Page::Capture => self.capture(ui),
                Page::Selection => self.selection(ui),
                Page::Files => self.files(ui),
                Page::Hotkeys => self.hotkeys(ui),
                Page::Appearance => self.appearance(ui),
                Page::About => about(ui),
            });
        });
    }
}

fn about(ui: &mut Ui) {
    rows(ui, "About", |ui| row(ui, "Screenshot Taker is brought to you by Dima Polyakov", "", |_, _| ()));
}

fn field(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(width).margin(egui::Margin::symmetric(8, 5))
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        Settings::ui(self, ui);
        #[cfg(windows)]
        if !(self.recording && ui.input(|i| i.focused)) {
            self.hook = None;
        } else if self.hook.is_none() {
            self.hook = crate::recorder::hook::Hook::new(ui.ctx());
        }
    }
}

pub fn run() -> anyhow::Result<()> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Screenshot Taker settings")
        .with_app_id(crate::platform::APP_ID)
        .with_inner_size(SIZE)
        .with_icon(crate::icon(64));
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native("ScreenshotTaker", options, Box::new(|cc| {
        crate::theme::apply(&cc.egui_ctx);
        Ok(Box::new(crate::curtain::Curtain::new(cc, Settings::new(Config::load()))))
    }))
        .map_err(|e| anyhow::anyhow!("can't open the settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn harness<'a>(cfg: Config) -> Harness<'a, Settings> {
        Harness::builder().with_size(SIZE).with_context_setup(crate::theme::apply).build_ui_state(|ui, s: &mut Settings| s.ui(ui), Settings::new(cfg))
    }

    fn shot(h: &mut Harness<Settings>, name: &str) {
        if let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT") {
            h.render().unwrap().save(format!("{out}/{name}.png")).unwrap();
        }
    }

    #[test]
    fn switches_change_the_settings() {
        let mut h = harness(Config { output_dir: "shots".into(), also_copy: false, ..Default::default() });
        let old = h.state().cfg.clone();
        for name in ["Also copy to the clipboard", "Show notifications", "Play a camera sound", "Capture the mouse pointer", "Start at logon", "Look for updates"] {
            let b = h.get_by_role_and_label(egui::Role::Switch, name);
            b.click();
            h.run_steps(3);
        }
        shot(&mut h, "settings");
        let c = &h.state().cfg;
        assert_eq!(*c, Config { also_copy: true, notifications: false, sound: true, capture_mouse: true, autostart: false, auto_update: false, ..old });
        crate::theme::set_colors(&h.ctx.clone(), crate::theme::light(egui::Color32::from_rgb(61, 174, 233)));
        h.run_steps(3);
        shot(&mut h, "settings-light");
        h.get_by_label("Files").click();
        h.run_steps(3);
        shot(&mut h, "settings-files");
        h.get_by_label("About").click();
        h.run_steps(3);
        h.get_by_label("Screenshot Taker is brought to you by Dima Polyakov");
        shot(&mut h, "settings-about");
    }

    #[test]
    fn selection_page_changes_the_settings() {
        let mut h = harness(Config { output_dir: "shots".into(), ..Default::default() });
        let old = h.state().cfg.clone();
        h.get_by_label("Selection").click();
        h.run_steps(3);
        // Looking at the page changes nothing
        assert_eq!(h.state().cfg, old);
        h.get_by_role_and_label(egui::Role::Switch, "Show the magnifier").click();
        h.run_steps(3);
        h.get_by_role_and_label(egui::Role::ComboBox, "Show dimensions").click();
        h.run_steps(3);
        h.get_by_label("At the sides").click();
        h.run_steps(3);
        h.get_by_label("Selection color").click();
        h.run_steps(3);
        shot(&mut h, "settings-selection");
        h.get_by_label("Color 0a6cff").click();
        h.run_steps(3);
        assert_eq!(h.state().cfg, Config { show_magnifier: false, dimensions: Dimensions::Sides, selection_color: [10, 108, 255], ..old });
    }

    #[test]
    fn appearance_page_changes_the_theme() {
        let mut h = harness(Config { output_dir: "shots".into(), ..Default::default() });
        let old = h.state().cfg.clone();
        h.get_by_label("Appearance").click();
        h.run_steps(3);
        for t in Theme::fixed() {
            h.get_by_role_and_label(egui::Role::RadioButton, t.name()).scroll_to_me();
            h.run_steps(20);
            h.get_by_role_and_label(egui::Role::RadioButton, t.name()).click();
            h.run_steps(3);
            assert_eq!(h.state().cfg, Config { theme: t, ..old.clone() });
            assert_eq!(colors(&h.ctx), t.palette());
            shot(&mut h, &format!("settings-theme-{}", t.name()));
        }
    }

    #[test]
    fn pressed_keys_become_the_hotkey() {
        let mut h = harness(Config { output_dir: "shots".into(), ..Default::default() });
        h.get_by_label("Hotkeys").click();
        h.run_steps(3);
        h.get_by_role_and_label(egui::Role::Button, "Capture active window: None").click();
        h.run_steps(3);
        assert!(h.state().recording);
        shot(&mut h, "settings-recording");
        h.key_press(egui::Key::A);
        h.run_steps(3);
        assert_eq!(h.state().cfg.hotkey_window, "");
        h.key_press_modifiers(egui::Modifiers { ctrl: true, shift: true, command: true, ..Default::default() }, egui::Key::F9);
        h.run_steps(3);
        assert_eq!(h.state().cfg.hotkey_window, "Ctrl+Shift+F9");
        assert_eq!(h.state().cfg.hotkey_region, "Ctrl+PrintScreen");
        h.key_press(egui::Key::Backspace);
        h.run_steps(3);
        assert_eq!(h.state().cfg.hotkey_window, "");
        h.get_by_label("Remove hotkey: Capture region").click();
        h.run_steps(3);
        assert_eq!(h.state().cfg.hotkey_region, "");
        assert!(!h.state().recording);
    }

    #[test]
    fn wrong_hotkeys_are_reported() {
        let mut h = harness(Config { hotkey_window: "Banana".into(), output_dir: "shots".into(), ..Default::default() });
        h.get_by_label("Save settings").click();
        h.run_steps(4);
        assert!(h.state().error.contains("Banana"), "{}", h.state().error);
        assert!(h.state().page == Page::Hotkeys);
        let shown = h.get_by_label_contains("Banana\" is not valid").rect();
        assert!(shown.bottom() < SIZE[1], "cut off: {shown:?}");
        shot(&mut h, "settings-hotkeys");
    }
}
