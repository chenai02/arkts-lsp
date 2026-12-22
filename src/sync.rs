//! Project sync: `ohpm install --all` then `hvigor --sync -p product=default`.
//!
//! Mirrors devecocli's MCP-path sync (`lsp/sync/ohpmInstall.ts` +
//! `lsp/sync/buildProject.ts` + `utils/project-check.ts`): both run under the
//! DevEco-bundled node with `DEVECO_SDK_HOME` pointing at the SDK, cwd at the
//! project root. Sync output goes to *stderr* so it never corrupts the LSP
//! stdout channel.
//!
//! Sync is skipped when the project is already up to date: the baseline is
//! `.hvigor/outputs/sync/output.json` (rewritten by every hvigor sync), compared
//! against the mtimes of the project/module `oh-package.json5`,
//! `build-profile.json5` and `hvigor/hvigor-config.json5`; an installed
//! `oh_modules/.ohpm/lock.json5` says ohpm install can be skipped too. This is
//! what keeps editor startup fast after the first sync.
//!
//! Sync is best-effort: a failed ohpm step skips hvigor (matching devecocli),
//! and a failed sync warns but still lets the LSP bridge start.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::discovery::Toolchain;

const HVIGOR_ARGS: [&str; 3] = ["--sync", "-p", "product=default"];
const HVIGOR_TIMEOUT: Duration = Duration::from_secs(10 * 60);

const SYNC_OUTPUT_PATH: &str = ".hvigor/outputs/sync/output.json";
const LOCK_JSON5_PATH: &str = "oh_modules/.ohpm/lock.json5";
const OH_PACKAGE_JSON5: &str = "oh-package.json5";
const BUILD_PROFILE_JSON5: &str = "build-profile.json5";
const HVIGOR_CONFIG: &str = "hvigor/hvigor-config.json5";
const MTIME_TOLERANCE: Duration = Duration::from_millis(1000);

/// What the bridge should run before starting the LSP.
#[derive(Debug, PartialEq, Eq)]
pub enum SyncPlan {
    /// Everything is up to date — start the LSP immediately.
    Skip(String),
    /// Dependencies need installing; hvigor config is still up to date.
    OhpmOnly(String),
    /// Run `ohpm install --all` then `hvigor --sync`.
    Full(String),
}

/// Decide whether the project needs a sync, mirroring devecocli's
/// `ensureProjectSynced` + `checkSyncRequired`.
pub fn plan_sync(project_root: &Path) -> SyncPlan {
    let (required, reason) = check_sync_required(project_root);

    let lock_exists = project_root.join(LOCK_JSON5_PATH).exists();
    let oh_modules_exists = fs::read_dir(project_root.join("oh_modules"))
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false);
    let deps_ready = lock_exists && oh_modules_exists;

    match (required, deps_ready) {
        (false, true) => SyncPlan::Skip(reason),
        (true, true) => SyncPlan::Full(reason),
        (false, false) => SyncPlan::OhpmOnly(format!(
            "ohpm install required (lock={lock_exists}, oh_modules={oh_modules_exists}); {reason}"
        )),
        (true, false) => SyncPlan::Full(format!(
            "ohpm install required (lock={lock_exists}, oh_modules={oh_modules_exists}); {reason}"
        )),
    }
}

/// Run the planned sync steps. Returns whether the project ended up synced
/// (or was already up to date). Failures have already been logged to stderr.
pub fn run_sync(toolchain: &Toolchain, project_root: &Path) -> bool {
    let plan = plan_sync(project_root);
    let (reason, do_ohpm, do_hvigor) = match &plan {
        SyncPlan::Skip(reason) => {
            log(&format!("sync not required: {reason}"));
            return true;
        }
        SyncPlan::OhpmOnly(reason) => (reason, true, false),
        SyncPlan::Full(reason) => (reason, true, true),
    };

    log(&format!(
        "syncing {} with {} ({}), sdk={} ({reason})",
        project_root.display(),
        match toolchain.source {
            crate::discovery::Source::Studio => "DevEco Studio",
            crate::discovery::Source::Clt => "Command Line Tools",
        },
        toolchain.root.display(),
        toolchain.sdk.display(),
    ));

    if do_ohpm {
        let started = Instant::now();
        let ok = run_step(
            "ohpm",
            &toolchain.node,
            &toolchain.ohpm,
            &["install", "--all"],
            project_root,
            &toolchain.sdk,
            None,
        );
        log(&format!(
            "ohpm install {} in {}ms",
            if ok { "completed" } else { "failed" },
            started.elapsed().as_millis()
        ));
        if !ok {
            log("warning: ohpm install failed; skipping hvigor sync");
            return false;
        }
    }

    if do_hvigor {
        let started = Instant::now();
        let ok = run_step(
            "hvigor",
            &toolchain.node,
            &toolchain.hvigor,
            &HVIGOR_ARGS,
            project_root,
            &toolchain.sdk,
            Some(HVIGOR_TIMEOUT),
        );
        log(&format!(
            "hvigor sync {} in {}ms",
            if ok { "completed" } else { "failed" },
            started.elapsed().as_millis()
        ));
        if !ok {
            log("warning: hvigor sync failed");
            return false;
        }
    }
    log("project sync completed");
    true
}

