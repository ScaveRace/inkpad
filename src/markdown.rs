//! Turns Markdown source into a styled `LayoutJob` for the editor.
//! The text itself is never changed: every character stays in place so
//! the cursor still works. Markers like `**` are drawn dim, and their
//! content gets the real style. Code fences get Dracula colours.

use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};
use egui::{Color32, FontFamily, FontId, Stroke};
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy)]
pub struct Palette {
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub inline_code_bg: Color32,
    pub quote: Color32,
}

pub mod dracula {
    use egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(0x28, 0x2a, 0x36);
    pub const BG_DARK: Color32 = Color32::from_rgb(0x21, 0x22, 0x2c);
    pub const FG: Color32 = Color32::from_rgb(0xf8, 0xf8, 0xf2);
    pub const COMMENT: Color32 = Color32::from_rgb(0x62, 0x72, 0xa4);
    pub const CYAN: Color32 = Color32::from_rgb(0x8b, 0xe9, 0xfd);
    pub const GREEN: Color32 = Color32::from_rgb(0x50, 0xfa, 0x7b);
    pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0xb8, 0x6c);
    pub const PINK: Color32 = Color32::from_rgb(0xff, 0x79, 0xc6);
    pub const PURPLE: Color32 = Color32::from_rgb(0xbd, 0x93, 0xf9);
    pub const YELLOW: Color32 = Color32::from_rgb(0xf1, 0xfa, 0x8c);
    pub const FENCE: Color32 = Color32::from_rgb(0xa4, 0xab, 0xcc);
}

pub const BODY: f32 = 16.0;
pub const MONO: f32 = 14.0;

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

struct Builder<'a> {
    job: LayoutJob,
    src: &'a str,
}

impl<'a> Builder<'a> {
    fn push(&mut self, start: usize, end: usize, fmt: TextFormat) {
        if end > start {
            self.job.sections.push(LayoutSection {
                leading_space: 0.0,
                byte_range: ByteIndex(start)..ByteIndex(end),
                format: fmt,
            });
        }
    }
}

fn fmt(family_: FontFamily, size: f32, color: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::new(size, family_),
        color,
        ..Default::default()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Heading(u8),
    Quote,
    Done,
}

/// How diagram blocks are laid out. By default every closed diagram block
/// is shown inline: its opening fence row is made tall (the editor is drawn
/// there) and the rest of the block is hidden. Blocks listed in `source`
/// are shown as normal code blocks instead.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutOpts {
    pub source: BTreeSet<usize>,
    pub diagram_height: f32,
}

pub const DIAGRAM_HEIGHT: f32 = 460.0;

impl Default for LayoutOpts {
    fn default() -> Self {
        Self { source: BTreeSet::new(), diagram_height: DIAGRAM_HEIGHT }
    }
}

/// A fenced block whose language is a diagram kind.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagBlock {
    /// 1-based block number, same numbering as `code_lines`
    pub n: usize,
    pub kind: crate::diagram::Kind,
    /// false when the closing fence is missing
    pub closed: bool,
    /// char range of the opening fence line (with its newline)
    pub open_chars: Range<usize>,
    /// byte range between the opening fence line and the closing fence
    pub body: Range<usize>,
}

impl DiagBlock {
    /// Shown as the interactive editor (closed and not switched to source).
    pub fn inline(&self, source: &BTreeSet<usize>) -> bool {
        self.closed && !source.contains(&self.n)
    }
}

/// Every diagram block in the text, in order.
pub fn diagram_blocks(src: &str) -> Vec<DiagBlock> {
    let mut out: Vec<DiagBlock> = Vec::new();
    let mut open: Option<DiagBlock> = None;
    let mut in_code = false;
    let mut block = 0;
    let (mut byte, mut ch) = (0, 0);
    for line in src.split_inclusive('\n') {
        let (n_bytes, n_chars) = (line.len(), line.chars().count());
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if !in_code {
                in_code = true;
                block += 1;
                let lang = trimmed.trim_start_matches('`').trim();
                if let Some(kind) = crate::diagram::Kind::from_fence(lang) {
                    open = Some(DiagBlock { n: block, kind, closed: false, open_chars: ch..ch + n_chars, body: byte + n_bytes..src.len() });
                }
            } else {
                in_code = false;
                if let Some(mut d) = open.take() {
                    d.closed = true;
                    d.body.end = byte;
                    out.push(d);
                }
            }
        }
        byte += n_bytes;
        ch += n_chars;
    }
    out.extend(open);
    out
}

