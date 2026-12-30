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
- Protocol translation: editors send standard LSP `didOpen` / `didChange` (with an incrementing `version`); the bridge rewrites them into the shape ace-server's private protocol expects — `version` = length of the new text (the same convention devecocli's own MCP path uses) — and tops up client-provided `initializationOptions` with `clientType: "intellij"` and other required fields. Diagnostics therefore refresh after every edit without relying on a version-specific compatibility switch in DevEco Studio.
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

### Toolchain

Set only one installation source. Resolution order:

1. `DEVECO_CLI_STUDIO_PATH` — DevEco Studio installation root
2. `DEVECO_CLI_CLT_PATH` — HarmonyOS Command Line Tools root
3. `DEVECO_HOME` — legacy/compat variable, resolved as a DevEco Studio root
4. `DEVECO_PATH` — legacy/compat variable, resolved as a DevEco Studio root
5. Auto-discovery when unset: Windows checks the default `C:\Program Files\Huawei\DevEco Studio` (and Program Files (x86)); macOS scans `/Applications` and `~/Applications` for `DevEco Studio.app`; Linux has no auto-discovery

Notes:

- The value must be the **toolchain root**, not a subdirectory such as `tools`, `sdk`, `plugins\openharmony` or `bin`.
- If only Command Line Tools is installed, use `DEVECO_CLI_CLT_PATH`; `DEVECO_HOME` / `DEVECO_PATH` expect a DevEco Studio root and do not accept CLT.
- When multiple variables are set, the first one wins; if that value is invalid, startup fails instead of falling through.
- Restart OpenIDEA / the editor after changing environment variables (on Windows, processes started before `setx` will not see the new value).

#### DevEco Studio

The root must contain:

- Windows: `product-info.json`, `tools\node\node.exe`, `tools\ohpm\bin\pm-cli.js`, `tools\hvigor\bin\hvigorw.js`, `sdk\default\sdk-pkg.json`, `plugins\openharmony\ace-server\out\...`
- macOS: `Contents/Info.plist`, `Contents/tools/node/bin/node`, `Contents/sdk/...`, `Contents/plugins/openharmony/ace-server/...`

Windows PowerShell:

```powershell
# Adjust to your actual installation path
$env:DEVECO_CLI_STUDIO_PATH = "D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851"

# Persist for new terminals / editors
setx DEVECO_CLI_STUDIO_PATH "D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851"
```

macOS (the `.app` root works; a trailing `/Contents` is also accepted):

```sh
export DEVECO_CLI_STUDIO_PATH="/Applications/DevEco Studio.app"
```

#### HarmonyOS Command Line Tools

The root must contain `version.txt`, `tool/node/node[.exe]`, `sdk/default/sdk-pkg.json`, `ohpm/bin/pm-cli.js`, `hvigor/bin/hvigorw.js`.

Windows PowerShell:

```powershell
$env:DEVECO_CLI_CLT_PATH = "D:\Huawei\command-line-tools"
setx DEVECO_CLI_CLT_PATH "D:\Huawei\command-line-tools"
```

macOS / Linux:

```sh
export DEVECO_CLI_CLT_PATH="$HOME/command-line-tools"
# Persist in ~/.zshrc or ~/.bashrc
```

#### Verify the paths

Windows PowerShell:

```powershell
# DevEco Studio
Test-Path "$env:DEVECO_CLI_STUDIO_PATH\product-info.json"
Test-Path "$env:DEVECO_CLI_STUDIO_PATH\tools\node\node.exe"

# Command Line Tools
Test-Path "$env:DEVECO_CLI_CLT_PATH\version.txt"
Test-Path "$env:DEVECO_CLI_CLT_PATH\tool\node\node.exe"
```

macOS / Linux:

```sh
# DevEco Studio
test -f "$DEVECO_CLI_STUDIO_PATH/Contents/Info.plist" && echo OK

# Command Line Tools
test -f "$DEVECO_CLI_CLT_PATH/version.txt" && echo OK
```

During `ohpm` / `hvigor` sync, `arkts-lsp` passes the derived SDK path to child processes via `DEVECO_SDK_HOME`; you do not need to set `DEVECO_SDK_HOME` yourself (only standalone `hvigorw` / `ohpm` runs do).

OpenIDEA can also override the environment per language server instead of changing system variables (`%APPDATA%\ai.l0ng.openidea\settings.toml` or `<project>\.openidea\settings.toml`):

```toml
[languageServers.arkts.env]
DEVECO_CLI_STUDIO_PATH = "D:/Huawei/DevEcoStudio/devecostudio-windows-26.0.0.851"
```

### Build-time payload

- `ARKTS_LSP_DEVECOCOLI_VERSION`: pin the `@deveco/deveco-cli-common` version (default `latest`), e.g. `1.3.14-alpha`
- `ARKTS_LSP_REFRESH_DEVECOCOLI=1`: ignore the cached archive and re-fetch/re-archive
- `ARKTS_LSP_DEVECOCOLI_DIR`: reuse an offline payload directory containing `node_modules\@deveco\deveco-cli-common\package.json`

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
