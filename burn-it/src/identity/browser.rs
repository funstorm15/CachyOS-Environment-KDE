use std::fs;
use std::path::PathBuf;

use anyhow::Result;

use crate::config::{Config, IdentityMode, PersonalSubmode};
use crate::session::bwrap::SANDBOX_HOME;
use crate::session::SessionState;

/// The whole profile burns with the session, so nothing is cleared when a window is closed: tabs and
/// logins stay until the burn. Plain http must work without a warning page: CTF hosts use it.
const COMMON_USER_JS: &str = r#"user_pref("browser.startup.page", 3);
user_pref("browser.sessionstore.resume_from_crash", true);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.tabs.warnOnClose", false);
user_pref("browser.toolbars.bookmarks.visibility", "never");
user_pref("browser.newtabpage.activity-stream.showWeather", false);
user_pref("browser.warnOnQuit", false);
user_pref("browser.download.useDownloadDir", true);
user_pref("browser.download.folderList", 2);
user_pref("browser.download.dir", "/home/burnit/Downloads");
user_pref("browser.newtabpage.activity-stream.showSponsored", false);
user_pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
user_pref("browser.newtabpage.activity-stream.feeds.section.topstories", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("datareporting.healthreport.uploadEnabled", false);
user_pref("toolkit.telemetry.enabled", false);
user_pref("termsofuse.bypassNotification", true);
user_pref("privacy.trackingprotection.enabled", true);
user_pref("layout.css.prefers-color-scheme.content-override", 0);
user_pref("signon.rememberSignons", false);
"#;

fn profile_rel(mode: IdentityMode) -> &'static str {
    match mode {
        IdentityMode::Burner => ".browser-burner",
        IdentityMode::Personal => ".browser-personal",
    }
}

fn vault_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("burnit/personal-auth"))
}

/// Seed both Firefox profiles (hardened `user.js`, plus AuthVault cookies when enabled)
/// into the session's LOWER dir. Must run before the overlay is mounted: writing into a
/// mounted overlay's layers is undefined behaviour.
pub fn seed_profiles(cfg: &Config, session: &SessionState) -> Result<()> {
    for mode in [IdentityMode::Burner, IdentityMode::Personal] {
        let dir = session.lower_dir.join(profile_rel(mode));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("user.js"), COMMON_USER_JS)?;
    }

    if cfg.identity.personal_submode == PersonalSubmode::AuthVault {
        if let Some(vault) = vault_dir().filter(|v| v.exists()) {
            let dst = session.lower_dir.join(profile_rel(IdentityMode::Personal));
            for fname in VAULT_FILES {
                let src = vault.join(fname);
                if src.is_file() {
                    let _ = fs::copy(&src, dst.join(fname));
                }
            }
        }
    }
    Ok(())
}

const VAULT_FILES: [&str; 2] = ["cookies.sqlite", "webappsstore.sqlite"];

/// Launch an isolated Firefox inside the session's running sandbox, using the physically
/// separated profile (`browser-burner` vs `browser-personal`) and a distinct Wayland app id
/// (`MOZ_APP_REMOTINGNAME`) so the KWin router can place Burn-It windows.
/// Returns the transient scope unit name so teardown stops it reliably.
pub fn launch_isolated_browser(
    cfg: &Config,
    session: &SessionState,
    mode: IdentityMode,
) -> Result<String> {
    let mode_name = format!("{:?}", mode).to_lowercase();
    // `folder::seed_look` puts a wrapper at this path that picks the profile and the window id.
    let browser = match cfg.general.browser.as_str() {
        "firefox" => format!("{SANDBOX_HOME}/.local/bin/firefox"),
        other => other.to_string(),
    };
    let inner_cmd = vec![
        "env".into(),
        format!("BURNIT_IDENTITY={mode_name}"),
        browser,
    ];
    session.run_in_sandbox(cfg, &mode_name, &inner_cmd)
}

/// When `personal_submode = "auth-vault"`, persist auth-only SQLite files back to
/// `~/.local/share/burnit/personal-auth/` on exit, before the rest of the session is burned.
pub fn sync_personal_auth_vault_on_exit(cfg: &Config, session: &SessionState) -> Result<()> {
    if cfg.identity.personal_submode != PersonalSubmode::AuthVault {
        return Ok(());
    }
    // Firefox writes go to the upper layer; untouched files are still in the lower one.
    let rel = profile_rel(IdentityMode::Personal);
    let Some(vault) = vault_dir() else {
        return Ok(());
    };
    for fname in VAULT_FILES {
        let src = [&session.upper_dir, &session.lower_dir]
            .iter()
            .map(|layer| layer.join(rel).join(fname))
            .find(|p| p.is_file());
        if let Some(src) = src {
            fs::create_dir_all(&vault)?;
            fs::copy(&src, vault.join(fname))?;
        }
    }
    Ok(())
}
