#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod diagram;
mod markdown;
mod runner;
mod store;
mod theme;
mod update;

use eframe::egui;
use egui::text::{CCursor, CCursorRange};
use egui::{Align, Id, Key, KeyboardShortcut, Layout, Modifiers, RichText, Sense};
use diagram::{Diagram, Kind};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use store::{Folder, Hit, Store};
use theme::Theme;

const AUTOSAVE_SECS: f64 = 1.2;
const LANGS: [&str; 7] = ["c", "rust", "python", "bash", "js", "sh", "text"];

fn main() -> eframe::Result<()> {
    // INKPAD_DIR wins (handy for testing), then the folder chosen in Settings, then ~/Notes
    let root = std::env::var_os("INKPAD_DIR")
        .map(PathBuf::from)
        .or_else(config::notes_dir)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("Notes"));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Inkpad")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Inkpad",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new(root)))
        }),
    )
}

struct Tab {
    folder: String,
    title: String,
    text: String,
    saved: String,
    last_edit: f64,
}

impl Tab {
    fn dirty(&self) -> bool {
        self.text != self.saved
    }
    fn key(&self) -> String {
        format!("{}/{}", self.folder, self.title)
    }
}

enum Dialog {
    None,
    NewNote { folder: String, title: String, err: String },
    NewFolder { name: String, err: String },
    Rename { folder: String, old: String, new: String, err: String },
    Move { folder: String, title: String, to: String, err: String },
    ConfirmDelete { folder: String, title: String },
    ConfirmClose { idx: usize },
    Shortcuts,
    Settings { path: String, err: String },
}

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    Wrap(&'static str),
    Prefix(&'static str),
    Heading(u8),
    Link,
    CodeBlock,
    ToggleCheck,
    Divider,
    Diagram(Kind),
}

/// What a click on a diagram container's buttons asks for.
#[derive(Clone, Copy, PartialEq)]
enum BoxAct {
    Source,
    PopOut,
    BringBack,
    CopySql,
}

struct App {
    store: Store,
    folders: Vec<Folder>,
    collapsed: HashSet<String>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    query: String,
    hits: Vec<Hit>,
    dark: bool,
    dialog: Dialog,
    status: (String, f64),
    code_lang: usize,
    pending: Option<Edit>,
    focus_editor: bool,
    applied: Option<bool>,
    session_sig: Option<(String, Option<usize>, bool)>,
    run: Option<runner::Run>,
    show_output: bool,
    run_input: String,
    run_block: Option<usize>,
    run_at_cursor: bool,
    layout_cache: HashMap<u64, egui::text::LayoutJob>,
    /// Diagram blocks of open notes, keyed by (tab key, block number)
    diagrams: HashMap<(String, usize), Diagram>,
    updates: update::Checker,
    update_dismissed: bool,
    check_updates: bool,
}

impl App {
    fn new(root: PathBuf) -> Self {
        let store = Store::new(root).expect("could not create notes folder");
        let mut app = Self {
            folders: Vec::new(),
            store,
            collapsed: HashSet::new(),
            tabs: Vec::new(),
            active: None,
            query: String::new(),
            hits: Vec::new(),
            dark: true,
            dialog: Dialog::None,
            status: (String::new(), 0.0),
            code_lang: 0,
            pending: None,
            focus_editor: false,
            applied: None,
            session_sig: None,
            run: None,
            show_output: false,
            run_input: String::new(),
            run_block: None,
            run_at_cursor: false,
            layout_cache: HashMap::new(),
            diagrams: HashMap::new(),
            updates: update::Checker::default(),
            update_dismissed: false,
            check_updates: config::check_updates(),
        };
        app.refresh();
        app.restore_session();
        if app.check_updates {
            app.updates.start(false);
        }
        if app.folders.iter().all(|f| f.notes.is_empty()) && app.folders.len() == 1 {
            let _ = app.store.write("", "Welcome", WELCOME);
            app.refresh();
            app.open("", "Welcome", 0.0);
        }
        app
    }

    /// Lives in the per-machine config folder, not in the (synced) notes folder.
    fn session_path(&self) -> PathBuf {
        config::session_file()
    }

    /// Remembers open tabs, the active tab and the theme between launches.
    fn save_session(&self) {
        let mut out = format!("theme\t{}\nroot\t{}\n", if self.dark { "dark" } else { "light" }, self.store.root.display());
        for (i, t) in self.tabs.iter().enumerate() {
            let mark = if Some(i) == self.active { "active" } else { "tab" };
            out.push_str(&format!("{mark}\t{}\t{}\n", t.folder, t.title));
        }
        let _ = std::fs::write(self.session_path(), out);
    }

    fn restore_session(&mut self) {
        // Older versions kept the session inside the notes folder: move it out once.
        let old = self.store.root.join(".inkpad-session");
        let text = match std::fs::read_to_string(&old) {
            Ok(t) => {
                let _ = std::fs::remove_file(&old);
                t
            }
            Err(_) => match std::fs::read_to_string(self.session_path()) {
                Ok(t) => t,
                Err(_) => return,
            },
        };
        let root = self.store.root.display().to_string();
        let same_root = text.lines().all(|l| !l.starts_with("root\t") || l[5..] == root);
        let mut active = None;
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.as_slice() {
                ["theme", v] => self.dark = *v != "light",
                [_, ..] if !same_root => {}
                [kind @ ("tab" | "active"), folder, title] => {
                    if self.store.read(folder, title).is_ok() {
                        self.open(folder, title, 0.0);
                        if *kind == "active" {
                            active = self.active;
                        }
                    }
                }
                _ => {}
            }
        }
        if active.is_some() {
            self.active = active;
        }
    }

    /// Point Inkpad at another notes folder: save everything, close tabs,
    /// remember the choice for this machine.
    fn switch_root(&mut self, path: PathBuf, now: f64) {
        if path == self.store.root {
            self.dialog = Dialog::None;
            return;
        }
        self.save_all(now);
        match Store::new(path.clone()) {
            Ok(store) => {
                self.tabs.clear();
                self.active = None;
                self.diagrams.clear();
                self.layout_cache.clear();
                self.store = store;
                self.refresh();
                match config::set_notes_dir(&path) {
                    Ok(()) => self.say("Notes folder changed", now),
                    Err(e) => self.say(format!("Folder changed, but not remembered: {e}"), now),
                }
                self.save_session();
                self.dialog = Dialog::None;
            }
            Err(e) => {
                if let Dialog::Settings { err, .. } = &mut self.dialog {
                    *err = format!("Can't use that folder: {e}");
                }
            }
        }
    }

    fn refresh(&mut self) {
        self.folders = self.store.scan();
        if !self.query.trim().is_empty() {
            self.hits = self.store.search(&self.query);
        }
    }

    fn say(&mut self, msg: impl Into<String>, now: f64) {
        self.status = (msg.into(), now);
    }

    fn open(&mut self, folder: &str, title: &str, now: f64) {
        if let Some(i) = self.tabs.iter().position(|t| t.folder == folder && t.title == title) {
            self.active = Some(i);
            self.focus_editor = true;
            return;
        }
        match self.store.read(folder, title) {
            Ok(text) => {
                self.tabs.push(Tab { folder: folder.into(), title: title.into(), saved: text.clone(), text, last_edit: now });
                self.active = Some(self.tabs.len() - 1);
                self.focus_editor = true;
            }
            Err(e) => self.say(format!("Could not open: {e}"), now),
        }
    }

    fn save(&mut self, idx: usize, now: f64) {
        let Some(t) = self.tabs.get(idx) else { return };
        if !t.dirty() {
            return;
        }
        let (folder, title, text) = (t.folder.clone(), t.title.clone(), t.text.clone());
        match self.store.write(&folder, &title, &text) {
            Ok(()) => {
                self.tabs[idx].saved = text;
                self.say("Saved", now);
            }
            Err(e) => self.say(format!("Save failed: {e}"), now),
        }
    }

    fn save_all(&mut self, now: f64) {
        for i in 0..self.tabs.len() {
            self.save(i, now);
        }
    }

    fn close(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        self.sync_diagrams();
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > idx => Some(a - 1),
            Some(a) if a == idx => Some(idx.min(self.tabs.len() - 1)),
            other => other,
        };
    }

    /// Keeps the diagram states in step with the note text: new blocks get a
    /// state, changed bodies are parsed again, and states of blocks or tabs
    /// that no longer exist are dropped.
    fn sync_diagrams(&mut self) {
        let mut keep: HashSet<(String, usize)> = HashSet::new();
        for tab in &self.tabs {
            let key = tab.key();
            for b in markdown::diagram_blocks(&tab.text) {
                let k = (key.clone(), b.n);
                let body = &tab.text[b.body.clone()];
                match self.diagrams.get_mut(&k) {
                    Some(d) if d.kind == b.kind => d.sync(body),
                    _ => {
                        self.diagrams.insert(k.clone(), Diagram::new(b.kind, body));
                    }
                }
                keep.insert(k);
            }
        }
        self.diagrams.retain(|k, _| keep.contains(k));
    }

    /// One native window per popped-out diagram.
    fn diagram_windows(&mut self, ctx: &egui::Context, now: f64) {
        let keys: Vec<(String, usize)> = self.diagrams.iter().filter(|(_, d)| d.popped).map(|(k, _)| k.clone()).collect();
        for key in keys {
            let Some(ti) = self.tabs.iter().position(|t| t.key() == key.0) else { continue };
            let Some(mut d) = self.diagrams.remove(&key) else { continue };
            let title = format!("{} — {}", self.tabs[ti].title, d.kind.title());
            let (dark, t) = (self.dark, Theme::get(self.dark));
            let (mut write, mut close) = (None, false);
            let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size([1200.0, 800.0]);
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(("diagram", &key)), builder, |ui, _class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.bg)).show(ui, |ui| {
                    if let Some(body) = d.ui(ui, dark, false) {
                        write = Some(body);
                    }
                });
                if d.animating() {
                    ui.ctx().request_repaint();
                }
            });
            if let Some(body) = write {
                let tab = &mut self.tabs[ti];
                if markdown::replace_block_body(&mut tab.text, key.1, &body) {
                    tab.last_edit = now;
                }
            }
            if close {
                d.popped = false;
            }
            self.diagrams.insert(key, d);
        }
    }

    fn palette(&self) -> markdown::Palette {
        let t = Theme::get(self.dark);
        markdown::Palette { text: t.text, muted: t.muted, faint: t.faint, inline_code_bg: t.hover, quote: t.muted }
    }

    // ---------- UI

    fn shortcuts(&mut self, ctx: &egui::Context, now: f64) {
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        let act = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        if act(cmd(Key::S)) {
            if let Some(a) = self.active {
                let i = a;
                if self.tabs[i].dirty() {
                    self.save(i, now)
                } else {
                    self.say("Already saved", now)
                }
            }
        }
        if act(cmd(Key::N)) {
            let folder = self.active.map(|a| self.tabs[a].folder.clone()).unwrap_or_default();
            self.dialog = Dialog::NewNote { folder, title: String::new(), err: String::new() };
        }
        if act(cmd(Key::W)) {
            if let Some(a) = self.active {
                if self.tabs[a].dirty() {
                    self.dialog = Dialog::ConfirmClose { idx: a };
                } else {
                    self.close(a);
                }
            }
        }
        if act(cmd(Key::B)) {
            self.pending = Some(Edit::Wrap("**"));
        }
        if act(cmd(Key::I)) {
            self.pending = Some(Edit::Wrap("*"));
        }
        if act(cmd(Key::E)) {
            self.pending = Some(Edit::Wrap("`"));
        }
        if act(cmd(Key::K)) {
            self.pending = Some(Edit::Link);
        }
        if act(cmd_shift(Key::C)) {
            self.pending = Some(Edit::CodeBlock);
        }
        if act(cmd(Key::R)) {
            self.run_at_cursor = true;
        }
        if act(cmd(Key::Enter)) {
            self.pending = Some(Edit::ToggleCheck);
        }
        for (k, n) in [(Key::Num1, 1u8), (Key::Num2, 2), (Key::Num3, 3), (Key::Num0, 0)] {
            if act(cmd(k)) {
                self.pending = Some(Edit::Heading(n));
            }
        }
        if act(KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)) && !self.tabs.is_empty() {
            self.active = Some(self.active.map(|a| (a + 1) % self.tabs.len()).unwrap_or(0));
        }
        if act(KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)) && !self.tabs.is_empty() {
            let n = self.tabs.len();
            self.active = Some(self.active.map(|a| (a + n - 1) % n).unwrap_or(0));
        }
        if act(KeyboardShortcut::new(Modifiers::NONE, Key::F1)) {
            self.dialog = Dialog::Shortcuts;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, now: f64) {
        let t = Theme::get(self.dark);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("Notes").family(theme::bold()).size(16.0).color(t.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::FolderPlus, "New folder", &t).clicked() {
                    self.dialog = Dialog::NewFolder { name: String::new(), err: String::new() };
                }
                if theme::icon_button(ui, theme::Icon::Plus, "New note (Ctrl+N)", &t).clicked() {
                    let folder = self.active.map(|a| self.tabs[a].folder.clone()).unwrap_or_default();
                    self.dialog = Dialog::NewNote { folder, title: String::new(), err: String::new() };
                }
            });
        });
        ui.add_space(10.0);
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search notes")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(10, 8)),
        );
        if search.changed() {
            self.hits = self.store.search(&self.query);
        }
        ui.add_space(12.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if !self.query.trim().is_empty() {
                ui.label(RichText::new(format!("{} results", self.hits.len())).size(12.0).color(t.muted));
                ui.add_space(4.0);
                let hits = self.hits.clone();
                for h in hits {
                    let r = theme::row(ui, &h.title, Some(if h.folder.is_empty() { "Inbox" } else { &h.folder }), false, 8.0, &t);
                    if !h.snippet.is_empty() {
                        ui.label(RichText::new(&h.snippet).size(12.0).color(t.muted));
                    }
                    if r.clicked() {
                        self.open(&h.folder, &h.title, now);
                    }
                    ui.add_space(4.0);
                }
                return;
            }
            ui.label(RichText::new("FOLDERS").size(11.0).family(theme::semibold()).color(t.muted));
            ui.add_space(4.0);
            let active_key = self.active.map(|a| self.tabs[a].key());
            let folders = self.folders.clone();
            for f in folders {
                let label = if f.name.is_empty() { "Inbox".to_string() } else { f.name.clone() };
                let open = !self.collapsed.contains(&f.name);
                let r = theme::folder_row(ui, &label, f.notes.len(), open, &t);
                if r.clicked() {
                    if open {
                        self.collapsed.insert(f.name.clone());
                    } else {
                        self.collapsed.remove(&f.name);
                    }
                }
                r.context_menu(|ui| {
                    if ui.button("New note here").clicked() {
                        self.dialog = Dialog::NewNote { folder: f.name.clone(), title: String::new(), err: String::new() };
                        ui.close();
                    }
                    if !f.name.is_empty() && ui.button("Delete folder (if empty)").clicked() {
                        match self.store.delete_folder(&f.name) {
                            Ok(()) => self.refresh(),
                            Err(e) => self.say(e.to_string(), now),
                        }
                        ui.close();
                    }
                });
                if open {
                    for n in &f.notes {
                        let key = format!("{}/{}", f.name, n);
                        let selected = active_key.as_deref() == Some(key.as_str());
                        let r = theme::row(ui, n, None, selected, 30.0, &t);
                        if r.clicked() {
                            self.open(&f.name, n, now);
                        }
                        r.context_menu(|ui| {
                            if ui.button("Rename").clicked() {
                                self.dialog = Dialog::Rename { folder: f.name.clone(), old: n.clone(), new: n.clone(), err: String::new() };
                                ui.close();
                            }
                            if ui.button("Move to folder…").clicked() {
                                self.dialog = Dialog::Move { folder: f.name.clone(), title: n.clone(), to: f.name.clone(), err: String::new() };
                                ui.close();
                            }
                            if ui.button("Delete").clicked() {
                                self.dialog = Dialog::ConfirmDelete { folder: f.name.clone(), title: n.clone() };
                                ui.close();
                            }
                        });
                    }
                }
                ui.add_space(2.0);
            }
        });
    }

    fn sidebar_footer(&mut self, ui: &mut egui::Ui) {
        let t = Theme::get(self.dark);
        match self.updates.get() {
            update::Status::Checking => ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)),
            update::Status::Available { version, url } if !self.update_dismissed => {
                ui.add_space(8.0);
                egui::Frame::NONE.fill(t.hover).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Inkpad {version} is available")).family(theme::semibold()).size(13.0).color(t.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::icon_button(ui, theme::Icon::Close, "Hide until next start", &t).clicked() {
                                self.update_dismissed = true;
                            }
                        });
                    });
                    ui.label(RichText::new(format!("You have {}.", update::CURRENT)).size(12.0).color(t.muted));
                    ui.add_space(4.0);
                    if theme::primary_button(ui, "Open release page", &t).clicked() {
                        open_external(&url);
                    }
                });
            }
            _ => {}
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let path = self.store.root.display().to_string();
            let r = ui.add(egui::Label::new(RichText::new(short_path(&path)).size(12.0).color(t.muted)).truncate().sense(Sense::click()));
            if r.on_hover_text(format!("{path}\nClick to open in your file manager")).clicked() {
                open_in_file_manager(&self.store.root);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let icon = if self.dark { theme::Icon::Sun } else { theme::Icon::Moon };
                if theme::icon_button(ui, icon, "Toggle light/dark", &t).clicked() {
                    self.dark = !self.dark;
                    self.layout_cache.clear();
                }
                if theme::icon_button(ui, theme::Icon::Help, "Shortcuts (F1)", &t).clicked() {
                    self.dialog = Dialog::Shortcuts;
                }
                if theme::icon_button(ui, theme::Icon::Gear, "Settings: notes folder", &t).clicked() {
                    self.dialog = Dialog::Settings { path: self.store.root.display().to_string(), err: String::new() };
                }
            });
        });
        ui.add_space(8.0);
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let t = Theme::get(self.dark);
        let mut close_req = None;
        egui::ScrollArea::horizontal().id_salt("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, tab) in self.tabs.iter().enumerate() {
                    let (clicked, closed) = theme::tab(ui, &tab.title, Some(i) == self.active, tab.dirty(), &t);
                    if clicked {
                        self.active = Some(i);
                        self.focus_editor = true;
                    }
                    if closed {
                        close_req = Some(i);
                    }
                }
            });
        });
        if let Some(i) = close_req {
            if self.tabs[i].dirty() {
                self.dialog = Dialog::ConfirmClose { idx: i };
            } else {
                self.close(i);
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, now: f64) {
        let t = Theme::get(self.dark);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            egui::ComboBox::from_id_salt("heading")
                .selected_text("Style")
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (label, n) in [("Text", 0u8), ("Heading 1", 1), ("Heading 2", 2), ("Heading 3", 3)] {
                        if ui.selectable_label(false, label).clicked() {
                            self.pending = Some(Edit::Heading(n));
                        }
                    }
                });
            ui.add_space(6.0);
            let tool = |ui: &mut egui::Ui, label: RichText, tip: &str| theme::tool_button(ui, label, tip, &t).clicked();
            if tool(ui, RichText::new("B").family(theme::bold()), "Bold (Ctrl+B)") {
                self.pending = Some(Edit::Wrap("**"));
            }
            if tool(ui, RichText::new("I").family(theme::italic()), "Italic (Ctrl+I)") {
                self.pending = Some(Edit::Wrap("*"));
            }
            if tool(ui, RichText::new("S").strikethrough(), "Strikethrough") {
                self.pending = Some(Edit::Wrap("~~"));
            }
            if tool(ui, RichText::new("`c`").monospace(), "Inline code (Ctrl+E)") {
                self.pending = Some(Edit::Wrap("`"));
            }
            theme::separator(ui, &t);
            if theme::tool_icon(ui, theme::Icon::List, "Bulleted list", &t).clicked() {
                self.pending = Some(Edit::Prefix("- "));
            }
            if theme::tool_icon(ui, theme::Icon::Check, "Checklist (Ctrl+Enter toggles)", &t).clicked() {
                self.pending = Some(Edit::Prefix("- [ ] "));
            }
            if theme::tool_icon(ui, theme::Icon::Quote, "Quote", &t).clicked() {
                self.pending = Some(Edit::Prefix("> "));
            }
            if theme::tool_icon(ui, theme::Icon::Link, "Link (Ctrl+K)", &t).clicked() {
                self.pending = Some(Edit::Link);
            }
            if tool(ui, RichText::new("—"), "Divider") {
                self.pending = Some(Edit::Divider);
            }
            theme::separator(ui, &t);
            if theme::primary_with_icon(ui, theme::Icon::Code, "Code block", "Insert code block (Ctrl+Shift+C)", &t).clicked() {
                self.pending = Some(Edit::CodeBlock);
            }
            egui::ComboBox::from_id_salt("lang").selected_text(LANGS[self.code_lang]).width(70.0).show_ui(ui, |ui| {
                for (i, l) in LANGS.iter().enumerate() {
                    ui.selectable_value(&mut self.code_lang, i, *l);
                }
            });
            ui.menu_button("Diagram", |ui| {
                for kind in [Kind::Network, Kind::Db] {
                    if ui.button(kind.title()).clicked() {
                        self.pending = Some(Edit::Diagram(kind));
                        ui.close();
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (msg, at) = &self.status;
                let text = if !msg.is_empty() && now - at < 2.5 {
                    msg.clone()
                } else if let Some(a) = self.active {
                    if self.tabs[a].dirty() { "Editing…".into() } else { "Saved".into() }
                } else {
                    String::new()
                };
                ui.label(RichText::new(text).size(12.0).color(t.muted));
            });
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui, now: f64) {
        let t = Theme::get(self.dark);
        let Some(a) = self.active else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Pick a note on the left, or press Ctrl+N for a new one.").color(t.muted));
            });
            return;
        };
        let edit_id = Id::unique(("editor", self.tabs[a].key()));
        if let Some(edit) = self.pending.take() {
            apply_edit(ui.ctx(), edit_id, &mut self.tabs[a].text, edit, LANGS[self.code_lang]);
            self.tabs[a].last_edit = now;
            self.focus_editor = true;
        }
        let palette = self.palette();
        let dark = self.dark;
        let tab_key = self.tabs[a].key();
        let opts = markdown::LayoutOpts {
            source: self.diagrams.iter().filter(|((k, _), d)| *k == tab_key && d.source).map(|((_, n), _)| *n).collect(),
            diagram_height: markdown::DIAGRAM_HEIGHT,
        };
        let cache = &mut self.layout_cache;
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            buf.as_str().hash(&mut h);
            (wrap as u32).hash(&mut h);
            dark.hash(&mut h);
            opts.source.hash(&mut h);
            opts.diagram_height.to_bits().hash(&mut h);
            let key = h.finish();
            // Cache the parsed job, not the galley: egui re-lays out galleys
            // itself when its font atlas changes.
            let job = match cache.get(&key) {
                Some(j) => j.clone(),
                None => {
                    let j = markdown::layout(buf.as_str(), &palette, wrap, &opts);
                    if cache.len() > 32 {
                        cache.clear();
                    }
                    cache.insert(key, j.clone());
                    j
                }
            };
            ui.fonts_mut(|f| f.layout_job(job))
        };

        let tab = &mut self.tabs[a];
        let run_block = &mut self.run_block;
        let run_at_cursor = &mut self.run_at_cursor;
        let diagrams = &mut self.diagrams;
        let status = &mut self.status;
        egui::ScrollArea::vertical().id_salt(("scroll", tab.key())).auto_shrink([false, false]).show(ui, |ui| {
            let avail = ui.available_width();
            let col = avail.min(780.0);
            let pad = ((avail - col) / 2.0).max(24.0);
            ui.add_space(36.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(col.min(avail - 2.0 * pad));
                    let crumb = if tab.folder.is_empty() { "Inbox".to_string() } else { tab.folder.clone() };
                    ui.label(RichText::new(format!("{crumb}  /  {}", tab.title)).size(12.5).color(t.muted));
                    ui.add_space(10.0);
                    let bg_idx = ui.painter().add(egui::Shape::Noop);
                    let out = egui::TextEdit::multiline(&mut tab.text)
                        .id(edit_id)
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .desired_rows(24)
                        .lock_focus(true)
                        .layouter(&mut layouter)
                        .show(ui);
                    if out.response.changed() {
                        tab.last_edit = now;
                    }
                    let left = out.response.rect.left() - 14.0;
                    let right = out.response.rect.right() + 14.0;
                    let blocks = markdown::diagram_blocks(&tab.text);
                    let inline: Vec<&markdown::DiagBlock> = blocks.iter().filter(|b| b.inline(&opts.source)).collect();
                    let inline_ids: BTreeSet<usize> = inline.iter().map(|b| b.n).collect();
                    let (bg, heads) = code_backgrounds(&tab.text, &out.galley, out.galley_pos, left, right, &inline_ids);
                    ui.painter().set(bg_idx, bg);
                    for (n, r) in heads {
                        let Some((lang, code)) = markdown::code_block(&tab.text, n) else { continue };
                        let copy_rect = egui::Rect::from_min_size(egui::pos2(r.right() - 64.0, r.top() + 3.0), egui::vec2(54.0, r.height() - 6.0));
                        if block_button(ui, copy_rect, edit_id.with(("copy", n)), "Copy", false) {
                            ui.ctx().copy_text(code.clone());
                        }
                        if runner::Lang::from_fence(&lang).is_some() {
                            let run_rect = copy_rect.translate(egui::vec2(-64.0, 0.0));
                            if block_button(ui, run_rect, edit_id.with(("run", n)), "Run", true) {
                                *run_block = Some(n);
                            }
                        }
                        if let Some(d) = diagrams.get_mut(&(tab_key.clone(), n)) {
                            let back_rect = egui::Rect::from_min_size(egui::pos2(copy_rect.left() - 80.0, copy_rect.top()), egui::vec2(72.0, copy_rect.height()));
                            if block_button(ui, back_rect, edit_id.with(("diagram", n)), "Diagram", false) {
                                d.source = false;
                            }
                        }
                    }
                    // interactive diagrams, drawn over their tall opening rows
                    let mut writes: Vec<(usize, String)> = Vec::new();
                    for (n, row) in diagram_rows(&inline, &out.galley, out.galley_pos, left, right) {
                        let Some(d) = diagrams.get_mut(&(tab_key.clone(), n)) else { continue };
                        let rect = egui::Rect::from_x_y_ranges(row.x_range(), (row.top() + 4.0)..=(row.bottom() - 4.0));
                        match diagram_box(ui, rect, edit_id.with(("box", n)), &tab_key, n, d, dark, &t) {
                            (act, Some(body)) => {
                                writes.push((n, body));
                                if let Some(act) = act {
                                    diagram_act(act, d, ui.ctx(), status, now);
                                }
                            }
                            (Some(act), None) => diagram_act(act, d, ui.ctx(), status, now),
                            (None, None) => {}
                        }
                    }
                    for (n, body) in writes {
                        if markdown::replace_block_body(&mut tab.text, n, &body) {
                            tab.last_edit = now;
                        }
                    }
                    if *run_at_cursor {
                        *run_at_cursor = false;
                        if let Some(r) = out.cursor_range {
                            let c = r.primary.index.0;
                            if let Some(l) = markdown::code_lines(&tab.text).iter().find(|l| c >= l.0 && c <= l.1) {
                                *run_block = Some(l.2);
                            }
                        }
                    }
                    if self.focus_editor {
                        out.response.request_focus();
                        self.focus_editor = false;
                    }
                    ui.add_space(200.0);
                });
            });
        });
        if let Some(n) = self.run_block.take() {
            self.start_run(a, n, now);
        }
    }

    fn start_run(&mut self, tab: usize, block: usize, now: f64) {
        let Some((lang, code)) = markdown::code_block(&self.tabs[tab].text, block) else { return };
        let Some(l) = runner::Lang::from_fence(&lang) else {
            self.say(format!("Can't run “{lang}” blocks. Use c, rust, python, bash or js."), now);
            return;
        };
        if let Some(r) = &self.run {
            r.stop();
        }
        self.run = Some(runner::Run::start(l, code, self.run_input.clone()));
        self.show_output = true;
    }

    fn output_panel(&mut self, ui: &mut egui::Ui) {
        let t = Theme::get(self.dark);
        let d = markdown::dracula::BG;
        let (lang, done, summary, chunks, elapsed) = match &self.run {
            Some(r) => {
                let g = r.shared.lock().unwrap();
                (r.lang.name(), g.done, g.summary.clone(), g.chunks.clone(), r.started.elapsed().as_secs_f32())
            }
            None => ("", true, None, Vec::new(), 0.0),
        };
        if !done {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Output").family(theme::semibold()).color(t.text));
            if !lang.is_empty() {
                let status = if done { summary.unwrap_or_default() } else { format!("running… {elapsed:.1}s") };
                ui.label(RichText::new(format!("{lang} · {status}")).size(12.5).color(t.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::Close, "Hide output", &t).clicked() {
                    self.show_output = false;
                }
                if !done && ui.button("Stop").clicked() {
                    if let Some(r) = &self.run {
                        r.stop();
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Input (stdin)").size(12.0).color(t.muted));
            ui.add(
                egui::TextEdit::multiline(&mut self.run_input)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .hint_text("Typed here before you press Run, sent to the program. Use new lines for several inputs."),
            );
        });
        ui.add_space(6.0);
        egui::Frame::NONE.fill(d).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                if chunks.is_empty() {
                    let msg = if self.run.is_none() { "Press Run on a code block, or Ctrl+R with the cursor inside one." } else if done { "(no output)" } else { "" };
                    ui.label(RichText::new(msg).monospace().color(markdown::dracula::COMMENT));
                }
                let mut job = egui::text::LayoutJob::default();
                for (err, text) in &chunks {
                    let color = if *err { egui::Color32::from_rgb(0xff, 0x55, 0x55) } else { markdown::dracula::FG };
                    job.append(text, 0.0, egui::TextFormat { font_id: egui::FontId::new(13.0, egui::FontFamily::Monospace), color, ..Default::default() });
                }
                job.wrap.max_width = ui.available_width();
                ui.add(egui::Label::new(job).selectable(true));
            });
        });
        ui.add_space(8.0);
    }

    fn dialogs(&mut self, ctx: &egui::Context, now: f64) {
        let t = Theme::get(self.dark);
        let mut close = false;
        let mut action: Option<Box<dyn FnOnce(&mut App)>> = None;
        let folders: Vec<String> = self.folders.iter().map(|f| f.name.clone()).collect();
        let check_updates = &mut self.check_updates;
        let updates = &self.updates;
        let modal = |id: &str, ctx: &egui::Context, body: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Modal::new(Id::unique(id))
                .frame(theme::dialog_frame(&t))
                .show(ctx, |ui| {
                    ui.set_width(380.0);
                    body(ui);
                })
                .should_close()
        };
        match &mut self.dialog {
            Dialog::None => {}
            Dialog::NewNote { folder, title, err } => {
                let esc = modal("new-note", ctx, &mut |ui| {
                    theme::dialog_title(ui, "New note", &t);
                    folder_picker(ui, "nn-folder", folder, &folders);
                    ui.add_space(8.0);
                    let r = ui.add(egui::TextEdit::singleline(title).hint_text("Title").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    theme::error(ui, err, &t);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let (ok, cancel) = theme::dialog_buttons(ui, "Create", &t);
                    if ok || enter {
                        let (f, ti) = (folder.clone(), title.trim().to_string());
                        action = Some(Box::new(move |app: &mut App| match app.store.create_note(&f, &ti) {
                            Ok(()) => {
                                app.refresh();
                                app.collapsed.remove(&f);
                                app.open(&f, &ti, now);
                                app.dialog = Dialog::None;
                            }
                            Err(e) => {
                                if let Dialog::NewNote { err, .. } = &mut app.dialog {
                                    *err = e.to_string();
                                }
                            }
                        }));
                    }
                    if cancel {
                        close = true;
                    }
                });
                close |= esc;
            }
            Dialog::NewFolder { name, err } => {
                let esc = modal("new-folder", ctx, &mut |ui| {
                    theme::dialog_title(ui, "New folder", &t);
                    let r = ui.add(egui::TextEdit::singleline(name).hint_text("Folder name").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    theme::error(ui, err, &t);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let (ok, cancel) = theme::dialog_buttons(ui, "Create", &t);
                    if ok || enter {
                        let n = name.trim().to_string();
                        action = Some(Box::new(move |app: &mut App| match app.store.create_folder(&n) {
                            Ok(()) => {
                                app.refresh();
                                app.dialog = Dialog::None;
                            }
                            Err(e) => {
                                if let Dialog::NewFolder { err, .. } = &mut app.dialog {
                                    *err = e.to_string();
                                }
                            }
                        }));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::Rename { folder, old, new, err } => {
                let esc = modal("rename", ctx, &mut |ui| {
                    theme::dialog_title(ui, "Rename note", &t);
                    let r = ui.add(egui::TextEdit::singleline(new).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    theme::error(ui, err, &t);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let (ok, cancel) = theme::dialog_buttons(ui, "Rename", &t);
                    if ok || enter {
                        let (f, o, n) = (folder.clone(), old.clone(), new.trim().to_string());
                        action = Some(Box::new(move |app: &mut App| {
                            if let Some(i) = app.tabs.iter().position(|x| x.folder == f && x.title == o) {
                                app.save(i, now);
                            }
                            match app.store.rename_note(&f, &o, &n) {
                                Ok(()) => {
                                    for tab in app.tabs.iter_mut().filter(|x| x.folder == f && x.title == o) {
                                        tab.title = n.clone();
                                    }
                                    app.refresh();
                                    app.dialog = Dialog::None;
                                }
                                Err(e) => {
                                    if let Dialog::Rename { err, .. } = &mut app.dialog {
                                        *err = e.to_string();
                                    }
                                }
                            }
                        }));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::Move { folder, title, to, err } => {
                let esc = modal("move", ctx, &mut |ui| {
                    theme::dialog_title(ui, &format!("Move “{title}”"), &t);
                    folder_picker(ui, "mv-folder", to, &folders);
                    theme::error(ui, err, &t);
                    let (ok, cancel) = theme::dialog_buttons(ui, "Move", &t);
                    if ok {
                        let (f, ti, dest) = (folder.clone(), title.clone(), to.clone());
                        action = Some(Box::new(move |app: &mut App| {
                            if f == dest {
                                app.dialog = Dialog::None;
                                return;
                            }
                            if let Some(i) = app.tabs.iter().position(|x| x.folder == f && x.title == ti) {
                                app.save(i, now);
                            }
                            match app.store.move_note(&f, &ti, &dest) {
                                Ok(()) => {
                                    for tab in app.tabs.iter_mut().filter(|x| x.folder == f && x.title == ti) {
                                        tab.folder = dest.clone();
                                    }
                                    app.refresh();
                                    app.dialog = Dialog::None;
                                }
                                Err(e) => {
                                    if let Dialog::Move { err, .. } = &mut app.dialog {
                                        *err = e.to_string();
                                    }
                                }
                            }
                        }));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::ConfirmDelete { folder, title } => {
                let esc = modal("delete", ctx, &mut |ui| {
                    theme::dialog_title(ui, &format!("Delete “{title}”?"), &t);
                    ui.label(RichText::new("It moves to the .trash folder inside your notes folder, so you can still get it back.").color(t.muted));
                    let (ok, cancel) = theme::dialog_buttons(ui, "Delete", &t);
                    if ok {
                        let (f, ti) = (folder.clone(), title.clone());
                        action = Some(Box::new(move |app: &mut App| {
                            if let Some(i) = app.tabs.iter().position(|x| x.folder == f && x.title == ti) {
                                app.close(i);
                            }
                            match app.store.trash_note(&f, &ti) {
                                Ok(()) => app.say("Moved to trash", now),
                                Err(e) => app.say(format!("Delete failed: {e}"), now),
                            }
                            app.refresh();
                            app.dialog = Dialog::None;
                        }));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::ConfirmClose { idx } => {
                let idx = *idx;
                let esc = modal("close", ctx, &mut |ui| {
                    theme::dialog_title(ui, "Close without saving?", &t);
                    ui.label(RichText::new("This note has unsaved changes.").color(t.muted));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Save and close", &t).clicked() {
                            action = Some(Box::new(move |app: &mut App| {
                                app.save(idx, now);
                                app.close(idx);
                                app.dialog = Dialog::None;
                            }));
                        }
                        if ui.button("Discard").clicked() {
                            action = Some(Box::new(move |app: &mut App| {
                                app.close(idx);
                                app.dialog = Dialog::None;
                            }));
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                close |= esc;
            }
            Dialog::Settings { path, err } => {
                let esc = modal("settings", ctx, &mut |ui| {
                    ui.set_width(460.0);
                    theme::dialog_title(ui, "Notes folder", &t);
                    ui.label(RichText::new("Inkpad keeps every note as a .md file in this folder. Put it inside a synced folder (Google Drive, Syncthing, Dropbox) to have your notes on every device.").color(t.muted));
                    ui.add_space(10.0);
                    ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).margin(egui::Margin::symmetric(10, 8)));
                    if let Some(g) = config::google_drive_folder() {
                        ui.add_space(6.0);
                        if ui.button("Use Google Drive  (My Drive/Notes)").clicked() {
                            *path = g.join("Notes").display().to_string();
                        }
                    }
                    theme::error(ui, err, &t);
                    ui.add_space(18.0);
                    theme::dialog_title(ui, "Updates", &t);
                    if ui.checkbox(check_updates, "Check GitHub for new versions (at most twice a day)").changed() {
                        let _ = config::set("check_updates", if *check_updates { "true" } else { "false" });
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Check now").clicked() {
                            updates.start(true);
                        }
                        let msg = match updates.get() {
                            update::Status::Idle => format!("You have version {}", update::CURRENT),
                            update::Status::Checking => "Checking…".to_string(),
                            update::Status::UpToDate => format!("{} is the latest version", update::CURRENT),
                            update::Status::Available { version, .. } => format!("Version {version} is available"),
                            update::Status::Failed(e) => e,
                        };
                        ui.label(RichText::new(msg).size(12.5).color(t.muted));
                    });
                    let (ok, cancel) = theme::dialog_buttons(ui, "Use this folder", &t);
                    if ok {
                        let p = config::expand(path);
                        action = Some(Box::new(move |app: &mut App| app.switch_root(p, now)));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::Shortcuts => {
                let esc = modal("keys", ctx, &mut |ui| {
                    theme::dialog_title(ui, "Shortcuts", &t);
                    let m = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
                    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (k, d) in [
                            ("S", "Save"), ("N", "New note"), ("W", "Close tab"), ("B", "Bold"), ("I", "Italic"),
                            ("E", "Inline code"), ("K", "Link"), ("Shift+C", "Code block"), ("Enter", "Toggle checkbox"), ("R", "Run code block at cursor"),
                            ("1 / 2 / 3", "Heading"), ("0", "Normal text"),
                        ] {
                            ui.label(RichText::new(format!("{m}+{k}")).monospace().color(t.text));
                            ui.label(RichText::new(d).color(t.muted));
                            ui.end_row();
                        }
                        ui.label(RichText::new("Ctrl+Tab").monospace().color(t.text));
                        ui.label(RichText::new("Next tab").color(t.muted));
                        ui.end_row();
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new("Diagrams").family(theme::semibold()).color(t.text));
                    ui.add(egui::Label::new(RichText::new("network and db blocks open inline in the note. Source shows their text, Pop out opens a window, and the Diagram menu in the toolbar inserts a new one.").size(12.5).color(t.muted)).wrap());
                    ui.add_space(12.0);
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
                close |= esc;
            }
        }
        if let Some(f) = action {
            f(self);
        }
        if close {
            self.dialog = Dialog::None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.applied != Some(self.dark) {
            theme::apply(&ctx, self.dark);
            self.applied = Some(self.dark);
        }
        let now = ctx.input(|i| i.time);
        let t = Theme::get(self.dark);

        if matches!(self.dialog, Dialog::None) {
            self.shortcuts(&ctx, now);
        }

        self.sync_diagrams();

        // autosave after a short pause in typing
        for i in 0..self.tabs.len() {
            if self.tabs[i].dirty() && now - self.tabs[i].last_edit > AUTOSAVE_SECS {
                self.save(i, now);
            }
        }
        if self.tabs.iter().any(|t| t.dirty()) || now - self.status.1 < 3.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_all(now);
            self.save_session();
        }
        let sig = (self.tabs.iter().map(|t| t.key()).collect::<Vec<_>>().join("|"), self.active, self.dark);
        if self.session_sig.as_ref() != Some(&sig) {
            if self.session_sig.is_some() {
                self.save_session();
            }
            self.session_sig = Some(sig);
        }

        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(270.0)
            .size_range(200.0..=420.0)
            .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(12, 0)).stroke(egui::Stroke::NONE))
            .show(ui, |ui| {
                egui::Panel::bottom("sidebar-footer").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| self.sidebar_footer(ui));
                self.sidebar(ui, now);
            });

        egui::Panel::top("tabs")
            .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 0 }))
            .show(ui, |ui| self.tab_bar(ui));

        egui::Panel::top("toolbar")
            .frame(egui::Frame::NONE.fill(t.bg).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ui, |ui| self.toolbar(ui, now));

        if self.show_output {
            egui::Panel::bottom("output")
                .resizable(true)
                .default_size(240.0)
                .size_range(120.0..=600.0)
                .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(16, 0)).stroke(egui::Stroke::new(1.0, t.line)))
                .show(ui, |ui| self.output_panel(ui));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(t.bg))
            .show(ui, |ui| self.editor(ui, now));

        self.diagram_windows(&ctx, now);
        if self.diagrams.values().any(|d| !d.popped && d.animating()) {
            ctx.request_repaint();
        }
        self.dialogs(&ctx, now);
    }

    fn on_exit(&mut self) {
        self.save_all(0.0);
        self.save_session();
    }
}

/// Full-width Dracula boxes behind code blocks, with a darker fence strip.
fn code_backgrounds(text: &str, galley: &egui::Galley, origin: egui::Pos2, left: f32, right: f32, skip: &BTreeSet<usize>) -> (egui::Shape, Vec<(usize, egui::Rect)>) {
    use markdown::dracula;
    let lines = markdown::code_lines(text);
    if lines.is_empty() {
        return (egui::Shape::Noop, Vec::new());
    }
    let find = |c: usize| lines.iter().find(|l| c >= l.0 && c < l.1.max(l.0 + 1));
    let mut blocks: Vec<(usize, egui::Rect)> = Vec::new();
    let mut fences: Vec<egui::Rect> = Vec::new();
    let mut ch = 0;
    for row in &galley.rows {
        let r = row.rect().translate(origin.to_vec2());
        let r = egui::Rect::from_x_y_ranges(left..=right, r.y_range());
        if let Some(&(_, _, block, fence)) = find(ch).filter(|l| !skip.contains(&l.2)) {
            match blocks.last_mut() {
                Some((b, rect)) if *b == block => *rect = rect.union(r),
                _ => blocks.push((block, r)),
            }
            if fence {
                fences.push(r);
            }
        }
        ch += row.row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    let mut shapes = Vec::new();
    let mut heads = Vec::new();
    for (_, r) in &blocks {
        shapes.push(egui::Shape::rect_filled(*r, egui::CornerRadius::same(8), dracula::BG));
    }
    for f in fences {
        let top = blocks.iter().find(|(_, b)| (b.top() - f.top()).abs() < 0.5);
        let cr = if top.is_some() { egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 } } else { egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 } };
        shapes.push(egui::Shape::rect_filled(f, cr, dracula::BG_DARK));
        if let Some((n, _)) = top {
            heads.push((*n, f));
        }
    }
    (egui::Shape::Vec(shapes), heads)
}

/// Rects (full width) of the tall opening rows of inline diagram blocks.
fn diagram_rows(blocks: &[&markdown::DiagBlock], galley: &egui::Galley, origin: egui::Pos2, left: f32, right: f32) -> Vec<(usize, egui::Rect)> {
    let mut out = Vec::new();
    let mut ch = 0;
    for row in &galley.rows {
        if let Some(b) = blocks.iter().find(|b| b.open_chars.start == ch) {
            let r = row.rect().translate(origin.to_vec2());
            out.push((b.n, egui::Rect::from_x_y_ranges(left..=right, r.y_range())));
        }
        ch += row.row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    out
}

fn diagram_act(act: BoxAct, d: &mut Diagram, ctx: &egui::Context, status: &mut (String, f64), now: f64) {
    match act {
        BoxAct::Source => d.source = true,
        BoxAct::PopOut => d.popped = true,
        BoxAct::BringBack => d.popped = false,
        BoxAct::CopySql => {
            if let Some(sql) = d.sql() {
                ctx.copy_text(sql);
                *status = ("SQL copied".into(), now);
            }
        }
    }
    ctx.request_repaint();
}

/// A small button in a diagram header. Returns true when clicked.
fn chip(ui: &mut egui::Ui, rect: egui::Rect, id: Id, label: &str, t: &Theme) -> bool {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if resp.hovered() { t.hover } else { egui::Color32::TRANSPARENT };
    p.rect_filled(rect, egui::CornerRadius::same(5), fill);
    p.rect_stroke(rect, egui::CornerRadius::same(5), egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::new(12.0, egui::FontFamily::Proportional), t.text);
    resp.clicked()
}

/// The framed container for an inline diagram: header bar with buttons and
/// the editor below. Returns a clicked button and the new block body when
/// the diagram changed.
#[allow(clippy::too_many_arguments)]
fn diagram_box(ui: &mut egui::Ui, rect: egui::Rect, id: Id, tab_key: &str, n: usize, d: &mut Diagram, dark: bool, t: &Theme) -> (Option<BoxAct>, Option<String>) {
    const HEADER: f32 = 34.0;
    let round = egui::CornerRadius::same(10);
    let p = ui.painter().clone();
    p.rect_filled(rect, round, t.bg);
    let header = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), HEADER));
    p.rect_filled(header, egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, t.panel);
    p.line_segment([header.left_bottom(), header.right_bottom()], egui::Stroke::new(1.0, t.line));
    // swallow clicks on the container so the note text underneath never sees them
    ui.interact(rect, id, Sense::click_and_drag());
    p.text(egui::pos2(header.left() + 14.0, header.center().y), egui::Align2::LEFT_CENTER, d.kind.title(), egui::FontId::new(13.0, theme::semibold()), t.text);

    let mut act = None;
    let mut x = header.right() - 10.0;
    let mut buttons = vec![("Pop out", 66.0, BoxAct::PopOut), ("Source", 60.0, BoxAct::Source)];
    if d.kind == Kind::Db {
        buttons.push(("Copy SQL", 78.0, BoxAct::CopySql));
    }
    for (label, w, a) in buttons {
        let r = egui::Rect::from_min_size(egui::pos2(x - w, header.center().y - 11.0), egui::vec2(w, 22.0));
        if chip(ui, r, id.with(label), label, t) {
            act = Some(a);
        }
        x -= w + 6.0;
    }

    let body = egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, header.bottom() + 1.0), egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0));
    let mut write = None;
    if d.popped {
        p.text(body.center() - egui::vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, "Open in its own window", egui::FontId::new(14.0, egui::FontFamily::Proportional), t.muted);
        let r = egui::Rect::from_center_size(body.center() + egui::vec2(0.0, 18.0), egui::vec2(100.0, 26.0));
        if chip(ui, r, id.with("back"), "Bring back", t) {
            act = Some(BoxAct::BringBack);
        }
    } else {
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("diagram", tab_key, n)).max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        write = d.ui(&mut child, dark, true);
    }
    p.rect_stroke(rect, round, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
    (act, write)
}

/// Small buttons drawn on a code block's top bar. Returns true when clicked.
fn block_button(ui: &mut egui::Ui, rect: egui::Rect, id: Id, label: &str, play: bool) -> bool {
    use markdown::dracula;
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if resp.hovered() { dracula::BG } else { dracula::BG_DARK };
    let p = ui.painter();
    p.rect_filled(rect, egui::CornerRadius::same(5), fill);
    p.rect_stroke(rect, egui::CornerRadius::same(5), egui::Stroke::new(1.0, egui::Color32::from_rgb(0x44, 0x47, 0x5a)), egui::StrokeKind::Inside);
    let mut x = rect.left() + 9.0;
    if play {
        let c = egui::pos2(x + 3.0, rect.center().y);
        p.add(egui::Shape::convex_polygon(vec![egui::pos2(c.x - 3.0, c.y - 4.5), egui::pos2(c.x + 4.0, c.y), egui::pos2(c.x - 3.0, c.y + 4.5)], dracula::GREEN, egui::Stroke::NONE));
        x += 12.0;
    }
    p.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::new(11.5, egui::FontFamily::Monospace), dracula::FG);
    resp.clicked()
}

fn folder_picker(ui: &mut egui::Ui, id: &str, value: &mut String, folders: &[String]) {
    let shown = if value.is_empty() { "Inbox".to_string() } else { value.clone() };
    egui::ComboBox::from_id_salt(id).selected_text(format!("Folder: {shown}")).width(360.0).show_ui(ui, |ui| {
        for f in folders {
            let label = if f.is_empty() { "Inbox" } else { f.as_str() };
            ui.selectable_value(value, f.clone(), label);
        }
    });
}

fn short_path(p: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let h = home.display().to_string();
        if let Some(rest) = p.strip_prefix(&h) {
            return format!("~{rest}");
        }
    }
    p.to_string()
}

fn open_in_file_manager(path: &std::path::Path) {
    open_external(&path.display().to_string());
}

/// Opens a folder in the file manager or a URL in the browser.
fn open_external(target: &str) {
    let cmd = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(cmd).arg(target).spawn();
}

// ---------- text editing helpers (work in characters, convert to bytes)

fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(s.len())
}
fn char_at(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}
fn line_start(s: &str, b: usize) -> usize {
    s[..b].rfind('\n').map(|i| i + 1).unwrap_or(0)
}
fn line_end(s: &str, b: usize) -> usize {
    s[b..].find('\n').map(|i| b + i).unwrap_or(s.len())
}

/// A fenced diagram block with its template, on its own lines.
fn fence_block(kind: Kind, need_nl_before: bool) -> String {
    let lang = match kind {
        Kind::Network => "network",
        Kind::Db => "db",
    };
    format!("{}```{lang}\n{}\n```\n", if need_nl_before { "\n" } else { "" }, kind.template())
}

fn apply_edit(ctx: &egui::Context, id: Id, text: &mut String, edit: Edit, lang: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let n = text.chars().count();
    let (a, b) = state
        .cursor
        .char_range()
        .map(|r| {
            let (x, y) = (r.primary.index.0, r.secondary.index.0);
            (x.min(y).min(n), x.max(y).min(n))
        })
        .unwrap_or((n, n));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    let (sel_a, sel_b): (usize, usize);

    match edit {
        Edit::Wrap(m) => {
            let inner = &text[ba..bb];
            if inner.starts_with(m) && inner.ends_with(m) && inner.len() >= 2 * m.len() {
                let stripped = inner[m.len()..inner.len() - m.len()].to_string();
                text.replace_range(ba..bb, &stripped);
                sel_a = a;
                sel_b = a + stripped.chars().count();
            } else if text[..ba].ends_with(m) && text[bb..].starts_with(m) {
                text.replace_range(bb..bb + m.len(), "");
                text.replace_range(ba - m.len()..ba, "");
                sel_a = a - m.chars().count();
                sel_b = b - m.chars().count();
            } else {
                text.insert_str(bb, m);
                text.insert_str(ba, m);
                sel_a = a + m.chars().count();
                sel_b = b + m.chars().count();
            }
        }
        Edit::Prefix(_) | Edit::Heading(_) => {
            let p = if let Edit::Prefix(p) = edit { p } else { "" };
            let ls = line_start(text, ba);
            let le = line_end(text, bb);
            let block = text[ls..le].to_string();
            let strip = |l: &str| -> String {
                let t = l.trim_start_matches('#').trim_start_matches(' ');
                let t = if l.starts_with('#') { t } else { l };
                t.to_string()
            };
            let new_block: String = block
                .split('\n')
                .map(|l| match edit {
                    Edit::Heading(0) => strip(l),
                    Edit::Heading(h) => format!("{} {}", "#".repeat(h as usize), strip(l)),
                    _ => {
                        if l.starts_with(p) {
                            l[p.len()..].to_string()
                        } else {
                            format!("{p}{l}")
                        }
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            text.replace_range(ls..le, &new_block);
            sel_a = char_at(text, ls) + new_block.chars().count();
            sel_b = sel_a;
        }
        Edit::Link => {
            let label = if ba == bb { "link".to_string() } else { text[ba..bb].to_string() };
            let ins = format!("[{label}](https://)");
            text.replace_range(ba..bb, &ins);
            let url_at = a + 1 + label.chars().count() + 2;
            sel_a = url_at;
            sel_b = url_at + "https://".len();
        }
        Edit::CodeBlock => {
            let selected = text[ba..bb].to_string();
            let need_nl_before = ba > 0 && !text[..ba].ends_with('\n');
            let lang = if lang == "text" { "" } else { lang };
            let ins = format!("{}```{lang}\n{selected}\n```\n", if need_nl_before { "\n" } else { "" });
            text.replace_range(ba..bb, &ins);
            let inside = a + usize::from(need_nl_before) + 3 + lang.chars().count() + 1;
            sel_a = inside;
            sel_b = inside + selected.chars().count();
        }
        Edit::ToggleCheck => {
            let ls = line_start(text, ba);
            let line = &text[ls..];
            let trimmed = line.trim_start();
            let off = ls + (line.len() - trimmed.len());
            if trimmed.starts_with("- [ ] ") {
                text.replace_range(off..off + 5, "- [x]");
            } else if trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ") {
                text.replace_range(off..off + 5, "- [ ]");
            } else {
                text.insert_str(ls, "- [ ] ");
            }
            sel_a = char_at(text, line_end(text, ls));
            sel_b = sel_a;
        }
        Edit::Diagram(kind) => {
            let need_nl_before = ba > 0 && !text[..bb].ends_with('\n');
            let ins = fence_block(kind, need_nl_before);
            text.insert_str(bb, &ins);
            sel_a = char_at(text, bb) + ins.chars().count();
            sel_b = sel_a;
        }
        Edit::Divider => {
            let le = line_end(text, bb);
            text.insert_str(le, "\n\n---\n");
            sel_a = char_at(text, le) + 6;
            sel_b = sel_a;
        }
    }
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(sel_a), CCursor::new(sel_b))));
    state.store(ctx, id);
}

const WELCOME: &str = r#"# Welcome to Inkpad

Your notes are plain **Markdown files** in a folder on your computer, so you can sync them with *Git* or Syncthing and open them anywhere.

## Basics

- Folders on the left, tabs at the top
- Notes save automatically when you stop typing
- Right-click a note to rename, move or delete it
- Press F1 for all shortcuts

## To do

- [x] Open Inkpad
- [ ] Make a folder for THUAS
- [ ] Press Ctrl+Enter on this line to tick it

> Select text and press Ctrl+B for bold, or use the toolbar.

## Code blocks

Pick a language next to the **Code block** button, then click it. Press **Run** on a block (or Ctrl+R inside it) to see the output at the bottom.

```c
#include <stdio.h>

int main(void) {
    int age = 20;
    int *p = &age;   // p holds the address
    printf("value: %d\n", *p);
    return 0;
}
```

```rust
fn main() {
    let notes: Vec<&str> = vec!["pointers", "red team"];
    println!("{} notes", notes.len());
}
```

## Diagrams

Diagrams are written as fenced blocks that open inline in the note, and the Pop out button opens one in its own window.

```network
# home network
device Internet cloud 260 20
device R1 router 260 120 ip=192.168.1.1/24
device SW1 switch 260 220
device SRV1 server 80 320 ip=192.168.1.5/24
device PC1 pc 300 320 ip=192.168.1.10/24
device PC2 laptop 480 320 ip=192.168.1.11/24
link Internet R1
link R1 SW1
link SW1 SRV1
link SW1 PC1
link SW1 PC2
```

```db
table folders 40 40
  id int pk
  name text
table notes 320 40
  id int pk
  folder_id int fk=folders.id
  title text
  body text null
  updated timestamp
```
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_fence_blocks() {
        let n = fence_block(Kind::Network, false);
        assert!(n.starts_with("```network\n") && n.ends_with("\n```\n"));
        let d = fence_block(Kind::Db, true);
        assert!(d.starts_with("\n```db\n") && d.ends_with("\n```\n"));
        let mut text = format!("a{d}b");
        assert_eq!(markdown::diagram_blocks(&text).len(), 1);
        let body = markdown::diagram_blocks(&text)[0].body.clone();
        assert_eq!(text[body].trim_end(), Kind::Db.template());
        assert!(markdown::replace_block_body(&mut text, 1, "table x 0 0"));
    }
}
