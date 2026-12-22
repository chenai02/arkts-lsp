# Contributing

Thanks for helping improve `arkts-lsp`!

## Development setup

Requirements:

- Rust (stable, 1.80+)
- Node.js >= 22 and npm **at build time** (build.rs fetches and embeds
  `@deveco/deveco-cli-common`; network access is needed unless you set
  `ARKTS_LSP_DEVECOCOLI_DIR` to a prepared payload)
- DevEco Studio or HarmonyOS Command Line Tools for runtime testing

Common commands:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

One-command build + install: `scripts/install.ps1` (Windows) or `scripts/install.sh`
(macOS/Linux). Pass `-Test` / `--test` to run tests as part of it.

## Pull requests

- Keep changes focused; one problem per pull request.
- Add or update tests for behavior changes (see `src/translate.rs`, `src/sync.rs`,
  `src/discovery.rs`, `src/proxy.rs` for existing patterns).
- Keep `stdout` free of non-LSP output — diagnostics and logs belong on `stderr`.
- Update `README.md` when behavior, flags, or the payload pipeline change.
- Do not commit personal paths, credentials, private project names, or extracted
  payloads (`target/` is ignored).

## Reporting issues

Include your OS, `arkts-lsp --version` (it prints the embedded devecocli version),
DevEco Studio / CLT version, and the relevant `stderr` log lines. Avoid pasting
secrets or private source code.

## Code of conduct

Be respectful and constructive. Harassment or personal attacks are not tolerated.
