# Changelog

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
