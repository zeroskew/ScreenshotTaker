//! The look of all windows: colors, font, spacing, and the parts of dialogs.

use crate::config::Theme;
use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id, Margin, ModalResponse, Response,
    RichText, Shadow, Stroke, TextStyle, Ui, vec2,
};
use std::sync::Arc;

/// All colors of the windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub panel: Color32,
    /// Menus and dialogs, a bit apart from what is below them
    pub raised: Color32,
    /// Around the picture
    pub canvas: Color32,
    pub field: Color32,
    pub button: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub soft_line: Color32,
    pub text: Color32,
    /// Titles
    pub strong: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    /// The title bar of the windows
    pub title: Color32,
    /// The outline of the windows
    pub edge: Color32,
}

const GREEN: Color32 = Color32::from_rgb(24, 138, 101);

pub const DARK: Palette = Palette {
    dark: true,
    panel: Color32::from_rgb(32, 35, 39),
    raised: Color32::from_rgb(41, 45, 50),
    canvas: Color32::from_rgb(21, 23, 26),
    field: Color32::from_rgb(24, 26, 30),
    button: Color32::from_rgb(55, 60, 67),
    hover: Color32::from_rgb(68, 75, 83),
    line: Color32::from_rgb(66, 72, 80),
    soft_line: Color32::from_rgb(52, 57, 63),
    text: Color32::from_rgb(226, 230, 234),
    strong: Color32::WHITE,
    muted: Color32::from_rgb(158, 167, 176),
    accent: GREEN,
    accent_hover: Color32::from_rgb(31, 163, 120),
    on_accent: Color32::WHITE,
    danger: Color32::from_rgb(240, 128, 120),
    title: Color32::from_rgb(32, 35, 39),
    edge: GREEN,
};

/// Black or white, whatever is easier to read on this color.
pub fn text_on(c: Color32) -> Color32 {
    if desktop::brightness(c) > 0.65 { Color32::BLACK } else { Color32::WHITE }
}

impl Theme {
    /// The themes to choose from, in groups with a title. Only Linux tells its colors.
    pub const GROUPS: &[(&str, &[Theme])] = &[
        #[cfg(target_os = "linux")]
        ("Like the desktop", &[Theme::System]),
        ("Dark themes", &[Theme::Dark, Theme::Ocean, Theme::Forest, Theme::Violet, Theme::Ember, Theme::Teal, Theme::Berry, Theme::Olive, Theme::Coffee]),
        ("Darker themes", &[
            Theme::Black, Theme::Midnight, Theme::Abyss, Theme::Pine, Theme::Eclipse, Theme::Crimson, Theme::Plum, Theme::Moss, Theme::Espresso,
            Theme::Neon, Theme::Amber, Theme::Lagoon,
        ]),
        ("Light themes", &[Theme::Light, Theme::Sand, Theme::Mint, Theme::Sky, Theme::Lavender, Theme::Blossom]),
    ];

