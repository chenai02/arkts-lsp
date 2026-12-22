//! Build-time payload: fetch the latest `@deveco/deveco-cli-common` from npm,
//! prune what `serve lsp` does not need, and embed it as a compressed tar.gz.
//!
//! The binary extracts the archive on first use, so end users never download
//! devecocli at runtime. Requirements at build time: Node.js/npm and network
//! access (or `ARKTS_LSP_DEVECOCOLI_DIR` pointing at a prepared `node_modules`).
//!
//! Environment overrides:
//!   ARKTS_LSP_DEVECOCOLI_VERSION       pin a version (default: `latest`)
//!   ARKTS_LSP_REFRESH_DEVECOCOLI=1     re-fetch even if a cached archive exists
//!   ARKTS_LSP_DEVECOCOLI_DIR           use an existing dir with `node_modules`
//!                                      containing `@deveco/deveco-cli-common`

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Print a progress line visible in normal (non-verbose) cargo builds.
macro_rules! build_note {
    ($($arg:tt)*) => {
        println!("cargo:warning=[arkts-lsp] {}", format_args!($($arg)*));
    };
}

const PACKAGE: &str = "@deveco/deveco-cli-common";
const ARCHIVE_NAME: &str = "devecocli.tar.gz";
const VERSION_NAME: &str = "devecocli.version";

/// Payload paths (relative to the staged install root) that `serve lsp` does
/// not use and that would otherwise bloat the binary. Verified that
/// `devecocli serve lsp` (initialize + hover) works without them:
///   - `deveco-cli-knowledgebase` (~68 MB): bundled HarmonyOS docs for `docs`;
///   - `deveco-cli-common/skills/` (~39 MB): AI-agent skills for `skills`/`init`.
///
/// Keep this list minimal and in sync with the tests under `payload.rs`.
const PRUNED: &[&str] = &[
    "node_modules/@deveco/deveco-cli-knowledgebase",
    "node_modules/@deveco/deveco-cli-common/skills",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ARKTS_LSP_DEVECOCOLI_VERSION");
    println!("cargo:rerun-if-env-changed=ARKTS_LSP_REFRESH_DEVECOCOLI");
    println!("cargo:rerun-if-env-changed=ARKTS_LSP_DEVECOCOLI_DIR");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let archive_path = out_dir.join(ARCHIVE_NAME);
    let version_path = out_dir.join(VERSION_NAME);

    let refresh = env::var("ARKTS_LSP_REFRESH_DEVECOCOLI")
        .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if !refresh && archive_path.is_file() && version_path.is_file() {
        let version = fs::read_to_string(&version_path).unwrap_or_default();
        let version = version.trim();
        build_note!(
            "reusing cached payload devecocli {version} ({} bytes)",
            fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0)
        );
        emit_version(version);
        return;
    }

    build_note!("build step 1/4: obtaining {PACKAGE}");
    let custom_dir = env::var("ARKTS_LSP_DEVECOCOLI_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let (staging, prune) = match custom_dir {
        Some(dir) => {
            build_note!("  using ARKTS_LSP_DEVECOCOLI_DIR={dir}");
            (PathBuf::from(dir), false)
        }
        None => (fetch_via_npm(&out_dir), true),
    };

    let common = staging
        .join("node_modules")
        .join("@deveco")
        .join("deveco-cli-common");
    let package_json = common.join("package.json");
    if !package_json.is_file() {
        panic!(
            "{} not found under {} (expected at {})",
            PACKAGE,
            staging.display(),
            package_json.display()
        );
    }
    let meta: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&package_json).expect("read deveco-cli-common package.json"),
    )
    .expect("parse deveco-cli-common package.json");
    let version = meta
        .get("version")
        .and_then(|value| value.as_str())
        .unwrap_or("unknown")
        .to_string();
    build_note!("  resolved version: {version}");

    if prune {
        build_note!("build step 2/4: pruning payload");
        for relative in PRUNED {
            let target = staging.join(relative);
            if target.exists() {
                let bytes = dir_size(&target);
                if let Err(error) = fs::remove_dir_all(&target) {
                    panic!("failed to prune {}: {error}", target.display());
                }
                build_note!(
                    "  pruned {relative} ({:.1} MB)",
                    bytes as f64 / (1024.0 * 1024.0)
                );
            } else {
                build_note!("  already absent: {relative}");
            }
        }
    } else {
        build_note!("build step 2/4: skipping prune for external ARKTS_LSP_DEVECOCOLI_DIR payload");
    }

    build_note!("build step 3/4: archiving node_modules");
    let node_modules = staging.join("node_modules");
    if !node_modules.is_dir() {
        panic!("node_modules not found in payload at {}", staging.display());
    }
    archive_node_modules(&node_modules, &archive_path)
        .unwrap_or_else(|error| panic!("failed to create {}: {error}", archive_path.display()));
    fs::write(&version_path, &version).expect("write version marker");
    let archive_bytes = fs::metadata(&archive_path)
        .map(|meta| meta.len())
        .unwrap_or(0);
    build_note!(
        "build step 4/4: embedded devecocli {version} archive ({} bytes)",
        archive_bytes
    );
    emit_version(&version);
}

fn dir_size(path: &Path) -> u64 {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() {
            return meta.len();
        }
    }
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| dir_size(&entry.path())).sum())
        .unwrap_or(0)
}

fn emit_version(version: &str) {
    println!("cargo:rustc-env=ARKTS_LSP_DEVECOCOLI_VERSION={version}");
}

/// Install `@deveco/deveco-cli-common` into `OUT_DIR/devecocli-stage`.
fn fetch_via_npm(out_dir: &Path) -> PathBuf {
    let stage = out_dir.join("devecocli-stage");
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).expect("create staging dir");

    let requested = env::var("ARKTS_LSP_DEVECOCOLI_VERSION")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "latest".to_string());
    let spec = format!("{PACKAGE}@{requested}");
    build_note!("  fetching {spec} from npm (build-time only) ...");

    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .arg("install")
        .arg("--prefix")
        .arg(&stage)
        .arg(&spec)
        .args(["--omit=dev", "--no-audit", "--no-fund", "--no-progress"])
        .status();
    let status = match status {
        Ok(status) => status,
        Err(error) => panic!(
            "failed to run npm ({error}); Node.js/npm is required to build arkts-lsp \
             (or set ARKTS_LSP_DEVECOCOLI_DIR to a prepared payload)"
        ),
    };
    if !status.success() {
        panic!("npm install {spec} failed with {status}");
    }
    stage
}

/// Archive `node_modules` as a gzip-compressed tarball.
fn archive_node_modules(node_modules: &Path, archive_path: &Path) -> std::io::Result<()> {
    let file = fs::File::create(archive_path)?;
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.append_dir_all("node_modules", node_modules)?;
    let encoder = builder.into_inner()?;
    encoder.finish()?;
    Ok(())
}
