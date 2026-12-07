//! Diagrams as drawing operations, for PDF, Word and PNG export. A print
//! friendly version of what the editors show: white cards, dark lines and a
//! coloured strip per device type.

use super::layout::{text, text_centered, text_width, Color, FontKind, Op, FAINT, INK, LINE, MUTED, WHITE};
use crate::diagram::{db, network, Kind};

const PAD: f32 = 24.0;

/// Returns the operations and the size of the drawing.
pub fn render(kind: Kind, body: &str) -> (Vec<Op>, f32, f32) {
    match kind {
        Kind::Network => net(&network::parse(body)),
        Kind::Db => schema(&db::parse(body)),
    }
}

fn empty(msg: &str) -> (Vec<Op>, f32, f32) {
    (vec![text_centered(150.0, 44.0, 11.0, FontKind::Regular, MUTED, msg)], 300.0, 80.0)
}

fn accent(kind: network::DevKind) -> Color {
    use network::DevKind::*;
    match kind {
        Router => [150, 100, 220, 255],
        Firewall => [220, 70, 70, 255],
        Switch => [40, 160, 190, 255],
        Ap => [40, 160, 190, 255],
        Cloud => [98, 114, 164, 255],
        Server => [50, 170, 90, 255],
        Pc | Laptop => [200, 150, 30, 255],
        Phone => [220, 90, 160, 255],
        Printer => [230, 130, 50, 255],
    }
}

const CW: f32 = 84.0;
const CH: f32 = 64.0;

fn net(n: &network::Network) -> (Vec<Op>, f32, f32) {
    if n.devices.is_empty() {
        return empty("Empty network diagram");
    }
    let min_x = n.devices.iter().map(|d| d.x as f32).fold(f32::INFINITY, f32::min) - CW / 2.0 - PAD;
    let min_y = n.devices.iter().map(|d| d.y as f32).fold(f32::INFINITY, f32::min) - CH / 2.0 - PAD;
    let max_x = n.devices.iter().map(|d| d.x as f32).fold(f32::NEG_INFINITY, f32::max) + CW / 2.0 + PAD;
    let max_y = n.devices.iter().map(|d| d.y as f32).fold(f32::NEG_INFINITY, f32::max) + CH / 2.0 + 18.0 + PAD;
    let pos = |d: &network::Device| (d.x as f32 - min_x, d.y as f32 - min_y);
    let mut ops = Vec::new();
    for l in &n.links {
        let (Some(a), Some(b)) = (n.devices.iter().find(|d| d.id == l.a), n.devices.iter().find(|d| d.id == l.b)) else { continue };
        let ((x1, y1), (x2, y2)) = (pos(a), pos(b));
        ops.push(Op::Line { x1, y1, x2, y2, color: [130, 130, 130, 255], width: 1.6, dash: false });
        if let Some(label) = l.label.as_deref().filter(|s| !s.is_empty()) {
            let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
            let w = text_width(FontKind::Regular, 8.5, label) + 8.0;
            ops.push(Op::Rect { x: mx - w / 2.0, y: my - 7.0, w, h: 14.0, fill: Some(WHITE), stroke: Some((LINE, 0.8)), radius: 3.0 });
            ops.push(text_centered(mx, my + 3.0, 8.5, FontKind::Regular, MUTED, label));
        }
    }
    for d in &n.devices {
        let (cx, cy) = pos(d);
        let (x, y) = (cx - CW / 2.0, cy - CH / 2.0);
        ops.push(Op::Rect { x, y, w: CW, h: CH, fill: Some(WHITE), stroke: Some((INK, 1.2)), radius: 7.0 });
        ops.push(Op::Rect { x: x + 1.0, y: y + 6.0, w: 3.0, h: CH - 12.0, fill: Some(accent(d.kind)), stroke: None, radius: 1.5 });
        ops.push(text_centered(cx, y + 15.0, 8.0, FontKind::Regular, MUTED, d.kind.title()));
        ops.push(text_centered(cx, y + 35.0, fit(&d.id, FontKind::Bold, 12.0, CW - 12.0), FontKind::Bold, INK, &d.id));
        if let Some(ip) = d.ip.as_deref().filter(|s| !s.is_empty()) {
            ops.push(text_centered(cx, y + 52.0, fit(ip, FontKind::Mono, 7.5, CW - 8.0), FontKind::Mono, MUTED, ip));
        }
        if let Some(label) = d.label.as_deref().filter(|s| !s.is_empty()) {
            let w = text_width(FontKind::SemiBold, 9.5, label) + 6.0;
            ops.push(Op::Rect { x: cx - w / 2.0, y: y + CH + 3.0, w, h: 13.0, fill: Some(WHITE), stroke: None, radius: 2.0 });
            ops.push(text_centered(cx, y + CH + 13.0, 9.5, FontKind::SemiBold, INK, label));
        }
    }
    (ops, max_x - min_x, max_y - min_y)
}

