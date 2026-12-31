//! The document: a captured image plus the drawable objects on top of it, with undo history.

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub const fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

impl std::ops::Add for Pt {
    type Output = Pt;
    fn add(self, o: Pt) -> Pt {
        pt(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Pt {
    type Output = Pt;
    fn sub(self, o: Pt) -> Pt {
        pt(self.x - o.x, self.y - o.y)
    }
}

impl Pt {
    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }
}

/// Integer rectangle, right and bottom are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IRect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl IRect {
    pub fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        Self { l, t, r, b }
    }
    pub fn w(&self) -> i32 {
        (self.r - self.l).max(0)
    }
    pub fn h(&self) -> i32 {
        (self.b - self.t).max(0)
    }
    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        IRect::new(self.l.max(o.l), self.t.max(o.t), self.r.min(o.r), self.b.min(o.b))
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect::new(self.l.min(o.l), self.t.min(o.t), self.r.max(o.r), self.b.max(o.b))
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn offset(&self, dx: i32, dy: i32) -> IRect {
        IRect::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    /// The smallest pixel rectangle covering both points.
    pub fn from_points(a: Pt, b: Pt) -> IRect {
        IRect::new(
            a.x.min(b.x).floor() as i32,
            a.y.min(b.y).floor() as i32,
            a.x.max(b.x).ceil() as i32,
            a.y.max(b.y).ceil() as i32,
        )
    }
    pub fn inflate(&self, d: i32) -> IRect {
        IRect::new(self.l - d, self.t - d, self.r + d, self.b + d)
    }
}

pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Heads {
    None,
    Start,
    End,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Highlight {
    /// Marker pen
    Text,
    /// Darken and blur everything outside the area
    Area,
    /// Remove the colors outside the area
    Grayscale,
    Magnify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Obfuscate {
    Pixelize,
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tool {
    Select,
    Rect,
    Ellipse,
    Line,
    Arrow,
    Freehand,
    Text,
    Bubble,
    Step,
    Highlight,
    Obfuscate,
    Crop,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub line: Rgba,
    pub fill: Rgba,
    pub thickness: f32,
    pub shadow: bool,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub heads: Heads,
    pub highlight: Highlight,
    pub obfuscate: Obfuscate,
    /// Block size of pixelize, radius of blur
    pub strength: u32,
}

pub const RED: Rgba = [255, 0, 0, 255];
pub const CLEAR: Rgba = [0, 0, 0, 0];

impl Default for Style {
    fn default() -> Self {
        Self {
            line: RED,
            fill: CLEAR,
            thickness: 2.0,
            shadow: true,
            font_size: 16.0,
            bold: false,
            italic: false,
            heads: Heads::End,
            highlight: Highlight::Text,
            obfuscate: Obfuscate::Pixelize,
            // Greenshot starts at 5, which leaves larger text readable
            strength: 12,
        }
    }
}

impl Style {
    /// Greenshot's defaults for each tool.
    pub fn for_tool(tool: Tool) -> Style {
        let base = Style::default();
        match tool {
            Tool::Freehand => Style { thickness: 3.0, shadow: false, ..base },
            Tool::Bubble => Style {
                line: [0, 0, 255, 255],
                fill: [255; 4],
                shadow: false,
                bold: true,
                font_size: 20.0,
                ..base
            },
            Tool::Step => Style {
                line: [255; 4],
                fill: [139, 0, 0, 255],
                thickness: 0.0,
                shadow: false,
                ..base
            },
            Tool::Highlight => Style {
                fill: [255, 255, 0, 255],
                thickness: 0.0,
                shadow: false,
                ..base
            },
            Tool::Obfuscate => Style { thickness: 0.0, shadow: false, ..base },
            // The outline of a text box is off, it's rarely wanted around plain text
            Tool::Text => Style { thickness: 0.0, ..base },
            _ => base,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect,
    Ellipse,
    Line,
    Arrow,
    Freehand(Vec<Pt>),
    Text(String),
    Bubble { text: String, tail: Pt },
    Step,
    Highlight,
    /// The seed keeps the noise the same on each repaint and in the export
    Obfuscate { seed: u64 },
    Image(Arc<RgbaImage>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub id: u64,
    pub shape: Shape,
    pub a: Pt,
    pub b: Pt,
    pub style: Style,
}

pub const STEP_SIZE: f32 = 30.0;

impl Object {
    pub fn new(id: u64, tool: Tool, at: Pt, style: Style) -> Option<Object> {
        let (mut a, mut b) = (at, at);
        let shape = match tool {
            Tool::Rect => Shape::Rect,
            Tool::Ellipse => Shape::Ellipse,
            Tool::Line => Shape::Line,
            Tool::Arrow => Shape::Arrow,
            Tool::Freehand => Shape::Freehand(vec![at]),
            Tool::Text => Shape::Text(String::new()),
            // The bubble is dragged out from its target, like in Greenshot
            Tool::Bubble => Shape::Bubble { text: String::new(), tail: at },
            Tool::Step => {
                let h = pt(STEP_SIZE / 2.0, STEP_SIZE / 2.0);
                a = at - h;
                b = at + h;
                Shape::Step
            }
            Tool::Highlight => Shape::Highlight,
            Tool::Obfuscate => Shape::Obfuscate { seed: rand::random() },
            Tool::Select | Tool::Crop => return None,
        };
        Some(Object { id, shape, a, b, style })
    }

    pub fn tool(&self) -> Tool {
        match self.shape {
            Shape::Rect => Tool::Rect,
            Shape::Ellipse => Tool::Ellipse,
            Shape::Line => Tool::Line,
            Shape::Arrow => Tool::Arrow,
            Shape::Freehand(_) => Tool::Freehand,
            Shape::Text(_) => Tool::Text,
            Shape::Bubble { .. } => Tool::Bubble,
            Shape::Step => Tool::Step,
            Shape::Highlight => Tool::Highlight,
            Shape::Obfuscate { .. } => Tool::Obfuscate,
            Shape::Image(_) => Tool::Select,
        }
    }

    pub fn is_linear(&self) -> bool {
        matches!(self.shape, Shape::Line | Shape::Arrow)
    }

    pub fn min(&self) -> Pt {
        pt(self.a.x.min(self.b.x), self.a.y.min(self.b.y))
    }
    pub fn max(&self) -> Pt {
        pt(self.a.x.max(self.b.x), self.a.y.max(self.b.y))
    }
    pub fn center(&self) -> Pt {
        pt((self.a.x + self.b.x) / 2.0, (self.a.y + self.b.y) / 2.0)
    }

    pub fn text(&self) -> Option<&str> {
        match &self.shape {
            Shape::Text(t) | Shape::Bubble { text: t, .. } => Some(t),
            _ => None,
        }
    }
    pub fn text_mut(&mut self) -> Option<&mut String> {
        match &mut self.shape {
            Shape::Text(t) | Shape::Bubble { text: t, .. } => Some(t),
            _ => None,
        }
    }

    pub fn inverts(&self) -> bool {
        matches!(self.shape, Shape::Highlight) && matches!(self.style.highlight, Highlight::Area | Highlight::Grayscale)
    }

    pub fn is_filter(&self) -> bool {
        matches!(self.shape, Shape::Highlight | Shape::Obfuscate { .. })
    }

    /// The pixels of a filter or image object, without outline and shadow.
    pub fn area(&self) -> IRect {
        IRect::new(
            self.min().x.round() as i32,
            self.min().y.round() as i32,
            self.max().x.round() as i32,
            self.max().y.round() as i32,
        )
    }

    /// Everything this object can draw on.
    pub fn draw_bounds(&self) -> IRect {
        let mut r = IRect::from_points(self.a, self.b);
        if let Shape::Bubble { tail, .. } = self.shape {
            let i = IRect::from_points(tail, tail);
            r = IRect::new(r.l.min(i.l), r.t.min(i.t), r.r.max(i.r), r.b.max(i.b));
        }
        let t = self.style.thickness;
        let pad = match self.shape {
            Shape::Arrow => t * 6.0,
            // miter joins at the tip of the tail
            Shape::Bubble { .. } => t * 4.0,
            _ => t,
        };
        // 4 pixels of shadow, and antialiasing
        r.inflate(pad.ceil() as i32 + 6)
    }

    pub fn translate(&mut self, d: Pt) {
        self.a = self.a + d;
        self.b = self.b + d;
        match &mut self.shape {
            Shape::Freehand(points) => points.iter_mut().for_each(|p| *p = *p + d),
            Shape::Bubble { tail, .. } => *tail = *tail + d,
            _ => {}
        }
    }

    /// Apply a mapping of the whole canvas (rotate, scale) to the object.
    pub fn map(&mut self, f: impl Fn(Pt) -> Pt) {
        let (a, b, center) = (self.a, self.b, self.center());
        if matches!(self.shape, Shape::Step) {
            // Stays a circle of the same size
            self.translate(f(center) - center);
            return;
        }
        self.a = f(a);
        self.b = f(b);
        match &mut self.shape {
            Shape::Freehand(points) => points.iter_mut().for_each(|p| *p = f(*p)),
            Shape::Bubble { tail, .. } => *tail = f(*tail),
            _ => {}
        }
    }

    pub fn push_point(&mut self, p: Pt) {
        if let Shape::Freehand(points) = &mut self.shape {
            points.push(p);
            let (mut a, mut b) = (points[0], points[0]);
            for q in points.iter() {
                a = pt(a.x.min(q.x), a.y.min(q.y));
                b = pt(b.x.max(q.x), b.y.max(q.y));
            }
            self.a = a;
            self.b = b;
        }
    }

    /// Change the bounds, freehand points are scaled along.
    pub fn set_bounds(&mut self, a: Pt, b: Pt) {
        if let Shape::Freehand(points) = &mut self.shape {
            let (oa, ob) = (self.a, self.b);
            let scale = |v: f32, o0: f32, o1: f32, n0: f32, n1: f32| {
                if (o1 - o0).abs() < 0.01 { n0 + v - o0 } else { n0 + (v - o0) * (n1 - n0) / (o1 - o0) }
            };
            for p in points.iter_mut() {
                *p = pt(scale(p.x, oa.x, ob.x, a.x, b.x), scale(p.y, oa.y, ob.y, a.y, b.y));
            }
        }
        self.a = a;
        self.b = b;
    }

    pub fn hit(&self, p: Pt, tolerance: f32) -> bool {
        let tol = tolerance + self.style.thickness / 2.0;
        let (min, max) = (self.min(), self.max());
        let inside = p.x >= min.x - tol && p.x <= max.x + tol && p.y >= min.y - tol && p.y <= max.y + tol;
        let filled = self.style.fill[3] > 0;
        match &self.shape {
            Shape::Line | Shape::Arrow => segment_distance(p, self.a, self.b) <= tol + 2.0,
            Shape::Freehand(points) => {
                points.windows(2).any(|w| segment_distance(p, w[0], w[1]) <= tol + 2.0)
                    || points.len() == 1 && (points[0] - p).len() <= tol + 2.0
            }
            Shape::Rect if !filled => {
                inside && !(p.x > min.x + tol && p.x < max.x - tol && p.y > min.y + tol && p.y < max.y - tol)
            }
            Shape::Ellipse => {
                let c = self.center();
                let (rx, ry) = ((max.x - min.x) / 2.0, (max.y - min.y) / 2.0);
                let d = |rx: f32, ry: f32| {
                    if rx <= 0.0 || ry <= 0.0 {
                        return f32::INFINITY;
                    }
                    ((p.x - c.x) / rx).powi(2) + ((p.y - c.y) / ry).powi(2)
                };
                d(rx + tol, ry + tol) <= 1.0 && (filled || d(rx - tol, ry - tol) >= 1.0)
            }
            Shape::Bubble { tail, .. } => inside || segment_distance(p, *tail, self.center()) <= tol + 4.0,
            _ => inside,
        }
    }
}

pub fn segment_distance(p: Pt, a: Pt, b: Pt) -> f32 {
    let d = b - a;
    let l2 = d.x * d.x + d.y * d.y;
    if l2 == 0.0 {
        return (p - a).len();
    }
    let t = (((p.x - a.x) * d.x + (p.y - a.y) * d.y) / l2).clamp(0.0, 1.0);
    (p - pt(a.x + t * d.x, a.y + t * d.y)).len()
}

#[derive(Clone)]
pub struct Document {
    pub base: Arc<RgbaImage>,
    pub objects: Vec<Object>,
    next_id: u64,
}

/// Comparing the pixels would be slow: every edit of the image makes a new one.
impl PartialEq for Document {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.base, &o.base) && self.objects == o.objects
    }
}

impl Document {
    pub fn new(image: RgbaImage) -> Self {
        Self { base: Arc::new(image), objects: Vec::new(), next_id: 1 }
    }

    pub fn bounds(&self) -> IRect {
        IRect::new(0, 0, self.base.width() as i32, self.base.height() as i32)
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn get(&self, id: u64) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn top_at(&self, p: Pt, tolerance: f32) -> Option<u64> {
        self.objects.iter().rev().find(|o| o.hit(p, tolerance)).map(|o| o.id)
    }

    /// Step labels count up in the order they were added.
    pub fn step_number(&self, id: u64) -> usize {
        1 + self
            .objects
            .iter()
            .filter(|o| matches!(o.shape, Shape::Step))
            .take_while(|o| o.id != id)
            .count()
    }

    /// Replace the image by one in which the old image starts at the offset.
    pub fn replace_base(&mut self, image: RgbaImage, offset: Pt) {
        self.base = Arc::new(image);
        self.objects.iter_mut().for_each(|o| o.translate(offset));
    }

    pub fn crop(&mut self, r: IRect) -> bool {
        let r = r.intersect(&self.bounds());
        if r.is_empty() || r == self.bounds() {
            return false;
        }
        let img = image::imageops::crop_imm(&*self.base, r.l as u32, r.t as u32, r.w() as u32, r.h() as u32).to_image();
        self.replace_base(img, pt(-r.l as f32, -r.t as f32));
        true
    }
}

const MAX_UNDO: usize = 100;

/// Undo by snapshots: the image is shared, so a snapshot only costs its objects.
#[derive(Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
}

impl History {
    /// Remember the state from before a change.
    pub fn push(&mut self, before: Document) {
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(doc, prev));
        true
    }
    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(doc, next));
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        Document::new(RgbaImage::from_pixel(100, 80, image::Rgba([255; 4])))
    }

    fn add(d: &mut Document, tool: Tool, a: Pt, b: Pt) -> u64 {
        let id = d.new_id();
        let mut o = Object::new(id, tool, a, Style::for_tool(tool)).unwrap();
        o.b = b;
        d.objects.push(o);
        id
    }

    #[test]
    fn unfilled_rect_is_hit_on_its_outline_only() {
        let mut d = doc();
        let id = add(&mut d, Tool::Rect, pt(10.0, 10.0), pt(60.0, 60.0));
        assert_eq!(d.top_at(pt(10.0, 30.0), 3.0), Some(id));
        assert_eq!(d.top_at(pt(35.0, 35.0), 3.0), None);
        d.get_mut(id).unwrap().style.fill = RED;
        assert_eq!(d.top_at(pt(35.0, 35.0), 3.0), Some(id));
    }

    #[test]
    fn crop_moves_objects_and_undo_restores() {
        let mut d = doc();
        let mut h = History::default();
        let id = add(&mut d, Tool::Rect, pt(20.0, 20.0), pt(40.0, 40.0));
        let before = d.clone();
        assert!(d.crop(IRect::new(10, 5, 50, 45)));
        h.push(before.clone());
        assert_eq!(d.base.dimensions(), (40, 40));
        assert_eq!(d.get(id).unwrap().a, pt(10.0, 15.0));
        assert!(h.undo(&mut d));
        assert!(d == before);
        assert!(h.redo(&mut d));
        assert_eq!(d.base.dimensions(), (40, 40));
        assert!(!h.can_redo());
    }

    #[test]
    fn step_numbers_close_gaps() {
        let mut d = doc();
        let a = add(&mut d, Tool::Step, pt(10.0, 10.0), pt(40.0, 40.0));
        let b = add(&mut d, Tool::Step, pt(50.0, 10.0), pt(80.0, 40.0));
        assert_eq!((d.step_number(a), d.step_number(b)), (1, 2));
        d.objects.retain(|o| o.id != a);
        assert_eq!(d.step_number(b), 1);
    }

    #[test]
    fn freehand_scales_with_bounds() {
        let mut o = Object::new(1, Tool::Freehand, pt(0.0, 0.0), Style::default()).unwrap();
        o.push_point(pt(10.0, 10.0));
        o.set_bounds(pt(0.0, 0.0), pt(20.0, 40.0));
        assert_eq!(o.shape, Shape::Freehand(vec![pt(0.0, 0.0), pt(20.0, 40.0)]));
    }
}
