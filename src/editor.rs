//! The editor window: annotate a capture, then save or copy it.

use crate::{
    config::{Config, State},
    doc::*,
    effects, output,
    render::Renderer,
    theme::{self, Kind},
    widgets::{self, Icon, check, color_button, icon_button, segments},
    tiles::Tiles,
};
use eframe::egui::{
    self, Color32, CursorIcon, Event, Id, Key, KeyboardShortcut, Modifiers, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2, ViewportCommand, pos2, vec2,
};
use image::RgbaImage;
use std::{collections::VecDeque, path::PathBuf, sync::Arc};

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
/// Width of the scroll bars of the canvas
const SCROLL_BAR: f32 = 14.0;
/// On the system clipboard after copying objects, so a later paste knows that they are the newest content
const OBJECTS_MARKER: &str = "[ScreenshotTaker objects]";

const TOOLS: [(Tool, &str, Option<Key>); 12] = [
    (Tool::Select, "Select", Some(Key::Escape)),
    (Tool::Rect, "Rectangle", Some(Key::R)),
    (Tool::Ellipse, "Ellipse", Some(Key::E)),
    (Tool::Line, "Line", Some(Key::L)),
    (Tool::Arrow, "Arrow", Some(Key::A)),
    (Tool::Freehand, "Freehand", Some(Key::F)),
    (Tool::Text, "Text", Some(Key::T)),
    (Tool::Bubble, "Speech bubble", Some(Key::S)),
    (Tool::Step, "Step number", Some(Key::I)),
    (Tool::Highlight, "Highlight", Some(Key::H)),
    (Tool::Obfuscate, "Obfuscate", Some(Key::O)),
    (Tool::Crop, "Crop", Some(Key::C)),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// Drawing a new object from this point
    New(u64, Pt),
    Move(Pt),
    Handle(u64, usize),
    /// Selecting with a rectangle
    Band(Pt),
    Crop(Pt),
    Pan,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Save,
    SaveAs,
    Copy,
    Open,
    Undo,
    Redo,
    CopyObjects,
    CutObjects,
    Duplicate,
    Delete,
    SelectAll,
    ToFront,
    ToBack,
    AutoCrop,
    RotateLeft,
    RotateRight,
    Shadow,
    Border,
    TornEdge,
    Grayscale,
    Invert,
    Enlarge,
    Shrink,
    ZoomIn,
    ZoomOut,
    Zoom100,
    ZoomFit,
    ApplyCrop,
    CancelCrop,
}

const SHORTCUTS: [(Action, Modifiers, Key); 21] = [
    (Action::SaveAs, CTRL_SHIFT, Key::S),
    (Action::Copy, CTRL_SHIFT, Key::C),
    (Action::Enlarge, CTRL_SHIFT, Key::Plus),
    (Action::Shrink, CTRL_SHIFT, Key::Minus),
    (Action::Save, CTRL, Key::S),
    (Action::Open, CTRL, Key::O),
    (Action::Redo, CTRL, Key::Y),
    (Action::Redo, CTRL_SHIFT, Key::Z),
    (Action::Undo, CTRL, Key::Z),
    (Action::Duplicate, CTRL, Key::D),
    (Action::SelectAll, CTRL, Key::A),
    (Action::RotateLeft, CTRL, Key::Comma),
    (Action::RotateRight, CTRL, Key::Period),
    (Action::Shadow, CTRL, Key::Q),
    (Action::Border, CTRL, Key::B),
    (Action::TornEdge, CTRL, Key::T),
    (Action::Grayscale, CTRL, Key::G),
    (Action::Invert, CTRL, Key::I),
    (Action::ZoomOut, CTRL, Key::Minus),
    (Action::Zoom100, CTRL, Key::Num0),
    (Action::ZoomFit, CTRL, Key::Num9),
];

pub struct Editor {
    doc: Document,
    history: History,
    /// The state before the change which is going on
    before: Option<Document>,
    saved: Document,
    cfg: Config,
    state: State,
    title: String,
    renderer: Renderer,
    tiles: Option<Tiles>,
    /// What the tiles show
    shown: Option<Document>,
    tool: Tool,
    selected: Vec<u64>,
    drag: Option<Drag>,
    editing: Option<u64>,
    focus_text: bool,
    crop: Option<IRect>,
    clip: Vec<Object>,
    /// Screen pixels per image pixel, None fits the window
    zoom: Option<f32>,
    pan: Vec2,
    /// Where the mouse holds the handle of a scroll bar
    grab: f32,
    actions: VecDeque<Action>,
    /// Message in the status bar, true for an error
    status: (String, bool),
    resize: Option<(u32, u32, bool)>,
    ask_close: bool,
    /// Where the image was drawn
    origin: Pos2,
    scale: f32,
}

fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

impl Editor {
    pub fn new(image: RgbaImage, title: String, cfg: Config, state: State) -> Self {
        let doc = Document::new(image);
        Self {
            saved: doc.clone(),
            doc,
            history: History::default(),
            before: None,
            cfg,
            state,
            title,
            renderer: Renderer::default(),
            tiles: None,
            shown: None,
            tool: Tool::Select,
            selected: Vec::new(),
            drag: None,
            editing: None,
            focus_text: false,
            crop: None,
            clip: Vec::new(),
            zoom: None,
            pan: Vec2::ZERO,
            grab: 0.0,
            actions: VecDeque::new(),
            status: (String::new(), false),
            resize: None,
            ask_close: false,
            origin: Pos2::ZERO,
            scale: 1.0,
        }
    }

    fn to_screen(&self, p: Pt) -> Pos2 {
        self.origin + vec2(p.x, p.y) * self.scale
    }
    fn to_doc(&self, p: Pos2) -> Pt {
        let v = (p - self.origin) / self.scale;
        pt(v.x, v.y)
    }

    /// Call before each change of the document. Changes until the mouse is released become one undo step.
    fn touch(&mut self) {
        if self.before.is_none() {
            self.before = Some(self.doc.clone());
        }
    }

    fn commit(&mut self) {
        if let Some(b) = self.before.take()
            && b != self.doc
        {
            self.history.push(b);
        }
    }

    fn style(&self) -> (Tool, Style) {
        match self.selected.last().and_then(|id| self.doc.get(*id)) {
            Some(o) => (o.tool(), o.style),
            None => (self.tool, self.state.style(self.tool)),
        }
    }

