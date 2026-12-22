//! Embedded devecocli payload: extracted once to a per-user cache directory.
//!
//! The archive is produced by `build.rs` (see its module docs) and compiled into
//! the binary, so no download happens on the user's machine. Extraction lands in
//! a versioned directory and is published with an atomic rename; concurrent
//! launches either win the rename or reuse the winner's directory.

use std::env;
use std::fs;
use std::path::PathBuf;

const ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/devecocli.tar.gz"));

/// Version of the embedded `@deveco/deveco-cli-common` package.
pub const VERSION: &str = env!("ARKTS_LSP_DEVECOCOLI_VERSION");

const CLI_RELATIVE: [&str; 5] = [
    "node_modules",
    "@deveco",
    "deveco-cli-common",
    "dist",
    "cli.js",
];

/// Path to the extracted `dist/cli.js`, extracting the embedded archive on
/// first use.
pub fn cli_js() -> Result<PathBuf, String> {
    let root = cache_root();
    let dir = root.join(VERSION);
    let cli = CLI_RELATIVE
        .iter()
        .fold(dir.clone(), |path, part| path.join(part));
    if cli.is_file() {
        return Ok(cli);
    }

    fs::create_dir_all(&root).map_err(|error| {
        format!(
            "failed to create cache directory {}: {error}",
            root.display()
        )
    })?;

    let temp = root.join(format!("{VERSION}.extract-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp);
    fs::create_dir_all(&temp)
        .map_err(|error| format!("failed to create {}: {error}", temp.display()))?;

    eprintln!(
        "[arkts-lsp] extracting embedded devecocli {VERSION} to {} ...",
        dir.display()
    );
    let decoder = flate2::read::GzDecoder::new(ARCHIVE);
    let mut archive = tar::Archive::new(decoder);
    if let Err(error) = archive.unpack(&temp) {
        let _ = fs::remove_dir_all(&temp);
        return Err(format!("failed to extract devecocli payload: {error}"));
    }

    match fs::rename(&temp, &dir) {
        Ok(()) => {}
        // Another process may have published the same version first.
        Err(_) if cli.is_file() => {
            let _ = fs::remove_dir_all(&temp);
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(format!(
                "failed to publish devecocli payload at {}: {error}",
                dir.display()
            ));
        }
    }

    if cli.is_file() {
        Ok(cli)
    } else {
        Err(format!(
            "embedded devecocli payload is missing {}",
            cli.display()
        ))
    }
}

/// Per-user cache root for extracted payloads.
fn cache_root() -> PathBuf {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    #[cfg(not(windows))]
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(env::temp_dir);
    base.join("arkts-lsp").join("devecocli")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_archive_is_present_and_versioned() {
        assert!(!ARCHIVE.is_empty());
        assert!(!VERSION.trim().is_empty());
        assert_ne!(VERSION, "unknown");
    }

    #[test]
    fn extracts_and_finds_cli_js() {
        let cli = cli_js().expect("extract embedded payload");
        assert!(cli.is_file(), "missing {}", cli.display());
        assert!(cli.ends_with("dist/cli.js") || cli.ends_with("dist\\cli.js"));
    }
}