/// Replace the body of diagram block `n` (the text between its fences).
/// The new body gets a trailing newline when it is not empty. Returns false
/// when the block does not exist or has no closing fence.
pub fn replace_block_body(text: &mut String, n: usize, new_body: &str) -> bool {
    let Some(b) = diagram_blocks(text).into_iter().find(|b| b.n == n && b.closed) else { return false };
    let mut body = new_body.to_string();
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    text.replace_range(b.body, &body);
    true
}

pub fn layout(src: &str, p: &Palette, wrap_width: f32, opts: &LayoutOpts) -> LayoutJob {
    let mut b = Builder { job: LayoutJob::default(), src };
    b.job.text = src.to_string();
    b.job.wrap.max_width = wrap_width;

    let diagrams = diagram_blocks(src);
    let mut in_code = false;
    let mut hidden = false;
    let mut block = 0;
    let mut lang = String::new();
    let mut pos = 0;
    for line in src.split_inclusive('\n') {
        let start = pos;
        let end = pos + line.len();
        pos = end;
        let body = line.trim_end_matches(['\n', '\r']);
        let body_end = start + body.len();

        if body.trim_start().starts_with("```") {
            if hidden {
                // closing fence of an inline diagram
                b.push(start, end, invisible());
                hidden = false;
                in_code = false;
                continue;
            }
            let mut f = fmt(FontFamily::Monospace, MONO - 1.0, dracula::FENCE);
            f.line_height = Some(26.0);
            if in_code {
                in_code = false;
            } else {
                in_code = true;
                block += 1;
                lang = body.trim_start().trim_start_matches('`').trim().to_lowercase();
                if diagrams.iter().any(|d| d.n == block && d.inline(&opts.source)) {
                    // the editor is drawn over this tall row
                    f.color = Color32::TRANSPARENT;
                    f.line_height = Some(opts.diagram_height);
                    hidden = true;
                }
            }
            b.push(start, end, f);
            continue;
        }

        if hidden {
            b.push(start, end, invisible());
            continue;
        }

        if in_code {
            code_line(&mut b, start, body_end, &lang);
            let mut nl = fmt(FontFamily::Monospace, MONO, dracula::FG);
            nl.line_height = Some(22.0);
            b.push(body_end, end, nl);
            continue;
        }

        block_line(&mut b, start, body_end, end, p);
    }
    b.job
}

/// Text that is still in the job but takes no room and draws nothing.
fn invisible() -> TextFormat {
    let mut f = fmt(FontFamily::Monospace, 1.0, Color32::TRANSPARENT);
    f.line_height = Some(0.5);
    f
}

fn block_line(b: &mut Builder, start: usize, body_end: usize, end: usize, p: &Palette) {
    let body = &b.src[start..body_end];
    let indent = body.len() - body.trim_start().len();
    let t = body.trim_start();
    let mut i = start;

    let (kind, marker_len) = if let Some(n) = heading_level(t) {
        (Kind::Heading(n), n as usize + 1)
    } else if t.starts_with("> ") || t == ">" {
        (Kind::Quote, 1.min(t.len()) + if t.len() > 1 { 1 } else { 0 })
    } else if t.starts_with("- [x] ") || t.starts_with("- [X] ") {
        (Kind::Done, 6)
    } else if t.starts_with("- [ ] ") {
        (Kind::Normal, 6)
    } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        (Kind::Normal, 2)
    } else if let Some(n) = ordered_marker(t) {
        (Kind::Normal, n)
    } else if t == "---" || t == "***" {
        b.push(start, end, fmt(FontFamily::Monospace, BODY, p.faint));
        return;
    } else {
        (Kind::Normal, 0)
    };

    let base = base_format(kind, p);
    if indent > 0 {
        b.push(i, i + indent, base.clone());
        i += indent;
    }
    if marker_len > 0 {
        let mut m = base.clone();
        m.color = match kind {
            Kind::Heading(_) => p.faint,
            _ => p.muted,
        };
        if let Kind::Heading(_) = kind {
            m.font_id.family = FontFamily::Proportional;
        }
        b.push(i, i + marker_len, m);
        i += marker_len;
    }
    inline(b, i, body_end, &base, p, kind);
    let mut nl = base;
    nl.strikethrough = Stroke::NONE;
    b.push(body_end, end, nl);
}

