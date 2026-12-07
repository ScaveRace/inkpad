//! Word export: a minimal .docx (a zip of XML files). Headings use Word's
//! own Heading styles, so the navigation pane and a table of contents work.
//! Diagrams are embedded as PNG images.

use std::io::Write as _;

use flate2::{write::DeflateEncoder, Compression, Crc};

use super::layout::Page;
use super::{diagram, raster, Block, Marker, Span};

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // characters XML 1.0 does not allow
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

fn run(sp: &Span, extra: &str) -> String {
    let st = sp.style;
    let mut pr = String::from(extra);
    if st.bold {
        pr.push_str("<w:b/>");
    }
    if st.italic {
        pr.push_str("<w:i/>");
    }
    if st.strike {
        pr.push_str("<w:strike/>");
    }
    if st.link {
        pr.push_str("<w:u w:val=\"single\"/>");
    }
    if st.code {
        pr.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F1F3\"/>");
    }
    let rpr = if pr.is_empty() { String::new() } else { format!("<w:rPr>{pr}</w:rPr>") };
    format!("<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>", esc(&sp.text))
}

fn para(style: &str, ppr_extra: &str, runs: &str) -> String {
    let style = if style.is_empty() { String::new() } else { format!("<w:pStyle w:val=\"{style}\"/>") };
    format!("<w:p><w:pPr>{style}{ppr_extra}</w:pPr>{runs}</w:p>")
}

