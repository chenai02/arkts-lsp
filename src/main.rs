//! `arkts-lsp` — a stdio Language Server bridge for ArkTS.
//!
//! Responsibilities (the open-source, editor-facing part):
//!   1. discover the DevEco Studio / Command Line Tools installation,
//!   2. locate the HarmonyOS project root,
//!   3. sync the project when needed (`ohpm install --all` + `hvigor --sync`,
//!      skipped when the project is already up to date),
//!   4. run the embedded devecocli runtime (`serve lsp --arkts`, which spawns
//!      DevEco's bundled ace-server) through a JSON-RPC proxy that normalizes
//!      ace-server's proprietary hover payload into standard Markdown.
//!
//! devecocli is fetched at build time and embedded in the binary; nothing is
//! downloaded at runtime. The semantic engine (ace-server) is closed-source and
//! shipped with DevEco. stdout is reserved for LSP framing — all diagnostics
//! and sync output go to stderr.

mod discovery;
mod highlight;
mod payload;
mod protocol;
mod proxy;
mod sync;
mod translate;

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const MARKERS: [&str; 2] = ["oh-package.json5", "build-profile.json5"];
const MAX_SEARCH_DEPTH: usize = 4;

struct Args {
    project_path: Option<PathBuf>,
    no_sync: bool,
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(message) => {
            log(&message);
            std::process::exit(2);
        }
    };

    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let project_root = resolve_project(&cwd, args.project_path.as_deref());

    match &project_root {
        Some(root) => log(&format!("project root: {}", root.display())),
        None => log("no HarmonyOS project marker found; letting devecocli search from cwd"),
    }

    // Discover once: used for both sync and choosing the bundled node runtime.
    let toolchain = discovery::Toolchain::discover();

    if !args.no_sync {
        match &toolchain {
            Ok(toolchain) => {
                let target = project_root.as_deref().unwrap_or(&cwd);
                if !sync::run_sync(toolchain, target) {
                    log("continuing without a complete sync");
                }
            }
            Err(message) => {
                // Sync needs the toolchain; devecocli re-discovers it for the
                // LSP itself, so report and continue.
                log(&format!("sync skipped: {message}"));
            }
        }
    }

    let code = launch_devecocli(project_root.as_deref(), &cwd, toolchain.as_ref().ok());
    std::process::exit(code);
}

fn parse_args() -> Result<Args, String> {
    parse_args_from(env::args().skip(1))
}

fn parse_args_from<I: Iterator<Item = String>>(mut iter: I) -> Result<Args, String> {
    let mut args = Args {
        project_path: None,
        no_sync: false,
    };
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!(
                    "arkts-lsp {} (embedded devecocli {})",
                    env!("CARGO_PKG_VERSION"),
                    payload::VERSION
                );
                std::process::exit(0);
            }
            "--no-sync" => args.no_sync = true,
            "--project-path" => {
                let Some(value) = iter.next() else {
                    return Err("--project-path requires a value".to_string());
                };
                args.project_path = Some(PathBuf::from(value));
            }
            other if other.starts_with("--project-path=") => {
                let value = &other["--project-path=".len()..];
                args.project_path = Some(PathBuf::from(value));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(args)
}

fn print_help() {
    println!(
        "arkts-lsp {} (embedded devecocli {})\n\nUsage: arkts-lsp [--project-path <path>] [--no-sync]\n\n\
         Options:\n  \
           --project-path <path>  HarmonyOS project root (default: search cwd downward)\n  \
           --no-sync              Skip ohpm install + hvigor sync before starting the LSP\n  \
           -h, --help             Show this help\n  \
           -V, --version          Show version\n\n\
         Requires DevEco Studio or HarmonyOS Command Line Tools. The devecocli runtime is \
         embedded in this binary and extracted on first use.",
        env!("CARGO_PKG_VERSION"),
        payload::VERSION
    );
}

