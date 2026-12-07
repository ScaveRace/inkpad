//! Network diagram: parser/serializer for the ```network text format, routing,
//! and an interactive editor with a ping animation.
//!
//! Text format (one statement per line, `#` starts a comment):
//!   device <id> <type> <x> <y> [ip=a.b.c.d/prefix] [label="..."]
//!   link <id1> <id2> [label="..."]
//! Lines that do not parse are kept verbatim and written back unchanged.

use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::canvas::{self, Colors, View};
use crate::theme;

const CARD_W: f32 = 84.0;
const CARD_H: f32 = 64.0;
const HOP: f64 = 0.5;
const PANEL_W: f32 = 220.0;

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevKind {
    Pc,
    Laptop,
    Server,
    Phone,
    Printer,
    Router,
    Switch,
    Firewall,
    Ap,
    Cloud,
}

pub const ALL_KINDS: [DevKind; 10] = [
    DevKind::Pc,
    DevKind::Laptop,
    DevKind::Server,
    DevKind::Phone,
    DevKind::Printer,
    DevKind::Router,
    DevKind::Switch,
    DevKind::Firewall,
    DevKind::Ap,
    DevKind::Cloud,
];

impl DevKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Laptop => "laptop",
            Self::Server => "server",
            Self::Phone => "phone",
            Self::Printer => "printer",
            Self::Router => "router",
            Self::Switch => "switch",
            Self::Firewall => "firewall",
            Self::Ap => "ap",
            Self::Cloud => "cloud",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Pc => "PC",
            Self::Laptop => "Laptop",
            Self::Server => "Server",
            Self::Phone => "Phone",
            Self::Printer => "Printer",
            Self::Router => "Router",
            Self::Switch => "Switch",
            Self::Firewall => "Firewall",
            Self::Ap => "Access point",
            Self::Cloud => "Internet",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.to_ascii_lowercase();
        // common names people (and AI models) use for the same devices
        let s = match s.as_str() {
            "modem" | "gateway" | "ont" => "router",
            "nas" | "storage" | "host" => "server",
            "desktop" | "computer" | "workstation" | "pi" => "pc",
            "notebook" | "macbook" => "laptop",
            "smartphone" | "mobile" | "tablet" => "phone",
            "wifi" | "wap" | "accesspoint" | "access_point" | "wireless" => "ap",
            "internet" | "wan" | "isp" => "cloud",
            "hub" => "switch",
            other => other,
        };
        ALL_KINDS.iter().copied().find(|k| k.name() == s)
    }
    /// Can traffic pass through this device?
    pub fn forwards(self) -> bool {
        matches!(self, Self::Switch | Self::Router | Self::Firewall | Self::Ap | Self::Cloud)
    }
    /// Does this device route between subnets?
    pub fn routes(self) -> bool {
        matches!(self, Self::Router | Self::Firewall)
    }
    fn id_prefix(self) -> &'static str {
        match self {
            Self::Pc => "PC",
            Self::Laptop => "LT",
            Self::Server => "SRV",
            Self::Phone => "PH",
            Self::Printer => "PR",
            Self::Router => "R",
            Self::Switch => "SW",
            Self::Firewall => "FW",
            Self::Ap => "AP",
            Self::Cloud => "NET",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub kind: DevKind,
    pub x: i32,
    pub y: i32,
    /// Kept as typed so nothing is lost, check with `Ip::parse`.
    pub ip: Option<String>,
    pub label: Option<String>,
    /// Unknown `key=value` tokens, written back untouched.
    pub rest: Vec<String>,
}

impl Device {
    pub fn name(&self) -> &str {
        match &self.label {
            Some(l) if !l.is_empty() => l,
            _ => &self.id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub a: String,
    pub b: String,
    pub label: Option<String>,
    pub rest: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Written before device number n.
    Dev(usize),
    /// Written before link number n.
    Link(usize),
    /// Written at the very end.
    End,
}

/// A comment, blank line or line that failed to parse, kept verbatim.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub slot: Slot,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub devices: Vec<Device>,
    pub links: Vec<Link>,
    pub extra: Vec<Extra>,
}

impl Network {
    pub fn device_index(&self, id: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.id == id)
    }
    pub fn has_link(&self, a: &str, b: &str) -> bool {
        self.links.iter().any(|l| (l.a == a && l.b == b) || (l.a == b && l.b == a))
    }
    /// Adds a link unless it is a self link, a duplicate, or touches an unknown device.
    pub fn add_link(&mut self, a: &str, b: &str) -> bool {
        if a == b || self.has_link(a, b) || self.device_index(a).is_none() || self.device_index(b).is_none() {
            return false;
        }
        self.links.push(Link { a: a.to_string(), b: b.to_string(), label: None, rest: vec![] });
        true
    }
    pub fn remove_link(&mut self, idx: usize) {
        if idx < self.links.len() {
            self.links.remove(idx);
            shift_slots(&mut self.extra, false, idx);
        }
    }
    pub fn remove_device(&mut self, id: &str) -> bool {
        let Some(idx) = self.device_index(id) else { return false };
        self.devices.remove(idx);
        shift_slots(&mut self.extra, true, idx);
        let mut j = self.links.len();
        while j > 0 {
            j -= 1;
            if self.links[j].a == id || self.links[j].b == id {
                self.remove_link(j);
            }
        }
        true
    }
    pub fn unique_id(&self, kind: DevKind) -> String {
        let p = kind.id_prefix();
        let mut n = 1;
        loop {
            let id = format!("{p}{n}");
            if self.device_index(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }
    fn rename_device(&mut self, old: &str, new: &str) {
        for d in &mut self.devices {
            if d.id == old {
                d.id = new.to_string();
            }
        }
        for l in &mut self.links {
            if l.a == old {
                l.a = new.to_string();
            }
            if l.b == old {
                l.b = new.to_string();
            }
        }
    }
}

fn shift_slots(extra: &mut [Extra], dev: bool, removed: usize) {
    for e in extra {
        match &mut e.slot {
            Slot::Dev(k) if dev && *k > removed => *k -= 1,
            Slot::Link(k) if !dev && *k > removed => *k -= 1,
            _ => {}
        }
    }
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

// ---------------------------------------------------------------------------
// IP helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ip {
    pub addr: u32,
    pub prefix: u8,
}

impl Ip {
    /// Parses `a.b.c.d/prefix`. The prefix is required.
    pub fn parse(s: &str) -> Option<Ip> {
        let (a, p) = s.trim().split_once('/')?;
        let digits = |t: &str| !t.is_empty() && t.len() <= 3 && t.chars().all(|c| c.is_ascii_digit());
        if !digits(p) {
            return None;
        }
        let prefix: u8 = p.parse().ok().filter(|p| *p <= 32)?;
        let parts: Vec<&str> = a.split('.').collect();
        if parts.len() != 4 {
            return None;
        }
        let mut addr = 0u32;
        for part in parts {
            if !digits(part) {
                return None;
            }
            let o: u8 = part.parse().ok()?;
            addr = (addr << 8) | o as u32;
        }
        Some(Ip { addr, prefix })
    }
    pub fn mask(self) -> u32 {
        if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix as u32) }
    }
    pub fn network(self) -> u32 {
        self.addr & self.mask()
    }
}

pub fn fmt_addr(a: u32) -> String {
    format!("{}.{}.{}.{}", a >> 24, (a >> 16) & 255, (a >> 8) & 255, a & 255)
}

pub fn same_subnet(a: Ip, b: Ip) -> bool {
    (a.addr & a.mask()) == (b.addr & a.mask()) && (a.addr & b.mask()) == (b.addr & b.mask())
}

