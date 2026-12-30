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
- 协议翻译：编辑器按标准 LSP 发送 `didOpen`/`didChange`（递增 version），桥接层会改写成 ace-server 私有协议期望的形态——`version` = 新文本长度（与 devecocli MCP 路径一致），并在客户端提供 `initializationOptions` 时补齐 `clientType: "intellij"` 等必需字段。这样编辑器修改文件后诊断能及时刷新，且不依赖特定 DevEco 版本的兼容开关。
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

### 工具链

只需要配置一个实际安装来源。解析优先级从高到低：

1. `DEVECO_CLI_STUDIO_PATH` — DevEco Studio 安装根目录
2. `DEVECO_CLI_CLT_PATH` — HarmonyOS Command Line Tools 解压根目录
3. `DEVECO_HOME` — 兼容变量，按 DevEco Studio 根目录解析
4. `DEVECO_PATH` — 兼容变量，按 DevEco Studio 根目录解析
5. 未配置时自动探测：Windows 只看默认的 `C:\Program Files\Huawei\DevEco Studio`（及 Program Files (x86)），macOS 扫描 `/Applications` 和 `~/Applications` 下的 `DevEco Studio.app`，Linux 无自动探测

注意事项：

- **变量值必须是工具链根目录**，不要指向 `tools`、`sdk`、`plugins\openharmony`、`bin` 等子目录。
- 只装 Command Line Tools 时必须使用 `DEVECO_CLI_CLT_PATH`；`DEVECO_HOME` / `DEVECO_PATH` 只接受 DevEco Studio 根目录，不能指向 CLT。
- 多个变量同时存在时按上面的优先级取第一个；如果第一个变量值无效，会直接报错，不会继续回退。
- 修改环境变量后需要重启 OpenIDEA / 编辑器（Windows `setx` 后新终端和新进程才会读到）。

#### DevEco Studio

根目录下应存在：

- Windows：`product-info.json`、`tools\node\node.exe`、`tools\ohpm\bin\pm-cli.js`、`tools\hvigor\bin\hvigorw.js`、`sdk\default\sdk-pkg.json`、`plugins\openharmony\ace-server\out\index.js`（老版本为 `out\standardIndex\index.js` 等）
- macOS：`Contents/Info.plist`、`Contents/tools/node/bin/node`、`Contents/sdk/...`、`Contents/plugins/openharmony/ace-server/...`

Windows PowerShell：

```powershell
# 示例路径请按实际安装位置修改
$env:DEVECO_CLI_STUDIO_PATH = "D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851"

# 永久写入用户环境变量（之后新开终端 / 重启 OpenIDEA）
setx DEVECO_CLI_STUDIO_PATH "D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851"
```

macOS（`.app` 根目录即可，也兼容 `.../Contents` 路径）：

```sh
export DEVECO_CLI_STUDIO_PATH="/Applications/DevEco Studio.app"
```

#### HarmonyOS Command Line Tools

根目录下应存在 `version.txt`、`tool/node/node[.exe]`、`sdk/default/sdk-pkg.json`、`ohpm/bin/pm-cli.js`、`hvigor/bin/hvigorw.js`。

Windows PowerShell：

```powershell
$env:DEVECO_CLI_CLT_PATH = "D:\Huawei\command-line-tools"
setx DEVECO_CLI_CLT_PATH "D:\Huawei\command-line-tools"
```

macOS / Linux：

```sh
export DEVECO_CLI_CLT_PATH="$HOME/command-line-tools"
# 持久化可写入 ~/.zshrc 或 ~/.bashrc
```

#### 检查路径是否有效

Windows PowerShell：

```powershell
# DevEco Studio
Test-Path "$env:DEVECO_CLI_STUDIO_PATH\product-info.json"
Test-Path "$env:DEVECO_CLI_STUDIO_PATH\tools\node\node.exe"

# Command Line Tools
Test-Path "$env:DEVECO_CLI_CLT_PATH\version.txt"
Test-Path "$env:DEVECO_CLI_CLT_PATH\tool\node\node.exe"
```

macOS / Linux：

```sh
# DevEco Studio
test -f "$DEVECO_CLI_STUDIO_PATH/Contents/Info.plist" && echo OK

# Command Line Tools
test -f "$DEVECO_CLI_CLT_PATH/version.txt" && echo OK
```

`ohpm` / `hvigor` 同步时，`arkts-lsp` 会自动把推导出的 SDK 路径通过 `DEVECO_SDK_HOME` 传给子进程，无需手动设置 `DEVECO_SDK_HOME`（只有单独在终端运行 `hvigorw` / `ohpm` 时才需要）。

OpenIDEA 也可以不改系统环境变量，改为按语言服务器覆盖（`%APPDATA%\ai.l0ng.openidea\settings.toml` 或项目 `.openidea\settings.toml`）：

```toml
[languageServers.arkts.env]
DEVECO_CLI_STUDIO_PATH = "D:/Huawei/DevEcoStudio/devecostudio-windows-26.0.0.851"
```

### 构建期载荷

- `ARKTS_LSP_DEVECOCOLI_VERSION`：固定拉取的 `@deveco/deveco-cli-common` 版本，默认 `latest`，例如 `1.3.14-alpha`
- `ARKTS_LSP_REFRESH_DEVECOCOLI=1`：忽略构建缓存重新拉取/重新归档
- `ARKTS_LSP_DEVECOCOLI_DIR`：离线复用已有 payload 目录，要求目录下存在 `node_modules\@deveco\deveco-cli-common\package.json`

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
