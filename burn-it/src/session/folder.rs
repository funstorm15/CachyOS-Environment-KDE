//! The `folder` storage backend: the sandbox home is one ordinary folder (`~/Burn-It`), visible in
//! the file manager while the session runs. Files can be dragged out at any time; whatever lies in
//! `SAVE/` when it is burned is moved to `saved_dir` first. Burning swaps in a fresh folder at once
//! and deletes the old one in the background. A reboot does not burn it: the next start goes on.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use uuid::Uuid;
use walkdir::WalkDir;

use super::{storage, SESSION_PREFIX};
use crate::config::Config;

/// Present in every folder Burn-It made. Without it nothing is ever deleted.
pub const MARKER: &str = ".burn-it";
pub const SAVE: &str = "SAVE";
/// The session's private bus. It starts no services by itself: portals, the wallet and the
/// accessibility bus cannot work in the sandbox and would only slow the first window down.
pub const BUS_CONFIG: &str = ".config/burnit-bus.conf";
const CLEAN: &str = "clean\n";
const USED: &str = "used\n";

const SKELETON: [&str; 11] = [
    "workspace",
    "Downloads",
    SAVE,
    ".tmp",
    ".vartmp",
    ".config",
    ".cache",
    ".local/share/konsole",
    ".local/share/applications",
    ".local/bin",
    ".browser-burner",
];

fn is_ours(folder: &Path) -> bool {
    let real_dir = fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir());
    real_dir && fs::symlink_metadata(folder.join(MARKER)).is_ok_and(|m| m.is_file())
}

/// Create the folder, or complete the one that is there. Refuses a folder with somebody's files.
pub fn prepare(cfg: &Config) -> Result<PathBuf> {
    let folder = cfg.folder_path();
    if !is_ours(&folder) {
        if fs::symlink_metadata(&folder).is_ok() {
            let empty = fs::read_dir(&folder).is_ok_and(|mut d| d.next().is_none());
            if !empty {
                bail!(
                    "{} already exists and was not made by Burn-It; move it away or set storage.folder",
                    folder.display()
                );
            }
        }
        fs::create_dir_all(&folder)
            .with_context(|| format!("Failed to create {}", folder.display()))?;
        fs::write(folder.join(MARKER), CLEAN)?;
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    for sub in SKELETON {
        fs::create_dir_all(folder.join(sub))?;
    }
    write_new(
        &folder.join(".directory"),
        "[Desktop Entry]\nIcon=folder-red\n",
    )?;
    Ok(folder)
}

pub fn mark_used(folder: &Path) -> Result<()> {
    fs::write(folder.join(MARKER), USED).context("Failed to mark the folder as used")
}

/// Something from a session is still in the folder.
pub fn has_leftovers(cfg: &Config) -> bool {
    let folder = cfg.folder_path();
    is_ours(&folder) && fs::read_to_string(folder.join(MARKER)).is_ok_and(|s| s == USED)
}

/// Write a file only if there is none: a continued session keeps what was changed in it.
fn write_new(path: &Path, text: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        fs::write(path, text).with_context(|| format!("Failed to write {}", path.display()))?;
    }
    Ok(())
}

/// Make the sandbox feel like the user's own system: shell, prompt, terminal, theme, and links
/// that open in the session's browser. Only look-and-feel files are copied, never logins.
pub fn seed_look(folder: &Path) -> Result<()> {
    fs::write(
        folder.join(BUS_CONFIG),
        format!(
            "<busconfig><type>session</type><listen>unix:path={}/bus</listen><policy context=\"default\">\
             <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/>\
             </policy></busconfig>\n",
            super::bwrap::SANDBOX_RUNTIME
        ),
    )?;
    let Some(home) = dirs::home_dir() else {
        return Ok(());
    };
    let read = |rel: &str| fs::read_to_string(home.join(rel)).unwrap_or_default();

    let zshrc = format!(
        "{}\n# --- Burn-It ---\nexport PATH=\"$HOME/.local/bin:$PATH\"\n\
         # save FILE...: copy to SAVE, which survives the burn\n\
         save() {{ (( $# )) || {{ echo 'usage: save FILE...'; return 1; }}; cp -a -- \"$@\" ~/{SAVE}/ && echo \"kept: $*\"; }}\n",
        read(".zshrc")
    );
    write_new(&folder.join(".zshrc"), &zshrc)?;
    for rel in [
        ".p10k.zsh",
        ".config/kdeglobals",
        ".config/konsolerc",
        ".local/state/konsolestaterc",
        ".config/gtk-3.0/settings.ini",
        ".config/gtk-4.0/settings.ini",
    ] {
        let text = read(rel);
        if !text.is_empty() {
            if let Some(dir) = folder.join(rel).parent() {
                fs::create_dir_all(dir)?;
            }
            write_new(&folder.join(rel), &text)?;
        }
    }

    // The same terminal, but with a dark red background: impossible to mix up with a normal one.
    let ini = |text: &str, key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key).map(str::to_string))
    };
    let profile_name = ini(&read(".config/konsolerc"), "DefaultProfile=").unwrap_or_default();
    let mut profile = read(&format!(".local/share/konsole/{profile_name}"));
    if profile.is_empty() {
        profile = "[Appearance]\nColorScheme=Breeze\n\n[General]\nParent=FALLBACK/\n".into();
    }
    let scheme_name = ini(&profile, "ColorScheme=").unwrap_or_else(|| "Breeze".into());
    let mut scheme = read(&format!(".local/share/konsole/{scheme_name}.colorscheme"));
    if scheme.is_empty() {
        scheme = fs::read_to_string(format!("/usr/share/konsole/{scheme_name}.colorscheme"))
            .unwrap_or_default();
    }
    let konsole = folder.join(".local/share/konsole");
    write_new(&konsole.join("BurnIt.colorscheme"), &burn_scheme(&scheme))?;
    let profile: String = profile
        .lines()
        .map(|l| match l.split_once('=') {
            Some(("ColorScheme", _)) => "ColorScheme=BurnIt\n".to_string(),
            Some(("Name", _)) => "Name=BurnIt\n".to_string(),
            _ => format!("{l}\n"),
        })
        .collect();
    write_new(&konsole.join("BurnIt.profile"), &profile)?;

    let bin = folder.join(".local/bin");
    write_exec(
        &bin.join("firefox"),
        "#!/bin/sh\n# The session's own Firefox; a second call opens a window in the running one.\n\
         mode=${BURNIT_IDENTITY:-burner}\n\
         export MOZ_ENABLE_WAYLAND=1 MOZ_APP_REMOTINGNAME=\"${BURNIT_TAG:-burnit}-$mode-$BURNIT_SESSION_ID\"\n\
         exec /usr/bin/firefox --profile \"$HOME/.browser-$mode\" \"$@\"\n",
    )?;
    write_exec(
        &bin.join("xdg-open"),
        "#!/bin/sh\ncase \"$1\" in\n  http://*|https://*|*.html|*.htm) exec \"$HOME/.local/bin/firefox\" \"$1\" ;;\n  \
         *) exec /usr/bin/xdg-open \"$@\" ;;\nesac\n",
    )?;
    write_new(
        &folder.join(".local/share/applications/firefox.desktop"),
        "[Desktop Entry]\nType=Application\nName=Firefox (Burn-It)\nIcon=firefox\n\
         Exec=/home/burnit/.local/bin/firefox %u\nMimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;\n",
    )?;
    write_new(
        &folder.join(".config/mimeapps.list"),
        "[Default Applications]\ntext/html=firefox.desktop\nx-scheme-handler/http=firefox.desktop\n\
         x-scheme-handler/https=firefox.desktop\n",
    )
}

