//! Database diagram: text format, SQL export and the interactive editor.
//!
//! Text format (one block per note, fenced as ```db):
//! ```text
//! # comments are kept as they are
//! table users 40 40
//!   id int pk
//!   team_id int null fk=teams.id
//! ```

use super::canvas::{self, Colors, View};
use crate::theme::{self, Theme};
use egui::epaint::CubicBezierShape;
use egui::{
    pos2, vec2, Align, Align2, Button, Color32, ComboBox, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Modifiers,
    Painter, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};

// ───────────────────────────── model ─────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub name: String,
    pub ty: String,
    pub pk: bool,
    pub unique: bool,
    pub null: bool,
    /// (table, column)
    pub fk: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub cols: Vec<Column>,
    /// Indented lines inside this table that did not parse, kept verbatim.
    pub extra: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    pub tables: Vec<Table>,
    /// Lines outside tables that did not parse (comments, junk), kept verbatim.
    /// The number says how many tables come before the line.
    pub extra: Vec<(usize, String)>,
}

pub const TEMPLATE: &str = "\
# Drag tables to move them, drag a column's dot onto another column to link
table teams 40 40
  id int pk
  name text
table users 360 40
  id int pk
  email varchar(255) unique
  team_id int null fk=teams.id
table posts 680 40
  id int pk
  author_id int fk=users.id
  title text
  created_at timestamp";

fn is_indented(line: &str) -> bool {
    line.starts_with(' ') || line.starts_with('\t')
}

fn parse_coord(s: &str) -> Option<i32> {
    if let Ok(v) = s.parse::<i32>() {
        return Some(v);
    }
    let f: f64 = s.parse().ok()?;
    if f.is_finite() && f.abs() < 1.0e7 { Some(f.round() as i32) } else { None }
}

fn parse_table_line(line: &str, index: usize) -> Option<Table> {
    let mut it = line.split_whitespace();
    if !it.next()?.eq_ignore_ascii_case("table") {
        return None;
    }
    let name = it.next()?.to_string();
    let rest: Vec<&str> = it.collect();
    let (x, y) = match rest.len() {
        0 => (40 + 320 * (index % 3) as i32, 40 + 260 * (index / 3) as i32),
        2 => (parse_coord(rest[0])?, parse_coord(rest[1])?),
        _ => return None,
    };
    Some(Table { name, x, y, cols: Vec::new(), extra: Vec::new() })
}

fn parse_column_line(line: &str) -> Option<Column> {
    let mut it = line.split_whitespace();
    let name = it.next()?.to_string();
    let ty = it.next()?.to_string();
    if name.starts_with('#') {
        return None;
    }
    let mut c = Column { name, ty, ..Default::default() };
    for flag in it {
        let lower = flag.to_lowercase();
        match lower.as_str() {
            "pk" => c.pk = true,
            "unique" => c.unique = true,
            "null" => c.null = true,
            _ => {
                let rest = lower.strip_prefix("fk=")?;
                // keep original case of the target
                let orig = &flag[3..];
                let _ = rest;
                let (t, col) = orig.split_once('.')?;
                if t.is_empty() || col.is_empty() {
                    return None;
                }
                c.fk = Some((t.to_string(), col.to_string()));
            }
        }
    }
    Some(c)
}

pub fn parse(src: &str) -> Schema {
    let mut s = Schema::default();
    let mut in_table = false;
    for raw in src.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        if is_indented(line) {
            if in_table && let Some(t) = s.tables.last_mut() {
                match parse_column_line(line.trim()) {
                    Some(c) => t.cols.push(c),
                    None => t.extra.push(line.to_string()),
                }
            } else {
                s.extra.push((s.tables.len(), line.to_string()));
            }
        } else if let Some(t) = parse_table_line(line.trim(), s.tables.len()) {
            s.tables.push(t);
            in_table = true;
        } else {
            if !line.trim_start().starts_with('#') {
                in_table = false;
            }
            s.extra.push((s.tables.len(), line.to_string()));
        }
    }
    s
}

