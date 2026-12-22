# arkts-lsp

A **Language Server Protocol (LSP) bridge for ArkTS** (`.ets`), open-sourced as a thin Rust
orchestrator around the ArkTS language server bundled with DevEco Studio.

> **What is and isn't open source here.** The ArkTS semantic engine — completion, hover,
> go-to-definition, diagnostics, etc. — is Huawei's **ace-server**, distributed (closed
> source) with DevEco Studio / HarmonyOS Command Line Tools. This project is the
> **host/bridge layer**: it discovers the DevEco toolchain, syncs the project
> (`ohpm install` + `hvigor --sync`), and then runs
> [`devecocli`](https://www.npmjs.com/package/@deveco/deveco-cli)'s `serve lsp --arkts`
> (which spawns ace-server) through a small JSON-RPC proxy. Users must install DevEco
> Studio or the HarmonyOS Command Line Tools themselves.
>
> **devecocli is bundled at build time** into the binary — there is no runtime download
> and users do not need Node.js/npm installed.

## How it works

```
Editor (OpenIDEA, VS Code, …)
   │  LSP over stdio
   ▼
arkts-lsp (this binary, Rust)
   │  1. discover DevEco Studio / CLT + derive node/sdk/ohpm/hvigor
   │  2. locate the HarmonyOS project root (oh-package.json5 / build-profile.json5)
   │  3. sync (only if needed):  node ohpm/pm-cli.js install --all
   │                            node hvigor/bin/hvigorw.js --sync -p product=default
   │  4. extract the embedded devecocli runtime (first use) and run
   │     `node <cache>/…/deveco-cli-common/dist/cli.js serve lsp --arkts`
   │     through the JSON-RPC proxy (hover normalization)
   ▼
devecocli  ──transparent byte bridge──▶  ace-server (DevEco bundled, closed source)
```

- `stdout` is reserved exclusively for LSP framing; bridge logs and sync output go to `stderr`.
- **Sync is skipped when the project is already up to date**: the baseline is
  `.hvigor/outputs/sync/output.json`, compared against the mtimes of the project/module
  `oh-package.json5`, `build-profile.json5` and `hvigor/hvigor-config.json5`; an
  installed `oh_modules/.ohpm/lock.json5` lets ohpm install be skipped too
  (same rule devecocli's MCP path uses). Sync is best-effort: on failure the LSP
  still starts. `--no-sync` skips it entirely.
- **Hover is normalized**: ace-server returns ArkTS hover as a proprietary
  plaintext JSON blob (`{"info":[{"code":…,"data":[{"document":…}]}]}`) that
  only DevEco Studio understands. The bridge's JSON-RPC proxy rewrites it into
  standard Markdown (`code` fence + documentation) so any editor displays it.

## Install

### One-command install (recommended)

**Windows**

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

**macOS / Linux**

```sh
sh scripts/install.sh
```

Both scripts are identical in behavior and accept these options:

| PowerShell | sh | Effect |
| --- | --- | --- |
| `-Refresh` | `--refresh` | re-fetch the latest devecocli payload (ignore build cache) |
| `-DevecoVersion <v>` | `--deveco-version <v>` | pin `@deveco/deveco-cli-common` version instead of `latest` |
| `-Test` | `--test` | also run `cargo test` |

What the single command does, step by step (all automated):

1. **Check prerequisites** — `cargo`; `node`/`npm` are needed only at build time
   (skip them by setting `ARKTS_LSP_DEVECOCOLI_DIR` to a prepared payload).
2. **`cargo build --release`**, during which `build.rs`:
   1. runs `npm install @deveco/deveco-cli-common@latest` (or pinned version)
      into `target/<profile>/build/…/out/devecocli-stage`;
   2. **prunes** the paths in `build.rs`'s `PRUNED` list — currently
      `node_modules/@deveco/deveco-cli-knowledgebase` (~68 MB, docs command) and
      `node_modules/@deveco/deveco-cli-common/skills` (~39 MB, AI-agent skills) —
      both verified unnecessary for `serve lsp`; each step is printed in the
      build log;
   3. archives the remaining `node_modules` to `devecocli.tar.gz` (~16 MB) and
      embeds it into the binary via `include_bytes!`, exporting
      `ARKTS_LSP_DEVECOCOLI_VERSION`;
   4. compiles the release binary (~17 MB).
3. Optionally runs the unit/integration tests (`payload` extraction, hover
   normalization, sync planning, discovery).
4. Copies the binary into cargo's bin directory (on `PATH`) and runs
   `arkts-lsp --version` to verify it and its embedded devecocli version. On
   Windows, if an older running `arkts-lsp.exe` locks the destination, it is
   renamed aside (`*.old-<timestamp>`) before the copy.

Afterwards: restart your editor's ArkTS language server (or the editor). The
first launch extracts the embedded payload (~69 MB) to
`%LOCALAPPDATA%\arkts-lsp\devecocli\<version>` (Windows) or
`~/.cache/arkts-lsp/devecocli/<version>` (macOS/Linux); later launches reuse it.

### Build from source manually

If you prefer raw cargo (equivalent to step 2 above):

```sh
cargo install --path . --force
```

Environment overrides understood by `build.rs`:

- `ARKTS_LSP_DEVECOCOLI_VERSION=<version>` — pin instead of `latest`;
- `ARKTS_LSP_REFRESH_DEVECOCOLI=1` — re-fetch even if the build cache exists;
- `ARKTS_LSP_DEVECOCOLI_DIR=<dir>` — use a prepared directory containing
  `node_modules/@deveco/deveco-cli-common` (no npm/network, no pruning).

Build requirements: Rust toolchain, Node.js / npm and network access (build time
only). Build-time log lines show each step: fetched version, pruned paths and
their sizes, archive size, and embedded version.

### Runtime requirements

Only **DevEco Studio** or **HarmonyOS Command Line Tools** (installed normally or
pointed at via `DEVECO_CLI_STUDIO_PATH` / `DEVECO_CLI_CLT_PATH`). The embedded
runtime is run with DevEco's bundled Node (v22+); a `node` on `PATH` is only a
fallback. On first use the payload is extracted to
`%LOCALAPPDATA%\arkts-lsp\devecocli\<version>` (Windows) or
`~/.cache/arkts-lsp/devecocli/<version>` (macOS/Linux).

## Usage

```sh
arkts-lsp [--project-path <path>] [--no-sync]
```

- `--project-path <path>` — HarmonyOS project root. Default: the current directory
  if it holds `oh-package.json5` / `build-profile.json5`, otherwise a bounded
  downward search.
- `--no-sync` — skip `ohpm install --all` + `hvigor --sync`.
- `-h, --help`, `-V`, `--version` (prints the embedded devecocli version too).

Point your editor's ArkTS language server at `arkts-lsp` over stdio.

### OpenIDEA

`languages/arkts.toml` declares the server with `command = "arkts-lsp"` and no
arguments; the editor sets the working directory to the workspace.

## Toolchain discovery order

Matches `devecocli`:

1. `DEVECO_CLI_STUDIO_PATH`
2. `DEVECO_CLI_CLT_PATH`
3. `DEVECO_HOME`
4. `DEVECO_PATH`
5. platform auto-discovery:
   - **Windows** — `C:\Program Files\Huawei\DevEco Studio` and
     `C:\Program Files (x86)\Huawei\DevEco Studio`.
   - **macOS** — `/Applications` and `~/Applications`, matched by
     `Contents/Resources/product-info.json` `"name": "DevEco Studio"`.
   - **Linux** — none; install Command Line Tools and set `DEVECO_CLI_CLT_PATH`.

### Known limitations

- The Windows registry probe that `devecocli` uses to find non-default DevEco Studio
  installs is not ported yet. If DevEco Studio is installed somewhere other than the
  default `Program Files` path, set `DEVECO_CLI_STUDIO_PATH`.
- The first `initialize` takes several seconds: devecocli/Node startup plus ace-server
  indexing (about 8 s on a mid-size project, measured on Windows). Once the project
  is synced, `arkts-lsp` skips `ohpm`/`hvigor` so it does not add to that.
- Only `serve lsp` is wired up. C/C++ LSP (`devecocli serve lsp --cpp`) and the MCP
  server are not part of this bridge.
- DevEco's ace-server is closed source and not redistributed here. You must install
  DevEco Studio or the HarmonyOS Command Line Tools yourself.

## Troubleshooting

- **Hover prints raw JSON** — you are running an older build or talking to ace-server
  directly. This bridge's proxy normalizes the DevEco hover payload; see
  [How it works](#how-it-works) and upstream issue
  [deveco-cli#884](https://gitcode.com/openharmony-sig/deveco-cli/issues/884).
- **`sync skipped: DEVECO_CLI_STUDIO_PATH is set but does not point to a valid ...`** —
  the env var or `DEVECO_HOME` is stale. Point it at the real DevEco Studio directory
  (contains `product-info.json`, `tools/node`, `tools/ohpm`, `tools/hvigor`) or unset
  it and rely on auto-discovery.
- **`node` not found** — install DevEco Studio / CLT (its bundled Node is used), or
  put Node.js >= 22 on `PATH`.
- **Old devecocli on PATH has no `serve lsp`** — irrelevant: the bridge does not use
  the one on `PATH`; it runs the embedded runtime (`arkts-lsp --version` prints it).
- Logs go to `stderr`; `stdout` carries LSP frames only.

## Privacy and telemetry

`arkts-lsp` itself collects nothing and sends no network requests at runtime. It
writes sync/server logs to `stderr` and extracts the embedded payload to the per-user
cache directory listed above. The embedded `@deveco/deveco-cli-common` is upstream
Huawei code and may run its own version check or telemetry according to its
`PRIVACY.md`; that behavior is unchanged by this project.

## Not affiliated with Huawei

This is an independent, community project. DevEco Studio, HarmonyOS, devecocli and
ace-server are products of Huawei Device Co., Ltd. This repository contains only the
bridge layer and does not redistribute ace-server.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Issues and pull requests are welcome at
<https://github.com/chenai02/arkts-lsp>.

## Third-party notices

`@deveco/deveco-cli-common` (Apache-2.0, Huawei Device Co., Ltd.) is downloaded at
build time and embedded in the binary with its `LICENSE` and `NOTICE` files intact.
See [NOTICE](NOTICE).

## License

Apache-2.0. See [LICENSE](LICENSE).
