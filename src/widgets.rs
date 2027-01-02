//! The controls of the windows: icons, switches, color buttons, rows of settings.

use crate::{
    config::Theme,
    doc::Rgba,
    theme::{colors, text_on},
};
use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, FontId, Id, Layout, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, ecolor::Hsva, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Save,
    SaveAs,
    Copy,
    Undo,
    Redo,
    Pencil,
    Close,
    Camera,
    Folder,
    Keyboard,
    Info,
    Contrast,
    Plus,
    Minus,
    Fit,
    Up,
    Down,
    ArrowEnd,
    ArrowStart,
    ArrowBoth,
    ArrowNone,
}

/// Draws in a square, best with 16 points.
pub fn icon(p: &Painter, r: Rect, icon: Icon, color: Color32) {
    let line = Stroke::new(r.width() / 16.0 * 1.4, color);
    let at = |x: f32, y: f32| r.min + r.size() * vec2(x, y) / 16.0;
    let open = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|q| at(q.0, q.1)).collect(), line));
    };
    let closed = |points: &[(f32, f32)]| {
        p.add(Shape::closed_line(points.iter().map(|q| at(q.0, q.1)).collect(), line));
    };
    let frame = |x: f32, y: f32, w: f32, h: f32, round: f32| {
        p.rect_stroke(Rect::from_min_max(at(x, y), at(x + w, y + h)), round * r.width() / 16.0, line, StrokeKind::Middle);
    };
    let mirrored = |flip: bool, points: &[(f32, f32)]| {
        open(&points.iter().map(|q| (if flip { 16.0 - q.0 } else { q.0 }, q.1)).collect::<Vec<_>>());
    };
    match icon {
        Icon::Info => {
            p.circle_stroke(at(8.0, 8.0), r.width() / 16.0 * 6.5, line);
            p.circle_filled(at(8.0, 5.0), r.width() / 16.0, color);
            open(&[(8.0, 7.3), (8.0, 11.5)]);
        }
        Icon::Contrast => {
            let radius = r.width() / 16.0 * 6.5;
            p.circle_stroke(at(8.0, 8.0), radius, line);
            let half = (0..=16).map(|i| at(8.0, 8.0) + Vec2::angled(std::f32::consts::PI * (i as f32 / 16.0 - 0.5)) * radius).collect();
            p.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Save | Icon::SaveAs => {
            closed(&[(1.5, 1.5), (11.5, 1.5), (14.5, 4.5), (14.5, 14.5), (1.5, 14.5)]);
            open(&[(4.5, 1.5), (4.5, 5.5), (10.5, 5.5), (10.5, 1.5)]);
            if icon == Icon::Save {
                open(&[(4.0, 14.5), (4.0, 9.0), (12.0, 9.0), (12.0, 14.5)]);
            } else {
                for x in [4.5, 8.0, 11.5] {
                    p.circle_filled(at(x, 10.5), r.width() / 16.0, color);
                }
            }
        }
        Icon::Copy => {
            frame(5.5, 5.5, 9.0, 9.0, 1.5);
            open(&[(3.5, 10.5), (2.5, 10.5), (1.5, 9.5), (1.5, 2.5), (2.5, 1.5), (9.5, 1.5), (10.5, 2.5), (10.5, 3.5)]);
        }
        Icon::Undo | Icon::Redo => {
            let mut path = vec![(1.5, 5.5), (10.0, 5.5)];
            for i in 1..=12 {
                let (sin, cos) = (i as f32 / 12.0 * std::f32::consts::PI).sin_cos();
                path.push((10.0 + 4.5 * sin, 10.0 - 4.5 * cos));
            }
            path.push((5.0, 14.5));
            mirrored(icon == Icon::Redo, &path);
            mirrored(icon == Icon::Redo, &[(5.5, 1.5), (1.5, 5.5), (5.5, 9.5)]);
        }
        Icon::Pencil => {
            closed(&[(2.0, 14.0), (2.8, 10.4), (11.2, 2.0), (14.0, 4.8), (5.6, 13.2)]);
            open(&[(9.2, 4.0), (12.0, 6.8)]);
        }
        Icon::Close => {
            open(&[(3.5, 3.5), (12.5, 12.5)]);
            open(&[(12.5, 3.5), (3.5, 12.5)]);
        }
        Icon::Camera => {
            closed(&[(1.5, 4.5), (4.5, 4.5), (6.0, 2.5), (10.0, 2.5), (11.5, 4.5), (14.5, 4.5), (14.5, 13.5), (1.5, 13.5)]);
            p.circle_stroke(at(8.0, 8.8), r.width() * 0.17, line);
        }
        Icon::Folder => closed(&[(1.5, 3.0), (6.0, 3.0), (7.5, 5.0), (14.5, 5.0), (14.5, 13.5), (1.5, 13.5)]),
        Icon::Keyboard => {
            frame(1.0, 3.5, 14.0, 9.0, 1.5);
            for (x, y) in [(4.0, 6.5), (6.7, 6.5), (9.3, 6.5), (12.0, 6.5)] {
                p.circle_filled(at(x, y), r.width() / 20.0, color);
            }
            open(&[(5.0, 9.8), (11.0, 9.8)]);
        }
        Icon::Plus => {
            open(&[(8.0, 3.5), (8.0, 12.5)]);
            open(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Minus => open(&[(3.5, 8.0), (12.5, 8.0)]),
        Icon::Fit => {
            for (x, y, dx, dy) in [(2.0, 2.0, 1.0, 1.0), (14.0, 2.0, -1.0, 1.0), (14.0, 14.0, -1.0, -1.0), (2.0, 14.0, 1.0, -1.0)] {
                open(&[(x + dx * 4.0, y), (x, y), (x, y + dy * 4.0)]);
            }
        }
        Icon::Up => open(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]),
        Icon::Down => open(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::ArrowEnd | Icon::ArrowStart | Icon::ArrowBoth | Icon::ArrowNone => {
            open(&[(1.0, 8.0), (15.0, 8.0)]);
            if matches!(icon, Icon::ArrowEnd | Icon::ArrowBoth) {
                open(&[(11.0, 4.0), (15.0, 8.0), (11.0, 12.0)]);
            }
            if matches!(icon, Icon::ArrowStart | Icon::ArrowBoth) {
                open(&[(5.0, 4.0), (1.0, 8.0), (5.0, 12.0)]);
            }
        }
    }
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, round: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), round + 2.0, Stroke::new(1.5, colors(ui.ctx()).accent), StrokeKind::Inside);
    }
}

