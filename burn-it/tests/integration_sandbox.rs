use std::fs;

use burn_it::config::{Config, IdentityMode, StorageBackend};
use burn_it::session::bwrap::build_bwrap_args;
use burn_it::session::storage::{destroy_session_dirs, prepare_session_dirs, scan_upperdir_diff};
use burn_it::session::SessionState;
use chrono::Utc;

#[test]
fn bwrap_args_isolate_home_and_redirect_caches() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = Config::default();
    cfg.storage.scratch_base = tmp.path().to_string_lossy().to_string();

    let dirs = prepare_session_dirs(&cfg, "test-sess", StorageBackend::Scratch).unwrap();
    let sess = SessionState {
        id: "test-sess".into(),
        profile: "ctf".into(),
        storage: StorageBackend::Scratch,
        identity: IdentityMode::Burner,
        scope_unit: "burnit-test.scope".into(),
        child_scopes: vec![],
        sandbox_pid: None,
        root_dir: dirs.root_dir.clone(),
        lower_dir: dirs.lower_dir.clone(),
        upper_dir: dirs.upper_dir.clone(),
        work_dir: dirs.work_dir.clone(),
        share_ro: vec![],
        stay_on_current_desktop: false,
        nested_wayland: false,
        created_at: Utc::now(),
        aliases: vec![],
        visited_domains: vec![],
    };

    let args = build_bwrap_args(&cfg, &sess, &["/bin/sh".into()]).unwrap();
    assert!(args.contains(&"--overlay".to_string()));
    // Whole host environment is dropped (incl. DBUS_SESSION_BUS_ADDRESS), HOME is the overlay
    assert!(args.contains(&"--clearenv".to_string()));
    // The only bus inside is the session's own
    assert!(args
        .windows(2)
        .filter(|w| w[0] == "DBUS_SESSION_BUS_ADDRESS")
        .all(|w| w[1] == "unix:path=/run/user/burnit/bus"));
    assert!(args
        .windows(3)
        .any(|w| w == ["--setenv", "HOME", "/home/burnit"]));
    assert!(args.contains(&"PIP_CACHE_DIR".to_string()));
    assert!(args.contains(&"CONTAINERS_STORAGE_CONF".to_string()));
    assert!(args.contains(&"/lib64".to_string()));
    assert!(!args.iter().any(|a| a.contains(".ssh")));

    destroy_session_dirs(&dirs.root_dir).unwrap();
    assert!(!dirs.root_dir.exists());
}

#[test]
fn upperdir_diff_flags_cache_noise_and_keeps_deliverables() {
    let tmp = tempfile::tempdir().unwrap();
    let upper = tmp.path();

    fs::create_dir_all(upper.join("workspace")).unwrap();
    fs::create_dir_all(upper.join(".cache/pip")).unwrap();
    fs::write(upper.join("workspace/solve.py"), b"print('flag')\n").unwrap();
    fs::write(upper.join(".cache/pip/junk.whl"), b"cached").unwrap();

    let cfg = Config::default();
    let diff = scan_upperdir_diff(upper, &cfg.airlock.ignore_patterns).unwrap();
    assert_eq!(diff.len(), 2);

    let solve = diff
        .iter()
        .find(|d| d.rel_path == *"workspace/solve.py")
        .unwrap();
    assert!(!solve.is_noise);

    let junk = diff
        .iter()
        .find(|d| d.rel_path == *".cache/pip/junk.whl")
        .unwrap();
    assert!(junk.is_noise);
}

#[test]
fn destroy_removes_overlay_workdir_with_mode_000() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("burn-test");
    let locked = root.join("work/work");
    fs::create_dir_all(&locked).unwrap();
    fs::write(root.join("work/file"), b"x").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    destroy_session_dirs(&root).unwrap();
    assert!(!root.exists());
}

#[test]
fn sweep_only_touches_burn_prefixed_dirs() {
    use burn_it::session::SessionManager;
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = Config::default();
    cfg.storage.scratch_base = tmp.path().to_string_lossy().to_string();

    fs::create_dir_all(tmp.path().join("burn-dead0001/upper")).unwrap();
    fs::create_dir_all(tmp.path().join("Documents")).unwrap();
    fs::write(tmp.path().join("Documents/thesis.md"), b"keep me").unwrap();

    let removed = SessionManager::new(cfg).sweep_abandoned(false).unwrap();
    assert_eq!(removed, 1);
    assert!(!tmp.path().join("burn-dead0001").exists());
    assert!(tmp.path().join("Documents/thesis.md").is_file());
}

fn folder_cfg(tmp: &std::path::Path) -> Config {
    let mut cfg = Config::default();
    cfg.storage.folder = tmp.join("Burn").to_string_lossy().to_string();
    cfg.storage.scratch_base = tmp.join("scratch").to_string_lossy().to_string();
    cfg.general.saved_dir = tmp.join("Saved").to_string_lossy().to_string();
    cfg
}

#[test]
fn folder_burn_keeps_save_and_leaves_a_clean_folder() {
    use burn_it::session::folder;
    let tmp = tempfile::tempdir().unwrap();
    let cfg = folder_cfg(tmp.path());
    let dir = folder::prepare(&cfg).unwrap();
    folder::mark_used(&dir).unwrap();
    assert!(folder::has_leftovers(&cfg));
    fs::write(tmp.path().join("secret"), b"host file").unwrap();
    fs::write(dir.join("workspace/junk.bin"), b"junk").unwrap();
    fs::create_dir(dir.join("SAVE/task")).unwrap();
    fs::write(dir.join("SAVE/task/solve.py"), b"flag").unwrap();
    std::os::unix::fs::symlink(tmp.path().join("secret"), dir.join("SAVE/evil")).unwrap();

    let (dest, n) = folder::rescue_saved(&cfg).unwrap().unwrap();
    assert_eq!(n, 1);
    assert_eq!(fs::read(dest.join("task/solve.py")).unwrap(), b"flag");
    assert!(fs::symlink_metadata(dest.join("evil")).is_err());
    assert!(tmp.path().join("secret").is_file());

    folder::prepare(&cfg).unwrap();
    assert!(dir.join("workspace/junk.bin").is_file(), "prepare must not burn");
}

#[test]
fn folder_refuses_somebody_elses_folder() {
    use burn_it::session::folder;
    let tmp = tempfile::tempdir().unwrap();
    let cfg = folder_cfg(tmp.path());
    fs::create_dir(tmp.path().join("Burn")).unwrap();
    fs::write(tmp.path().join("Burn/thesis.md"), b"mine").unwrap();
    assert!(folder::prepare(&cfg).is_err());
    assert!(folder::burn(&cfg).is_err());
    assert!(tmp.path().join("Burn/thesis.md").is_file());
}

#[test]
fn only_own_recent_entries_are_dropped() {
    use burn_it::session::traces::drop_bookmarks;
    let x = "<xbel><bookmark href=\"file:///h/Burn-It/a\">1</bookmark><bookmark href=\"file:///h/Burn-It-Saved/b\">2</bookmark><bookmark href=\"file:///h/c\">3</bookmark></xbel>";
    let y = drop_bookmarks(x, "file:///h/Burn-It");
    assert!(!y.contains("Burn-It/a") && y.contains("Burn-It-Saved/b") && y.contains("h/c") && y.ends_with("</xbel>"));
}
