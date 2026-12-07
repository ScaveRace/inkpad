//! Black and white look, fonts, and the small custom widgets.

use egui::{
    pos2, vec2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Color32,
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub danger: Color32,
}

impl Theme {
    pub fn get(dark: bool) -> Self {
        if dark {
            Self {
                bg: Color32::from_rgb(0x0a, 0x0a, 0x0a),
                panel: Color32::from_rgb(0x00, 0x00, 0x00),
                text: Color32::from_rgb(0xed, 0xed, 0xed),
                muted: Color32::from_rgb(0x8f, 0x8f, 0x8f),
                faint: Color32::from_rgb(0x55, 0x55, 0x55),
                line: Color32::from_rgb(0x26, 0x26, 0x26),
                hover: Color32::from_rgb(0x1c, 0x1c, 0x1c),
                danger: Color32::from_rgb(0xff, 0x6b, 0x6b),
            }
        } else {
            Self {
                bg: Color32::WHITE,
                panel: Color32::from_rgb(0xfa, 0xfa, 0xfa),
                text: Color32::from_rgb(0x0a, 0x0a, 0x0a),
                muted: Color32::from_rgb(0x66, 0x66, 0x66),
                faint: Color32::from_rgb(0xb0, 0xb0, 0xb0),
                line: Color32::from_rgb(0xe5, 0xe5, 0xe5),
                hover: Color32::from_rgb(0xf0, 0xf0, 0xf0),
                danger: Color32::from_rgb(0xc0, 0x1c, 0x1c),
            }
        }
    }
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn italic() -> FontFamily {
    FontFamily::Name("italic".into())
}

/// The bundled fonts, also used by the PDF, Word and PNG export.
pub mod font_data {
    pub const INTER: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
    pub const INTER_BOLD: &[u8] = include_bytes!("../assets/Inter-Bold.ttf");
    pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");
    pub const INTER_ITALIC: &[u8] = include_bytes!("../assets/Inter-Italic.ttf");
    pub const MONO: &[u8] = include_bytes!("../assets/JetBrainsMono-Regular.ttf");
    pub const MONO_BOLD: &[u8] = include_bytes!("../assets/JetBrainsMono-Bold.ttf");
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", font_data::INTER);
    add(&mut fonts, "inter-bold", font_data::INTER_BOLD);
    add(&mut fonts, "inter-semibold", font_data::INTER_SEMIBOLD);
    add(&mut fonts, "inter-italic", font_data::INTER_ITALIC);
    add(&mut fonts, "jbm", font_data::MONO);
    add(&mut fonts, "jbm-bold", font_data::MONO_BOLD);

    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_fallback: Vec<String> = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let with = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_string()];
        v.extend(rest.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, with("inter", &fallback));
    fonts.families.insert(FontFamily::Monospace, with("jbm", &mono_fallback));
    fonts.families.insert(bold(), with("inter-bold", &fallback));
    fonts.families.insert(semibold(), with("inter-semibold", &fallback));
    fonts.families.insert(italic(), with("inter-italic", &fallback));
    fonts.families.insert(FontFamily::Name("monobold".into()), with("jbm-bold", &mono_fallback));
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let t = Theme::get(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = t.bg;
    v.window_fill = t.panel;
    v.window_stroke = Stroke::new(1.0, t.line);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = t.bg;
    v.text_edit_bg_color = Some(t.bg);
    v.faint_bg_color = t.hover;
    v.hyperlink_color = t.text;
    v.selection.bg_fill = if dark { Color32::from_rgb(0x3a, 0x3a, 0x3a) } else { Color32::from_rgb(0xd4, 0xd4, 0xd4) };
    v.selection.stroke = Stroke::new(1.0, t.text);
    v.text_cursor.stroke = Stroke::new(2.0, t.text);
    let r = CornerRadius::same(7);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.inactive.bg_fill = t.bg;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.line);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.faint);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.active.bg_fill = t.line;
    v.widgets.active.weak_bg_fill = t.line;
    v.widgets.active.bg_stroke = Stroke::new(1.0, t.muted);
    v.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.open.weak_bg_fill = t.hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0, t.line);
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        use egui::{FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    });
}

// ---------- icons, drawn as shapes so they never depend on a font

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Plus,
    FolderPlus,
    Folder,
    Sun,
    Moon,
    List,
    Check,
    Quote,
    Link,
    Code,
    Close,
    Help,
    Gear,
}

