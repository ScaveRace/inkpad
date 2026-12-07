//! Lays out blocks into pages of simple drawing operations, in points
//! (1/72 inch). The same operations are written to PDF or drawn into PNGs.

use std::sync::OnceLock;

use ab_glyph::{Font, FontRef};

use super::{Block, Marker, Span, Style};
use crate::theme::font_data;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum FontKind {
    Regular,
    Bold,
    SemiBold,
    Italic,
    Mono,
    MonoBold,
}

impl FontKind {
    pub const ALL: [FontKind; 6] = [Self::Regular, Self::Bold, Self::SemiBold, Self::Italic, Self::Mono, Self::MonoBold];

    pub fn data(self) -> &'static [u8] {
        match self {
            Self::Regular => font_data::INTER,
            Self::Bold => font_data::INTER_BOLD,
            Self::SemiBold => font_data::INTER_SEMIBOLD,
            Self::Italic => font_data::INTER_ITALIC,
            Self::Mono => font_data::MONO,
            Self::MonoBold => font_data::MONO_BOLD,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    /// PostScript-ish name for the PDF.
    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "Inter-Regular",
            Self::Bold => "Inter-Bold",
            Self::SemiBold => "Inter-SemiBold",
            Self::Italic => "Inter-Italic",
            Self::Mono => "JetBrainsMono-Regular",
            Self::MonoBold => "JetBrainsMono-Bold",
        }
    }
}

pub fn font(k: FontKind) -> &'static FontRef<'static> {
    static FONTS: OnceLock<Vec<FontRef<'static>>> = OnceLock::new();
    let all = FONTS.get_or_init(|| FontKind::ALL.iter().map(|k| FontRef::try_from_slice(k.data()).expect("bundled font")).collect());
    &all[k.index()]
}

/// Width of a text in points at `size` (em size). No kerning, so PDF and
/// PNG agree exactly.
pub fn text_width(k: FontKind, size: f32, text: &str) -> f32 {
    let f = font(k);
    let upem = f.units_per_em().unwrap_or(1000.0);
    text.chars().map(|c| f.h_advance_unscaled(f.glyph_id(c))).sum::<f32>() * size / upem
}

pub type Color = [u8; 4];

pub const INK: Color = [17, 17, 17, 255];
pub const MUTED: Color = [102, 102, 102, 255];
pub const FAINT: Color = [160, 160, 160, 255];
pub const LINE: Color = [221, 221, 221, 255];
pub const CODE_BG: Color = [244, 244, 246, 255];
pub const WHITE: Color = [255, 255, 255, 255];

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// `y` is the baseline
    Text { x: f32, y: f32, size: f32, font: FontKind, color: Color, text: String, underline: bool, strike: bool },
    Rect { x: f32, y: f32, w: f32, h: f32, fill: Option<Color>, stroke: Option<(Color, f32)>, radius: f32 },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32, dash: bool },
    Circle { cx: f32, cy: f32, r: f32, fill: Option<Color>, stroke: Option<(Color, f32)> },
}

impl Op {
    /// Scale by `s` around the origin, then move by (dx, dy).
    pub fn transform(&self, dx: f32, dy: f32, s: f32) -> Op {
        let p = |x: f32, y: f32| (x * s + dx, y * s + dy);
        match self.clone() {
            Op::Text { x, y, size, font, color, text, underline, strike } => {
                let (x, y) = p(x, y);
                Op::Text { x, y, size: size * s, font, color, text, underline, strike }
            }
            Op::Rect { x, y, w, h, fill, stroke, radius } => {
                let (x, y) = p(x, y);
                Op::Rect { x, y, w: w * s, h: h * s, fill, stroke: stroke.map(|(c, w)| (c, w * s)), radius: radius * s }
            }
            Op::Line { x1, y1, x2, y2, color, width, dash } => {
                let (x1, y1) = p(x1, y1);
                let (x2, y2) = p(x2, y2);
                Op::Line { x1, y1, x2, y2, color, width: width * s, dash }
            }
            Op::Circle { cx, cy, r, fill, stroke } => {
                let (cx, cy) = p(cx, cy);
                Op::Circle { cx, cy, r: r * s, fill, stroke: stroke.map(|(c, w)| (c, w * s)) }
            }
        }
    }
}

/// Text centred on `cx`.
pub fn text_centered(cx: f32, y: f32, size: f32, font: FontKind, color: Color, text: &str) -> Op {
    let w = text_width(font, size, text);
    Op::Text { x: cx - w / 2.0, y, size, font, color, text: text.to_string(), underline: false, strike: false }
}

pub fn text(x: f32, y: f32, size: f32, font: FontKind, color: Color, s: &str) -> Op {
    Op::Text { x, y, size, font, color, text: s.to_string(), underline: false, strike: false }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    pub ops: Vec<Op>,
}

