//! DevEco Studio / Command Line Tools installation discovery.
//!
//! Ports the resolution order of devecocli's `ToolProvider` (env vars first,
//! then platform default locations) so the bridge can locate the bundled node,
//! ohpm, hvigor and SDK needed to sync a HarmonyOS project before handing off
//! to `devecocli serve lsp --arkts`.
//!
//! v1 does NOT port the Windows registry JScript probe: a DevEco Studio
//! installed outside the default `C:\Program Files\Huawei\DevEco Studio` path
//! must be pointed at via `DEVECO_CLI_STUDIO_PATH` (or `DEVECO_HOME`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Where the toolchain came from — mirrors devecocli's `InstallSourceType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Studio,
    Clt,
}

/// A resolved DevEco toolchain: the install root and the paths sync needs.
pub struct Toolchain {
    pub source: Source,
    pub root: PathBuf,
    pub node: PathBuf,
    pub sdk: PathBuf,
    pub ohpm: PathBuf,
    pub hvigor: PathBuf,
}

impl Toolchain {
    /// Resolve the toolchain, honouring the same env-var order as devecocli:
    /// `DEVECO_CLI_STUDIO_PATH` > `DEVECO_CLI_CLT_PATH` > `DEVECO_HOME` >
    /// `DEVECO_PATH` > platform auto-discovery.
    pub fn discover() -> Result<Self, String> {
        for (env, expected) in [
            ("DEVECO_CLI_STUDIO_PATH", Source::Studio),
            ("DEVECO_CLI_CLT_PATH", Source::Clt),
            ("DEVECO_HOME", Source::Studio),
            ("DEVECO_PATH", Source::Studio),
        ] {
            if let Some(value) = env::var_os(env) {
                let value = value.to_string_lossy().trim().to_string();
                if value.is_empty() {
                    continue;
                }
                let root = normalize_explicit_root(&value, expected);
                if is_valid_root(&root, expected) {
                    return Ok(Self::build(root, expected));
                }
                return Err(format!(
                    "{env} is set but does not point to a valid {} installation: {value}",
                    label(expected),
                ));
            }
        }
        // Auto-discovery: default install locations only (no registry probe).
        if let Some(root) = autodiscover()? {
            if is_valid_root(&root, Source::Studio) {
                return Ok(Self::build(root, Source::Studio));
            }
            return Err(format!(
                "Found a candidate DevEco Studio at {} but it is missing required components \
                 (node/ohpm/hvigor). Set DEVECO_CLI_STUDIO_PATH or DEVECO_CLI_CLT_PATH.",
                root.display()
            ));
        }
        Err(
            "DevEco Studio / Command Line Tools not found. Install DevEco Studio \
             (https://developer.huawei.com/) or set DEVECO_CLI_STUDIO_PATH / \
             DEVECO_CLI_CLT_PATH to an existing installation."
                .to_string(),
        )
    }

    fn build(root: PathBuf, source: Source) -> Self {
        let (node, sdk, ohpm, hvigor) = derive_paths(&root, source);
        Toolchain {
            source,
            root,
            node,
            sdk,
            ohpm,
            hvigor,
        }
    }
}

fn label(source: Source) -> &'static str {
    match source {
        Source::Studio => "DevEco Studio",
        Source::Clt => "Command Line Tools",
    }
}

/// macOS `.app` bundles are pointed at the bundle root; devecocli strips a
/// trailing `Contents` so the same `buildStudioToolPaths` works. Mirrors that.
fn normalize_explicit_root(input: &str, source: Source) -> PathBuf {
    let mut path = PathBuf::from(input);
    if source == Source::Studio && cfg!(target_os = "macos") && path.ends_with("Contents") {
        path.pop();
    }
    path
}

/// `isValidRoot`: CLT needs `version.txt`; Studio needs its platform marker
/// (`Info.plist` on macOS, `product-info.json` elsewhere) plus the three
/// bundled tools. Matches devecocli's check.
fn is_valid_root(root: &Path, source: Source) -> bool {
    if !root.is_dir() {
        return false;
    }
    match source {
        Source::Clt => root.join("version.txt").exists(),
        Source::Studio => {
            let marker = if cfg!(target_os = "macos") {
                root.join("Contents").join("Info.plist")
            } else {
                root.join("product-info.json")
            };
            if !marker.exists() {
                return false;
            }
            let (node, _sdk, ohpm, hvigor) = derive_paths(root, Source::Studio);
            [node, ohpm, hvigor].iter().all(|p| p.exists())
        }
    }
}

