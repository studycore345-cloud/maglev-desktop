//! Shared widgets for the Maglev Desktop interface. Everything is drawn flat:
//! 1px hairlines, one accent, text always paired with an icon or a word.

#![allow(dead_code)]

use std::f32::consts::PI;

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Pos2, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};

use crate::theme::{tint, Theme};

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

// ---------------------------------------------------------------------------
// Icons (24-unit grid, drawn with the painter)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Home,
    Download,
    Globe,
    Magnet,
    Rss,
    Captions,
    Gear,
    Search,
    Pause,
    Play,
    Folder,
    File,
    X,
    Check,
    Back,
    Forward,
    Reload,
    Shield,
    Plus,
    Alert,
    Copy,
    External,
    Clock,
    Upload,
    Trash,
    Info,
    Stop,
    Film,
    Music,
    Refresh,
    Video,
}

pub fn icon(painter: &egui::Painter, which: Icon, rect: egui::Rect, color: Color32, weight: f32) {
    let s = rect.width() / 24.0;
    let p = |x: f32, y: f32| pos2(rect.left() + x * s, rect.top() + y * s);
    let sw = (weight * s).max(1.3);
    let st = Stroke::new(sw, color);
    let line = |pts: Vec<Pos2>| {
        if pts.len() >= 2 {
            painter.add(Shape::line(pts, st));
        }
    };
    let closed = |pts: Vec<Pos2>| {
        if pts.len() >= 3 {
            painter.add(Shape::closed_line(pts, st));
        }
    };
    let seg = |x1: f32, y1: f32, x2: f32, y2: f32| painter.line_segment([p(x1, y1), p(x2, y2)], st);
    let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, steps: usize| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
                p(cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect()
    };
    match which {
        Icon::Home => {
            line(vec![p(3.0, 11.5), p(12.0, 3.5), p(21.0, 11.5)]);
            line(vec![p(5.5, 10.0), p(5.5, 20.0), p(18.5, 20.0), p(18.5, 10.0)]);
            line(vec![p(10.0, 20.0), p(10.0, 14.0), p(14.0, 14.0), p(14.0, 20.0)]);
        }
        Icon::Download => {
            seg(12.0, 3.5, 12.0, 15.0);
            line(vec![p(7.0, 10.5), p(12.0, 15.5), p(17.0, 10.5)]);
            line(vec![p(4.0, 17.0), p(4.0, 20.5), p(20.0, 20.5), p(20.0, 17.0)]);
        }
        Icon::Upload => {
            seg(12.0, 15.5, 12.0, 4.0);
            line(vec![p(7.0, 9.0), p(12.0, 4.0), p(17.0, 9.0)]);
            line(vec![p(4.0, 17.0), p(4.0, 20.5), p(20.0, 20.5), p(20.0, 17.0)]);
        }
        Icon::Globe => {
            painter.circle_stroke(p(12.0, 12.0), 8.8 * s, st);
            seg(3.2, 12.0, 20.8, 12.0);
            closed(arc(12.0, 12.0, 3.8, 8.8, 0.0, 2.0 * PI, 24));
        }
        Icon::Magnet => {
            let mut u = arc(12.0, 10.5, 7.0, 7.0, 0.0, PI, 16);
            u.push(p(5.0, 4.0));
            painter.add(Shape::line(u, st));
            seg(19.0, 10.5, 19.0, 4.0);
            line(vec![p(19.0, 4.0), p(15.0, 4.0), p(15.0, 7.0)]);
            line(vec![p(5.0, 4.0), p(9.0, 4.0), p(9.0, 7.0)]);
        }
        Icon::Rss => {
            painter.circle_filled(p(5.5, 18.5), 1.9 * s, color);
            line(arc(5.5, 18.5, 6.5, 6.5, -PI / 2.0, 0.0, 8));
            line(arc(5.5, 18.5, 12.5, 12.5, -PI / 2.0, 0.0, 12));
        }
        Icon::Captions => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(3.0, 5.0), p(21.0, 19.0)),
                CornerRadius::same((3.0 * s) as u8),
                st,
                StrokeKind::Inside,
            );
            seg(6.5, 10.5, 17.5, 10.5);
            seg(6.5, 14.0, 13.5, 14.0);
        }
        Icon::Gear => {
            painter.circle_stroke(p(12.0, 12.0), 3.0 * s, st);
            for k in 0..8 {
                let a = k as f32 * PI / 4.0 + PI / 8.0;
                seg(12.0 + 5.2 * a.cos(), 12.0 + 5.2 * a.sin(), 12.0 + 8.8 * a.cos(), 12.0 + 8.8 * a.sin());
            }
            painter.circle_stroke(p(12.0, 12.0), 6.2 * s, Stroke::new(sw * 0.8, color));
        }
        Icon::Search => {
            painter.circle_stroke(p(10.5, 10.5), 6.5 * s, st);
            seg(15.4, 15.4, 20.5, 20.5);
        }
        Icon::Pause => {
            let r1 = egui::Rect::from_min_max(p(7.5, 5.0), p(10.5, 19.0));
            let r2 = egui::Rect::from_min_max(p(13.5, 5.0), p(16.5, 19.0));
            painter.rect_filled(r1, CornerRadius::same((1.2 * s) as u8), color);
            painter.rect_filled(r2, CornerRadius::same((1.2 * s) as u8), color);
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(vec![p(8.0, 4.8), p(19.5, 12.0), p(8.0, 19.2)], color, Stroke::NONE));
        }
        Icon::Stop => {
            painter.rect_filled(egui::Rect::from_min_max(p(6.0, 6.0), p(18.0, 18.0)), CornerRadius::same((2.0 * s) as u8), color);
        }
        Icon::Folder => {
            line(vec![
                p(3.0, 6.0),
                p(9.5, 6.0),
                p(11.5, 8.5),
                p(21.0, 8.5),
                p(21.0, 19.0),
                p(3.0, 19.0),
                p(3.0, 6.0),
            ]);
        }
        Icon::File => {
            closed(vec![p(6.0, 3.0), p(14.0, 3.0), p(19.0, 8.0), p(19.0, 21.0), p(6.0, 21.0)]);
            line(vec![p(14.0, 3.0), p(14.0, 8.0), p(19.0, 8.0)]);
            seg(9.0, 13.0, 16.0, 13.0);
            seg(9.0, 17.0, 14.0, 17.0);
        }
        Icon::X => {
            seg(6.0, 6.0, 18.0, 18.0);
            seg(18.0, 6.0, 6.0, 18.0);
        }
        Icon::Check => {
            line(vec![p(4.5, 12.5), p(9.5, 17.5), p(19.5, 6.5)]);
        }
        Icon::Back => {
            line(vec![p(14.5, 5.0), p(7.5, 12.0), p(14.5, 19.0)]);
        }
        Icon::Forward => {
            line(vec![p(9.5, 5.0), p(16.5, 12.0), p(9.5, 19.0)]);
        }
        Icon::Reload | Icon::Refresh => {
            line(arc(12.0, 12.0, 8.0, 8.0, -PI * 0.35, PI * 1.25, 20));
            let tip = p(12.0 + 8.0 * (-PI * 0.35f32).cos(), 12.0 + 8.0 * (-PI * 0.35f32).sin());
            painter.line_segment([tip, tip + vec2(0.0, 4.6 * s)], st);
            painter.line_segment([tip, tip + vec2(-4.6 * s, 0.6 * s)], st);
        }
        Icon::Shield => {
            closed(vec![
                p(12.0, 2.8),
                p(20.0, 5.8),
                p(20.0, 11.5),
                p(17.5, 16.5),
                p(12.0, 21.2),
                p(6.5, 16.5),
                p(4.0, 11.5),
                p(4.0, 5.8),
            ]);
            line(vec![p(8.5, 12.0), p(11.2, 14.7), p(15.8, 9.3)]);
        }
        Icon::Plus => {
            seg(12.0, 5.0, 12.0, 19.0);
            seg(5.0, 12.0, 19.0, 12.0);
        }
        Icon::Alert => {
            painter.circle_stroke(p(12.0, 12.0), 8.8 * s, st);
            seg(12.0, 7.0, 12.0, 13.0);
            painter.circle_filled(p(12.0, 16.6), 1.2 * s, color);
        }
        Icon::Info => {
            painter.circle_stroke(p(12.0, 12.0), 8.8 * s, st);
            seg(12.0, 11.0, 12.0, 17.0);
            painter.circle_filled(p(12.0, 7.6), 1.2 * s, color);
        }
        Icon::Copy => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(8.0, 8.0), p(20.5, 20.5)),
                CornerRadius::same((2.4 * s) as u8),
                st,
                StrokeKind::Inside,
            );
            line(vec![p(16.0, 8.0), p(16.0, 3.5), p(3.5, 3.5), p(3.5, 16.0), p(8.0, 16.0)]);
        }
        Icon::External => {
            line(vec![p(14.0, 4.0), p(20.0, 4.0), p(20.0, 10.0)]);
            seg(20.0, 4.0, 11.0, 13.0);
            line(vec![p(10.0, 5.0), p(4.5, 5.0), p(4.5, 19.5), p(19.0, 19.5), p(19.0, 14.0)]);
        }
        Icon::Clock => {
            painter.circle_stroke(p(12.0, 12.0), 8.8 * s, st);
            line(vec![p(12.0, 7.0), p(12.0, 12.0), p(16.0, 14.2)]);
        }
        Icon::Trash => {
            seg(4.0, 6.5, 20.0, 6.5);
            line(vec![p(9.0, 6.5), p(9.0, 3.5), p(15.0, 3.5), p(15.0, 6.5)]);
            line(vec![p(6.0, 6.5), p(7.2, 20.5), p(16.8, 20.5), p(18.0, 6.5)]);
            seg(10.0, 10.5, 10.4, 17.0);
            seg(14.0, 10.5, 13.6, 17.0);
        }
        Icon::Film | Icon::Video => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(3.0, 5.0), p(21.0, 19.0)),
                CornerRadius::same((3.0 * s) as u8),
                st,
                StrokeKind::Inside,
            );
            seg(8.0, 5.0, 8.0, 19.0);
            seg(16.0, 5.0, 16.0, 19.0);
            seg(3.0, 12.0, 21.0, 12.0);
            seg(8.0, 8.5, 16.0, 8.5);
            seg(8.0, 15.5, 16.0, 15.5);
        }
        Icon::Music => {
            painter.circle_stroke(p(7.5, 17.5), 2.6 * s, st);
            painter.circle_stroke(p(16.5, 15.5), 2.6 * s, st);
            line(vec![p(10.1, 17.5), p(10.1, 5.0), p(19.1, 3.0), p(19.1, 15.5)]);
        }
    }
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    OutlineAccent,
}