fn heading_level(t: &str) -> Option<u8> {
    let n = t.bytes().take_while(|&c| c == b'#').count();
    if (1..=3).contains(&n) && t.as_bytes().get(n) == Some(&b' ') {
        Some(n as u8)
    } else {
        None
    }
}

fn ordered_marker(t: &str) -> Option<usize> {
    let d = t.bytes().take_while(|c| c.is_ascii_digit()).count();
    if d > 0 && d < 4 && t[d..].starts_with(". ") {
        Some(d + 2)
    } else {
        None
    }
}

fn base_format(kind: Kind, p: &Palette) -> TextFormat {
    match kind {
        Kind::Heading(1) => {
            let mut f = fmt(family("bold"), 30.0, p.text);
            f.line_height = Some(44.0);
            f
        }
        Kind::Heading(2) => {
            let mut f = fmt(family("bold"), 23.0, p.text);
            f.line_height = Some(36.0);
            f
        }
        Kind::Heading(_) => {
            let mut f = fmt(family("semibold"), 19.0, p.text);
            f.line_height = Some(30.0);
            f
        }
        Kind::Quote => {
            let mut f = fmt(family("italic"), BODY, p.quote);
            f.line_height = Some(26.0);
            f
        }
        Kind::Done => {
            let mut f = fmt(FontFamily::Proportional, BODY, p.muted);
            f.strikethrough = Stroke::new(1.0, p.muted);
            f.line_height = Some(26.0);
            f
        }
        Kind::Normal => {
            let mut f = fmt(FontFamily::Proportional, BODY, p.text);
            f.line_height = Some(26.0);
            f
        }
    }
}

/// Inline styles: **bold**, *italic*, _italic_, ~~strike~~, `code`, [link](url), [[note link]]
fn inline(b: &mut Builder, from: usize, to: usize, base: &TextFormat, p: &Palette, kind: Kind) {
    let s = b.src;
    let mut i = from;
    let mut plain_start = from;
    let heading = matches!(kind, Kind::Heading(_));

    let marker = |base: &TextFormat| {
        let mut m = base.clone();
        m.color = p.faint;
        m
    };

    while i < to {
        let rest = &s[i..to];
        let mut matched: Option<(usize, usize, usize, TextFormat)> = None; // (open_len, inner_end, close_len, fmt)

        if rest.starts_with("**") {
            if let Some(k) = rest[2..].find("**") {
                if k > 0 {
                    let mut f = base.clone();
                    if !heading {
                        f.font_id.family = family("bold");
                    }
                    matched = Some((2, i + 2 + k, 2, f));
                }
            }
        } else if rest.starts_with("~~") {
            if let Some(k) = rest[2..].find("~~") {
                if k > 0 {
                    let mut f = base.clone();
                    f.strikethrough = Stroke::new(1.0, f.color);
                    matched = Some((2, i + 2 + k, 2, f));
                }
            }
        } else if rest.starts_with('`') {
            if let Some(k) = rest[1..].find('`') {
                if k > 0 {
                    let mut f = fmt(FontFamily::Monospace, MONO, p.text);
                    f.background = p.inline_code_bg;
                    f.line_height = base.line_height;
                    matched = Some((1, i + 1 + k, 1, f));
                }
            }
        } else if (rest.starts_with('*') || rest.starts_with('_')) && rest.len() > 2 {
            let c = &rest[..1];
            let next = rest[1..].chars().next().unwrap_or(' ');
            let word_start = i == from || !s[..i].ends_with(|ch: char| ch.is_alphanumeric());
            if next != ' ' && word_start {
                if let Some(k) = rest[1..].find(c) {
                    if k > 0 && !rest[1..1 + k].ends_with(' ') {
                        let mut f = base.clone();
                        if !heading {
                            f.font_id.family = family("italic");
                        }
                        matched = Some((1, i + 1 + k, 1, f));
                    }
                }
            }
        } else if rest.starts_with("[[") {
            // note link: [[Title]] or [[Title|shown text]]
            if let Some(k) = rest[2..].find("]]") {
                let inner = &rest[2..2 + k];
                if !inner.trim().is_empty() && !inner.contains('[') {
                    b.push(plain_start, i, base.clone());
                    b.push(i, i + 2, marker(base));
                    let mut f = base.clone();
                    f.underline = Stroke::new(1.0, p.muted);
                    if !heading {
                        f.font_id.family = family("semibold");
                    }
                    b.push(i + 2, i + 2 + k, f);
                    b.push(i + 2 + k, i + 4 + k, marker(base));
                    i += 4 + k;
                    plain_start = i;
                    continue;
                }
            }
        } else if rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if let Some(paren) = rest[close..].find(')') {
                    let text_end = i + close;
                    let url_end = i + close + paren;
                    b.push(plain_start, i, base.clone());
                    b.push(i, i + 1, marker(base));
                    let mut f = base.clone();
                    f.underline = Stroke::new(1.0, p.text);
                    b.push(i + 1, text_end, f);
                    b.push(text_end, url_end + 1, marker(base));
                    i = url_end + 1;
                    plain_start = i;
                    continue;
                }
            }
        }

        if let Some((open, inner_end, close, f)) = matched {
            b.push(plain_start, i, base.clone());
            b.push(i, i + open, marker(base));
            b.push(i + open, inner_end, f);
            b.push(inner_end, inner_end + close, marker(base));
            i = inner_end + close;
            plain_start = i;
            continue;
        }
        i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    b.push(plain_start, to, base.clone());
}

