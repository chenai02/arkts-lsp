# Changelog

## 0.4.0 — 2026-12-30

Protocol translation release: the bridge now speaks ace-server's private
document-sync protocol on the editor's behalf.

### Fixed

- **Diagnostics not refreshing after edits in standard LSP clients** (e.g.
  OpenIDEA). ace-server's private protocol treats `textDocument.version` as
  the length of the new text: incremental changes whose version does not
  match the merged length make the server skip re-validation and ask the
  client to reopen the file, and full-text syncs were stored with version
  `1`. The bridge now rewrites every forwarded `didOpen` / `didChange` so
  `version` is the UTF-16 length of the resulting text (the same convention
  devecocli's own MCP path uses). Diagnostics therefore refresh on every
  edit regardless of the DevEco Studio version, instead of depending on the
  `standardIndex` compatibility switch introduced in 26.0.0.610.
- **Windows (CRLF) files** no longer trip that length check by one unit per
  line. The bridge's document mirror keeps the same normalised text
  ace-server stores (CRLF → LF on `didOpen`, full-text changes and after
  every incremental splice), so the two never drift apart. The client's raw
  text is kept separately so LSP edit ranges and syntax highlighting still
  address the editor's buffer.
- `initialize` requests that carry non-empty `initializationOptions` are
  topped up with `clientType: "intellij"` and, when derivable from the
  request, `rootUri` / `lspServerWorkspacePath`; ace-server refuses to start
  when these are missing. Requests without options are left untouched so the
  server derives them from the project path.

### Upgrade notes

- Replace the `arkts-lsp` binary and restart the editor. No configuration
  changes are needed. The embedded devecocli payload is whatever
  `@deveco/deveco-cli-common` is `latest` on npm at build time; if that
  differs from the version your current binary embeds, the new payload is
  extracted to its own cache directory on first launch.
- A DevEco Studio installation is still required. With DevEco Studio
  26.0.0.851 the new behaviour was verified end to end (incremental and
  full-text edits, CRLF files); the translation is applied unconditionally
  and does not depend on a specific DevEco version.

## 0.3.0 — 2026-12-22

Compatibility and cleanup release.

### Fixed

- **Spurious stderr warning on fresh machines**:
  `Bundled skill migration failed ... skills/deveco-cli directory not found`.
  `devecocli serve` now skips bundled-skill migration (it only makes sense for
  `skills` / `init`, not protocol servers), so no marker file is required.
- Embedded devecocli payload rebased on the updated CLI source
  (`1.3.16-alpha`), with the same pruned runtime set as 0.2.0 (knowledgebase,
  skills and unrelated testing/wasm packages removed).

### Upgrade notes

- Replace the `arkts-lsp` binary and restart the editor. The new embedded
  devecocli version (`1.3.16-alpha`) extracts to a fresh cache directory
  (`%LOCALAPPDATA%\arkts-lsp\devecocli\1.3.16-alpha` on Windows,
  `~/.cache/arkts-lsp/devecocli/1.3.16-alpha` on macOS/Linux), so the old
  `1.3.14-alpha` cache is not reused.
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