fn button_colors(theme: &Theme, kind: BtnKind, hovered: bool, down: bool, enabled: bool) -> (Color32, Color32, Stroke) {
    let c = &theme.c;
    if !enabled {
        return (c.raised, c.faint, Stroke::new(1.0, c.border));
    }
    match kind {
        BtnKind::Primary => {
            let fill = if down { mix(c.accent, c.on_accent, 0.14) } else if hovered { mix(c.accent, c.on_accent, 0.08) } else { c.accent };
            (fill, c.on_accent, Stroke::NONE)
        }
        BtnKind::Secondary => {
            let fill = if down { c.raised } else if hovered { mix(c.raised, c.text, 0.09) } else { c.surface };
            (fill, c.text, Stroke::new(1.0, c.border))
        }
        BtnKind::Ghost => {
            let fill = if down { tint(c.text, 0.14) } else if hovered { tint(c.text, 0.08) } else { Color32::TRANSPARENT };
            (fill, if hovered { c.text } else { c.muted }, Stroke::NONE)
        }
        BtnKind::Danger => {
            let fill = if down { mix(c.danger, c.on_danger, 0.14) } else if hovered { mix(c.danger, c.on_danger, 0.08) } else { c.danger };
            (fill, c.on_danger, Stroke::NONE)
        }
        BtnKind::OutlineAccent => {
            let fill = tint(c.accent, if down { 0.22 } else if hovered { 0.16 } else { 0.10 });
            (fill, c.accent_text, Stroke::new(1.0, c.accent))
        }
    }
}

