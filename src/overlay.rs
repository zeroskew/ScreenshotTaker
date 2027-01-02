//! The capture screen: a frozen picture of the desktop on which the user picks an area.

use crate::{
    capture::Desktop,
    config::{Config, Destination, Dimensions},
    doc::IRect,
    platform::Window,
    theme::{Kind, button, colors, footer},
    tiles::Tiles,
    widgets::{self, Icon, line, menu_row},
};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Id, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, ViewportCommand,
    pos2, vec2,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// Screen coordinates
    pub rect: IRect,
    pub title: String,
    pub destination: Destination,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Region,
    Window,
}

pub struct Overlay {
    desktop: Rc<Desktop>,
    destination: Destination,
    pub mode: Mode,
    magnifier: bool,
    color: [u8; 3],
    dimensions: Dimensions,
    ppp: f32,
    tiles: Option<Tiles>,
    /// The part around the mouse, enlarged
    lens: Option<egui::TextureHandle>,
    lens_at: Option<(i32, i32)>,
    cursor: Option<(i32, i32)>,
    start: Option<(i32, i32)>,
    /// With Shift only the width (true) or the height changes
    axis: Option<bool>,
    /// The area is chosen and the menu asks where it goes
    chosen: Option<(IRect, String)>,
    menu_at: Option<Pos2>,
    size: Option<SizeBox>,
    pub outcome: Rc<RefCell<Option<Outcome>>>,
}

/// The box to type the size of the selection.
struct SizeBox {
    w: i32,
    h: i32,
    at: Pos2,
}

/// An area of an exact size with a corner at `start`, on the side of the mouse. Moved if it doesn't fit on the screen.
fn sized(start: (i32, i32), cursor: (i32, i32), (w, h): (i32, i32), screen: (i32, i32)) -> IRect {
    let side = |start: i32, cursor: i32, len: i32, max: i32| {
        let l = if cursor < start { start + 1 - len } else { start };
        l.min(max - len).max(0)
    };
    let (l, t) = (side(start.0, cursor.0, w, screen.0), side(start.1, cursor.1, h, screen.1));
    IRect::new(l, t, l + w, t + h)
}

const LENS_PIXELS: i32 = 25;
const LENS_SIZE: f32 = 200.0;
/// Between the selection and its dimensions
const GAP: f32 = 6.0;

/// Places for the width and the height, above and left of the selection. On the other side, or else inside, when the monitor
/// ends there. The monitors are those at the top and at the left side.
fn beside(r: Rect, width: Vec2, height: Vec2, top: Rect, left: Rect) -> [Rect; 2] {
    let along = |at: f32, len: f32, min: f32, max: f32| (at - len / 2.0).min(max - len).max(min);
    let across = |from: f32, to: f32, len: f32, min: f32, max: f32| {
        if from - GAP - len >= min {
            from - GAP - len
        } else if to + GAP + len <= max {
            to + GAP
        } else {
            from.max(min) + GAP
        }
    };
    [
        Rect::from_min_size(pos2(along(r.center().x, width.x, top.left(), top.right()), across(r.top(), r.bottom(), width.y, top.top(), top.bottom())), width),
        Rect::from_min_size(pos2(across(r.left(), r.right(), height.x, left.left(), left.right()), along(r.center().y, height.y, left.top(), left.bottom())), height),
    ]
}

impl Overlay {
    pub fn new(desktop: Rc<Desktop>, cfg: &Config, mode: Mode, chosen: Option<(IRect, String)>) -> Self {
        Self {
            desktop,
            destination: cfg.destination,
            mode,
            magnifier: cfg.show_magnifier,
            color: cfg.selection_color,
            dimensions: cfg.dimensions,
            ppp: 1.0,
            tiles: None,
            lens: None,
            lens_at: None,
            cursor: None,
            start: None,
            axis: None,
            chosen,
            menu_at: None,
            size: None,
            outcome: Rc::default(),
        }
    }

    /// Pixels of the picture per point of the window. The same as the scaling of the screen, unless the window couldn't get
    /// the size of the picture: Linux decides that itself.
    fn scale(&mut self, window: Rect) -> f32 {
        let (w, h) = self.desktop.image.dimensions();
        self.ppp = (w as f32 / window.width().max(1.0)).max(h as f32 / window.height().max(1.0));
        self.ppp
    }

