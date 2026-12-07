//! Everything that touches the disk. Notes are plain Markdown files:
//! `<root>/<folder>/<title>.md`. Notes directly in `<root>` belong to the
//! folder "" (shown as "Inbox"). Deleted notes go to `<root>/.trash`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub folder: String,
    pub title: String,
    pub snippet: String,
}

pub struct Store {
    pub root: PathBuf,
}

/// A name is safe when it can't escape the notes folder or hide itself.
pub fn safe_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.len() <= 120
        && !n.starts_with('.')
        && !n.contains(['/', '\\', ':', '\0'])
        && n != ".."
}

fn err(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Other, msg.to_string())
}

impl Store {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn folder_dir(&self, folder: &str) -> PathBuf {
        if folder.is_empty() {
            self.root.clone()
        } else {
            self.root.join(folder)
        }
    }

    pub fn note_path(&self, folder: &str, title: &str) -> PathBuf {
        self.folder_dir(folder).join(format!("{title}.md"))
    }

    fn check(&self, folder: &str, title: Option<&str>) -> io::Result<()> {
        if !folder.is_empty() && !safe_name(folder) {
            return Err(err("Invalid folder name"));
        }
        if let Some(t) = title {
            if !safe_name(t) {
                return Err(err("Invalid name. Don't use / \\ : or start with a dot."));
            }
        }
        Ok(())
    }

    fn md_titles(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("md") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        if !stem.starts_with('.') {
                            out.push(stem.to_string());
                        }
                    }
                }
            }
        }
        out.sort_by_key(|s| s.to_lowercase());
        out
    }

    /// Inbox first, then folders alphabetically.
    pub fn scan(&self) -> Vec<Folder> {
        let mut folders = vec![Folder { name: String::new(), notes: Self::md_titles(&self.root) }];
        let mut subs = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.root) {
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if p.is_dir() && !name.starts_with('.') {
                    subs.push(Folder { notes: Self::md_titles(&p), name });
                }
            }
        }
        subs.sort_by_key(|f| f.name.to_lowercase());
        folders.extend(subs);
        folders
    }

    pub fn read(&self, folder: &str, title: &str) -> io::Result<String> {
        self.check(folder, Some(title))?;
        fs::read_to_string(self.note_path(folder, title))
    }

    /// Write to a temp file first, then rename over the note, so a crash
    /// mid-save never leaves a half-written note behind.
    pub fn write(&self, folder: &str, title: &str, text: &str) -> io::Result<()> {
        self.check(folder, Some(title))?;
        let dir = self.folder_dir(folder);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!(".{title}.md.tmp"));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, self.note_path(folder, title))
    }

    pub fn create_note(&self, folder: &str, title: &str) -> io::Result<()> {
        self.check(folder, Some(title))?;
        let title = title.trim();
        if self.note_path(folder, title).exists() {
            return Err(err("A note with that name already exists"));
        }
        self.write(folder, title, &format!("# {title}\n\n"))
    }

    pub fn create_folder(&self, name: &str) -> io::Result<()> {
        let name = name.trim();
        self.check(name, None)?;
        if name.is_empty() {
            return Err(err("Folder name can't be empty"));
        }
        let dir = self.root.join(name);
        if dir.exists() {
            return Err(err("That folder already exists"));
        }
        fs::create_dir_all(dir)
    }

    pub fn rename_note(&self, folder: &str, old: &str, new: &str) -> io::Result<()> {
        self.check(folder, Some(old))?;
        self.check(folder, Some(new))?;
        let to = self.note_path(folder, new.trim());
        if to.exists() {
            return Err(err("A note with that name already exists"));
        }
        fs::rename(self.note_path(folder, old), to)
    }

    pub fn move_note(&self, from: &str, title: &str, to: &str) -> io::Result<()> {
        self.check(from, Some(title))?;
        self.check(to, None)?;
        let dest = self.note_path(to, title);
        if dest.exists() {
            return Err(err("Target folder already has a note with that name"));
        }
        fs::create_dir_all(self.folder_dir(to))?;
        fs::rename(self.note_path(from, title), dest)
    }

    /// Moves the note into `.trash` instead of deleting it for good.
    pub fn trash_note(&self, folder: &str, title: &str) -> io::Result<()> {
        self.check(folder, Some(title))?;
        let trash = self.root.join(".trash");
        fs::create_dir_all(&trash)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let label = if folder.is_empty() { "Inbox".to_string() } else { folder.to_string() };
        fs::rename(self.note_path(folder, title), trash.join(format!("{label} - {title} - {stamp}.md")))
    }

    pub fn delete_folder(&self, name: &str) -> io::Result<()> {
        self.check(name, None)?;
        if name.is_empty() {
            return Err(err("Can't delete the Inbox"));
        }
        fs::remove_dir(self.root.join(name)).map_err(|_| err("Folder isn't empty"))
    }

    /// Case-insensitive search over titles and contents.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        let mut hits = Vec::new();
        if q.is_empty() {
            return hits;
        }
        for f in self.scan() {
            for t in &f.notes {
                let title_hit = t.to_lowercase().contains(&q);
                let text = fs::read_to_string(self.note_path(&f.name, t)).unwrap_or_default();
                let line = text.lines().find(|l| l.to_lowercase().contains(&q));
                if title_hit || line.is_some() {
                    let snippet: String = line.unwrap_or("").trim().chars().take(80).collect();
                    hits.push(Hit { folder: f.name.clone(), title: t.clone(), snippet });
                }
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_store() -> Store {
        let dir = std::env::temp_dir().join(format!("inkpad-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir).unwrap()
    }

    #[test]
    fn names() {
        assert!(safe_name("Pointers week 4"));
        assert!(!safe_name("../../.bashrc"));
        assert!(!safe_name(".hidden"));
        assert!(!safe_name("a/b"));
        assert!(!safe_name("a\\b"));
        assert!(!safe_name("   "));
    }

    #[test]
    fn lifecycle() {
        let s = tmp_store();
        s.create_folder("THUAS").unwrap();
        s.create_note("THUAS", "Pointers").unwrap();
        assert!(s.create_note("THUAS", "Pointers").is_err());
        s.write("THUAS", "Pointers", "# Pointers\nA pointer stores an address.\n").unwrap();
        assert!(s.read("THUAS", "Pointers").unwrap().contains("address"));
        assert_eq!(s.search("ADDRESS").len(), 1);
        s.rename_note("THUAS", "Pointers", "Pointers in C").unwrap();
        s.move_note("THUAS", "Pointers in C", "").unwrap();
        assert_eq!(s.scan()[0].notes, vec!["Pointers in C".to_string()]);
        s.trash_note("", "Pointers in C").unwrap();
        assert!(s.scan()[0].notes.is_empty());
        s.delete_folder("THUAS").unwrap();
        assert!(s.create_note("", "../escape").is_err());
        let _ = fs::remove_dir_all(&s.root);
    }
}