fn paint_button(
    ui: &mut Ui,
    theme: &Theme,
    which: Option<Icon>,
    label: &str,
    kind: BtnKind,
    height: f32,
    fill_width: bool,
    selected: Option<bool>,
) -> Response {
    let font = theme.f.body_strong.clone();
    let icon_size = 16.0;
    let gap = if label.is_empty() { 0.0 } else if which.is_some() { 6.0 } else { 0.0 };
    let text_w = if label.is_empty() {
        0.0
    } else {
        ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::PLACEHOLDER).size().x
    };
    let content_w = (if which.is_some() { icon_size } else { 0.0 }) + gap + text_w;
    let pad_x = if label.is_empty() { (height - icon_size) * 0.5 } else { 15.0 };
    let w = if fill_width { ui.available_width() } else { content_w + pad_x * 2.0 };
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let hovered = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let (mut fill, text_color, stroke) = button_colors(theme, kind, hovered, down, enabled);
    if let Some(sel) = selected {
        if sel && enabled {
            fill = tint(theme.c.accent, 0.16);
        }
    }
    let radius = CornerRadius::same((height * 0.30).min(10.0) as u8);
    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, radius, fill);
    }
    if stroke != Stroke::NONE {
        p.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect.expand(1.5), CornerRadius::same((radius.nw as f32 + 1.5) as u8), Stroke::new(1.5, ui.visuals().selection.stroke.color), StrokeKind::Outside);
    }
    let mut x = rect.center().x - content_w / 2.0;
    if let Some(ic) = which {
        let ir = egui::Rect::from_min_size(pos2(x, rect.center().y - icon_size / 2.0), vec2(icon_size, icon_size));
        icon(p, ic, ir, text_color, 2.0);
        x += icon_size + gap;
    }
    if !label.is_empty() {
        let galley = p.layout_no_wrap(label.to_string(), font, text_color);
        p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, text_color);
    }
    resp
}