    /// The selected area in pixels of the picture.
    fn selection(&self) -> Option<IRect> {
        let (cx, cy) = self.cursor?;
        let b = &self.desktop.bounds;
        match self.mode {
            Mode::Region => {
                let (sx, sy) = self.start?;
                if let Some(s) = &self.size {
                    return Some(sized((sx, sy), (cx, cy), (s.w, s.h), (b.w(), b.h())));
                }
                // The pixel under the mouse belongs to the selection
                Some(IRect::new(sx.min(cx), sy.min(cy), sx.max(cx) + 1, sy.max(cy) + 1))
            }
            Mode::Window => {
                let (x, y) = (cx + b.l, cy + b.t);
                let r = self.desktop.window_at(x, y).map_or_else(|| self.desktop.monitor_at(x, y), |w| w.rect);
                Some(r.intersect(b).offset(-b.l, -b.t))
            }
        }
    }

    /// The color of the selection.
    fn tint(&self, alpha: u8) -> Color32 {
        let [r, g, b] = self.color;
        Color32::from_rgba_unmultiplied(r, g, b, alpha)
    }

    /// The monitor at a pixel of the picture, in points of the window.
    fn monitor(&self, x: i32, y: i32) -> Rect {
        let b = self.desktop.bounds;
        let m = self.desktop.monitor_at(x + b.l, y + b.t).offset(-b.l, -b.t);
        Rect::from_min_max(pos2(m.l as f32, m.t as f32) / self.ppp, pos2(m.r as f32, m.b as f32) / self.ppp)
    }

    fn choose(&mut self, ctx: &egui::Context) {
        let Some(r) = self.selection().filter(|r| !r.is_empty()) else { return };
        self.start = None;
        if self.mode == Mode::Region && r.w() <= 2 && r.h() <= 2 {
            return; // A click without dragging
        }
        self.take(ctx, r);
    }

    fn take(&mut self, ctx: &egui::Context, r: IRect) {
        let r = r.offset(self.desktop.bounds.l, self.desktop.bounds.t);
        self.chosen = Some((r, self.desktop.title_for(r)));
        if self.destination != Destination::Picker {
            self.finish(ctx, self.destination);
        }
    }

