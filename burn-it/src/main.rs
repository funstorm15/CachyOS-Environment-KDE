use anyhow::{bail, Context, Result};
use clap::Parser;

use burn_it::airlock;
use burn_it::cli::{AliasAction, Cli, Command, OpenTarget};
use burn_it::config::{Config, IdentityMode, StorageBackend};
use burn_it::identity;
use burn_it::kde;
use burn_it::session::{self, SessionManager, StartOptions};

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config::load(cli.config.as_deref())?;
    let mgr = SessionManager::new(cfg.clone());

    match cli.command {
        Command::Doctor => run_doctor(&cfg),
        Command::Start {
            profile,
            storage,
            identity: id_override,
            nested,
            here,
            share_ro,
            command,
        } => {
            let profile_name = profile.unwrap_or_else(|| cfg.general.default_profile.clone());
            let prof = cfg.resolve_profile(&profile_name)?;

            let opts = StartOptions {
                profile: profile_name,
                storage: storage.unwrap_or(prof.storage),
                identity: id_override.unwrap_or(prof.identity),
                nested_wayland: nested || prof.nested_wayland,
                stay_on_current_desktop: here,
                share_ro: [prof.share_ro.clone(), share_ro].concat(),
                launch_browser: prof.launch_browser,
                launch_terminal: prof.launch_terminal,
                custom_command: command,
            };

            let sess = mgr.start(opts)?;
            println!(
                "Burn-It session '{}' started [mode: {:?}, storage: {:?}]",
                sess.id, sess.identity, sess.storage
            );
            println!("  Scope unit : {}", sess.scope_unit);
            println!("  Upperdir   : {}", sess.upper_dir.display());
            println!("  Stop & burn: burnit stop {}", sess.id);
            Ok(())
        }
        Command::Open { what } => {
            if what != OpenTarget::Files {
                open_in_session(&cfg, &mgr, what, Vec::new())?;
            }
            if matches!(what, OpenTarget::Files) {
                let folder = session::folder::prepare(&cfg)?;
                std::process::Command::new("xdg-open").arg(folder).spawn()?;
            }
            Ok(())
        }
        Command::Run { command } => open_in_session(&cfg, &mgr, OpenTarget::All, command),
        Command::Burn => {
            let folder_session = mgr
                .list_sessions()?
                .into_iter()
                .find(|s| s.storage == StorageBackend::Folder);
            if let Some(sess) = folder_session {
                return airlock::run_exit_airlock(&cfg, &mgr, &sess, true, true);
            }
            let folder = cfg.folder_path();
            let entries = session::storage::scan_upperdir_diff(&folder, &[])?;
            let bytes: u64 = entries.iter().map(|e| e.size_bytes).sum();
            session::folder::burn(&cfg)?;
            println!(
                "Burned the folder ({} across {} file(s)). A clean one is ready.",
                airlock::format_bytes(bytes),
                entries.len()
            );
            Ok(())
        }
        Command::Stop {
            session_id,
            yes_burn_all,
            no_tui,
        } => {
            let sess = mgr.resolve_session(session_id.as_deref())?;
            airlock::run_exit_airlock(&cfg, &mgr, &sess, yes_burn_all, no_tui)
        }
        Command::List => {
            let sessions = mgr.list_sessions()?;
            if sessions.is_empty() {
                println!("No active Burn-It sessions.");
                return Ok(());
            }
            println!(
                "{:<16} {:<10} {:<10} {:<10} {:<12} CREATED",
                "SESSION ID", "PROFILE", "STORAGE", "IDENTITY", "UPPER SIZE"
            );
            for s in sessions {
                let bytes = session::storage::dir_size_bytes(&s.upper_dir).unwrap_or(0);
                println!(
                    "{:<16} {:<10} {:<10} {:<10} {:<12} {}",
                    s.id,
                    s.profile,
                    format!("{:?}", s.storage).to_lowercase(),
                    format!("{:?}", s.identity).to_lowercase(),
                    airlock::format_bytes(bytes),
                    s.created_at
                        .with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                );
            }
            Ok(())
        }
        Command::Id { mode, session_id } => {
            let mut sess = mgr.resolve_session(session_id.as_deref())?;
            let target_mode: IdentityMode = mode;
            identity::switch_identity(&cfg, &mut sess, target_mode)?;
            mgr.save_session_state(&sess)?;
            println!(
                "Switched session '{}' to {:?} identity and launched isolated browser.",
                sess.id, target_mode
            );
            Ok(())
        }
        Command::Alias { action } => match action {
            AliasAction::New {
                label,
                domain,
                session_id,
            } => {
                let mut sess = mgr.resolve_session(session_id.as_deref())?;
                let record = identity::mint_burner_alias(&cfg, &mut sess, label, domain)?;
                mgr.save_session_state(&sess)?;
                println!("Minted burner alias: {}", record.email);
                if let Some(pw) = &record.generated_password {
                    println!("Volatile password  : {} (copied if wl-copy available)", pw);
                }
                Ok(())
            }
            AliasAction::List { session_id } => {
                let sess = mgr.resolve_session(session_id.as_deref())?;
                if sess.aliases.is_empty() {
                    println!("No burner aliases recorded for session '{}'.", sess.id);
                    return Ok(());
                }
                for a in &sess.aliases {
                    println!(
                        "- {} [provider: {}, domain: {}, status: {}]",
                        a.email,
                        a.provider,
                        a.domain.as_deref().unwrap_or("-"),
                        if a.burned { "burned" } else { "active" }
                    );
                }
                Ok(())
            }
            AliasAction::Offboard { domain } => {
                let report = identity::justdeleteme::lookup_domain(&cfg, &domain)?;
                println!("{}", report.render_plain());
                Ok(())
            }
        },
        Command::Tray => kde::tray::run_tray_daemon(cfg),
        Command::Sweep { force } => {
            let removed = mgr.sweep_abandoned(force)?;
            session::folder::prepare(&cfg)?;
            println!("Swept {} abandoned Burn-It session(s).", removed);
            Ok(())
        }
        Command::KwinInstall => {
            let desktop = cfg.general.target_virtual_desktop.max(1);
            kde::kwin::write_target_desktop(desktop)?;
            kde::kwin::reconfigure_kwin().context("Failed to reload KWin")?;
            println!("Router target set to virtual desktop {desktop}; requested KWin reconfigure.");
            Ok(())
        }
    }
}