fn image_para(rel: &str, id: usize, w_px: u32, h_px: u32) -> String {
    // 2 px per point in the PNG, 12700 EMU per point. Fit to 6.3 inch text width.
    let max_w = 6.3 * 914_400.0;
    let (mut cx, mut cy) = (w_px as f64 / 2.0 * 12_700.0, h_px as f64 / 2.0 * 12_700.0);
    if cx > max_w {
        cy *= max_w / cx;
        cx = max_w;
    }
    let (cx, cy) = (cx as u64, cy as u64);
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Diagram {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="diagram{id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rel}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial" w:eastAsia="Arial"/><w:sz w:val="21"/><w:szCs w:val="21"/><w:color w:val="111111"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="60" w:line="300" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="280" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="60"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="25"/><w:szCs w:val="25"/></w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/><w:shd w:val="clear" w:color="auto" w:fill="F4F4F6"/><w:ind w:left="120" w:right="120"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="360"/><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="DDDDDD"/></w:pBdr></w:pPr><w:rPr><w:i/><w:color w:val="666666"/></w:rPr></w:style>
</w:styles>"#;

/// Builds the .docx file for the blocks.
pub fn write(blocks: &[Block], title: &str) -> Vec<u8> {
    let mut body = String::new();
    let mut images: Vec<Vec<u8>> = Vec::new();
    for b in blocks {
        match b {
            Block::Heading(l, spans) => body.push_str(&para(&format!("Heading{l}"), "", &spans.iter().map(|s| run(s, "")).collect::<String>())),
            Block::Para(spans) => body.push_str(&para("", "", &spans.iter().map(|s| run(s, "")).collect::<String>())),
            Block::Blank => body.push_str(&para("", "", "")),
            Block::Item { indent, marker, spans } => {
                let left = 360 + 360 * *indent;
                let ind = format!("<w:ind w:left=\"{left}\" w:hanging=\"300\"/>");
                let (prefix, extra) = match marker {
                    Marker::Bullet => ("•".to_string(), ""),
                    Marker::Number(n) => (n.clone(), ""),
                    Marker::Check(false) => ("☐".to_string(), ""),
                    Marker::Check(true) => ("☑".to_string(), "<w:color w:val=\"666666\"/>"),
                };
                let mut runs = format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r><w:r><w:tab/></w:r>", esc(&prefix));
                runs.push_str(&spans.iter().map(|s| run(s, extra)).collect::<String>());
                body.push_str(&para("", &format!("<w:tabs><w:tab w:val=\"left\" w:pos=\"{left}\"/></w:tabs>{ind}"), &runs));
            }
            Block::Quote(spans) => body.push_str(&para("Quote", "", &spans.iter().map(|s| run(s, "")).collect::<String>())),
            Block::Code { text, .. } => {
                let lines: Vec<&str> = if text.is_empty() { vec![""] } else { text.lines().collect() };
                for l in lines {
                    body.push_str(&para("Code", "", &format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", esc(&l.replace('\t', "    ")))));
                }
                body.push_str(&para("", "<w:spacing w:after=\"0\"/>", ""));
            }
            Block::Diagram { kind, body: src } => {
                let (ops, w, h) = diagram::render(*kind, src);
                let page = Page { w, h, ops };
                let pm = raster::render(&page, 2.0);
                let (pw, ph) = (pm.width(), pm.height());
                images.push(pm.encode_png().unwrap_or_default());
                let n = images.len();
                body.push_str(&image_para(&format!("rIdImg{n}"), n, pw, ph));
            }
            Block::Rule => body.push_str(&para("", "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"DDDDDD\"/></w:pBdr>", "")),
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let mut rels = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#);
    for i in 1..=images.len() {
        rels.push_str(&format!(r#"<Relationship Id="rIdImg{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/diagram{i}.png"/>"#));
    }
    rels.push_str("</Relationships>");
    let core = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>Inkpad</dc:creator></cp:coreProperties>"#,
        esc(title)
    );
    let mut z = Zip::default();
    z.add("[Content_Types].xml", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#);
    z.add("_rels/.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#);
    z.add("docProps/core.xml", core.as_bytes());
    z.add("word/document.xml", document.as_bytes());
    z.add("word/styles.xml", STYLES.as_bytes());
    z.add("word/_rels/document.xml.rels", rels.as_bytes());
    for (i, img) in images.iter().enumerate() {
        z.add(&format!("word/media/diagram{}.png", i + 1), img);
    }
    z.finish()
}

/// Just enough of the zip format for .docx: deflated entries, no zip64.
#[derive(Default)]
struct Zip {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
}

impl Zip {
    fn add(&mut self, name: &str, data: &[u8]) {
        let mut crc = Crc::new();
        crc.update(data);
        let crc = crc.sum();
        let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
        let _ = e.write_all(data);
        let comp = e.finish().unwrap_or_default();
        let offset = self.out.len() as u32;
        let name_b = name.as_bytes();
        let le16 = |v: u16| v.to_le_bytes();
        let le32 = |v: u32| v.to_le_bytes();
        // local file header
        let mut h = Vec::new();
        h.extend_from_slice(&le32(0x0403_4b50));
        h.extend_from_slice(&le16(20)); // version needed
        h.extend_from_slice(&le16(0x0800)); // UTF-8 names
        h.extend_from_slice(&le16(8)); // deflate
        h.extend_from_slice(&le16(0)); // time
        h.extend_from_slice(&le16(0x5a87)); // date 2025-04-07, any valid date works
        h.extend_from_slice(&le32(crc));
        h.extend_from_slice(&le32(comp.len() as u32));
        h.extend_from_slice(&le32(data.len() as u32));
        h.extend_from_slice(&le16(name_b.len() as u16));
        h.extend_from_slice(&le16(0));
        h.extend_from_slice(name_b);
        self.out.extend_from_slice(&h);
        self.out.extend_from_slice(&comp);
        // central directory entry
        let c = &mut self.central;
        c.extend_from_slice(&le32(0x0201_4b50));
        c.extend_from_slice(&le16(20)); // made by
        c.extend_from_slice(&le16(20));
        c.extend_from_slice(&le16(0x0800));
        c.extend_from_slice(&le16(8));
        c.extend_from_slice(&le16(0));
        c.extend_from_slice(&le16(0x5a87));
        c.extend_from_slice(&le32(crc));
        c.extend_from_slice(&le32(comp.len() as u32));
        c.extend_from_slice(&le32(data.len() as u32));
        c.extend_from_slice(&le16(name_b.len() as u16));
        c.extend_from_slice(&le16(0)); // extra
        c.extend_from_slice(&le16(0)); // comment
        c.extend_from_slice(&le16(0)); // disk
        c.extend_from_slice(&le16(0)); // internal attrs
        c.extend_from_slice(&le32(0)); // external attrs
        c.extend_from_slice(&le32(offset));
        c.extend_from_slice(name_b);
        self.count += 1;
    }

    fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.out.len() as u32;
        let cd_len = self.central.len() as u32;
        self.out.extend_from_slice(&self.central);
        self.out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        self.out.extend_from_slice(&[0, 0, 0, 0]);
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&cd_len.to_le_bytes());
        self.out.extend_from_slice(&cd_offset.to_le_bytes());
        self.out.extend_from_slice(&[0, 0]);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_docx_zip() {
        let md = "# Title\n\nText with **bold** & <xml> chars.\n- [x] done\n```c\nint x;\n```\n```db\ntable a 0 0\n  id int pk\n```\n";
        let d = write(&crate::export::parse(md), "Title");
        assert!(d.starts_with(b"PK\x03\x04"));
        let s = String::from_utf8_lossy(&d);
        for name in ["[Content_Types].xml", "word/document.xml", "word/styles.xml", "word/media/diagram1.png"] {
            assert!(s.contains(name), "{name}");
        }
        // end of central directory with 7 entries
        let eocd = d.windows(4).rposition(|w| w == [0x50, 0x4b, 0x05, 0x06]).unwrap();
        assert_eq!(u16::from_le_bytes([d[eocd + 10], d[eocd + 11]]), 7);
    }
}