    fn finish(&mut self, ctx: &egui::Context, destination: Destination) {
        if let Some((rect, title)) = self.chosen.take() {
            *self.outcome.borrow_mut() = Some(Outcome { rect, title, destination });
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn keys(&mut self, ctx: &egui::Context, ppp: f32) {
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Escape) {
            self.chosen = None;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if self.chosen.is_some() {
            return;
        }
        if pressed(Key::Space) {
            self.mode = if self.mode == Mode::Region { Mode::Window } else { Mode::Region };
            self.start = None;
        }
        if pressed(Key::Z) {
            self.magnifier = !self.magnifier;
        }
        let step = if ctx.input(|i| i.modifiers.ctrl) { 10 } else { 1 };
        for (key, dx, dy) in [(Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0), (Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1)] {
            if pressed(key)
                && let Some((x, y)) = self.cursor
            {
                let to = self.clamp(x + dx * step, y + dy * step);
                self.cursor = Some(to);
                ctx.send_viewport_cmd(ViewportCommand::CursorPosition(pos2(to.0 as f32 / ppp, to.1 as f32 / ppp)));
            }
        }
        if pressed(Key::Enter) {
            if self.mode == Mode::Region && self.start.is_none() {
                self.start = self.cursor;
            } else {
                self.choose(ctx);
            }
        }
    }

    fn clamp(&self, x: i32, y: i32) -> (i32, i32) {
        let b = &self.desktop.bounds;
        (x.clamp(0, b.w() - 1), y.clamp(0, b.h() - 1))
    }

    fn mouse(&mut self, ctx: &egui::Context, response: &egui::Response, ppp: f32) {
        // Only when it moved, else it would undo the arrow keys
        let moved = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. })));
        if (moved || self.cursor.is_none())
            && let Some(p) = ctx.pointer_latest_pos()
        {
            let (mut x, mut y) = self.clamp((p.x * ppp).floor() as i32, (p.y * ppp).floor() as i32);
            if ctx.input(|i| i.modifiers.shift)
                && let (Some(_), Some((cx, cy))) = (self.start, self.cursor)
            {
                if self.axis.is_none() && (x, y) != (cx, cy) {
                    self.axis = Some((x - cx).abs() >= (y - cy).abs());
                }
                match self.axis {
                    Some(true) => y = cy,
                    Some(false) => x = cx,
                    None => {}
                }
            } else {
                self.axis = None;
            }
            self.cursor = Some((x, y));
        }
        if response.contains_pointer() && ctx.input(|i| i.pointer.primary_pressed()) {
            self.start = self.cursor;
        }
        if self.mode == Mode::Region
            && ctx.input(|i| i.pointer.secondary_pressed())
            && let (Some(r), Some(at)) = (self.selection(), ctx.pointer_latest_pos())
        {
            self.size = Some(SizeBox { w: r.w(), h: r.h(), at });
            return;
        }
        if ctx.input(|i| i.pointer.primary_released()) && self.start.is_some() {
            self.choose(ctx);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let ppp = self.scale(ctx.content_rect());
        let response = ui.interact(ui.max_rect(), Id::unique("screen"), Sense::click_and_drag());
        // The box has its own keys, and the selection stays while the mouse goes there
        if self.size.is_none() {
            self.keys(&ctx, ppp);
            if self.chosen.is_none() {
                self.mouse(&ctx, &response, ppp);
            }
        }

        let img = &self.desktop.image;
        let tiles = self.tiles.get_or_insert_with(|| {
            let mut t = Tiles::new(&ctx, img.dimensions(), false);
            t.update(img, IRect::new(0, 0, img.width() as i32, img.height() as i32));
            t
        });
        let to_screen = |x: f32, y: f32| pos2(x / ppp, y / ppp);
        let painter = ui.painter().clone();
        tiles.paint(&painter, to_screen);

        let b = self.desktop.bounds;
        let selection = match &self.chosen {
            Some((r, _)) => Some(r.offset(-b.l, -b.t)),
            None => self.selection(),
        };
        if let Some(r) = selection {
            let rect = Rect::from_min_max(to_screen(r.l as f32, r.t as f32), to_screen(r.r as f32, r.b as f32));
            painter.rect(rect, 0.0, self.tint(45), Stroke::new(1.0, self.tint(255)), StrokeKind::Outside);
            let layout = |text: String| painter.layout_no_wrap(text, FontId::proportional(15.0), Color32::WHITE);
            let pad = vec2(10.0, 4.0);
            let label = |r: Rect, galley| {
                painter.rect_filled(r, 4.0, Color32::from_black_alpha(170));
                painter.galley(r.min + pad / 2.0, galley, Color32::WHITE);
            };
            match self.dimensions {
                Dimensions::None => {}
                Dimensions::Center => {
                    let galley = layout(format!("{} × {}", r.w(), r.h()));
                    let (at, align) = if rect.width() > 110.0 && rect.height() > 40.0 {
                        (rect.center(), Align2::CENTER_CENTER)
                    } else {
                        (rect.center_bottom() + vec2(0.0, GAP), Align2::CENTER_TOP)
                    };
                    let place = align.anchor_size(at, galley.size() + pad);
                    label(place.translate((ui.max_rect().min - place.min).max(Vec2::ZERO)), galley);
                }
                Dimensions::Sides => {
                    let (w, h) = (layout(r.w().to_string()), layout(r.h().to_string()));
                    let (top, left) = (self.monitor((r.l + r.r) / 2, r.t), self.monitor(r.l, (r.t + r.b) / 2));
                    let [at_w, at_h] = beside(rect, w.size() + pad, h.size() + pad, top, left);
                    label(at_w, w);
                    label(at_h, h);
                }
            }
        }

        if self.chosen.is_some() {
            ctx.set_cursor_icon(CursorIcon::Default);
            self.menu(&ctx, selection.unwrap_or_default(), ppp);
            return;
        }
        if self.size.is_some() {
            ctx.set_cursor_icon(CursorIcon::Default);
            self.size_box(&ctx);
            return;
        }
        ctx.set_cursor_icon(if self.mode == Mode::Region { CursorIcon::Crosshair } else { CursorIcon::PointingHand });

        let Some((cx, cy)) = self.cursor else { return };
        if self.mode == Mode::Region {
            let at = to_screen(cx as f32 + 0.5, cy as f32 + 0.5);
            if self.start.is_none() {
                let max = ui.max_rect();
                for line in [[pos2(at.x, max.top()), pos2(at.x, max.bottom())], [pos2(max.left(), at.y), pos2(max.right(), at.y)]] {
                    painter.line_segment(line, Stroke::new(1.0, Color32::from_white_alpha(110)));
                    painter.extend(Shape::dashed_line(&line, Stroke::new(1.0, Color32::from_black_alpha(200)), 3.0, 3.0));
                }
            }
            if self.magnifier {
                self.lens(&ctx, &painter, (cx, cy), at, selection.map(|r| Rect::from_min_max(to_screen(r.l as f32, r.t as f32), to_screen(r.r as f32, r.b as f32))));
            }
        }
    }

    fn lens(&mut self, ctx: &egui::Context, painter: &egui::Painter, (cx, cy): (i32, i32), at: Pos2, selection: Option<Rect>) {
        const N: usize = LENS_PIXELS as usize;
        let img = &self.desktop.image;
        if self.lens_at != Some((cx, cy)) {
            let mut px = Vec::with_capacity(N * N);
            for y in cy - LENS_PIXELS / 2..=cy + LENS_PIXELS / 2 {
                for x in cx - LENS_PIXELS / 2..=cx + LENS_PIXELS / 2 {
                    px.push(match img.get_pixel_checked(x.max(-1) as u32, y.max(-1) as u32) {
                        Some(p) => Color32::from_rgb(p[0], p[1], p[2]),
                        None => Color32::BLACK,
                    });
                }
            }
            let image = egui::ColorImage::new([N, N], px);
            match &mut self.lens {
                Some(t) => t.set(image, egui::TextureOptions::NEAREST),
                None => self.lens = Some(ctx.load_texture("lens", image, egui::TextureOptions::NEAREST)),
            }
            self.lens_at = Some((cx, cy));
        }
        let Some(tex) = &self.lens else { return };
        // On the monitor of the mouse, beside it and clear of the selection
        let b = self.desktop.bounds;
        let screen = self.monitor(cx, cy);
        let d = 20.0 + LENS_SIZE / 2.0;
        let place = [vec2(d, d), vec2(-d, -d), vec2(d, -d), vec2(-d, d)].map(|o| Rect::from_center_size(at + o, Vec2::splat(LENS_SIZE)));
        let fits = |r: &&Rect| screen.contains_rect(**r);
        let rect = place
            .iter()
            .filter(fits)
            .find(|r| selection.is_none_or(|s| !s.intersects(**r)))
            .or_else(|| place.iter().find(fits))
            .copied()
            .unwrap_or(place[0]);
        let radius = LENS_SIZE / 2.0;
        egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), rect.size())).corner_radius(radius).paint_at(
            &Ui::new(ctx.clone(), Id::unique("lens"), egui::UiBuilder::new().max_rect(rect).layer_id(painter.layer_id())),
            rect,
        );
        let px = LENS_SIZE / LENS_PIXELS as f32;
        let c = rect.center();
        let line = Stroke::new(px, self.tint(70));
        for v in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
            painter.line_segment([c - v * (radius - 2.0), c - v * px / 2.0], line);
            painter.line_segment([c + v * px / 2.0, c + v * (radius - 2.0)], line);
        }
        painter.rect_stroke(Rect::from_center_size(c, Vec2::splat(px)), 0.0, Stroke::new(1.0, Color32::RED), StrokeKind::Outside);
        painter.circle_stroke(c, radius, Stroke::new(2.0, Color32::from_gray(60)));
        let text = format!("{}, {}", cx + b.l, cy + b.t);
        let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
        let r = Align2::CENTER_CENTER.anchor_size(c + vec2(0.0, radius - 24.0), galley.size() + vec2(8.0, 2.0));
        painter.rect_filled(r, 4.0, Color32::from_black_alpha(170));
        painter.galley(r.min + vec2(4.0, 1.0), galley, Color32::WHITE);
    }

    fn size_box(&mut self, ctx: &egui::Context) {
        let (max_w, max_h) = (self.desktop.bounds.w(), self.desktop.bounds.h());
        let Some(s) = &mut self.size else { return };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        egui::Area::new(Id::unique("size")).order(egui::Order::Foreground).fixed_pos(s.at).constrain(true).show(ctx, |ui| {
            egui::Frame::window(ui.style()).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_width(310.0);
                ui.label(egui::RichText::new("Capture size").size(16.0).color(colors(ctx).strong));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(30.0);
                    let number = |ui: &mut Ui, value: &mut i32, max: i32, name: &str| {
                        let label = ui.label(name).id;
                        widgets::number(ui, value, 1..=max, vec2(90.0, 30.0), &name.to_lowercase()).labelled_by(label)
                    };
                    let width = number(ui, &mut s.w, max_w, "Width");
                    // Ready to type. Letting go of the mouse can take the focus away
                    if ctx.memory(|m| m.focused().is_none()) && !ok {
                        width.request_focus();
                        // Typing replaces the number
                        use egui::text::{CCursor, CCursorRange};
                        let mut state = egui::TextEdit::load_state(ctx, width.id).unwrap_or_default();
                        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(s.w.to_string().len()))));
                        state.store(ctx, width.id);
                    }
                    ui.label(egui::RichText::new("×").color(colors(ctx).muted));
                    number(ui, &mut s.h, max_h, "Height");
                });
                ui.add_space(12.0);
                footer(ui, |ui| {
                    ok |= button(ui, "Capture", Kind::Main).clicked();
                    cancel |= button(ui, "Cancel", Kind::Normal).clicked();
                });
            });
        });
        if cancel {
            // The whole capture, like everywhere else
            (self.size, self.start) = (None, None);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if ok {
            let area = self.selection();
            (self.size, self.start) = (None, None);
            if let Some(r) = area {
                self.take(ctx, r);
            }
        }
    }

    fn menu(&mut self, ctx: &egui::Context, selection: IRect, ppp: f32) {
        let at = *self.menu_at.get_or_insert_with(|| {
            ctx.pointer_latest_pos()
                .unwrap_or(pos2((selection.l + selection.r) as f32 / 2.0 / ppp, (selection.t + selection.b) as f32 / 2.0 / ppp))
        });
        let mut picked = None;
        egui::Area::new(Id::unique("destinations")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_width(230.0);
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (icon, label, key, d) in [
                        (Icon::Pencil, "Open in editor", Key::E, Destination::Editor),
                        (Icon::Save, "Save", Key::S, Destination::Save),
                        (Icon::SaveAs, "Save as…", Key::A, Destination::SaveAs),
                        (Icon::Copy, "Copy to clipboard", Key::C, Destination::Clipboard),
                    ] {
                        if menu_row(ui, icon, label, key.name()).clicked() || ui.input(|i| i.key_pressed(key)) {
                            picked = Some(d);
                        }
                    }
                    ui.add_space(3.0);
                    line(ui);
                    ui.add_space(3.0);
                    if menu_row(ui, Icon::Close, "Cancel", "Esc").clicked() {
                        self.chosen = None;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        });
        if let Some(d) = picked {
            self.finish(ctx, d);
        }
    }
}