/// A font size at most `size` so that `s` fits in `w`.
fn fit(s: &str, f: FontKind, size: f32, w: f32) -> f32 {
    let tw = text_width(f, size, s);
    if tw > w { size * w / tw } else { size }
}

const HEADER: f32 = 30.0;
const ROW: f32 = 22.0;
const BODY_PAD: f32 = 6.0;

fn schema(s: &db::Schema) -> (Vec<Op>, f32, f32) {
    if s.tables.is_empty() {
        return empty("Empty database diagram");
    }
    let badges = |c: &db::Column| {
        let mut b = Vec::new();
        if c.pk {
            b.push("PK");
        }
        if c.fk.is_some() {
            b.push("FK");
        }
        if c.unique {
            b.push("U");
        }
        if c.null {
            b.push("?");
        }
        b.join(" ")
    };
    // card rects
    let cards: Vec<(f32, f32, f32, f32)> = s
        .tables
        .iter()
        .map(|t| {
            let mut w = text_width(FontKind::Bold, 11.0, &t.name) + 24.0;
            for c in &t.cols {
                let cw = text_width(FontKind::Regular, 10.0, &c.name) + text_width(FontKind::Mono, 9.0, &c.ty) + text_width(FontKind::Regular, 7.5, &badges(c)) + 44.0;
                w = w.max(cw);
            }
            (t.x as f32, t.y as f32, w.max(180.0), HEADER + ROW * t.cols.len().max(1) as f32 + BODY_PAD)
        })
        .collect();
    let min_x = cards.iter().map(|c| c.0).fold(f32::INFINITY, f32::min) - PAD;
    let min_y = cards.iter().map(|c| c.1).fold(f32::INFINITY, f32::min) - PAD;
    let max_x = cards.iter().map(|c| c.0 + c.2).fold(f32::NEG_INFINITY, f32::max) + PAD;
    let max_y = cards.iter().map(|c| c.1 + c.3).fold(f32::NEG_INFINITY, f32::max) + PAD;
    let card = |i: usize| {
        let c = cards[i];
        (c.0 - min_x, c.1 - min_y, c.2, c.3)
    };
    let row_y = |i: usize, j: usize| card(i).1 + HEADER + ROW * (j as f32 + 0.5);
    let mut ops = Vec::new();
    let grey: Color = [120, 120, 120, 255];
    // relationships first, under the cards
    for (ti, t) in s.tables.iter().enumerate() {
        for (ci, c) in t.cols.iter().enumerate() {
            let Some((ft, fc)) = &c.fk else { continue };
            let Some(tj) = s.tables.iter().position(|x| &x.name == ft) else { continue };
            let cj = s.tables[tj].cols.iter().position(|x| &x.name == fc).unwrap_or(0);
            let (ax, _, aw, _) = card(ti);
            let (bx, _, bw, _) = card(tj);
            let (y1, y2) = (row_y(ti, ci), row_y(tj, cj));
            // leave from the side facing the other table
            let (x1, d1, x2, d2) = if bx >= ax + aw { (ax + aw, 1.0, bx, -1.0) } else if bx + bw <= ax { (ax, -1.0, bx + bw, 1.0) } else { (ax + aw, 1.0, bx + bw, 1.0) };
            let m1 = x1 + d1 * 18.0;
            let m2 = x2 + d2 * 18.0;
            let mid = if d1 != d2 { (m1 + m2) / 2.0 } else if d1 > 0.0 { m1.max(m2) } else { m1.min(m2) };
            for (xa, ya, xb, yb) in [(x1, y1, mid, y1), (mid, y1, mid, y2), (mid, y2, x2, y2)] {
                ops.push(Op::Line { x1: xa, y1: ya, x2: xb, y2: yb, color: grey, width: 1.3, dash: false });
            }
            // crow's foot (many) at the referencing column
            for dy in [-5.0, 0.0, 5.0] {
                ops.push(Op::Line { x1: x1 + d1 * 10.0, y1, x2: x1, y2: y1 + dy, color: grey, width: 1.3, dash: false });
            }
            // a bar (one) at the referenced column
            ops.push(Op::Line { x1: x2 + d2 * 7.0, y1: y2 - 5.0, x2: x2 + d2 * 7.0, y2: y2 + 5.0, color: grey, width: 1.3, dash: false });
        }
    }
    for (ti, t) in s.tables.iter().enumerate() {
        let (x, y, w, h) = card(ti);
        ops.push(Op::Rect { x, y, w, h, fill: Some(WHITE), stroke: None, radius: 7.0 });
        ops.push(Op::Rect { x: x + 0.5, y: y + 0.5, w: w - 1.0, h: HEADER - 0.5, fill: Some([238, 238, 243, 255]), stroke: None, radius: 6.5 });
        ops.push(Op::Rect { x: x + 0.5, y: y + HEADER - 7.0, w: w - 1.0, h: 7.0, fill: Some([238, 238, 243, 255]), stroke: None, radius: 0.0 });
        ops.push(Op::Line { x1: x, y1: y + HEADER, x2: x + w, y2: y + HEADER, color: LINE, width: 0.8, dash: false });
        ops.push(text(x + 12.0, y + 19.5, 11.0, FontKind::Bold, INK, &t.name));
        if t.cols.is_empty() {
            ops.push(text(x + 12.0, y + HEADER + 15.0, 9.5, FontKind::Italic, FAINT, "no columns"));
        }
        for (j, c) in t.cols.iter().enumerate() {
            let base = y + HEADER + ROW * j as f32 + 15.0;
            if j > 0 {
                let ly = y + HEADER + ROW * j as f32;
                ops.push(Op::Line { x1: x + 8.0, y1: ly, x2: x + w - 8.0, y2: ly, color: [238, 238, 238, 255], width: 0.6, dash: false });
            }
            let f = if c.pk { FontKind::Bold } else { FontKind::Regular };
            ops.push(text(x + 12.0, base, 10.0, f, INK, &c.name));
            let tw = text_width(FontKind::Mono, 9.0, &c.ty);
            ops.push(text(x + w - 12.0 - tw, base, 9.0, FontKind::Mono, MUTED, &c.ty));
            let b = badges(c);
            if !b.is_empty() {
                let bw = text_width(FontKind::SemiBold, 7.5, &b);
                ops.push(text(x + w - 18.0 - tw - bw, base - 0.5, 7.5, FontKind::SemiBold, [150, 100, 220, 255], &b));
            }
        }
        ops.push(Op::Rect { x, y, w, h, fill: None, stroke: Some((INK, 1.2)), radius: 7.0 });
    }
    (ops, max_x - min_x, max_y - min_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_fits_its_size() {
        let (ops, w, h) = render(Kind::Network, network::TEMPLATE);
        assert!(w > 200.0 && h > 200.0);
        for op in &ops {
            if let Op::Rect { x, y, w: rw, h: rh, .. } = op {
                assert!(*x >= 0.0 && *y >= 0.0 && x + rw <= w + 0.1 && y + rh <= h + 0.1);
            }
        }
    }

    #[test]
    fn schema_draws_tables_and_links() {
        let (ops, w, h) = render(Kind::Db, db::TEMPLATE);
        assert!(w > 300.0 && h > 100.0);
        let texts: Vec<&str> = ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.as_str()) } else { None }).collect();
        assert!(texts.contains(&"users") && texts.contains(&"team_id"));
        assert!(ops.iter().filter(|o| matches!(o, Op::Line { .. })).count() > 6);
        assert_eq!(render(Kind::Db, "").1, 300.0);
    }
}
