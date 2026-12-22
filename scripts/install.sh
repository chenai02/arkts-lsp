#!/usr/bin/env sh
# One-command build + install for arkts-lsp (macOS/Linux).
#
# What it does:
#   1. checks prerequisites (cargo; node/npm at build time unless
#      ARKTS_LSP_DEVECOCOLI_DIR is set);
#   2. runs `cargo build --release`, during which build.rs fetches
#      @deveco/deveco-cli-common from npm, prunes unused directories and embeds
#      it into the binary;
#   3. optionally runs the test suite (`--test`);
#   4. copies target/release/arkts-lsp into cargo's bin directory (on PATH) and
#      verifies `arkts-lsp --version`.
#
# Options:
#   --refresh             force re-fetching the latest devecocli payload
#   --deveco-version <v>  pin @deveco/deveco-cli-common version instead of latest
#   --test                run `cargo test` after building
set -eu

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$ROOT"

REFRESH=0
RUN_TESTS=0
DEVECO_VERSION=""
while [ $# -gt 0 ]; do
  case "$1" in
    --refresh) REFRESH=1 ;;
    --test) RUN_TESTS=1 ;;
    --deveco-version)
      shift
      [ $# -gt 0 ] || { echo "--deveco-version requires a value" >&2; exit 2; }
      DEVECO_VERSION="$1"
      ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

echo "[1/4] Checking prerequisites ..."
command -v cargo >/dev/null 2>&1 || { echo "Missing 'cargo'. Install Rust from https://rustup.rs" >&2; exit 1; }
if [ -z "${ARKTS_LSP_DEVECOCOLI_DIR:-}" ]; then
  command -v node >/dev/null 2>&1 || { echo "Missing 'node'. Install Node.js >= 22 (build-time only) or set ARKTS_LSP_DEVECOCOLI_DIR to a prepared payload." >&2; exit 1; }
  command -v npm >/dev/null 2>&1 || { echo "Missing 'npm'. Install Node.js >= 22 (build-time only) or set ARKTS_LSP_DEVECOCOLI_DIR to a prepared payload." >&2; exit 1; }
fi
if [ "$REFRESH" -eq 1 ]; then export ARKTS_LSP_REFRESH_DEVECOCOLI=1; fi
if [ -n "$DEVECO_VERSION" ]; then export ARKTS_LSP_DEVECOCOLI_VERSION="$DEVECO_VERSION"; fi

echo "[2/4] Building release (build.rs fetches + prunes + embeds devecocli) ..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

if [ "$RUN_TESTS" -eq 1 ]; then
  echo "[3/4] Running tests ..."
  cargo test --manifest-path "$ROOT/Cargo.toml"
else
  echo "[3/4] Skipping tests (pass --test to run them)"
fi

echo "[4/4] Installing and verifying arkts-lsp ..."
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/release"
SOURCE="$TARGET_DIR/arkts-lsp"
[ -f "$SOURCE" ] || { echo "Build output not found: $SOURCE" >&2; exit 1; }
BIN_DIR="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$BIN_DIR"
DESTINATION="$BIN_DIR/arkts-lsp"
cp -f "$SOURCE" "$DESTINATION"
chmod +x "$DESTINATION"
"$DESTINATION" --version
if ! command -v arkts-lsp >/dev/null 2>&1; then
  echo "Note: '$BIN_DIR' is not on PATH. Add it to PATH and reopen your terminal."
else
  echo "Installed to $DESTINATION"
fi
echo "Done. Restart your editor's ArkTS language server (or the editor) to use the new build."