pub fn serialize(s: &Schema) -> String {
    let mut out: Vec<String> = Vec::new();
    for i in 0..=s.tables.len() {
        for (at, line) in &s.extra {
            if *at == i || (i == s.tables.len() && *at > i) {
                out.push(line.clone());
            }
        }
        if let Some(t) = s.tables.get(i) {
            out.push(format!("table {} {} {}", t.name, t.x, t.y));
            for c in &t.cols {
                let mut l = format!("  {} {}", c.name, c.ty);
                if c.pk {
                    l.push_str(" pk");
                }
                if c.unique {
                    l.push_str(" unique");
                }
                if c.null {
                    l.push_str(" null");
                }
                if let Some((t, col)) = &c.fk {
                    l.push_str(&format!(" fk={t}.{col}"));
                }
                out.push(l);
            }
            out.extend(t.extra.iter().cloned());
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

// ───────────────────────────── helpers on the schema ─────────────────────────────

fn find_table(s: &Schema, name: &str) -> Option<usize> {
    s.tables.iter().position(|t| t.name == name)
}

/// Resolve a foreign key to (table index, column index).
fn resolve_fk(s: &Schema, fk: &(String, String)) -> Option<(usize, usize)> {
    let ti = find_table(s, &fk.0)?;
    let ci = s.tables[ti].cols.iter().position(|c| c.name == fk.1)?;
    Some((ti, ci))
}

/// Rename a table and update every fk that points at it.
pub fn rename_table(s: &mut Schema, idx: usize, new: &str) {
    let Some(old) = s.tables.get(idx).map(|t| t.name.clone()) else { return };
    for t in &mut s.tables {
        for c in &mut t.cols {
            if let Some((ft, _)) = &mut c.fk
                && *ft == old
            {
                *ft = new.to_string();
            }
        }
    }
    s.tables[idx].name = new.to_string();
}

/// Rename a column and update every fk that points at it.
pub fn rename_column(s: &mut Schema, ti: usize, ci: usize, new: &str) {
    let Some(table) = s.tables.get(ti) else { return };
    let Some(old) = table.cols.get(ci).map(|c| c.name.clone()) else { return };
    let tname = table.name.clone();
    for t in &mut s.tables {
        for c in &mut t.cols {
            if let Some((ft, fc)) = &mut c.fk
                && *ft == tname
                && *fc == old
            {
                *fc = new.to_string();
            }
        }
    }
    s.tables[ti].cols[ci].name = new.to_string();
}

fn remove_table(s: &mut Schema, idx: usize) {
    if idx >= s.tables.len() {
        return;
    }
    s.tables.remove(idx);
    for (at, _) in &mut s.extra {
        if *at > idx {
            *at -= 1;
        }
    }
}

fn name_error(s: &Schema, idx: usize, name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Name can't be empty");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Some("Letters, digits and _ only");
    }
    let clash = s.tables.iter().enumerate().any(|(i, t)| i != idx && t.name.eq_ignore_ascii_case(name));
    if clash { Some("A table with this name exists") } else { None }
}

fn unique_table_name(s: &Schema) -> String {
    let mut n = s.tables.len() + 1;
    loop {
        let name = format!("table_{n}");
        if find_table(s, &name).is_none() {
            return name;
        }
        n += 1;
    }
}

fn unique_column_name(t: &Table) -> String {
    let mut n = t.cols.len() + 1;
    loop {
        let name = format!("col_{n}");
        if !t.cols.iter().any(|c| c.name == name) {
            return name;
        }
        n += 1;
    }
}

fn new_table(s: &Schema, x: i32, y: i32) -> Table {
    Table {
        name: unique_table_name(s),
        x,
        y,
        cols: vec![Column { name: "id".into(), ty: "int".into(), pk: true, ..Default::default() }],
        extra: Vec::new(),
    }
}

/// Tables a given table depends on (other tables only, existing only).
fn deps(s: &Schema, i: usize) -> Vec<usize> {
    let mut d = Vec::new();
    for c in &s.tables[i].cols {
        if let Some(fk) = &c.fk
            && let Some((ti, _)) = resolve_fk(s, fk)
            && ti != i
            && !d.contains(&ti)
        {
            d.push(ti);
        }
    }
    d
}

// ───────────────────────────── SQL ─────────────────────────────

fn ident(name: &str) -> String {
    const RESERVED: [&str; 24] = [
        "user", "order", "group", "table", "select", "from", "where", "index", "key", "primary", "references", "check",
        "default", "column", "constraint", "unique", "foreign", "limit", "offset", "values", "analyze", "desc", "asc",
        "create",
    ];
    let mut chars = name.chars();
    let simple = match chars.next() {
        Some(f) => (f.is_ascii_lowercase() || f == '_') && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        None => false,
    };
    if simple && !RESERVED.contains(&name) { name.to_string() } else { format!("\"{}\"", name.replace('"', "\"\"")) }
}

pub fn to_sql(s: &Schema) -> String {
    // referenced tables first, original order on cycles
    let n = s.tables.len();
    let dep: Vec<Vec<usize>> = (0..n).map(|i| deps(s, i)).collect();
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n)
    ;
    while order.len() < n {
        let next = (0..n).find(|&i| !done[i] && dep[i].iter().all(|&d| done[d])).or_else(|| (0..n).find(|&i| !done[i]));
        let Some(i) = next else { break };
        done[i] = true;
        order.push(i);
    }
    let mut blocks = Vec::new();
    for i in order {
        let t = &s.tables[i];
        let mut items: Vec<String> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for c in &t.cols {
            let mut l = format!("  {} {}", ident(&c.name), c.ty);
            if !c.null {
                l.push_str(" NOT NULL");
            }
            if c.unique {
                l.push_str(" UNIQUE");
            }
            items.push(l);
        }
        let pks: Vec<String> = t.cols.iter().filter(|c| c.pk).map(|c| ident(&c.name)).collect();
        if !pks.is_empty() {
            items.push(format!("  PRIMARY KEY ({})", pks.join(", ")));
        }
        for c in &t.cols {
            if let Some(fk) = &c.fk {
                if resolve_fk(s, fk).is_some() {
                    items.push(format!("  FOREIGN KEY ({}) REFERENCES {}({})", ident(&c.name), ident(&fk.0), ident(&fk.1)));
                } else {
                    notes.push(format!("  -- broken reference: {} -> {}.{}", c.name, fk.0, fk.1));
                }
            }
        }
        let mut b = format!("CREATE TABLE {} (\n", ident(&t.name));
        b.push_str(&items.join(",\n"));
        if !items.is_empty() {
            b.push('\n');
        }
        for n in notes {
            b.push_str(&n);
            b.push('\n');
        }
        b.push_str(");");
        blocks.push(b);
    }
    blocks.join("\n\n")
}

// ───────────────────────────── layout ─────────────────────────────

const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 22.0;
const BODY_PAD: f32 = 6.0;
const MIN_W: f32 = 180.0;
const TOOLBAR_H: f32 = 34.0;
const PANEL_W: f32 = 250.0;
const HANDLE_ZONE: f32 = 18.0;

const PK_W: f32 = 24.0;
const FK_W: f32 = 24.0;
const U_W: f32 = 17.0;
const Q_W: f32 = 13.0;
const BADGE_GAP: f32 = 4.0;

/// World-space geometry of one table card.
#[derive(Clone, Copy, Debug)]
struct Card {
    rect: Rect,
    type_x: f32,
}

fn badge_width(c: &Column) -> f32 {
    let mut w = 0.0;
    if c.pk {
        w += PK_W + BADGE_GAP;
    }
    if c.fk.is_some() {
        w += FK_W + BADGE_GAP;
    }
    if c.unique {
        w += U_W + BADGE_GAP;
    }
    if c.null {
        w += Q_W + BADGE_GAP;
    }
    w
}

fn text_width(painter: &Painter, text: &str, family: egui::FontFamily, size: f32) -> f32 {
    painter.layout_no_wrap(text.to_string(), FontId::new(size, family), Color32::WHITE).size().x
}

fn card_height(t: &Table) -> f32 {
    HEADER_H + ROW_H * t.cols.len().max(1) as f32 + BODY_PAD
}

fn layout(painter: &Painter, s: &Schema) -> Vec<Card> {
    s.tables
        .iter()
        .map(|t| {
            let title = text_width(painter, &t.name, theme::bold(), 13.0) + 28.0;
            let mut name_w: f32 = 0.0;
            let mut type_w: f32 = 0.0;
            let mut badge_w: f32 = 0.0;
            for c in &t.cols {
                name_w = name_w.max(text_width(painter, &c.name, egui::FontFamily::Proportional, 12.0));
                type_w = type_w.max(text_width(painter, &c.ty, egui::FontFamily::Monospace, 11.0));
                badge_w = badge_w.max(badge_width(c));
            }
            let type_x = 10.0 + name_w + 16.0;
            let w = MIN_W.max(title).max(type_x + type_w + 12.0 + badge_w + HANDLE_ZONE + 4.0);
            Card { rect: Rect::from_min_size(pos2(t.x as f32, t.y as f32), vec2(w, card_height(t))), type_x }
        })
        .collect()
}

fn row_center_y(card: &Card, j: usize) -> f32 {
    card.rect.min.y + HEADER_H + ROW_H * (j as f32 + 0.5)
}

fn row_at(card: &Card, ncols: usize, y: f32) -> Option<usize> {
    let r = ((y - card.rect.min.y - HEADER_H) / ROW_H).floor();
    if r >= 0.0 && (r as usize) < ncols { Some(r as usize) } else { None }
}

/// Tidy grid: referenced tables on the left, referencing tables further right.
fn arrange(s: &mut Schema, sizes: &[Vec2]) {
    let n = s.tables.len();
    if n == 0 || sizes.len() != n {
        return;
    }
    let dep: Vec<Vec<usize>> = (0..n).map(|i| deps(s, i)).collect();
    fn level(i: usize, dep: &[Vec<usize>], memo: &mut [Option<usize>], stack: &mut Vec<usize>) -> usize {
        if let Some(l) = memo[i] {
            return l;
        }
        stack.push(i);
        let mut l = 0;
        for &d in &dep[i] {
            if !stack.contains(&d) {
                l = l.max(level(d, dep, memo, stack) + 1);
            }
        }
        stack.pop();
        memo[i] = Some(l);
        l
    }
    let mut memo = vec![None; n];
    let levels: Vec<usize> = (0..n).map(|i| level(i, &dep, &mut memo, &mut Vec::new())).collect();
    let max_level = levels.iter().copied().max().unwrap_or(0);
    let snap10 = |v: f32| ((v / 10.0).round() * 10.0) as i32;
    let mut x = 40.0;
    for l in 0..=max_level {
        let mut y = 40.0;
        let mut col_w: f32 = 0.0;
        for i in (0..n).filter(|&i| levels[i] == l) {
            if y > 40.0 && y + sizes[i].y > 700.0 {
                x += col_w + 80.0;
                y = 40.0;
                col_w = 0.0;
            }
            s.tables[i].x = snap10(x);
            s.tables[i].y = snap10(y);
            y += sizes[i].y + 40.0;
            col_w = col_w.max(sizes[i].x);
        }
        x += col_w + 100.0;
    }
}

// ───────────────────────────── editor ─────────────────────────────

#[derive(Default, Clone, Copy)]
enum Drag {
    #[default]
    None,
    Pan,
    Move { table: usize, start: (i32, i32), origin: Pos2 },
    Link { table: usize, col: usize, ptr: Pos2 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    None,
    Table(usize),
    Handle(usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Add,
    Fit,
    Arrange,
    CopySql,
    Delete,
    Deselect,
}

#[derive(Clone, Copy, PartialEq)]
enum ColOp {
    Up,
    Down,
    Delete,
}

#[derive(Default)]
pub struct DbEditor {
    view: View,
    selected: Option<usize>,
    drag: Drag,
    toast_until: f64,
    fitted: bool,
}

const TYPES: [&str; 11] =
    ["int", "bigint", "serial", "text", "varchar(255)", "boolean", "date", "timestamp", "numeric(10,2)", "uuid", "json"];

fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

impl DbEditor {
    /// What is selected, in words, for the AI assistant.
    pub fn selection(&self, schema: &Schema) -> Option<String> {
        self.selected.and_then(|i| schema.tables.get(i)).map(|t| format!("table {}", t.name))
    }

    /// Draw the full editor inside ui's available rect. Returns true when the schema changed.
    pub fn ui(&mut self, ui: &mut Ui, schema: &mut Schema, dark: bool, embedded: bool) -> bool {
        let c = Colors::get(dark);
        let th = Theme::get(dark);
        let mut avail = ui.available_rect_before_wrap();
        if !avail.is_finite() || avail.height() > 6000.0 {
            avail = Rect::from_min_size(avail.min, vec2(avail.width().clamp(200.0, 4000.0), 420.0));
        }
        if avail.width() < 120.0 || avail.height() < 80.0 {
            return false;
        }
        ui.allocate_rect(avail, Sense::hover());
        if self.selected.is_some_and(|i| i >= schema.tables.len()) {
            self.selected = None;
        }
        let mut changed = false;

        let tb_rect = Rect::from_min_size(avail.min, vec2(avail.width(), TOOLBAR_H));
        let body = Rect::from_min_max(pos2(avail.min.x, tb_rect.max.y), avail.max);
        let panel_w = if self.selected.is_some() { PANEL_W.min(body.width() * 0.6) } else { 0.0 };
        let canvas_rect = Rect::from_min_max(body.min, pos2(body.max.x - panel_w, body.max.y));
        let panel_rect = Rect::from_min_max(pos2(canvas_rect.max.x, body.min.y), body.max);

        // toolbar
        let mut action = self.toolbar(ui, schema, tb_rect, &c, &th);
        // canvas
        let (ch, focused) = self.canvas(ui, schema, canvas_rect, &c, dark, embedded);
        changed |= ch;
        if action.is_none() && focused && !ui.ctx().text_edit_focused() {
            action = ui.input_mut(|i| {
                if i.modifiers.command || i.modifiers.alt {
                    None
                } else if i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace) {
                    Some(Action::Delete)
                } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                    Some(Action::Deselect)
                } else if i.consume_key(Modifiers::NONE, Key::F) {
                    Some(Action::Fit)
                } else if i.consume_key(Modifiers::NONE, Key::N) {
                    Some(Action::Add)
                } else {
                    None
                }
            });
        }
        if let Some(a) = action {
            changed |= self.apply(ui, schema, a, canvas_rect);
            ui.ctx().request_repaint();
        }
        // properties
        if self.selected.is_some() {
            changed |= self.panel(ui, schema, panel_rect, &c);
        }
        changed
    }

    fn toolbar(&mut self, ui: &mut Ui, schema: &Schema, rect: Rect, c: &Colors, th: &Theme) -> Option<Action> {
        ui.painter().rect_filled(rect, 0.0, c.panel);
        ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, th.line));
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 2.0))).layout(Layout::left_to_right(Align::Center)));
        child.set_clip_rect(rect);
        child.spacing_mut().item_spacing.x = 2.0;
        let mut action = None;
        let btn = |ui: &mut Ui, label: &str, tip: &str, enabled: bool, color: Color32| -> bool {
            let b = Button::new(RichText::new(label).size(13.0).color(if enabled { color } else { c.muted }))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .min_size(vec2(30.0, 30.0));
            ui.add_enabled(enabled, b).on_hover_text(tip).clicked()
        };
        if btn(&mut child, "Add table", "Add a table (N)", true, c.text) {
            action = Some(Action::Add);
        }
        if btn(&mut child, "Fit view", "Fit all tables (F)", !schema.tables.is_empty(), c.text) {
            action = Some(Action::Fit);
        }
        if btn(&mut child, "Auto-arrange", "Tidy grid by dependency order", !schema.tables.is_empty(), c.text) {
            action = Some(Action::Arrange);
        }
        if btn(&mut child, "Copy SQL", "Copy CREATE TABLE statements", !schema.tables.is_empty(), c.text) {
            action = Some(Action::CopySql);
        }
        if btn(&mut child, "Delete table", "Delete the selected table (Del)", self.selected.is_some(), th.danger) {
            action = Some(Action::Delete);
        }
        let skipped = schema.extra.iter().filter(|(_, l)| !l.trim_start().starts_with('#')).count()
            + schema.tables.iter().map(|t| t.extra.len()).sum::<usize>();
        if skipped > 0 {
            child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{skipped} line{} not understood", if skipped == 1 { "" } else { "s" })).size(11.5).color(c.muted))
                    .on_hover_text("Kept as written in the note");
            });
        }
        action
    }

    fn apply(&mut self, ui: &Ui, schema: &mut Schema, a: Action, canvas_rect: Rect) -> bool {
        match a {
            Action::Deselect => {
                self.selected = None;
                false
            }
            Action::Fit => {
                self.fit(ui, schema, canvas_rect);
                false
            }
            Action::CopySql => {
                ui.ctx().copy_text(to_sql(schema));
                self.toast_until = ui.input(|i| i.time) + 1.5;
                false
            }
            Action::Delete => {
                if let Some(i) = self.selected.take() {
                    remove_table(schema, i);
                    true
                } else {
                    false
                }
            }
            Action::Add => {
                let centre = self.view.to_world(canvas_rect, canvas_rect.center());
                let p = canvas::snap(pos2(centre.x - MIN_W / 2.0, centre.y - 40.0));
                let (mut x, mut y) = (p.x as i32, p.y as i32);
                while schema.tables.iter().any(|t| t.x == x && t.y == y) {
                    x += 30;
                    y += 30;
                }
                let t = new_table(schema, x, y);
                schema.tables.push(t);
                self.selected = Some(schema.tables.len() - 1);
                true
            }
            Action::Arrange => {
                let cards = layout(&ui.painter().clone(), schema);
                let sizes: Vec<Vec2> = cards.iter().map(|c| c.rect.size()).collect();
                let before = schema.clone();
                arrange(schema, &sizes);
                self.fit(ui, schema, canvas_rect);
                *schema != before
            }
        }
    }

    fn fit(&mut self, ui: &Ui, schema: &Schema, canvas_rect: Rect) {
        let cards = layout(ui.painter(), schema);
        let mut it = cards.iter();
        let Some(first) = it.next() else {
            self.view = View::default();
            return;
        };
        let world = it.fold(first.rect, |a, c| a.union(c.rect));
        self.view.fit(canvas_rect, world);
    }

    fn hit(cards: &[Card], schema: &Schema, order: &[usize], p: Pos2) -> Hit {
        for &i in order.iter().rev() {
            let card = &cards[i];
            if card.rect.contains(p) {
                if let Some(j) = row_at(card, schema.tables[i].cols.len(), p.y)
                    && p.x >= card.rect.max.x - HANDLE_ZONE
                {
                    return Hit::Handle(i, j);
                }
                return Hit::Table(i);
            }
        }
        Hit::None
    }

    /// Column a link dropped at `p` would point to.
    fn drop_target(cards: &[Card], schema: &Schema, order: &[usize], p: Pos2, from: (usize, usize)) -> Option<(usize, usize)> {
        let t = match Self::hit(cards, schema, order, p) {
            Hit::Table(t) | Hit::Handle(t, _) => t,
            Hit::None => return None,
        };
        let cols = &schema.tables[t].cols;
        let col = row_at(&cards[t], cols.len(), p.y).or_else(|| cols.iter().position(|c| c.pk)).or(if cols.is_empty() { None } else { Some(0) })?;
        if (t, col) == from { None } else { Some((t, col)) }
    }

    /// Returns (schema changed, canvas has keyboard focus).
    fn canvas(&mut self, ui: &mut Ui, schema: &mut Schema, rect: Rect, c: &Colors, _dark: bool, embedded: bool) -> (bool, bool) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("db-canvas-ui"));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        let ui = &mut child;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, c.bg);
        let id = ui.scope_id().with("db-canvas");
        let bg = ui.interact(rect, id, Sense::click_and_drag());
        let cards = layout(&painter, schema);
        let mut changed = false;

        if !self.fitted && rect.width() > 100.0 {
            self.fitted = true;
            if !schema.tables.is_empty() {
                self.fit(ui, schema, rect);
            }
        }

        // draw order: selected table last (on top)
        let mut order: Vec<usize> = (0..schema.tables.len()).filter(|&i| Some(i) != self.selected).collect();
        if let Some(s) = self.selected {
            order.push(s);
        }

        // ---- interaction
        let to_world = |v: &View, p: Pos2| v.to_world(rect, p);
        let hover_world = bg.hover_pos().map(|p| to_world(&self.view, p));
        if bg.clicked() || bg.drag_started() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if bg.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin()).or(bg.interact_pointer_pos());
            let ow = origin.map(|p| to_world(&self.view, p));
            self.drag = match ow.map(|p| Self::hit(&cards, schema, &order, p)) {
                Some(Hit::Table(i)) => {
                    self.selected = Some(i);
                    Drag::Move { table: i, start: (schema.tables[i].x, schema.tables[i].y), origin: ow.unwrap_or_default() }
                }
                Some(Hit::Handle(i, j)) => {
                    self.selected = Some(i);
                    Drag::Link { table: i, col: j, ptr: ow.unwrap_or_default() }
                }
                _ => Drag::Pan,
            };
        }
        if bg.dragged()
            && let Some(p) = bg.interact_pointer_pos()
        {
            let pw = to_world(&self.view, p);
            match &mut self.drag {
                Drag::Move { table, start, origin } => {
                    let np = canvas::snap(pos2(start.0 as f32 + pw.x - origin.x, start.1 as f32 + pw.y - origin.y));
                    if let Some(t) = schema.tables.get_mut(*table)
                        && (t.x, t.y) != (np.x as i32, np.y as i32)
                    {
                        t.x = np.x as i32;
                        t.y = np.y as i32;
                        changed = true;
                    }
                }
                Drag::Link { ptr, .. } => *ptr = pw,
                _ => {}
            }
        }
        if bg.drag_stopped() {
            if let Drag::Link { table, col, ptr } = self.drag
                && let Some((tt, tc)) = Self::drop_target(&cards, schema, &order, ptr, (table, col))
                && let Some(fk) = schema.tables.get(tt).and_then(|t| t.cols.get(tc).map(|cc| (t.name.clone(), cc.name.clone())))
                && let Some(src) = schema.tables.get_mut(table).and_then(|t| t.cols.get_mut(col))
                && src.fk.as_ref() != Some(&fk)
            {
                src.fk = Some(fk);
                changed = true;
            }
            self.drag = Drag::None;
        }
        if bg.clicked() {
            match hover_world.map(|p| Self::hit(&cards, schema, &order, p)) {
                Some(Hit::Table(i)) | Some(Hit::Handle(i, _)) => self.selected = Some(i),
                _ => self.selected = None,
            }
        }
        let offset_before = self.view.offset;
        self.view.handle_input(ui, rect, &bg, embedded);
        if matches!(self.drag, Drag::Move { .. } | Drag::Link { .. }) {
            self.view.offset = offset_before;
        }
        let has_focus = ui.memory(|m| m.has_focus(id));
        if has_focus {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        }

        let hover = if matches!(self.drag, Drag::None) { hover_world.map(|p| Self::hit(&cards, schema, &order, p)).unwrap_or(Hit::None) } else { Hit::None };
        let link_target = match self.drag {
            Drag::Link { table, col, ptr } => Self::drop_target(&cards, schema, &order, ptr, (table, col)),
            _ => None,
        };
        match (self.drag, hover) {
            (Drag::Move { .. }, _) => ui.ctx().set_cursor_icon(CursorIcon::Grabbing),
            (Drag::Link { .. }, _) | (_, Hit::Handle(..)) => ui.ctx().set_cursor_icon(CursorIcon::Crosshair),
            (_, Hit::Table(_)) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
            _ => {}
        }

        // ---- drawing
        canvas::grid(ui, rect, &self.view, c);
        let view = self.view;
        let s = |p: Pos2| view.to_screen(rect, p);
        let z = view.zoom;

        // relationships
        for (si, st) in schema.tables.iter().enumerate() {
            for (sj, col) in st.cols.iter().enumerate() {
                let Some(fk) = &col.fk else { continue };
                let sy = row_center_y(&cards[si], sj);
                match resolve_fk(schema, fk) {
                    Some((ti, tj)) => {
                        let hot = self.selected == Some(si) || self.selected == Some(ti);
                        let ty = row_center_y(&cards[ti], tj);
                        let (p0, d0, p1, d1) = anchors(cards[si].rect, sy, cards[ti].rect, ty);
                        let color = if hot { c.accent } else { c.line };
                        let w = if hot { 2.0 } else { 1.3 };
                        draw_relation(&painter, &s, z, p0, d0, p1, d1, Stroke::new(w, color), true);
                    }
                    None => {
                        let r = cards[si].rect;
                        let a = s(pos2(r.max.x, sy));
                        let b = a + vec2(28.0 * z, 0.0);
                        painter.line_segment([a, b], Stroke::new(1.5, c.bad));
                        painter.circle_filled(b, 3.5 * z.max(0.6), c.bad);
                    }
                }
            }
        }

        // cards
        for &i in &order {
            let t = &schema.tables[i];
            let card = &cards[i];
            let selected = self.selected == Some(i);
            let hovered = matches!(hover, Hit::Table(h) | Hit::Handle(h, _) if h == i)
                || matches!(self.drag, Drag::Move { table, .. } if table == i)
                || link_target.is_some_and(|(tt, _)| tt == i);
            let hot_handle = match hover {
                Hit::Handle(h, j) if h == i => Some(j),
                _ => None,
            };
            let linking = matches!(self.drag, Drag::Link { .. });
            let link_row = link_target.filter(|(tt, _)| *tt == i).map(|(_, tc)| tc);
            let src_col = match self.drag {
                Drag::Link { table, col, .. } if table == i => Some(col),
                _ => None,
            };
            paint_card(&painter, &view, rect, c, schema, t, card, selected, hovered, hot_handle, link_row, src_col, linking);
        }

        // link preview
        if let Drag::Link { table, col, ptr } = self.drag
            && let Some(card) = cards.get(table)
        {
            let sy = row_center_y(card, col);
            let (p0, d0) = if ptr.x >= card.rect.center().x { (pos2(card.rect.max.x, sy), 1.0) } else { (pos2(card.rect.min.x, sy), -1.0) };
            let (p1, d1) = match link_target {
                Some((tt, tc)) => {
                    let r = cards[tt].rect;
                    let ty = row_center_y(&cards[tt], tc);
                    if ptr.x < r.center().x { (pos2(r.min.x, ty), -1.0) } else { (pos2(r.max.x, ty), 1.0) }
                }
                None => (ptr, -d0),
            };
            draw_relation(&painter, &s, z, p0, d0, p1, d1, Stroke::new(2.0, c.accent), false);
            painter.circle_filled(s(p1), 4.0, c.accent);
        }

        if schema.tables.is_empty() {
            painter.text(rect.center(), Align2::CENTER_CENTER, "No tables yet. Click Add table.", FontId::new(13.0, egui::FontFamily::Proportional), c.muted);
        }

        // toast
        let now = ui.input(|i| i.time);
        if now < self.toast_until {
            let galley = painter.layout_no_wrap("SQL copied".into(), FontId::new(12.5, theme::semibold()), c.bg);
            let size = galley.size() + vec2(24.0, 12.0);
            let r = Rect::from_center_size(pos2(rect.center().x, rect.max.y - 26.0), size);
            painter.rect_filled(r, CornerRadius::same(((size.y / 2.0) as u8).max(1)), c.text);
            painter.galley(r.center() - galley.size() / 2.0, galley, c.bg);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        (changed, has_focus)
    }

    // ───────────── properties panel ─────────────

    fn panel(&mut self, ui: &mut Ui, schema: &mut Schema, rect: Rect, c: &Colors) -> bool {
        let Some(ti) = self.selected else { return false };
        if ti >= schema.tables.len() {
            return false;
        }
        let mut changed = false;
        ui.painter().rect_filled(rect, 0.0, c.panel);
        ui.painter().line_segment([rect.left_top(), rect.left_bottom()], Stroke::new(1.0, c.node_stroke));
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 10.0))).id_salt("db-panel-ui"));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        let mut delete_table = false;
        ScrollArea::vertical().id_salt("db-panel-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let w = ui.available_width();
            let small = |t: &str| RichText::new(t).size(11.0).color(c.muted);
            let table_id = ui.scope_id().with(("tname", ti));

            ui.label(small("TABLE"));
            let cur_name = schema.tables[ti].name.clone();
            let (resp, buf, edited) = text_field(ui, table_id, &cur_name, w, false);
            let err = if resp.has_focus() { name_error(schema, ti, &buf) } else { None };
            if edited && err.is_none() && buf != cur_name {
                rename_table(schema, ti, &buf);
                changed = true;
            }
            if let Some(e) = err {
                ui.label(RichText::new(e).size(11.5).color(c.bad));
            }
            ui.add_space(4.0);

            let options: Vec<String> =
                schema.tables.iter().flat_map(|t| t.cols.iter().map(move |cc| format!("{}.{}", t.name, cc.name))).collect();
            let ncols = schema.tables[ti].cols.len();
            ui.label(small(&format!("COLUMNS ({ncols})")));
            let mut op: Option<(usize, ColOp)> = None;
            for j in 0..ncols {
                let base = ui.scope_id().with(("col", ti, j));
                ui.separator();
                // row 1: name + order/delete
                ui.horizontal(|ui| {
                    let cur = schema.tables[ti].cols[j].name.clone();
                    let (_, buf, edited) = text_field(ui, base.with("name"), &cur, (w - 3.0 * 24.0 - 18.0).max(60.0), false);
                    if edited && !buf.is_empty() && buf != cur {
                        rename_column(schema, ti, j, &buf);
                        changed = true;
                    }
                    if icon_btn(ui, IconKind::Up, j > 0, c).on_hover_text("Move up").clicked() {
                        op = Some((j, ColOp::Up));
                    }
                    if icon_btn(ui, IconKind::Down, j + 1 < ncols, c).on_hover_text("Move down").clicked() {
                        op = Some((j, ColOp::Down));
                    }
                    if icon_btn(ui, IconKind::Cross, true, c).on_hover_text("Delete column").clicked() {
                        op = Some((j, ColOp::Delete));
                    }
                });
                // row 2: type + presets
                ui.horizontal(|ui| {
                    let cur = schema.tables[ti].cols[j].ty.clone();
                    let (_, buf, edited) = text_field(ui, base.with("ty"), &cur, (w - 48.0).max(60.0), true);
                    if edited && !buf.is_empty() && buf != cur {
                        schema.tables[ti].cols[j].ty = buf;
                        changed = true;
                    }
                    ComboBox::from_id_salt(base.with("tycombo")).selected_text("").width(20.0).show_ui(ui, |ui| {
                        for ty in TYPES {
                            if ui.selectable_label(schema.tables[ti].cols[j].ty == ty, ty).clicked() {
                                schema.tables[ti].cols[j].ty = ty.to_string();
                                changed = true;
                            }
                        }
                    });
                });
                // row 3: flags
                ui.horizontal(|ui| {
                    let col = &mut schema.tables[ti].cols[j];
                    changed |= ui.checkbox(&mut col.pk, RichText::new("pk").size(12.0)).changed();
                    changed |= ui.checkbox(&mut col.unique, RichText::new("unique").size(12.0)).changed();
                    changed |= ui.checkbox(&mut col.null, RichText::new("null").size(12.0)).changed();
                });
                // row 4: fk
                ui.horizontal(|ui| {
                    ui.label(RichText::new("fk").size(12.0).color(c.muted));
                    let cur = schema.tables[ti].cols[j].fk.clone();
                    let broken = cur.as_ref().is_some_and(|fk| resolve_fk(schema, fk).is_none());
                    let label = match &cur {
                        None => "none".to_string(),
                        Some((t, cc)) => format!("{t}.{cc}{}", if broken { " (broken)" } else { "" }),
                    };
                    ComboBox::from_id_salt(base.with("fk")).selected_text(RichText::new(label).size(12.0).color(if broken { c.bad } else { c.text })).width((w - 28.0).max(80.0)).show_ui(ui, |ui| {
                        if ui.selectable_label(cur.is_none(), "none").clicked() && cur.is_some() {
                            schema.tables[ti].cols[j].fk = None;
                            changed = true;
                        }
                        for o in &options {
                            let is_cur = cur.as_ref().is_some_and(|(t, cc)| format!("{t}.{cc}") == *o);
                            if ui.selectable_label(is_cur, o).clicked() && !is_cur
                                && let Some((t, cc)) = o.split_once('.')
                            {
                                schema.tables[ti].cols[j].fk = Some((t.to_string(), cc.to_string()));
                                changed = true;
                            }
                        }
                    });
                });
            }
            if let Some((j, o)) = op {
                let cols = &mut schema.tables[ti].cols;
                match o {
                    ColOp::Up if j > 0 => cols.swap(j, j - 1),
                    ColOp::Down if j + 1 < cols.len() => cols.swap(j, j + 1),
                    ColOp::Delete => {
                        cols.remove(j);
                    }
                    _ => {}
                }
                changed = true;
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Add column").size(12.5)).clicked() {
                    let t = &mut schema.tables[ti];
                    let name = unique_column_name(t);
                    t.cols.push(Column { name, ty: "text".into(), ..Default::default() });
                    changed = true;
                }
                if ui.button(RichText::new("Delete table").size(12.5).color(c.bad)).clicked() {
                    delete_table = true;
                }
            });
            ui.add_space(8.0);
        });
        if delete_table {
            remove_table(schema, ti);
            self.selected = None;
            changed = true;
        }
        changed
    }
}