/// `checkSyncRequired`: compare source config mtimes against the sync baseline.
fn check_sync_required(project_root: &Path) -> (bool, String) {
    let baseline_path = project_root.join(SYNC_OUTPUT_PATH);
    let Ok(baseline_meta) = fs::metadata(&baseline_path) else {
        return (
            true,
            format!("sync baseline file not found: {}", baseline_path.display()),
        );
    };
    let Ok(baseline) = baseline_meta.modified() else {
        return (true, "sync baseline has no mtime".to_string());
    };

    let lock_path = project_root.join(LOCK_JSON5_PATH);
    if !lock_path.exists() {
        return (
            true,
            format!("oh_modules lock not found: {}", lock_path.display()),
        );
    }

    let Some(modules) = parse_modules(project_root) else {
        return (true, "failed to parse build-profile.json5".to_string());
    };

    let root_files = [
        ("root", OH_PACKAGE_JSON5.to_string()),
        ("build-profile", BUILD_PROFILE_JSON5.to_string()),
        ("hvigor-config", HVIGOR_CONFIG.to_string()),
    ];
    for (label, relative) in root_files {
        if let Some(reason) = check_newer(&project_root.join(relative), baseline, label) {
            return (true, reason);
        }
    }
    for module in modules {
        for (label, file) in [
            (module.name.as_str(), OH_PACKAGE_JSON5),
            (module.name.as_str(), BUILD_PROFILE_JSON5),
        ] {
            if let Some(reason) = check_newer(
                &project_root.join(&module.src_path).join(file),
                baseline,
                label,
            ) {
                return (true, reason);
            }
        }
    }

    (false, "all configuration files are up-to-date".to_string())
}

fn check_newer(path: &Path, baseline: SystemTime, label: &str) -> Option<String> {
    let Ok(meta) = fs::metadata(path) else {
        return None; // absent source is not a reason to sync
    };
    let Ok(mtime) = meta.modified() else {
        return None;
    };
    if mtime
        .duration_since(baseline)
        .is_ok_and(|gap| gap > MTIME_TOLERANCE)
    {
        Some(format!(
            "{label}: {} is newer than the sync baseline",
            path.display()
        ))
    } else {
        None
    }
}

struct ModuleEntry {
    name: String,
    src_path: String,
}

/// Read `modules[].name` / `modules[].srcPath` from `build-profile.json5`.
fn parse_modules(project_root: &Path) -> Option<Vec<ModuleEntry>> {
    let content = fs::read_to_string(project_root.join(BUILD_PROFILE_JSON5)).ok()?;
    if content.trim().is_empty() {
        return None;
    }
    let parsed: serde_json::Value = json5::from_str(&content).ok()?;
    let modules = parsed.get("modules")?.as_array()?;
    Some(
        modules
            .iter()
            .filter_map(|module| {
                let name = module.get("name")?.as_str()?.to_string();
                let src_path = module.get("srcPath")?.as_str()?.to_string();
                Some(ModuleEntry { name, src_path })
            })
            .collect(),
    )
}

/// Spawn `node <script> ...args` with cwd=project, `DEVECO_SDK_HOME=sdk`,
/// streaming stdout+stderr to our stderr. Optionally kills the child after a
/// timeout. Returns true only on exit code 0.
fn run_step(
    label: &'static str,
    node: &Path,
    script: &Path,
    args: &[&str],
    project_root: &Path,
    sdk: &Path,
    timeout: Option<Duration>,
) -> bool {
    if !node.exists() {
        log(&format!(
            "{label}: bundled node not found at {}",
            node.display()
        ));
        return false;
    }
    if !script.exists() {
        log(&format!(
            "{label}: script not found at {}",
            script.display()
        ));
        return false;
    }

    let mut command = Command::new(node);
    command
        .arg(script)
        .args(args)
        .current_dir(project_root)
        .env("DEVECO_SDK_HOME", sdk)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            log(&format!("{label}: failed to start {}: {e}", node.display()));
            return false;
        }
    };

    // Drain stdout and stderr to our stderr concurrently so a chatty child can
    // never deadlock on a full pipe.
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_handle = stdout.map(|pipe| thread::spawn(move || pump(pipe, label)));
    let err_handle = stderr.map(|pipe| thread::spawn(move || pump(pipe, label)));

    let status = match timeout {
        None => child.wait().ok(),
        Some(limit) => wait_with_timeout(&mut child, limit),
    };

    if let Some(h) = out_handle {
        let _ = h.join();
    }
    if let Some(h) = err_handle {
        let _ = h.join();
    }

    match status {
        Some(s) if s.success() => true,
        Some(s) => {
            log(&format!(
                "{label}: exited with {}",
                s.code()
                    .map_or_else(|| "signal".to_string(), |c| c.to_string())
            ));
            false
        }
        None => false,
    }
}