pub struct Opts {
    pub width: f32,
    /// None: one long page that grows with the content (for images)
    pub page_height: Option<f32>,
    pub margin: f32,
    pub page_numbers: bool,
}

impl Opts {
    pub fn a4() -> Self {
        Self { width: 595.0, page_height: Some(842.0), margin: 56.0, page_numbers: true }
    }
    pub fn image() -> Self {
        Self { width: 640.0, page_height: None, margin: 36.0, page_numbers: false }
    }
}

const BODY: f32 = 10.5;
const LEAD: f32 = 1.5;
const CODE: f32 = 8.6;

struct L {
    opts: Opts,
    pages: Vec<Page>,
    ops: Vec<Op>,
    y: f32,
}

impl L {
    fn left(&self) -> f32 {
        self.opts.margin
    }
    fn width(&self) -> f32 {
        self.opts.width - 2.0 * self.opts.margin
    }
    fn bottom(&self) -> f32 {
        self.opts.page_height.map(|h| h - self.opts.margin).unwrap_or(f32::INFINITY)
    }
    fn new_page(&mut self) {
        let h = self.opts.page_height.unwrap_or(self.y + self.opts.margin);
        self.pages.push(Page { w: self.opts.width, h, ops: std::mem::take(&mut self.ops) });
        self.y = self.opts.margin;
    }
    /// Starts a new page when `h` more points don't fit (and the page isn't empty).
    fn need(&mut self, h: f32) {
        if self.y + h > self.bottom() && self.y > self.opts.margin + 0.5 {
            self.new_page();
        }
    }
    fn space(&mut self, h: f32) {
        if self.y > self.opts.margin + 0.5 {
            self.y = (self.y + h).min(self.bottom());
        }
    }

    /// Wrapped rich text. `marker` is drawn in the hanging indent of the first line.
    fn text(&mut self, spans: &[Span], size: f32, base: Style, indent: f32, color: Color, heading: bool, marker: Option<&Marker>) {
        let lh = size * LEAD;
        let x0 = self.left() + indent;
        let max_w = self.width() - indent;
        let font_of = |st: Style| -> FontKind {
            match (st.code, st.bold || heading, st.italic, st.link) {
                (true, true, _, _) => FontKind::MonoBold,
                (true, false, _, _) => FontKind::Mono,
                (false, true, _, _) => FontKind::Bold,
                (false, false, true, _) => FontKind::Italic,
                (false, false, false, true) => FontKind::SemiBold,
                _ => FontKind::Regular,
            }
        };
        // pieces: words with their trailing spaces
        let mut pieces: Vec<(String, Style)> = Vec::new();
        for sp in spans {
            let st = Style { bold: sp.style.bold || base.bold, italic: sp.style.italic || base.italic, ..sp.style };
            let mut cur = String::new();
            let mut in_space = false;
            for c in sp.text.chars() {
                if c.is_whitespace() {
                    in_space = true;
                    cur.push(' ');
                } else {
                    if in_space {
                        pieces.push((std::mem::take(&mut cur), st));
                        in_space = false;
                    }
                    cur.push(c);
                }
            }
            if !cur.is_empty() {
                pieces.push((cur, st));
            }
        }
        let fsize = |st: Style| if st.code { size * 0.9 } else { size };
        let mut lines: Vec<Vec<(String, Style)>> = vec![Vec::new()];
        let mut line_w = 0.0;
        for (piece, st) in pieces {
            let w = text_width(font_of(st), fsize(st), &piece);
            let w_trim = text_width(font_of(st), fsize(st), piece.trim_end());
            if line_w + w_trim > max_w && line_w > 0.0 {
                lines.push(Vec::new());
                line_w = 0.0;
            }
            if w_trim > max_w {
                // a word longer than the line: break it by characters
                let mut chunk = String::new();
                for c in piece.chars() {
                    let cw = text_width(font_of(st), fsize(st), &c.to_string());
                    if line_w + cw > max_w && line_w > 0.0 {
                        lines.last_mut().unwrap().push((std::mem::take(&mut chunk), st));
                        lines.push(Vec::new());
                        line_w = 0.0;
                    }
                    chunk.push(c);
                    line_w += cw;
                }
                lines.last_mut().unwrap().push((chunk, st));
                continue;
            }
            lines.last_mut().unwrap().push((piece, st));
            line_w += w;
        }
        if lines.len() == 1 && lines[0].is_empty() {
            self.need(lh);
            self.y += lh;
            return;
        }
        for (li, line) in lines.iter().enumerate() {
            self.need(lh);
            let base_y = self.y + (lh + size * 0.72) / 2.0;
            if li == 0 {
                if let Some(m) = marker {
                    self.marker(m, x0, base_y, size, color);
                }
            }
            let mut x = x0;
            let n = line.len();
            for (pi, (piece, st)) in line.iter().enumerate() {
                let piece = if pi + 1 == n { piece.trim_end().to_string() } else { piece.clone() };
                let f = font_of(*st);
                let fs = fsize(*st);
                let w = text_width(f, fs, &piece);
                if st.code {
                    let pad = 1.5;
                    self.ops.push(Op::Rect { x: x - pad, y: base_y - fs * 0.85, w: text_width(f, fs, piece.trim_end()) + 2.0 * pad, h: fs * 1.15, fill: Some(CODE_BG), stroke: None, radius: 2.0 });
                }
                let c = if st.link { INK } else { color };
                self.ops.push(Op::Text { x, y: base_y, size: fs, font: f, color: c, text: piece, underline: st.link, strike: st.strike });
                x += w;
            }
            self.y += lh;
        }
    }