/// What a capture needs, taken before the capture screen shows.
pub struct Job {
    pub desktop: Desktop,
    pub cfg: Config,
    pub mode: Mode,
    /// The area, when it's already known
    pub chosen: Option<(IRect, String)>,
    /// Nothing to ask, the capture screen isn't needed
    pub direct: bool,
    /// The area is a place on the screen, "last" captures it again
    pub remember: bool,
    /// Held until the area is cut out
    pub lock: std::fs::File,
}

/// What is left of it after the capture screen.
pub struct Done {
    pub desktop: Rc<Desktop>,
    pub cfg: Config,
    pub remember: bool,
    /// None when the user cancelled
    pub outcome: Rc<RefCell<Option<Outcome>>>,
    pub lock: std::fs::File,
}

/// Without asking anything.
pub fn finish(job: Job) -> Done {
    let outcome = job.chosen.map(|(rect, title)| Outcome { rect, title, destination: job.cfg.destination });
    Done { desktop: Rc::new(job.desktop), cfg: job.cfg, outcome: Rc::new(RefCell::new(outcome)), lock: job.lock, remember: job.remember }
}

type Answer = Rc<RefCell<anyhow::Result<Option<Done>>>>;

struct App {
    jobs: Receiver<anyhow::Result<Option<Job>>>,
    window: Option<Window>,
    active: Option<(Overlay, IRect)>,
    /// Drawn while waiting for a job
    frames: u32,
    /// When the job arrived
    started: Instant,
    revealed: bool,
    /// The last picture had the right size
    drawn: bool,
    answer: Answer,
}

