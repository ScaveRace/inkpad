#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod chat;
mod config;
mod diagram;
mod export;
mod links;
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
            .with_min_inner_size([720.0, 480.0])
            .with_app_id("inkpad")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../packaging/inkpad.png")).unwrap_or_default()),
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
    /// `link`: pick a note to insert a [[link]] to, instead of running a command
    Palette { query: String, sel: usize, link: bool },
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

/// Everything the app can do, for shortcuts and the command palette (Ctrl+P).
#[derive(Clone, PartialEq)]
enum Cmd {
    NewNote,
    NewFolder,
    Save,
    CloseTab,
    NextTab,
    PrevTab,
    Rename,
    Move,
    Delete,
    Search,
    ToggleSidebar,
    ToggleChat,
    NewChat,
    ToggleOutput,
    RunBlock,
    Settings,
    ToggleTheme,
    Shortcuts,
    CheckUpdates,
    Format(Edit),
    Open(String, String),
    FollowLink,
    InsertLink,
    InsertText(String),
    ExportPdf,
    Print,
    ExportWord,
    CopyNoteImage,
    CopyDiagramImage,
    OpenExportFolder,
}

/// (command, name in the palette, shortcut shown next to it)
fn commands() -> Vec<(Cmd, &'static str, &'static str)> {
    vec![
        (Cmd::NewNote, "New note", "Ctrl+N"),
        (Cmd::NewFolder, "New folder", "Ctrl+Shift+N"),
        (Cmd::Save, "Save", "Ctrl+S"),
        (Cmd::CloseTab, "Close tab", "Ctrl+W"),
        (Cmd::NextTab, "Next tab", "Ctrl+Tab"),
        (Cmd::PrevTab, "Previous tab", "Ctrl+Shift+Tab"),
        (Cmd::Rename, "Rename note", "F2"),
        (Cmd::Move, "Move note to folder", ""),
        (Cmd::Delete, "Delete note", ""),
        (Cmd::Search, "Search notes", "Ctrl+Shift+F"),
        (Cmd::ToggleSidebar, "Show or hide sidebar", "Ctrl+\\"),
        (Cmd::ToggleChat, "AI assistant: open or focus", "Ctrl+L"),
        (Cmd::NewChat, "AI assistant: new chat", "Ctrl+Shift+L"),
        (Cmd::ToggleOutput, "Show or hide output panel", "Ctrl+Shift+O"),
        (Cmd::RunBlock, "Run code block at cursor", "Ctrl+R"),
        (Cmd::Settings, "Settings", "Ctrl+,"),
        (Cmd::ToggleTheme, "Toggle light and dark", "Ctrl+Shift+D"),
        (Cmd::Shortcuts, "Show shortcuts", "F1"),
        (Cmd::CheckUpdates, "Check for updates", ""),
        (Cmd::ExportPdf, "Export as PDF", "Ctrl+Shift+E"),
        (Cmd::Print, "Print (opens the PDF in your viewer)", ""),
        (Cmd::ExportWord, "Export as Word (.docx)", ""),
        (Cmd::CopyNoteImage, "Copy note as image (PNG)", "Ctrl+Shift+I"),
        (Cmd::CopyDiagramImage, "Copy diagram at cursor as image (PNG)", ""),
        (Cmd::OpenExportFolder, "Open export folder", ""),
        (Cmd::Format(Edit::Wrap("**")), "Bold", "Ctrl+B"),
        (Cmd::Format(Edit::Wrap("*")), "Italic", "Ctrl+I"),
        (Cmd::Format(Edit::Wrap("~~")), "Strikethrough", ""),
        (Cmd::Format(Edit::Wrap("`")), "Inline code", "Ctrl+E"),
        (Cmd::Format(Edit::Link), "Link", "Ctrl+K"),
        (Cmd::InsertLink, "Link to another note", "Ctrl+Shift+K"),
        (Cmd::FollowLink, "Open the note link at the cursor", "Alt+Enter"),
        (Cmd::Format(Edit::Heading(1)), "Heading 1", "Ctrl+1"),
        (Cmd::Format(Edit::Heading(2)), "Heading 2", "Ctrl+2"),
        (Cmd::Format(Edit::Heading(3)), "Heading 3", "Ctrl+3"),
        (Cmd::Format(Edit::Heading(0)), "Normal text", "Ctrl+0"),
        (Cmd::Format(Edit::Prefix("- ")), "Bulleted list", ""),
        (Cmd::Format(Edit::Prefix("- [ ] ")), "Checklist", ""),
        (Cmd::Format(Edit::ToggleCheck), "Toggle checkbox", "Ctrl+Enter"),
        (Cmd::Format(Edit::Prefix("> ")), "Quote", ""),
        (Cmd::Format(Edit::Divider), "Divider", ""),
        (Cmd::Format(Edit::CodeBlock), "Insert code block", "Ctrl+Shift+C"),
        (Cmd::Format(Edit::Diagram(Kind::Network)), "Insert network diagram", ""),
        (Cmd::Format(Edit::Diagram(Kind::Db)), "Insert database diagram", ""),
    ]
}

