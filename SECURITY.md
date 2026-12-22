# Security policy

Please report security issues privately via GitHub Security Advisories:
<https://github.com/chenai02/arkts-lsp/security/advisories/new>

Do not open a public issue for a vulnerability. Include reproduction steps, affected
version (`arkts-lsp --version`), and impact. We aim to acknowledge reports within a
few days.

## Scope

- The Rust bridge (`src/`, `build.rs`, `scripts/`).
- Payload handling: extraction paths, archive parsing, process spawning and the
  JSON-RPC proxy (`src/payload.rs`, `src/proxy.rs`).
- Build-time payload fetching (`build.rs`).

Out of scope: vulnerabilities in DevEco Studio, HarmonyOS Command Line Tools,
ace-server, or `@deveco/deveco-cli-common` itself — report those to Huawei.