pub fn paint_icon(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let p = ui.painter();
    let c = rect.center();
    let s = Stroke::new(1.6, color);
    let r = 7.0;
    match icon {
        Icon::Plus => {
            p.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], s);
            p.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], s);
        }
        Icon::Folder | Icon::FolderPlus => {
            let body = Rect::from_min_max(pos2(c.x - 8.0, c.y - 4.0), pos2(c.x + 8.0, c.y + 6.0));
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 8.0, c.y - 4.0), pos2(c.x - 8.0, c.y - 6.5)], s);
            p.line_segment([pos2(c.x - 8.0, c.y - 6.5), pos2(c.x - 3.0, c.y - 6.5)], s);
            p.line_segment([pos2(c.x - 3.0, c.y - 6.5), pos2(c.x - 1.0, c.y - 4.0)], s);
            if icon == Icon::FolderPlus {
                p.line_segment([pos2(c.x - 3.0, c.y + 1.0), pos2(c.x + 3.0, c.y + 1.0)], s);
                p.line_segment([pos2(c.x, c.y - 2.0), pos2(c.x, c.y + 4.0)], s);
            }
        }
        Icon::Sun => {
            p.circle_stroke(c, 3.5, s);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 6.0, c + d * 8.0], s);
            }
        }
        Icon::Moon => {
            p.circle_filled(c, 7.0, color);
            p.circle_filled(c + vec2(3.5, -2.5), 6.0, ui.visuals().panel_fill);
        }
        Icon::List => {
            for dy in [-5.0, 0.0, 5.0] {
                p.circle_filled(pos2(c.x - 6.0, c.y + dy), 1.3, color);
                p.line_segment([pos2(c.x - 2.5, c.y + dy), pos2(c.x + 8.0, c.y + dy)], s);
            }
        }
        Icon::Check => {
            let b = Rect::from_center_size(c, vec2(13.0, 13.0));
            p.rect_stroke(b, CornerRadius::same(3), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 3.5, c.y), pos2(c.x - 1.0, c.y + 2.8)], s);
            p.line_segment([pos2(c.x - 1.0, c.y + 2.8), pos2(c.x + 3.8, c.y - 3.0)], s);
        }
        Icon::Quote => {
            p.line_segment([pos2(c.x - 7.0, c.y - 6.0), pos2(c.x - 7.0, c.y + 6.0)], Stroke::new(2.2, color));
            for dy in [-4.0, 0.0, 4.0] {
                p.line_segment([pos2(c.x - 3.0, c.y + dy), pos2(c.x + 8.0, c.y + dy)], s);
            }
        }
        Icon::Link => {
            p.rect_stroke(Rect::from_center_size(c + vec2(-3.5, 0.0), vec2(9.0, 6.0)), CornerRadius::same(3), s, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(c + vec2(3.5, 0.0), vec2(9.0, 6.0)), CornerRadius::same(3), s, StrokeKind::Middle);
        }
        Icon::Code => {
            p.line_segment([pos2(c.x - 3.0, c.y - 5.0), pos2(c.x - 8.0, c.y)], s);
            p.line_segment([pos2(c.x - 8.0, c.y), pos2(c.x - 3.0, c.y + 5.0)], s);
            p.line_segment([pos2(c.x + 3.0, c.y - 5.0), pos2(c.x + 8.0, c.y)], s);
            p.line_segment([pos2(c.x + 8.0, c.y), pos2(c.x + 3.0, c.y + 5.0)], s);
        }
        Icon::Close => {
            let r = 4.0;
            p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], s);
            p.line_segment([pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)], s);
        }
        Icon::Gear => {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.5, c + d * 8.0], Stroke::new(2.2, color));
            }
            p.circle_stroke(c, 5.5, s);
            p.circle_stroke(c, 2.0, s);
        }
        Icon::Help => {
            p.circle_stroke(c, 7.5, s);
            p.text(c, egui::Align2::CENTER_CENTER, "?", egui::FontId::new(11.0, semibold()), color);
        }
    }
}

fn chevron(ui: &Ui, center: egui::Pos2, open: bool, color: Color32) {
    let pts = if open {
        vec![pos2(center.x - 4.0, center.y - 2.0), pos2(center.x + 4.0, center.y - 2.0), pos2(center.x, center.y + 3.0)]
    } else {
        vec![pos2(center.x - 2.0, center.y - 4.0), pos2(center.x + 3.0, center.y), pos2(center.x - 2.0, center.y + 4.0)]
    };
    ui.painter().add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, t: &Theme) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(7), t.hover);
    }
    paint_icon(ui, icon, rect, if resp.hovered() { t.text } else { t.muted });
    resp.on_hover_text(tip)
}

pub fn tool_icon(ui: &mut Ui, icon: Icon, tip: &str, t: &Theme) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
    }
    paint_icon(ui, icon, rect, t.text);
    resp.on_hover_text(tip)
}

pub fn tool_button(ui: &mut Ui, label: RichText, tip: &str, t: &Theme) -> Response {
    let b = egui::Button::new(label.size(15.0).color(t.text)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(vec2(34.0, 30.0));
    ui.add(b).on_hover_text(tip)
}

pub fn primary_button(ui: &mut Ui, label: &str, t: &Theme) -> Response {
    let b = egui::Button::new(RichText::new(label).family(semibold()).size(13.0).color(t.bg))
        .fill(t.text)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(0.0, 30.0));
    ui.add(b)
}

