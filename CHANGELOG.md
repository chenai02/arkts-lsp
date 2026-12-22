# Changelog

## 0.3.0 — 2026-12-22

Compatibility fixes for standard LSP clients (e.g. OpenIDEA).

### Fixed

- **OpenIDEA / standard LSP clients failed to initialize on some DevEco
  versions** with `Cannot read properties of undefined (reading 'clientType')`.
  `devecocli serve lsp --arkts` now builds and injects DevEco's private
  `initializationOptions` (`modules`, `clientType`, `rootUri`,
  `lspServerWorkspacePath`, `indexingDataLocation`, settings, etc.) into the
  client's `initialize` request before forwarding it to ace-server. It no longer
  relies on a specific ace-server version reconstructing those options from
  `--projectPath` / `--sdkPath`.
- **Spurious stderr warning on fresh machines**:
  `Bundled skill migration failed ... skills/deveco-cli directory not found`.
  `devecocli serve` now skips bundled-skill migration (it only makes sense for
  `skills` / `init`, not protocol servers), so no marker file is required.
- Embedded devecocli payload rebased on the patched CLI source
  (`1.3.15-alpha`), with the same pruned runtime set as 0.2.0 (knowledgebase,
  skills and unrelated testing/wasm packages removed).

### Upgrade notes

- Replace the `arkts-lsp` binary and restart the editor. The new embedded
  devecocli version (`1.3.15-alpha`) extracts to a fresh cache directory
  (`%LOCALAPPDATA%\arkts-lsp\devecocli\1.3.15-alpha` on Windows,
  `~/.cache/arkts-lsp/devecocli/1.3.15-alpha` on macOS/Linux), so the old
  `1.3.14-alpha` cache is not reused.
- OpenIDEA users can remove the temporary
  `[languageServers.arkts.initializationOptions]` workaround from
  `settings.toml`; no client-side initialization options are needed.
- Binary footprint stays in line with 0.2.0 (~21.5 MB; embedded payload
  ~72 MB extracted).

## 0.2.0 — 2026-12-22

ArkTS syntax highlighting via LSP semantic tokens.

- Synthesizes ArkTS syntax highlighting as LSP semantic tokens
  (`textDocument/semanticTokens/{full,range}`) with `tree-sitter-arkts`,
  advertising `semanticTokensProvider` in the `initialize` response even though
  DevEco's ace-server does not provide one.
- Tracks open documents (`didOpen` / `didChange` / `didClose`) in the proxy,
  including UTF-16 incremental edits, and caches tokens per document version.
- OpenIDEA compatibility: uses its `selfKeyword` legend alias so ArkTS keywords
  such as `struct` and `lazy` get keyword colour, and marks ArkUI components and
  capitalized component calls as built-in types so they stand out from plain
  text. Other LSP clients keep the standard token legend.
- Ships the adapted highlight query and adds third-party declarations for
  `tree-sitter-arkts` (MIT) and the nvim-treesitter query portions
  (Apache-2.0) to `NOTICE`.

## 0.1.0 — 2026-12-22

Initial release.

- Discovers the DevEco Studio / HarmonyOS Command Line Tools toolchain
  (`DEVECO_CLI_STUDIO_PATH` > `DEVECO_CLI_CLT_PATH` > `DEVECO_HOME` >
  `DEVECO_PATH` > platform defaults).
- Resolves the HarmonyOS project root (`oh-package.json5` / `build-profile.json5`).
- Syncs only when needed (`ohpm install --all` + `hvigor --sync`), skipping when
  `.hvigor/outputs/sync/output.json` is newer than the project config and
  `oh_modules/.ohpm/lock.json5` exists.
- Embeds `@deveco/deveco-cli-common` at build time (fetched from npm, pruned to
  `serve lsp` needs) and runs it with DevEco's bundled Node; no runtime download.
- Proxies LSP stdio and normalizes DevEco's proprietary ArkTS hover payload into
  standard Markdown.
- One-command build/install scripts for Windows and macOS/Linux.
