//! Checks GitHub once in a while for a newer release and tells the user.
//! It only reads the public "latest release" API, sends nothing about the
//! user, and never downloads or installs anything by itself.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `owner/repo` on GitHub. Set this when the repository exists.
/// While it still contains "YOUR_", update checks are switched off.
pub const REPO: &str = "ScaveRace/inkpad";

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Don't ask GitHub more than every 12 hours (startup checks only).
const MIN_GAP_SECS: u64 = 12 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available { version: String, url: String },
    Failed(String),
}

pub struct Checker {
    pub status: Arc<Mutex<Status>>,
}

impl Default for Checker {
    fn default() -> Self {
        Self { status: Arc::new(Mutex::new(Status::Idle)) }
    }
}

impl Checker {
    pub fn configured() -> bool {
        !REPO.contains("YOUR_")
    }

    pub fn get(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or(Status::Idle)
    }

    /// Check in the background. `force` ignores the 12 hour gap.
    pub fn start(&self, force: bool) {
        if !Self::configured() {
            if force {
                self.set(Status::Failed("No GitHub repository set in src/update.rs yet".into()));
            }
            return;
        }
        if !force && !due() {
            return;
        }
        self.set(Status::Checking);
        let status = self.status.clone();
        std::thread::spawn(move || {
            let result = fetch_latest().map(|(tag, url)| {
                if is_newer(&tag, CURRENT) {
                    Status::Available { version: tag.trim_start_matches('v').to_string(), url }
                } else {
                    Status::UpToDate
                }
            });
            let _ = std::fs::write(stamp_file(), now().to_string());
            if let Ok(mut s) = status.lock() {
                *s = result.unwrap_or_else(Status::Failed);
            }
        });
    }

    fn set(&self, s: Status) {
        if let Ok(mut g) = self.status.lock() {
            *g = s;
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn stamp_file() -> std::path::PathBuf {
    crate::config::dir().join("last-update-check")
}

fn due() -> bool {
    let last = std::fs::read_to_string(stamp_file()).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    now().saturating_sub(last) >= MIN_GAP_SECS
}

/// Returns (tag_name, html_url) of the latest published release.
fn fetch_latest() -> Result<(String, String), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = agent
        .get(&url)
        .header("User-Agent", &format!("inkpad/{CURRENT}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not reach GitHub: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Bad answer from GitHub: {e}"))?;
    parse_release(&body)
}

pub fn parse_release(json: &str) -> Result<(String, String), String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Bad answer from GitHub: {e}"))?;
    let tag = v["tag_name"].as_str().ok_or("No release found")?.to_string();
    let url = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).unwrap_or("https://github.com").to_string();
    Ok((tag, url))
}

/// Compares versions like "v1.2.3" and "1.2.0". Pre-release suffixes
/// ("-beta") count as older than the same plain version.
pub fn is_newer(tag: &str, current: &str) -> bool {
    fn parts(v: &str) -> (Vec<u64>, bool) {
        let v = v.trim().trim_start_matches('v');
        let (core, pre) = match v.split_once('-') {
            Some((c, _)) => (c, true),
            None => (v, false),
        };
        (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre)
    }
    let (mut a, a_pre) = parts(tag);
    let (mut b, b_pre) = parts(current);
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    match a.cmp(&b) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => b_pre && !a_pre,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(is_newer("v0.1.0", "0.1.0-beta"));
        assert!(!is_newer("v0.2.0-beta", "0.2.0"));
    }

    #[test]
    fn parse() {
        let j = r#"{"tag_name": "v0.3.0", "html_url": "https://github.com/me/inkpad/releases/tag/v0.3.0", "assets": []}"#;
        assert_eq!(parse_release(j).unwrap(), ("v0.3.0".into(), "https://github.com/me/inkpad/releases/tag/v0.3.0".into()));
        assert!(parse_release(r#"{"message": "Not Found"}"#).is_err());
        let evil = r#"{"tag_name": "v9", "html_url": "javascript:alert(1)"}"#;
        assert_eq!(parse_release(evil).unwrap().1, "https://github.com");
    }
}
