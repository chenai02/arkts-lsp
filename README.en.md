# arkts-lsp

[简体中文](README.md)

An **LSP bridge for ArkTS** (`.ets`): discovers the DevEco toolchain, syncs projects only when needed, and runs an embedded devecocli through a JSON-RPC proxy that fronts DevEco's bundled ace-server.

**Supported products / editors**: OpenIDEA (ships `languages/arkts.toml` out of the box), and any editor that supports stdio LSP (VS Code, Neovim, etc.). Runtime requires DevEco Studio or HarmonyOS Command Line Tools.

> **What is open source here.** The ArkTS semantic engine is Huawei's closed-source `ace-server` shipped with DevEco Studio; it is not part of this repo. Users install DevEco Studio or HarmonyOS Command Line Tools themselves. `@deveco/deveco-cli-common` (Apache-2.0) is fetched from npm **at build time**, pruned, and embedded into the binary — nothing is downloaded at runtime. Licences and modification notices for the `tree-sitter-arkts` grammar (MIT) and the highlight query sources (nvim-treesitter Apache-2.0, harmony-contrib MIT) are in [NOTICE](NOTICE).

## Features

- Discovers DevEco Studio / Command Line Tools (`DEVECO_CLI_STUDIO_PATH` > `DEVECO_CLI_CLT_PATH` > `DEVECO_HOME` > `DEVECO_PATH` > platform defaults).
- Syncs only when needed: `ohpm install --all` + `hvigor --sync`, skipped when the project configuration is unchanged.
- Embedded devecocli: fetches the latest `@deveco/deveco-cli-common` at build time, prunes knowledgebase and skills not needed by `serve lsp` (~107 MB saved), and runs it with DevEco's bundled Node.
- Hover normalization: rewrites ace-server's DevEco-proprietary JSON hover payload into standard Markdown for any LSP client.
- Syntax highlighting: answers `textDocument/semanticTokens/{full,range}` locally from `tree-sitter-arkts`, advertising `semanticTokensProvider` in `initialize` even though ace-server does not.
- ~21 MB single-file binary; on first launch extracts the embedded payload (~69 MB) to the user cache directory.

## Install

**Prebuilt binaries**: download the archive for your platform from [Releases](https://github.com/chenai02/arkts-lsp/releases), extract it, and put `arkts-lsp` on `PATH`.

**One-command source build** (needs Rust; Node.js >= 22 / npm at build time):

Windows:
```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```
macOS / Linux:
```sh
sh scripts/install.sh
```
The script checks prerequisites, builds (`build.rs` fetches/prunes/embeds devecocli), compiles, installs into cargo's bin directory, and verifies the version. Options: `-Refresh`/`--refresh`, `-DevecoVersion`/`--deveco-version`, `-Test`/`--test`.

If `vendor/deveco-deveco-cli-common-*.tgz` exists, `build.rs` uses that local tarball as the embedded devecocli payload (runtime dependencies are still installed and pruned), so no npm publish is needed; set `ARKTS_LSP_REFRESH_DEVECOCOLI=1` to bypass a cached archive.

Or build manually: `cargo install --path . --force`.

**Runtime requirement**: DevEco Studio or HarmonyOS Command Line Tools must be installed. On first launch the embedded payload is extracted to `%LOCALAPPDATA%\arkts-lsp\devecocli\<version>` (Windows) or `~/.cache/arkts-lsp/devecocli/<version>` (macOS/Linux).

## Usage

```sh
arkts-lsp [--project-path <path>] [--no-sync]
```

- `--project-path <path>` — HarmonyOS project root; default searches downward from cwd for `oh-package.json5` / `build-profile.json5`.
- `--no-sync` — skip ohpm/hvigor sync.
- `-h, --help`, `-V`, `--version` (also prints the embedded devecocli version).

Set your editor's ArkTS language server command to `arkts-lsp` (stdio). OpenIDEA ships this in `languages/arkts.toml`.

## Environment variables

- Toolchain: `DEVECO_CLI_STUDIO_PATH`, `DEVECO_CLI_CLT_PATH`, `DEVECO_HOME`, `DEVECO_PATH`
- Build-time payload: `ARKTS_LSP_DEVECOCOLI_VERSION` (pin version, default `latest`), `ARKTS_LSP_REFRESH_DEVECOCOLI=1` (ignore build cache), `ARKTS_LSP_DEVECOCOLI_DIR` (reuse an existing offline payload dir)

## Known limitations

- The Windows registry probe is not ported: set `DEVECO_CLI_STUDIO_PATH` if DevEco Studio is installed outside the default Program Files path.
- The first `initialize` takes several seconds (devecocli/Node startup + ace-server indexing); synced projects skip the sync step.
- Only ArkTS `serve lsp` is wired up; C/C++ LSP and the MCP server are not included.
- Upstream hover-format issue: [deveco-cli#884](https://gitcode.com/openharmony-sig/deveco-cli/issues/884).

## Privacy and disclaimer

- `arkts-lsp` itself collects no data and makes no runtime network requests. The embedded Huawei devecocli may perform its own version checks or telemetry per its `PRIVACY.md`.
- Not affiliated with Huawei. DevEco Studio, HarmonyOS, devecocli and ace-server are products of Huawei Device Co., Ltd.

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md). Apache-2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