/// The square behind an icon, and the color to draw it with.
fn tile(ui: &mut Ui, size: f32, name: &str, selected: Option<bool>) -> (Rect, Response, Color32) {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let on = ui.is_enabled();
    r.widget_info(|| match selected {
        Some(s) => WidgetInfo::selected(egui::Role::Button, on, s, name),
        None => WidgetInfo::labeled(egui::Role::Button, on, name),
    });
    let c = colors(ui.ctx());
    let selected = selected == Some(true);
    if selected {
        ui.painter().rect_filled(rect, 6.0, c.accent);
    } else if r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 6.0, c.line);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, c.hover);
    }
    focus_ring(ui, &r, rect, 6.0);
    let color = if selected {
        c.on_accent
    } else if r.hovered() {
        c.strong
    } else {
        c.text
    };
    (rect, r, color)
}

/// `selected` is for buttons which stay pressed.
pub fn icon_button(ui: &mut Ui, i: Icon, name: &str, selected: Option<bool>) -> Response {
    let (rect, r, color) = tile(ui, 30.0, name, selected);
    icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(16.0)), i, color);
    r
}

/// The same with own drawing.
pub fn draw_button(ui: &mut Ui, name: &str, selected: bool, draw: impl FnOnce(&Painter, Rect, Color32)) -> Response {
    let (rect, r, color) = tile(ui, 30.0, name, Some(selected));
    draw(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(16.0)), color);
    r
}

pub fn letter_button(ui: &mut Ui, text: RichText, name: &str, value: &mut bool) -> Response {
    let (rect, mut r, color) = tile(ui, 30.0, name, Some(*value));
    let galley = egui::WidgetText::from(text.size(15.0)).into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    r.on_hover_text(name)
}

/// A few icons of which one is chosen.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, Icon, &str)]) {
    let c = colors(ui.ctx());
    egui::Frame::new().fill(c.button).corner_radius(7.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (v, i, name) in options {
            if icon_button(ui, *i, name, Some(value == v)).on_hover_text(*name).clicked() {
                *value = *v;
            }
        }
    });
}

pub fn switch(ui: &mut Ui, value: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Switch, enabled, *value, name));
    let c = colors(ui.ctx());
    let t = ui.ctx().animate_bool_responsive(r.id, *value);
    let round = rect.height() / 2.0;
    let (fill, edge) = match (*value, r.hovered()) {
        (true, false) => (c.accent, c.accent),
        (true, true) => (c.accent_hover, c.accent_hover),
        (false, false) => (c.field, c.muted),
        (false, true) => (c.hover, c.text),
    };
    ui.painter().rect(rect, round, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let x = egui::lerp(rect.left() + round..=rect.right() - round, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), round - 5.0, if *value { c.on_accent } else { c.muted });
    focus_ring(ui, &r, rect, round);
    r
}