/// Single line text field with a buffer that survives invalid intermediate values.
/// Returns (response, current text without whitespace, edited this frame).
fn text_field(ui: &mut Ui, id: Id, value: &str, width: f32, mono: bool) -> (egui::Response, String, bool) {
    let focused = ui.memory(|m| m.has_focus(id));
    let mut buf = if focused { ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.to_string()) } else { value.to_string() };
    let before = buf.clone();
    let font = if mono { FontId::new(12.0, egui::FontFamily::Monospace) } else { FontId::new(13.0, egui::FontFamily::Proportional) };
    let resp = ui.add(TextEdit::singleline(&mut buf).id(id).desired_width(width).font(font));
    let edited = buf != before;
    buf.retain(|ch| !ch.is_whitespace());
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    }
    (resp, buf, edited)
}

#[derive(Clone, Copy)]
enum IconKind {
    Up,
    Down,
    Cross,
}

fn icon_btn(ui: &mut Ui, kind: IconKind, enabled: bool, c: &Colors) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), sense);
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), c.grid);
    }
    let col = if !enabled {
        alpha(c.muted, 0.4)
    } else if resp.hovered() {
        if matches!(kind, IconKind::Cross) { c.bad } else { c.text }
    } else {
        c.muted
    };
    let m = rect.center();
    let st = Stroke::new(1.5, col);
    let p = ui.painter();
    match kind {
        IconKind::Up => {
            p.line_segment([m + vec2(-4.0, 2.0), m + vec2(0.0, -2.0)], st);
            p.line_segment([m + vec2(0.0, -2.0), m + vec2(4.0, 2.0)], st);
        }
        IconKind::Down => {
            p.line_segment([m + vec2(-4.0, -2.0), m + vec2(0.0, 2.0)], st);
            p.line_segment([m + vec2(0.0, 2.0), m + vec2(4.0, -2.0)], st);
        }
        IconKind::Cross => {
            p.line_segment([m + vec2(-4.0, -4.0), m + vec2(4.0, 4.0)], st);
            p.line_segment([m + vec2(-4.0, 4.0), m + vec2(4.0, -4.0)], st);
        }
    }
    resp
}

