//! The AI chat panel on the right. The model sees the open note, the
//! selection and what is selected in a diagram, and changes the note by
//! writing small action tags in its answer:
//!
//!   <replace_note>..</replace_note>          the whole note
//!   <replace_selection>..</replace_selection> the selected text, or insert at the cursor
//!   <append>..</append>                      add to the end
//!   <replace_block n="2">..</replace_block>  the body of fenced block 2
//!   <new_note title="..">..</new_note>       a new note in the same folder
//!
//! Tags work with any model, also small local ones without tool calling.

use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align, Id, Key, Layout, Modifiers, RichText};

use crate::ai;
use crate::theme::{self, Theme};

/// Notes longer than this are cut before they go to the model.
const MAX_NOTE_CHARS: usize = 40_000;

pub const SYSTEM_PROMPT: &str = r#"You are the assistant inside Inkpad, a Markdown notes app. You see the user's open note and help with it. You can change the note yourself by writing action tags in your answer. Text outside the tags is shown in the chat, so keep it short (one or two sentences about what you did, or a direct answer to a question).

Actions. Use them only when the user wants something written or changed:
<replace_selection>new text</replace_selection>
  Replaces the selected text. If nothing is selected it inserts at the cursor. Best for "change this", "rewrite the selection", "add X here".
<replace_block n="N">new body</replace_block>
  Replaces the lines between the fences of fenced block N (blocks are listed in the context). Best for changing a diagram or a code block. Write only the body, without the ``` fence lines.
<append>text</append>
  Adds text at the end of the note.
<replace_note>full new note</replace_note>
  Replaces the whole note. Use it to write or restructure a whole document. Keep everything the user did not ask to change.
<new_note title="Title">text</new_note>
  Creates a new note in the same folder and opens it.

Rules:
- Write plain Markdown inside the tags. Do not wrap tag content in an extra code fence unless the content itself is a fenced block (like a whole diagram inserted with replace_selection or append).
- Use the smallest action that does the job. Never repeat the note in the chat text.
- If the user only asks a question, answer without tags.

Inkpad diagrams are fenced blocks with their own line format.

Network diagram, fence language `network`:
```network
# comments start with #
device ISP cloud 260 0 label="Internet"
device R1 router 260 140 ip=192.168.1.1/24
device SW1 switch 260 280
device PC1 pc 120 420 ip=192.168.1.10/24 label="Desktop"
device SRV1 server 400 420 ip=192.168.1.20/24 label="NAS"
link ISP R1 label="WAN"
link R1 SW1
link SW1 PC1
link SW1 SRV1
```
- `device <id> <type> <x> <y> [ip=a.b.c.d/prefix] [label="text"]`. The only types are: pc, laptop, server, phone, printer, router, switch, firewall, ap, cloud. Use router for a modem or gateway, server for a NAS, ap for Wi-Fi, cloud for the internet.
- `link <id1> <id2> [label="text"]`. Ids are short and unique, without spaces (R1, SW1, PC1).
- x and y are pixels. Lay devices out in rows from top to bottom: internet, modem or router, switches, then end devices. Rows are 140 px apart. Devices in the same row are at least 140 px apart side by side.
- Wireless devices (phones, laptops on Wi-Fi) link to the ap, not to the switch. Give end devices IPs in the router's subnet. Devices in different subnets need a router between them.

Database diagram, fence language `db`:
```db
table users 40 40
  id int pk
  email varchar(255) unique
  team_id int null fk=teams.id
table teams 360 40
  id int pk
  name text
