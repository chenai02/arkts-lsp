# DevEco Studio 26.0.0.851 — ArkTS LSP didChange / 诊断刷新机制分析

> 分析对象：`D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851`
> （product-info: `"version": "26.0.0.851"`, build `261.23567.138.36.2600851`，自带 Node v24.14.1）
>
> 场景：openidea（标准 LSP 客户端）通过本项目打包的 arkts-lsp 连接 DevEco 的 ArkTS
> 语义引擎，打开 `.ets` 文件后修改文件，诊断（publishDiagnostics）能正常刷新。
> 本文解释 26.0.0.851 上这条链路为什么能正常工作，全部结论附可复核的代码证据。

## TL;DR

26.0.0.851 能正常工作，是因为它的 ace-server 自带一个**标准 LSP 服务端入口**
`out/standardIndex/index.js`（DevEco Studio 26.0.0.610 才引入）。该入口在构造时设置
`emitterForUt.triggerByStandardLsp = true`，而 ace-server 内部所有 version 敏感逻辑
都以此开关分支：标准 LSP 模式下**跳过华为私有的"version = 新文本长度"一致性校验**，
并直接采用客户端 `textDocument.version`。因此 openidea 按 LSP 标准发送的
"全量/增量 didChange + 递增 version(1,2,3…)"能够被正确消化，每次编辑都会触发重新
分析并推送新诊断。 arkts-lsp 代理与内嵌 devecocli 均为**逐字节透传**，不参与该语义。

## 1. 完整链路：消息从 openidea 到语义引擎

```
openidea (标准 LSP 客户端, clientInfo.name = "OpenIDEA")
   │  stdio, JSON-RPC (Content-Length 分帧)
   ▼
arkts-lsp (本项目, Rust 代理)
   │  · 本地镜像 didOpen/didChange 文本，仅用于自算 semantic tokens
   │  · textDocument/didChange 等所有消息【原样转发】
   ▼
devecocli serve lsp --arkts (项目构建期内嵌的载荷)
   │  · LspClient 解析/转发，sendDidChange 原样透传
   │  · 启动 ace-server：Gl(arktsLangServerPath, true)
   │      → plugins/openharmony/ace-server/out/standardIndex/index.js
   ▼
ace-server standardIndex 入口 (26.0.0.851 自带)
   · 构造时 emitterForUt.triggerByStandardLsp = true
   · didChange 走 executeForClient（主进程内处理）
   · version 全部按 LSP 标准语义使用
```

各层职责与证据：

### 1.1 arkts-lsp 代理：透传，不改写任何字段

`src/proxy.rs`：

- `handle_client_message()`（proxy.rs:198 起）对 `textDocument/didChange` 仅调用
  `change_document(docs, params)` 做本地文本镜像（供 `textDocument/semanticTokens/*`
  本地应答使用），随后返回 `ClientAction::Forward`，**帧的 headers + body 原封不动**
  写入子进程 stdin（proxy.rs:110-117）。
- `change_document()`（proxy.rs:288 起）只维护自己的 `DocState.text`，对转发的消息
  没有任何影响。version 是多少、全量还是增量，都由客户端决定。

结论：**本项目在两台机器上行为完全一致，不构成差异变量**；didChange 语义完全由
下游 ace-server 决定。

### 1.2 devecocli：透传 + 选择服务端入口

内嵌 devecocli 载荷（`vendor/deveco-deveco-cli-common-1.3.16-alpha.tgz`，包内
package.json 版本仍标 1.3.14-alpha）的 `dist/cli.js`：

- **转发侧**（StdHandle）：
  ```js
  sendDidChange(e){
    let t=e.textDocument.uri, r=this.diagnosticMap.get(t);
    r&&(r.clear(), this.registerDiagnosticTimeout(t)),
    this.client.sendNotification(x.DID_CHANGE, e)   // ← params 原样
  }
  ```
- **启动侧**（`serve lsp`，函数 `Wbe`）：
  ```js
  let i = e.arktsLangServerPath;
  i || (v.error("ace-server not found ..."), process.exit(1));
  let o = Gl(i, !0);   // ← 无条件优先 standardIndex 入口
  ```
  ```js
  function Gl(n, e){
    let t = e ? join("standardIndex","index.js") : "index.js";
    return existsSync(join(n,"ace-server"))
      ? join(n,"ace-server","out",t)
      : join(n,"out",t)
  }
  ```
- `arktsLangServerPath` 的候选与标记：
  `studioArktsLangServerCandidates(e) → [{ root: <studio>/plugins/openharmony,
  marker: <root>/ace-server/out/index.js }]`。