pub fn check(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let c = colors(ui.ctx());
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(14.0), c.text);
    let (rect, mut r) = ui.allocate_exact_size(vec2(26.0 + galley.size().x, 26.0), Sense::click());
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, text));
    let b = Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), Vec2::splat(18.0));
    let edge = if *value { c.accent } else if r.hovered() { c.text } else { c.muted };
    ui.painter().rect(b, 4.0, if *value { c.accent } else { c.field }, Stroke::new(1.0, edge), StrokeKind::Inside);
    if *value {
        let points = [(4.5, 9.3), (7.7, 12.4), (13.5, 6.0)].map(|(x, y)| b.min + vec2(x, y));
        ui.painter().add(Shape::line(points.to_vec(), Stroke::new(1.8, c.on_accent)));
    }
    focus_ring(ui, &r, b, 4.0);
    ui.painter().galley(pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, c.text);
    r
}

pub fn combo(id: &str, text: &str) -> ComboBox<'static> {
    ComboBox::from_id_salt(id).selected_text(text).icon(|ui, rect, v, _| {
        icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(12.0)), Icon::Down, v.fg_stroke.color);
    })
}

/// A number to type or drag, with arrows to change it by one. Holding an arrow goes on. `name` is for the arrows only.
pub fn number(ui: &mut Ui, value: &mut i32, range: std::ops::RangeInclusive<i32>, size: Vec2, name: &str) -> Response {
    let c = colors(ui.ctx());
    let mut field = ui.add_sized(size, egui::DragValue::new(value).range(range.clone()).speed(1.0));
    let area = field.rect.shrink(2.0);
    let area = area.with_min_x(area.right() - 20.0);
    let (top, bottom) = area.split_top_bottom_at_fraction(0.5);
    for (rect, i, step, what, end) in [(top, Icon::Up, 1, "Increase", *range.end()), (bottom, Icon::Down, -1, "Decrease", *range.start())] {
        // Not a stop for Tab: the arrow keys do the same in the field. A click ends after a moment, a drag lasts as long as the button is held
        let r = ui.interact(rect, field.id.with(what), Sense::CLICK | Sense::DRAG);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("{what} {name}")));
        let (now, down) = ui.input(|i| (i.time, i.pointer.primary_down()));
        let down = down && r.is_pointer_button_down_on();
        // When it changes again while the button is held
        let next = ui.data(|d| d.get_temp::<f64>(r.id));
        let change = if down { next.is_none_or(|t| now >= t) } else { r.clicked() && next.is_none() };
        if change {
            let new = (*value + step).clamp(*range.start(), *range.end());
            if new != *value {
                *value = new;
                field.mark_changed();
                ui.ctx().request_repaint();
            }
        }
        // Also when it's released: a click outside of the field takes the focus away
        if down || next.is_some() || r.clicked() {
            field.request_focus();
        }
        if !down {
            ui.data_mut(|d| d.remove::<f64>(r.id));
        } else {
            let t = if change { now + if next.is_none() { 0.4 } else { 0.04 } } else { next.unwrap_or(now) };
            ui.data_mut(|d| d.insert_temp(r.id, t));
            ui.ctx().request_repaint_after_secs((t - now) as f32);
        }
        let active = *value != end;
        if active && (down || r.hovered()) {
            ui.painter().rect_filled(rect, 3.0, if down { c.line } else { c.hover });
        }
        let color = if !active { c.muted.gamma_multiply(0.4) } else if r.hovered() { c.strong } else { c.muted };
        icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(12.0)), i, color);
    }
    field
}

/// Used often on screenshots, by row: grays, strong, dark and light colors.
const PALETTE: [[u32; 8]; 4] = [
    [0x000000, 0x3c4043, 0x5f6368, 0x80868b, 0xbdc1c6, 0xe8eaed, 0xf8f9fa, 0xffffff],
    [0xff0000, 0xff7a00, 0xffd500, 0x23a93b, 0x00b8c4, 0x0a6cff, 0x7b3ff2, 0xf0329b],
    [0x8b0000, 0x9c4a00, 0x8a7300, 0x14652a, 0x006770, 0x0b3d91, 0x4a1f9e, 0x961b60],
    [0xffb3b3, 0xffd6a8, 0xfff3a3, 0xb7ebc1, 0xaeeaee, 0xb3d1ff, 0xd6c4ff, 0xffc2e2],
];