/// Char ranges of every line inside a fenced code block, with the block
/// number and whether the line is a fence. Used to paint full-width
/// Dracula backgrounds behind code blocks.
pub fn code_lines(src: &str) -> Vec<(usize, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut block = 0;
    let mut ch = 0;
    for line in src.split_inclusive('\n') {
        let n = line.chars().count();
        let is_fence = line.trim_start().starts_with("```");
        if is_fence && !in_code {
            in_code = true;
            block += 1;
            out.push((ch, ch + n, block, true));
        } else if is_fence {
            out.push((ch, ch + n, block, true));
            in_code = false;
        } else if in_code {
            out.push((ch, ch + n, block, false));
        }
        ch += n;
    }
    out
}

/// Language and contents of code block number `n` (1-based, as in `code_lines`).
pub fn code_block(src: &str, n: usize) -> Option<(String, String)> {
    let mut block = 0;
    let mut in_code = false;
    let mut lang = String::new();
    let mut body: Vec<&str> = Vec::new();
    for line in src.lines() {
        let fence = line.trim_start().starts_with("```");
        if fence && !in_code {
            in_code = true;
            block += 1;
            lang = line.trim_start().trim_start_matches('`').trim().to_string();
            body.clear();
        } else if fence {
            in_code = false;
            if block == n {
                return Some((lang, body.join("\n")));
            }
        } else if in_code {
            body.push(line);
        }
    }
    if in_code && block == n { Some((lang, body.join("\n"))) } else { None }
}

// ---------- code highlighting

fn keywords(lang: &str) -> (&'static [&'static str], &'static [&'static str], &'static str) {
    // (keywords, types, line comment)
    match lang {
        "c" | "h" | "cpp" | "c++" => (
            &["if", "else", "while", "for", "do", "switch", "case", "break", "continue", "return", "goto", "sizeof", "typedef", "struct", "union", "enum", "static", "const", "extern", "volatile", "default", "NULL", "true", "false"],
            &["int", "char", "void", "long", "short", "float", "double", "unsigned", "signed", "size_t", "FILE", "DIR", "bool", "uint8_t", "uint32_t", "int32_t"],
            "//",
        ),
        "rust" | "rs" => (
            &["fn", "let", "mut", "if", "else", "match", "while", "loop", "for", "in", "return", "break", "continue", "struct", "enum", "impl", "trait", "pub", "use", "mod", "crate", "self", "Self", "as", "ref", "move", "async", "await", "where", "const", "static", "unsafe", "true", "false", "Some", "None", "Ok", "Err"],
            &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize", "isize", "f32", "f64", "bool", "char", "str", "String", "Vec", "Option", "Result", "Box"],
            "//",
        ),
        "python" | "py" => (
            &["def", "class", "if", "elif", "else", "while", "for", "in", "return", "import", "from", "as", "try", "except", "finally", "with", "lambda", "pass", "break", "continue", "and", "or", "not", "is", "None", "True", "False", "yield", "raise"],
            &["int", "str", "float", "list", "dict", "set", "tuple", "bool", "self"],
            "#",
        ),
        "bash" | "sh" | "shell" | "zsh" => (
            &["if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function", "in", "return", "export", "local", "sudo"],
            &["echo", "cd", "ls", "cat", "grep", "chmod", "mkdir", "rm", "cp", "mv", "git", "gcc", "make", "cargo", "nmap", "ssh"],
            "#",
        ),
        "js" | "javascript" | "ts" | "typescript" => (
            &["function", "const", "let", "var", "if", "else", "for", "while", "return", "class", "new", "import", "export", "from", "async", "await", "try", "catch", "throw", "true", "false", "null", "undefined", "this"],
            &["string", "number", "boolean", "any", "void"],
            "//",
        ),
        _ => (&[], &[], ""),
    }
}

