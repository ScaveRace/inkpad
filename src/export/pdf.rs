//! A small PDF writer for laid out pages. Text is real text (selectable and
//! searchable) in the bundled fonts, which are embedded. Shapes are vectors.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

use ab_glyph::Font;
use flate2::{write::ZlibEncoder, Compression};

use super::layout::{font, Color, FontKind, Op, Page};

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

fn rgb(c: Color) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

fn n(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

/// A PDF text string: UTF-16BE with a byte order mark, as hex.
fn text_string(s: &str) -> String {
    let mut out = String::from("<FEFF");
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

struct Content<'a> {
    h: f32,
    out: String,
    glyphs: &'a mut BTreeMap<FontKind, BTreeMap<u16, char>>,
}

impl Content<'_> {
    fn y(&self, y: f32) -> f32 {
        self.h - y
    }

    fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        if r < 0.01 {
            let _ = writeln!(self.out, "{} {} {} {} re", n(x), n(self.y(y + h)), n(w), n(h));
            return;
        }
        let k = 0.552_284_8 * r;
        let p = |c: &Self, px: f32, py: f32| format!("{} {}", n(px), n(c.y(py)));
        let mut s = String::new();
        let _ = writeln!(s, "{} m", p(self, x + r, y));
        let _ = writeln!(s, "{} l", p(self, x + w - r, y));
        let _ = writeln!(s, "{} {} {} c", p(self, x + w - r + k, y), p(self, x + w, y + r - k), p(self, x + w, y + r));
        let _ = writeln!(s, "{} l", p(self, x + w, y + h - r));
        let _ = writeln!(s, "{} {} {} c", p(self, x + w, y + h - r + k), p(self, x + w - r + k, y + h), p(self, x + w - r, y + h));
        let _ = writeln!(s, "{} l", p(self, x + r, y + h));
        let _ = writeln!(s, "{} {} {} c", p(self, x + r - k, y + h), p(self, x, y + h - r + k), p(self, x, y + h - r));
        let _ = writeln!(s, "{} l", p(self, x, y + r));
        let _ = writeln!(s, "{} {} {} c h", p(self, x, y + r - k), p(self, x + r - k, y), p(self, x + r, y));
        self.out.push_str(&s);
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32) {
        let k = 0.552_284_8 * r;
        let cy = self.y(cy);
        let p = |x: f32, y: f32| format!("{} {}", n(x), n(y));
        let _ = writeln!(self.out, "{} m", p(cx + r, cy));
        let _ = writeln!(self.out, "{} {} {} c", p(cx + r, cy + k), p(cx + k, cy + r), p(cx, cy + r));
        let _ = writeln!(self.out, "{} {} {} c", p(cx - k, cy + r), p(cx - r, cy + k), p(cx - r, cy));
        let _ = writeln!(self.out, "{} {} {} c", p(cx - r, cy - k), p(cx - k, cy - r), p(cx, cy - r));
        let _ = writeln!(self.out, "{} {} {} c h", p(cx + k, cy - r), p(cx + r, cy - k), p(cx + r, cy));
    }

    fn paint(&mut self, fill: Option<Color>, stroke: Option<(Color, f32)>) {
        if let Some(c) = fill {
            let _ = writeln!(self.out, "{} rg", rgb(c));
        }
        if let Some((c, w)) = stroke {
            let _ = writeln!(self.out, "{} RG {} w", rgb(c), n(w));
        }
        let op = match (fill.is_some(), stroke.is_some()) {
            (true, true) => "B",
            (true, false) => "f",
            (false, true) => "S",
            (false, false) => "n",
        };
        self.out.push_str(op);
        self.out.push('\n');
    }

    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, c: Color, w: f32, dash: bool) {
        if dash {
            self.out.push_str("[4 3] 0 d\n");
        }
        let _ = writeln!(self.out, "{} RG {} w 1 J {} {} m {} {} l S", rgb(c), n(w), n(x1), n(self.y(y1)), n(x2), n(self.y(y2)));
        if dash {
            self.out.push_str("[] 0 d\n");
        }
    }

    fn text(&mut self, x: f32, y: f32, size: f32, kind: FontKind, c: Color, s: &str) {
        let f = font(kind);
        let used = self.glyphs.entry(kind).or_default();
        let mut hex = String::new();
        for ch in s.chars() {
            let gid = f.glyph_id(ch).0;
            used.entry(gid).or_insert(ch);
            let _ = write!(hex, "{gid:04X}");
        }
        let _ = writeln!(self.out, "BT {} rg /F{} {} Tf 1 0 0 1 {} {} Tm <{}> Tj ET", rgb(c), kind.index(), n(size), n(x), n(self.y(y)), hex);
    }
}

fn page_content(p: &Page, glyphs: &mut BTreeMap<FontKind, BTreeMap<u16, char>>) -> String {
    let mut c = Content { h: p.h, out: String::new(), glyphs };
    for op in &p.ops {
        match op {
            Op::Rect { x, y, w, h, fill, stroke, radius } => {
                c.rounded(*x, *y, *w, *h, *radius);
                c.paint(*fill, *stroke);
            }
            Op::Circle { cx, cy, r, fill, stroke } => {
                c.circle(*cx, *cy, *r);
                c.paint(*fill, *stroke);
            }
            Op::Line { x1, y1, x2, y2, color, width, dash } => c.line(*x1, *y1, *x2, *y2, *color, *width, *dash),
            Op::Text { x, y, size, font: kind, color, text, underline, strike } => {
                c.text(*x, *y, *size, *kind, *color, text);
                if *underline || *strike {
                    let tw = super::layout::text_width(*kind, *size, text);
                    let ly = if *underline { y + size * 0.15 } else { y - size * 0.3 };
                    c.line(*x, ly, x + tw, ly, *color, (size * 0.07).max(0.5), false);
                }
            }
        }
    }
    c.out
}