pub fn button(ui: &mut Ui, theme: &Theme, label: &str, kind: BtnKind) -> Response {
    paint_button(ui, theme, None, label, kind, 34.0, false, None)
}

pub fn button_icon(ui: &mut Ui, theme: &Theme, which: Icon, label: &str, kind: BtnKind) -> Response {
    paint_button(ui, theme, Some(which), label, kind, 34.0, false, None)
}

pub fn button_small(ui: &mut Ui, theme: &Theme, which: Option<Icon>, label: &str, kind: BtnKind) -> Response {
    paint_button(ui, theme, which, label, kind, 30.0, false, None)
}

pub fn button_full(ui: &mut Ui, theme: &Theme, which: Option<Icon>, label: &str, kind: BtnKind, height: f32) -> Response {
    paint_button(ui, theme, which, label, kind, height, true, None)
}

/// The larger call-to-action used on Home and in dialogs.
pub fn button_lg(ui: &mut Ui, theme: &Theme, which: Option<Icon>, label: &str, kind: BtnKind) -> Response {
    paint_button(ui, theme, which, label, kind, 42.0, false, None)
}

pub fn icon_button(ui: &mut Ui, theme: &Theme, which: Icon, tooltip: &str, active: bool) -> Response {
    let size = 34.0;
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip) } else { resp.on_hover_text(tooltip) };
    let hovered = enabled && resp.hovered();
    let c = &theme.c;
    let color = if !enabled {
        c.faint
    } else if active {
        c.accent_text
    } else if hovered {
        c.text
    } else {
        c.muted
    };
    let p = ui.painter();
    if active || hovered {
        p.rect_filled(rect, CornerRadius::same(10), if active { tint(c.accent, 0.14) } else { tint(c.text, 0.08) });
    }
    if active {
        p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, tint(c.accent, 0.55)), StrokeKind::Inside);
    }
    let ir = egui::Rect::from_center_size(rect.center(), vec2(19.0, 19.0));
    icon(p, which, ir, color, 1.9);
    resp
}

