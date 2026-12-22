# arkts-lsp

[English](README.en.md)

为 ArkTS（`.ets`）提供的 **LSP 桥**：发现 DevEco 工具链、按需同步工程，并通过 JSON-RPC 代理运行内嵌的 devecocli 与 DevEco 自带的 ace-server。

**支持的产品/编辑器**：OpenIDEA（已内置 `languages/arkts.toml`），以及任何支持 stdio LSP 的编辑器（VS Code、Neovim 等）。运行需安装 DevEco Studio 或 HarmonyOS Command Line Tools。

> **开源范围**：ArkTS 语义引擎是 DevEco Studio 自带的闭源 `ace-server`，本仓库不包含它，用户需自行安装 DevEco Studio 或 HarmonyOS Command Line Tools。`@deveco/deveco-cli-common`（Apache-2.0）在**构建时**从 npm 拉取、裁剪并嵌入二进制，运行时不再下载。语法高亮使用的 `tree-sitter-arkts`（MIT）及高亮查询来源（nvim-treesitter Apache-2.0、harmony-contrib MIT）的许可与修改声明见 [NOTICE](NOTICE)。

## 特性

- 自动发现 DevEco Studio / Command Line Tools（`DEVECO_CLI_STUDIO_PATH` > `DEVECO_CLI_CLT_PATH` > `DEVECO_HOME` > `DEVECO_PATH` > 平台默认路径）。
- 按需同步工程：`ohpm install --all` + `hvigor --sync`，工程配置未变化时自动跳过。
- 内嵌 devecocli：构建时拉取最新 `@deveco/deveco-cli-common`，裁掉 `serve lsp` 不需要的 knowledgebase 与 skills（约省 107 MB），运行时用 DevEco 自带 Node 执行。
- hover 规范化：把 ace-server 的 DevEco 私有 JSON 转成标准 Markdown，普通 LSP 客户端也能正常显示。
- 语法高亮：即使 ace-server 不支持 semantic tokens，也会在 `initialize` 中声明 `semanticTokensProvider`，并用内嵌的 `tree-sitter-arkts` 本地响应 `textDocument/semanticTokens/{full,range}`。
- 发布产物约 21 MB 单文件二进制；首次启动解压内嵌载荷（约 69 MB）到用户缓存目录。

## 安装

**下载预编译二进制**：从 [Releases](https://github.com/chenai02/arkts-lsp/releases) 下载对应平台压缩包，解压后把 `arkts-lsp` 放入 `PATH`。

**一键源码构建安装**（需 Rust；构建期需 Node.js >= 22 / npm）：

Windows：
```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```
macOS / Linux：
```sh
sh scripts/install.sh
```
脚本会完成：检查环境 → 构建（`build.rs` 拉取/裁剪/嵌入 devecocli）→ 编译 → 安装到 cargo bin → 校验版本。可选参数：`-Refresh`/`--refresh`、`-DevecoVersion`/`--deveco-version`、`-Test`/`--test`。

如仓库存在 `vendor/deveco-deveco-cli-common-*.tgz`，`build.rs` 会优先使用该本地 tarball 作为内嵌 devecocli 载荷（仍会安装其运行时依赖并执行裁剪），无需发布到 npm；覆盖缓存请设置 `ARKTS_LSP_REFRESH_DEVECOCOLI=1`。

也可手动构建：`cargo install --path . --force`。

**运行要求**：已安装 DevEco Studio 或 HarmonyOS Command Line Tools。首次启动会把内嵌载荷解压到 `%LOCALAPPDATA%\arkts-lsp\devecocli\<version>`（Windows）或 `~/.cache/arkts-lsp/devecocli/<version>`（macOS/Linux）。

## 使用

```sh
arkts-lsp [--project-path <path>] [--no-sync]
```

- `--project-path <path>`：HarmonyOS 工程根目录；默认从当前目录向下查找 `oh-package.json5` / `build-profile.json5`。
- `--no-sync`：跳过 ohpm/hvigor 同步。
- `-h, --help`、`-V, --version`（同时显示内嵌 devecocli 版本）。

在编辑器里把 ArkTS 语言服务器命令设为 `arkts-lsp`（stdio）。OpenIDEA 的 `languages/arkts.toml` 已内置该配置。

## 环境变量

- 工具链：`DEVECO_CLI_STUDIO_PATH`、`DEVECO_CLI_CLT_PATH`、`DEVECO_HOME`、`DEVECO_PATH`
- 构建期载荷：`ARKTS_LSP_DEVECOCOLI_VERSION`（固定版本，默认 `latest`）、`ARKTS_LSP_REFRESH_DEVECOCOLI=1`（忽略缓存重新拉取）、`ARKTS_LSP_DEVECOCOLI_DIR`（离线复用已有目录）

## 已知限制

- 未移植 Windows 注册表探测：非默认路径安装 DevEco Studio 时需设置 `DEVECO_CLI_STUDIO_PATH`。
- 首次 `initialize` 需数秒（devecocli/Node 启动 + ace-server 索引）；已同步工程会跳过 sync。
- 仅接入 ArkTS `serve lsp`；不包含 C/C++ LSP 与 MCP。
- 上游 hover 私有格式问题：[deveco-cli#884](https://gitcode.com/openharmony-sig/deveco-cli/issues/884)。

## 隐私与声明

- `arkts-lsp` 自身不收集数据、运行时不联网；内嵌的华为 devecocli 可能按其 `PRIVACY.md` 做版本检查或遥测。
- 本项目与华为无关；DevEco Studio、HarmonyOS、devecocli、ace-server 为华为设备有限公司的产品。

## 贡献与许可

见 [CONTRIBUTING.md](CONTRIBUTING.md)、[SECURITY.md](SECURITY.md)。Apache-2.0，见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。