```
- `table <name> <x> <y>`, then one indented line per column: `<name> <type> [pk] [unique] [null] [fk=table.column]`.
- Put tables about 320 px apart side by side, and start a new row about 260 px lower.

Other fenced blocks with language c, rust, python, bash or js get a Run button in Inkpad.

Link to another note with [[Note title]] (or [[Folder/Note title]]). The user opens links with Ctrl+click."#;

// ---------------------------------------------------------------------------
// Context for the model
// ---------------------------------------------------------------------------

/// What the user has open when they press Send.
pub struct NoteContext {
    pub folder: String,
    pub title: String,
    pub text: String,
    /// byte range of the selection (empty range = cursor)
    pub sel: std::ops::Range<usize>,
    /// (block number, what is selected) for diagrams with a selection
    pub diagram_sel: Vec<(usize, String)>,
}

/// One fenced block: number, language, first and last line (1-based).
pub fn fenced_blocks(text: &str) -> Vec<(usize, String, usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String, usize)> = None;
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") {
            match open.take() {
                None => {
                    n += 1;
                    open = Some((n, t.trim_start_matches('`').trim().to_string(), i + 1));
                }
                Some((k, lang, start)) => out.push((k, lang, start, i + 1)),
            }
        }
    }
    if let Some((k, lang, start)) = open {
        out.push((k, lang, start, text.lines().count()));
    }
    out
}

/// Replace the body of fenced block `n` (any language). Same numbering as
/// `fenced_blocks` and `markdown::diagram_blocks`.
pub fn replace_fenced_body(text: &mut String, n: usize, body: &str) -> bool {
    let (mut in_code, mut k, mut start, mut byte) = (false, 0, None, 0);
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            if !in_code {
                in_code = true;
                k += 1;
                if k == n {
                    start = Some(byte + line.len());
                }
            } else {
                in_code = false;
                if let Some(s) = start {
                    let mut b = body.trim_matches('\n').to_string();
                    if !b.is_empty() {
                        b.push('\n');
                    }
                    text.replace_range(s..byte, &b);
                    return true;
                }
            }
        }
        byte += line.len();
    }
    false
}

fn line_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].matches('\n').count() + 1
}

/// The user message with the note context in front of the request.
pub fn context_message(c: &NoteContext, request: &str) -> String {
    let name = if c.folder.is_empty() { c.title.clone() } else { format!("{}/{}", c.folder, c.title) };
    let mut m = format!("Open note: {name}\n");
    let sel = &c.text[c.sel.clone()];
    if sel.is_empty() {
        m.push_str(&format!("Nothing selected. The cursor is on line {}.\n", line_of(&c.text, c.sel.start)));
    } else {
        m.push_str(&format!("Selected text (lines {}-{}):\n<selection>\n{sel}\n</selection>\n", line_of(&c.text, c.sel.start), line_of(&c.text, c.sel.end)));
    }
    for (n, what) in &c.diagram_sel {
        m.push_str(&format!("Selected in the diagram of block {n}: {what}\n"));
    }
    let blocks = fenced_blocks(&c.text);
    if !blocks.is_empty() {
        m.push_str("Fenced blocks:\n");
        for (n, lang, a, b) in &blocks {
            let lang = if lang.is_empty() { "plain" } else { lang };
            m.push_str(&format!("  block {n}: {lang}, lines {a}-{b}\n"));
        }
    }
    let mut note = c.text.clone();
    if note.chars().count() > MAX_NOTE_CHARS {
        note = note.chars().take(MAX_NOTE_CHARS).collect();
        note.push_str("\n[... the rest of the note is cut off. Do not use replace_note.]");
    }
    if note.trim().is_empty() {
        m.push_str("The note is empty.\n");
    } else {
        m.push_str(&format!("Note text:\n<note>\n{note}\n</note>\n"));
    }
    m.push_str(&format!("\nRequest: {request}"));
    m
}

// ---------------------------------------------------------------------------
// Reading the answer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    ReplaceNote(String),
    ReplaceSelection(String),
    Append(String),
    ReplaceBlock(usize, String),
    NewNote(String, String),
}

impl Action {
    pub fn describe(&self) -> String {
        let lines = |s: &str| s.lines().count().max(1);
        match self {
            Action::ReplaceNote(t) => format!("Rewrote the note ({} lines)", lines(t)),
            Action::ReplaceSelection(t) => format!("Replaced the selection ({} lines)", lines(t)),
            Action::Append(t) => format!("Added {} lines at the end", lines(t)),
            Action::ReplaceBlock(n, _) => format!("Changed block {n}"),
            Action::NewNote(title, _) => format!("Created note “{title}”"),
        }
    }
}