// ───────────────────────────── painting ─────────────────────────────

/// Pick facing sides. Returns (start, start direction, end, end direction) in world space.
fn anchors(s: Rect, sy: f32, t: Rect, ty: f32) -> (Pos2, f32, Pos2, f32) {
    if s.max.x + 30.0 <= t.min.x {
        (pos2(s.max.x, sy), 1.0, pos2(t.min.x, ty), -1.0)
    } else if t.max.x + 30.0 <= s.min.x {
        (pos2(s.min.x, sy), -1.0, pos2(t.max.x, ty), 1.0)
    } else {
        (pos2(s.max.x, sy), 1.0, pos2(t.max.x, ty), 1.0)
    }
}

/// Curve from p0 to p1 with a crow's foot at p0 and (when `bar`) a single bar at p1.
#[allow(clippy::too_many_arguments)]
fn draw_relation(painter: &Painter, s: &dyn Fn(Pos2) -> Pos2, z: f32, p0: Pos2, d0: f32, p1: Pos2, d1: f32, stroke: Stroke, bar: bool) {
    let k = if d0 == d1 { 50.0 + (p1.y - p0.y).abs() * 0.2 } else { ((p1.x - p0.x).abs() * 0.5).max(40.0) };
    let c0 = pos2(p0.x + d0 * k, p0.y);
    let c1 = pos2(p1.x + d1 * k, p1.y);
    painter.add(Shape::CubicBezier(CubicBezierShape::from_points_stroke([s(p0), s(c0), s(c1), s(p1)], false, Color32::TRANSPARENT, stroke)));
    // many side: crow's foot
    let tip = s(pos2(p0.x + d0 * 12.0, p0.y));
    for dy in [-6.0, 0.0, 6.0] {
        painter.line_segment([tip, s(pos2(p0.x, p0.y + dy))], stroke);
    }
    // one side: bar
    if bar {
        let bx = p1.x + d1 * 8.0;
        painter.line_segment([s(pos2(bx, p1.y - 5.0)), s(pos2(bx, p1.y + 5.0))], stroke);
    } else {
        let _ = z;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_card(
    painter: &Painter,
    view: &View,
    canvas_rect: Rect,
    c: &Colors,
    schema: &Schema,
    t: &Table,
    card: &Card,
    selected: bool,
    hovered: bool,
    hot_handle: Option<usize>,
    link_row: Option<usize>,
    src_col: Option<usize>,
    linking: bool,
) {
    let z = view.zoom;
    let min = view.to_screen(canvas_rect, card.rect.min);
    let r = Rect::from_min_size(min, card.rect.size() * z);
    if !r.intersects(canvas_rect) {
        return;
    }
    let rad = ((8.0 * z).round() as i32).clamp(2, 12) as u8;
    // soft shadow
    painter.rect_filled(r.translate(vec2(0.0, 2.0 * z)), CornerRadius::same(rad), Color32::from_black_alpha(if c.bg.r() < 128 { 90 } else { 24 }));
    painter.rect_filled(r, CornerRadius::same(rad), c.node);
    let hh = HEADER_H * z;
    let header = Rect::from_min_size(r.min, vec2(r.width(), hh));
    let head_fill = c.node.lerp_to_gamma(c.node_stroke, if hovered || selected { 0.7 } else { 0.45 });
    painter.rect_filled(header, CornerRadius { nw: rad, ne: rad, sw: 0, se: 0 }, head_fill);
    painter.line_segment([header.left_bottom(), header.right_bottom()], Stroke::new(1.0, c.node_stroke));
    let stroke = if selected {
        Stroke::new(1.8, c.selected)
    } else if hovered {
        Stroke::new(1.3, c.muted)
    } else {
        Stroke::new(1.0, c.node_stroke)
    };
    painter.rect_stroke(r, CornerRadius::same(rad), stroke, StrokeKind::Inside);

    let text_ok = 12.0 * z >= 5.0;
    if text_ok {
        painter.text(pos2(r.min.x + 10.0 * z, header.center().y), Align2::LEFT_CENTER, &t.name, FontId::new(13.0 * z, theme::bold()), c.text);
    }
    if t.cols.is_empty() && text_ok {
        painter.text(pos2(r.min.x + 10.0 * z, r.min.y + (HEADER_H + ROW_H * 0.5) * z), Align2::LEFT_CENTER, "no columns", FontId::new(11.5 * z, egui::FontFamily::Proportional), c.muted);
    }
    for (j, col) in t.cols.iter().enumerate() {
        let top = r.min.y + (HEADER_H + ROW_H * j as f32) * z;
        let row = Rect::from_min_size(pos2(r.min.x + 1.0, top), vec2(r.width() - 2.0, ROW_H * z));
        let cy = row.center().y;
        if link_row == Some(j) {
            painter.rect_filled(row, 0.0, alpha(c.accent, 0.3));
        } else if src_col == Some(j) {
            painter.rect_filled(row, 0.0, alpha(c.accent, 0.15));
        }
        let broken = col.fk.as_ref().is_some_and(|fk| resolve_fk(schema, fk).is_none());
        if text_ok {
            painter.text(pos2(r.min.x + 10.0 * z, cy), Align2::LEFT_CENTER, &col.name, FontId::new(12.0 * z, egui::FontFamily::Proportional), c.text);
            painter.text(pos2(r.min.x + card.type_x * z, cy), Align2::LEFT_CENTER, &col.ty, FontId::new(11.0 * z, egui::FontFamily::Monospace), c.muted);
        }
        // badges right aligned, left of the handle zone
        let bw = badge_width(col);
        let mut x = r.max.x - (HANDLE_ZONE + 2.0) * z - bw * z;
        let mut badge = |label: &str, w: f32, color: Color32| {
            let b = Rect::from_min_size(pos2(x, cy - 7.0 * z), vec2(w * z, 14.0 * z));
            painter.rect_filled(b, CornerRadius::same(((3.0 * z) as u8).max(1)), alpha(color, 0.22));
            if text_ok {
                painter.text(b.center(), Align2::CENTER_CENTER, label, FontId::new(9.0 * z, theme::bold()), color);
            }
            x += (w + BADGE_GAP) * z;
        };
        if col.pk {
            badge("PK", PK_W, c.warn);
        }
        if col.fk.is_some() {
            badge("FK", FK_W, if broken { c.bad } else { c.info });
        }
        if col.unique {
            badge("U", U_W, c.accent);
        }
        if col.null {
            badge("?", Q_W, c.muted);
        }
        if broken {
            let bc = pos2(r.min.x + (card.type_x - 8.0) * z, cy);
            let _ = bc;
            let wc = pos2(r.max.x - (HANDLE_ZONE + 2.0) * z - bw * z - 9.0 * z, cy);
            painter.circle_filled(wc, 6.0 * z.max(0.7), c.bad);
            if text_ok {
                painter.text(wc, Align2::CENTER_CENTER, "!", FontId::new(10.0 * z, theme::bold()), c.bg);
            }
        }
        // link handle
        if hovered || selected || linking {
            let hc = pos2(r.max.x - 9.0 * z, cy);
            let hot = hot_handle == Some(j) || src_col == Some(j);
            painter.circle_filled(hc, 3.6 * z.max(0.7), if hot { c.accent } else { c.node });
            painter.circle_stroke(hc, 3.6 * z.max(0.7), Stroke::new(1.2, if hot { c.accent } else { c.muted }));
        }
    }
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "# my schema\ntable users 40 40\n  id int pk\n  email varchar(255) unique\n  team_id int null fk=teams.id\ntable teams 360 40\n  id int pk\n  name text";

    #[test]
    fn parse_basic() {
        let s = parse(SRC);
        assert_eq!(s.tables.len(), 2);
        assert_eq!(s.tables[0].name, "users");
        assert_eq!((s.tables[0].x, s.tables[0].y), (40, 40));
        let c = &s.tables[0].cols[2];
        assert!(c.null && !c.pk);
        assert_eq!(c.fk, Some(("teams".into(), "id".into())));
        assert_eq!(s.tables[0].cols[1].ty, "varchar(255)");
    }

    #[test]
    fn round_trip_keeps_unknown_lines() {
        let src = "# top comment\ntable a 0 0\n  id int pk\n  weird line with ? tokens\n  x int bogusflag\nnonsense\ntable b 10 20\n  id int pk\n# trailing";
        let s = parse(src);
        let out = serialize(&s);
        assert!(out.contains("# top comment"));
        assert!(out.contains("  weird line with ? tokens"));
        assert!(out.contains("  x int bogusflag"));
        assert!(out.contains("nonsense"));
        assert!(out.ends_with("# trailing"));
        assert_eq!(parse(&out), s);
        assert_eq!(serialize(&parse(&out)), out);
    }

    #[test]
    fn round_trip_template_and_sample() {
        assert_eq!(serialize(&parse(SRC)), SRC);
        assert_eq!(serialize(&parse(TEMPLATE)), TEMPLATE);
    }

    #[test]
    fn tolerant_input() {
        let s = parse("table t 1 2\r\n\tid\tint\tfk=u.id\tpk\r\n\r\n\r\n  b text NULL UNIQUE\r\n\r\n");
        assert_eq!(s.tables[0].cols.len(), 2);
        assert!(s.tables[0].cols[0].pk && s.tables[0].cols[0].fk.is_some());
        assert!(s.tables[0].cols[1].null && s.tables[0].cols[1].unique);
        assert!(!serialize(&s).ends_with('\n'))
    }

    #[test]
    fn never_panics() {
        for src in ["", "\n\n", "table", "table x y z", "  ", "table a 1 2 3", "  id", "table a 1 2\n  fk=.", "table a 1 2\n  c int fk=x", "\u{0}\u{ffff}", "table é 1 2\n  é ü fk=é.ü"] {
            let s = parse(src);
            let _ = serialize(&s);
            let _ = to_sql(&s);
        }
    }

    #[test]
    fn sql_orders_referenced_first_with_composite_keys() {
        let s = parse("table items 0 0\n  order_id int pk fk=orders.id\n  line int pk\n  sku text\ntable orders 0 0\n  id int pk\n  note text null");
        let sql = to_sql(&s);
        let o = sql.find("CREATE TABLE orders").unwrap();
        let i = sql.find("CREATE TABLE items").unwrap();
        assert!(o < i);
        assert!(sql.contains("PRIMARY KEY (order_id, line)"));
        assert!(sql.contains("FOREIGN KEY (order_id) REFERENCES orders(id)"));
        assert!(sql.contains("sku text NOT NULL"));
        assert!(sql.contains("note text,") || sql.contains("note text\n") || sql.contains("  note text,"));
    }

    #[test]
    fn sql_cycles_quoting_and_broken() {
        let s = parse("table a 0 0\n  id int pk\n  b_id int null fk=b.id\ntable b 0 0\n  id int pk\n  a_id int null fk=a.id\n  ghost int null fk=nope.id\ntable user 0 0\n  Id int pk");
        let sql = to_sql(&s);
        assert!(sql.find("CREATE TABLE a").unwrap() < sql.find("CREATE TABLE b").unwrap());
        assert!(sql.contains("-- broken reference"));
        assert!(sql.contains("CREATE TABLE \"user\""));
        assert!(sql.contains("\"Id\" int NOT NULL"));
    }

    #[test]
    fn rename_table_updates_fks() {
        let mut s = parse(SRC);
        rename_table(&mut s, 1, "squads");
        assert_eq!(s.tables[1].name, "squads");
        assert_eq!(s.tables[0].cols[2].fk, Some(("squads".into(), "id".into())));
    }

    #[test]
    fn rename_column_updates_fks() {
        let mut s = parse(SRC);
        rename_column(&mut s, 1, 0, "team_pk");
        assert_eq!(s.tables[1].cols[0].name, "team_pk");
        assert_eq!(s.tables[0].cols[2].fk, Some(("teams".into(), "team_pk".into())));
    }

    #[test]
    fn name_validation() {
        let s = parse(SRC);
        assert!(name_error(&s, 0, "teams").is_some());
        assert!(name_error(&s, 0, "bad name").is_some());
        assert!(name_error(&s, 0, "").is_some());
        assert!(name_error(&s, 0, "users").is_none());
        assert!(name_error(&s, 0, "ok_1").is_none());
    }

    #[test]
    fn remove_table_shifts_extras() {
        let mut s = parse("table a 0 0\n  id int pk\n# between\ntable b 0 0\n  id int pk\n# end");
        remove_table(&mut s, 0);
        assert_eq!(s.tables.len(), 1);
        assert!(s.extra.iter().all(|(at, _)| *at <= 1));
        assert!(serialize(&s).contains("# between"));
    }

    #[test]
    fn arrange_puts_referenced_left() {
        let mut s = parse(SRC);
        arrange(&mut s, &[vec2(200.0, 100.0), vec2(200.0, 80.0)]);
        assert!(s.tables[1].x < s.tables[0].x);
    }

    #[test]
    fn new_names_are_unique() {
        let mut s = parse("table table_2 0 0\n  id int pk");
        let t = new_table(&s, 0, 0);
        assert_ne!(t.name, "table_2");
        s.tables.push(t);
    }
}
