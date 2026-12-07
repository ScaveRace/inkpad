//! Exporting notes: PDF (also used for printing), Word (.docx) and PNG
//! images for the clipboard.
//!
//! A note is parsed into simple blocks (`parse`), laid out into pages of
//! drawing operations (`layout`), and those are written as PDF (`pdf`) or
//! drawn into an image (`raster`). Word gets the blocks directly (`docx`),
//! with diagrams as images. Diagrams become drawing operations in `diagram`.

pub mod diagram;
pub mod docx;
pub mod layout;
pub mod pdf;
pub mod raster;

use crate::diagram::Kind;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(String),
    Check(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    /// an empty line in the note
    Blank,
    Item { indent: usize, marker: Marker, spans: Vec<Span> },
    Quote(Vec<Span>),
    Code { lang: String, text: String },
    Diagram { kind: Kind, body: String },
    Rule,
}

/// Turns a note into blocks. Every line of text stays its own line, like in the editor.
pub fn parse(md: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut lines = md.lines().peekable();
    while let Some(line) = lines.next() {
        let t = line.trim_start();
        if let Some(fence) = t.strip_prefix("```") {
            let lang = fence.trim().to_string();
            let mut body = String::new();
            for l in lines.by_ref() {
                if l.trim_start().starts_with("```") {
                    break;
                }
                body.push_str(l);
                body.push('\n');
            }
            match Kind::from_fence(&lang) {
                Some(kind) => out.push(Block::Diagram { kind, body }),
                None => out.push(Block::Code { lang, text: body.trim_end_matches('\n').to_string() }),
            }
            continue;
        }
        if t.is_empty() {
            if !matches!(out.last(), Some(Block::Blank) | None) {
                out.push(Block::Blank);
            }
            continue;
        }
        let hashes = t.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(Block::Heading(hashes.min(3) as u8, inline(t[hashes..].trim())));
            continue;
        }
        let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() >= 3 && (compact.chars().all(|c| c == '-') || compact.chars().all(|c| c == '*') || compact.chars().all(|c| c == '_')) {
            out.push(Block::Rule);
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            out.push(Block::Quote(inline(q.trim_start())));
            continue;
        }
        let indent = (line.len() - t.len()) / 2;
        if let Some((marker, rest)) = list_marker(t) {
            out.push(Block::Item { indent, marker, spans: inline(rest) });
            continue;
        }
        out.push(Block::Para(inline(line.trim_end())));
    }
    while matches!(out.last(), Some(Block::Blank)) {
        out.pop();
    }
    out
}

fn list_marker(t: &str) -> Option<(Marker, &str)> {
    for b in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(b) {
            for (box_, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if let Some(r) = rest.strip_prefix(box_) {
                    return Some((Marker::Check(done), r));
                }
            }
            return Some((Marker::Bullet, rest));
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 6 {
        let rest = &t[digits..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return Some((Marker::Number(format!("{}.", &t[..digits])), &rest[2..]));
        }
    }
    None
}

/// Inline Markdown: **bold**, *italic*, _italic_, ~~strike~~, `code`,
/// [text](url) and [[note link|label]]. The markers are dropped.
pub fn inline(s: &str) -> Vec<Span> {
    let mut out = Vec::new();
    inline_into(s, Style::default(), &mut out);
    // merge neighbours with the same style
    let mut merged: Vec<Span> = Vec::new();
    for sp in out {
        match merged.last_mut() {
            Some(last) if last.style == sp.style => last.text.push_str(&sp.text),
            _ => merged.push(sp),
        }
    }
    merged
}

fn inline_into(s: &str, style: Style, out: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut i = 0;
    let flush = |plain: &mut String, out: &mut Vec<Span>| {
        if !plain.is_empty() {
            out.push(Span { text: std::mem::take(plain), style });
        }
    };
    while i < s.len() {
        let rest = &s[i..];
        // (marker length, inner text, style change)
        let mut found: Option<(usize, &str, usize, Style)> = None;
        if let Some(r) = rest.strip_prefix("**") {
            if let Some(k) = r.find("**").filter(|&k| k > 0) {
                found = Some((2, &r[..k], 2, Style { bold: true, ..style }));
            }
        } else if let Some(r) = rest.strip_prefix("~~") {
            if let Some(k) = r.find("~~").filter(|&k| k > 0) {
                found = Some((2, &r[..k], 2, Style { strike: true, ..style }));
            }
        } else if let Some(r) = rest.strip_prefix('`') {
            if let Some(k) = r.find('`').filter(|&k| k > 0) {
                flush(&mut plain, out);
                out.push(Span { text: r[..k].to_string(), style: Style { code: true, ..style } });
                i += k + 2;
                continue;
            }
        } else if let Some(r) = rest.strip_prefix("[[") {
            if let Some(k) = r.find("]]").filter(|&k| k > 0) {
                let inner = &r[..k];
                let label = inner.split_once('|').map(|(_, l)| l).unwrap_or(inner).trim();
                flush(&mut plain, out);
                out.push(Span { text: label.to_string(), style: Style { link: true, ..style } });
                i += k + 4;
                continue;
            }
        } else if rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if let Some(paren) = rest[close..].find(')') {
                    flush(&mut plain, out);
                    inline_into(&rest[1..close], Style { link: true, ..style }, out);
                    i += close + paren + 1;
                    continue;
                }
            }
        } else if rest.starts_with('*') || rest.starts_with('_') {
            let c = &rest[..1];
            let next = rest[1..].chars().next().unwrap_or(' ');
            let word_start = i == 0 || !s[..i].ends_with(|ch: char| ch.is_alphanumeric());
            if next != ' ' && word_start {
                if let Some(k) = rest[1..].find(c).filter(|&k| k > 0 && !rest[1..1 + k].ends_with(' ')) {
                    found = Some((1, &rest[1..1 + k], 1, Style { italic: true, ..style }));
                }
            }
        }
        if let Some((open, inner, close, st)) = found {
            flush(&mut plain, out);
            inline_into(inner, st, out);
            i += open + inner.len() + close;
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut plain, out);
}