    fn end_text(&mut self) {
        if let Some(id) = self.editing.take()
            && self.doc.get(id).is_some_and(|o| matches!(&o.shape, Shape::Text(t) if t.trim().is_empty()))
        {
            self.doc.objects.retain(|o| o.id != id);
            self.selected.retain(|s| *s != id);
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        self.end_text();
        self.tool = tool;
        self.selected.clear();
        self.crop = None;
    }

    fn whole_image(&mut self, f: impl FnOnce(&RgbaImage) -> Option<(RgbaImage, Pt)>) {
        if let Some((img, offset)) = f(&self.doc.base) {
            self.touch();
            self.doc.replace_base(img, offset);
        }
    }

    fn rotate(&mut self, right: bool) {
        self.touch();
        let (w, h) = (self.doc.base.width() as f32, self.doc.base.height() as f32);
        let img = if right { image::imageops::rotate90(&*self.doc.base) } else { image::imageops::rotate270(&*self.doc.base) };
        self.doc.base = Arc::new(img);
        for o in &mut self.doc.objects {
            o.map(|p| if right { pt(h - p.y, p.x) } else { pt(p.y, w - p.x) });
        }
    }

    fn scale_image(&mut self, w: u32, h: u32) {
        let (ow, oh) = self.doc.base.dimensions();
        if (w, h) == (ow, oh) || w == 0 || h == 0 {
            return;
        }
        self.touch();
        self.doc.base = Arc::new(image::imageops::resize(&*self.doc.base, w, h, image::imageops::FilterType::Lanczos3));
        let (sx, sy) = (w as f32 / ow as f32, h as f32 / oh as f32);
        self.doc.objects.iter_mut().for_each(|o| o.map(|p| pt(p.x * sx, p.y * sy)));
    }

    fn report<T>(&mut self, r: anyhow::Result<Option<T>>, ok: impl FnOnce(T) -> String) {
        match r {
            Ok(Some(v)) => {
                self.saved = self.doc.clone();
                self.status = (ok(v), false);
            }
            Ok(None) => {}
            Err(e) => self.status = (format!("{e:#}"), true),
        }
    }

    fn run(&mut self, a: Action) {
        if !matches!(a, Action::ZoomIn | Action::ZoomOut | Action::Zoom100 | Action::ZoomFit) {
            self.end_text();
        }
        // Each action is an undo step of its own
        self.commit();
        match a {
            Action::Save => {
                let img = self.renderer.flatten(&self.doc);
                let r = output::save(&img, &self.cfg, &self.title);
                self.report(r.map(Some), |p: PathBuf| format!("Saved {}", p.display()));
            }
            Action::SaveAs => {
                let img = self.renderer.flatten(&self.doc);
                let r = output::save_as(&img, &self.cfg, &self.title);
                self.report(r, |p| format!("Saved {}", p.display()));
            }
            Action::Copy => {
                let img = self.renderer.flatten(&self.doc);
                let r = output::copy_image(&img);
                self.report(r.map(Some), |_| "Copied the image to the clipboard".into());
            }
            Action::Open => {
                let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "gif", "tiff", "tif"]).pick_file() else {
                    return;
                };
                match image::open(&path) {
                    Ok(img) => self.insert(img.to_rgba8()),
                    Err(e) => self.status = (format!("Can't open {}: {e}", path.display()), true),
                }
            }
            Action::Undo | Action::Redo => {
                let done = if a == Action::Undo { self.history.undo(&mut self.doc) } else { self.history.redo(&mut self.doc) };
                if done {
                    let doc = &self.doc;
                    self.selected.retain(|id| doc.get(*id).is_some());
                    self.crop = None;
                }
            }
            Action::CopyObjects | Action::CutObjects => {
                self.clip = self.doc.objects.iter().filter(|o| self.selected.contains(&o.id)).cloned().collect();
                if a == Action::CutObjects {
                    self.run(Action::Delete);
                }
            }
            Action::Duplicate => {
                let copies: Vec<Object> = self.doc.objects.iter().filter(|o| self.selected.contains(&o.id)).cloned().collect();
                self.add_copies(copies);
            }
            Action::Delete => {
                if !self.selected.is_empty() {
                    self.touch();
                    let gone = std::mem::take(&mut self.selected);
                    self.doc.objects.retain(|o| !gone.contains(&o.id));
                }
            }
            Action::SelectAll => {
                self.set_tool(Tool::Select);
                self.selected = self.doc.objects.iter().map(|o| o.id).collect();
            }
            Action::ToFront | Action::ToBack => {
                self.touch();
                let front = a == Action::ToFront;
                let selected = &self.selected;
                self.doc.objects.sort_by_key(|o| selected.contains(&o.id) == front);
            }
            Action::AutoCrop => match effects::auto_crop(&self.doc.base, 10) {
                Some(r) => {
                    self.set_tool(Tool::Crop);
                    self.crop = Some(r);
                }
                None => self.status = ("There is no border to crop".into(), false),
            },
            Action::RotateLeft => self.rotate(false),
            Action::RotateRight => self.rotate(true),
            Action::Shadow => self.whole_image(|i| Some(effects::drop_shadow(i))),
            Action::Border => self.whole_image(|i| Some(effects::border(i, 2, [0, 0, 0, 255]))),
            Action::TornEdge => self.whole_image(|i| Some(effects::torn_edge(i, rand::random()))),
            Action::Grayscale | Action::Invert => self.whole_image(|i| {
                let mut i = i.clone();
                if a == Action::Invert { effects::invert(&mut i) } else { effects::grayscale(&mut i) }
                Some((i, pt(0.0, 0.0)))
            }),
            Action::Enlarge => self.whole_image(|i| effects::resize_canvas(i, 25)),
            Action::Shrink => self.whole_image(|i| effects::resize_canvas(i, -25)),
            Action::ZoomIn => self.step_zoom(true),
            Action::ZoomOut => self.step_zoom(false),
            Action::Zoom100 => {
                self.zoom = Some(1.0);
                self.pan = Vec2::ZERO;
            }
            Action::ZoomFit => {
                self.zoom = None;
                self.pan = Vec2::ZERO;
            }
            Action::ApplyCrop => {
                if let Some(r) = self.crop.take() {
                    self.touch();
                    self.doc.crop(r);
                    self.pan = Vec2::ZERO;
                }
                self.set_tool(Tool::Select);
            }
            Action::CancelCrop => self.set_tool(Tool::Select),
        }
        self.commit();
    }

    fn step_zoom(&mut self, enlarge: bool) {
        const STEPS: [f32; 13] = [0.1, 0.25, 0.33, 0.5, 0.66, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
        let z = self.zoom.unwrap_or(1.0);
        let next = if enlarge { STEPS.iter().find(|s| **s > z * 1.01) } else { STEPS.iter().rev().find(|s| **s < z * 0.99) };
        self.zoom = Some(next.copied().unwrap_or(z));
    }

    fn add_copies(&mut self, copies: Vec<Object>) {
        if copies.is_empty() {
            return;
        }
        self.touch();
        self.selected.clear();
        for mut o in copies {
            o.id = self.doc.new_id();
            o.translate(pt(10.0, 10.0));
            self.selected.push(o.id);
            self.doc.objects.push(o);
        }
        self.tool = Tool::Select;
    }

    /// Add a picture as an object, centered.
    fn insert(&mut self, img: RgbaImage) {
        self.commit();
        self.touch();
        self.set_tool(Tool::Select);
        let (w, h) = (img.width() as f32, img.height() as f32);
        let b = self.doc.bounds();
        let a = pt(((b.w() as f32 - w) / 2.0).max(0.0).round(), ((b.h() as f32 - h) / 2.0).max(0.0).round());
        let id = self.doc.new_id();
        let style = Style { thickness: 0.0, shadow: false, ..Default::default() };
        self.doc.objects.push(Object { id, shape: Shape::Image(Arc::new(img)), a, b: a + pt(w, h), style });
        self.selected = vec![id];
        self.commit();
    }

    fn paste_text(&mut self, text: &str) {
        self.commit();
        if text == OBJECTS_MARKER {
            let copies = self.clip.clone();
            self.add_copies(copies);
            // Pasting again puts the next copy a bit further
            self.clip.iter_mut().for_each(|o| o.translate(pt(10.0, 10.0)));
        } else {
            self.touch();
            let id = self.doc.new_id();
            let Some(mut o) = Object::new(id, Tool::Text, pt(20.0, 20.0), self.state.style(Tool::Text)) else { return };
            o.shape = Shape::Text(text.trim_end().into());
            o.b = o.a + pt((self.doc.base.width() as f32 - 40.0).clamp(40.0, 400.0), 10.0);
            self.doc.objects.push(o);
            self.grow_text(id);
            self.tool = Tool::Select;
            self.selected = vec![id];
        }
        self.commit();
    }

    /// Text which doesn't fit makes its box higher.
    fn grow_text(&mut self, id: u64) {
        let Some(o) = self.doc.get(id) else { return };
        let Some(text) = o.text() else { return };
        let (min, max) = (o.min(), o.max());
        let need = self.renderer.text_height(text, &o.style, max.x - min.x).ceil();
        if need > max.y - min.y
            && let Some(o) = self.doc.get_mut(id)
        {
            o.set_bounds(min, pt(max.x, min.y + need));
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.resize.is_some() || self.ask_close {
            return;
        }
        if self.editing.is_some() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape) || i.consume_key(CTRL, Key::Enter)) {
                self.end_text();
            }
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        for (a, m, k) in SHORTCUTS {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))) {
                self.actions.push_back(a);
            }
        }
        // On many keyboards + needs Shift
        if ctx.input_mut(|i| i.consume_key(CTRL, Key::Plus) || i.consume_key(CTRL, Key::Equals)) {
            self.actions.push_back(Action::ZoomIn);
        }
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                Event::Copy if self.selected.is_empty() => self.actions.push_back(Action::Copy),
                Event::Copy | Event::Cut if !self.selected.is_empty() => {
                    ctx.copy_text(OBJECTS_MARKER.into());
                    self.actions.push_back(if e == Event::Copy { Action::CopyObjects } else { Action::CutObjects });
                }
                Event::Paste(text) => self.paste_text(&text),
                Event::PasteImage(img) => {
                    let data = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                    if let Some(i) = RgbaImage::from_raw(img.resolution()[0] as u32, img.resolution()[1] as u32, data) {
                        self.insert(i);
                    }
                }
                _ => {}
            }
        }
        if ctx.input(|i| i.modifiers.any() && !i.modifiers.shift_only()) {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if self.crop.is_some() && pressed(Key::Enter) {
            self.actions.push_back(Action::ApplyCrop);
        }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.actions.push_back(Action::Delete);
        }
        let step = if ctx.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
        for (k, x, y) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
            if pressed(k) && !self.selected.is_empty() {
                self.touch();
                self.move_selected(pt(x * step, y * step));
            }
        }
        if self.drag.is_none() {
            for (tool, _, key) in TOOLS {
                if key.is_some_and(pressed) {
                    self.set_tool(tool);
                }
            }
        }
    }

    fn move_selected(&mut self, d: Pt) {
        for o in self.doc.objects.iter_mut().filter(|o| self.selected.contains(&o.id)) {
            o.translate(d);
        }
    }

    // ---- canvas

    fn handles(o: &Object) -> Vec<Pt> {
        if o.is_linear() {
            return vec![o.a, o.b];
        }
        let (a, b, c) = (o.min(), o.max(), o.center());
        let mut v = vec![a, pt(c.x, a.y), pt(b.x, a.y), pt(b.x, c.y), b, pt(c.x, b.y), pt(a.x, b.y), pt(a.x, c.y)];
        if let Shape::Bubble { tail, .. } = o.shape {
            v.push(tail);
        }
        v
    }

    fn handle_at(&self, p: Pos2) -> Option<(u64, usize)> {
        let [id] = self.selected[..] else { return None };
        let handles = Self::handles(self.doc.get(id)?);
        // The last ones first, the tail of a bubble can be over its corner
        handles.iter().enumerate().rev().find(|(_, h)| (self.to_screen(**h) - p).length() <= 7.0).map(|(i, _)| (id, i))
    }

    fn drag_handle(&mut self, id: u64, index: usize, p: Pt, shift: bool) {
        let p = pt(p.x.round(), p.y.round());
        let Some(o) = self.doc.get_mut(id) else { return };
        if o.is_linear() {
            let other = if index == 0 { o.b } else { o.a };
            let p = if shift { snap_angle(other, p) } else { p };
            if index == 0 { o.a = p } else { o.b = p }
            return;
        }
        if let (8, Shape::Bubble { tail, .. }) = (index, &mut o.shape) {
            *tail = p;
            return;
        }
        let (mut a, mut b) = (o.min(), o.max());
        let ratio = (b.x - a.x) / (b.y - a.y).max(1.0);
        let left = matches!(index, 0 | 6 | 7);
        let top = matches!(index, 0..=2);
        if index != 1 && index != 5 {
            if left { a.x = p.x.min(b.x - 1.0) } else { b.x = p.x.max(a.x + 1.0) }
        }
        if index != 3 && index != 7 {
            if top { a.y = p.y.min(b.y - 1.0) } else { b.y = p.y.max(a.y + 1.0) }
        }
        // Corners keep the proportions with Shift. Step numbers always stay round, pictures undistorted
        let keep = shift || matches!(o.shape, Shape::Step | Shape::Image(_));
        if keep && index % 2 == 0 {
            let h = ((b.x - a.x) / ratio).round().max(1.0);
            if top { a.y = b.y - h } else { b.y = a.y + h }
        }
        o.set_bounds(a, b);
    }

    fn press(&mut self, screen: Pos2, shift: bool) {
        let p = self.to_doc(screen);
        let at = pt(p.x.round(), p.y.round());
        if self.editing.is_some() {
            // The first click beside a text only ends typing
            self.end_text();
            self.commit();
            return;
        }
        if let Some((id, i)) = self.handle_at(screen) {
            self.touch();
            self.drag = Some(Drag::Handle(id, i));
            return;
        }
        match self.tool {
            Tool::Crop => {
                self.crop = None;
                self.drag = Some(Drag::Crop(p));
            }
            Tool::Select => match self.doc.top_at(p, 4.0 / self.scale) {
                Some(id) => {
                    if shift {
                        match self.selected.iter().position(|s| *s == id) {
                            Some(i) => drop(self.selected.remove(i)),
                            None => self.selected.push(id),
                        }
                    } else if !self.selected.contains(&id) {
                        self.selected = vec![id];
                    }
                    self.touch();
                    self.drag = Some(Drag::Move(at));
                }
                None => {
                    if !shift {
                        self.selected.clear();
                    }
                    self.drag = Some(Drag::Band(p));
                }
            },
            tool => {
                self.touch();
                let id = self.doc.new_id();
                if let Some(o) = Object::new(id, tool, at, self.state.style(tool)) {
                    self.doc.objects.push(o);
                    self.selected = vec![id];
                    self.drag = Some(Drag::New(id, at));
                }
            }
        }
    }

    fn move_to(&mut self, screen: Pos2, shift: bool) {
        let p = self.to_doc(screen);
        let at = pt(p.x.round(), p.y.round());
        match self.drag {
            Some(Drag::Handle(id, i)) => self.drag_handle(id, i, p, shift),
            Some(Drag::Move(last)) => {
                self.move_selected(at - last);
                self.drag = Some(Drag::Move(at));
            }
            Some(Drag::New(id, start)) => {
                let Some(o) = self.doc.get_mut(id) else { return };
                match o.tool() {
                    Tool::Step => {
                        let d = at - o.center();
                        o.translate(d);
                    }
                    Tool::Freehand => o.push_point(p),
                    Tool::Line | Tool::Arrow => o.b = if shift { snap_angle(start, at) } else { at },
                    Tool::Bubble => {
                        // The drag starts at the thing to point at, the bubble keeps some distance
                        let d = at - start;
                        o.a = start + pt(20f32.copysign(d.x), 20f32.copysign(d.y));
                        o.b = at;
                    }
                    _ => {
                        let mut d = at - start;
                        if shift {
                            let s = d.x.abs().max(d.y.abs());
                            d = pt(s.copysign(d.x), s.copysign(d.y));
                        }
                        o.b = start + d;
                    }
                }
            }
            Some(Drag::Crop(start)) => {
                let r = IRect::from_points(start, p).intersect(&self.doc.bounds());
                self.crop = (!r.is_empty()).then_some(r);
            }
            Some(Drag::Band(_) | Drag::Pan) | None => {}
        }
    }

    fn release(&mut self, screen: Pos2) {
        let p = self.to_doc(screen);
        match self.drag.take() {
            Some(Drag::Band(start)) => {
                let r = IRect::from_points(start, p);
                for o in &self.doc.objects {
                    let b = IRect::from_points(o.a, o.b);
                    if b.intersect(&r) == b && !self.selected.contains(&o.id) {
                        self.selected.push(o.id);
                    }
                }
            }
            Some(Drag::New(id, start)) => {
                let Some(o) = self.doc.get_mut(id) else { return };
                let small = (o.b - o.a).len() < 5.0;
                match o.tool() {
                    Tool::Text | Tool::Bubble => {
                        let size = o.style.font_size;
                        let bubble = o.tool() == Tool::Bubble;
                        let d = p - start;
                        if small || bubble && (d.x.abs() < 40.0 || d.y.abs() < 40.0) {
                            o.a = if bubble { start + pt(25.0, 25.0) } else { start };
                            o.b = o.a + pt(size * 10.0, size * if bubble { 2.5 } else { 1.4 });
                        }
                        let (a, b) = (o.min(), o.max());
                        o.set_bounds(a, b);
                        self.editing = Some(id);
                        self.focus_text = true;
                    }
                    Tool::Step | Tool::Freehand => {}
                    // A click without dragging draws nothing
                    _ if small => {
                        self.doc.objects.retain(|o| o.id != id);
                        self.selected.clear();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let ppp = ctx.pixels_per_point();
        let size = vec2(self.doc.base.width() as f32, self.doc.base.height() as f32);
        // The point of the picture under the mouse while zooming
        let mut fixed = None;

        if response.contains_pointer() {
            let (scroll, zoom) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            if zoom != 1.0 {
                let old = self.scale;
                let z = (old * ppp * zoom).clamp(0.05, 16.0);
                fixed = ctx.pointer_latest_pos().map(|p| (p, (p - self.origin) / old));
                self.zoom = Some(z);
            } else {
                self.pan -= scroll;
            }
        }
        // A picture isn't enlarged to fit
        let fit = ((rect.size() - Vec2::splat(20.0)) * ppp / size).min_elem().clamp(0.05, 1.0);
        self.scale = self.zoom.unwrap_or(fit) / ppp;
        // A scroll bar takes space from the other direction, which may then need one too
        let shown = size * self.scale;
        let mut bars = [shown.x > rect.width(), shown.y > rect.height()];
        bars = [shown.x > rect.width() - if bars[1] { SCROLL_BAR } else { 0.0 }, shown.y > rect.height() - if bars[0] { SCROLL_BAR } else { 0.0 }];
        let view = Rect::from_min_max(rect.min, rect.max - vec2(if bars[1] { SCROLL_BAR } else { 0.0 }, if bars[0] { SCROLL_BAR } else { 0.0 }));
        let painter = ui.painter_at(view);
        if let Some((p, v)) = fixed {
            self.pan = view.center() - p + v * self.scale - shown / 2.0;
        }
        let over = ((shown + Vec2::splat(40.0) - view.size()) / 2.0).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-over, over);
        for axis in 0..2 {
            if bars[axis] {
                self.scroll_bar(ui, view, axis, over[axis]);
            }
        }
        let origin = view.center() - size * self.scale / 2.0 - self.pan;
        // On whole pixels the picture stays sharp
        self.origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);

        let (pos, shift, pressed, released, down) = ctx.input(|i| {
            (i.pointer.latest_pos(), i.modifiers.shift, i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down())
        });
        if response.dragged_by(egui::PointerButton::Middle) {
            self.drag = Some(Drag::Pan);
            self.pan -= response.drag_delta();
        } else if self.drag == Some(Drag::Pan) {
            self.drag = None;
        }
        if let Some(pos) = pos {
            if pressed && response.is_pointer_button_down_on() && self.drag.is_none() {
                self.press(pos, shift);
            } else if self.drag.is_some() && (down || released) {
                self.move_to(pos, shift);
            }
            if released {
                self.release(pos);
            }
            if response.double_clicked() {
                if self.crop.is_some_and(|c| c.contains(self.to_doc(pos).x as i32, self.to_doc(pos).y as i32)) {
                    self.actions.push_back(Action::ApplyCrop);
                } else if let [id] = self.selected[..]
                    && self.doc.get(id).is_some_and(|o| o.text().is_some())
                {
                    self.drag = None;
                    self.editing = Some(id);
                    self.focus_text = true;
                }
            }
            if response.hovered() {
                ctx.set_cursor_icon(self.cursor_icon(pos));
            }
        }

        self.refresh(&ctx);
        self.paint(&painter, size);
        self.text_box(ui);
    }

    /// The scroll bar below (axis 0) or right of (axis 1) the view. The picture moves up to `over` to both sides.
    fn scroll_bar(&mut self, ui: &mut Ui, view: Rect, axis: usize, over: f32) {
        let track = if axis == 0 {
            Rect::from_min_size(view.left_bottom(), vec2(view.width(), SCROLL_BAR))
        } else {
            Rect::from_min_size(view.right_top(), vec2(SCROLL_BAR, view.height()))
        };
        let (start, length) = (track.min[axis], track.size()[axis]);
        let handle = (length * length / (length + 2.0 * over)).max(28.0).min(length);
        let room = (length - handle).max(1.0);
        let at = |pan: f32| start + (pan + over) / (2.0 * over) * room;

        let response = ui.interact(track, ui.scope_id().with(("scroll bar", axis)), Sense::drag());
        let held = response.is_pointer_button_down_on();
        if held && let Some(p) = ui.ctx().pointer_latest_pos() {
            if ui.input(|i| i.pointer.any_pressed()) {
                // Beside the handle, its middle jumps to the mouse
                let inside = p[axis] - at(self.pan[axis]);
                self.grab = if (0.0..=handle).contains(&inside) { inside } else { handle / 2.0 };
            }
            self.pan[axis] = ((p[axis] - self.grab - start) / room * 2.0 * over - over).clamp(-over, over);
        }

        let colors = theme::colors(ui.ctx());
        let mut r = track;
        r.min[axis] = at(self.pan[axis]);
        r.max[axis] = r.min[axis] + handle;
        ui.painter().rect_filled(track, 0.0, colors.panel);
        ui.painter().rect_filled(r.shrink(3.0), SCROLL_BAR / 2.0, if held || response.hovered() { colors.muted } else { colors.hover });
    }

    fn cursor_icon(&self, pos: Pos2) -> CursorIcon {
        if let Some((id, i)) = self.handle_at(pos) {
            return match i {
                _ if self.doc.get(id).is_some_and(Object::is_linear) || i == 8 => CursorIcon::Move,
                0 | 4 => CursorIcon::ResizeNwSe,
                2 | 6 => CursorIcon::ResizeNeSw,
                1 | 5 => CursorIcon::ResizeVertical,
                _ => CursorIcon::ResizeHorizontal,
            };
        }
        match self.tool {
            Tool::Select if self.doc.top_at(self.to_doc(pos), 4.0 / self.scale).is_some() => CursorIcon::Move,
            Tool::Select => CursorIcon::Default,
            _ => CursorIcon::Crosshair,
        }
    }

    /// Redraw what changed since the last frame.
    fn refresh(&mut self, ctx: &egui::Context) {
        let all = self.doc.bounds();
        let same_size = self.shown.as_ref().is_some_and(|s| s.base.dimensions() == self.doc.base.dimensions());
        if !same_size {
            self.tiles = Some(Tiles::new(ctx, self.doc.base.dimensions(), true));
        }
        let dirty = match &self.shown {
            Some(s) if Arc::ptr_eq(&s.base, &self.doc.base) => changed_area(s, &self.doc),
            _ => all,
        };
        if dirty.is_empty() {
            return;
        }
        if let (Some(tiles), Some((map, area))) = (&mut self.tiles, self.renderer.render(&self.doc, dirty)) {
            tiles.update(map.data(), area);
        }
        self.shown = Some(self.doc.clone());
    }

    fn paint(&self, painter: &Painter, size: Vec2) {
        let image = Rect::from_min_size(self.origin, size * self.scale);
        checkerboard(painter, image);
        if let Some(t) = &self.tiles {
            t.paint(painter, |x, y| self.to_screen(pt(x, y)));
        }
        painter.rect_stroke(image, 0.0, Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Outside);

        let dashed = |r: Rect| {
            let line = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.add(egui::Shape::closed_line(line[..4].to_vec(), Stroke::new(1.0, Color32::WHITE)));
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.0, Color32::BLACK), 4.0, 4.0));
        };
        for o in self.doc.objects.iter().filter(|o| self.selected.contains(&o.id)) {
            // While drawing only the shape itself shows, a frame would cover its line
            let drawing = matches!(self.drag, Some(Drag::New(id, _)) if id == o.id);
            let one = self.selected.len() == 1;
            let st = &o.style;
            let shows_itself = match o.shape {
                Shape::Rect | Shape::Ellipse | Shape::Text(_) | Shape::Bubble { .. } => {
                    st.fill[3] > 0 || st.thickness > 0.0 && st.line[3] > 0
                }
                _ => true,
            };
            if !o.is_linear() && !(shows_itself && (drawing || one)) {
                // Around the shape, not on its line
                let gap = st.thickness / 2.0 * self.scale + 3.0;
                dashed(Rect::from_two_pos(self.to_screen(o.a), self.to_screen(o.b)).expand(gap));
            }
            if one && !drawing && self.editing.is_none() {
                for h in Self::handles(o) {
                    let r = Rect::from_center_size(self.to_screen(h), Vec2::splat(8.0));
                    painter.rect(r, 1.0, Color32::WHITE, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
                }
            }
        }
        if let Some(Drag::Band(start)) = self.drag
            && let Some(p) = painter.ctx().pointer_latest_pos()
        {
            dashed(Rect::from_two_pos(self.to_screen(start), p));
        }
        if let Some(c) = self.crop {
            let r = Rect::from_min_max(self.to_screen(pt(c.l as f32, c.t as f32)), self.to_screen(pt(c.r as f32, c.b as f32)));
            let dim = Color32::from_black_alpha(130);
            for part in [
                Rect::from_min_max(image.min, pos2(image.right(), r.top())),
                Rect::from_min_max(pos2(image.left(), r.bottom()), image.max),
                Rect::from_min_max(pos2(image.left(), r.top()), r.left_bottom()),
                Rect::from_min_max(r.right_top(), pos2(image.right(), r.bottom())),
            ] {
                painter.rect_filled(part, 0.0, dim);
            }
            dashed(r);
        }
    }

    fn text_box(&mut self, ui: &mut Ui) {
        let Some(id) = self.editing else { return };
        let Some(o) = self.doc.get(id) else { return };
        let rect = Rect::from_two_pos(self.to_screen(o.a), self.to_screen(o.b));
        let style = o.style;
        let mut text = o.text().unwrap_or_default().to_string();
        let edit = egui::Area::new(Id::unique("text")).fixed_pos(rect.min).constrain(false).show(ui.ctx(), |ui| {
            let back = if style.fill[3] > 200 { color(style.fill) } else { Color32::from_gray(250) };
            let edit = egui::TextEdit::multiline(&mut text)
                .font(egui::FontId::proportional((style.font_size * self.scale).max(9.0)))
                .text_color(if style.fill[3] > 200 || style.line != [255; 4] { color(style.line) } else { Color32::BLACK })
                .background_color(back)
                .align(egui::Align2::CENTER_TOP)
                .margin(egui::Margin::ZERO)
                .desired_rows(1)
                .min_size(rect.size())
                .desired_width(rect.width().max(40.0));
            ui.add(edit)
        });
        if std::mem::take(&mut self.focus_text) {
            edit.inner.request_focus();
        }
        if edit.inner.changed() {
            self.touch();
            if let Some(t) = self.doc.get_mut(id).and_then(Object::text_mut) {
                *t = text;
            }
            self.grow_text(id);
        }
    }

    // ---- bars

    fn menu_item(&mut self, ui: &mut Ui, label: &str, a: Action, enabled: bool) {
        let mut b = egui::Button::new(label);
        let key = match a {
            Action::ZoomIn => Some("Ctrl++".to_string()),
            Action::Delete => Some("Del".into()),
            Action::CopyObjects => Some("Ctrl+C".into()),
            Action::CutObjects => Some("Ctrl+X".into()),
            _ => SHORTCUTS.iter().find(|s| s.0 == a).map(|(_, m, k)| ui.ctx().format_shortcut(&KeyboardShortcut::new(*m, *k))),
        };
        if let Some(k) = key {
            b = b.shortcut_text(k);
        }
        if ui.add_enabled(enabled, b).clicked() {
            if matches!(a, Action::CopyObjects | Action::CutObjects) {
                ui.ctx().copy_text(OBJECTS_MARKER.into());
            }
            self.actions.push_back(a);
        }
    }

    fn menus(&mut self, ui: &mut Ui) {
        let any = !self.selected.is_empty();
        egui::MenuBar::new().ui(ui, |ui| {
            // The titles have their own padding
            ui.spacing_mut().item_spacing.x = 0.0;
            bar_menu(ui, "File", |ui| {
                self.menu_item(ui, "Save", Action::Save, true);
                self.menu_item(ui, "Save as…", Action::SaveAs, true);
                self.menu_item(ui, "Copy image", Action::Copy, true);
                ui.separator();
                self.menu_item(ui, "Insert picture…", Action::Open, true);
                ui.separator();
                if ui.button("Settings…").clicked()
                    && let Err(e) = crate::spawn(&["settings"])
                {
                    self.status = (format!("{e:#}"), true);
                }
                if ui.button("Close").clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            bar_menu(ui, "Edit", |ui| {
                self.menu_item(ui, "Undo", Action::Undo, self.history.can_undo());
                self.menu_item(ui, "Redo", Action::Redo, self.history.can_redo());
                ui.separator();
                self.menu_item(ui, "Cut", Action::CutObjects, any);
                self.menu_item(ui, "Copy", Action::CopyObjects, any);
                self.menu_item(ui, "Duplicate", Action::Duplicate, any);
                self.menu_item(ui, "Delete", Action::Delete, any);
                self.menu_item(ui, "Select all", Action::SelectAll, true);
                ui.separator();
                self.menu_item(ui, "Bring to front", Action::ToFront, any);
                self.menu_item(ui, "Send to back", Action::ToBack, any);
            });
            bar_menu(ui, "Image", |ui| {
                self.menu_item(ui, "Crop borders", Action::AutoCrop, true);
                if ui.button("Resize…").clicked() {
                    let (w, h) = self.doc.base.dimensions();
                    self.resize = Some((w, h, true));
                }
                self.menu_item(ui, "Rotate left", Action::RotateLeft, true);
                self.menu_item(ui, "Rotate right", Action::RotateRight, true);
                self.menu_item(ui, "Enlarge canvas", Action::Enlarge, true);
                self.menu_item(ui, "Shrink canvas", Action::Shrink, true);
                ui.separator();
                self.menu_item(ui, "Drop shadow", Action::Shadow, true);
                self.menu_item(ui, "Border", Action::Border, true);
                self.menu_item(ui, "Torn edges", Action::TornEdge, true);
                self.menu_item(ui, "Grayscale", Action::Grayscale, true);
                self.menu_item(ui, "Invert colors", Action::Invert, true);
            });
            bar_menu(ui, "View", |ui| {
                self.menu_item(ui, "Zoom in", Action::ZoomIn, true);
                self.menu_item(ui, "Zoom out", Action::ZoomOut, true);
                self.menu_item(ui, "Actual size", Action::Zoom100, true);
                self.menu_item(ui, "Fit to window", Action::ZoomFit, true);
            });
        });
    }

    /// The icons before the style of the tool.
    fn action_buttons(&mut self, ui: &mut Ui) {
        let undo = self.history.can_undo() || self.before.is_some();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (icon, name, a, on) in [
                (Icon::Save, "Save", Action::Save, true),
                (Icon::Copy, "Copy image", Action::Copy, true),
                (Icon::Undo, "Undo", Action::Undo, undo),
                (Icon::Redo, "Redo", Action::Redo, self.history.can_redo()),
            ] {
                if a == Action::Undo {
                    ui.separator();
                }
                let r = ui.add_enabled_ui(on, |ui| icon_button(ui, icon, name, None)).inner;
                if r.clicked() {
                    self.actions.push_back(a);
                }
                let keys = SHORTCUTS.iter().find(|s| s.0 == a).map(|s| ui.ctx().format_shortcut(&KeyboardShortcut::new(s.1, s.2)));
                let hint = format!("{name} ({})", keys.unwrap_or_default());
                r.on_hover_text(&hint).on_disabled_hover_text(hint);
            }
        });
    }

    fn style_bar(&mut self, ui: &mut Ui) {
        let (tool, old) = self.style();
        let mut s = old;
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            self.action_buttons(ui);
            if tool == Tool::Crop {
                ui.separator();
                match self.crop {
                    Some(c) => {
                        ui.label(format!("{} × {}", c.w(), c.h()));
                        if ui.button("Crop").clicked() {
                            self.actions.push_back(Action::ApplyCrop);
                        }
                        if ui.button("Cancel").clicked() {
                            self.actions.push_back(Action::CancelCrop);
                        }
                    }
                    None => drop(ui.label("Drag over the part to keep")),
                }
                return;
            }
            if tool == Tool::Select {
                return;
            }
            ui.separator();
            let filter = matches!(tool, Tool::Highlight | Tool::Obfuscate);
            match tool {
                Tool::Highlight => {
                    widgets::combo("highlight", highlight_name(s.highlight)).show_ui(ui, |ui| {
                        for h in [Highlight::Text, Highlight::Area, Highlight::Grayscale, Highlight::Magnify] {
                            ui.selectable_value(&mut s.highlight, h, highlight_name(h));
                        }
                    });
                }
                Tool::Obfuscate => {
                    ui.selectable_value(&mut s.obfuscate, Obfuscate::Pixelize, "Pixelize");
                    ui.selectable_value(&mut s.obfuscate, Obfuscate::Blur, "Blur");
                    ui.add(egui::Slider::new(&mut s.strength, 2..=60).text("Strength"));
                }
                _ => {}
            }
            let has_text = matches!(tool, Tool::Text | Tool::Bubble);
            if !filter {
                let name = if has_text || tool == Tool::Step { "Text" } else { "Line" };
                ui.weak(name);
                color_button(ui, &mut s.line, &format!("{name} color"), false);
            }
            if matches!(tool, Tool::Rect | Tool::Ellipse | Tool::Text | Tool::Bubble | Tool::Step)
                || tool == Tool::Highlight && s.highlight == Highlight::Text
            {
                ui.weak("Fill");
                color_button(ui, &mut s.fill, "Fill color", !filter);
            }
            if !filter {
                ui.weak("Width");
                ui.add(egui::DragValue::new(&mut s.thickness).range(0.0..=50.0).speed(0.1).fixed_decimals(0).suffix(" px"));
                s.thickness = s.thickness.round();
            }
            if tool == Tool::Arrow {
                segments(
                    ui,
                    &mut s.heads,
                    &[
                        (Heads::End, Icon::ArrowEnd, "Head at the end"),
                        (Heads::Start, Icon::ArrowStart, "Head at the start"),
                        (Heads::Both, Icon::ArrowBoth, "Heads at both ends"),
                        (Heads::None, Icon::ArrowNone, "No heads"),
                    ],
                );
            }
            if has_text {
                ui.weak("Size");
                ui.add(egui::DragValue::new(&mut s.font_size).range(6.0..=300.0).speed(0.3).fixed_decimals(0).suffix(" px"));
                ui.spacing_mut().item_spacing.x = 2.0;
                widgets::letter_button(ui, egui::RichText::new("B").strong(), "Bold", &mut s.bold);
                widgets::letter_button(ui, egui::RichText::new("I").italics(), "Italic", &mut s.italic);
                ui.spacing_mut().item_spacing.x = 8.0;
            }
            if !filter {
                check(ui, &mut s.shadow, "Shadow");
            }
        });
        if s != old {
            self.state.set_style(tool, s);
            if !self.selected.is_empty() {
                self.touch();
                let ids: Vec<u64> = self.doc.objects.iter().filter(|o| self.selected.contains(&o.id) && o.tool() == tool).map(|o| o.id).collect();
                for id in ids {
                    if let Some(o) = self.doc.get_mut(id) {
                        o.style = s;
                    }
                    self.grow_text(id);
                }
            }
        }
    }

    fn tool_bar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
        ui.add_space(2.0);
        for (tool, name, key) in TOOLS {
            let r = tool_button(ui, tool, name, self.tool == tool);
            if r.clicked() {
                self.set_tool(tool);
            }
            r.on_hover_text(format!("{name} ({})", key.map_or("", |k| k.name())));
            // Shapes, writing, effects
            if matches!(tool, Tool::Select | Tool::Freehand | Tool::Step | Tool::Obfuscate) {
                ui.add_space(2.0);
                widgets::line(ui);
                ui.add_space(2.0);
            }
        }
    }

    /// The picture, small.
    fn preview(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
        ui.painter().rect_filled(rect, 6.0, theme::colors(ui.ctx()).canvas);
        let size = vec2(self.doc.base.width() as f32, self.doc.base.height() as f32);
        let scale = ((rect.size() - Vec2::splat(20.0)) / size).min_elem().min(1.0);
        let image = Rect::from_center_size(rect.center(), size * scale);
        checkerboard(ui.painter(), image);
        if let Some(t) = &self.tiles {
            t.paint(ui.painter(), |x, y| image.min + vec2(x, y) * scale);
        }
        ui.painter().rect_stroke(image, 0.0, ui.visuals().window_stroke, StrokeKind::Outside);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some((mut w, mut h, mut keep)) = self.resize {
            let (ow, oh) = self.doc.base.dimensions();
            let mut done = None;
            let modal = theme::dialog(ctx, "resize", "Resize the image", &format!("It is {ow} × {oh} pixels now."), |ui| {
                let (w0, h0) = (w, h);
                ui.horizontal(|ui| {
                    let size = vec2(90.0, 30.0);
                    let l = ui.label("Width").id;
                    ui.add_sized(size, egui::DragValue::new(&mut w).range(1..=20000)).labelled_by(l);
                    ui.label(egui::RichText::new("×").color(theme::colors(ui.ctx()).muted));
                    let l = ui.label("Height").id;
                    ui.add_sized(size, egui::DragValue::new(&mut h).range(1..=20000)).labelled_by(l);
                });
                ui.add_space(4.0);
                check(ui, &mut keep, "Keep the proportions");
                if keep && w != w0 {
                    h = ((w as f64 * oh as f64 / ow as f64).round() as u32).max(1);
                } else if keep && h != h0 {
                    w = ((h as f64 * ow as f64 / oh as f64).round() as u32).max(1);
                }
                ui.add_space(14.0);
                theme::footer(ui, |ui| {
                    if theme::button(ui, "Resize", Kind::Main).clicked() || enter(ui) {
                        done = Some(true);
                    }
                    if theme::button(ui, "Cancel", Kind::Normal).clicked() {
                        done = Some(false);
                    }
                });
            });
            self.resize = Some((w, h, keep));
            if done == Some(true) {
                self.commit();
                self.scale_image(w, h);
            }
            if done.is_some() || modal.should_close() {
                self.resize = None;
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.ask_close {
            self.end_text();
            if self.doc != self.saved {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.ask_close = true;
            }
        }
        if self.ask_close {
            let mut close = false;
            let text = "It has changes which are not saved or copied yet.";
            let modal = theme::dialog(ctx, "close", "Keep this screenshot?", text, |ui| {
                self.preview(ui);
                ui.add_space(4.0);
                let folder = format!("Saves to {}", self.cfg.output_dir.display());
                ui.add(egui::Label::new(egui::RichText::new(folder).small().color(theme::colors(ui.ctx()).muted)).truncate());
                ui.add_space(14.0);
                theme::footer(ui, |ui| {
                    let mut keep = None;
                    if theme::button(ui, "Save", Kind::Main).clicked() || enter(ui) {
                        keep = Some(Action::Save);
                    }
                    if theme::button(ui, "Copy", Kind::Normal).clicked() {
                        keep = Some(Action::Copy);
                    }
                    if theme::button(ui, "Cancel", Kind::Normal).clicked() {
                        self.ask_close = false;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if theme::button(ui, "Don't save", Kind::Danger).clicked() {
                            self.saved = self.doc.clone();
                            close = true;
                        }
                    });
                    if let Some(a) = keep {
                        self.run(a);
                        // The editor stays open when that failed, the status bar says why
                        close = self.saved == self.doc;
                        self.ask_close = false;
                    }
                });
            });
            if modal.should_close() {
                self.ask_close = false;
            }
            if close {
                self.ask_close = false;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.keyboard(&ctx);
        egui::Panel::top("menu").show(ui, |ui| self.menus(ui));
        egui::Panel::top("style").frame(bar(ui, 4)).show(ui, |ui| self.style_bar(ui));
        egui::Panel::bottom("status").frame(bar(ui, 1)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                let (w, h) = self.doc.base.dimensions();
                ui.weak(format!("{w} × {h} px"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let mut zoom = |ui: &mut Ui, icon, name: &str, a| {
                        if icon_button(ui, icon, name, None).on_hover_text(name).clicked() {
                            self.actions.push_back(a);
                        }
                    };
                    zoom(ui, Icon::Fit, "Fit to window", Action::ZoomFit);
                    zoom(ui, Icon::Plus, "Zoom in", Action::ZoomIn);
                    let percent = format!("{:.0}%", self.scale * ctx.pixels_per_point() * 100.0);
                    if ui.add_sized([52.0, 26.0], egui::Button::new(percent).frame_when_inactive(false)).on_hover_text("Actual size").clicked() {
                        self.actions.push_back(Action::Zoom100);
                    }
                    let mut zoom = |ui: &mut Ui, icon, name: &str, a| {
                        if icon_button(ui, icon, name, None).on_hover_text(name).clicked() {
                            self.actions.push_back(a);
                        }
                    };
                    zoom(ui, Icon::Minus, "Zoom out", Action::ZoomOut);
                    ui.add_space(8.0);
                    // What is left between the two sides
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if !self.status.0.is_empty() {
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);
                            let text = egui::RichText::new(&self.status.0);
                            ui.add(egui::Label::new(if self.status.1 { text.color(ui.visuals().error_fg_color) } else { text }).truncate());
                        }
                    });
                });
            });
        });
        egui::Panel::left("tools").resizable(false).exact_size(47.0).show(ui, |ui| self.tool_bar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::colors(ui.ctx()).canvas)).show(ui, |ui| self.canvas(ui));
        self.dialogs(&ctx);
        while let Some(a) = self.actions.pop_front() {
            self.run(a);
            ctx.request_repaint();
        }
        if self.drag.is_none() && self.editing.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            self.commit();
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        Editor::ui(self, ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        State::update(|s| s.styles.clone_from(&self.state.styles));
    }
}