fn wait_with_timeout(
    child: &mut std::process::Child,
    limit: Duration,
) -> Option<std::process::ExitStatus> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if start.elapsed() >= limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    log("timed out after 10 minutes; killed");
                    return None;
                }
                thread::sleep(Duration::from_millis(200));
            }
            Err(_) => return None,
        }
    }
}

/// Copy a child pipe to our stderr, line-buffered, prefixed with `[label] `.
fn pump<R: Read>(mut pipe: R, label: &'static str) {
    let mut buf = [0u8; 4096];
    let mut pending = Vec::new();
    loop {
        match pipe.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                pending.extend_from_slice(&buf[..n]);
                while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = pending.drain(..=pos).collect();
                    emit_line(label, &line);
                }
            }
        }
    }
    if !pending.is_empty() {
        emit_line(label, &pending);
    }
}

fn emit_line(label: &str, raw: &[u8]) {
    let text = String::from_utf8_lossy(raw);
    let trimmed = text.trim_end_matches(&['\r', '\n'][..]);
    if trimmed.is_empty() {
        return;
    }
    let _ = writeln!(std::io::stderr(), "[{label}] {trimmed}");
}

fn log(message: &str) {
    let _ = writeln!(std::io::stderr(), "[arkts-lsp] {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "arkts-lsp-sync-{}-{}-{name}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_at(path: &Path, content: &str, modified: SystemTime) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(modified).unwrap();
    }

    fn project_at(dir: &Path, config_time: SystemTime, baseline: Option<SystemTime>, lock: bool) {
        let profile = r#"{ modules: [{ name: "entry", srcPath: "./entry" }] }"#;
        write_at(&dir.join(OH_PACKAGE_JSON5), "{}", config_time);
        write_at(&dir.join(BUILD_PROFILE_JSON5), profile, config_time);
        write_at(&dir.join(HVIGOR_CONFIG), "{}", config_time);
        write_at(&dir.join("entry").join(OH_PACKAGE_JSON5), "{}", config_time);
        write_at(
            &dir.join("entry").join(BUILD_PROFILE_JSON5),
            "{}",
            config_time,
        );
        if let Some(time) = baseline {
            write_at(&dir.join(SYNC_OUTPUT_PATH), "{}", time);
        }
        fs::create_dir_all(dir.join("oh_modules").join(".ohpm")).unwrap();
        if lock {
            write_at(&dir.join(LOCK_JSON5_PATH), "{}", config_time);
        }
    }

    #[test]
    fn sync_skipped_when_config_is_up_to_date_and_deps_installed() {
        let dir = temp_dir("uptodate");
        let now = SystemTime::now();
        let old = now - Duration::from_secs(60);
        project_at(&dir, old, Some(now), true);
        assert!(matches!(plan_sync(&dir), SyncPlan::Skip(_)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_sync_when_baseline_missing() {
        let dir = temp_dir("nobaseline");
        let now = SystemTime::now();
        project_at(&dir, now, None, true);
        assert!(matches!(plan_sync(&dir), SyncPlan::Full(_)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_sync_when_config_newer_than_baseline() {
        let dir = temp_dir("newer");
        let now = SystemTime::now();
        let old = now - Duration::from_secs(60);
        project_at(&dir, now, Some(old), true);
        assert!(matches!(plan_sync(&dir), SyncPlan::Full(_)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_sync_when_lock_missing_even_if_config_is_old() {
        let dir = temp_dir("nolock");
        let now = SystemTime::now();
        let old = now - Duration::from_secs(60);
        project_at(&dir, old, Some(now), false);
        assert!(matches!(plan_sync(&dir), SyncPlan::Full(_)));
        let _ = fs::remove_dir_all(&dir);
    }
}