/// Resolve the HarmonyOS project root: an explicit `--project-path`, or the
/// nearest directory (cwd first, then shallowest descendant) holding a
/// `oh-package.json5` / `build-profile.json5` marker. Mirrors devecocli's
/// downward `--auto-detect` search.
fn resolve_project(cwd: &Path, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        });
    }
    if has_marker(cwd) {
        return Some(cwd.to_path_buf());
    }
    let mut frontier = vec![cwd.to_path_buf()];
    for _ in 0..MAX_SEARCH_DEPTH {
        let mut next = Vec::new();
        for dir in frontier {
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                if has_marker(&path) {
                    return Some(path);
                }
                next.push(path);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    None
}

fn has_marker(dir: &Path) -> bool {
    MARKERS.iter().any(|m| dir.join(m).is_file())
}

/// Run the embedded devecocli (`dist/cli.js serve lsp --arkts ...`) through
/// the JSON-RPC proxy. Prefers DevEco's bundled node (it satisfies devecocli's
/// Node >= 22 requirement), falling back to `node` on PATH.
fn launch_devecocli(
    project_root: Option<&Path>,
    cwd: &Path,
    toolchain: Option<&discovery::Toolchain>,
) -> i32 {
    let node = match toolchain.map(|toolchain| &toolchain.node) {
        Some(node) if node.is_file() => node.clone(),
        _ => match resolve_program("node") {
            Some(node) => node,
            None => {
                log(
                    "`node` is required to run devecocli, but neither DevEco Studio's bundled \
                     node nor a `node` on PATH was found. Install DevEco Studio or Node.js >= 22.",
                );
                return 127;
            }
        },
    };

    let cli = match payload::cli_js() {
        Ok(cli) => cli,
        Err(message) => {
            log(&message);
            return 1;
        }
    };

    let mut args = vec![cli.to_string_lossy().into_owned()];
    args.extend(build_lsp_args(project_root));
    proxy::run(&node, &args, cwd)
}

fn build_lsp_args(project_root: Option<&Path>) -> Vec<String> {
    let mut args: Vec<String> = ["serve", "lsp", "--arkts"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    match project_root {
        Some(root) => {
            args.push("--project-path".to_string());
            args.push(root.to_string_lossy().into_owned());
        }
        None => args.push("--auto-detect".to_string()),
    }
    args
}

/// Locate an executable on PATH, honouring `PATHEXT` on Windows (npm-installed
/// shims are `.cmd` files that a bare `Command::new` lookup would not find).
fn resolve_program(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    #[cfg(windows)]
    {
        let pathext = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
        let exts: Vec<String> = pathext
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        for dir in env::split_paths(&path_var) {
            for ext in &exts {
                let candidate = dir.join(format!("{name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

fn log(message: &str) {
    let _ = writeln!(std::io::stderr(), "[arkts-lsp] {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "arkts-lsp-main-{}-{}-{name}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_args_defaults() {
        let args = parse_args_from(std::iter::empty()).unwrap();
        assert!(args.project_path.is_none());
        assert!(!args.no_sync);
    }

    #[test]
    fn parse_args_reads_project_path_both_forms() {
        let args =
            parse_args_from(["--project-path".to_string(), "a".to_string()].into_iter()).unwrap();
        assert_eq!(args.project_path, Some(PathBuf::from("a")));
        let args = parse_args_from(["--project-path=b".to_string()].into_iter()).unwrap();
        assert_eq!(args.project_path, Some(PathBuf::from("b")));
    }

    #[test]
    fn parse_args_no_sync_and_rejects_bad_input() {
        let args = parse_args_from(["--no-sync".to_string()].into_iter()).unwrap();
        assert!(args.no_sync);
        assert!(parse_args_from(["--bogus".to_string()].into_iter()).is_err());
        assert!(parse_args_from(["--project-path".to_string()].into_iter()).is_err());
    }

    #[test]
    fn resolve_project_prefers_cwd_marker() {
        let cwd = temp_dir("cwd");
        fs::write(cwd.join("oh-package.json5"), "{}").unwrap();
        assert_eq!(resolve_project(&cwd, None), Some(cwd.clone()));
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn resolve_project_searches_downward() {
        let cwd = temp_dir("down");
        let app = cwd.join("entry");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("build-profile.json5"), "{}").unwrap();
        assert_eq!(resolve_project(&cwd, None), Some(app.clone()));
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn resolve_project_returns_none_when_missing() {
        let cwd = temp_dir("none");
        assert_eq!(resolve_project(&cwd, None), None);
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn resolve_project_respects_explicit_path() {
        let cwd = temp_dir("explicit");
        let absolute = cwd.join("proj");
        assert_eq!(resolve_project(&cwd, Some(&absolute)), Some(absolute));
        assert_eq!(
            resolve_project(&cwd, Some(Path::new("rel"))),
            Some(cwd.join("rel"))
        );
        let _ = fs::remove_dir_all(&cwd);
    }
}