fn swatch(p: &Painter, r: Rect, c: Rgba, edge: Color32) {
    let round = 4.0;
    if c[3] < 255 {
        p.rect_filled(r, round, Color32::WHITE);
        let inner = r.shrink(1.0);
        for (x, y) in [(0.0, 0.0), (0.5, 0.5)] {
            p.rect_filled(Rect::from_min_size(inner.min + inner.size() * vec2(x, y), inner.size() / 2.0), 0.0, Color32::from_gray(205));
        }
    }
    p.rect_filled(r, round, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
    if c[3] == 0 {
        p.line_segment([r.left_bottom() + vec2(3.0, -3.0), r.right_top() + vec2(-3.0, 3.0)], Stroke::new(1.8, Color32::from_rgb(220, 40, 40)));
    }
    p.rect_stroke(r, round, Stroke::new(1.0, edge), StrokeKind::Inside);
}

/// Shows a color and opens the palette. `clear` allows no color at all.
pub fn color_button(ui: &mut Ui, value: &mut Rgba, name: &str, clear: bool) {
    color_popup(ui, value, name, clear, egui::color_picker::Alpha::OnlyBlend);
}

/// The same for a color which can't be transparent.
pub fn rgb_button(ui: &mut Ui, value: &mut [u8; 3], name: &str) {
    let [r, g, b] = *value;
    let mut rgba = [r, g, b, 255];
    color_popup(ui, &mut rgba, name, false, egui::color_picker::Alpha::Opaque);
    *value = [rgba[0], rgba[1], rgba[2]];
}

fn color_popup(ui: &mut Ui, value: &mut Rgba, name: &str, clear: bool, alpha: egui::color_picker::Alpha) {
    let c = colors(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::ColorWell, true, name));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
    ui.painter().rect_filled(rect, 6.0, if open || r.hovered() { c.hover } else { c.button });
    let inner = Rect::from_min_size(rect.min + Vec2::splat(5.0), vec2(18.0, 18.0));
    swatch(ui.painter(), inner, *value, c.muted);
    icon(ui.painter(), Rect::from_center_size(pos2(rect.right() - 11.0, rect.center().y), Vec2::splat(12.0)), Icon::Down, c.muted);
    focus_ring(ui, &r, rect, 6.0);
    let r = r.on_hover_text(name);
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).gap(4.0).show(|ui| {
        ui.set_width(236.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let mut done = false;
        for row in PALETTE {
            ui.horizontal(|ui| {
                for rgb in row {
                    let [_, red, g, b] = rgb.to_be_bytes();
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Color {rgb:06x}")));
                    let here = value[..3] == [red, g, b] && value[3] > 0;
                    if here || r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(rect, 6.0, Stroke::new(2.0, if here { c.accent } else { c.muted }), StrokeKind::Inside);
                    }
                    swatch(ui.painter(), rect.shrink(4.0), [red, g, b, 255], c.line);
                    if r.clicked() {
                        // How transparent it is stays, unless nothing would show
                        *value = [red, g, b, if value[3] == 0 { 255 } else { value[3] }];
                        done = true;
                    }
                }
            });
        }
        if clear {
            ui.add_space(4.0);
            if ui.add_sized([236.0, 28.0], egui::Button::new("No fill").selected(value[3] == 0)).clicked() {
                *value = [0; 4];
                done = true;
            }
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        // Gray has no hue, so the last position is remembered as long as it gives this color
        let id = ui.scope_id().with("hsva");
        let old = ui.data(|d| d.get_temp::<Hsva>(id)).filter(|h| h.to_srgba_unmultiplied() == *value);
        let mut hsva = old.unwrap_or_else(|| Hsva::from_srgba_unmultiplied(*value));
        ui.spacing_mut().slider_width = 236.0;
        if egui::color_picker::color_picker_hsva_2d(ui, &mut hsva, alpha) {
            *value = hsva.to_srgba_unmultiplied();
        }
        ui.data_mut(|d| d.insert_temp(id, hsva));
        if done {
            ui.close();
        }
    });
}

/// A setting: name and explanation on the left, the control on the right. The control gets the id of the name.
pub fn row(ui: &mut Ui, name: &str, hint: &str, control: impl FnOnce(&mut Ui, Id)) {
    let c = colors(ui.ctx());
    let height = if hint.is_empty() { 34.0 } else { 44.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(height);
        let id = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let text = if hint.is_empty() { 18.0 } else { 34.0 };
                ui.add_space((height - text) / 2.0);
                let id = ui.label(name).id;
                if !hint.is_empty() {
                    ui.label(RichText::new(hint).size(12.0).color(c.muted));
                }
                id
            })
            .inner;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| control(ui, id));
    });
}