// ---------------------------------------------------------------------------
// Chips, badges, toggles
// ---------------------------------------------------------------------------

pub fn chip(ui: &mut Ui, theme: &Theme, label: &str, selected: bool, count: Option<usize>) -> Response {
    let c = &theme.c;
    let font = theme.f.body_small.clone();
    let count_text = count.map(|n| n.to_string());
    let label_w = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::PLACEHOLDER).size().x;
    let count_w = count_text
        .as_ref()
        .map(|t| ui.painter().layout_no_wrap(t.clone(), theme.f.mono_small.clone(), Color32::PLACEHOLDER).size().x + 6.0)
        .unwrap_or(0.0);
    let w = label_w + count_w + 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let radius = CornerRadius::same(15);
    let fill;
    let stroke;
    let fg;
    if selected {
        fill = tint(c.accent, 0.14);
        stroke = Stroke::new(1.0, c.accent);
        fg = c.accent_text;
    } else {
        fill = if hovered { mix(c.surface, c.text, 0.07) } else { c.surface };
        stroke = Stroke::new(1.0, if hovered { c.border_strong } else { c.border });
        fg = if hovered { c.text } else { c.muted };
    }
    let p = ui.painter();
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    let galley = p.layout_no_wrap(label.to_string(), font, fg);
    let cy = rect.center().y;
    let total = label_w + count_w;
    let x0 = rect.center().x - total / 2.0;
    let gh = galley.size().y;
    p.galley(pos2(x0, cy - gh / 2.0), galley, fg);
    if let Some(t) = count_text {
        let cg = p.layout_no_wrap(t, theme.f.mono_small.clone(), if selected { fg } else { c.faint });
        let ch = cg.size().y;
        p.galley(pos2(x0 + label_w + 6.0, cy - ch / 2.0), cg, fg);
    }
    resp
}

/// A small static tag: tinted fill, matching text. Use for source names and labels.
pub fn tag(ui: &mut Ui, theme: &Theme, text: &str, color: Color32) -> Response {
    let font = theme.f.mono_small.clone();
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color);
    let w = galley.size().x + 14.0;
    let h = galley.size().y + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), tint(color, 0.12));
    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, tint(color, 0.35)), StrokeKind::Inside);
    p.galley(pos2(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0), galley, color);
    resp
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
}

pub fn toggle(ui: &mut Ui, theme: &Theme, on: &mut bool) -> Response {
    let c = &theme.c;
    let size = vec2(40.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id.with("tog"), *on, 0.12);
    let p = ui.painter();
    let track = egui::Rect::from_center_size(rect.center(), vec2(38.0, 22.0));
    let fill = if *on { mix(c.border, c.accent, t) } else { c.raised };
    p.rect_filled(track, CornerRadius::same(11), fill);
    p.rect_stroke(
        track,
        CornerRadius::same(11),
        Stroke::new(1.0, if *on { mix(c.border_strong, c.accent, t) } else { if resp.hovered() { c.border_strong } else { c.border } }),
        StrokeKind::Inside,
    );
    let knob_x = track.left() + 12.0 + t * (track.width() - 24.0);
    let knob_color = if *on { c.on_accent } else { c.muted };
    p.circle_filled(pos2(knob_x, track.center().y), 8.0, knob_color);
    if resp.has_focus() {
        p.rect_stroke(track.expand(2.0), CornerRadius::same(13), Stroke::new(1.5, c.accent_text), StrokeKind::Outside);
    }
    resp
}