    fn marker(&mut self, m: &Marker, x0: f32, base_y: f32, size: f32, color: Color) {
        match m {
            Marker::Bullet => self.ops.push(Op::Circle { cx: x0 - 8.0, cy: base_y - size * 0.33, r: size * 0.16, fill: Some(color), stroke: None }),
            Marker::Number(n) => {
                let w = text_width(FontKind::Regular, size, n);
                self.ops.push(text(x0 - 4.0 - w, base_y, size, FontKind::Regular, MUTED, n));
            }
            Marker::Check(done) => {
                let s = size * 0.85;
                let (bx, by) = (x0 - 4.0 - s, base_y - s * 0.85);
                self.ops.push(Op::Rect { x: bx, y: by, w: s, h: s, fill: if *done { Some(INK) } else { None }, stroke: Some((INK, 0.8)), radius: 1.5 });
                if *done {
                    self.ops.push(Op::Line { x1: bx + s * 0.22, y1: by + s * 0.52, x2: bx + s * 0.42, y2: by + s * 0.72, color: WHITE, width: 1.2, dash: false });
                    self.ops.push(Op::Line { x1: bx + s * 0.42, y1: by + s * 0.72, x2: bx + s * 0.8, y2: by + s * 0.28, color: WHITE, width: 1.2, dash: false });
                }
            }
        }
    }