fn open_in_session(
    cfg: &Config,
    mgr: &SessionManager,
    what: OpenTarget,
    command: Vec<String>,
) -> Result<()> {
    let name = cfg.general.default_profile.clone();
    let prof = cfg.resolve_profile(&name)?;
    let all = what == OpenTarget::All;
    let sess = mgr.start(StartOptions {
        profile: name,
        storage: StorageBackend::Folder,
        identity: prof.identity,
        nested_wayland: false,
        stay_on_current_desktop: true,
        share_ro: prof.share_ro.clone(),
        launch_browser: all || what == OpenTarget::Browser,
        launch_terminal: all || what == OpenTarget::Terminal,
        custom_command: command,
    })?;
    println!("Opened in Burn-It session '{}'.", sess.id);
    Ok(())
}

fn run_doctor(cfg: &Config) -> Result<()> {
    println!("Burn-It Environment Diagnostics");
    println!("-------------------------------");

    for bin in [
        "bwrap",
        "systemd-run",
        "firefox",
        "wl-copy",
        "dbus-run-session",
        "kwin_wayland",
        "qdbus6",
        "podman",
        "docker",
    ] {
        let found = which_in_path(bin);
        println!("  {:<18} : {}", bin, if found { "OK" } else { "missing" });
    }

    let ram_ok = session::storage::probe_overlay_support(StorageBackend::Ram, cfg).is_ok();
    let scratch_ok = session::storage::probe_overlay_support(StorageBackend::Scratch, cfg).is_ok();

    println!(
        "  {:<18} : {}",
        "overlay (ram)",
        if ram_ok { "OK" } else { "FAILED" }
    );
    println!(
        "  {:<18} : {}",
        "overlay (scratch)",
        if scratch_ok {
            "OK"
        } else {
            "FAILED (use --storage ram or fuse-overlayfs)"
        }
    );

    if !which_in_path("bwrap") {
        bail!("bubblewrap (bwrap) is required but was not found in PATH");
    }
    Ok(())
}

fn which_in_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(binary);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}