// ---------------------------------------------------------------------------
// Surfaces and text helpers
// ---------------------------------------------------------------------------

pub fn card_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.c.surface)
        .stroke(Stroke::new(1.0, theme.c.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
}

pub fn card<R>(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame(theme).show(ui, add).inner
}

/// Like [`card`] but spans the full available width and grows to fit its content.
pub fn card_full<R>(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width();
    card_frame(theme)
        .show(ui, |ui| {
            ui.set_min_width((w - 34.0).max(0.0));
            add(ui)
        })
        .inner
}

pub fn muted(theme: &Theme, text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, egui::FontFamily::Proportional)).color(theme.c.muted)
}

pub fn strong(theme: &Theme, text: impl Into<String>) -> RichText {
    RichText::new(text).font(theme.f.body_strong.clone()).color(theme.c.text)
}

pub fn body(theme: &Theme, text: impl Into<String>) -> RichText {
    RichText::new(text).font(theme.f.body.clone()).color(theme.c.text)
}

pub fn section_label(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme.f.mono_small.clone())
            .color(theme.c.faint)
            .extra_letter_spacing(1.3),
    );
}

/// Small square section label with a count on the right, used above lists.
pub fn list_heading(ui: &mut Ui, theme: &Theme, text: &str, trailing: Option<&str>) {
    ui.horizontal(|ui| {
        section_label(ui, theme, text);
        if let Some(t) = trailing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t).font(theme.f.mono_small.clone()).color(theme.c.faint));
            });
        }
    });
}

pub fn page_header(ui: &mut Ui, theme: &Theme, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((avail - 300.0).max(240.0));
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(title).font(theme.f.heading.clone()).color(theme.c.text));
            if !subtitle.is_empty() {
                ui.add(Label::new(RichText::new(subtitle).font(theme.f.body.clone()).color(theme.c.muted)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right(ui);
        });
    });
}

pub fn hline(ui: &mut Ui, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, theme.c.border);
}

pub fn vline(ui: &mut Ui, theme: &Theme, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, theme.c.border);
}

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

