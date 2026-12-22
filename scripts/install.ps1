#!/usr/bin/env pwsh
# One-command build + install for arkts-lsp (Windows).
#
# What it does:
#   1. checks prerequisites (cargo; node/npm at build time unless
#      ARKTS_LSP_DEVECOCOLI_DIR is set);
#   2. runs `cargo build --release`, during which build.rs fetches
#      @deveco/deveco-cli-common from npm, prunes unused directories and embeds
#      it into the binary;
#   3. optionally runs the test suite (`-Test`);
#   4. copies target\release\arkts-lsp.exe into cargo's bin directory (on PATH)
#      and verifies `arkts-lsp --version`.
#
# Options:
#   -Refresh            force re-fetching the latest devecocli payload
#   -DevecoVersion <v>  pin @deveco/deveco-cli-common version instead of latest
#   -Test               run `cargo test` after building
param(
  [switch]$Refresh,
  [switch]$Test,
  [string]$DevecoVersion = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

Write-Host "[1/4] Checking prerequisites ..."
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  throw "Missing 'cargo'. Install Rust from https://rustup.rs"
}
if (-not $env:ARKTS_LSP_DEVECOCOLI_DIR) {
  if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
    throw "Missing 'node'. Install Node.js >= 22 (build-time only) or set ARKTS_LSP_DEVECOCOLI_DIR to a prepared payload."
  }
  if (-not (Get-Command npm -ErrorAction SilentlyContinue)) {
    throw "Missing 'npm'. Install Node.js >= 22 (build-time only) or set ARKTS_LSP_DEVECOCOLI_DIR to a prepared payload."
  }
}
if ($Refresh) { $env:ARKTS_LSP_REFRESH_DEVECOCOLI = "1" }
if ($DevecoVersion) { $env:ARKTS_LSP_DEVECOCOLI_VERSION = $DevecoVersion }

Write-Host "[2/4] Building release (build.rs fetches + prunes + embeds devecocli) ..."
cargo build --release --manifest-path (Join-Path $root "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }

if ($Test) {
  Write-Host "[3/4] Running tests ..."
  cargo test --manifest-path (Join-Path $root "Cargo.toml")
  if ($LASTEXITCODE -ne 0) { throw "cargo test failed (exit $LASTEXITCODE)" }
} else {
  Write-Host "[3/4] Skipping tests (pass -Test to run them)"
}

Write-Host "[4/4] Installing and verifying arkts-lsp ..."
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$source = Join-Path $targetDir "release\arkts-lsp.exe"
if (-not (Test-Path $source)) { throw "Build output not found: $source" }
$binDir = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME "bin" } else { Join-Path $env:USERPROFILE ".cargo\bin" }
New-Item -ItemType Directory -Force -Path $binDir | Out-Null
$destination = Join-Path $binDir "arkts-lsp.exe"

try {
  Copy-Item $source $destination -Force -ErrorAction Stop
} catch {
  # Windows cannot overwrite a running .exe, but it can usually rename it:
  # park the old binary and install the new one next to it.
  $backup = "$destination.old-$(Get-Date -Format 'yyyyMMddHHmmss')"
  try {
    Move-Item $destination $backup -Force -ErrorAction Stop
    Copy-Item $source $destination -Force -ErrorAction Stop
    Write-Host "Note: replaced a running arkts-lsp; previous binary kept as $backup"
  } catch {
    throw "Could not replace $destination because a running arkts-lsp locks it. Close your editor (or stop its ArkTS language server) and run the script again."
  }
}

# Best-effort cleanup of binaries parked by earlier replacements.
Get-ChildItem $binDir -Filter "arkts-lsp.exe.old-*" -ErrorAction SilentlyContinue | ForEach-Object {
  try { Remove-Item $_.FullName -Force -ErrorAction Stop } catch {}
}

& $destination --version
if ($LASTEXITCODE -ne 0) { throw "arkts-lsp --version failed (exit $LASTEXITCODE)" }
if (-not (Get-Command arkts-lsp -ErrorAction SilentlyContinue)) {
  Write-Warning "'$binDir' is not on PATH. Add it to PATH and reopen your terminal."
} else {
  Write-Host "Installed to $destination"
}
Write-Host "Done. Restart your editor's ArkTS language server (or the editor) to use the new build."