    fn code(&mut self, lang: &str, code: &str) {
        let lh = CODE * 1.45;
        let pad = 8.0;
        let x0 = self.left();
        let w = self.width();
        let max_chars = (((w - 2.0 * pad) / text_width(FontKind::Mono, CODE, "M")).floor() as usize).max(10);
        let mut lines: Vec<String> = Vec::new();
        for l in code.lines() {
            let l = l.replace('\t', "    ");
            let chars: Vec<char> = l.chars().collect();
            if chars.is_empty() {
                lines.push(String::new());
            }
            for chunk in chars.chunks(max_chars) {
                lines.push(chunk.iter().collect());
            }
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        self.need(lh * 2.0 + 2.0 * pad);
        let mut seg_start = self.y;
        let mut rect_at = self.ops.len();
        self.y += pad;
        if !lang.is_empty() {
            let lw = text_width(FontKind::Regular, 7.5, lang);
            self.ops.push(text(x0 + w - pad - lw, self.y + 6.0, 7.5, FontKind::Regular, FAINT, lang));
        }
        for line in lines {
            if self.y + lh + pad > self.bottom() {
                self.ops.insert(rect_at, Op::Rect { x: x0, y: seg_start, w, h: self.y + pad - seg_start, fill: Some(CODE_BG), stroke: None, radius: 4.0 });
                self.new_page();
                seg_start = self.y;
                rect_at = self.ops.len();
                self.y += pad;
            }
            self.ops.push(text(x0 + pad, self.y + lh * 0.75, CODE, FontKind::Mono, INK, &line));
            self.y += lh;
        }
        self.y += pad;
        self.ops.insert(rect_at, Op::Rect { x: x0, y: seg_start, w, h: self.y - seg_start, fill: Some(CODE_BG), stroke: None, radius: 4.0 });
    }

    fn diagram(&mut self, kind: crate::diagram::Kind, body: &str) {
        let (dops, dw, dh) = super::diagram::render(kind, body);
        let mut s = (self.width() / dw).min(0.8);
        if let Some(ph) = self.opts.page_height {
            let avail = ph - 2.0 * self.opts.margin - 8.0;
            if dh * s > avail {
                s = avail / dh;
            }
        }
        self.need(dh * s + 8.0);
        let dx = self.left() + (self.width() - dw * s) / 2.0;
        let dy = self.y + 4.0;
        self.ops.push(Op::Rect { x: self.left(), y: dy, w: self.width(), h: dh * s, fill: None, stroke: Some((LINE, 0.6)), radius: 4.0 });
        for op in &dops {
            self.ops.push(op.transform(dx, dy, s));
        }
        self.y = dy + dh * s + 4.0;
    }
}

/// Lays the blocks out into pages.
pub fn layout(blocks: &[Block], opts: Opts) -> Vec<Page> {
    let page_numbers = opts.page_numbers;
    let mut l = L { y: opts.margin, opts, pages: Vec::new(), ops: Vec::new() };
    for (bi, b) in blocks.iter().enumerate() {
        match b {
            Block::Heading(level, spans) => {
                let size = match level {
                    1 => 20.0,
                    2 => 15.0,
                    _ => 12.5,
                };
                l.space(if *level == 1 { 10.0 } else { 8.0 });
                // keep a heading together with what follows it
                let next = blocks[bi + 1..].iter().find(|b| !matches!(b, Block::Blank));
                let follow = match next {
                    Some(Block::Diagram { kind, body }) => {
                        let (_, dw, dh) = super::diagram::render(*kind, body);
                        let s = (l.width() / dw).min(0.8);
                        let max = l.opts.page_height.map(|h| h - 2.0 * l.opts.margin - size * 2.0).unwrap_or(f32::INFINITY);
                        (dh * s + 16.0).min(max)
                    }
                    Some(Block::Code { .. }) => CODE * 1.45 * 3.0 + 16.0,
                    _ => BODY * LEAD * 2.0,
                };
                l.need(size * LEAD + follow);
                l.text(spans, size, Style::default(), 0.0, INK, true, None);
                l.space(2.0);
            }
            Block::Para(spans) => l.text(spans, BODY, Style::default(), 0.0, INK, false, None),
            Block::Blank => l.space(BODY * 0.7),
            Block::Item { indent, marker, spans } => {
                let ind = 16.0 + *indent as f32 * 16.0;
                let (color, base) = match marker {
                    Marker::Check(true) => (MUTED, Style::default()),
                    _ => (INK, Style::default()),
                };
                l.text(spans, BODY, base, ind, color, false, Some(marker));
            }
            Block::Quote(spans) => {
                let top = l.y;
                l.text(spans, BODY, Style { italic: true, ..Default::default() }, 12.0, MUTED, false, None);
                let (x, bottom) = (l.left(), l.y);
                if bottom > top {
                    l.ops.push(Op::Rect { x, y: top + 2.0, w: 2.5, h: bottom - top - 4.0, fill: Some(LINE), stroke: None, radius: 1.0 });
                }
            }
            Block::Code { lang, text } => {
                l.space(3.0);
                l.code(lang, text);
                l.space(3.0);
            }
            Block::Diagram { kind, body } => {
                l.space(3.0);
                l.diagram(*kind, body);
                l.space(3.0);
            }
            Block::Rule => {
                l.need(12.0);
                let (x, w, y) = (l.left(), l.width(), l.y + 6.0);
                l.ops.push(Op::Line { x1: x, y1: y, x2: x + w, y2: y, color: LINE, width: 0.8, dash: false });
                l.y += 12.0;
            }
        }
    }
    if !l.ops.is_empty() || l.pages.is_empty() {
        l.new_page();
    }
    if page_numbers && l.pages.len() > 1 {
        let n = l.pages.len();
        for (i, p) in l.pages.iter_mut().enumerate() {
            let label = format!("{} / {n}", i + 1);
            p.ops.push(text_centered(p.w / 2.0, p.h - 28.0, 8.0, FontKind::Regular, FAINT, &label));
        }
    }
    l.pages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::parse;

    #[test]
    fn measures_text() {
        let w = text_width(FontKind::Regular, 10.0, "Hello");
        assert!(w > 15.0 && w < 35.0, "{w}");
        assert!((text_width(FontKind::Regular, 20.0, "Hello") - 2.0 * w).abs() < 0.01);
    }

    #[test]
    fn long_notes_break_into_pages() {
        let md: String = (0..200).map(|i| format!("Line number {i} with some words to wrap around the page\n")).collect();
        let pages = layout(&parse(&md), Opts::a4());
        assert!(pages.len() >= 3, "{} pages", pages.len());
        for p in &pages {
            for op in &p.ops {
                if let Op::Text { y, .. } = op {
                    assert!(*y <= p.h - 20.0 && *y > 0.0);
                }
            }
        }
        // one long image page
        let img = layout(&parse(&md), Opts::image());
        assert_eq!(img.len(), 1);
        assert!(img[0].h > 2000.0);
    }

    #[test]
    fn wraps_within_the_margins() {
        let md = format!("{}\n```\n{}\n```\n", "word ".repeat(300), "x".repeat(500));
        let pages = layout(&parse(&md), Opts::a4());
        for p in &pages {
            for op in &p.ops {
                if let Op::Text { x, size, font, text, .. } = op {
                    let right = x + text_width(*font, *size, text);
                    assert!(right <= p.w - 56.0 + 0.5, "{right} {text}");
                }
            }
        }
    }
}