pub fn primary_with_icon(ui: &mut Ui, icon: Icon, label: &str, tip: &str, t: &Theme) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::new(13.0, semibold()), t.bg);
    let size = vec2(galley.size().x + 42.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() { t.muted } else { t.text };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    paint_icon(ui, icon, Rect::from_min_size(rect.min + vec2(4.0, 0.0), vec2(26.0, 30.0)), t.bg);
    ui.painter().galley(pos2(rect.min.x + 30.0, rect.center().y - galley.size().y / 2.0), galley, t.bg);
    resp.on_hover_text(tip)
}

pub fn separator(ui: &mut Ui, t: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(13.0, 22.0), Sense::hover());
    ui.painter().line_segment([pos2(rect.center().x, rect.top()), pos2(rect.center().x, rect.bottom())], Stroke::new(1.0, t.line));
}

/// One note row in the sidebar.
pub fn row(ui: &mut Ui, label: &str, sub: Option<&str>, selected: bool, indent: f32, t: &Theme) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover.gamma_multiply(0.7));
    }
    let font = egui::FontId::new(13.5, if selected { semibold() } else { FontFamily::Proportional });
    let color = if selected { t.text } else { t.muted };
    let max = (w - indent - 12.0).max(10.0);
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.min.x + indent, rect.center().y - g.size().y / 2.0), g, color);
    if let Some(s) = sub {
        ui.painter().text(pos2(rect.max.x - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, s, egui::FontId::new(11.5, FontFamily::Proportional), t.faint);
    }
    resp
}

pub fn folder_row(ui: &mut Ui, label: &str, count: usize, open: bool, t: &Theme) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
    }
    chevron(ui, pos2(rect.min.x + 10.0, rect.center().y), open, t.muted);
    paint_icon(ui, Icon::Folder, Rect::from_center_size(pos2(rect.min.x + 30.0, rect.center().y), vec2(20.0, 20.0)), t.text);
    ui.painter().text(pos2(rect.min.x + 46.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::new(13.5, FontFamily::Proportional), t.text);
    ui.painter().text(pos2(rect.max.x - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, count.to_string(), egui::FontId::new(12.0, FontFamily::Proportional), t.muted);
    resp
}

/// Returns (clicked, close clicked).
pub fn tab(ui: &mut Ui, title: &str, active: bool, dirty: bool, t: &Theme) -> (bool, bool) {
    let font = egui::FontId::new(13.0, FontFamily::Proportional);
    let color = if active { t.text } else { t.muted };
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(180.0);
    let g = ui.painter().layout_job(job);
    let w = g.size().x + 52.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let shape_rect = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y + 1.0));
    if active {
        ui.painter().rect_filled(shape_rect, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, t.bg);
        ui.painter().rect_stroke(shape_rect, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, Stroke::new(1.0, t.line), StrokeKind::Inside);
        ui.painter().line_segment([pos2(shape_rect.min.x + 1.0, shape_rect.max.y - 0.5), pos2(shape_rect.max.x - 1.0, shape_rect.max.y - 0.5)], Stroke::new(1.5, t.bg));
    } else if resp.hovered() {
        ui.painter().rect_filled(shape_rect, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, t.hover);
    }
    ui.painter().galley(pos2(rect.min.x + 14.0, rect.center().y - g.size().y / 2.0), g, color);
    let close_rect = Rect::from_center_size(pos2(rect.max.x - 18.0, rect.center().y), vec2(20.0, 20.0));
    let close_resp = ui.interact(close_rect, resp.id.with("close"), Sense::click());
    if dirty && !close_resp.hovered() {
        ui.painter().circle_filled(close_rect.center(), 3.5, t.text);
    } else {
        if close_resp.hovered() {
            ui.painter().rect_filled(close_rect, CornerRadius::same(4), t.line);
        }
        paint_icon(ui, Icon::Close, close_rect, if active || close_resp.hovered() { t.text } else { t.faint });
    }
    let middle = resp.middle_clicked();
    (resp.clicked() && !close_resp.clicked(), close_resp.clicked() || middle)
}

pub fn dialog_frame(t: &Theme) -> egui::Frame {
    egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.line)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(22))
}

pub fn dialog_title(ui: &mut Ui, text: &str, t: &Theme) {
    ui.label(RichText::new(text).family(bold()).size(17.0).color(t.text));
    ui.add_space(12.0);
}

pub fn error(ui: &mut Ui, msg: &str, t: &Theme) {
    if !msg.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(msg).size(12.5).color(t.danger));
    }
}

/// Returns (ok, cancel).
pub fn dialog_buttons(ui: &mut Ui, ok_label: &str, t: &Theme) -> (bool, bool) {
    ui.add_space(16.0);
    let mut ok = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        ok = primary_button(ui, ok_label, t).clicked();
        cancel = ui.button("Cancel").clicked();
    });
    (ok, cancel)
}