#[derive(Debug, PartialEq)]
enum Step {
    Resize,
    Draw,
    Show,
}

/// What to do before a hidden window can be shown. `fits`: it has its size now, `drawn`: it already had it in the last frame.
/// Windows shows a window without a picture in white.
fn next_step(fits: bool, drawn: bool, waited: Duration) -> Step {
    match (fits, drawn) {
        (true, true) => Step::Show,
        (true, false) => Step::Draw,
        // Never got the size. Better than showing nothing
        _ if waited > Duration::from_millis(500) => Step::Show,
        _ => Step::Resize,
    }
}

impl App {
    fn start(&mut self, job: Job) {
        let Job { desktop, cfg, mode, chosen, lock, remember, .. } = job;
        let desktop = Rc::new(desktop);
        let overlay = Overlay::new(desktop.clone(), &cfg, mode, chosen);
        let outcome = overlay.outcome.clone();
        self.active = Some((overlay, desktop.bounds));
        self.started = Instant::now();
        *self.answer.borrow_mut() = Ok(Some(Done { desktop, cfg, outcome, lock, remember }));
    }

    /// Show the window once a picture of the right size was drawn.
    fn reveal(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some((_, bounds)) = &self.active else { return };
        if self.revealed {
            return;
        }
        ctx.request_repaint();
        let width = ctx.content_rect().width() * ctx.pixels_per_point();
        let Some(window) = self.window else { return };
        let fits = (width - bounds.w() as f32).abs() < 1.0;
        match next_step(fits, self.drawn, self.started.elapsed()) {
            Step::Show => {
                self.revealed = true;
                // The graphics card can still be working on the last picture
                if let Some(gl) = frame.gl() {
                    unsafe { eframe::glow::HasContext::finish(&**gl) };
                }
                crate::platform::reveal(window);
            }
            Step::Draw => {}
            Step::Resize => crate::platform::cover(window, *bounds),
        }
        self.drawn = fits;
    }
}

