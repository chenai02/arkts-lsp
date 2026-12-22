# Changelog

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
