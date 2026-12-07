//! Shared canvas helpers: pan/zoom transform, grid, and colours.
//! Both diagram editors use these so they look and feel the same.

use egui::{Color32, Pos2, Rect, Response, Stroke, Ui, Vec2};

/// World coordinates are what the diagram text stores (integers).
/// Screen = rect.min + offset + world * zoom.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub offset: Vec2,
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self { offset: Vec2::new(24.0, 24.0), zoom: 1.0 }
    }
}

impl View {
    pub fn to_screen(&self, rect: Rect, p: Pos2) -> Pos2 {
        rect.min + self.offset + p.to_vec2() * self.zoom
    }
    pub fn to_world(&self, rect: Rect, p: Pos2) -> Pos2 {
        ((p - rect.min - self.offset) / self.zoom).to_pos2()
    }

    /// Drag on empty background pans. Ctrl/Cmd + wheel (or pinch) zooms
    /// around the pointer. When `embedded` is true (diagram inside a
    /// scrolling note) a plain wheel is left alone so the note scrolls.
    /// When false (pop-out window) a plain wheel pans.
    pub fn handle_input(&mut self, ui: &Ui, rect: Rect, background: &Response, embedded: bool) {
        if background.dragged_by(egui::PointerButton::Primary) || background.dragged_by(egui::PointerButton::Middle) {
            self.offset += background.drag_delta();
        }
        if !background.hovered() {
            return;
        }
        let (zoom, scroll, cmd, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.command, i.pointer.hover_pos()));
        let mut factor = zoom;
        if cmd && scroll.y != 0.0 {
            factor *= (scroll.y * 0.002).exp();
        }
        if factor != 1.0 {
            if let Some(p) = pointer {
                let before = self.to_world(rect, p);
                self.zoom = (self.zoom * factor).clamp(0.3, 3.0);
                let after = self.to_screen(rect, before);
                self.offset += p - after;
            }
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        } else if !embedded && scroll != Vec2::ZERO {
            self.offset += scroll;
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }

    /// Fit a world-space bounding box into the rect with a margin.
    pub fn fit(&mut self, rect: Rect, world: Rect) {
        if !world.is_finite() || world.width() <= 0.0 {
            *self = Self::default();
            return;
        }
        let margin = 40.0;
        let zx = (rect.width() - 2.0 * margin) / world.width();
        let zy = (rect.height() - 2.0 * margin) / world.height();
        self.zoom = zx.min(zy).clamp(0.3, 1.5);
        let size = world.size() * self.zoom;
        self.offset = (rect.size() - size) / 2.0 - world.min.to_vec2() * self.zoom;
    }
}

/// Snap a world coordinate to the 10 px grid.
pub fn snap(p: Pos2) -> Pos2 {
    Pos2::new((p.x / 10.0).round() * 10.0, (p.y / 10.0).round() * 10.0)
}

pub fn grid(ui: &Ui, rect: Rect, view: &View, c: &Colors) {
    let step = 20.0 * view.zoom;
    if step < 6.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    let start = rect.min + Vec2::new(view.offset.x.rem_euclid(step), view.offset.y.rem_euclid(step));
    let mut y = start.y;
    while y < rect.max.y {
        let mut x = start.x;
        while x < rect.max.x {
            painter.circle_filled(Pos2::new(x, y), 1.0, c.grid);
            x += step;
        }
        y += step;
    }
}

/// Colours for both editors. Ground follows the app's black/white theme,
/// accents come from Dracula so diagrams match code blocks.
#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Color32,
    pub panel: Color32,
    pub grid: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub node: Color32,
    pub node_stroke: Color32,
    pub selected: Color32,
    pub accent: Color32,  // Dracula purple
    pub good: Color32,    // Dracula green
    pub warn: Color32,    // Dracula orange
    pub bad: Color32,     // Dracula red
    pub info: Color32,    // Dracula cyan
}

impl Colors {
    pub fn get(dark: bool) -> Self {
        let d = |r, g, b| Color32::from_rgb(r, g, b);
        if dark {
            Self {
                bg: d(0x0a, 0x0a, 0x0a), panel: d(0x00, 0x00, 0x00), grid: d(0x2a, 0x2a, 0x2a),
                text: d(0xed, 0xed, 0xed), muted: d(0x8f, 0x8f, 0x8f), line: d(0x55, 0x55, 0x55),
                node: d(0x16, 0x16, 0x16), node_stroke: d(0x3a, 0x3a, 0x3a), selected: d(0xed, 0xed, 0xed),
                accent: d(0xbd, 0x93, 0xf9), good: d(0x50, 0xfa, 0x7b), warn: d(0xff, 0xb8, 0x6c),
                bad: d(0xff, 0x55, 0x55), info: d(0x8b, 0xe9, 0xfd),
            }
        } else {
            Self {
                bg: d(0xff, 0xff, 0xff), panel: d(0xfa, 0xfa, 0xfa), grid: d(0xdd, 0xdd, 0xdd),
                text: d(0x0a, 0x0a, 0x0a), muted: d(0x66, 0x66, 0x66), line: d(0x99, 0x99, 0x99),
                node: d(0xff, 0xff, 0xff), node_stroke: d(0xcc, 0xcc, 0xcc), selected: d(0x0a, 0x0a, 0x0a),
                accent: d(0x7c, 0x4d, 0xdb), good: d(0x1f, 0x9d, 0x4c), warn: d(0xc2, 0x6a, 0x00),
                bad: d(0xd0, 0x2b, 0x2b), info: d(0x0b, 0x7d, 0x9a),
            }
        }
    }
}

pub fn thin(c: Color32) -> Stroke {
    Stroke::new(1.0, c)
}