- **`standardIndex` 入口的引入版本**——devecocli 自己的报错文案（MCP 特性路由处）：
  > "The standard LSP protocol entry
  > (plugins/openharmony/ace-server/out/standardIndex/index.js) was not found.
  > **Please upgrade DevEco Studio to version 26.0.0.610 or later** to use this tool."

  即：standardIndex 入口自 **26.0.0.610** 起提供，26.0.0.851 自然具备。

- 启动命令由 `xf()` 构造：`node --expose-gc --max-old-space-size=<MB> ... <serverPath>
  --stdio --logger-path=<log> --logger-level=TRACE --projectPath=<p> --sdkPath=<s>`。
  serve-lsp 走 `transportFlag ?? "--stdio"`，即 stdio 模式。

## 2. standardIndex 入口：`triggerByStandardLsp` 的设定

`plugins/openharmony/ace-server/out/standardIndex/index.js`（26.0.0.851，6,723,118
字节）中的连接类构造函数（搜索 `triggerByStandardLsp=!0`，全文件唯一一处赋真）：

```js
constructor(E, y=!1, C="", D="", P=""){
  ...
  this._triggerByUt = y,
  c.emitterForUt.init(E, y, !0),          // init(connection, triggerByUt, triggerByCLI)
  c.emitterForUt.triggerByStandardLsp = !0,   // ★ 标准模式开关
  E.onInitialize(I => { ... return this.checkInitializeParams(I)
        ? (...executeForClient... INITIALIZE..., this.getLSPCapabilities())
        : {capabilities:{}} }),
  this.registerLifecycleHandlers(E),
  this.registerDocumentHandlers(E),        // didChange 直连 executeForClient
  this.registerLanguageFeatureHandlers(E),
  ...
  this._connection = E,
  this._connection.listen()
}
```

`emitterForUt`（EventEmitter 单例，out/index.js 模块内，搜索 `emitterForUt=void 0`）
维护三种触发源：`_triggerByUt`（DevEco 内部）、`_triggerByCLI`、`_triggerByStandardLsp`
（标准 LSP 客户端）。**standardIndex 入口把第三者置真。**

### 2.1 handler 接线：主进程 executeForClient 路径

standardIndex 的 `registerDocumentHandlers`：

```js
E.onDidChangeTextDocument(y => {
  const C = MsgHandlerFactory.getMsgHandler(MsgType.DID_CHANGE_TEXT_DOCUMENT);
  C?.executeForClient?.call(C, y, this._globalCache);
})
```

即 standardLsp 模式下 didChange 由 `DidChangeTextDocumentHandler.executeForClient`
**在主进程内同步处理**（不再经 worker 线程转发）。验证与推送也走主进程：
搜索 `sendDiagnostics by main process`：

```js
let $ = F.emitterForUt.triggerByStandardLsp,
    L = Q?.doValidateDocument(Y, G, $ ? void 0 : k.sendValidateResultCallback,
                              k.sendTraceInfoCallback, H) ?? [];
($ || this.noNeedChildPro(Y)) && (
  I.default.trace(`lsp server sendDiagnostics by main process: ${L.length}`),
  K.data.result = { version: P.ValidateVersionCode.Ets, uri: Y.uri, diagnostics: L }, ...)
```

> 附注：推送里的 `version: 2000` 不是文档版本号，而是 `ValidateVersionCode.Ets`
> （`p[p.Ets=2e3]="Ets"`，见 cli/ace-server 内的枚举定义）。实测 openidea 不受影响。

## 3. version 语义：标准分支 vs. 包内 legacy 分支

26.0.0.851 的 ace-server **同时携带**两套 didChange 语义——标准分支
（`triggerByStandardLsp=true` 时生效，即 standardIndex 入口）和 legacy 分支
（DevEco Studio 自用）。逐点对比（均可在 out/index.js 与 standardIndex/index.js
中搜索到同一份代码，两者为同一套 webpack 模块）：

### 3.1 增量 didChange — `checkContentDiff`