    /// All with the same colors on each computer.
    #[cfg(test)]
    pub fn fixed() -> impl Iterator<Item = Theme> {
        Self::GROUPS.iter().flat_map(|g| g.1).copied().filter(|t| *t != Theme::System)
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::System => "Desktop",
            Theme::Dark => "Dark",
            Theme::Light => "Light",
            Theme::Ocean => "Ocean",
            Theme::Forest => "Forest",
            Theme::Violet => "Violet",
            Theme::Ember => "Ember",
            Theme::Sand => "Sand",
            Theme::Teal => "Teal",
            Theme::Berry => "Berry",
            Theme::Olive => "Olive",
            Theme::Coffee => "Coffee",
            Theme::Neon => "Neon",
            Theme::Mint => "Mint",
            Theme::Sky => "Sky",
            Theme::Lavender => "Lavender",
            Theme::Blossom => "Blossom",
            Theme::Black => "Black",
            Theme::Midnight => "Midnight",
            Theme::Abyss => "Abyss",
            Theme::Pine => "Pine",
            Theme::Eclipse => "Eclipse",
            Theme::Crimson => "Crimson",
            Theme::Plum => "Plum",
            Theme::Moss => "Moss",
            Theme::Espresso => "Espresso",
            Theme::Amber => "Amber",
            Theme::Lagoon => "Lagoon",
        }
    }

    pub fn palette(self) -> Palette {
        let rgb = Color32::from_rgb;
        match self {
            #[cfg(target_os = "linux")]
            Theme::System => system::palette(),
            #[cfg(not(target_os = "linux"))]
            Theme::System => DARK,
            Theme::Dark => DARK,
            Theme::Light => desktop::light(GREEN),
            Theme::Ocean => desktop::tinted(rgb(19, 42, 72), rgb(45, 125, 235), rgb(22, 92, 190)),
            Theme::Forest => desktop::tinted(rgb(18, 52, 39), rgb(34, 150, 98), rgb(20, 116, 74)),
            Theme::Violet => desktop::tinted(rgb(46, 32, 76), rgb(145, 92, 240), rgb(106, 58, 196)),
            Theme::Ember => desktop::tinted(rgb(70, 31, 27), rgb(218, 84, 48), rgb(178, 56, 30)),
            Theme::Sand => desktop::tinted(rgb(250, 236, 208), rgb(178, 96, 16), rgb(240, 178, 72)),
            Theme::Teal => desktop::tinted(rgb(10, 54, 60), rgb(18, 146, 156), rgb(10, 112, 122)),
            Theme::Berry => desktop::tinted(rgb(68, 22, 52), rgb(222, 62, 148), rgb(176, 32, 108)),
            Theme::Olive => desktop::tinted(rgb(48, 52, 20), rgb(132, 146, 36), rgb(98, 110, 22)),
            Theme::Coffee => desktop::tinted(rgb(56, 42, 32), rgb(176, 120, 72), rgb(126, 82, 46)),
            Theme::Neon => desktop::tinted(rgb(14, 14, 18), rgb(190, 242, 40), rgb(190, 242, 40)),
            Theme::Mint => desktop::tinted(rgb(214, 244, 228), rgb(14, 128, 88), rgb(110, 214, 166)),
            Theme::Sky => desktop::tinted(rgb(214, 234, 252), rgb(24, 108, 200), rgb(122, 190, 250)),
            Theme::Lavender => desktop::tinted(rgb(232, 224, 252), rgb(112, 72, 204), rgb(188, 166, 248)),
            Theme::Blossom => desktop::tinted(rgb(254, 224, 234), rgb(200, 48, 108), rgb(250, 160, 190)),
            Theme::Black => desktop::tinted(rgb(8, 8, 9), rgb(92, 104, 120), rgb(0, 0, 0)),
            Theme::Midnight => desktop::tinted(rgb(8, 16, 34), rgb(52, 112, 224), rgb(14, 44, 104)),
            Theme::Abyss => desktop::tinted(rgb(5, 24, 28), rgb(16, 132, 144), rgb(6, 62, 70)),
            Theme::Pine => desktop::tinted(rgb(7, 24, 16), rgb(30, 134, 84), rgb(10, 64, 40)),
            Theme::Eclipse => desktop::tinted(rgb(20, 12, 38), rgb(132, 82, 226), rgb(62, 30, 124)),
            Theme::Crimson => desktop::tinted(rgb(32, 8, 12), rgb(208, 40, 60), rgb(116, 14, 30)),
            Theme::Plum => desktop::tinted(rgb(32, 8, 26), rgb(200, 52, 138), rgb(104, 16, 76)),
            Theme::Moss => desktop::tinted(rgb(21, 24, 8), rgb(118, 132, 34), rgb(60, 68, 14)),
            Theme::Espresso => desktop::tinted(rgb(25, 17, 12), rgb(164, 108, 62), rgb(78, 48, 26)),
            Theme::Amber => desktop::tinted(rgb(18, 14, 8), rgb(255, 176, 32), rgb(255, 176, 32)),
            Theme::Lagoon => desktop::tinted(rgb(8, 15, 19), rgb(50, 214, 236), rgb(50, 214, 236)),
        }
    }
}

/// Makes palettes from a few colors.
mod desktop {
    use super::*;