pub fn input_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.c.raised)
        .stroke(Stroke::new(1.0, theme.c.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
}

pub fn text_input(ui: &mut Ui, theme: &Theme, id: &str, value: &mut String, hint: &str, font: FontId, width: f32) -> Response {
    let c = &theme.c;
    ui.add(
        TextEdit::singleline(value)
            .id_salt(id)
            .hint_text(RichText::new(hint).font(font.clone()).color(c.faint))
            .font(font)
            .text_color(c.text)
            .frame(input_frame(theme))
            .desired_width(width),
    )
}

pub fn text_input_mono(ui: &mut Ui, theme: &Theme, id: &str, value: &mut String, hint: &str, width: f32) -> Response {
    let font = theme.f.mono.clone();
    text_input(ui, theme, id, value, hint, font, width)
}

pub fn text_area(ui: &mut Ui, theme: &Theme, id: &str, value: &mut String, hint: &str, rows: usize, width: f32) -> Response {
    let c = &theme.c;
    let font = theme.f.mono.clone();
    ui.add(
        TextEdit::multiline(value)
            .id_salt(id)
            .hint_text(RichText::new(hint).font(font.clone()).color(c.faint))
            .font(font)
            .text_color(c.text)
            .frame(input_frame(theme))
            .desired_rows(rows)
            .desired_width(width),
    )
}

// ---------------------------------------------------------------------------
// Progress, loading, banners, empty states
// ---------------------------------------------------------------------------

/// Custom progress bar. `fraction` is clamped; `None` draws an indeterminate sweep.
pub fn progress_bar(ui: &mut Ui, theme: &Theme, fraction: Option<f32>, tone: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter();
    let radius = CornerRadius::same((height / 2.0).ceil() as u8);
    let track = if theme.dark { theme.c.raised } else { mix(theme.c.border, theme.c.surface, 0.4) };
    p.rect_filled(rect, radius, track);
    match fraction {
        Some(f) => {
            let f = f.clamp(0.0, 1.0);
            if f > 0.0 {
                let fw = (rect.width() * f).max(height.min(rect.width()));
                let fill = egui::Rect::from_min_size(rect.min, vec2(fw, height));
                p.rect_filled(fill, radius, tone);
            }
        }
        None => {
            let t = (ui.input(|i| i.time) * 0.55).fract() as f32;
            let seg = rect.width() * 0.32;
            let x = rect.left() - seg + (rect.width() + seg) * t;
            let x0 = x.max(rect.left());
            let x1 = (x + seg).min(rect.right());
            if x1 > x0 {
                p.with_clip_rect(rect).rect_filled(
                    egui::Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom())),
                    if f32::from(x0 - rect.left()) < height * 0.5 { radius } else { CornerRadius::ZERO },
                    tone,
                );
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

/// Three small square dots that step in brightness. The Maglev loading mark.
pub fn loading_dots(ui: &mut Ui, _theme: &Theme, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 14.0), Sense::hover());
    let t = (ui.input(|i| i.time) * 1000.0 / 160.0) as i64;
    let p = ui.painter();
    let step = ((t / 2) % 4) as i64;
    for k in 0..3i64 {
        let phase = (step - k).rem_euclid(4);
        let alpha = match phase {
            0 => 0.25,
            1 => 0.6,
            2 => 1.0,
            _ => 0.6,
        };
        let cx = rect.left() + 4.0 + k as f32 * 9.0;
        let dot = egui::Rect::from_center_size(pos2(cx, rect.center().y), vec2(5.0, 5.0));
        p.rect_filled(dot, CornerRadius::same(1), tint(color, alpha));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
}

pub fn loading_row(ui: &mut Ui, theme: &Theme, text: &str, color: Color32) {
    ui.horizontal(|ui| {
        loading_dots(ui, theme, color);
        ui.label(RichText::new(text).font(theme.f.body_small.clone()).color(theme.c.muted));
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Warning,
    Danger,
    Neutral,
}

impl Tone {
    pub fn color(self, theme: &Theme) -> Color32 {
        match self {
            Tone::Info => theme.c.accent_text,
            Tone::Success => theme.c.success,
            Tone::Warning => theme.c.warning,
            Tone::Danger => theme.c.danger,
            Tone::Neutral => theme.c.muted,
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Tone::Info => Icon::Info,
            Tone::Success => Icon::Check,
            Tone::Warning => Icon::Alert,
            Tone::Danger => Icon::Alert,
            Tone::Neutral => Icon::Info,
        }
    }
}

/// A banner that stays in the page. Returns true when its optional action was pressed.
pub fn banner(ui: &mut Ui, theme: &Theme, tone: Tone, title: &str, text: &str, action: Option<&str>) -> bool {
    let color = tone.color(theme);
    let w = ui.available_width();
    let mut clicked = false;
    Frame::new()
        .fill(tint(color, 0.08))
        .stroke(Stroke::new(1.0, tint(color, 0.38)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_min_width((w - 30.0).max(0.0));
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icon(ui.painter(), tone.icon(), ir, color, 2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(Label::new(RichText::new(title).font(theme.f.body_strong.clone()).color(theme.c.text)).wrap());
                    if !text.is_empty() {
                        ui.add(Label::new(RichText::new(text).font(theme.f.body_small.clone()).color(theme.c.muted)).wrap());
                    }
                });
                if let Some(label) = action {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_small(ui, theme, None, label, BtnKind::Secondary).clicked() {
                            clicked = true;
                        }
                    });
                }
            });
        });
    clicked
}