/// The frame of a bar at the edge of the window.
fn bar(ui: &Ui, y: i8) -> egui::Frame {
    egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(8, y))
}

/// Enter answers a dialog, but not while a button or number field has the focus.
fn enter(ui: &Ui) -> bool {
    ui.ctx().memory(|m| m.focused()).is_none() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn highlight_name(h: Highlight) -> &'static str {
    match h {
        Highlight::Text => "Marker",
        Highlight::Area => "Dim the rest",
        Highlight::Grayscale => "Gray out the rest",
        Highlight::Magnify => "Magnify",
    }
}

/// Nearest multiple of 45 degrees.
fn snap_angle(from: Pt, to: Pt) -> Pt {
    let d = to - from;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    let len = d.x * angle.cos() + d.y * angle.sin();
    pt((from.x + len * angle.cos()).round(), (from.y + len * angle.sin()).round())
}

fn changed_area(old: &Document, new: &Document) -> IRect {
    let all = new.bounds();
    let mut dirty = IRect::default();
    let mut add = |o: &Object| dirty = dirty.union(&if o.inverts() { all } else { o.draw_bounds() });
    let mut steps = false;
    for i in 0..old.objects.len().max(new.objects.len()) {
        let (a, b) = (old.objects.get(i), new.objects.get(i));
        if a != b {
            for o in a.iter().chain(b.iter()) {
                add(o);
                steps |= matches!(o.shape, Shape::Step);
            }
        }
    }
    if steps {
        // Their numbers can change
        new.objects.iter().filter(|o| matches!(o.shape, Shape::Step)).for_each(add);
    }
    dirty.intersect(&all)
}

