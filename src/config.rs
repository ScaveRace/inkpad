//! Per-machine settings, kept OUTSIDE the notes folder so a synced folder
//! (Google Drive, Syncthing, Dropbox) never carries one machine's open tabs
//! or chosen path to another machine.
//!
//! Linux: ~/.config/inkpad/   macOS: ~/Library/Application Support/inkpad/

use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("inkpad");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn session_file() -> PathBuf {
    dir().join("session")
}

fn read_all() -> Vec<(String, String)> {
    std::fs::read_to_string(dir().join("config"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

pub fn get(key: &str) -> Option<String> {
    read_all().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Sets one `key=value` line in the config file, keeping the others.
pub fn set(key: &str, value: &str) -> std::io::Result<()> {
    let mut all = read_all();
    all.retain(|(k, _)| k != key);
    all.push((key.to_string(), value.to_string()));
    let text: String = all.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    std::fs::write(dir().join("config"), text)
}

/// The notes folder chosen in Settings, if any.
pub fn notes_dir() -> Option<PathBuf> {
    get("notes_dir").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

pub fn set_notes_dir(path: &Path) -> std::io::Result<()> {
    set("notes_dir", &path.display().to_string())
}

/// Update checks are on unless the user switched them off.
pub fn check_updates() -> bool {
    get("check_updates").map(|v| v != "false").unwrap_or(true)
}

/// Where exported PDF and Word files go: the chosen folder, else Downloads, else home.
pub fn export_dir() -> PathBuf {
    get("export_dir")
        .filter(|s| !s.is_empty())
        .map(|s| expand(&s))
        .or_else(dirs::download_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Turns "~/Notes" into a full path.
pub fn expand(input: &str) -> PathBuf {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    if s == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(s)
}

/// Where Google Drive for desktop keeps "My Drive" on this Mac, if installed.
pub fn google_drive_folder() -> Option<PathBuf> {
    let cloud = dirs::home_dir()?.join("Library/CloudStorage");
    std::fs::read_dir(cloud)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("GoogleDrive")))
        .map(|p| p.join("My Drive"))
        .filter(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilde() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand("~/Notes"), home.join("Notes"));
        assert_eq!(expand("  /tmp/x "), PathBuf::from("/tmp/x"));
    }
}