impl eframe::App for App {
    /// Runs for a hidden window too
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.active.is_some() {
            return;
        }
        match self.jobs.try_recv() {
            Ok(Ok(Some(job))) if !job.direct => self.start(job),
            Ok(other) => {
                *self.answer.borrow_mut() = other.map(|job| job.map(finish));
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(_) => {}
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.reveal(ui.ctx(), frame);
        if let Some((overlay, _)) = &mut self.active {
            overlay.ui(ui);
        } else {
            // Nobody sees this, it loads the font
            ui.label("0123456789 × ScreenshotTaker");
            self.frames += 1;
            match (self.frames, self.window) {
                (1, _) => ui.ctx().request_repaint(),
                // The first frame made it visible
                (_, Some(w)) => crate::platform::hide(w),
                _ => {}
            }
        }
    }
}

/// Show the capture screen.
///
/// `place` is on the monitor to cover. `wait` runs on its own thread as soon as the window is ready, and returns what to show. The window is hidden until then.
pub fn run(place: Pos2, wait: impl FnOnce() -> anyhow::Result<Option<Job>> + Send + 'static) -> anyhow::Result<Option<Done>> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Screenshot Taker capture")
        .with_app_id(crate::platform::APP_ID)
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top();
    viewport = if cfg!(windows) {
        // Gets its size later. It must not take the keyboard focus while it waits
        viewport.with_inner_size([64.0, 64.0]).with_active(false).with_clamp_size_to_monitor_size(false)
    } else {
        // Wayland doesn't let a window choose its place, it opens on the monitor with the mouse. X11 needs a hint
        viewport.with_fullscreen(true).with_position(place)
    };
    let mut options = eframe::NativeOptions { viewport, run_and_return: true, ..Default::default() };
    // Waiting for the screen makes the lines follow the mouse one picture later. Windows doesn't need it against tearing:
    // it puts the windows together itself
    options.glow_options.vsync = !cfg!(windows);
    let answer: Answer = Rc::new(RefCell::new(Ok(None)));
    let a = answer.clone();
    let show = move |cc: &eframe::CreationContext<'_>| {
        crate::theme::apply(&cc.egui_ctx);
        let window = Window::new(cc);
        if let Some(w) = window {
            crate::platform::cloak(w);
        }
        crate::platform::no_animation(cc);
        let (send, jobs) = channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let job = wait();
            let bounds = job.as_ref().ok().and_then(|j| j.as_ref()).filter(|j| !j.direct).map(|j| j.desktop.bounds);
            // The settings may have changed while it waited
            if let Ok(Some(j)) = &job
                && j.cfg.theme != crate::theme::theme(&ctx)
            {
                crate::theme::set_theme(&ctx, j.cfg.theme);
            }
            let _ = send.send(job);
            if let (Some(w), Some(b)) = (window, bounds) {
                crate::platform::cover(w, b);
            }
            ctx.request_repaint();
        });
        App { jobs, window, active: None, frames: 0, started: Instant::now(), revealed: false, drawn: false, answer: a }
    };
    eframe::run_native("ScreenshotTaker", options, Box::new(move |cc| Ok(Box::new(show(cc)))))
        .map_err(|e| anyhow::anyhow!("can't show the capture screen: {e}"))?;
    answer.replace(Ok(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::WindowInfo;
    use egui_kittest::{Harness, kittest::Queryable};

    fn harness<'a>(destination: Destination, mode: Mode) -> Harness<'a, Overlay> {
        let windows = vec![
            WindowInfo { rect: IRect::new(100, 80, 300, 200), title: "Notes".into(), focused: true },
            WindowInfo { rect: IRect::new(50, 50, 500, 350), title: "Back".into(), focused: false },
        ];
        let desktop = Desktop::from_image(crate::render::tests::sample(640, 400), windows);
        let cfg = Config { destination, ..Default::default() };
        let overlay = Overlay::new(Rc::new(desktop), &cfg, mode, None);
        Harness::builder().with_size([640.0, 400.0]).with_context_setup(crate::theme::apply).build_ui_state(|ui, o: &mut Overlay| o.ui(ui), overlay)
    }

    fn drag(h: &mut Harness<Overlay>, a: Pos2, b: Pos2) {
        h.hover_at(a);
        h.step();
        h.drag_at(a);
        h.step();
        h.hover_at(b);
        h.step();
        h.event(egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.step();
        h.step();
    }

    fn right_press_while_dragging(h: &mut Harness<Overlay>, a: Pos2, b: Pos2) {
        h.hover_at(a);
        h.step();
        h.drag_at(a);
        h.step();
        h.hover_at(b);
        h.step();
        for (button, pressed) in [(egui::PointerButton::Secondary, true), (egui::PointerButton::Secondary, false), (egui::PointerButton::Primary, false)] {
            h.event(egui::Event::PointerButton { pos: b, button, pressed, modifiers: Default::default() });
            h.step();
        }
        h.run_steps(3);
    }

    #[test]
    fn right_button_asks_for_the_size() {
        let mut h = harness(Destination::Clipboard, Mode::Region);
        right_press_while_dragging(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
        assert_eq!(h.state().outcome.take(), None);
        shot(&mut h, "overlay-size");
        // Typing replaces the width, Tab goes on to the height
        h.event(egui::Event::Text("200".into()));
        h.run_steps(2);
        assert_eq!(h.state().selection(), Some(IRect::new(20, 30, 220, 80)));
        h.key_press(Key::Tab);
        h.run_steps(3);
        h.event(egui::Event::Text("150".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert_eq!(h.state().outcome.take().unwrap().rect, IRect::new(20, 30, 220, 180));
    }

    #[test]
    fn arrows_change_the_size() {
        let mut h = harness(Destination::Clipboard, Mode::Region);
        right_press_while_dragging(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
        let mut click = |name: &str| {
            h.get_by_label(name).click();
            h.run_steps(4);
            let r = h.state().selection().unwrap();
            (r.w(), r.h())
        };
        assert_eq!(click("Increase width"), (101, 50));
        assert_eq!(click("Increase width"), (102, 50));
        assert_eq!(click("Decrease height"), (102, 49));
        assert_eq!(click("Decrease width"), (101, 49));
        assert_eq!(click("Increase height"), (101, 50));
        // The keyboard goes on in the same field
        h.key_press(Key::ArrowUp);
        h.run_steps(2);
        assert_eq!(h.state().selection().unwrap().h(), 51);
        // Holding the button goes on, until it's released
        let at = h.get_by_label("Increase height").rect().center();
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.run_steps(120);
        shot(&mut h, "overlay-size-arrows");
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
        let held = h.state().selection().unwrap().h();
        assert!(held > 55, "{held}");
        h.run_steps(60);
        assert_eq!(h.state().selection().unwrap().h(), held);
    }

    #[test]
    fn size_box_cancels_the_capture() {
        for key in [false, true] {
            let mut h = harness(Destination::Clipboard, Mode::Region);
            right_press_while_dragging(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
            if key {
                h.key_down(Key::Escape);
            } else {
                h.get_by_label("Cancel").click();
            }
            let closed = (0..4).any(|_| {
                h.step();
                h.output().viewport_output.values().any(|v| v.commands.contains(&ViewportCommand::Close))
            });
            assert!(closed, "key: {key}");
            assert_eq!(h.state().outcome.take(), None);
        }
    }

    #[test]
    fn size_box_captures_with_the_mouse() {
        let mut h = harness(Destination::Clipboard, Mode::Region);
        right_press_while_dragging(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
        h.get_by_label("Capture").click();
        h.run_steps(3);
        assert_eq!(h.state().outcome.take().unwrap().rect, IRect::new(20, 30, 120, 80));
    }

    #[test]
    fn exact_size_stays_on_the_screen() {
        let screen = (640, 400);
        assert_eq!(sized((100, 100), (150, 150), (30, 20), screen), IRect::new(100, 100, 130, 120));
        // Dragged to the left and up: the start is the other corner
        assert_eq!(sized((100, 100), (50, 50), (30, 20), screen), IRect::new(71, 81, 101, 101));
        assert_eq!(sized((600, 390), (610, 395), (100, 50), screen), IRect::new(540, 350, 640, 400));
        assert_eq!(sized((10, 10), (5, 5), (640, 400), screen), IRect::new(0, 0, 640, 400));
    }

    fn shot(h: &mut Harness<Overlay>, name: &str) {
        if let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT") {
            h.render().unwrap().save(format!("{out}/{name}.png")).unwrap();
        }
    }

    #[test]
    fn window_is_shown_only_with_its_picture() {
        // The size arrived late: a frame was drawn, but in the wrong size
        let ms = Duration::from_millis;
        assert_eq!(next_step(false, false, ms(0)), Step::Resize);
        assert_eq!(next_step(true, false, ms(1)), Step::Draw);
        assert_eq!(next_step(true, true, ms(2)), Step::Show);
        // Lost it again
        assert_eq!(next_step(false, true, ms(2)), Step::Resize);
        assert_eq!(next_step(false, false, ms(501)), Step::Show);
    }

    #[test]
    fn dragging_selects_a_region() {
        let mut h = harness(Destination::Clipboard, Mode::Region);
        drag(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
        let o = h.state().outcome.take().unwrap();
        assert_eq!((o.rect, o.destination), (IRect::new(20, 30, 120, 80), Destination::Clipboard));
    }

    #[test]
    fn click_without_drag_captures_nothing() {
        let mut h = harness(Destination::Clipboard, Mode::Region);
        drag(&mut h, pos2(20.0, 30.0), pos2(20.0, 30.0));
        assert_eq!(h.state().outcome.take(), None);
    }

    #[test]
    fn window_mode_takes_the_top_window() {
        let mut h = harness(Destination::Save, Mode::Region);
        h.key_press(Key::Space);
        h.step();
        drag(&mut h, pos2(150.0, 100.0), pos2(150.0, 100.0));
        let o = h.state().outcome.take().unwrap();
        assert_eq!((o.rect, o.title.as_str()), (IRect::new(100, 80, 300, 200), "Notes"));
    }

    #[test]
    fn keyboard_only() {
        let mut h = harness(Destination::Save, Mode::Region);
        h.hover_at(pos2(200.0, 200.0));
        h.step();
        h.key_press(Key::Enter);
        h.step();
        h.key_press_modifiers(egui::Modifiers::CTRL, Key::ArrowRight);
        h.step();
        h.key_press(Key::ArrowDown);
        h.step();
        h.key_press(Key::ArrowDown);
        h.step();
        h.key_press(Key::Enter);
        h.step();
        assert_eq!(h.state().outcome.take().unwrap().rect, IRect::new(200, 200, 211, 203));
    }

    #[test]
    fn picker_asks_for_the_destination() {
        let mut h = harness(Destination::Picker, Mode::Region);
        h.hover_at(pos2(300.0, 150.0));
        h.step();
        shot(&mut h, "overlay-start");
        h.drag_at(pos2(60.0, 60.0));
        h.step();
        h.hover_at(pos2(260.0, 200.0));
        h.step();
        shot(&mut h, "overlay-drag");
        h.event(egui::Event::PointerButton { pos: pos2(260.0, 200.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.step();
        h.step();
        assert_eq!(h.state().outcome.take(), None);
        shot(&mut h, "overlay-menu");
        h.get_by_label_contains("Open in editor").click();
        h.step();
        h.step();
        assert_eq!(h.state().outcome.take().unwrap().destination, Destination::Editor);
    }

    #[test]
    fn dimensions_stay_on_the_monitor() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 400.0));
        let (w, h) = (vec2(40.0, 20.0), vec2(30.0, 20.0));
        let places = |l, t, r, b| beside(Rect::from_min_max(pos2(l, t), pos2(r, b)), w, h, screen, screen).map(|r| (r.min.x, r.min.y));
        assert_eq!(places(100.0, 100.0, 300.0, 200.0), [(180.0, 74.0), (64.0, 140.0)]);
        // No room above and at the left
        assert_eq!(places(0.0, 0.0, 300.0, 200.0), [(130.0, 206.0), (306.0, 90.0)]);
        // No room around it
        assert_eq!(places(0.0, 0.0, 640.0, 400.0), [(300.0, 6.0), (6.0, 190.0)]);
        // Tiny, in a corner
        assert_eq!(places(636.0, 396.0, 640.0, 400.0), [(600.0, 370.0), (600.0, 380.0)]);
    }

    #[test]
    fn selection_has_the_chosen_look() {
        for (dimensions, name) in [(Dimensions::None, "none"), (Dimensions::Center, "center"), (Dimensions::Sides, "sides")] {
            let mut h = harness(Destination::Clipboard, Mode::Region);
            (h.state_mut().dimensions, h.state_mut().color) = (dimensions, [10, 108, 255]);
            h.hover_at(pos2(80.0, 60.0));
            h.step();
            h.drag_at(pos2(80.0, 60.0));
            h.step();
            h.hover_at(pos2(330.0, 180.0));
            h.step();
            shot(&mut h, &format!("overlay-dimensions-{name}"));
        }
    }

    #[test]
    fn escape_cancels() {
        let mut h = harness(Destination::Picker, Mode::Region);
        drag(&mut h, pos2(20.0, 30.0), pos2(119.0, 79.0));
        h.key_press(Key::Escape);
        h.step();
        assert_eq!(h.state().outcome.take(), None);
    }
}