/// Always rewritten: these two are ours.
fn write_exec(path: &Path, text: &str) -> Result<()> {
    let _ = fs::remove_file(path);
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn burn_scheme(scheme: &str) -> String {
    let mut out = String::new();
    let (mut section, mut has_background) = (String::new(), false);
    for line in scheme.lines() {
        if line.starts_with('[') {
            section = line.trim().to_string();
            has_background |= section == "[Background]";
        }
        match line.split_once('=') {
            Some(("Color", _)) if section == "[Background]" => out.push_str("Color=38,10,8\n"),
            Some(("Description", _)) => out.push_str("Description=BurnIt\n"),
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    if !has_background {
        out.push_str("\n[Background]\nColor=38,10,8\n");
    }
    out
}

/// Move what is in `SAVE/` to `saved_dir/<time>/`. Links that lead out of it are dropped: a hostile
/// binary could have planted one that points at a real file of the host.
pub fn rescue_saved(cfg: &Config) -> Result<Option<(PathBuf, usize)>> {
    let save = cfg.folder_path().join(SAVE);
    if !fs::symlink_metadata(&save).is_ok_and(|m| m.is_dir()) {
        return Ok(None);
    }
    for entry in WalkDir::new(&save).follow_links(false) {
        let entry = entry.context("Could not read everything in SAVE; nothing was burned")?;
        if entry.path_is_symlink() {
            let target = fs::read_link(entry.path())?;
            let leaves = target.is_absolute()
                || target
                    .components()
                    .any(|c| matches!(c, Component::ParentDir));
            if leaves {
                fs::remove_file(entry.path())?;
                eprintln!("Skipped a link that leads out of SAVE: {}", entry.path().display());
            }
        }
    }
    let items: Vec<_> = fs::read_dir(&save)?.collect::<std::io::Result<_>>()?;
    if items.is_empty() {
        return Ok(None);
    }
    let base = cfg.saved_dir_path();
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M").to_string();
    let dest = (1..)
        .map(|n| match n {
            1 => base.join(&stamp),
            n => base.join(format!("{stamp} ({n})")),
        })
        .find(|p| fs::symlink_metadata(p).is_err())
        .expect("an unused name exists");
    fs::create_dir_all(&dest)?;
    for item in &items {
        let to = dest.join(item.file_name());
        if fs::rename(item.path(), &to).is_err() {
            // another file system
            let ok = Command::new("cp")
                .args(["-a", "--"])
                .arg(item.path())
                .arg(&to)
                .status()?
                .success();
            if !ok {
                bail!("Could not save {}; nothing was burned", item.path().display());
            }
        }
    }
    Ok(Some((dest, items.len())))
}

/// Burn the folder and put a clean one in its place. Nothing may be running in it any more.
pub fn burn(cfg: &Config) -> Result<()> {
    let folder = cfg.folder_path();
    if fs::symlink_metadata(&folder).is_ok() {
        if !is_ours(&folder) {
            bail!("{} was not made by Burn-It, not touching it", folder.display());
        }
        if let Some((dest, n)) = rescue_saved(cfg)? {
            println!("Saved {n} item(s) from SAVE to {}", dest.display());
        }
        // Out of sight at once; `sweep` deletes it, also after an interrupted burn.
        let base = cfg.scratch_base_path();
        fs::create_dir_all(&base)?;
        let trash = base.join(format!("{SESSION_PREFIX}trash-{}", Uuid::new_v4()));
        if fs::rename(&folder, &trash).is_ok() {
            sweep_in_background();
        } else {
            storage::destroy_session_dirs(&folder)?;
        }
        super::traces::forget(&folder);
    }
    prepare(cfg)?;
    Ok(())
}

fn sweep_in_background() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = Command::new("systemd-run")
        .args(["--user", "--collect", "--quiet", "--"])
        .arg(exe)
        .arg("sweep")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