    /// `t` of `b` in `a`.
    pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    }

    pub fn brightness(c: Color32) -> f32 {
        (c.r() as f32 * 0.299 + c.g() as f32 * 0.587 + c.b() as f32 * 0.114) / 255.0
    }

    /// A palette around the few colors which a desktop tells.
    pub fn palette(window: Color32, field: Color32, button: Color32, text: Color32, accent: Color32) -> Palette {
        let dark = brightness(window) < 0.5;
        let (strong, on_accent) = (
            if dark { Color32::WHITE } else { Color32::BLACK },
            text_on(accent),
        );
        Palette {
            dark,
            panel: window,
            raised: if dark { mix(window, Color32::WHITE, 0.045) } else { mix(window, Color32::WHITE, 0.6) },
            canvas: mix(window, Color32::BLACK, if dark { 0.35 } else { 0.14 }),
            field,
            button: mix(button, text, 0.09),
            hover: mix(button, text, 0.17),
            line: mix(window, text, 0.24),
            soft_line: mix(window, text, 0.13),
            text,
            strong,
            muted: mix(text, window, 0.36),
            accent,
            accent_hover: mix(accent, strong, 0.14),
            on_accent,
            danger: if dark { DARK.danger } else { Color32::from_rgb(190, 40, 35) },
            title: window,
            edge: accent,
        }
    }

    pub fn light(accent: Color32) -> Palette {
        palette(Color32::from_rgb(243, 244, 245), Color32::WHITE, Color32::from_rgb(250, 250, 251), Color32::from_rgb(35, 38, 41), accent)
    }

    /// All parts have the color of the window, so it stands out from other programs.
    pub fn tinted(window: Color32, accent: Color32, title: Color32) -> Palette {
        let (field, text) = if brightness(window) < 0.5 {
            (mix(window, Color32::BLACK, 0.3), mix(window, Color32::WHITE, 0.9))
        } else {
            (mix(window, Color32::WHITE, 0.7), mix(window, Color32::BLACK, 0.85))
        };
        Palette { title, ..palette(window, field, mix(window, text, 0.05), text, accent) }
    }

    /// Settings files of KDE, the most important first.
    #[cfg(any(test, target_os = "linux"))]
    pub struct Kde(pub Vec<String>);

    #[cfg(any(test, target_os = "linux"))]
    impl Kde {
        pub fn get(&self, group: &str, key: &str) -> Option<&str> {
            self.0.iter().find_map(|file| {
                let mut inside = false;
                file.lines().map(str::trim).find_map(|line| {
                    if line.starts_with('[') {
                        inside = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(group);
                        return None;
                    }
                    let (k, v) = line.split_once('=')?;
                    (inside && k.trim() == key).then(|| v.trim())
                })
            })
        }

        fn color(&self, group: &str, key: &str) -> Option<Color32> {
            let v: Vec<u8> = self.get(group, key)?.split(',').map_while(|n| n.trim().parse().ok()).collect();
            (v.len() >= 3).then(|| Color32::from_rgb(v[0], v[1], v[2]))
        }

        pub fn palette(&self) -> Option<Palette> {
            let back = |group: &str| self.color(group, "BackgroundNormal");
            let window = back("Colors:Window")?;
            let accent = self.color("General", "AccentColor").or_else(|| back("Colors:Selection")).unwrap_or(GREEN);
            let text = self.color("Colors:Window", "ForegroundNormal")?;
            Some(palette(window, back("Colors:View").unwrap_or(window), back("Colors:Button").unwrap_or(window), text, accent))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn colors_of_kde() {
            let user = "[General]\nAccentColor=233,61,150\nfont=Inter,10,-1\n[Colors:Window][Inactive]\nBackgroundNormal=1,1,1\n";
            let scheme = "[Colors:Window]\nBackgroundNormal=32,35,38\nForegroundNormal=252,252,252\n\n[Colors:Selection]\nBackgroundNormal=61,174,233\n";
            let p = Kde(vec![user.into(), scheme.into()]).palette().unwrap();
            assert_eq!((p.dark, p.panel, p.accent), (true, Color32::from_rgb(32, 35, 38), Color32::from_rgb(233, 61, 150)));
            assert_eq!(Kde(vec![scheme.into()]).palette().unwrap().accent, Color32::from_rgb(61, 174, 233));
            assert_eq!(Kde(vec![user.into()]).palette(), None);
            assert_eq!(Kde(vec![user.into()]).get("General", "font"), Some("Inter,10,-1"));
        }
    }
}
#[cfg(test)]
pub use desktop::light;

/// Ask the desktop.
#[cfg(target_os = "linux")]
mod system {
    use super::{desktop::*, *};
    use ashpd::desktop::settings::{ColorScheme, Settings};