fn checkerboard(painter: &Painter, r: Rect) {
    let r = r.intersect(painter.clip_rect());
    if !r.is_positive() {
        return;
    }
    painter.rect_filled(r, 0.0, Color32::WHITE);
    const S: f32 = 12.0;
    let mut mesh = egui::Mesh::default();
    for y in 0..(r.height() / S).ceil() as i32 {
        for x in (y % 2..(r.width() / S).ceil() as i32).step_by(2) {
            let c = Rect::from_min_size(r.min + vec2(x as f32, y as f32) * S, Vec2::splat(S)).intersect(r);
            mesh.add_colored_rect(c, Color32::from_gray(215));
        }
    }
    painter.add(mesh);
}

/// A menu of the menu bar. The title of an open menu becomes a tab which shares the outline of the menu.
fn bar_menu(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    let config = egui::containers::menu::MenuConfig::new().style(|s: &mut egui::Style| {
        egui::containers::menu::menu_style(s);
        s.visuals.menu_corner_radius = egui::CornerRadius::ZERO;
    });
    // Goes below the title, which is drawn next
    let tab = ui.painter().add(egui::Shape::Noop);
    let (button, menu) = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding.x = 8.0;
            let w = &mut ui.visuals_mut().widgets;
            w.open.weak_bg_fill = Color32::TRANSPARENT;
            w.open.bg_stroke = Stroke::NONE;
            if egui::Popup::is_any_open(ui.ctx()) {
                let w = &mut ui.visuals_mut().widgets;
                for v in [&mut w.hovered, &mut w.active] {
                    v.weak_bg_fill = Color32::TRANSPARENT;
                    v.bg_stroke = Stroke::NONE;
                }
            }
            egui::containers::menu::MenuButton::new(title).config(config).ui(ui, content)
        })
        .inner;
    let Some(menu) = menu else { return };
    let (fill, line) = (ui.visuals().window_fill, ui.visuals().window_stroke);
    let (b, m) = (button.rect, menu.response.rect);
    let r = Rect::from_min_max(pos2(m.left(), b.top()), pos2(b.right().max(m.left() + 1.0), m.top() + line.width));
    ui.painter().set(tab, egui::epaint::RectShape::new(r, 0.0, fill, line, StrokeKind::Inside));
    // Open the line between the two
    let gap = Rect::from_min_max(pos2(r.left() + line.width, m.top() - 1.0), pos2(r.right() - line.width, m.top() + line.width));
    ui.ctx().layer_painter(menu.response.layer_id).rect_filled(gap, 0.0, fill);
}