fn to_unicode(glyphs: &BTreeMap<u16, char>) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(&u16, &char)> = glyphs.iter().collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(s, "{} beginbfchar", chunk.len());
        for (g, ch) in chunk {
            let mut u = String::new();
            for unit in ch.encode_utf16(&mut [0u16; 2]) {
                let _ = write!(u, "{unit:04X}");
            }
            let _ = writeln!(s, "<{g:04X}> <{u}>");
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

/// Writes the pages as a PDF file.
pub fn write(pages: &[Page], title: &str) -> Vec<u8> {
    let mut glyphs: BTreeMap<FontKind, BTreeMap<u16, char>> = BTreeMap::new();
    let contents: Vec<String> = pages.iter().map(|p| page_content(p, &mut glyphs)).collect();

    // object numbers: 1 catalog, 2 pages, 3 info, then 5 per font, then 2 per page
    let font_kinds: Vec<FontKind> = glyphs.keys().copied().collect();
    let font_base = 4;
    let page_base = font_base + 5 * font_kinds.len();
    let total = page_base + 2 * pages.len() - 1;
    let mut objs: Vec<Vec<u8>> = vec![Vec::new(); total];
    let set = |objs: &mut Vec<Vec<u8>>, num: usize, data: Vec<u8>| objs[num - 1] = data;
    let stream = |dict: &str, data: &[u8]| -> Vec<u8> {
        let mut v = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        v.extend_from_slice(data);
        v.extend_from_slice(b"\nendstream");
        v
    };

    set(&mut objs, 1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", page_base + 2 * i)).collect();
    set(&mut objs, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).into_bytes());
    set(&mut objs, 3, format!("<< /Title {} /Producer (Inkpad {}) >>", text_string(title), env!("CARGO_PKG_VERSION")).into_bytes());

    let mut font_res = String::new();
    for (i, kind) in font_kinds.iter().enumerate() {
        let base = font_base + 5 * i;
        let (type0, cid, desc, file, tounicode) = (base, base + 1, base + 2, base + 3, base + 4);
        let f = font(*kind);
        let upem = f.units_per_em().unwrap_or(1000.0);
        let k = 1000.0 / upem;
        let used = &glyphs[kind];
        let widths: String = used.keys().map(|g| format!("{g} [{}]", (f.h_advance_unscaled(ab_glyph::GlyphId(*g)) * k).round())).collect::<Vec<_>>().join(" ");
        let name = kind.name();
        let _ = write!(font_res, "/F{} {} 0 R ", kind.index(), type0);
        set(&mut objs, type0, format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {tounicode} 0 R >>").into_bytes());
        set(
            &mut objs,
            cid,
            format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {desc} 0 R /DW 600 /W [{widths}] /CIDToGIDMap /Identity >>").into_bytes(),
        );
        let mono = matches!(kind, FontKind::Mono | FontKind::MonoBold);
        let italic = *kind == FontKind::Italic;
        let flags = 32 | if mono { 1 } else { 0 } | if italic { 64 } else { 0 };
        set(
            &mut objs,
            desc,
            format!(
                "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [-1000 -400 2000 1200] /ItalicAngle {} /Ascent {} /Descent {} /CapHeight 700 /StemV 80 /FontFile2 {file} 0 R >>",
                if italic { -10 } else { 0 },
                (f.ascent_unscaled() * k).round(),
                (f.descent_unscaled() * k).round()
            )
            .into_bytes(),
        );
        let data = kind.data();
        set(&mut objs, file, stream(&format!("/Filter /FlateDecode /Length1 {}", data.len()), &deflate(data)));
        set(&mut objs, tounicode, stream("", to_unicode(used).as_bytes()));
    }

    for (i, (p, c)) in pages.iter().zip(&contents).enumerate() {
        let (page, content) = (page_base + 2 * i, page_base + 2 * i + 1);
        set(
            &mut objs,
            page,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << {font_res}>> >> /Contents {content} 0 R >>", n(p.w), n(p.h)).into_bytes(),
        );
        set(&mut objs, content, stream("/Filter /FlateDecode", &deflate(c.as_bytes())));
    }

    let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for o in offsets {
        let _ = writeln!(x, "{o:010} 00000 n ");
    }
    let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1);
    out.extend_from_slice(x.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::layout::{layout, Opts};

    #[test]
    fn writes_a_valid_looking_pdf() {
        let md = "# Report\n\nSome **bold** text, café ✓\n\n```network\ndevice R1 router 0 0\n```\n";
        let pages = layout(&crate::export::parse(md), Opts::a4());
        let pdf = write(&pages, "Report — café");
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.7"));
        assert!(s.trim_end().ends_with("%%EOF"));
        assert!(s.contains("/Type /Catalog") && s.contains("/FontFile2") && s.contains("/ToUnicode"));
        // every xref offset points at the start of its object (checked on the raw bytes)
        let sx = pdf.windows(10).rposition(|w| w == b"startxref\n").unwrap();
        let xref_at: usize = String::from_utf8_lossy(&pdf[sx + 10..]).lines().next().unwrap().parse().unwrap();
        let table = String::from_utf8_lossy(&pdf[xref_at..]).to_string();
        let mut count = 0;
        for (i, line) in table.lines().skip(3).take_while(|l| l.ends_with(" n ")).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
            count += 1;
        }
        assert!(count > 8);
    }
}