```js
static checkContentDiff({content, offsetStart, offsetEnd}, q, G, Q){
  let $ = Q,                                   // forceReopen
      L = _.emitterForUt.triggerByStandardLsp,
      M = !1;
  if (M = !!L || content.length === q.textDocument.version, M) {
      //              ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ 私有校验：新文本长度 === version
      let B = getFileFsPath(q.textDocument.uri),
          U = L ? q.textDocument.version : G.version + 1,   // 标准模式直接用客户端 version
          W = { newDoc: TextDocument.create(q.textDocument.uri, G.languageId, U, content) };
      ... updateAndAddDocuments(B, W); this.updateRealPathDocument(B, W);
  } else {
      $ = !0,   // forceReopen = true：不重新分析，改为请求客户端强制重开
      MsgHandler.forwardingMsgToClient({ type: DID_CHANGE_TEXT_DOCUMENT,
        data: { result: { uri, length: content.length, version: q.textDocument.version }, ... } });
  }
  return $
}
```

- **标准模式（851 生效）**：`!!L` 为真 → 长度校验被短路，文档版本取客户端值。
- **legacy 语义**：`version` 字段被当作**新文本长度**使用。这不是猜测——错误日志的
  措辞直接把 version 叫 "client length"（见 3.4），且 devecocli 自发 didOpen 时也用
  `version: r.length`（checkFile，`sendNotification({method:"textDocument/didOpen",
  params:{textDocument:{..., version:r.length}}})`）。DevEco Studio 客户端配合该约定，
  而标准 LSP 客户端发递增计数器，长度几乎永不相等。

### 3.2 全量 didChange — `didChangeTextDocumentFull`

```js
static didChangeTextDocumentFull(Y, K){
  let H = getLanguageIdByPath(Y.textDocument.uri);
  if (H) {
    let q = _.emitterForUt.triggerByStandardLsp ? Y.textDocument.version : 1,  // ★ legacy 硬编码 1
        G = TextDocument.create(Y.textDocument.uri, H, q, replaceSoftSpaceCharacter(K.text)), ...
  }
}
```

标准模式用客户端 version；legacy 模式**硬编码为 1**。

### 3.3 空变更 — `didChangeTextDocumentVersion`

```js
static didChangeTextDocumentVersion(Y, K){
  let G = documents.get(getFileFsPath(Y))?.newDoc;
  if (G) {
    let Q = _.emitterForUt.triggerByStandardLsp ? K : G.version + 1,
        $ = TextDocument.create(Y, G.languageId, Q != null ? Q : G.version + 1, G.getText());
    ... updateAndAddDocuments(q, {newDoc:$}) ...
  }
}
```

`executeForClient` 调用它时传入客户端 version（`didChangeTextDocumentVersion(
Y.textDocument.uri, Y.textDocument.version)`），标准模式下被原样采用。

### 3.4 forceReopen 兜底（legacy 分支的出口，标准模式下不触发）

```js
executeOnMainThreadForWorker(Y, K){
  Y.data.result?.hasOwnProperty?.("uri") &&
    K.sendNotification("aceProject/onForceOpenFile", Y.data).then(() =>
      A.default.warn(`Warning File: ... content diff,
        server length: ${Y.data.result.length},
        client length: ${Y.data.result.version}`))   // ← "version" 即 "client length"
}
```

`aceProject/onForceOpenFile` 是华为私有通知，标准 LSP 客户端（含 openidea）不处理；
私有协议下 mismatch → 不调用 `callOnDidChangeContent` → 不重新分析、不推送新诊断。

### 3.5 worker 路径的磁盘回退 `k()`（legacy，标准模式的 executeForClient 不经过）

out/index.js 搜索 `TextDocument.create(j,K,1,H)`：

```js
function k(j){   // didChange 处理中，文档不在缓存时 → 从磁盘读内容，version 硬编码 1
  let Y = getFileFsPath(j);
  if (!existsSync(Y) || documents.has(Y)) return;
  let K = getLanguageIdByPath(j);
  if (K !== void 0 && isValidateFile(j, K)) {
    let H = replaceSoftSpaceCharacter(readFileSync(Y, {encoding: ENCODING})),
        q = TextDocument.create(j, K, 1, H);   // ★ version = 1
    updateAndAddDocuments(Y, {newDoc: q})
  }
}
```

standardIndex 的 executeForClient 路径**不调用** `k()`（它只出现在 executeOnWorker
中），因此标准模式下不存在"用磁盘内容顶替缓冲区、version=1"的行为。

### 3.6 didOpen 的 version

standardIndex 路径（搜索 `executeForClient DidOpenTextDocumentHandler`）：

```js
let R = emitterForUt.triggerByStandardLsp
        ? x.textDocument.version           // 标准模式：客户端 version
        : O.generateTextVersion(w, k),     // legacy：文本哈希当 version
    j = TextDocument.create(x.textDocument.uri, N, R, k);
```

## 4. 实测验证（openidea 行为复刻）

