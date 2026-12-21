//! Is there a newer Tuinamp? Asked of GitHub's latest release, at most
//! once a day, in a thread of its own so the start never waits for it.
//!
//! It only tells: the status line once per new version, and the About
//! tab while this one is older. Nothing is downloaded or installed; the
//! update comes the way Tuinamp was installed: `tuinamp update` does it
//! (see `install`), or winget.
//! `check_updates = false` in config.toml (Settings → General) turns it
//! off. GitHub sees the request come from your IP, as any page you open.
//!
//! Without a connection, or if GitHub doesn't answer, nothing is shown
//! and the next start asks again.

use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The newest published release (pre-releases and drafts left out), as
/// GitHub's API gives it.
const LATEST: &str = "https://api.github.com/repos/giquo/tuinamp-jukebox/releases/latest";

/// Where an update is downloaded, for the About tab.
pub const RELEASES: &str = "github.com/giquo/tuinamp-jukebox/releases/latest";

/// How long after a check the next one waits.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// This version, as in Cargo.toml.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Seconds since 1970, as kept in state.toml.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether it's time to ask again: never asked, a day gone, or a clock
/// that went back.
pub fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now < last || now - last >= EVERY.as_secs())
}

/// "v1.2.3" or "1.2.3" → (1, 2, 3). A suffix ("-rc1") or a missing part
/// isn't a version this compares.
fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// Whether `latest` is newer than `current`. Anything that doesn't read
/// as a version isn't.
pub fn newer(latest: &str, current: &str) -> bool {
    matches!((parse(latest), parse(current)), (Some(l), Some(c)) if l > c)
}

/// The version the status line should tell about: `latest`, if it's
/// newer than this one and wasn't told already.
pub fn to_tell(latest: Option<&str>, told: Option<&str>, current: &str) -> Option<String> {
    latest.filter(|l| newer(l, current) && told != Some(*l)).map(String::from)
}

/// The latest release's version, without the "v" ("1.0.1"), or why not.
pub fn fetch() -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        // GitHub's API turns away requests that don't say who they are.
        .user_agent(concat!("tuinamp/", env!("CARGO_PKG_VERSION")))
        .build();
    let text = agent
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let body: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tag = body.get("tag_name").and_then(serde_json::Value::as_str).ok_or("no tag_name")?;
    parse(tag).map(|_| tag.trim().trim_start_matches('v').to_string()).ok_or_else(|| format!("not a version: {tag}"))
}

/// Ask in the background; the answer comes once on the receiver.
pub fn spawn() -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(fetch());
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v1.0.1", "1.0.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("v1.0.0", "1.0.0"));
        assert!(!newer("0.17.0", "1.0.0"));
        // Not versions: never newer.
        assert!(!newer("v1.1.0-rc1", "1.0.0"));
        assert!(!newer("latest", "1.0.0"));
        assert!(!newer("1.1", "1.0.0"));
        assert!(!newer("1.1.0.4", "1.0.0"));
    }

    #[test]
    fn told_once_per_version() {
        assert_eq!(to_tell(Some("1.0.1"), None, "1.0.0").as_deref(), Some("1.0.1"));
        assert_eq!(to_tell(Some("1.0.1"), Some("1.0.1"), "1.0.0"), None);
        // A newer one than the one told: told too.
        assert_eq!(to_tell(Some("1.0.2"), Some("1.0.1"), "1.0.0").as_deref(), Some("1.0.2"));
        // Up to date, or nothing heard yet: nothing.
        assert_eq!(to_tell(Some("1.0.0"), None, "1.0.0"), None);
        assert_eq!(to_tell(None, None, "1.0.0"), None);
    }

    #[test]
    fn once_a_day() {
        let day = EVERY.as_secs();
        assert!(due(None, 1000));
        assert!(!due(Some(1000), 1000 + day - 1));
        assert!(due(Some(1000), 1000 + day));
        // A clock set back: ask rather than wait for it to catch up.
        assert!(due(Some(1000), 999));
    }
}