/// Derive the bundled node / SDK / ohpm / hvigor paths from an install root.
/// Mirrors devecocli's `buildStudioToolPaths` / `buildCltToolPaths`.
fn derive_paths(root: &Path, source: Source) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    match source {
        Source::Studio => {
            // macOS: tools live under `<root>/Contents/tools`; elsewhere `<root>/tools`.
            let tools_dir = if cfg!(target_os = "macos") {
                root.join("Contents").join("tools")
            } else {
                root.join("tools")
            };
            let sdk = if cfg!(target_os = "macos") {
                root.join("Contents").join("sdk")
            } else {
                root.join("sdk")
            };
            let node = if cfg!(target_os = "windows") {
                tools_dir.join("node").join("node.exe")
            } else {
                tools_dir.join("node").join("bin").join("node")
            };
            let ohpm = tools_dir.join("ohpm").join("bin").join("pm-cli.js");
            let hvigor = tools_dir.join("hvigor").join("bin").join("hvigorw.js");
            (node, sdk, ohpm, hvigor)
        }
        Source::Clt => {
            let node = if cfg!(target_os = "windows") {
                root.join("tool").join("node").join("node.exe")
            } else {
                root.join("tool").join("node").join("bin").join("node")
            };
            let sdk = root.join("sdk");
            let ohpm = root.join("ohpm").join("bin").join("pm-cli.js");
            let hvigor = root.join("hvigor").join("bin").join("hvigorw.js");
            (node, sdk, ohpm, hvigor)
        }
    }
}

/// Default-location auto-discovery. Windows: the well-known `Program Files`
/// path. macOS: scan `/Applications` and `~/Applications` for `.app` bundles
/// whose `Contents/Resources/product-info.json` identifies as "DevEco Studio".
/// Linux: none (Studio is unavailable; CLT must be set via env).
fn autodiscover() -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "windows") {
        for candidate in [
            PathBuf::from(r"C:\Program Files\Huawei\DevEco Studio"),
            PathBuf::from(r"C:\Program Files (x86)\Huawei\DevEco Studio"),
        ] {
            if candidate.is_dir() {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    } else if cfg!(target_os = "macos") {
        let mut found: Vec<PathBuf> = Vec::new();
        let dirs = [
            PathBuf::from("/Applications"),
            home_applications_dir().unwrap_or_else(|| PathBuf::from("/Applications")),
        ];
        for dir in dirs {
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.ends_with(".app") {
                    continue;
                }
                let app = entry.path();
                if is_deveco_studio_app(&app) {
                    found.push(app);
                }
            }
        }
        Ok(found.into_iter().next())
    } else {
        Ok(None)
    }
}

fn home_applications_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"))
}

/// A `.app` is DevEco Studio when `Contents/Resources/product-info.json` has
/// `"name": "DevEco Studio"` — the directory name itself is not trusted.
fn is_deveco_studio_app(app: &Path) -> bool {
    let info = app
        .join("Contents")
        .join("Resources")
        .join("product-info.json");
    let Ok(text) = fs::read_to_string(&info) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    json.get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim() == "DevEco Studio")
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "arkts-lsp-discovery-{}-{}-{name}",
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn derive_paths_studio_layout() {
        let root = PathBuf::from("root");
        let (node, sdk, ohpm, hvigor) = derive_paths(&root, Source::Studio);
        if cfg!(target_os = "macos") {
            assert!(node.ends_with("Contents/tools/node/bin/node"));
            assert!(sdk.ends_with("Contents/sdk"));
        } else if cfg!(target_os = "windows") {
            assert!(node.ends_with("tools/node/node.exe"));
            assert!(sdk.ends_with("sdk"));
        } else {
            assert!(node.ends_with("tools/node/bin/node"));
            assert!(sdk.ends_with("sdk"));
        }
        assert!(ohpm.ends_with("tools/ohpm/bin/pm-cli.js"));
        assert!(hvigor.ends_with("tools/hvigor/bin/hvigorw.js"));
    }

    #[test]
    fn derive_paths_clt_layout() {
        let root = PathBuf::from("clt");
        let (node, sdk, ohpm, hvigor) = derive_paths(&root, Source::Clt);
        let expected_node = if cfg!(target_os = "windows") {
            "tool/node/node.exe"
        } else {
            "tool/node/bin/node"
        };
        assert!(node.ends_with(expected_node));
        assert!(sdk.ends_with("sdk"));
        assert!(ohpm.ends_with("ohpm/bin/pm-cli.js"));
        assert!(hvigor.ends_with("hvigor/bin/hvigorw.js"));
    }

    #[test]
    fn clt_root_requires_version_txt() {
        let root = temp_dir("clt");
        assert!(!is_valid_root(&root, Source::Clt));
        fs::write(root.join("version.txt"), "# Version: 26.0.0").unwrap();
        assert!(is_valid_root(&root, Source::Clt));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn studio_root_requires_marker_and_tools() {
        let root = temp_dir("studio");
        assert!(!is_valid_root(&root, Source::Studio));

        let marker = if cfg!(target_os = "macos") {
            root.join("Contents").join("Info.plist")
        } else {
            root.join("product-info.json")
        };
        fs::create_dir_all(marker.parent().unwrap()).unwrap();
        fs::write(&marker, "{}").unwrap();
        assert!(!is_valid_root(&root, Source::Studio));

        let (node, _sdk, ohpm, hvigor) = derive_paths(&root, Source::Studio);
        for path in [node, ohpm, hvigor] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
        }
        assert!(is_valid_root(&root, Source::Studio));
        let _ = fs::remove_dir_all(root);
    }
}