const TAGS: [&str; 6] = ["replace_note", "replace_selection", "insert_at_cursor", "append", "replace_block", "new_note"];

fn attr(head: &str, name: &str) -> Option<String> {
    let i = head.find(&format!("{name}="))? + name.len() + 1;
    let rest = &head[i..];
    let q = rest.chars().next()?;
    if q == '"' || q == '\'' {
        let end = rest[1..].find(q)?;
        Some(rest[1..1 + end].to_string())
    } else {
        Some(rest.split(|c: char| c.is_whitespace() || c == '>').next()?.to_string())
    }
}

fn strip_body(s: &str) -> String {
    let s = s.strip_prefix("\r\n").or_else(|| s.strip_prefix('\n')).unwrap_or(s);
    let s = s.strip_suffix('\n').unwrap_or(s);
    s.to_string()
}

/// Removes `<think>..</think>`. An unclosed one hides everything after it.
fn strip_thinking(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("<think>") {
        out.push_str(&rest[..i]);
        match rest[i..].find("</think>") {
            Some(j) => rest = &rest[i + j + "</think>".len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Splits an answer into the chat text and the actions. While the answer
/// is still streaming, an unfinished tag shows as "writing" and gives no action.
/// Returns (chat text, actions, a tag is still open).
pub fn parse_reply(raw: &str) -> (String, Vec<Action>, bool) {
    let s = strip_thinking(raw);
    let mut shown = String::new();
    let mut actions = Vec::new();
    let mut rest = s.as_str();
    loop {
        let next = TAGS.iter().filter_map(|t| rest.find(&format!("<{t}")).map(|i| (i, *t))).min_by_key(|(i, _)| *i);
        let Some((i, tag)) = next else {
            shown.push_str(rest);
            break;
        };
        // "<append" must not match "<appendix"
        let after = &rest[i + 1 + tag.len()..];
        if !after.starts_with('>') && !after.starts_with(' ') && !after.is_empty() {
            shown.push_str(&rest[..i + 1 + tag.len()]);
            rest = after;
            continue;
        }
        shown.push_str(&rest[..i]);
        let Some(head_end) = after.find('>') else { return (tidy(&shown), actions, true) };
        let head = &after[..head_end];
        let body_start = &after[head_end + 1..];
        let close = format!("</{tag}>");
        let Some(j) = body_start.find(&close) else { return (tidy(&shown), actions, true) };
        let body = strip_body(&body_start[..j]);
        match tag {
            "replace_note" => actions.push(Action::ReplaceNote(body)),
            "replace_selection" | "insert_at_cursor" => actions.push(Action::ReplaceSelection(body)),
            "append" => actions.push(Action::Append(body)),
            "replace_block" => match attr(head, "n").and_then(|n| n.trim().parse().ok()) {
                Some(n) => actions.push(Action::ReplaceBlock(n, body)),
                None => shown.push_str("\n(The model sent a block change without a block number.)\n"),
            },
            "new_note" => {
                let title = attr(head, "title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "New note".into());
                actions.push(Action::NewNote(title.trim().to_string(), body));
            }
            _ => {}
        }
        rest = &body_start[j + close.len()..];
    }
    (tidy(&shown), actions, false)
}

fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in s.trim().lines() {
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Applies one text action to a note. `sel` is the byte range of the
/// selection when the request was sent, `sel_text` what it contained.
/// Returns an error message when the action can't be applied.
pub fn apply(text: &mut String, action: &Action, sel: &std::ops::Range<usize>, sel_text: &str) -> Result<(), String> {
    match action {
        Action::ReplaceNote(t) => {
            let mut t = t.clone();
            if !t.ends_with('\n') {
                t.push('\n');
            }
            *text = t;
        }
        Action::Append(t) => {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            if !text.is_empty() && !text.ends_with("\n\n") {
                text.push('\n');
            }
            text.push_str(t.trim_end_matches('\n'));
            text.push('\n');
        }
        Action::ReplaceSelection(t) => {
            let range = if sel.end <= text.len() && text.is_char_boundary(sel.start) && text.is_char_boundary(sel.end) && &text[sel.clone()] == sel_text {
                sel.clone()
            } else if !sel_text.is_empty() {
                // the note changed meanwhile: find the selected text again
                let i = text.find(sel_text).ok_or("The selected text is no longer in the note")?;
                i..i + sel_text.len()
            } else {
                let i = sel.start.min(text.len());
                if !text.is_char_boundary(i) {
                    return Err("The cursor moved, try again".into());
                }
                i..i
            };
            text.replace_range(range, t);
        }
        Action::ReplaceBlock(n, body) => {
            if !replace_fenced_body(text, *n, body) {
                return Err(format!("There is no block {n} in the note"));
            }
        }
        Action::NewNote(..) => {}
    }
    Ok(())
}

/// Spreads out overlapping devices in network blocks the AI changed
/// (blocks whose body differs from `before`).
pub fn tidy_diagrams(text: &mut String, before: &str) {
    use crate::diagram::{Kind, network};
    let old: Vec<String> = crate::markdown::diagram_blocks(before).iter().map(|b| before[b.body.clone()].to_string()).collect();
    for b in crate::markdown::diagram_blocks(text).into_iter().filter(|b| b.kind == Kind::Network && b.closed).rev() {
        let body = text[b.body.clone()].to_string();
        if old.contains(&body) {
            continue;
        }
        let mut net = network::parse(&body);
        if network::spread_overlaps(&mut net) {
            crate::markdown::replace_block_body(text, b.n, &network::serialize(&net));
        }
    }
}

// ---------------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------------

pub struct Msg {
    pub user: bool,
    /// What the user typed, or the model's raw answer
    pub raw: String,
    /// One line per applied action
    pub done: Vec<String>,
    pub error: Option<String>,
    /// (tab key, note text before the change) for Undo
    pub undo: Option<(String, String)>,
}

/// Where a running request should land.
pub struct Pending {
    pub tab_key: String,
    pub folder: String,
    pub sel: std::ops::Range<usize>,
    pub sel_text: String,
}

pub enum Event {
    Send(String),
    Stop,
    Undo(usize),
    Clear,
    Close,
    FocusEditor,
    OpenSettings,
}

pub struct Chat {
    pub open: bool,
    pub msgs: Vec<Msg>,
    pub input: String,
    pub job: Option<(ai::Job, Pending)>,
    pub settings: ai::Settings,
    pub models: Arc<Mutex<ai::Models>>,
    pub focus_input: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            open: false,
            msgs: Vec::new(),
            input: String::new(),
            job: None,
            settings: ai::Settings::load(),
            models: Arc::new(Mutex::new(ai::Models::Idle)),
            focus_input: false,
        }
    }
}

pub fn input_id() -> Id {
    Id::unique("chat-input")
}

impl Chat {
    /// The conversation so far, for the next request. Older user turns are
    /// sent as typed, the newest one gets the note context.
    pub fn history(&self) -> Vec<(ai::Role, String)> {
        let mut out = vec![(ai::Role::System, SYSTEM_PROMPT.to_string())];
        for m in &self.msgs {
            if m.error.is_some() && !m.user && m.raw.is_empty() {
                continue;
            }
            let role = if m.user { ai::Role::User } else { ai::Role::Assistant };
            out.push((role, strip_thinking(&m.raw)));
        }
        out
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, t: &Theme, note_title: Option<&str>) -> Vec<Event> {
        let mut events = Vec::new();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Assistant").family(theme::bold()).size(15.0).color(t.text));
            let model = if self.settings.model.trim().is_empty() { "local model".to_string() } else { self.settings.model.clone() };
            ui.add(egui::Label::new(RichText::new(model).size(11.5).color(t.muted)).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::Close, "Close (Ctrl+L)", t).clicked() {
                    events.push(Event::Close);
                }
                if theme::icon_button(ui, theme::Icon::Gear, "AI server settings", t).clicked() {
                    events.push(Event::OpenSettings);
                }
                if theme::icon_button(ui, theme::Icon::Plus, "New chat (Ctrl+Shift+L)", t).clicked() {
                    events.push(Event::Clear);
                }
            });
        });
        ui.add_space(6.0);

        // input at the bottom
        egui::Panel::bottom("chat-input").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| {
            ui.add_space(6.0);
            let id = input_id();
            let focused = ui.memory(|m| m.has_focus(id));
            let shift = ui.input(|i| i.modifiers.shift);
            if focused && !shift && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                let text = self.input.trim().to_string();
                if !text.is_empty() && !self.busy() {
                    events.push(Event::Send(text));
                    self.input.clear();
                }
            }
            if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                events.push(Event::FocusEditor);
            }
            let hint = match note_title {
                Some(n) => format!("Ask about “{n}” or say what to change. Enter sends, Shift+Enter is a new line."),
                None => "Open a note first, then say what to write or change.".to_string(),
            };
            let r = ui.add(
                egui::TextEdit::multiline(&mut self.input)
                    .id(id)
                    .hint_text(hint)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(10, 8)),
            );
            if self.focus_input {
                r.request_focus();
                self.focus_input = false;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.busy() {
                    if ui.button("Stop").on_hover_text("Stop the answer (Esc in the chat box)").clicked() {
                        events.push(Event::Stop);
                    }
                } else if theme::primary_button(ui, "Send", t).clicked() {
                    let text = self.input.trim().to_string();
                    if !text.is_empty() {
                        events.push(Event::Send(text));
                        self.input.clear();
                    }
                }
                ui.label(RichText::new("Changes go straight into the note. Undo puts it back.").size(11.0).color(t.faint));
            });
            ui.add_space(10.0);
        });

        let live = self.job.as_ref().map(|(j, _)| j.snapshot());
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            if self.msgs.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Ask about the open note, or tell the assistant what to write. It can rewrite the selection, change a diagram or a code block, add to the note or create a new note.").size(12.5).color(t.muted));
                ui.add_space(8.0);
                for ex in ["Build a network diagram of my home: fibre modem, router, a switch, two PCs and a NAS", "Make the selected text shorter", "Add a users and orders table to the database diagram", "Turn this note into a checklist"] {
                    if ui.add(egui::Button::new(RichText::new(ex).size(12.0).color(t.text)).wrap()).clicked() {
                        self.input = ex.to_string();
                        self.focus_input = true;
                    }
                }
            }
            let last = self.msgs.len().saturating_sub(1);
            for (i, m) in self.msgs.iter().enumerate() {
                ui.add_space(8.0);
                if m.user {
                    egui::Frame::NONE.fill(t.hover).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&m.raw).color(t.text)).wrap().selectable(true));
                    });
                    continue;
                }
                let streaming = i == last && live.is_some();
                let (raw, thinking) = match (&live, streaming) {
                    (Some((text, thinking, _, _)), true) => (text.as_str(), *thinking),
                    _ => (m.raw.as_str(), false),
                };
                let (shown, actions, open_tag) = parse_reply(raw);
                if !shown.is_empty() {
                    ui.add(egui::Label::new(RichText::new(shown).color(t.text)).wrap().selectable(true));
                }
                if streaming {
                    let unclosed_think = raw.contains("<think>") && !raw.contains("</think>");
                    let status = if thinking || unclosed_think {
                        "Thinking…"
                    } else if open_tag || !actions.is_empty() {
                        "Writing changes…"
                    } else if raw.is_empty() {
                        "Waiting for the model…"
                    } else {
                        ""
                    };
                    if !status.is_empty() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(status).size(12.0).color(t.muted));
                        });
                    }
                }
                for d in &m.done {
                    ui.label(RichText::new(d).size(12.0).family(theme::semibold()).color(t.muted));
                }
                if let Some(e) = &m.error {
                    ui.add(egui::Label::new(RichText::new(e).size(12.0).color(t.danger)).wrap());
                    if e.contains("reach the AI server") && ui.small_button("Open AI settings").clicked() {
                        events.push(Event::OpenSettings);
                    }
                }
                if m.undo.is_some() && ui.small_button("Undo").on_hover_text("Put the note back as it was before this answer").clicked() {
                    events.push(Event::Undo(i));
                }
            }
            ui.add_space(8.0);
        });
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions_and_text() {
        let r = "<think>hmm</think>Done.\n<replace_selection>\nnew text\n</replace_selection>\nAlso:\n<replace_block n=\"2\">\ndevice R1 router 0 0\n</replace_block>";
        let (shown, actions, open) = parse_reply(r);
        assert_eq!(shown, "Done.\n\nAlso:");
        assert!(!open);
        assert_eq!(actions, vec![Action::ReplaceSelection("new text".into()), Action::ReplaceBlock(2, "device R1 router 0 0".into())]);
    }

    #[test]
    fn unfinished_tag_while_streaming() {
        let (shown, actions, open) = parse_reply("Sure. <replace_note>\n# Tit");
        assert_eq!(shown, "Sure.");
        assert!(actions.is_empty());
        assert!(open);
        let (_, _, open) = parse_reply("<think>still thinking");
        assert!(!open);
    }

    #[test]
    fn new_note_title_and_lookalike_tags() {
        let (shown, actions, _) = parse_reply("See <appendix> A. <new_note title=\"Plan\">x</new_note>");
        assert_eq!(shown, "See <appendix> A.");
        assert_eq!(actions, vec![Action::NewNote("Plan".into(), "x".into())]);
    }

    #[test]
    fn replaces_block_bodies() {
        let mut t = "# A\n```python\nprint(1)\n```\ntext\n```network\nold\nlines\n```\n".to_string();
        assert!(replace_fenced_body(&mut t, 2, "device R1 router 0 0\n"));
        assert_eq!(t, "# A\n```python\nprint(1)\n```\ntext\n```network\ndevice R1 router 0 0\n```\n");
        assert!(replace_fenced_body(&mut t, 1, "print(2)"));
        assert!(t.contains("```python\nprint(2)\n```"));
        assert!(!replace_fenced_body(&mut t, 3, "x"));
        assert_eq!(fenced_blocks(&t).iter().map(|b| (b.0, b.1.as_str())).collect::<Vec<_>>(), vec![(1, "python"), (2, "network")]);
    }

    #[test]
    fn applies_selection_even_after_edits() {
        let mut t = "one two three".to_string();
        apply(&mut t, &Action::ReplaceSelection("2".into()), &(4..7), "two").unwrap();
        assert_eq!(t, "one 2 three");
        // note changed meanwhile: the selected text is found again
        let mut t = "zero one two three".to_string();
        apply(&mut t, &Action::ReplaceSelection("2".into()), &(4..7), "two").unwrap();
        assert_eq!(t, "zero one 2 three");
        let mut t = "a".to_string();
        apply(&mut t, &Action::Append("b".into()), &(0..0), "").unwrap();
        assert_eq!(t, "a\n\nb\n");
    }

    #[test]
    fn spreads_overlapping_devices_the_ai_wrote() {
        let before = "```network\n```\n";
        let mut t = "```network\ndevice A pc 100 100\ndevice B modem 120 100\ndevice C pc 500 100\n```\n".to_string();
        tidy_diagrams(&mut t, before);
        let b = crate::markdown::diagram_blocks(&t);
        let net = crate::diagram::network::parse(&t[b[0].body.clone()]);
        assert_eq!(net.devices.len(), 3, "modem is read as a router");
        assert!((net.devices[1].x - net.devices[0].x).abs() >= 120, "{t}");
        // untouched blocks stay as they are
        let mut same = t.clone();
        tidy_diagrams(&mut same, &t);
        assert_eq!(same, t);
    }

    #[test]
    fn context_lists_selection_and_blocks() {
        let c = NoteContext {
            folder: "Work".into(),
            title: "Net".into(),
            text: "# Net\n```network\ndevice R1 router 0 0\n```\n".into(),
            sel: 2..5,
            diagram_sel: vec![(1, "device R1 (router)".into())],
        };
        let m = context_message(&c, "add a switch");
        assert!(m.contains("Open note: Work/Net"));
        assert!(m.contains("<selection>\nNet\n</selection>"));
        assert!(m.contains("block 1: network, lines 2-4"));
        assert!(m.contains("diagram of block 1: device R1"));
        assert!(m.ends_with("Request: add a switch"));
    }

    /// Talks to a real model. Run with:
    /// INKPAD_AI_URL=http://127.0.0.1:1234/v1 INKPAD_AI_MODEL=<id> cargo test live_model -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_model() {
        let settings = ai::Settings {
            url: std::env::var("INKPAD_AI_URL").unwrap_or_else(|_| ai::DEFAULT_URL.into()),
            model: std::env::var("INKPAD_AI_MODEL").unwrap_or_default(),
            key: String::new(),
        };
        let ask = |text: &str, sel: std::ops::Range<usize>, request: &str| -> (String, String) {
            let note = NoteContext { folder: String::new(), title: "Home".into(), text: text.into(), sel: sel.clone(), diagram_sel: Vec::new() };
            let msgs = vec![(ai::Role::System, SYSTEM_PROMPT.to_string()), (ai::Role::User, context_message(&note, request))];
            let started = std::time::Instant::now();
            let job = ai::Job::start(&settings, msgs, egui::Context::default());
            while !job.snapshot().2 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let (raw, _, _, err) = job.snapshot();
            assert!(err.is_none(), "{err:?}");
            println!("--- {request} ({:.1}s)\n{raw}\n", started.elapsed().as_secs_f32());
            let (_, actions, open) = parse_reply(&raw);
            assert!(!open && !actions.is_empty(), "no action in the answer");
            let mut out = text.to_string();
            let sel_text = text[sel.clone()].to_string();
            for a in &actions {
                apply(&mut out, a, &sel, &sel_text).unwrap();
            }
            tidy_diagrams(&mut out, text);
            (raw, out)
        };
        // 1. build a diagram into an empty note
        let (_, note) = ask("# Home\n\n", 8..8, "Build a network diagram of my home: fibre modem to the internet, a router, a switch, two PCs, a NAS and a Wi-Fi access point with a phone.");
        let blocks = crate::markdown::diagram_blocks(&note);
        assert_eq!(blocks.len(), 1, "expected one diagram block:\n{note}");
        let net = crate::diagram::network::parse(&note[blocks[0].body.clone()]);
        println!("devices: {}, links: {}", net.devices.len(), net.links.len());
        assert!(net.devices.len() >= 6 && net.links.len() >= 5, "{note}");
        println!("{note}");
        // 2. change it through its block number
        let (_, note2) = ask(&note, 0..0, "Add a printer connected to the switch in the network diagram.");
        let b = crate::markdown::diagram_blocks(&note2);
        let net2 = crate::diagram::network::parse(&note2[b[0].body.clone()]);
        assert!(net2.devices.iter().any(|d| d.kind.name() == "printer"), "{note2}");
        assert!(net2.devices.len() > net.devices.len());
        // 3. rewrite a selection
        let text = "# Home\n\nthe network is in the living room and it works ok mostly i think\n";
        let (_, note3) = ask(text, 8..text.len() - 1, "Rewrite the selected sentence so it is clear and correct.");
        assert!(note3.starts_with("# Home\n\n") && note3 != text, "{note3}");
    }
}