/// Rows with lines between them.
pub fn rows(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    let c = colors(ui.ctx());
    if !title.is_empty() {
        ui.label(RichText::new(title).size(13.0).color(c.muted));
        ui.add_space(2.0);
    }
    egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.soft_line)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(16, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        content(ui);
    });
    ui.add_space(12.0);
}

pub fn line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, colors(ui.ctx()).soft_line));
}

/// An entry of the list of pages.
pub fn page_button(ui: &mut Ui, i: Icon, name: &str, selected: bool) -> Response {
    let c = colors(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, selected, name));
    if selected || r.hovered() {
        ui.painter().rect_filled(rect, 6.0, if selected { c.hover } else { c.button });
    }
    if selected {
        ui.painter().rect_filled(Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 16.0)), 1.5, c.accent);
    }
    let color = if selected { c.strong } else { c.text };
    icon(ui.painter(), Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)), i, if selected { c.accent } else { color });
    ui.painter().text(pos2(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.0), color);
    focus_ring(ui, &r, rect, 6.0);
    r
}

/// A theme to choose: a small window in its colors above its name.
pub fn theme_button(ui: &mut Ui, theme: Theme, width: f32, selected: bool) -> Response {
    let c = colors(ui.ctx());
    // Asking the desktop takes too long for each picture
    let id = Id::unique("colors of a theme").with(theme.name());
    let t = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| theme.palette());
    ui.data_mut(|d| d.insert_temp(id, t));
    let (rect, r) = ui.allocate_exact_size(vec2(width, 104.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, selected, theme.name()));
    let p = ui.painter();
    if selected || r.hovered() {
        p.rect(rect, 8.0, c.button, Stroke::new(2.0, if selected { c.accent } else { c.line }), StrokeKind::Inside);
    }
    let window = Rect::from_min_max(rect.min + Vec2::splat(8.0), rect.max - vec2(8.0, 28.0));
    let part = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(window.min + vec2(x, y), vec2(w, h));
    p.rect_filled(window, 4.0, t.panel);
    p.rect_filled(part(0.0, 0.0, window.width(), 14.0), egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, t.title);
    p.rect_filled(part(6.0, 6.0, 30.0, 2.0), 1.0, text_on(t.title));
    p.rect_filled(part(20.0, 22.0, window.width() - 26.0, window.height() - 28.0), 2.0, t.canvas);
    p.rect_filled(part(6.0, 22.0, 8.0, 8.0), 2.0, t.accent);
    for y in [34.0, 46.0] {
        p.rect_filled(part(6.0, y, 8.0, 8.0), 2.0, t.button);
    }
    p.rect_filled(part(27.0, 30.0, 40.0, 3.0), 1.5, t.text);
    p.rect_filled(part(27.0, 38.0, 26.0, 3.0), 1.5, t.muted);
    p.rect_stroke(window, 4.0, Stroke::new(1.0, t.edge), StrokeKind::Inside);
    let name = pos2(rect.center().x, rect.bottom() - 15.0);
    p.text(name, Align2::CENTER_CENTER, theme.name(), FontId::proportional(14.0), if selected { c.strong } else { c.text });
    focus_ring(ui, &r, rect, 8.0);
    r
}

/// An item of a menu with an icon and its key.
pub fn menu_row(ui: &mut Ui, i: Icon, name: &str, key: &str) -> Response {
    let c = colors(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 5.0, c.hover);
    }
    let y = rect.center().y;
    let left = |x: f32| -> Pos2 { pos2(rect.left() + x, y) };
    icon(ui.painter(), Rect::from_center_size(left(18.0), Vec2::splat(16.0)), i, if r.hovered() { c.strong } else { c.text });
    ui.painter().text(left(38.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), if r.hovered() { c.strong } else { c.text });
    ui.painter().text(pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, key, FontId::proportional(12.0), c.muted);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn palette_keeps_the_transparency() {
        let mut h = Harness::builder()
            .with_size([400.0, 640.0])
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, v: &mut Rgba| color_button(ui, v, "Fill", true), [255, 0, 0, 100]);
        let mut click = |name: &str| {
            h.get_by_label("Fill").click();
            h.run_steps(3);
            if name == "Color 0a6cff"
                && let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT")
            {
                h.render().unwrap().save(format!("{out}/palette.png")).unwrap();
            }
            h.get_by_label(name).click();
            h.run_steps(3);
            *h.state()
        };
        assert_eq!(click("Color 0a6cff"), [10, 108, 255, 100]);
        assert_eq!(click("No fill"), [0; 4]);
        assert_eq!(click("Color ff0000"), [255, 0, 0, 255]);
    }
}