fn tool_button(ui: &mut Ui, tool: Tool, name: &str, active: bool) -> Response {
    let panel = ui.visuals().panel_fill;
    widgets::draw_button(ui, name, active, |p, b, c| tool_icon(p, b, c, if active { theme::colors(p.ctx()).accent } else { panel }, tool))
}

fn tool_icon(p: &Painter, b: Rect, c: Color32, back: Color32, tool: Tool) {
    let line = Stroke::new(1.5, c);
    let at = |x: f32, y: f32| b.min + b.size() * vec2(x, y);
    let poly = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(points.iter().map(|q| at(q.0, q.1)).collect(), line));
    };
    let letter = |s: &str, size: f32, color: Color32| {
        p.text(b.center(), egui::Align2::CENTER_CENTER, s, egui::FontId::proportional(size), color);
    };
    match tool {
        Tool::Select => poly(&[(0.2, 0.0), (0.2, 0.9), (0.42, 0.68), (0.6, 1.05), (0.72, 1.0), (0.56, 0.64), (0.88, 0.62), (0.2, 0.0)]),
        Tool::Rect => drop(p.rect_stroke(b.shrink2(vec2(0.0, 2.0)), 0.0, line, StrokeKind::Middle)),
        Tool::Ellipse => drop(p.add(egui::epaint::EllipseShape::stroke(b.center(), b.size() * vec2(0.55, 0.42), line))),
        Tool::Line => poly(&[(0.0, 1.0), (1.0, 0.0)]),
        Tool::Arrow => {
            poly(&[(0.0, 1.0), (1.0, 0.0)]);
            poly(&[(0.45, 0.0), (1.0, 0.0), (1.0, 0.55)]);
        }
        Tool::Freehand => poly(&[(0.0, 0.7), (0.12, 0.35), (0.28, 0.25), (0.4, 0.45), (0.45, 0.75), (0.6, 0.85), (0.78, 0.65), (1.0, 0.2)]),
        Tool::Text => letter("T", 18.0, c),
        Tool::Bubble => poly(&[(0.0, 0.05), (1.0, 0.05), (1.0, 0.65), (0.45, 0.65), (0.2, 1.0), (0.2, 0.65), (0.0, 0.65), (0.0, 0.05)]),
        Tool::Step => {
            p.circle_filled(b.center(), 9.0, c);
            letter("1", 13.0, back);
        }
        Tool::Highlight => {
            p.rect_filled(b.shrink2(vec2(-1.0, 3.0)), 1.0, Color32::from_rgb(240, 220, 0));
            letter("ab", 12.0, Color32::BLACK);
        }
        Tool::Obfuscate => {
            let s = b.width() / 4.0;
            for i in 0..16 {
                let (x, y) = ((i % 4) as f32, (i / 4) as f32);
                let shade = c.gamma_multiply([0.9, 0.35, 0.6, 0.15][((x + y * 3.0) as usize) % 4]);
                p.rect_filled(Rect::from_min_size(b.min + vec2(x, y) * s, Vec2::splat(s)), 0.0, shade);
            }
        }
        Tool::Crop => {
            poly(&[(0.2, -0.1), (0.2, 0.8), (1.1, 0.8)]);
            poly(&[(-0.1, 0.2), (0.8, 0.2), (0.8, 1.1)]);
        }
    }
}