    fn kde() -> Option<Kde> {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if !desktop.split(':').any(|d| d == "KDE") {
            return None;
        }
        let user = directories::BaseDirs::new()?.config_dir().to_path_buf();
        let system = std::env::var("XDG_CONFIG_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
        let dirs = [user.clone(), user.join("kdedefaults")].into_iter().chain(system.split(':').map(Into::into));
        let mut files = Kde(dirs.filter_map(|d| std::fs::read_to_string(d.join("kdeglobals")).ok()).collect());
        // Often there is only the name of the colors
        let name = files.get("General", "ColorScheme").unwrap_or("BreezeLight").to_string();
        let data = directories::BaseDirs::new()?.data_dir().to_path_buf();
        let scheme = [data, "/usr/share".into()].iter().find_map(|d| std::fs::read_to_string(d.join(format!("color-schemes/{name}.colors"))).ok());
        files.0.extend(scheme);
        Some(files)
    }

    pub fn palette() -> Palette {
        if let Some(p) = kde().and_then(|k| k.palette()) {
            return p;
        }
        let (scheme, accent) = zbus::block_on(async {
            let Ok(s) = Settings::new().await else { return (ColorScheme::NoPreference, None) };
            (s.color_scheme().await.unwrap_or_default(), s.accent_color().await.ok())
        });
        // Values outside of 0 to 1 mean: no accent color
        let part = |v: f64| (0.0..=1.0).contains(&v).then(|| (v * 255.0).round() as u8);
        let accent = accent.and_then(|c| Some(Color32::from_rgb(part(c.red())?, part(c.green())?, part(c.blue())?))).unwrap_or(GREEN);
        if scheme == ColorScheme::PreferDark {
            super::desktop::palette(DARK.panel, DARK.field, DARK.panel, DARK.text, accent)
        } else {
            light(accent)
        }
    }

    /// The font of the desktop.
    pub fn font() -> Option<Vec<u8>> {
        let name = kde().and_then(|k| k.get("General", "font").and_then(|f| f.split(',').next()).map(String::from));
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}", name.as_deref().unwrap_or("sans-serif")]).output().ok()?;
        std::fs::read(String::from_utf8(out.stdout).ok()?).ok()
    }

    /// Change open windows together with the desktop.
    pub fn follow(ctx: Context) {
        use futures_util::StreamExt;
        std::thread::spawn(move || {
            zbus::block_on(async {
                let Ok(s) = Settings::new().await else { return };
                let Ok(changes) = s.receive_setting_changed().await else { return };
                let mut changes = std::pin::pin!(changes);
                while changes.next().await.is_some() {
                    // Many come at once, and KDE writes its file meanwhile
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    if theme(&ctx) != Theme::System {
                        continue;
                    }
                    let p = palette();
                    if p != colors(&ctx) {
                        set_colors(&ctx, p);
                        ctx.request_repaint();
                    }
                }
            });
        });
    }
}

/// The colors in use.
pub fn colors(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(Id::unique("palette"))).unwrap_or(DARK)
}

/// The theme in use.
pub fn theme(ctx: &Context) -> Theme {
    ctx.data(|d| d.get_temp(Id::unique("theme"))).unwrap_or_default()
}

pub fn set_theme(ctx: &Context, t: Theme) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("theme"), t));
    set_colors(ctx, t.palette());
    ctx.request_repaint();
}

/// The font of the system when there is one, else the one of egui.
fn fonts() -> FontDefinitions {
    #[cfg(target_os = "linux")]
    let system = system::font();
    #[cfg(not(target_os = "linux"))]
    let system = std::fs::read(format!("{}/Fonts/segoeui.ttf", std::env::var("WINDIR").unwrap_or_default())).ok();
    let mut fonts = FontDefinitions::default();
    if let Some(data) = system {
        fonts.font_data.insert("system".into(), Arc::new(FontData::from_owned(data)));
        // First, the others stay for signs it doesn't have
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
    }
    fonts
}

pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    // The real windows get this from eframe
    #[cfg(test)]
    ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    // Tests don't depend on the settings of who runs them
    set_theme(ctx, if cfg!(test) { Theme::default() } else { crate::config::Config::load().theme });
    #[cfg(target_os = "linux")]
    system::follow(ctx.clone());
}

