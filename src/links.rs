//! Links between notes: `[[Title]]`, `[[Folder/Title]]` and `[[Title|shown text]]`.
//! Links inside fenced code blocks and inline code are ignored.

use std::ops::Range;

use crate::store::Folder;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// byte range of the whole `[[...]]`
    pub range: Range<usize>,
    /// what the link points to (before `|`), trimmed
    pub target: String,
    /// the text to show (after `|`, or the target)
    pub label: String,
}

/// Every note link in the text, in order.
pub fn links(text: &str) -> Vec<Link> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut byte = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        } else if !in_code {
            line_links(line, byte, &mut out);
        }
        byte += line.len();
    }
    out
}

fn line_links(line: &str, offset: usize, out: &mut Vec<Link>) {
    let mut i = 0;
    let mut in_tick = false;
    let bytes = line.as_bytes();
    while i < line.len() {
        if bytes[i] == b'`' {
            in_tick = !in_tick;
            i += 1;
            continue;
        }
        if !in_tick && line[i..].starts_with("[[") {
            if let Some(k) = line[i + 2..].find("]]") {
                let inner = &line[i + 2..i + 2 + k];
                if !inner.trim().is_empty() && !inner.contains('[') && !inner.contains('\n') {
                    let (target, label) = match inner.split_once('|') {
                        Some((t, l)) => (t.trim(), l.trim()),
                        None => (inner.trim(), inner.trim()),
                    };
                    out.push(Link { range: offset + i..offset + i + 4 + k, target: target.to_string(), label: label.to_string() });
                    i += 4 + k;
                    continue;
                }
            }
        }
        i += line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
}

/// The link the byte position is in (or right next to).
pub fn link_at(text: &str, byte: usize) -> Option<Link> {
    links(text).into_iter().find(|l| byte >= l.range.start && byte <= l.range.end)
}

/// Finds the note a link target means: "Folder/Title" exactly, else a
/// note with that title in the current folder, else in any folder.
/// Case is ignored when there is no exact match.
pub fn resolve(target: &str, current_folder: &str, folders: &[Folder]) -> Option<(String, String)> {
    let has = |f: &Folder, t: &str| f.notes.iter().find(|n| n.as_str() == t).cloned();
    let has_ci = |f: &Folder, t: &str| f.notes.iter().find(|n| n.to_lowercase() == t.to_lowercase()).cloned();
    if let Some((folder, title)) = target.rsplit_once('/') {
        let folder = folder.trim();
        let folder = if folder.eq_ignore_ascii_case("inbox") { "" } else { folder };
        if let Some(f) = folders.iter().find(|f| f.name == folder) {
            if let Some(n) = has(f, title.trim()).or_else(|| has_ci(f, title.trim())) {
                return Some((f.name.clone(), n));
            }
        }
    }
    let order = folders.iter().filter(|f| f.name == current_folder).chain(folders.iter().filter(|f| f.name != current_folder));
    let order: Vec<&Folder> = order.collect();
    for f in &order {
        if let Some(n) = has(f, target) {
            return Some((f.name.clone(), n));
        }
    }
    for f in &order {
        if let Some(n) = has_ci(f, target) {
            return Some((f.name.clone(), n));
        }
    }
    None
}

/// Where a link to a missing note should create it: (folder, title).
pub fn new_target(target: &str, current_folder: &str, folders: &[Folder]) -> (String, String) {
    if let Some((folder, title)) = target.rsplit_once('/') {
        if folders.iter().any(|f| f.name == folder.trim()) {
            return (folder.trim().to_string(), title.trim().to_string());
        }
    }
    (current_folder.to_string(), target.replace('/', "-").trim().to_string())
}

/// The text to put inside `[[ ]]` for a note: the title alone when no other
/// folder has a note with that title, otherwise "Folder/Title".
pub fn link_text(folder: &str, title: &str, folders: &[Folder]) -> String {
    let clash = folders.iter().filter(|f| f.notes.iter().any(|n| n == title)).count() > 1;
    if clash {
        let f = if folder.is_empty() { "Inbox" } else { folder };
        format!("{f}/{title}")
    } else {
        title.to_string()
    }
}

/// Does `link` (written in a note in `from_folder`) point to `folder/title`?
pub fn points_to(link: &Link, from_folder: &str, folder: &str, title: &str, folders: &[Folder]) -> bool {
    resolve(&link.target, from_folder, folders).is_some_and(|(f, t)| f == folder && t == title)
}

/// Rewrites links to `folder/old` so they point to `new`. `folders` is the
/// list from BEFORE the rename. Returns the new text when anything changed.
pub fn rename_links(text: &str, from_folder: &str, folder: &str, old: &str, new: &str, folders: &[Folder]) -> Option<String> {
    let mut out = text.to_string();
    let mut changed = false;
    for l in links(text).into_iter().rev() {
        if !points_to(&l, from_folder, folder, old, folders) {
            continue;
        }
        let target = match l.target.rsplit_once('/') {
            Some((f, _)) => format!("{f}/{new}"),
            None => new.to_string(),
        };
        let inner = if l.label != l.target { format!("{target}|{}", l.label) } else { target };
        out.replace_range(l.range.clone(), &format!("[[{inner}]]"));
        changed = true;
    }
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> Vec<Folder> {
        vec![
            Folder { name: String::new(), notes: vec!["Home".into(), "Plan".into()] },
            Folder { name: "Work".into(), notes: vec!["Plan".into(), "Network".into()] },
        ]
    }

    #[test]
    fn finds_links_outside_code() {
        let t = "See [[Plan]] and [[Work/Plan|the work plan]].\n`[[no]]`\n```\n[[nope]]\n```\n[[ ]] [[Network]]";
        let l = links(t);
        assert_eq!(l.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), vec!["Plan", "Work/Plan", "Network"]);
        assert_eq!(l[1].label, "the work plan");
        assert_eq!(&t[l[0].range.clone()], "[[Plan]]");
        assert_eq!(link_at(t, 6).unwrap().target, "Plan");
        assert!(link_at(t, 0).is_none());
    }

    #[test]
    fn resolves_same_folder_first() {
        let f = folders();
        assert_eq!(resolve("Plan", "Work", &f), Some(("Work".into(), "Plan".into())));
        assert_eq!(resolve("Plan", "", &f), Some(("".into(), "Plan".into())));
        assert_eq!(resolve("network", "", &f), Some(("Work".into(), "Network".into())));
        assert_eq!(resolve("Inbox/Plan", "Work", &f), Some(("".into(), "Plan".into())));
        assert_eq!(resolve("Missing", "", &f), None);
        assert_eq!(link_text("Work", "Plan", &f), "Work/Plan");
        assert_eq!(link_text("Work", "Network", &f), "Network");
        assert_eq!(new_target("Work/Ideas", "", &f), ("Work".into(), "Ideas".into()));
    }

    #[test]
    fn renames_only_matching_links() {
        let f = folders();
        let t = "[[Plan]] [[Work/Plan|w]] [[Home]]";
        // written in the Inbox: [[Plan]] means Inbox/Plan
        assert_eq!(rename_links(t, "", "Work", "Plan", "Roadmap", &f).unwrap(), "[[Plan]] [[Work/Roadmap|w]] [[Home]]");
        assert_eq!(rename_links(t, "", "", "Plan", "Todo", &f).unwrap(), "[[Todo]] [[Work/Plan|w]] [[Home]]");
        assert!(rename_links(t, "", "Work", "Network", "Net", &f).is_none());
    }
}
