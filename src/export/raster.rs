//! Draws a laid out page into an image: shapes with tiny-skia, text with
//! ab_glyph outlines.

use ab_glyph::{Font, PxScale, ScaleFont, point};
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use super::layout::{font, Color, Op, Page};

/// Images taller than this are scaled down so the clipboard can take them.
const MAX_SIDE: f32 = 16_000.0;

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.01 {
        return PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, y, w.max(0.01), h.max(0.01))?).into();
    }
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn line(pm: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, c: Color, width: f32, dash: bool, t: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    let Some(path) = pb.finish() else { return };
    let mut stroke = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
    if dash {
        stroke.dash = StrokeDash::new(vec![4.0, 3.0], 0.0);
    }
    pm.stroke_path(&path, &paint(c), &stroke, t, None);
}

/// Blends one glyph coverage value into the (premultiplied) pixmap.
fn blend(pm: &mut Pixmap, x: i32, y: i32, c: Color, cov: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return;
    }
    let a = (cov.clamp(0.0, 1.0) * c[3] as f32 / 255.0).min(1.0);
    let i = ((y * w + x) * 4) as usize;
    let d = pm.data_mut();
    for k in 0..3 {
        d[i + k] = (c[k] as f32 * a + d[i + k] as f32 * (1.0 - a)).round() as u8;
    }
    d[i + 3] = (255.0 * a + d[i + 3] as f32 * (1.0 - a)).round() as u8;
}

fn draw_text(pm: &mut Pixmap, s: f32, x: f32, y: f32, size: f32, kind: super::layout::FontKind, c: Color, text: &str) {
    let f = font(kind);
    let upem = f.units_per_em().unwrap_or(1000.0);
    let px = size * s;
    let scale = PxScale::from(px * f.height_unscaled() / upem);
    let sf = f.as_scaled(scale);
    let mut pen = x * s;
    let base = y * s;
    for ch in text.chars() {
        let id = f.glyph_id(ch);
        let g = id.with_scale_and_position(scale, point(pen, base));
        if let Some(og) = f.outline_glyph(g) {
            let b = og.px_bounds();
            og.draw(|gx, gy, cov| blend(pm, b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c, cov));
        }
        pen += sf.h_advance(id);
    }
}

/// Draws the page at `scale` pixels per point on a white background.
pub fn render(page: &Page, scale: f32) -> Pixmap {
    let mut s = scale;
    if page.h * s > MAX_SIDE {
        s = MAX_SIDE / page.h;
    }
    let (w, h) = ((page.w * s).ceil().max(1.0) as u32, (page.h * s).ceil().max(1.0) as u32);
    let mut pm = Pixmap::new(w, h).expect("image size");
    pm.fill(tiny_skia::Color::WHITE);
    let t = Transform::from_scale(s, s);
    for op in &page.ops {
        match op {
            Op::Rect { x, y, w, h, fill, stroke, radius } => {
                let Some(path) = rounded(*x, *y, *w, *h, *radius) else { continue };
                if let Some(c) = fill {
                    pm.fill_path(&path, &paint(*c), FillRule::Winding, t, None);
                }
                if let Some((c, width)) = stroke {
                    pm.stroke_path(&path, &paint(*c), &Stroke { width: *width, ..Default::default() }, t, None);
                }
            }
            Op::Circle { cx, cy, r, fill, stroke } => {
                let Some(path) = PathBuilder::from_circle(*cx, *cy, r.max(0.01)) else { continue };
                if let Some(c) = fill {
                    pm.fill_path(&path, &paint(*c), FillRule::Winding, t, None);
                }
                if let Some((c, width)) = stroke {
                    pm.stroke_path(&path, &paint(*c), &Stroke { width: *width, ..Default::default() }, t, None);
                }
            }
            Op::Line { x1, y1, x2, y2, color, width, dash } => line(&mut pm, *x1, *y1, *x2, *y2, *color, *width, *dash, t),
            Op::Text { x, y, size, font: kind, color, text, underline, strike } => {
                draw_text(&mut pm, s, *x, *y, *size, *kind, *color, text);
                if *underline || *strike {
                    let tw = super::layout::text_width(*kind, *size, text);
                    let ly = if *underline { y + size * 0.15 } else { y - size * 0.3 };
                    line(&mut pm, *x, ly, x + tw, ly, *color, (size * 0.07).max(0.6), false, t);
                }
            }
        }
    }
    pm
}

pub fn png(page: &Page, scale: f32) -> Vec<u8> {
    render(page, scale).encode_png().unwrap_or_default()
}

/// (width, height, RGBA bytes). The background is opaque, so premultiplied
/// and straight alpha are the same.
pub fn rgba(page: &Page, scale: f32) -> (usize, usize, Vec<u8>) {
    let pm = render(page, scale);
    (pm.width() as usize, pm.height() as usize, pm.data().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::layout::{layout, Opts};

    #[test]
    fn draws_text_and_shapes() {
        let pages = layout(&crate::export::parse("# Hello\n\n```network\ndevice R1 router 0 0\n```\n"), Opts::image());
        let (w, h, data) = rgba(&pages[0], 1.0);
        assert_eq!(data.len(), w * h * 4);
        let dark = data.chunks(4).filter(|p| p[0] < 100).count();
        assert!(dark > 200, "only {dark} dark pixels");
        assert!(png(&pages[0], 1.0).starts_with(&[0x89, b'P', b'N', b'G']));
    }
}

/// Draws the app icon (black rounded square, three text lines and a purple
/// cursor) to $INKPAD_ICON: INKPAD_ICON=packaging/inkpad.png cargo test make_icon -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn make_icon() {
    use crate::export::layout::{Op, Page, WHITE};
    let s = 256.0;
    let line = |x1: f32, x2: f32, y: f32| Op::Line { x1, y1: y, x2, y2: y, color: WHITE, width: 16.0, dash: false };
    let ops = vec![
        Op::Rect { x: 8.0, y: 8.0, w: s - 16.0, h: s - 16.0, fill: Some([10, 10, 10, 255]), stroke: Some(([60, 60, 60, 255], 2.0)), radius: 56.0 },
        line(64.0, 192.0, 84.0),
        line(64.0, 168.0, 128.0),
        line(64.0, 128.0, 172.0),
        Op::Rect { x: 146.0, y: 152.0, w: 12.0, h: 40.0, fill: Some([189, 147, 249, 255]), stroke: None, radius: 4.0 },
    ];
    let page = Page { w: s, h: s, ops };
    let mut pm = render(&page, 1.0);
    // transparent corners: clear pixels outside the rounded square
    let path = rounded(8.0, 8.0, s - 16.0, s - 16.0, 56.0).unwrap();
    let mut mask = tiny_skia::Mask::new(256, 256).unwrap();
    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
    let m = mask.data().to_vec();
    for (i, px) in pm.data_mut().chunks_mut(4).enumerate() {
        let a = m[i] as f32 / 255.0;
        for c in px.iter_mut() {
            *c = (*c as f32 * a).round() as u8;
        }
    }
    std::fs::write(std::env::var("INKPAD_ICON").unwrap(), pm.encode_png().unwrap()).unwrap();
}