/// Plain text of spans (for tests).
#[cfg(test)]
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// A file name for an export, from the note title.
pub fn file_name(title: &str, ext: &str) -> String {
    let clean: String = title.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '-' }).collect();
    let clean = clean.trim().trim_start_matches('.');
    let clean = if clean.is_empty() { "note" } else { clean };
    format!("{clean}.{ext}")
}

/// A path in `dir` for `name` that doesn't overwrite an existing file.
pub fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..1000).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !p.exists()).unwrap_or(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks() {
        let md = "# Title\n\nSome **bold** and [[Plan|the plan]].\n- [x] done\n  - sub\n3. third\n> quote\n---\n```python\nprint(1)\n```\n```network\ndevice R1 router 0 0\n```\n\n";
        let b = parse(md);
        assert_eq!(b[0], Block::Heading(1, vec![Span { text: "Title".into(), style: Style::default() }]));
        assert_eq!(b[1], Block::Blank);
        assert!(matches!(&b[2], Block::Para(s) if plain(s) == "Some bold and the plan."));
        assert!(matches!(&b[3], Block::Item { indent: 0, marker: Marker::Check(true), .. }));
        assert!(matches!(&b[4], Block::Item { indent: 1, marker: Marker::Bullet, .. }));
        assert!(matches!(&b[5], Block::Item { marker: Marker::Number(n), .. } if n == "3."));
        assert!(matches!(&b[6], Block::Quote(_)));
        assert_eq!(b[7], Block::Rule);
        assert_eq!(b[8], Block::Code { lang: "python".into(), text: "print(1)".into() });
        assert!(matches!(&b[9], Block::Diagram { kind: Kind::Network, .. }));
        assert_eq!(b.len(), 10);
    }

    #[test]
    fn inline_styles() {
        let s = inline("a **b _c_** `d` ~~e~~ [f](http://x) snake_case_name");
        let styled: Vec<(&str, Style)> = s.iter().map(|s| (s.text.as_str(), s.style)).collect();
        assert_eq!(styled[0], ("a ", Style::default()));
        assert_eq!(styled[1], ("b ", Style { bold: true, ..Default::default() }));
        assert_eq!(styled[2], ("c", Style { bold: true, italic: true, ..Default::default() }));
        assert!(styled.contains(&("d", Style { code: true, ..Default::default() })));
        assert!(styled.contains(&("e", Style { strike: true, ..Default::default() })));
        assert!(styled.contains(&("f", Style { link: true, ..Default::default() })));
        assert!(plain(&s).ends_with("snake_case_name"));
    }

    #[test]
    fn names() {
        assert_eq!(file_name("My/Note: v2", "pdf"), "My-Note- v2.pdf");
        assert_eq!(file_name("..", "pdf"), "note.pdf");
    }
}

/// Writes sample.pdf, sample.docx and sample.png to $INKPAD_SAMPLES for a look by eye:
/// INKPAD_SAMPLES=/tmp/x cargo test write_samples -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn write_samples() {
    let dir = std::path::PathBuf::from(std::env::var("INKPAD_SAMPLES").expect("set INKPAD_SAMPLES"));
    let md = format!(
        "# Home network\n\nNotes about the **home lab**, see [[Plan|the plan]] and `192.168.1.0/24`.\n\n## Devices\n\n- Router in the hallway\n- Switch under the desk\n  - two PCs\n- [x] NAS set up\n- [ ] Printer\n1. first\n2. second\n\n> Keep the Wi-Fi password in the password manager.\n\n```network\n{}\n```\n\n## Database\n\n```db\n{}\n```\n\n```python\nfor i in range(3):\n    print(\"hello\", i)\n```\n\n---\n\nThe end, with ~~old~~ new text and *italics*.\n",
        crate::diagram::network::TEMPLATE,
        crate::diagram::db::TEMPLATE
    );
    let blocks = parse(&md);
    let pages = layout::layout(&blocks, layout::Opts::a4());
    std::fs::write(dir.join("sample.pdf"), pdf::write(&pages, "Home network")).unwrap();
    std::fs::write(dir.join("sample.docx"), docx::write(&blocks, "Home network")).unwrap();
    let img = layout::layout(&blocks, layout::Opts::image());
    std::fs::write(dir.join("sample.png"), raster::png(&img[0], 2.0)).unwrap();
}