/// Centered empty state block. Returns true when the optional action was pressed.
pub fn empty_state(ui: &mut Ui, theme: &Theme, which: Icon, title: &str, text: &str, action: Option<(&str, BtnKind)>) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        let (ir, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
        icon(ui.painter(), which, ir, theme.c.faint, 1.6);
        ui.add_space(8.0);
        ui.label(RichText::new(title).font(FontId::new(15.5, theme.f.body_strong.family.clone())).color(theme.c.text));
        if !text.is_empty() {
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(text).font(theme.f.body_small.clone()).color(theme.c.muted)).wrap());
        }
        if let Some((label, kind)) = action {
            ui.add_space(12.0);
            if button(ui, theme, label, kind).clicked() {
                clicked = true;
            }
        }
        ui.add_space(26.0);
    });
    clicked
}

// ---------------------------------------------------------------------------
// Segmented control
// ---------------------------------------------------------------------------

/// A row of mutually exclusive options inside a shared track. Returns the newly selected index.
pub fn segmented(ui: &mut Ui, theme: &Theme, labels: &[&str], selected: usize) -> Option<usize> {
    let c = &theme.c;
    let font = theme.f.body_small.clone();
    // Each segmented control gets its own interaction ids. Two controls can live in parent UIs
    // that happen to share a scope id (the right-to-left control cells in Settings do), so
    // keying off `next_auto_id` keeps their buttons from clashing.
    let base_id = ui.next_auto_id();
    let galley_sizes: Vec<f32> = labels
        .iter()
        .map(|l| ui.painter().layout_no_wrap(l.to_string(), font.clone(), Color32::PLACEHOLDER).size().x)
        .collect();
    let seg_w: Vec<f32> = galley_sizes.iter().map(|w| (w + 30.0).max(64.0)).collect();
    let total: f32 = seg_w.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 36.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), c.raised);
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, c.border), StrokeKind::Inside);
    let mut clicked = None;
    let mut x = rect.left() + 3.0;
    for (i, label) in labels.iter().enumerate() {
        let r = egui::Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(seg_w[i], 30.0));
        let resp = ui.interact(r, base_id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() && i != selected {
            clicked = Some(i);
        }
        let is_sel = i == selected;
        if is_sel {
            p.rect_filled(r, CornerRadius::same(8), tint(c.accent, 0.16));
            p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, tint(c.accent, 0.7)), StrokeKind::Inside);
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(8), tint(c.text, 0.06));
        }
        let fg = if is_sel { c.accent_text } else { c.muted };
        let g = p.layout_no_wrap((*label).to_string(), font.clone(), fg);
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, fg);
        x += seg_w[i];
    }
    clicked
}

pub fn spinner(ui: &mut Ui, theme: &Theme) {
    let t = ui.input(|i| i.time) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    let r = 7.5;
    let start = t * 4.0;
    let pts: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = start + PI * 1.4 * (i as f32 / 10.0);
            pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(2.0, theme.c.accent_text)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
}

/// Draws text clipped with an ellipsis inside `rect`, vertically centered. Returns the painted size.
pub fn paint_ellipsis(painter: &egui::Painter, rect: egui::Rect, text: &str, font: FontId, color: Color32, align: Align2) -> egui::Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width: rect.width().max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let pos = match align {
        Align2::LEFT_CENTER => pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        Align2::RIGHT_CENTER => pos2(rect.right() - galley.size().x, rect.center().y - galley.size().y / 2.0),
        _ => pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
    };
    let out = egui::Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    out
}

/// Paints a wrapped or single-line text at a position on the painter (used in custom rows).
pub fn paint_wrapped(painter: &egui::Painter, wrap_width: f32, pos: Pos2, text: &str, font: FontId, color: Color32) -> Vec2 {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, wrap_width.max(1.0));
    job.halign = Align::LEFT;
    let galley = painter.layout_job(job);
    let size = galley.size();
    painter.galley(pos, galley, color);
    size
}