pub fn run(image: RgbaImage, title: String, cfg: Config) -> anyhow::Result<()> {
    let size = vec2((image.width() as f32 + 120.0).clamp(760.0, 1400.0), (image.height() as f32 + 160.0).clamp(520.0, 900.0));
    let name = if title.is_empty() { "Screenshot Taker".into() } else { format!("{title} - Screenshot Taker") };
    let viewport = egui::ViewportBuilder::default().with_title(name).with_app_id(crate::platform::APP_ID).with_inner_size(size).with_icon(crate::icon(64));
    let options = eframe::NativeOptions { viewport, centered: true, run_and_return: true, ..Default::default() };
    let editor = Editor::new(image, title, cfg, State::load());
    eframe::run_native("ScreenshotTaker", options, Box::new(|cc| {
        theme::apply(&cc.egui_ctx);
        Ok(Box::new(crate::curtain::Curtain::new(cc, editor)))
    })).map_err(|e| anyhow::anyhow!("can't open the editor: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    type H<'a> = Harness<'a, Editor>;

    fn harness<'a>() -> H<'a> {
        let e = Editor::new(crate::render::tests::sample(500, 300), "Test".into(), Config::default(), State::default());
        let mut h = Harness::builder().with_size([900.0, 560.0]).with_context_setup(theme::apply).build_ui_state(|ui, e: &mut Editor| e.ui(ui), e);
        h.step();
        h
    }

    fn at(h: &H, x: f32, y: f32) -> Pos2 {
        h.state().to_screen(pt(x, y))
    }

    fn button(h: &mut H, pos: Pos2, pressed: bool) {
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }

    fn drag(h: &mut H, a: (f32, f32), b: (f32, f32)) {
        let (a, b) = (at(h, a.0, a.1), at(h, b.0, b.1));
        h.hover_at(a);
        h.step();
        button(h, a, true);
        h.hover_at(a + (b - a) / 2.0);
        h.step();
        h.hover_at(b);
        h.step();
        button(h, b, false);
        h.step();
    }

    fn key(h: &mut H, m: Modifiers, k: Key) {
        h.key_press_modifiers(m, k);
        h.step();
        h.step();
    }

    fn shot(h: &mut H, name: &str) {
        if let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT") {
            h.render().unwrap().save(format!("{out}/{name}.png")).unwrap();
        }
    }

    #[test]
    fn draw_undo_redo() {
        let mut h = harness();
        h.get_by_label("Rectangle").click();
        h.step();
        h.step();
        drag(&mut h, (50.0, 40.0), (200.0, 120.0));
        let o = &h.state().doc.objects[0];
        assert_eq!((o.a, o.b), (pt(50.0, 40.0), pt(200.0, 120.0)));
        key(&mut h, CTRL, Key::Z);
        assert!(h.state().doc.objects.is_empty());
        key(&mut h, CTRL, Key::Y);
        assert_eq!(h.state().doc.objects.len(), 1);
    }

    #[test]
    fn the_shape_shows_while_drawing() {
        // The line of a rectangle: during the drag, and selected after it (away from the handles)
        let red = |h: &mut H, y: f32| {
            let p = at(h, 90.0, y);
            let img = h.render().unwrap();
            (-1..=1).any(|d| {
                let c = img.get_pixel(p.x as u32, (p.y as i32 + d) as u32);
                c[0] > 200 && c[1] < 80 && c[2] < 80
            })
        };
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::R);
        let (a, b) = (at(&h, 50.0, 40.0), at(&h, 250.0, 160.0));
        h.hover_at(a);
        h.step();
        button(&mut h, a, true);
        assert!(!red(&mut h, 40.0));
        h.hover_at(b);
        h.step();
        h.step();
        shot(&mut h, "editor-drawing");
        assert!(red(&mut h, 40.0) && red(&mut h, 160.0));
        button(&mut h, b, false);
        h.step();
        assert!(red(&mut h, 40.0) && red(&mut h, 160.0));
        shot(&mut h, "editor-drawn");
    }

    #[test]
    fn move_and_resize_with_the_mouse() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::R);
        drag(&mut h, (50.0, 40.0), (150.0, 100.0));
        key(&mut h, Modifiers::NONE, Key::Escape);
        drag(&mut h, (80.0, 40.0), (90.0, 60.0));
        let o = h.state().doc.objects[0].clone();
        assert_eq!((o.a, o.b), (pt(60.0, 60.0), pt(160.0, 120.0)));
        // the bottom right handle
        drag(&mut h, (160.0, 120.0), (200.0, 200.0));
        assert_eq!(h.state().doc.objects[0].b, pt(200.0, 200.0));
        // each of the three is one undo step
        key(&mut h, CTRL, Key::Z);
        key(&mut h, CTRL, Key::Z);
        assert_eq!(h.state().doc.objects[0].a, pt(50.0, 40.0));
        key(&mut h, CTRL, Key::Z);
        assert!(h.state().doc.objects.is_empty());
    }

    #[test]
    fn typing_text() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::T);
        drag(&mut h, (50.0, 40.0), (250.0, 80.0));
        assert!(h.state().editing.is_some());
        h.event(Event::Text("Hello rect".into()));
        h.step();
        // letters go to the text, not to the tools
        key(&mut h, Modifiers::NONE, Key::R);
        assert_eq!(h.state().tool, Tool::Text);
        key(&mut h, Modifiers::NONE, Key::Escape);
        assert_eq!(h.state().doc.objects[0].text(), Some("Hello rect"));
        assert!(h.state().editing.is_none());
        key(&mut h, CTRL, Key::Z);
        assert!(h.state().doc.objects.is_empty());
        // a text without letters isn't kept
        drag(&mut h, (50.0, 40.0), (250.0, 80.0));
        key(&mut h, Modifiers::NONE, Key::Escape);
        assert!(h.state().doc.objects.is_empty() && !h.state().history.can_undo());
    }

    #[test]
    fn crop_needs_confirmation() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::C);
        drag(&mut h, (100.0, 50.0), (300.0, 150.0));
        assert_eq!(h.state().doc.base.dimensions(), (500, 300));
        shot(&mut h, "editor-crop");
        key(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(h.state().doc.base.dimensions(), (200, 100));
        key(&mut h, CTRL, Key::Z);
        assert_eq!(h.state().doc.base.dimensions(), (500, 300));
    }

    #[test]
    fn copy_paste_and_delete_objects() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::A);
        drag(&mut h, (50.0, 40.0), (150.0, 100.0));
        h.event(Event::Copy);
        h.step();
        h.event(Event::Paste(OBJECTS_MARKER.into()));
        h.step();
        h.step();
        assert_eq!(h.state().doc.objects.len(), 2);
        assert_eq!(h.state().doc.objects[1].a, pt(60.0, 50.0));
        key(&mut h, Modifiers::NONE, Key::Delete);
        assert_eq!(h.state().doc.objects.len(), 1);
        h.event(Event::Paste("some text".into()));
        h.step();
        assert_eq!(h.state().doc.objects[1].text(), Some("some text"));
    }

    #[test]
    fn rotating_four_times_changes_nothing() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::A);
        drag(&mut h, (50.0, 40.0), (150.0, 100.0));
        let before = h.state().doc.clone();
        for _ in 0..4 {
            key(&mut h, CTRL, Key::Period);
        }
        assert_eq!(h.state().doc.objects, before.objects);
        assert!(h.state().doc.base == before.base);
        key(&mut h, CTRL, Key::Comma);
        assert_eq!(h.state().doc.base.dimensions(), (300, 500));
        assert_eq!(h.state().doc.objects[0].a, pt(40.0, 450.0));
    }

    #[test]
    fn screen_shows_the_same_as_a_full_render() {
        // Many small changes, each redraws only its part. The changed areas have to cover them all
        let mut e = Editor::new(crate::render::tests::sample(640, 400), String::new(), Config::default(), State::default());
        let demo = crate::render::tests::demo();
        let mut screen = e.renderer.render(&e.doc, e.doc.bounds()).unwrap().0;
        let mut steps: Vec<Document> = vec![e.doc.clone()];
        for o in &demo.objects {
            let mut d = steps.last().unwrap().clone();
            d.objects.push(o.clone());
            steps.push(d);
        }
        for i in 0..demo.objects.len() {
            let mut d = steps.last().unwrap().clone();
            d.objects[i].translate(pt(7.0, 5.0));
            steps.push(d);
        }
        for highlight in [Highlight::Area, Highlight::Text] {
            let mut d = steps.last().unwrap().clone();
            d.objects.iter_mut().for_each(|o| o.style.highlight = highlight);
            steps.push(d);
        }
        while steps.last().unwrap().objects.len() > 1 {
            let mut d = steps.last().unwrap().clone();
            d.objects.remove(1);
            steps.push(d);
        }
        for w in steps.windows(2) {
            let dirty = changed_area(&w[0], &w[1]);
            if let Some((map, area)) = e.renderer.render(&w[1], dirty) {
                for y in area.t..area.b {
                    for x in area.l..area.r {
                        screen.pixels_mut()[(y * 640 + x) as usize] = map.pixel((x - area.l) as u32, (y - area.t) as u32).unwrap();
                    }
                }
            }
            let full = e.renderer.render(&w[1], w[1].bounds()).unwrap().0;
            let off = screen.data().iter().zip(full.data()).position(|(a, b)| a.abs_diff(*b) > 2);
            assert_eq!(off.map(|i| (i / 4 % 640, i / 4 / 640)), None, "{dirty:?}, {} objects", w[1].objects.len());
        }
    }

    #[test]
    fn style_changes_apply_to_the_selection() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::R);
        drag(&mut h, (50.0, 40.0), (150.0, 100.0));
        h.get_by_label("Shadow").click();
        h.step();
        h.step();
        assert!(!h.state().doc.objects[0].style.shadow);
        assert!(!h.state().state.style(Tool::Rect).shadow);
        assert!(h.state().state.style(Tool::Arrow).shadow);
    }

    #[test]
    fn icons_undo_and_redo() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::R);
        drag(&mut h, (50.0, 40.0), (150.0, 100.0));
        for (name, left) in [("Undo", 0), ("Redo", 1)] {
            h.get_by_label(name).click();
            h.step();
            h.step();
            assert_eq!(h.state().doc.objects.len(), left, "{name}");
        }
        // Nothing left to redo
        h.get_by_label("Redo").click();
        h.step();
        h.step();
        assert_eq!(h.state().doc.objects.len(), 1);
        assert!(h.query_by_label("Save").is_some() && h.query_by_label("Copy image").is_some());
    }

    #[test]
    fn scroll_bars_of_an_enlarged_picture() {
        let mut h = harness();
        // The bar would be here, right of the picture
        let (top, bottom) = (pos2(893.0, 100.0), pos2(893.0, 510.0));
        h.hover_at(top);
        button(&mut h, top, true);
        button(&mut h, top, false);
        assert_eq!(h.state().pan, Vec2::ZERO);

        h.state_mut().zoom = Some(4.0);
        h.step();
        h.step();
        shot(&mut h, "scroll-bars");
        // A press on the track moves the handle there, then it follows the mouse
        h.hover_at(top);
        h.step();
        button(&mut h, top, true);
        let up = h.state().pan;
        assert!(up.y < -300.0 && up.x == 0.0, "{up:?}");
        h.hover_at(bottom);
        h.step();
        button(&mut h, bottom, false);
        let down = h.state().pan;
        assert!(down.y > 300.0 && down.x == 0.0, "{down:?}");
        // The end of the picture shows, and nothing was drawn or selected
        assert!(at(&h, 0.0, 300.0).y < 520.0);
        assert!(h.state().doc == h.state().saved && h.state().drag.is_none());
        // Holding the handle without moving it changes nothing
        let handle = pos2(893.0, 480.0);
        h.hover_at(handle);
        h.step();
        button(&mut h, handle, true);
        button(&mut h, handle, false);
        assert!((h.state().pan - down).length() < 0.1);

        // Zooming keeps the point under the mouse, also when the bars appear
        h.state_mut().zoom = Some(1.0);
        h.state_mut().pan = Vec2::ZERO;
        h.step();
        h.step();
        let mouse = at(&h, 200.0, 130.0);
        h.hover_at(mouse);
        h.step();
        h.event(Event::Zoom(3.0));
        h.step();
        h.step();
        assert!(h.state().scale > 2.0 && (at(&h, 200.0, 130.0) - mouse).length() < 2.0);
    }

    #[test]
    fn picture_of_the_editor() {
        let mut h = harness();
        h.state_mut().doc = crate::render::tests::demo();
        h.step();
        let id = h.state().doc.objects.iter().find(|o| o.tool() == Tool::Bubble).unwrap().id;
        h.state_mut().selected = vec![id];
        h.step();
        h.step();
        shot(&mut h, "editor");
        h.state_mut().selected.clear();
        h.step();
        h.get_by_label("Edit").click();
        h.step();
        h.step();
        shot(&mut h, "editor-menu");
    }

    #[test]
    fn pictures_of_the_themes() {
        let mut h = harness();
        h.state_mut().doc = crate::render::tests::demo();
        for &t in crate::config::Theme::ALL.iter().filter(|t| **t != crate::config::Theme::System) {
            theme::set_theme(&h.ctx.clone(), t);
            h.step();
            h.step();
            assert_eq!(theme::colors(&h.ctx), t.palette());
            shot(&mut h, &format!("editor-{}", t.name()));
        }
    }

    #[test]
    fn closing_asks_about_unsaved_changes() {
        let mut h = harness();
        key(&mut h, Modifiers::NONE, Key::A);
        drag(&mut h, (50.0, 40.0), (250.0, 160.0));
        h.state_mut().ask_close = true;
        h.step();
        h.step();
        h.step();
        shot(&mut h, "dialog-close");
        theme::set_colors(&h.ctx.clone(), theme::light(Color32::from_rgb(61, 174, 233)));
        h.step();
        h.step();
        shot(&mut h, "dialog-close-light");
        // Tools don't react below the dialog
        key(&mut h, Modifiers::NONE, Key::R);
        assert_eq!(h.state().tool, Tool::Arrow);
        h.get_by_label("Cancel").click();
        h.step();
        h.step();
        assert!(!h.state().ask_close && h.state().doc != h.state().saved);
        h.state_mut().ask_close = true;
        h.step();
        h.step();
        h.get_by_label("Don't save").click();
        h.step();
        h.step();
        assert!(!h.state().ask_close && h.state().doc == h.state().saved);
        h.state_mut().resize = Some((500, 300, true));
        h.step();
        h.step();
        h.step();
        shot(&mut h, "dialog-resize");
    }
}