fn code_line(b: &mut Builder, start: usize, end: usize, lang: &str) {
    let s = b.src;
    let (kw, ty, comment) = keywords(lang);
    let make = |color: Color32| {
        let mut f = fmt(FontFamily::Monospace, MONO, color);
        f.line_height = Some(22.0);
        f
    };
    let line = &s[start..end];
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') && matches!(lang, "c" | "h" | "cpp" | "c++") {
        let d = start + (line.len() - trimmed.len());
        b.push(start, d, make(dracula::FG));
        let word_end = d + 1 + trimmed[1..].find(|c: char| !c.is_alphanumeric()).unwrap_or(trimmed.len() - 1);
        b.push(d, word_end, make(dracula::PINK));
        b.push(word_end, end, make(dracula::YELLOW));
        return;
    }
    let mut i = start;
    let mut plain = start;
    while i < end {
        let rest = &s[i..end];
        let c = rest.chars().next().unwrap();
        if !comment.is_empty() && rest.starts_with(comment) {
            b.push(plain, i, make(dracula::FG));
            b.push(i, end, make(dracula::COMMENT));
            return;
        }
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            let bytes = s.as_bytes();
            while j < end && bytes[j] as char != c {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let j = (j + 1).min(end);
            let j = (j..=end).find(|&k| s.is_char_boundary(k)).unwrap_or(end);
            b.push(plain, i, make(dracula::FG));
            b.push(i, j, make(dracula::YELLOW));
            i = j;
            plain = i;
            continue;
        }
        if c.is_ascii_digit() && (i == start || !s[..i].ends_with(|x: char| x.is_alphanumeric() || x == '_')) {
            let len = rest.find(|x: char| !(x.is_ascii_alphanumeric() || x == '.' || x == '_')).unwrap_or(rest.len());
            b.push(plain, i, make(dracula::FG));
            b.push(i, i + len, make(dracula::PURPLE));
            i += len;
            plain = i;
            continue;
        }
        if c.is_alphabetic() || c == '_' || (c == '$' && matches!(lang, "bash" | "sh" | "shell" | "zsh")) {
            let len = c.len_utf8() + rest[c.len_utf8()..].find(|x: char| !(x.is_alphanumeric() || x == '_')).unwrap_or(rest.len() - c.len_utf8());
            let word = &rest[..len];
            let after = rest[len..].trim_start();
            let color = if c == '$' {
                Some(dracula::ORANGE)
            } else if kw.contains(&word) {
                Some(dracula::PINK)
            } else if ty.contains(&word) {
                Some(dracula::CYAN)
            } else if after.starts_with('(') {
                Some(dracula::GREEN)
            } else {
                None
            };
            if let Some(col) = color {
                b.push(plain, i, make(dracula::FG));
                let mut f = make(col);
                if ty.contains(&word) {
                    f.italics = true;
                }
                b.push(i, i + len, f);
                plain = i + len;
            }
            i += len;
            continue;
        }
        i += c.len_utf8();
    }
    b.push(plain, end, make(dracula::FG));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pal() -> Palette {
        Palette { text: Color32::WHITE, muted: Color32::GRAY, faint: Color32::DARK_GRAY, inline_code_bg: Color32::BLACK, quote: Color32::GRAY }
    }

    fn covers_exactly(src: &str) {
        let job = layout(src, &pal(), 500.0, &LayoutOpts::default());
        let mut at = 0;
        for s in &job.sections {
            assert_eq!(s.byte_range.start.0, at, "gap or overlap in {src:?} at {at}");
            assert!(src.is_char_boundary(s.byte_range.end.0));
            at = s.byte_range.end.0;
        }
        assert_eq!(at, src.len(), "not fully covered: {src:?}");
    }

    #[test]
    fn coverage() {
        for src in [
            "",
            "plain",
            "# Heading\nbody **bold** and *it* and `code` and ~~gone~~\n",
            "- [ ] todo\n- [x] done\n- item\n1. one\n> quote\n---\n",
            "```c\n#include <stdio.h>\nint main(void) { printf(\"hi %d\\n\", 3); return 0; } // c\n```\nafter",
            "```rust\nfn main() { let x: u32 = 5; }\n```",
            "```\nunterminated fence",
            "émoji ✓ — **fett** _kursiv_ [link](https://x.lu) * lone star",
            "**unclosed bold and `unclosed code",
            "```bash\nchmod +x \"$FILE\" # run\necho 'it''s'\n```\n",
            "\r\nwindows line\r\n",
            "## ** **\n###\n#nospace",
            "```network\ndevice A pc 0 0\n```\ntext\n```db\ntable t 0 0\n  id int pk\n```\n",
            "```network\ndevice A pc 0 0\nunclosed",
            "```db\n```\n```net\n\n```",
        ] {
            covers_exactly(src);
        }
    }

    #[test]
    fn blocks() {
        let src = "text\n```c\nint x;\n```\nmid\n```py\nprint(1)\nprint(2)\n```\n";
        assert_eq!(code_block(src, 1), Some(("c".into(), "int x;".into())));
        assert_eq!(code_block(src, 2), Some(("py".into(), "print(1)\nprint(2)".into())));
        assert_eq!(code_block(src, 3), None);
        let lines = code_lines(src);
        assert_eq!(lines.iter().filter(|l| l.3).count(), 4);
    }

    #[test]
    fn coverage_with_options() {
        let src = "intro\n```network\ndevice A pc 0 0\n# ü\n```\nmid\n```db\ntable t 0 0\n  id int pk\n```\n```c\nint x;\n```\n```db\nunclosed";
        for source in [vec![], vec![1], vec![2], vec![1, 2, 4]] {
            let opts = LayoutOpts { source: source.into_iter().collect(), diagram_height: 300.0 };
            let job = layout(src, &pal(), 400.0, &opts);
            let mut at = 0;
            for s in &job.sections {
                assert_eq!(s.byte_range.start.0, at);
                at = s.byte_range.end.0;
            }
            assert_eq!(at, src.len());
        }
    }

    #[test]
    fn inline_rows_are_tall_and_body_is_tiny() {
        let src = "```network\ndevice A pc 0 0\n```\nafter\n";
        let job = layout(src, &pal(), 400.0, &LayoutOpts::default());
        let first = &job.sections[0];
        assert_eq!(first.format.line_height, Some(DIAGRAM_HEIGHT));
        for s in &job.sections[1..3] {
            assert!(s.format.line_height.unwrap() < 1.0);
            assert_eq!(s.format.color, Color32::TRANSPARENT);
        }
        let opts = LayoutOpts { source: [1].into_iter().collect(), diagram_height: DIAGRAM_HEIGHT };
        let job = layout(src, &pal(), 400.0, &opts);
        assert_eq!(job.sections[0].format.line_height, Some(26.0));
    }

    #[test]
    fn diagram_block_ranges() {
        let src = "a\n```c\nx\n```\n```network\ndevice A pc 0 0\n```\nb\n```db\ntable t 0 0\n";
        let d = diagram_blocks(src);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].n, d[0].kind, d[0].closed), (2, crate::diagram::Kind::Network, true));
        assert_eq!(&src[d[0].body.clone()], "device A pc 0 0\n");
        assert_eq!(d[0].open_chars, 13..24);
        assert_eq!((d[1].n, d[1].kind, d[1].closed), (3, crate::diagram::Kind::Db, false));
        assert_eq!(&src[d[1].body.clone()], "table t 0 0\n");
        assert!(d[0].inline(&BTreeSet::new()));
        assert!(!d[0].inline(&[2].into_iter().collect()));
        assert!(!d[1].inline(&BTreeSet::new()));
    }

    #[test]
    fn replace_body() {
        let mut t = "x\n```network\nold\n```\ny\n```db\nt\n```\n".to_string();
        assert!(replace_block_body(&mut t, 1, "new1\nnew2"));
        assert_eq!(t, "x\n```network\nnew1\nnew2\n```\ny\n```db\nt\n```\n");
        assert!(replace_block_body(&mut t, 2, "z\n"));
        assert!(t.ends_with("```db\nz\n```\n"));
        assert!(replace_block_body(&mut t, 1, ""));
        assert!(t.starts_with("x\n```network\n```\ny"));
        assert!(!replace_block_body(&mut t, 3, "q"));
        let mut u = "```db\nopen".to_string();
        assert!(!replace_block_body(&mut u, 1, "q"));
        assert_eq!(u, "```db\nopen");
    }
}
