//! What the desktop remembers about files opened from the burn folder: recent documents,
//! thumbnails and Plasma's usage statistics. Best effort, and only entries of that folder.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use walkdir::WalkDir;

pub fn forget(folder: &Path) {
    let path = folder.to_string_lossy().to_string();
    let url = format!("file://{}", path.replace('%', "%25").replace(' ', "%20"));

    if let Some(data) = dirs::data_dir() {
        let recent = data.join("recently-used.xbel");
        if let Ok(text) = fs::read_to_string(&recent) {
            let kept = drop_bookmarks(&text, &url);
            if kept != text {
                let tmp = data.join(".recently-used.xbel.burnit");
                if fs::write(&tmp, kept).is_ok() {
                    let _ = fs::rename(&tmp, &recent);
                }
            }
        }
        for entry in fs::read_dir(data.join("RecentDocuments")).into_iter().flatten().flatten() {
            let ours = fs::read_to_string(entry.path())
                .is_ok_and(|t| t.contains(&format!("{path}/")) || t.contains(&format!("{url}/")));
            if ours {
                let _ = fs::remove_file(entry.path());
            }
        }
        let db = data.join("kactivitymanagerd/resources/database");
        if db.is_file() {
            let q = path.replace('\'', "''").replace('[', "[[]").replace('*', "[*]").replace('?', "[?]");
            for table in ["ResourceEvent", "ResourceScoreCache", "ResourceLink", "ResourceInfo"] {
                let _ = Command::new("sqlite3")
                    .args(["-cmd", ".timeout 1500"])
                    .arg(&db)
                    .arg(format!("DELETE FROM {table} WHERE targettedResource = '{q}' OR targettedResource GLOB '{q}/*'"))
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }

    // A thumbnail names its source near the start of the PNG.
    if let Some(cache) = dirs::cache_dir() {
        let needle = format!("{url}/").into_bytes();
        for entry in WalkDir::new(cache.join("thumbnails")).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let mut head = Vec::new();
            if let Ok(f) = fs::File::open(entry.path()) {
                let _ = f.take(4096).read_to_end(&mut head);
            }
            if head.windows(needle.len()).any(|w| w == needle) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

pub fn drop_bookmarks(xbel: &str, url: &str) -> String {
    let mut out = String::with_capacity(xbel.len());
    let mut rest = xbel;
    while let Some(start) = rest.find("<bookmark href=\"") {
        let href = &rest[start + 16..];
        let ours = href
            .strip_prefix(url)
            .is_some_and(|r| r.starts_with('/') || r.starts_with('"'));
        let Some(len) = rest[start..].find("</bookmark>") else {
            break;
        };
        let end = start + len + "</bookmark>".len();
        out.push_str(&rest[..if ours { start } else { end }]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}