/// Every word of the query appears in the name (case does not matter).
fn palette_match(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

/// What a click on a diagram container's buttons asks for.
#[derive(Clone, Copy, PartialEq)]
enum BoxAct {
    Source,
    PopOut,
    BringBack,
    CopySql,
    CopyImage,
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
    chat: chat::Chat,
    show_sidebar: bool,
    focus_search: bool,
    /// The chat box had keyboard focus at the start of this frame
    chat_has_focus: bool,
    /// Editor whose cursor must be forgotten (its text was replaced)
    reset_cursor_key: Option<String>,
    follow_link: bool,
    insert_text: Option<String>,
    /// bumped whenever notes on disk may have changed (for backlinks)
    notes_gen: u64,
    /// (tab key, notes_gen) -> notes linking to it
    backlinks: Option<((String, u64), Vec<(String, String)>)>,
    /// an export to run (needs the egui context, so it runs in ui())
    pending_export: Option<Cmd>,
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
            chat: chat::Chat::default(),
            show_sidebar: true,
            focus_search: false,
            chat_has_focus: false,
            reset_cursor_key: None,
            follow_link: false,
            insert_text: None,
            notes_gen: 0,
            backlinks: None,
            pending_export: None,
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
        self.notes_gen += 1;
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
                self.notes_gen += 1;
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
        // egui ignores Shift when a pattern doesn't ask for it, so every
        // Ctrl+Shift+X has to be checked before its Ctrl+X.
        if act(cmd_shift(Key::P)) {
            self.open_palette();
        }
        let shifted = [
            (Key::N, Cmd::NewFolder),
            (Key::F, Cmd::Search),
            (Key::L, Cmd::NewChat),
            (Key::O, Cmd::ToggleOutput),
            (Key::D, Cmd::ToggleTheme),
            (Key::C, Cmd::Format(Edit::CodeBlock)),
            (Key::K, Cmd::InsertLink),
            (Key::E, Cmd::ExportPdf),
            (Key::I, Cmd::CopyNoteImage),
        ];
        for (k, c) in shifted {
            if act(cmd_shift(k)) {
                self.run_cmd(c, now);
            }
        }
        if act(KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)) {
            self.run_cmd(Cmd::PrevTab, now);
        }
        if act(KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)) {
            self.run_cmd(Cmd::NextTab, now);
        }
        if act(cmd(Key::P)) {
            self.open_palette();
        }
        let chat_focused = ctx.memory(|m| m.has_focus(chat::input_id()));
        let plain = [
            (Key::S, Cmd::Save),
            (Key::N, Cmd::NewNote),
            (Key::W, Cmd::CloseTab),
            (Key::L, Cmd::ToggleChat),
            (Key::Backslash, Cmd::ToggleSidebar),
            (Key::Comma, Cmd::Settings),
        ];
        for (k, c) in plain {
            if act(cmd(k)) {
                self.run_cmd(c, now);
            }
        }
        // note formatting, not while typing in the chat box
        if !chat_focused {
            let fmt = [
                (Key::B, Edit::Wrap("**")),
                (Key::I, Edit::Wrap("*")),
                (Key::E, Edit::Wrap("`")),
                (Key::K, Edit::Link),
                (Key::Enter, Edit::ToggleCheck),
                (Key::Num1, Edit::Heading(1)),
                (Key::Num2, Edit::Heading(2)),
                (Key::Num3, Edit::Heading(3)),
                (Key::Num0, Edit::Heading(0)),
            ];
            for (k, e) in fmt {
                if act(cmd(k)) {
                    self.pending = Some(e);
                }
            }
            if act(cmd(Key::R)) {
                self.run_cmd(Cmd::RunBlock, now);
            }
        }
        // Alt+1..9 jumps to a tab
        let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (i, k) in nums.into_iter().enumerate() {
            if act(KeyboardShortcut::new(Modifiers::ALT, k)) && i < self.tabs.len() {
                self.active = Some(i);
                self.focus_editor = true;
            }
        }
        if act(KeyboardShortcut::new(Modifiers::ALT, Key::Enter)) {
            self.run_cmd(Cmd::FollowLink, now);
        }
        if act(KeyboardShortcut::new(Modifiers::NONE, Key::F2)) {
            self.run_cmd(Cmd::Rename, now);
        }
        if act(KeyboardShortcut::new(Modifiers::NONE, Key::F1)) {
            self.run_cmd(Cmd::Shortcuts, now);
        }
    }

    fn open_palette(&mut self) {
        self.dialog = Dialog::Palette { query: String::new(), sel: 0, link: false };
    }

    fn run_cmd(&mut self, c: Cmd, now: f64) {
        let current = self.active.map(|a| (self.tabs[a].folder.clone(), self.tabs[a].title.clone()));
        match c {
            Cmd::NewNote => {
                let folder = current.map(|c| c.0).unwrap_or_default();
                self.dialog = Dialog::NewNote { folder, title: String::new(), err: String::new() };
            }
            Cmd::NewFolder => self.dialog = Dialog::NewFolder { name: String::new(), err: String::new() },
            Cmd::Save => {
                if let Some(a) = self.active {
                    if self.tabs[a].dirty() {
                        self.save(a, now)
                    } else {
                        self.say("Already saved", now)
                    }
                }
            }
            Cmd::CloseTab => {
                if let Some(a) = self.active {
                    if self.tabs[a].dirty() {
                        self.dialog = Dialog::ConfirmClose { idx: a };
                    } else {
                        self.close(a);
                    }
                }
            }
            Cmd::NextTab | Cmd::PrevTab if !self.tabs.is_empty() => {
                let n = self.tabs.len();
                let step = if c == Cmd::NextTab { 1 } else { n - 1 };
                self.active = Some(self.active.map(|a| (a + step) % n).unwrap_or(0));
                self.focus_editor = true;
            }
            Cmd::NextTab | Cmd::PrevTab => {}
            Cmd::Rename => {
                if let Some((folder, title)) = current {
                    self.dialog = Dialog::Rename { folder, old: title.clone(), new: title, err: String::new() };
                }
            }
            Cmd::Move => {
                if let Some((folder, title)) = current {
                    self.dialog = Dialog::Move { to: folder.clone(), folder, title, err: String::new() };
                }
            }
            Cmd::Delete => {
                if let Some((folder, title)) = current {
                    self.dialog = Dialog::ConfirmDelete { folder, title };
                }
            }
            Cmd::Search => {
                self.show_sidebar = true;
                self.focus_search = true;
            }
            Cmd::ToggleSidebar => self.show_sidebar = !self.show_sidebar,
            Cmd::ToggleChat => {
                let focused = self.chat.open && self.chat_has_focus;
                if !self.chat.open {
                    self.chat.open = true;
                    self.chat.focus_input = true;
                } else if focused {
                    self.chat.open = false;
                    self.focus_editor = true;
                } else {
                    self.chat.focus_input = true;
                }
            }
            Cmd::NewChat => {
                self.chat_event(chat::Event::Clear, now);
                self.chat.open = true;
                self.chat.focus_input = true;
            }
            Cmd::ToggleOutput => self.show_output = !self.show_output,
            Cmd::RunBlock => self.run_at_cursor = true,
            Cmd::Settings => self.dialog = Dialog::Settings { path: self.store.root.display().to_string(), err: String::new() },
            Cmd::ToggleTheme => {
                self.dark = !self.dark;
                self.layout_cache.clear();
            }
            Cmd::Shortcuts => self.dialog = Dialog::Shortcuts,
            Cmd::CheckUpdates => {
                self.updates.start(true);
                self.update_dismissed = false;
                self.say("Checking for updates…", now);
            }
            Cmd::Format(e) => self.pending = Some(e),
            Cmd::Open(folder, title) => self.open(&folder, &title, now),
            Cmd::FollowLink => self.follow_link = true,
            Cmd::InsertLink => {
                if self.active.is_some() {
                    self.dialog = Dialog::Palette { query: String::new(), sel: 0, link: true };
                }
            }
            Cmd::InsertText(t) => self.insert_text = Some(t),
            Cmd::ExportPdf | Cmd::Print | Cmd::ExportWord | Cmd::CopyNoteImage | Cmd::CopyDiagramImage => self.pending_export = Some(c),
            Cmd::OpenExportFolder => {
                let dir = config::export_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_in_file_manager(&dir);
            }
        }
    }

    // ---------- export

    fn export(&mut self, ctx: &egui::Context, c: Cmd, now: f64) {
        use export::layout::{layout, Opts, Page};
        let Some(a) = self.active else {
            self.say("Open a note first", now);
            return;
        };
        let (title, text) = (self.tabs[a].title.clone(), self.tabs[a].text.clone());
        let blocks = export::parse(&text);
        let save = |app: &mut App, ext: &str, bytes: Vec<u8>| {
            let dir = config::export_dir();
            let result = std::fs::create_dir_all(&dir).and_then(|_| {
                let path = export::free_path(&dir, &export::file_name(&title, ext));
                std::fs::write(&path, bytes).map(|_| path)
            });
            match result {
                Ok(path) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    app.say(format!("Saved {name} in {}", short_path(&dir.display().to_string())), now);
                }
                Err(e) => app.say(format!("Export failed: {e}"), now),
            }
        };
        match c {
            Cmd::ExportPdf => {
                let pdf = export::pdf::write(&layout(&blocks, Opts::a4()), &title);
                save(self, "pdf", pdf);
            }
            Cmd::ExportWord => {
                let docx = export::docx::write(&blocks, &title);
                save(self, "docx", docx);
            }
            Cmd::Print => {
                let pdf = export::pdf::write(&layout(&blocks, Opts::a4()), &title);
                let dir = std::env::temp_dir().join("inkpad-print");
                let path = dir.join(export::file_name(&title, "pdf"));
                match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, pdf)) {
                    Ok(()) => {
                        open_external(&path.display().to_string());
                        self.say("Opened in your PDF viewer. Print from there.", now);
                    }
                    Err(e) => self.say(format!("Print failed: {e}"), now),
                }
            }
            Cmd::CopyNoteImage => {
                let pages = layout(&blocks, Opts::image());
                match copy_image(ctx, &pages[0]) {
                    Ok(()) => self.say("Note copied as image", now),
                    Err(e) => self.say(e, now),
                }
            }
            Cmd::CopyDiagramImage => {
                let c = self.editor_selection(ctx, a).start;
                let diagrams = markdown::diagram_blocks(&text);
                let at = diagrams.iter().find(|b| c >= byte_at(&text, b.open_chars.start) && c <= b.body.end + 4).or(diagrams.first());
                match at {
                    Some(b) => {
                        let (ops, w, h) = export::diagram::render(b.kind, &text[b.body.clone()]);
                        match copy_image(ctx, &Page { w, h, ops }) {
                            Ok(()) => self.say("Diagram copied as image", now),
                            Err(e) => self.say(e, now),
                        }
                    }
                    None => self.say("This note has no diagram", now),
                }
            }
            _ => {}
        }
    }

    // ---------- AI chat

    /// Selection of the active note's editor as a byte range.
    fn editor_selection(&self, ctx: &egui::Context, a: usize) -> std::ops::Range<usize> {
        let text = &self.tabs[a].text;
        let id = Id::unique(("editor", self.tabs[a].key()));
        let n = text.chars().count();
        let state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let (x, y) = state.cursor.char_range().map(|r| (r.primary.index.0.min(n), r.secondary.index.0.min(n))).unwrap_or((n, n));
        byte_at(text, x.min(y))..byte_at(text, x.max(y))
    }

    fn chat_send(&mut self, ctx: &egui::Context, request: String) {
        let user = chat::Msg { user: true, raw: request.clone(), done: Vec::new(), error: None, undo: None };
        let Some(a) = self.active else {
            self.chat.msgs.push(user);
            self.chat.msgs.push(chat::Msg { user: false, raw: String::new(), done: Vec::new(), error: Some("Open a note first. The assistant works on the open note.".into()), undo: None });
            return;
        };
        let sel = self.editor_selection(ctx, a);
        let tab = &self.tabs[a];
        let key = tab.key();
        let mut diagram_sel: Vec<(usize, String)> =
            self.diagrams.iter().filter(|((k, _), _)| *k == key).filter_map(|((_, n), d)| d.selection().map(|s| (*n, s))).collect();
        diagram_sel.sort();
        let note = chat::NoteContext { folder: tab.folder.clone(), title: tab.title.clone(), text: tab.text.clone(), sel: sel.clone(), diagram_sel };
        let mut history = self.chat.history();
        history.push((ai::Role::User, chat::context_message(&note, &request)));
        let pending = chat::Pending { tab_key: key, folder: tab.folder.clone(), sel_text: tab.text[sel.clone()].to_string(), sel };
        self.chat.msgs.push(user);
        self.chat.msgs.push(chat::Msg { user: false, raw: String::new(), done: Vec::new(), error: None, undo: None });
        let job = ai::Job::start(&self.chat.settings, history, ctx.clone());
        self.chat.job = Some((job, pending));
    }

    /// Forget the editor's cursor after the text was replaced from outside.
    fn reset_cursor(&self, ctx: &egui::Context, key: &str) {
        let id = Id::unique(("editor", key.to_string()));
        if let Some(mut st) = egui::text_edit::TextEditState::load(ctx, id) {
            st.cursor.set_char_range(None);
            st.store(ctx, id);
        }
    }

    /// When the answer is complete, apply its actions to the note.
    fn chat_poll(&mut self, ctx: &egui::Context, now: f64) {
        let Some((job, _)) = &self.chat.job else { return };
        let (text, _, done, error) = job.snapshot();
        if !done {
            return;
        }
        let Some((_, pending)) = self.chat.job.take() else { return };
        let (_, actions, unfinished) = chat::parse_reply(&text);
        let ti = self.tabs.iter().position(|t| t.key() == pending.tab_key);
        let before = ti.map(|i| self.tabs[i].text.clone());
        let (mut done_lines, mut errors) = (Vec::new(), Vec::new());
        for act in &actions {
            match act {
                chat::Action::NewNote(title, body) => {
                    let f = pending.folder.clone();
                    let result = self.store.create_note(&f, title).and_then(|_| self.store.write(&f, title, body));
                    match result {
                        Ok(()) => {
                            self.refresh();
                            self.open(&f, title, now);
                            done_lines.push(act.describe());
                        }
                        Err(e) => errors.push(format!("Could not create “{title}”: {e}")),
                    }
                }
                _ => match ti {
                    Some(i) => match chat::apply(&mut self.tabs[i].text, act, &pending.sel, &pending.sel_text) {
                        Ok(()) => done_lines.push(act.describe()),
                        Err(e) => errors.push(e),
                    },
                    None => errors.push("The note was closed before the answer came".into()),
                },
            }
        }
        if unfinished {
            errors.push("The answer stopped in the middle of a change, so that part was not applied.".into());
        }
        let mut undo = None;
        if let (Some(i), Some(old)) = (ti, before) {
            chat::tidy_diagrams(&mut self.tabs[i].text, &old);
            if self.tabs[i].text != old {
                self.tabs[i].last_edit = now;
                self.reset_cursor(ctx, &pending.tab_key);
                undo = Some((pending.tab_key.clone(), old));
            }
        }
        if let Some(e) = error {
            errors.insert(0, e);
        }
        if let Some(m) = self.chat.msgs.last_mut() {
            m.raw = text;
            m.done = done_lines;
            m.undo = undo;
            m.error = if errors.is_empty() { None } else { Some(errors.join("\n")) };
        }
    }

    fn chat_event(&mut self, ev: chat::Event, now: f64) {
        match ev {
            chat::Event::Send(_) => {} // needs the egui context, handled in ui()
            chat::Event::Stop => {
                if let Some((j, _)) = &self.chat.job {
                    j.stop();
                }
            }
            chat::Event::Undo(i) => {
                let Some((key, old)) = self.chat.msgs.get_mut(i).and_then(|m| m.undo.take()) else { return };
                match self.tabs.iter().position(|t| t.key() == key) {
                    Some(ti) => {
                        self.tabs[ti].text = old;
                        self.tabs[ti].last_edit = now;
                        self.chat.msgs[i].done.push("Undone".into());
                        self.reset_cursor_key = Some(key);
                    }
                    None => self.say("Open the note again to undo", now),
                }
            }
            chat::Event::Clear => {
                if let Some((j, _)) = self.chat.job.take() {
                    j.stop();
                }
                self.chat.msgs.clear();
            }
            chat::Event::Close => {
                self.chat.open = false;
                self.focus_editor = true;
            }
            chat::Event::FocusEditor => self.focus_editor = true,
            chat::Event::OpenSettings => self.run_cmd(Cmd::Settings, now),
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
                .hint_text("Search notes (Ctrl+Shift+F)")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(10, 8)),
        );
        if search.changed() {
            self.hits = self.store.search(&self.query);
        }
        if self.focus_search {
            search.request_focus();
            self.focus_search = false;
        }
        if search.lost_focus() {
            let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if enter && let Some(h) = self.hits.first().cloned() {
                self.open(&h.folder, &h.title, now);
            } else if esc || enter {
                self.focus_editor = true;
            }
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
                if theme::icon_button(ui, theme::Icon::Gear, "Settings (Ctrl+,)", &t).clicked() {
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
            ui.menu_button("Export", |ui| {
                for (c, label) in [
                    (Cmd::ExportPdf, "PDF  (Ctrl+Shift+E)"),
                    (Cmd::Print, "Print…"),
                    (Cmd::ExportWord, "Word (.docx)"),
                    (Cmd::CopyNoteImage, "Copy note as image  (Ctrl+Shift+I)"),
                    (Cmd::CopyDiagramImage, "Copy diagram as image"),
                    (Cmd::OpenExportFolder, "Open export folder"),
                ] {
                    if ui.button(label).clicked() {
                        self.run_cmd(c, now);
                        ui.close();
                    }
                }
            });
            theme::separator(ui, &t);
            if tool(ui, RichText::new("AI").family(theme::semibold()), "AI assistant (Ctrl+L)") {
                if self.chat.open {
                    self.chat.open = false;
                } else {
                    self.run_cmd(Cmd::ToggleChat, now);
                }
            }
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
        if let Some(ins) = self.insert_text.take() {
            insert_at_cursor(ui.ctx(), edit_id, &mut self.tabs[a].text, &ins);
            self.tabs[a].last_edit = now;
            self.focus_editor = true;
        }
        let back_key = (self.tabs[a].key(), self.notes_gen);
        if self.backlinks.as_ref().map(|b| &b.0) != Some(&back_key) {
            let list = self.backlinks_for(&self.tabs[a].folder.clone(), &self.tabs[a].title.clone());
            self.backlinks = Some((back_key, list));
        }
        let backlinks = self.backlinks.as_ref().map(|b| b.1.clone()).unwrap_or_default();
        let mut open_link: Option<String> = None;
        let mut open_note: Option<(String, String)> = None;
        let follow_link = std::mem::take(&mut self.follow_link);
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
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{crumb}  /  {}", tab.title)).size(12.5).color(t.muted));
                        if !backlinks.is_empty() {
                            ui.add_space(14.0);
                            ui.label(RichText::new("Linked from").size(12.5).color(t.faint));
                            for (f, n) in &backlinks {
                                let r = ui.add(egui::Label::new(RichText::new(n).size(12.5).color(t.muted).underline()).sense(Sense::click()));
                                if r.on_hover_text(if f.is_empty() { "Inbox".to_string() } else { f.clone() }).clicked() {
                                    open_note = Some((f.clone(), n.clone()));
                                }
                            }
                        }
                    });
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
                    // Ctrl+click (⌘+click) or Alt+Enter on a [[note link]] opens it
                    let clicked_link = out.response.clicked() && ui.input(|i| i.modifiers.command);
                    if clicked_link || follow_link {
                        if let Some(r) = out.cursor_range {
                            let b = byte_at(&tab.text, r.primary.index.0);
                            match links::link_at(&tab.text, b) {
                                Some(l) => open_link = Some(l.target),
                                None if follow_link => *status = ("Put the cursor on a [[note link]] first".into(), now),
                                None => {}
                            }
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
        if let Some(target) = open_link {
            self.open_link(&target, now);
        }
        if let Some((f, n)) = open_note {
            self.open(&f, &n, now);
        }
    }

    /// Opens the note a [[link]] points to, creating it when it doesn't exist.
    fn open_link(&mut self, target: &str, now: f64) {
        let current = self.active.map(|a| self.tabs[a].folder.clone()).unwrap_or_default();
        if let Some((f, n)) = links::resolve(target, &current, &self.folders) {
            self.open(&f, &n, now);
            return;
        }
        let (f, n) = links::new_target(target, &current, &self.folders);
        match self.store.create_note(&f, &n) {
            Ok(()) => {
                self.refresh();
                self.open(&f, &n, now);
                self.say(format!("Created “{n}”"), now);
            }
            Err(e) => self.say(format!("Can't create “{n}”: {e}"), now),
        }
    }

    /// Text of a note: the open tab's text if it is open, else from disk.
    fn note_text(&self, folder: &str, title: &str) -> Option<String> {
        match self.tabs.iter().find(|t| t.folder == folder && t.title == title) {
            Some(t) => Some(t.text.clone()),
            None => self.store.read(folder, title).ok(),
        }
    }

    /// Notes that contain a [[link]] to folder/title.
    fn backlinks_for(&self, folder: &str, title: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for f in &self.folders {
            for n in &f.notes {
                if f.name == folder && n == title {
                    continue;
                }
                let Some(text) = self.note_text(&f.name, n) else { continue };
                if !text.contains("[[") {
                    continue;
                }
                if links::links(&text).iter().any(|l| links::points_to(l, &f.name, folder, title, &self.folders)) {
                    out.push((f.name.clone(), n.clone()));
                }
            }
        }
        out
    }

    /// After folder/old was renamed to new: rewrite every link to it.
    /// `before` is the folder list from before the rename. Returns how many notes changed.
    fn update_links_after_rename(&mut self, folder: &str, old: &str, new: &str, before: &[Folder], now: f64) -> usize {
        let mut changed = 0;
        for f in before {
            for n in &f.notes {
                // the renamed note itself now lives under its new title
                let title = if f.name == folder && n == old { new } else { n.as_str() };
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.folder == f.name && t.title == title) {
                    if let Some(t) = links::rename_links(&tab.text, &f.name, folder, old, new, before) {
                        tab.text = t;
                        tab.last_edit = now;
                        changed += 1;
                    }
                    continue;
                }
                let Ok(text) = self.store.read(&f.name, title) else { continue };
                if let Some(t) = links::rename_links(&text, &f.name, folder, old, new, before) {
                    if self.store.write(&f.name, title, &t).is_ok() {
                        changed += 1;
                    }
                }
            }
        }
        changed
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
        let palette_items: Vec<(Cmd, String, &'static str)> = if let Dialog::Palette { link: true, .. } = self.dialog {
            let mut v = Vec::new();
            for f in &self.folders {
                let place = if f.name.is_empty() { "Inbox" } else { &f.name };
                for n in &f.notes {
                    let text = format!("[[{}]]", links::link_text(&f.name, n, &self.folders));
                    v.push((Cmd::InsertText(text), format!("{n}  ({place})"), ""));
                }
            }
            v
        } else if matches!(self.dialog, Dialog::Palette { .. }) {
            let mut v: Vec<(Cmd, String, &'static str)> = commands().into_iter().map(|(c, l, k)| (c, l.to_string(), k)).collect();
            for f in &self.folders {
                let place = if f.name.is_empty() { "Inbox" } else { &f.name };
                for n in &f.notes {
                    v.push((Cmd::Open(f.name.clone(), n.clone()), format!("Open: {n}  ({place})"), ""));
                }
            }
            v
        } else {
            Vec::new()
        };
        let check_updates = &mut self.check_updates;
        let updates = &self.updates;
        let ai_settings = &mut self.chat.settings;
        let ai_models = self.chat.models.clone();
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
                            let before = app.folders.clone();
                            match app.store.rename_note(&f, &o, &n) {
                                Ok(()) => {
                                    for tab in app.tabs.iter_mut().filter(|x| x.folder == f && x.title == o) {
                                        tab.title = n.clone();
                                    }
                                    let updated = app.update_links_after_rename(&f, &o, &n, &before, now);
                                    if updated > 0 {
                                        app.say(format!("Renamed, links updated in {updated} notes"), now);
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
                    ui.add_space(18.0);
                    theme::dialog_title(ui, "Export folder", &t);
                    ui.label(RichText::new("PDF and Word exports are saved here.").size(12.5).color(t.muted));
                    let mut dir = config::get("export_dir").unwrap_or_default();
                    let hint = config::export_dir().display().to_string();
                    if ui.add(egui::TextEdit::singleline(&mut dir).hint_text(hint).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).margin(egui::Margin::symmetric(10, 8))).changed() {
                        let _ = config::set("export_dir", dir.trim());
                    }
                    ui.add_space(18.0);
                    theme::dialog_title(ui, "AI assistant", &t);
                    ui.label(RichText::new("Address of a local AI server with the OpenAI chat API, for example llama.cpp's llama-server or LM Studio. Nothing leaves your computer unless you enter a remote address.").size(12.5).color(t.muted));
                    ui.add_space(6.0);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        for (name, url) in ai::PRESETS {
                            if ui.small_button(name).on_hover_text(url).clicked() {
                                ai_settings.url = url.to_string();
                                changed = true;
                            }
                        }
                    });
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut ai_settings.url).hint_text(ai::DEFAULT_URL).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).margin(egui::Margin::symmetric(10, 8)))
                        .changed();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Model").size(12.5).color(t.muted));
                        changed |= ui.add(egui::TextEdit::singleline(&mut ai_settings.model).hint_text("empty = the loaded one").desired_width(230.0)).changed();
                        if ui.button("Load models").on_hover_text("Ask the server which models it has").clicked() {
                            ai::load_models(ai_settings, ai_models.clone(), ctx.clone());
                        }
                    });
                    match ai_models.lock().map(|g| g.clone()).unwrap_or_default() {
                        ai::Models::Idle => {}
                        ai::Models::Loading => {
                            ui.label(RichText::new("Asking the server…").size(12.5).color(t.muted));
                        }
                        ai::Models::Ready(list) if list.is_empty() => {
                            ui.label(RichText::new("The server answered but has no models loaded.").size(12.5).color(t.muted));
                        }
                        ai::Models::Ready(list) => {
                            ui.horizontal_wrapped(|ui| {
                                for m in list {
                                    if ui.selectable_label(ai_settings.model == m, &m).clicked() {
                                        ai_settings.model = m.clone();
                                        changed = true;
                                    }
                                }
                            });
                        }
                        ai::Models::Failed(e) => theme::error(ui, &e, &t),
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("API key").size(12.5).color(t.muted));
                        changed |= ui.add(egui::TextEdit::singleline(&mut ai_settings.key).password(true).hint_text("only if the server needs one").desired_width(230.0)).changed();
                    });
                    if changed {
                        ai_settings.save();
                    }
                    let (ok, cancel) = theme::dialog_buttons(ui, "Use this folder", &t);
                    if ok {
                        let p = config::expand(path);
                        action = Some(Box::new(move |app: &mut App| app.switch_root(p, now)));
                    }
                    close |= cancel;
                });
                close |= esc;
            }
            Dialog::Palette { query, sel, link } => {
                let hint = if *link { "Note to link to. Up and Down to pick, Enter to insert." } else { "Type a command or a note title. Up and Down to pick, Enter to run." };
                let esc = modal("palette", ctx, &mut |ui| {
                    ui.set_width(540.0);
                    let shown: Vec<usize> = palette_items.iter().enumerate().filter(|(_, it)| palette_match(&it.1, query)).map(|(i, _)| i).collect();
                    let (down, up, enter) = ui.input_mut(|i| {
                        (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter))
                    });
                    if down {
                        *sel += 1;
                    }
                    if up {
                        *sel = sel.saturating_sub(1);
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(query)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    r.request_focus();
                    if r.changed() {
                        *sel = 0;
                    }
                    *sel = (*sel).min(shown.len().saturating_sub(1));
                    ui.add_space(8.0);
                    let mut picked = if enter { shown.get(*sel).copied() } else { None };
                    egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                        if shown.is_empty() {
                            ui.label(RichText::new("Nothing found").color(t.muted));
                        }
                        for (row, &i) in shown.iter().enumerate() {
                            let (_, label, keys) = &palette_items[i];
                            let selected = row == *sel;
                            let r = theme::row(ui, label, (!keys.is_empty()).then_some(*keys), selected, 8.0, &t);
                            if selected && (up || down) {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                    if let Some(i) = picked {
                        let c = palette_items[i].0.clone();
                        action = Some(Box::new(move |app: &mut App| {
                            app.dialog = Dialog::None;
                            app.run_cmd(c, now);
                        }));
                    }
                });
                close |= esc;
            }
            Dialog::Shortcuts => {
                let esc = modal("keys", ctx, &mut |ui| {
                    theme::dialog_title(ui, "Shortcuts", &t);
                    ui.set_width(460.0);
                    let mac = cfg!(target_os = "macos");
                    let keys = |k: &str| if mac { k.replace("Ctrl+Tab", "⌃Tab").replace("Ctrl+", "⌘").replace("Alt+", "⌥") } else { k.to_string() };
                    let mut list: Vec<(String, String)> = vec![("Ctrl+P".into(), "Command palette: every action and every note".into())];
                    list.extend(commands().into_iter().filter(|c| !c.2.is_empty()).map(|(_, l, k)| (k.to_string(), l.to_string())));
                    list.push(("Alt+1 … 9".into(), "Go to tab 1 to 9".into()));
                    list.push(("Enter".into(), "In search: open the first result. In the chat: send".into()));
                    list.push(("Shift+Enter".into(), "New line in the chat box".into()));
                    list.push(("Esc".into(), "Back to the note (from search or chat), or close a dialog".into()));
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                            for (k, d) in &list {
                                ui.label(RichText::new(keys(k)).monospace().color(t.text));
                                ui.label(RichText::new(d).color(t.muted));
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new("Diagrams").family(theme::semibold()).color(t.text));
                    ui.add(egui::Label::new(RichText::new("network and db blocks open inline in the note. Source shows their text, Pop out opens a window, and the Diagram menu in the toolbar inserts a new one. Inside a diagram: F fits it, L links, P pings, Delete removes the selection, Esc cancels.").size(12.5).color(t.muted)).wrap());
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

        self.chat_has_focus = ctx.memory(|m| m.has_focus(chat::input_id()));
        if matches!(self.dialog, Dialog::None) {
            self.shortcuts(&ctx, now);
        }
        self.chat_poll(&ctx, now);
        if let Some(c) = self.pending_export.take() {
            self.export(&ctx, c, now);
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

        if self.show_sidebar {
            egui::Panel::left("sidebar")
                .resizable(true)
                .default_size(270.0)
                .size_range(200.0..=420.0)
                .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(12, 0)).stroke(egui::Stroke::NONE))
                .show(ui, |ui| {
                    egui::Panel::bottom("sidebar-footer").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| self.sidebar_footer(ui));
                    self.sidebar(ui, now);
                });
        }

        if self.chat.open {
            let title = self.active.map(|a| self.tabs[a].title.clone());
            let mut events = Vec::new();
            egui::Panel::right("chat")
                .resizable(true)
                .default_size(380.0)
                .size_range(300.0..=720.0)
                .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(14, 0)))
                .show(ui, |ui| events = self.chat.ui(ui, &t, title.as_deref()));
            for ev in events {
                match ev {
                    chat::Event::Send(text) => self.chat_send(&ctx, text),
                    other => self.chat_event(other, now),
                }
            }
        }
        if let Some(key) = self.reset_cursor_key.take() {
            self.reset_cursor(&ctx, &key);
        }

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
        BoxAct::CopyImage => {
            let (ops, w, h) = export::diagram::render(d.kind, d.body());
            *status = match copy_image(ctx, &export::layout::Page { w, h, ops }) {
                Ok(()) => ("Diagram copied as image".into(), now),
                Err(e) => (e, now),
            };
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
    let mut buttons = vec![("Pop out", 66.0, BoxAct::PopOut), ("Source", 60.0, BoxAct::Source), ("Copy image", 86.0, BoxAct::CopyImage)];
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
/// Puts a rendered page on the clipboard as an image. On Wayland, wl-copy
/// is used when it is installed (the image then stays after Inkpad closes).
fn copy_image(ctx: &egui::Context, page: &export::layout::Page) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        use std::io::Write;
        let spawned = std::process::Command::new("wl-copy")
            .args(["--type", "image/png"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = spawned {
            let png = export::raster::png(page, 2.0);
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(&png).map_err(|e| format!("Copy failed: {e}"))?;
            }
            // wl-copy forks into the background once it has the data
            let _ = child.wait();
            return Ok(());
        }
    }
    let (w, h, rgba) = export::raster::rgba(page, 2.0);
    ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba));
    Ok(())
}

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

/// Replaces the selection (or inserts at the cursor) and puts the cursor after it.
fn insert_at_cursor(ctx: &egui::Context, id: Id, text: &mut String, ins: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let n = text.chars().count();
    let (a, b) = state.cursor.char_range().map(|r| {
        let (x, y) = (r.primary.index.0.min(n), r.secondary.index.0.min(n));
        (x.min(y), x.max(y))
    }).unwrap_or((n, n));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    text.replace_range(ba..bb, ins);
    let c = a + ins.chars().count();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(c))));
    state.store(ctx, id);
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