探针：`.probe/probe2.mjs`（以 OpenIDEA clientInfo 初始化，能力集复刻 openidea 的
ide-lsp caps；依次执行 didOpen(坏文本) → **增量** didChange v2（行内最小 diff）→
诊断 pull → **全量** didChange v3 → didClose+didOpen 重开）。

运行方式（本机，26.0.0.851 经 `DEVECO_CLI_STUDIO_PATH`/`DEVECO_HOME` 指定）：

```powershell
$env:DEVECO_CLI_STUDIO_PATH = 'D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851'
node D:\AI\workspace\arkts-lsp\.probe\probe2.mjs
```

结果（完整日志：`.probe/probe2-log-26.txt`）：

| 步骤 | 客户端发送 | 服务端反应 |
|---|---|---|
| 1. didOpen（含 2 个类型错误的文本） | `version: 1` | `publishDiagnostics` **n=2**（`Type 'string' is not assignable to type 'number'` 等） |
| 2. 磁盘修复 + **增量** didChange（2 个行内 range 编辑） | `version: 2` | **0.4s 内** `publishDiagnostics` **n=0** ✅ 诊断刷新 |
| 3. textDocument/diagnostic 拉取 | — | items=0，与推送一致 |
| 4. **全量** didChange | `version: 3` | `publishDiagnostics` n=0 ✅ |
| 5. didClose + didOpen（修复后文本） | `version: 4` | `publishDiagnostics` n=0 ✅ |

时间线（相对启动）：`@26.2s v=2000 n=2 → @26.7s n=0 → @27.2s n=0 → @27.7s n=0`。
每次 didChange（增量或全量）都触发了重新分析并及时推送，无 `onForceOpenFile`、
无 "content diff" 告警 —— 与第 3 节的标准分支行为完全吻合。

## 5. 环境前提

- **入口存在**：`plugins/openharmony/ace-server/out/standardIndex/index.js`
  （26.0.0.610+ 特性，851 具备；另附 `out/index.js`、`out/worker/index.js`、
  `out/projectModel/index.js`）。
- **Node 版本满足载荷要求**：851 自带 `tools/node/node.exe` = **v24.14.1**，可正常
  运行内嵌 devecocli（其依赖链需要较新 V8，例如 string-width 的 `/v` 正则旗标）。
  arkts-lsp 优先使用 DevEco 自带 node（`launch_devecocli` → `toolchain.node`）。
- **工具链识别**：851 根目录含 `product-info.json` + `tools/{node,ohpm,hvigor}`，
  是合法 Studio 根；本项目 `discovery.rs` 与内嵌 devecocli 均能解析。

## 6. 结论

26.0.0.851 之所以"打开 .ets 后修改文件能正常诊断"，链条上每一环都是明确的：

1. arkts-lsp（本项目）与内嵌 devecocli 都是**透传**，openidea 的标准 didChange
   （全量/增量 + 递增 version）原样到达 ace-server；
2. devecocli `serve lsp` 写死优先 `standardIndex` 入口，851 自带该入口；
3. standardIndex 构造时 `triggerByStandardLsp=true`，使 didChange 全部走
   `executeForClient` 主进程路径；
4. 该开关令 ace-server 内四处 version 敏感逻辑全部切换到标准语义：
   增量校验 `!!L || content.length===version` 中 `!!L` 恒真（长度校验失效），
   全量/空变更/didOpen 的 version 取客户端值而非 `1`/`内部+1`/文本哈希；
5. 于是每次编辑都落到 `callOnDidChangeContent` → 重新验证 →
   `sendDiagnostics by main process` 推送新诊断——实测 0.4s 内完成。

换言之，851 的"正常"依赖一个**版本敏感的兼容开关**（`triggerByStandardLsp`，
26.0.0.610 引入）。该开关不生效时，同一份 ace-server 代码会落回华为私有语义
（version=文本长度、长度不匹配即 forceReopen + `aceProject/onForceOpenFile`、
全量同步 version=1），标准 LSP 客户端的编辑将无法刷新诊断。851 上该开关确实生效，
这是它能与 openidea 正常协作的全部原因。

## 7. 后续处理：桥接层已实现协议翻译

鉴于上述"正常"依赖一个版本敏感的开关，`arkts-lsp` 不再对 `didOpen` / `didChange`
纯透传，而是把它们翻译成私有协议的形态（`src/protocol.rs`），使行为与 DevEco 版本
无关：

- `version` 改写为**新文本的 UTF-16 长度**（`didOpen` 用打开文本，`didChange` 用
  桥接层合并 `contentChanges` 后的全文），与 devecocli MCP 路径 `version: text.length`
  一致。`contentChanges` 本身原样转发。
