//! A once-a-day look for a newer release, so an agent can tell its user to update.
//!
//! The look is `curl` asking GitHub for the latest release, started in the background: a command
//! waits for it at most a moment, once a day, and otherwise never. The answer is kept in the
//! user's cache folder and read by later runs. Nothing is sent but the request itself.
//! `PLUME_NO_UPDATE_CHECK=1` turns it off, and so does a CI environment.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const REPO: &str = "ashik112/plume";
const DAY: Duration = Duration::from_secs(24 * 3600);
/// How long a command waits for a look it started before it lets it finish alone.
const WAIT: Duration = Duration::from_secs(2);

fn enabled() -> bool {
    let on = |k: &str| std::env::var(k).is_ok_and(|v| !v.is_empty() && v != "0" && v != "false");
    !on("PLUME_NO_UPDATE_CHECK") && !on("CI")
}

fn cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    }?;
    Some(base.join("plume"))
}

/// True when the file is missing or was last written at least `age` ago.
fn stale(p: &Path, age: Duration) -> bool {
    match std::fs::metadata(p).and_then(|m| m.modified()) {
        Ok(t) => SystemTime::now().duration_since(t).is_ok_and(|d| d >= age),
        Err(_) => true,
    }
}

/// A look in progress.
pub struct Look {
    child: Child,
    started: Instant,
}

/// Starts a look when the last one is a day old.
pub fn start() -> Option<Look> {
    if !enabled() {
        return None;
    }
    let dir = cache_dir()?;
    let stamp = dir.join("checked");
    if !stale(&stamp, DAY) {
        return None;
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&stamp, b"").ok()?;
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--max-time", "10", "-o"]);
    c.arg(dir.join("latest.json"));
    c.arg(format!("https://api.github.com/repos/{}/releases/latest", REPO));
    // Out of the way: the MCP server's stdout is its protocol, and no window may flash up.
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = c.spawn().ok()?;
    Some(Look { child, started: Instant::now() })
}

/// For a command: waits for the look until `WAIT` after it started, then lets it be.
pub fn settle(look: Option<Look>) {
    let Some(mut l) = look else { return };
    while l.started.elapsed() < WAIT {
        match l.child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            _ => return,
        }
    }
}

/// For the MCP server, which lives on: lets the look finish in the background.
pub fn detach(look: Option<Look>) {
    if let Some(mut l) = look {
        std::thread::spawn(move || {
            let _ = l.child.wait();
        });
    }
}

/// "v0.2.10" -> [0, 2, 10].
fn parse_version(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    core.split('.').map(|p| p.parse().ok()).collect()
}

/// The release tag in a GitHub "latest release" answer, when it is newer than `have`.
fn newer_than(answer: &str, have: &str) -> Option<String> {
    let j = crate::json::parse(answer).ok()?;
    let tag = j.get("tag_name")?.as_str()?;
    (parse_version(tag)? > parse_version(have)?).then(|| tag.trim().trim_start_matches('v').to_string())
}

/// The newer version the last look found, if there is one.
pub fn newer() -> Option<String> {
    if !enabled() {
        return None;
    }
    let answer = std::fs::read_to_string(cache_dir()?.join("latest.json")).ok()?;
    newer_than(&answer, crate::cli::VERSION)
}

/// The note for the user: what is out and the one step that updates it.
pub fn message(new: &str) -> String {
    let in_desktop = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains("Claude Extensions"));
    let how = if in_desktop {
        format!("download plume.mcpb from https://github.com/{}/releases/latest and open it", REPO)
    } else if cfg!(windows) {
        format!("run in PowerShell: irm https://raw.githubusercontent.com/{}/main/tools/install.ps1 | iex", REPO)
    } else {
        format!("run: curl -fsSL https://raw.githubusercontent.com/{}/main/tools/install.sh | sh", REPO)
    };
    format!(
        "plume {} is out (this is {}). To update, {}. What changed: https://github.com/{}/releases/latest (PLUME_NO_UPDATE_CHECK=1 turns this note off)",
        new,
        crate::cli::VERSION,
        how,
        REPO
    )
}

/// For the command line: the note, at most once a day.
pub fn note_once_a_day() -> Option<String> {
    let new = newer()?;
    let told = cache_dir()?.join("told");
    if !stale(&told, DAY) {
        return None;
    }
    std::fs::write(&told, new.as_bytes()).ok()?;
    Some(message(&new))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("v0.2.10"), Some(vec![0, 2, 10]));
        assert_eq!(parse_version("1.0.0-rc1"), Some(vec![1, 0, 0]));
        assert_eq!(parse_version("v1.x"), None);
        assert!(parse_version("0.2.10") > parse_version("0.2.9"));
        assert!(parse_version("0.3") > parse_version("0.2.9"));
    }

    #[test]
    fn only_a_newer_tag_counts() {
        let answer = |tag: &str| format!(r#"{{"url":"x","tag_name":"{}","name":"Plume","assets":[]}}"#, tag);
        assert_eq!(newer_than(&answer("v0.2.4"), "0.2.3"), Some("0.2.4".into()));
        assert_eq!(newer_than(&answer("v0.3.0"), "0.2.10"), Some("0.3.0".into()));
        assert_eq!(newer_than(&answer("v0.2.3"), "0.2.3"), None);
        assert_eq!(newer_than(&answer("v0.2.2"), "0.2.3"), None);
        assert_eq!(newer_than(r#"{"message":"API rate limit exceeded"}"#, "0.2.3"), None);
        assert_eq!(newer_than("{\"tag_name\":\"v0.2", "0.2.3"), None);
    }
}