/// Moves devices whose cards overlap apart, row by row, keeping their order.
/// Used on diagrams written by the AI assistant. Returns true when anything moved.
pub fn spread_overlaps(n: &mut Network) -> bool {
    let (w, h) = (CARD_W as i32 + 36, CARD_H as i32 + 30);
    let mut order: Vec<usize> = (0..n.devices.len()).collect();
    order.sort_by_key(|&i| (n.devices[i].y, n.devices[i].x));
    let mut moved = false;
    for (k, &i) in order.iter().enumerate() {
        loop {
            let (x, y) = (n.devices[i].x, n.devices[i].y);
            let hit = order[..k].iter().any(|&j| (n.devices[j].x - x).abs() < w && (n.devices[j].y - y).abs() < h);
            if !hit {
                break;
            }
            n.devices[i].x += w;
            moved = true;
        }
    }
    moved
}

// ---------------------------------------------------------------------------
// Text format
// ---------------------------------------------------------------------------

fn tokenize(line: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut in_q, mut esc, mut has) = (false, false, false);
    for ch in line.chars() {
        if in_q {
            cur.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_q = false;
            }
        } else if ch.is_whitespace() {
            if has {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
        } else {
            if ch == '"' {
                in_q = true;
            }
            cur.push(ch);
            has = true;
        }
    }
    if in_q {
        return None;
    }
    if has {
        out.push(cur);
    }
    Some(out)
}

fn unquote(v: &str) -> String {
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let inner = &v[1..v.len() - 1];
        let mut out = String::new();
        let mut it = inner.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.peek() {
                    Some('"') => {
                        out.push('"');
                        it.next();
                    }
                    Some('\\') => {
                        out.push('\\');
                        it.next();
                    }
                    _ => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        v.to_string()
    }
}

fn quote(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

fn fmt_val(v: &str) -> String {
    if !v.is_empty() && !v.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\' || c == '#') {
        v.to_string()
    } else {
        quote(v)
    }
}

fn parse_coord(s: &str) -> Option<i32> {
    if let Ok(v) = s.parse::<i32>() {
        return Some(v);
    }
    let f: f64 = s.parse().ok()?;
    if f.is_finite() && f.abs() < 2.0e9 { Some(f.round() as i32) } else { None }
}

enum Parsed {
    Device(Device),
    Link(Link),
}

fn parse_line(line: &str, existing: &[Device]) -> Option<Parsed> {
    let t = tokenize(line)?;
    match t.first()?.to_ascii_lowercase().as_str() {
        "device" => {
            if t.len() < 5 || !valid_id(&t[1]) || existing.iter().any(|d| d.id == t[1]) {
                return None;
            }
            let mut d = Device {
                id: t[1].clone(),
                kind: DevKind::parse(&t[2])?,
                x: parse_coord(&t[3])?,
                y: parse_coord(&t[4])?,
                ip: None,
                label: None,
                rest: vec![],
            };
            for tok in &t[5..] {
                let (k, v) = tok.split_once('=')?;
                match k.to_ascii_lowercase().as_str() {
                    "ip" => d.ip = Some(unquote(v)),
                    "label" => d.label = Some(unquote(v)),
                    _ => d.rest.push(tok.clone()),
                }
            }
            Some(Parsed::Device(d))
        }
        "link" => {
            if t.len() < 3 {
                return None;
            }
            let mut l = Link { a: t[1].clone(), b: t[2].clone(), label: None, rest: vec![] };
            for tok in &t[3..] {
                let (k, v) = tok.split_once('=')?;
                if k.eq_ignore_ascii_case("label") {
                    l.label = Some(unquote(v));
                } else {
                    l.rest.push(tok.clone());
                }
            }
            Some(Parsed::Link(l))
        }
        _ => None,
    }
}

pub fn parse(src: &str) -> Network {
    let mut n = Network::default();
    let mut pending: Vec<String> = Vec::new();
    for raw in src.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim();
        let keep = if line.is_empty() { String::new() } else { raw.trim_end().to_string() };
        if line.is_empty() || line.starts_with('#') {
            pending.push(keep);
            continue;
        }
        match parse_line(line, &n.devices) {
            Some(Parsed::Device(d)) => {
                let slot = Slot::Dev(n.devices.len());
                n.extra.extend(pending.drain(..).map(|text| Extra { slot, text }));
                n.devices.push(d);
            }
            Some(Parsed::Link(l)) => {
                let slot = Slot::Link(n.links.len());
                n.extra.extend(pending.drain(..).map(|text| Extra { slot, text }));
                n.links.push(l);
            }
            None => pending.push(keep),
        }
    }
    n.extra.extend(pending.drain(..).map(|text| Extra { slot: Slot::End, text }));
    while n.extra.last().is_some_and(|e| e.slot == Slot::End && e.text.trim().is_empty()) {
        n.extra.pop();
    }
    n
}