pub fn set_colors(ctx: &Context, p: Palette) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("palette"), p));
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| {
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(18.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.spacing.button_padding = vec2(9.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.menu_margin = Margin::same(6);

        let v = &mut s.visuals;
        v.panel_fill = p.panel;
        v.window_fill = p.raised;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(6);
        let shadow = |a: u8| Color32::from_black_alpha(if p.dark { a } else { a / 2 });
        v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: shadow(150) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: shadow(110) };
        v.extreme_bg_color = p.field;
        v.weak_text_color = Some(p.muted);
        v.error_fg_color = p.danger;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(1.0, p.on_accent);
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.soft_line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        // White fields on a white card need an edge
        let edge = if p.dark { Stroke::NONE } else { Stroke::new(1.0, p.line) };
        for (state, fill, line) in [
            (&mut w.inactive, p.button, edge),
            (&mut w.hovered, p.hover, edge),
            (&mut w.active, p.line, Stroke::new(1.0, p.accent)),
            (&mut w.open, p.hover, Stroke::NONE),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = line;
            state.fg_stroke = Stroke::new(1.2, p.text);
            state.corner_radius = CornerRadius::same(5);
            // Things don't grow under the mouse
            state.expansion = 0.0;
        }
        // Checkboxes and the rails of sliders are small, they need more contrast
        let (normal, hovered) = if p.dark { (0.3, 0.38) } else { (0.2, 0.28) };
        (w.inactive.bg_fill, w.hovered.bg_fill) = (desktop::mix(p.panel, p.text, normal), desktop::mix(p.panel, p.text, hovered));
        w.hovered.fg_stroke.color = p.strong;
        w.active.fg_stroke.color = p.strong;
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// What Enter does, one per dialog
    Main,
    Normal,
    /// Loses something
    Danger,
}

/// A button of a dialog.
pub fn button(ui: &mut Ui, label: &str, kind: Kind) -> Response {
    let p = colors(ui.ctx());
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        let mut text = RichText::new(label);
        match kind {
            Kind::Main => {
                w.inactive.bg_stroke = Stroke::NONE;
                w.hovered.bg_stroke = Stroke::NONE;
                w.inactive.weak_bg_fill = p.accent;
                w.hovered.weak_bg_fill = p.accent_hover;
                w.active.weak_bg_fill = p.accent;
                text = text.color(p.on_accent);
            }
            Kind::Danger => {
                w.inactive.bg_stroke = Stroke::NONE;
                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                text = text.color(p.danger);
            }
            Kind::Normal => {}
        }
        ui.spacing_mut().button_padding = vec2(14.0, 6.0);
        ui.add(egui::Button::new(text).min_size(vec2(if kind == Kind::Danger { 0.0 } else { 84.0 }, 32.0)))
    })
    .inner
}

/// A dialog over the dimmed window: title, what it's about, then the content.
pub fn dialog<R>(ctx: &Context, id: &'static str, title: &str, text: &str, content: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
    let p = colors(ctx);
    let frame = Frame::window(&ctx.global_style()).inner_margin(Margin::same(20));
    egui::Modal::new(Id::unique(id)).frame(frame).backdrop_color(Color32::from_black_alpha(140)).show(ctx, |ui| {
        ui.set_width(400.0);
        ui.label(RichText::new(title).size(19.0).color(p.strong));
        ui.label(RichText::new(text).color(p.muted));
        ui.add_space(10.0);
        content(ui)
    })
}

/// The row of buttons at the end of a dialog, from right to left.
pub fn footer<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), content).inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let part = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
            part(c.r()) * 0.2126 + part(c.g()) * 0.7152 + part(c.b()) * 0.0722 + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_theme_is_readable() {
        for t in Theme::fixed() {
            let p = t.palette();
            for (what, text, back, least) in [
                ("text", p.text, p.panel, 7.0),
                ("text of a card", p.text, p.raised, 7.0),
                ("text of a button", p.text, p.hover, 4.5),
                ("hint", p.muted, p.raised, 4.0),
                ("danger", p.danger, p.raised, 4.0),
                ("main button", p.on_accent, p.accent, 3.0),
                ("title bar", text_on(p.title), p.title, 4.5),
            ] {
                let c = contrast(text, back);
                assert!(c >= least, "{}: {what} has a contrast of {c:.1}", t.name());
            }
        }
    }
}