- 文档镜像与服务端保持**同一份规范化文本**：ace-server 的
  `replaceSoftSpaceCharacter`（`de.replace(/\r\n/g, "\n")`）在 `didOpen`、全量同步和
  增量拼接（`generateNewText`，对每一段拼接结果都会做）三处都会先规范化再入库，
  校验用的也是规范化后的长度。桥接层在文本入库时做同样的规范化，`version` 就是
  镜像文本的长度；这样镜像与服务端永远是同一份文本，增量 `range` 的后续合并才不会
  与服务端分叉。客户端的原始文本（含 `\r\n`）另存一份，供 LSP `range` 定位和语法
  高亮使用——它们按编辑器缓冲区寻址。
- `initialize` 带**非空** `initializationOptions` 时补齐 `clientType: "intellij"` 及
  可从请求推导的 `rootUri` / `lspServerWorkspacePath`；未带 options 时保持原样，让
  服务端按 `--projectPath` 自动生成（即 §2 描述的 851 默认路径）。

验证：`cargo test` 42 项通过；`.probe/forward-check.mjs` 用回显假服务器捕获桥接层
实际转发的帧，确认 `didOpen.version=28`（含一个 😀 的 28 个 UTF-16 单元）、
增量/全量 `didChange.version=27`、options 已补齐；`.probe/probe2.mjs` 对 851 实测，
增量与全量 didChange 后 0.4s 内均推送 `publishDiagnostics n=0`。

## 附录 A. 证据定位表（26.0.0.851 精确 build）

| 证据 | 文件 | 定位方式 |
|---|---|---|
| 透传 didChange | `src/proxy.rs` | L223-226（Forward）、L288-318（本地镜像） |
| serve-lsp 选入口 `Gl(i,!0)` | 内嵌 devecocli `dist/cli.js` | 搜索 `Gl(i,!0)`、`function Gl(n,e)` |
| standardIndex 自 26.0.0.610 引入 | 同上 | 搜索 `Please upgrade DevEco Studio to version 26.0.0.610` |
| sendDidChange 透传 | 同上 | 搜索 `sendDidChange(e)` |
| 私有约定 version=文本长度 | 同上 | 搜索 `version:r.length`（checkFile/didOpen） |
| triggerByStandardLsp 置真 | `ace-server/out/standardIndex/index.js` | 搜索 `triggerByStandardLsp=!0`（唯一） |
| emitterForUt 三开关定义 | `ace-server/out/index.js` | 搜索 `emitterForUt=void 0` |
| didChange 直连 executeForClient | `ace-server/out/standardIndex/index.js` | 搜索 `onDidChangeTextDocument(y=>` 附近 `executeForClient` |
| checkContentDiff 长度校验+旁路 | 两个 index.js | 搜索 `static checkContentDiff` |
| 全量 didChange version=1（legacy） | 两个 index.js | 搜索 `static didChangeTextDocumentFull` |
| 空变更 version 分支 | 两个 index.js | 搜索 `static didChangeTextDocumentVersion` |
| "client length" 日志 / onForceOpenFile | 两个 index.js | 搜索 `onForceOpenFile` |
| 磁盘回退 version=1（worker 路径） | `ace-server/out/index.js` | 搜索 `TextDocument.create(j,K,1,H)`（偏移 ≈5,170,623） |
| didOpen version 分支 | `ace-server/out/index.js` | 搜索 `generateTextVersion(w,k)`（偏移 ≈5,189,223） |
| 主进程验证推送 | 两个 index.js | 搜索 `sendDiagnostics by main process` |
| 推送 version=2000 枚举 | 两个 index.js | 搜索 `ValidateVersionCode`（`Ets=2e3`） |
| 实测日志 | `.probe/probe2-log-26.txt` | — |

## 附录 B. 复核实验

```powershell
# 前提：已构建 target/release/arkts-lsp.exe；测试工程 D:/AI/workspace/testTool 存在
$env:DEVECO_CLI_STUDIO_PATH = 'D:\Huawei\DevEcoStudio\devecostudio-windows-26.0.0.851'
node D:\AI\workspace\arkts-lsp\.probe\probe2.mjs
```

判定标准：第 2 步（增量 didChange v2）与第 4 步（全量 didChange v3）之后
`publishDiagnostics` 必须出现 n=0 的新推送；日志中不得出现 `content diff,
server length` 或 `aceProject/onForceOpenFile`。