pub fn serialize(n: &Network) -> String {
    let mut out: Vec<String> = Vec::new();
    let emit = |out: &mut Vec<String>, f: &dyn Fn(Slot) -> bool| {
        for e in n.extra.iter().filter(|e| f(e.slot)) {
            out.push(e.text.clone());
        }
    };
    for (i, d) in n.devices.iter().enumerate() {
        emit(&mut out, &|s| s == Slot::Dev(i));
        let mut line = format!("device {} {} {} {}", d.id, d.kind.name(), d.x, d.y);
        if let Some(ip) = &d.ip {
            line.push_str(&format!(" ip={}", fmt_val(ip)));
        }
        if let Some(l) = &d.label {
            line.push_str(&format!(" label={}", quote(l)));
        }
        for r in &d.rest {
            line.push(' ');
            line.push_str(r);
        }
        out.push(line);
    }
    let nd = n.devices.len();
    emit(&mut out, &|s| matches!(s, Slot::Dev(k) if k >= nd));
    for (j, l) in n.links.iter().enumerate() {
        emit(&mut out, &|s| s == Slot::Link(j));
        let mut line = format!("link {} {}", l.a, l.b);
        if let Some(lb) = &l.label {
            line.push_str(&format!(" label={}", quote(lb)));
        }
        for r in &l.rest {
            line.push(' ');
            line.push_str(r);
        }
        out.push(line);
    }
    let nl = n.links.len();
    emit(&mut out, &|s| matches!(s, Slot::Link(k) if k >= nl));
    emit(&mut out, &|s| s == Slot::End);
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

pub const TEMPLATE: &str = r#"# Home network
device ISP cloud 260 0 label="Internet"
device R1 router 260 120 ip=192.168.1.1/24
device SW1 switch 260 240
device PC1 pc 120 360 ip=192.168.1.10/24 label="Desktop"
device LT1 laptop 260 360 ip=192.168.1.11/24 label="Laptop"
device SRV1 server 400 360 ip=192.168.1.20/24 label="NAS"
link ISP R1 label="WAN"
link R1 SW1
link SW1 PC1
link SW1 LT1
link SW1 SRV1"#;

// ---------------------------------------------------------------------------
// Routing
// ---------------------------------------------------------------------------

/// Shortest path of device ids from `from` to `to`. Every intermediate hop must
/// forward traffic. Across different subnets at least one router or firewall
/// must be on the path.
pub fn route(net: &Network, from: &str, to: &str) -> Result<Vec<String>, String> {
    let (Some(src), Some(dst)) = (net.device_index(from), net.device_index(to)) else {
        return Err("no path".into());
    };
    if src == dst {
        return Err("same device".into());
    }
    let mut adj: Vec<Vec<usize>> = vec![vec![]; net.devices.len()];
    for l in &net.links {
        if let (Some(a), Some(b)) = (net.device_index(&l.a), net.device_index(&l.b)) {
            if a != b {
                adj[a].push(b);
                adj[b].push(a);
            }
        }
    }
    let ip_of = |i: usize| net.devices[i].ip.as_deref().and_then(Ip::parse);
    let need_router = match (ip_of(src), ip_of(dst)) {
        (Some(a), Some(b)) => !same_subnet(a, b),
        _ => false,
    };
    if let Some(p) = bfs(net, &adj, src, dst, false) {
        if !need_router {
            return Ok(p);
        }
    } else {
        return Err("no path".into());
    }
    bfs(net, &adj, src, dst, true).ok_or_else(|| "different subnets need a router".to_string())
}

fn bfs(net: &Network, adj: &[Vec<usize>], src: usize, dst: usize, need_router: bool) -> Option<Vec<String>> {
    let n = adj.len();
    // state = node * 2 + crossed_router
    let mut prev: Vec<Option<usize>> = vec![None; n * 2];
    let mut seen = vec![false; n * 2];
    let mut queue = std::collections::VecDeque::new();
    seen[src * 2] = true;
    queue.push_back(src * 2);
    while let Some(s) = queue.pop_front() {
        let (u, crossed) = (s / 2, s % 2 == 1);
        for &v in &adj[u] {
            if v == dst {
                if !need_router || crossed {
                    let mut path = vec![dst];
                    let mut cur = s;
                    loop {
                        path.push(cur / 2);
                        match prev[cur] {
                            Some(p) => cur = p,
                            None => break,
                        }
                    }
                    path.reverse();
                    return Some(path.into_iter().map(|i| net.devices[i].id.clone()).collect());
                }
                continue;
            }
            if v == src || !net.devices[v].kind.forwards() {
                continue;
            }
            let c2 = crossed || net.devices[v].kind.routes();
            let t = v * 2 + c2 as usize;
            if !seen[t] {
                seen[t] = true;
                prev[t] = Some(s);
                queue.push_back(t);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Editor state
// ---------------------------------------------------------------------------

#[derive(Default, Clone, PartialEq, Debug)]
enum Sel {
    #[default]
    None,
    Device(String),
    Link(usize),
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Tool {
    #[default]
    Select,
    Link,
    Ping,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Info,
    Good,
    Bad,
}

struct LogLine {
    text: String,
    tone: Tone,
}

struct Packet {
    path: Vec<String>,
    start: f64,
    reply: bool,
    announce: Option<LogLine>,
}

impl Packet {
    fn hops(&self) -> usize {
        self.path.len().saturating_sub(1)
    }
    fn end(&self) -> f64 {
        self.start + self.hops() as f64 * HOP + 0.5
    }
}

#[derive(Default)]
struct PropBuf {
    key: String,
    id: String,
    label: String,
    ip: String,
}

#[derive(Default)]
pub struct NetEditor {
    view: View,
    fitted: bool,
    sel: Sel,
    tool: Tool,
    link_from: Option<String>,
    ping_from: Option<String>,
    drag: Option<(String, Vec2)>,
    link_drag: Option<String>,
    packets: Vec<Packet>,
    flashes: Vec<(String, f64)>,
    log: Vec<LogLine>,
    buf: PropBuf,
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Tool(Tool),
    Add(DevKind),
    Sep,
    Fit,
    Delete,
    Clear,
}

fn item_w(i: Item) -> f32 {
    match i {
        Item::Tool(_) => 70.0,
        Item::Add(_) => 30.0,
        Item::Sep => 12.0,
        _ => 56.0,
    }
}

fn toolbar_items() -> Vec<Item> {
    let mut v = vec![Item::Tool(Tool::Select), Item::Tool(Tool::Link), Item::Tool(Tool::Ping), Item::Sep];
    v.extend(ALL_KINDS.iter().map(|k| Item::Add(*k)));
    v.extend([Item::Sep, Item::Fit, Item::Delete, Item::Clear]);
    v
}

/// Positions relative to the toolbar origin, and the total height.
fn layout_toolbar(items: &[Item], width: f32) -> (Vec<(usize, Rect)>, f32) {
    let (pad, rowh, gap) = (8.0, 30.0, 4.0);
    let avail = (width - pad * 2.0).max(60.0);
    let (mut x, mut row) = (0.0f32, 0usize);
    let mut out = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let w = item_w(*it);
        if x + w > avail && x > 0.0 {
            row += 1;
            x = 0.0;
        }
        if *it == Item::Sep && x == 0.0 {
            continue;
        }
        let y = gap + row as f32 * (rowh + gap);
        out.push((i, Rect::from_min_size(pos2(pad + x, y), vec2(w, rowh))));
        x += w + if matches!(*it, Item::Sep) { 0.0 } else { 2.0 };
    }
    (out, gap * 2.0 + (row + 1) as f32 * (rowh + gap) - gap)
}

fn ease(f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

fn dist_seg(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 <= f32::EPSILON {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn world_bounds(net: &Network) -> Option<Rect> {
    let mut r: Option<Rect> = None;
    for d in &net.devices {
        let c = pos2(d.x as f32, d.y as f32);
        let dr = Rect::from_min_max(c - vec2(CARD_W / 2.0, CARD_H / 2.0), c + vec2(CARD_W / 2.0, CARD_H / 2.0 + 18.0));
        r = Some(r.map_or(dr, |r| r.union(dr)));
    }
    r
}

// ---------------------------------------------------------------------------
// Icons (painted, monochrome)
// ---------------------------------------------------------------------------

fn draw_icon(p: &Painter, kind: DevKind, ctr: Pos2, s: f32, col: Color32, bg: Color32) {
    let w = (1.6 * s).max(1.0);
    let st = Stroke::new(w, col);
    let pt = |x: f32, y: f32| ctr + vec2(x, y) * s;
    let rc = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pt(x0, y0), pt(x1, y1));
    let cr = |r: f32| CornerRadius::same((r * s).round().clamp(0.0, 255.0) as u8);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], st);
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(pt(x, y), (r * s).max(0.8), col);
    };
    match kind {
        DevKind::Pc => {
            p.rect_stroke(rc(-14.0, -12.0, 14.0, 4.0), cr(2.0), st, StrokeKind::Inside);
            line((0.0, 4.0), (0.0, 9.0));
            line((-7.0, 9.0), (7.0, 9.0));
        }
        DevKind::Laptop => {
            p.rect_stroke(rc(-11.0, -11.0, 11.0, 3.0), cr(2.0), st, StrokeKind::Inside);
            p.rect_stroke(rc(-16.0, 5.0, 16.0, 9.0), cr(2.0), st, StrokeKind::Inside);
        }
        DevKind::Server => {
            for i in 0..3 {
                let y0 = -13.0 + i as f32 * 9.0;
                p.rect_stroke(rc(-14.0, y0, 14.0, y0 + 7.0), cr(2.0), st, StrokeKind::Inside);
                dot(-9.0, y0 + 3.5, 1.2);
                line((2.0, y0 + 3.5), (10.0, y0 + 3.5));
            }
        }
        DevKind::Phone => {
            p.rect_stroke(rc(-7.0, -13.0, 7.0, 13.0), cr(3.5), st, StrokeKind::Inside);
            line((-2.0, -10.0), (2.0, -10.0));
            p.circle_stroke(pt(0.0, 9.0), (1.3 * s).max(0.8), Stroke::new((1.2 * s).max(1.0), col));
        }
        DevKind::Printer => {
            p.rect_stroke(rc(-8.0, -12.0, 8.0, -3.0), cr(1.0), st, StrokeKind::Inside);
            p.rect_stroke(rc(-8.0, 3.0, 8.0, 12.0), cr(1.0), st, StrokeKind::Inside);
            p.rect_filled(rc(-14.0, -4.0, 14.0, 5.0), cr(2.5), bg);
            p.rect_stroke(rc(-14.0, -4.0, 14.0, 5.0), cr(2.5), st, StrokeKind::Inside);
            dot(10.0, 0.5, 1.2);
        }
        DevKind::Router => {
            p.rect_stroke(rc(-15.0, 1.0, 15.0, 11.0), cr(2.5), st, StrokeKind::Inside);
            line((-9.0, 1.0), (-12.0, -10.0));
            line((9.0, 1.0), (12.0, -10.0));
            dot(-12.0, -10.0, 1.7);
            dot(12.0, -10.0, 1.7);
            dot(-8.0, 6.0, 1.2);
            dot(-3.0, 6.0, 1.2);
            line((4.0, 6.0), (11.0, 6.0));
        }
        DevKind::Switch => {
            p.rect_stroke(rc(-16.0, -9.0, 16.0, 9.0), cr(2.5), st, StrokeKind::Inside);
            line((-10.0, -3.0), (10.0, -3.0));
            p.add(Shape::line(vec![pt(7.0, -5.8), pt(10.0, -3.0), pt(7.0, -0.2)], st));
            line((10.0, 3.0), (-10.0, 3.0));
            p.add(Shape::line(vec![pt(-7.0, 0.2), pt(-10.0, 3.0), pt(-7.0, 5.8)], st));
        }
        DevKind::Firewall => {
            p.rect_stroke(rc(-15.0, -11.0, 15.0, 11.0), cr(2.0), st, StrokeKind::Inside);
            line((-15.0, -3.7), (15.0, -3.7));
            line((-15.0, 3.7), (15.0, 3.7));
            line((0.0, -11.0), (0.0, -3.7));
            line((-7.5, -3.7), (-7.5, 3.7));
            line((7.5, -3.7), (7.5, 3.7));
            line((0.0, 3.7), (0.0, 11.0));
        }
        DevKind::Ap => {
            line((0.0, 12.0), (0.0, 4.0));
            dot(0.0, 3.0, 2.0);
            for r in [7.0f32, 12.0, 17.0] {
                let pts: Vec<Pos2> = (0..=10)
                    .map(|i| {
                        let a = (-130.0 + 80.0 * i as f32 / 10.0).to_radians();
                        pt(r * a.cos(), 3.0 + r * a.sin())
                    })
                    .collect();
                p.add(Shape::line(pts, st));
            }
        }
        DevKind::Cloud => {
            let circles = [(-8.0f32, 1.5f32, 7.0f32), (1.0, -4.0, 9.0), (10.0, 2.0, 6.5)];
            for pass in 0..2 {
                let grow = if pass == 0 { w } else { 0.0 };
                let color = if pass == 0 { col } else { bg };
                for (x, y, r) in circles {
                    p.circle_filled(pt(x, y), r * s + grow, color);
                }
                let r = rc(-13.0, 2.0, 13.5, 8.5).expand(grow);
                p.rect_filled(r, CornerRadius::same(((3.2 * s) + grow).round().clamp(0.0, 255.0) as u8), color);
            }
        }
    }
}

fn tool_glyph(p: &Painter, tool: Tool, ctr: Pos2, col: Color32) {
    let st = Stroke::new(1.4, col);
    let pt = |x: f32, y: f32| ctr + vec2(x, y);
    match tool {
        Tool::Select => {
            let pts = vec![pt(-4.5, -7.0), pt(-4.5, 6.0), pt(-1.5, 3.0), pt(1.0, 8.0), pt(3.0, 7.0), pt(0.8, 2.2), pt(5.0, 2.2)];
            p.add(Shape::closed_line(pts, st));
        }
        Tool::Link => {
            p.line_segment([pt(-5.0, 4.0), pt(5.0, -4.0)], st);
            p.circle_filled(pt(-6.0, 5.0), 2.6, col);
            p.circle_filled(pt(6.0, -5.0), 2.6, col);
        }
        Tool::Ping => {
            p.circle_filled(pt(0.0, 0.0), 1.8, col);
            p.circle_stroke(pt(0.0, 0.0), 4.5, st);
            p.circle_stroke(pt(0.0, 0.0), 8.0, Stroke::new(1.0, col.gamma_multiply(0.6)));
        }
    }
}

// ---------------------------------------------------------------------------
// Editor
// ---------------------------------------------------------------------------

impl NetEditor {
    /// What is selected, in words, for the AI assistant.
    pub fn selection(&self, net: &Network) -> Option<String> {
        match &self.sel {
            Sel::None => None,
            Sel::Device(id) => net.devices.iter().find(|d| &d.id == id).map(|d| {
                let mut s = format!("device {} ({})", d.id, d.kind.name());
                if let Some(ip) = &d.ip {
                    s.push_str(&format!(" ip={ip}"));
                }
                if let Some(l) = &d.label {
                    s.push_str(&format!(" label=\"{l}\""));
                }
                s
            }),
            Sel::Link(i) => net.links.get(*i).map(|l| format!("link {} {}", l.a, l.b)),
        }
    }

    pub fn animating(&self) -> bool {
        !self.packets.is_empty() || !self.flashes.is_empty()
    }

    fn say(&mut self, text: String, tone: Tone) {
        self.log.push(LogLine { text, tone });
        if self.log.len() > 60 {
            self.log.drain(..self.log.len() - 60);
        }
    }

    fn tick(&mut self, now: f64) {
        let mut said = Vec::new();
        for p in &mut self.packets {
            if now >= p.start {
                if let Some(a) = p.announce.take() {
                    said.push(a);
                }
            }
        }
        for a in said {
            self.say(a.text, a.tone);
        }
        self.packets.retain(|p| now <= p.end());
        self.flashes.retain(|(_, t)| now - *t < 0.9);
    }

    fn sanitize(&mut self, net: &Network) {
        match &self.sel {
            Sel::Device(id) if net.device_index(id).is_none() => self.sel = Sel::None,
            Sel::Link(i) if *i >= net.links.len() => self.sel = Sel::None,
            _ => {}
        }
        for o in [&mut self.link_from, &mut self.ping_from, &mut self.link_drag] {
            if o.as_ref().is_some_and(|id| net.device_index(id).is_none()) {
                *o = None;
            }
        }
        if self.drag.as_ref().is_some_and(|(id, _)| net.device_index(id).is_none()) {
            self.drag = None;
        }
    }

    fn start_ping(&mut self, net: &Network, from: &str, to: &str, now: f64) {
        let name = |id: &str| net.devices.iter().find(|d| d.id == id).map(|d| d.name().to_string()).unwrap_or_else(|| id.to_string());
        let (from_n, to_n) = (name(from), name(to));
        match route(net, from, to) {
            Ok(path) => {
                let n = path.len() - 1;
                let via = path[1..n].iter().map(|id| name(id)).collect::<Vec<_>>().join(", ");
                let text = if via.is_empty() {
                    format!("{from_n} → {to_n}  echo request direct")
                } else {
                    format!("{from_n} → {to_n}  echo request via {via}")
                };
                self.say(text, Tone::Info);
                let mut back = path.clone();
                back.reverse();
                let hops = format!("{n} hop{}", if n == 1 { "" } else { "s" });
                self.packets.push(Packet { path, start: now, reply: false, announce: None });
                self.packets.push(Packet {
                    path: back,
                    start: now + n as f64 * HOP + 0.15,
                    reply: true,
                    announce: Some(LogLine { text: format!("{to_n} → {from_n}  echo reply  {hops}"), tone: Tone::Good }),
                });
            }
            Err(msg) => {
                self.say(format!("{from_n} → {to_n}  Destination unreachable: {msg}"), Tone::Bad);
                self.flashes.push((from.to_string(), now));
            }
        }
    }

    fn delete_selection(&mut self, net: &mut Network) -> bool {
        match std::mem::take(&mut self.sel) {
            Sel::Device(id) => net.remove_device(&id),
            Sel::Link(i) => {
                let ok = i < net.links.len();
                net.remove_link(i);
                ok
            }
            Sel::None => false,
        }
    }

    fn add_device(&mut self, net: &mut Network, kind: DevKind, canvas: Rect) {
        let c = self.view.to_world(canvas, canvas.center());
        let mut p = canvas::snap(if c.x.is_finite() && c.y.is_finite() { c } else { Pos2::ZERO });
        for _ in 0..80 {
            if net.devices.iter().any(|d| d.x == p.x as i32 && d.y == p.y as i32) {
                p += vec2(20.0, 20.0);
            } else {
                break;
            }
        }
        let id = net.unique_id(kind);
        net.devices.push(Device { id: id.clone(), kind, x: p.x as i32, y: p.y as i32, ip: None, label: None, rest: vec![] });
        self.sel = Sel::Device(id);
    }

    fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.link_from = None;
        self.ping_from = None;
    }

    pub fn ui(&mut self, ui: &mut Ui, net: &mut Network, dark: bool, embedded: bool) -> bool {
        let c = Colors::get(dark);
        let mut full = ui.available_rect_before_wrap();
        if !full.width().is_finite() || full.width() > 4000.0 {
            full.set_width(1000.0);
        }
        if !full.height().is_finite() || full.height() > 4000.0 {
            full.set_height(440.0);
        }
        if full.width() < 160.0 || full.height() < 100.0 {
            return false;
        }
        ui.allocate_rect(full, Sense::hover());
        let now = ui.input(|i| i.time);
        let mut changed = false;
        self.tick(now);
        self.sanitize(net);

        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, c.bg);

        // Layout
        let items = toolbar_items();
        let (placed, tb_h) = layout_toolbar(&items, full.width());
        let tb_rect = Rect::from_min_size(full.min, vec2(full.width(), tb_h));
        let panel_open = self.sel != Sel::None;
        let body = Rect::from_min_max(pos2(full.min.x, tb_rect.max.y), full.max);
        let (canvas_rect, panel_rect) = if panel_open && body.width() > PANEL_W + 160.0 {
            (
                Rect::from_min_max(body.min, pos2(body.max.x - PANEL_W, body.max.y)),
                Some(Rect::from_min_max(pos2(body.max.x - PANEL_W, body.min.y), body.max)),
            )
        } else {
            (body, None)
        };

        if !self.fitted {
            if let Some(b) = world_bounds(net) {
                self.view.fit(canvas_rect, b);
            }
            self.fitted = true;
        }

        // Canvas interaction first (so toolbar actions can use the latest view)
        let resp = ui.interact(canvas_rect, ui.scope_id().with("net_canvas"), Sense::click_and_drag());
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { escape: true, ..Default::default() });
        });
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }

        let view = self.view;
        let to_s = |d: &Device| view.to_screen(canvas_rect, pos2(d.x as f32, d.y as f32));
        let card_of = |d: &Device| Rect::from_center_size(to_s(d), vec2(CARD_W, CARD_H) * view.zoom);
        let hit_device = |net: &Network, p: Pos2| net.devices.iter().rposition(|d| card_of(d).contains(p));
        let hit_link = |net: &Network, p: Pos2| -> Option<usize> {
            let mut best: Option<(usize, f32)> = None;
            for (i, l) in net.links.iter().enumerate() {
                let (Some(a), Some(b)) = (net.device_index(&l.a), net.device_index(&l.b)) else { continue };
                let d = dist_seg(p, to_s(&net.devices[a]), to_s(&net.devices[b]));
                if d < 7.0 && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            best.map(|(i, _)| i)
        };
        let ptr = ui.input(|i| i.pointer.hover_pos()).filter(|p| canvas_rect.contains(*p) && (resp.hovered() || resp.dragged()));
        let shift = ui.input(|i| i.modifiers.shift);

        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
                if let Some(di) = hit_device(net, o) {
                    let id = net.devices[di].id.clone();
                    if shift {
                        self.link_drag = Some(id);
                    } else if self.tool == Tool::Select {
                        let wp = self.view.to_world(canvas_rect, o);
                        let off = vec2(wp.x - net.devices[di].x as f32, wp.y - net.devices[di].y as f32);
                        self.sel = Sel::Device(id.clone());
                        self.drag = Some((id, off));
                    }
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some((id, off)), Some(p)) = (&self.drag, ptr) {
                let wp = self.view.to_world(canvas_rect, p);
                let np = canvas::snap(pos2(wp.x - off.x, wp.y - off.y));
                if let Some(i) = net.device_index(id) {
                    let (nx, ny) = (np.x as i32, np.y as i32);
                    if net.devices[i].x != nx || net.devices[i].y != ny {
                        net.devices[i].x = nx;
                        net.devices[i].y = ny;
                        changed = true;
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        if resp.drag_stopped() {
            if let Some(a) = self.link_drag.take() {
                let p = ui.input(|i| i.pointer.latest_pos());
                if let Some(di) = p.and_then(|p| hit_device(net, p)) {
                    let b = net.devices[di].id.clone();
                    if net.add_link(&a, &b) {
                        self.sel = Sel::Link(net.links.len() - 1);
                        changed = true;
                    }
                }
            }
            self.drag = None;
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            let p = resp.interact_pointer_pos();
            let hd = p.and_then(|p| hit_device(net, p));
            match self.tool {
                Tool::Select => {
                    if let Some(di) = hd {
                        self.sel = Sel::Device(net.devices[di].id.clone());
                    } else if let Some(li) = p.and_then(|p| hit_link(net, p)) {
                        self.sel = Sel::Link(li);
                    } else {
                        self.sel = Sel::None;
                    }
                }
                Tool::Link => {
                    if let Some(di) = hd {
                        let id = net.devices[di].id.clone();
                        match self.link_from.take() {
                            None => self.link_from = Some(id),
                            Some(a) => {
                                if net.add_link(&a, &id) {
                                    self.sel = Sel::Link(net.links.len() - 1);
                                    changed = true;
                                }
                            }
                        }
                    } else {
                        self.link_from = None;
                    }
                }
                Tool::Ping => {
                    if let Some(di) = hd {
                        let id = net.devices[di].id.clone();
                        match self.ping_from.take() {
                            None => self.ping_from = Some(id),
                            Some(a) if a != id => self.start_ping(net, &a, &id, now),
                            Some(_) => {}
                        }
                    } else {
                        self.ping_from = None;
                    }
                }
            }
        }
        if self.drag.is_none() && self.link_drag.is_none() {
            self.view.handle_input(ui, canvas_rect, &resp, embedded);
        }

        // Keyboard (only while the canvas has focus)
        if resp.has_focus() {
            let (del, esc, kv, kl, kp, kf) = ui.input(|i| {
                let free = !i.modifiers.command && !i.modifiers.alt;
                (
                    free && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)),
                    i.key_pressed(Key::Escape),
                    free && i.key_pressed(Key::V),
                    free && i.key_pressed(Key::L),
                    free && i.key_pressed(Key::P),
                    free && i.key_pressed(Key::F),
                )
            });
            if del {
                changed |= self.delete_selection(net);
            }
            if esc {
                if self.link_from.is_some() || self.ping_from.is_some() || self.link_drag.is_some() {
                    self.link_from = None;
                    self.ping_from = None;
                    self.link_drag = None;
                } else if self.sel != Sel::None {
                    self.sel = Sel::None;
                } else {
                    self.tool = Tool::Select;
                }
            }
            if kv {
                self.set_tool(Tool::Select);
            }
            if kl {
                self.set_tool(Tool::Link);
            }
            if kp {
                self.set_tool(Tool::Ping);
            }
            if kf {
                if let Some(b) = world_bounds(net) {
                    self.view.fit(canvas_rect, b);
                }
            }
        }

        // ---- Draw canvas ----
        let view = self.view;
        let to_s = |d: &Device| view.to_screen(canvas_rect, pos2(d.x as f32, d.y as f32));
        let card_of = |d: &Device| Rect::from_center_size(to_s(d), vec2(CARD_W, CARD_H) * view.zoom);
        let cp = ui.painter_at(canvas_rect);
        canvas::grid(ui, canvas_rect, &view, &c);
        let z = view.zoom;
        let hovered_dev = ptr.and_then(|p| hit_device(net, p));
        let hovered_link = if hovered_dev.is_none() && self.tool == Tool::Select { ptr.and_then(|p| hit_link(net, p)) } else { None };
        if hovered_dev.is_some() && self.drag.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let font_ui = |s: f32| FontId::new(s, FontFamily::Proportional);
        let font_mono = |s: f32| FontId::new(s, FontFamily::Monospace);

        // links
        for (i, l) in net.links.iter().enumerate() {
            let (Some(a), Some(b)) = (net.device_index(&l.a), net.device_index(&l.b)) else { continue };
            let (pa, pb) = (to_s(&net.devices[a]), to_s(&net.devices[b]));
            let selected = self.sel == Sel::Link(i);
            let (col, w) = if selected {
                (c.selected, 2.5)
            } else if hovered_link == Some(i) {
                (c.muted, 2.0)
            } else {
                (c.line, 1.5)
            };
            cp.line_segment([pa, pb], Stroke::new((w * z.max(0.7)).max(1.0), col));
            if let Some(lb) = l.label.as_deref().filter(|s| !s.is_empty()) {
                if z > 0.45 {
                    let g = cp.layout_no_wrap(lb.to_string(), font_mono(10.0 * z.clamp(0.8, 1.3)), c.muted);
                    let r = Align2::CENTER_CENTER.anchor_size(pa.lerp(pb, 0.5), g.size());
                    cp.rect_filled(r.expand(3.0), 3.0, c.bg);
                    cp.galley(r.min, g, c.muted);
                }
            }
        }
        // link drag preview
        if let (Some(id), Some(p)) = (&self.link_drag, ui.input(|i| i.pointer.latest_pos())) {
            if let Some(d) = net.device_index(id).map(|i| &net.devices[i]) {
                cp.line_segment([to_s(d), p], Stroke::new(2.0, c.accent));
                if let Some(di) = hit_device(net, p) {
                    cp.rect_stroke(card_of(&net.devices[di]).expand(3.0), 12.0 * z, Stroke::new(2.0, c.accent), StrokeKind::Outside);
                }
            }
        }
        // link tool rubber band
        if let (Tool::Link, Some(id)) = (self.tool, &self.link_from) {
            if let (Some(i), Some(p)) = (net.device_index(id), ptr) {
                cp.line_segment([to_s(&net.devices[i]), p], Stroke::new(1.5, c.accent.gamma_multiply(0.7)));
            }
        }

        // devices
        let cull = canvas_rect.expand(60.0);
        for (i, d) in net.devices.iter().enumerate() {
            let card = card_of(d);
            if !card.intersects(cull) {
                continue;
            }
            let accent = match d.kind {
                DevKind::Router => Some(c.accent),
                DevKind::Switch => Some(c.info),
                DevKind::Firewall => Some(c.warn),
                _ => None,
            };
            let fill = accent.map_or(c.node, |a| c.node.lerp_to_gamma(a, 0.07));
            let selected = self.sel == Sel::Device(d.id.clone());
            let radius = (10.0 * z).round().clamp(2.0, 30.0) as u8;
            cp.rect_filled(card, radius, fill);
            let stroke = if selected {
                Stroke::new(2.0, c.selected)
            } else if self.link_from.as_deref() == Some(&d.id) {
                Stroke::new(2.0, c.accent)
            } else if self.ping_from.as_deref() == Some(&d.id) {
                Stroke::new(2.0, c.info)
            } else if hovered_dev == Some(i) {
                Stroke::new(1.5, c.muted)
            } else {
                Stroke::new(1.0, c.node_stroke)
            };
            cp.rect_stroke(card, radius, stroke, StrokeKind::Inside);
            let icon_col = accent.unwrap_or(c.text);
            draw_icon(&cp, d.kind, card.center() - vec2(0.0, 9.0 * z), z, icon_col, fill);
            if z > 0.4 {
                cp.text(card.center() + vec2(0.0, 21.0 * z), Align2::CENTER_CENTER, trunc(d.name(), 13), font_ui((11.5 * z).max(8.0)), c.text);
            }
            if z > 0.55 {
                if let Some(ip) = d.ip.as_deref().filter(|s| !s.is_empty()) {
                    let ok = Ip::parse(ip).is_some();
                    let g = cp.layout_no_wrap(trunc(ip, 20), font_mono((9.5 * z).max(8.0)), if ok { c.muted } else { c.bad });
                    let r = Align2::CENTER_CENTER.anchor_size(pos2(card.center().x, card.max.y + 9.0 * z), g.size());
                    cp.rect_filled(r.expand2(vec2(3.0, 0.0)), 3.0, c.bg);
                    cp.galley(r.min, g, c.muted);
                }
            }
        }

        // failure flashes
        for (id, t0) in &self.flashes {
            if let Some(d) = net.device_index(id).map(|i| &net.devices[i]) {
                let e = (now - t0) as f32;
                let a = (1.0 - e / 0.9).clamp(0.0, 1.0);
                let blink = if ((e * 6.0) as i32) % 2 == 0 { 1.0 } else { 0.4 };
                let card = card_of(d);
                let radius = (10.0 * z).round().clamp(2.0, 30.0) as u8;
                cp.rect_filled(card, radius, c.bad.gamma_multiply(0.35 * a * blink));
                cp.rect_stroke(card, radius, Stroke::new(2.0, c.bad.gamma_multiply(a.max(0.2))), StrokeKind::Inside);
            }
        }

        // packets: pulses first, then dots
        let pos_of = |id: &str| net.device_index(id).map(|i| to_s(&net.devices[i]));
        for p in &self.packets {
            if now < p.start {
                continue;
            }
            let col = if p.reply { c.good } else { c.info };
            for (k, id) in p.path.iter().enumerate() {
                let e = now - (p.start + k as f64 * HOP);
                if (0.0..0.45).contains(&e) {
                    if let Some(i) = net.device_index(id) {
                        let f = (e / 0.45) as f32;
                        let card = card_of(&net.devices[i]).expand(f * 10.0 * z);
                        let radius = (10.0 * z + f * 8.0 * z).round().clamp(2.0, 60.0) as u8;
                        cp.rect_stroke(card, radius, Stroke::new(2.0, col.gamma_multiply(1.0 - f)), StrokeKind::Outside);
                    }
                }
            }
        }
        for p in &self.packets {
            let n = p.hops();
            let t = (now - p.start) / HOP;
            if n == 0 || t < 0.0 || t > n as f64 {
                continue;
            }
            let k = (t.floor() as usize).min(n - 1);
            let f = ease(t - k as f64) as f32;
            let (Some(a), Some(b)) = (pos_of(&p.path[k]), pos_of(&p.path[k + 1])) else { continue };
            let pos = a.lerp(b, f);
            let col = if p.reply { c.good } else { c.info };
            cp.circle_filled(pos, 13.0 * z.max(0.6), col.gamma_multiply(0.10));
            cp.circle_filled(pos, 8.5 * z.max(0.6), col.gamma_multiply(0.28));
            cp.circle_filled(pos, 5.0 * z.max(0.6), col);
        }

        // hint
        let hint = match (self.tool, &self.link_from, &self.ping_from) {
            (Tool::Link, None, _) => Some("Link: click the first device"),
            (Tool::Link, Some(_), _) => Some("Link: click the second device (Esc cancels)"),
            (Tool::Ping, _, None) => Some("Ping: click the source device"),
            (Tool::Ping, _, Some(_)) => Some("Ping: click the destination device (Esc cancels)"),
            _ => None,
        };
        if let Some(h) = hint {
            cp.text(canvas_rect.min + vec2(12.0, 12.0), Align2::LEFT_TOP, h, font_ui(12.0), c.muted);
        }
        if net.devices.is_empty() {
            cp.text(
                canvas_rect.center(),
                Align2::CENTER_CENTER,
                "Empty network. Add a device from the toolbar.",
                font_ui(13.0),
                c.muted,
            );
        }

        // log strip
        if !self.log.is_empty() {
            let shown = self.log.len().min(5);
            let lh = 15.0;
            let strip = Rect::from_min_max(pos2(canvas_rect.min.x, canvas_rect.max.y - (shown as f32 * lh + 10.0)), canvas_rect.max);
            cp.rect_filled(strip, 0.0, c.bg.gamma_multiply(0.88));
            cp.line_segment([strip.left_top(), strip.right_top()], canvas::thin(c.grid));
            for (i, l) in self.log[self.log.len() - shown..].iter().enumerate() {
                let col = match l.tone {
                    Tone::Info => c.muted,
                    Tone::Good => c.good,
                    Tone::Bad => c.bad,
                };
                cp.text(pos2(strip.min.x + 12.0, strip.min.y + 6.0 + i as f32 * lh), Align2::LEFT_TOP, &l.text, font_mono(11.0), col);
            }
        }
        cp.rect_stroke(canvas_rect, 0.0, canvas::thin(c.grid), StrokeKind::Inside);

        // ---- Toolbar ----
        painter.rect_filled(tb_rect, 0.0, c.panel);
        painter.line_segment([tb_rect.left_bottom(), tb_rect.right_bottom()], canvas::thin(c.grid));
        let has_sel = self.sel != Sel::None;
        let mut act: Option<Item> = None;
        for (i, rel) in &placed {
            let it = items[*i];
            let r = rel.translate(full.min.to_vec2());
            if it == Item::Sep {
                painter.line_segment([r.center_top() + vec2(0.0, 6.0), r.center_bottom() - vec2(0.0, 6.0)], canvas::thin(c.grid));
                continue;
            }
            let enabled = it != Item::Delete || has_sel;
            let tr = ui.interact(r, ui.scope_id().with(("net_tb", *i)), Sense::click());
            let active = matches!(it, Item::Tool(t) if t == self.tool);
            if active {
                painter.rect_filled(r, 6.0, c.text.gamma_multiply(0.14));
            } else if tr.hovered() && enabled {
                painter.rect_filled(r, 6.0, c.text.gamma_multiply(0.08));
            }
            let col = if enabled { c.text } else { c.muted.gamma_multiply(0.5) };
            match it {
                Item::Tool(t) => {
                    tool_glyph(&painter, t, pos2(r.min.x + 15.0, r.center().y), col);
                    let name = match t {
                        Tool::Select => "Select",
                        Tool::Link => "Link",
                        Tool::Ping => "Ping",
                    };
                    painter.text(pos2(r.min.x + 29.0, r.center().y), Align2::LEFT_CENTER, name, FontId::new(12.5, theme::semibold()), col);
                }
                Item::Add(k) => draw_icon(&painter, k, r.center(), 0.6, col, if active { c.bg } else { c.panel }),
                Item::Fit | Item::Delete | Item::Clear => {
                    let name = match it {
                        Item::Fit => "Fit",
                        Item::Delete => "Delete",
                        _ => "Clear",
                    };
                    let col = if it == Item::Delete && enabled { c.bad } else { col };
                    painter.text(r.center(), Align2::CENTER_CENTER, name, FontId::new(12.5, FontFamily::Proportional), col);
                }
                Item::Sep => {}
            }
            let tip = match it {
                Item::Tool(Tool::Select) => "Select and move (V). Shift+drag from a device to link".to_string(),
                Item::Tool(Tool::Link) => "Link two devices (L)".to_string(),
                Item::Tool(Tool::Ping) => "Ping between two devices (P)".to_string(),
                Item::Add(k) => format!("Add {}", k.title().to_lowercase()),
                Item::Fit => "Fit view (F)".to_string(),
                Item::Delete => "Delete selection (Del)".to_string(),
                Item::Clear => "Clear packets".to_string(),
                Item::Sep => String::new(),
            };
            let tr = tr.on_hover_text(tip);
            if tr.clicked() && enabled {
                act = Some(it);
            }
        }
        if let Some(it) = act {
            match it {
                Item::Tool(t) => self.set_tool(t),
                Item::Add(k) => {
                    self.add_device(net, k, canvas_rect);
                    changed = true;
                }
                Item::Fit => {
                    if let Some(b) = world_bounds(net) {
                        self.view.fit(canvas_rect, b);
                    }
                }
                Item::Delete => changed |= self.delete_selection(net),
                Item::Clear => {
                    self.packets.clear();
                    self.flashes.clear();
                }
                Item::Sep => {}
            }
        }

        // ---- Properties ----
        if let Some(pr) = panel_rect {
            changed |= self.props(ui, pr, net, &c);
        }
        if (self.sel != Sel::None) != panel_rect.is_some() {
            ui.ctx().request_repaint();
        }

        if self.animating() {
            ui.ctx().request_repaint();
        }
        changed
    }

    fn props(&mut self, ui: &mut Ui, rect: Rect, net: &mut Network, c: &Colors) -> bool {
        let mut changed = false;
        ui.painter().rect_filled(rect, 0.0, c.panel);
        ui.painter().line_segment([rect.left_top(), rect.left_bottom()], canvas::thin(c.grid));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(14.0, 12.0))).layout(Layout::top_down(Align::Min)));
        ui.set_clip_rect(rect);
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let w = ui.available_width();
        let cap = |ui: &mut Ui, s: &str| {
            ui.add_space(2.0);
            ui.label(egui::RichText::new(s).size(11.0).color(c.muted));
        };

        match self.sel.clone() {
            Sel::None => {}
            Sel::Device(id) => {
                let Some(idx) = net.device_index(&id) else { return false };
                let key = format!("d:{id}");
                if self.buf.key != key {
                    let d = &net.devices[idx];
                    self.buf = PropBuf {
                        key,
                        id: id.clone(),
                        label: d.label.clone().unwrap_or_default(),
                        ip: d.ip.clone().unwrap_or_default(),
                    };
                }
                ui.label(egui::RichText::new("Device").font(FontId::new(14.0, theme::semibold())));
                cap(ui, "ID");
                let r = ui.add(egui::TextEdit::singleline(&mut self.buf.id).desired_width(w).font(egui::TextStyle::Monospace));
                if r.changed() {
                    let new = self.buf.id.clone();
                    if valid_id(&new) && (new == id || net.device_index(&new).is_none()) && new != id {
                        net.rename_device(&id, &new);
                        for p in &mut self.packets {
                            for s in &mut p.path {
                                if *s == id {
                                    *s = new.clone();
                                }
                            }
                        }
                        for (s, _) in &mut self.flashes {
                            if *s == id {
                                *s = new.clone();
                            }
                        }
                        self.sel = Sel::Device(new.clone());
                        self.buf.key = format!("d:{new}");
                        changed = true;
                    }
                }
                let typed = self.buf.id.clone();
                if typed != id {
                    let msg = if !valid_id(&typed) {
                        "Use letters, digits, _ and - only"
                    } else {
                        "This ID is already used"
                    };
                    ui.label(egui::RichText::new(msg).size(11.5).color(c.bad));
                }
                cap(ui, "Type");
                let mut kind = net.devices[idx].kind;
                egui::ComboBox::from_id_salt("net_kind").selected_text(kind.title()).width(w).show_ui(ui, |ui| {
                    for k in ALL_KINDS {
                        ui.selectable_value(&mut kind, k, k.title());
                    }
                });
                if kind != net.devices[idx].kind {
                    net.devices[idx].kind = kind;
                    changed = true;
                }
                cap(ui, "Label");
                let r = ui.add(egui::TextEdit::singleline(&mut self.buf.label).desired_width(w).hint_text(id.as_str()));
                if r.changed() {
                    net.devices[idx].label = if self.buf.label.is_empty() { None } else { Some(self.buf.label.clone()) };
                    changed = true;
                }
                cap(ui, "IP / prefix");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.buf.ip)
                        .desired_width(w)
                        .hint_text("192.168.1.10/24")
                        .font(egui::TextStyle::Monospace),
                );
                let typed_ip = self.buf.ip.trim().to_string();
                let parsed = Ip::parse(&typed_ip);
                if r.changed() {
                    if typed_ip.is_empty() {
                        net.devices[idx].ip = None;
                        changed = true;
                    } else if parsed.is_some() {
                        net.devices[idx].ip = Some(typed_ip.clone());
                        changed = true;
                    }
                }
                if !typed_ip.is_empty() {
                    match parsed {
                        Some(ip) => {
                            ui.label(
                                egui::RichText::new(format!("network {}  mask {}", fmt_addr(ip.network()), fmt_addr(ip.mask())))
                                    .font(FontId::new(10.5, FontFamily::Monospace))
                                    .color(c.muted),
                            );
                        }
                        None => {
                            ui.label(egui::RichText::new("Expected a.b.c.d/prefix, like 10.0.0.5/24").size(11.5).color(c.bad));
                        }
                    }
                }
                ui.add_space(8.0);
                if ui.add(egui::Button::new(egui::RichText::new("Delete device").color(c.bad))).clicked() {
                    changed |= self.delete_selection(net);
                }
            }
            Sel::Link(i) => {
                if i >= net.links.len() {
                    return false;
                }
                let key = format!("l:{i}");
                if self.buf.key != key {
                    self.buf = PropBuf { key, label: net.links[i].label.clone().unwrap_or_default(), ..Default::default() };
                }
                ui.label(egui::RichText::new("Link").font(FontId::new(14.0, theme::semibold())));
                cap(ui, "Endpoints");
                ui.label(
                    egui::RichText::new(format!("{}  —  {}", net.links[i].a, net.links[i].b))
                        .font(FontId::new(12.5, FontFamily::Monospace)),
                );
                cap(ui, "Label");
                let r = ui.add(egui::TextEdit::singleline(&mut self.buf.label).desired_width(w).hint_text("Gi0/1"));
                if r.changed() {
                    net.links[i].label = if self.buf.label.is_empty() { None } else { Some(self.buf.label.clone()) };
                    changed = true;
                }
                ui.add_space(8.0);
                if ui.add(egui::Button::new(egui::RichText::new("Delete link").color(c.bad))).clicked() {
                    changed |= self.delete_selection(net);
                }
            }
        }
        changed
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_round_trips() {
        let n = parse(TEMPLATE);
        assert_eq!(n.devices.len(), 6);
        assert_eq!(n.links.len(), 5);
        assert_eq!(serialize(&n), TEMPLATE);
        assert_eq!(parse(&serialize(&n)), n);
    }

    #[test]
    fn keeps_unknown_lines_and_comments() {
        let src = "# top\n\ndevice A pc 10 20 ip=10.0.0.1/24 label=\"My \\\"PC\\\"\" color=red\ndevice B toaster 1 2\nfrobnicate now\n# links\nlink A B\nlink A A label=\"x y\"\n\n# end\n\n\n";
        let n = parse(src);
        assert_eq!(n.devices.len(), 1);
        assert_eq!(n.devices[0].label.as_deref(), Some("My \"PC\""));
        let out = serialize(&n);
        assert!(out.contains("device B toaster 1 2"));
        assert!(out.contains("frobnicate now"));
        assert!(out.contains("color=red"));
        assert!(out.contains("# links"));
        assert!(!out.ends_with('\n'));
        assert_eq!(parse(&out), n);
        assert_eq!(serialize(&parse(&out)), out);
    }

    #[test]
    fn tolerant_input() {
        let n = parse("device   R1   router  5   6   label=\"Core  router\"\r\nlink  R1   R1\r\nlink R1\r\n");
        assert_eq!(n.devices[0].label.as_deref(), Some("Core  router"));
        assert_eq!(n.links.len(), 1);
        assert!(serialize(&n).contains("link R1"));
        // never panics
        for s in ["", "device", "device a b", "link", "\"", "device A pc 99999999999 1", "label=\"", "device A pc 1 1 ip"] {
            let n = parse(s);
            let _ = serialize(&n);
        }
        assert_eq!(serialize(&parse("")), "");
    }

    #[test]
    fn duplicate_ids_are_kept_verbatim() {
        let n = parse("device A pc 0 0\ndevice A pc 5 5");
        assert_eq!(n.devices.len(), 1);
        assert_eq!(serialize(&n), "device A pc 0 0\ndevice A pc 5 5");
    }

    #[test]
    fn ip_parsing_and_subnets() {
        let a = Ip::parse("192.168.1.10/24").unwrap();
        assert_eq!(fmt_addr(a.network()), "192.168.1.0");
        assert_eq!(fmt_addr(a.mask()), "255.255.255.0");
        assert!(Ip::parse("192.168.1.10").is_none());
        assert!(Ip::parse("192.168.1.256/24").is_none());
        assert!(Ip::parse("192.168.1/24").is_none());
        assert!(Ip::parse("1.2.3.4/33").is_none());
        assert!(Ip::parse("1.2.3.4/").is_none());
        assert!(Ip::parse("+1.2.3.4/8").is_none());
        assert_eq!(Ip::parse("0.0.0.0/0").unwrap().mask(), 0);
        let b = Ip::parse("192.168.1.99/24").unwrap();
        let c = Ip::parse("192.168.2.1/24").unwrap();
        assert!(same_subnet(a, b));
        assert!(!same_subnet(a, c));
        assert!(same_subnet(Ip::parse("10.0.0.1/8").unwrap(), Ip::parse("10.9.9.9/8").unwrap()));
    }

    #[test]
    fn routes_through_switch() {
        let n = parse(TEMPLATE);
        assert_eq!(route(&n, "PC1", "SRV1").unwrap(), vec!["PC1", "SW1", "SRV1"]);
    }

    #[test]
    fn router_needed_across_subnets() {
        let n = parse(
            "device A pc 0 0 ip=10.0.0.2/24\ndevice SW switch 0 0\ndevice B pc 0 0 ip=10.0.1.2/24\nlink A SW\nlink SW B",
        );
        assert_eq!(route(&n, "A", "B").unwrap_err(), "different subnets need a router");
        let n = parse(
            "device A pc 0 0 ip=10.0.0.2/24\ndevice SW switch 0 0\ndevice R router 0 0\ndevice B pc 0 0 ip=10.0.1.2/24\nlink A SW\nlink SW R\nlink R B",
        );
        assert_eq!(route(&n, "A", "B").unwrap(), vec!["A", "SW", "R", "B"]);
        // a router off to the side does not help unless the path goes through it
        let n = parse("device A pc 0 0 ip=10.0.0.2/24\ndevice B pc 0 0 ip=10.0.1.2/24\nlink A B");
        assert!(route(&n, "A", "B").is_err());
    }

    #[test]
    fn no_path_through_a_pc() {
        let n = parse("device A pc 0 0\ndevice M pc 0 0\ndevice B pc 0 0\nlink A M\nlink M B");
        assert_eq!(route(&n, "A", "B").unwrap_err(), "no path");
        assert_eq!(route(&n, "A", "M").unwrap(), vec!["A", "M"]);
        assert_eq!(route(&n, "A", "Z").unwrap_err(), "no path");
    }

    #[test]
    fn delete_and_links() {
        let mut n = parse("device A pc 0 0\ndevice B pc 0 0\n# c\nlink A B");
        assert!(!n.add_link("A", "B"));
        assert!(!n.add_link("A", "A"));
        assert!(n.remove_device("A"));
        assert!(n.links.is_empty());
        assert_eq!(serialize(&n), "device B pc 0 0\n# c");
    }
}
