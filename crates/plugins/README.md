# RTools JavaScript 插件指南

RTools 标准版使用 Boa 在独立子进程中运行声明式 JS 插件和兼容的 uTools 文本脚本。Windows 和 macOS 还可以使用系统 WebView 打开 uTools 的离线网页。精简版只支持 [WASM 文本插件](../wasm/README.md)。

| 你手上的文件 | 从哪里开始 |
| --- | --- |
| `plugin.json` 有 `features` 和 `preload` 或本地 `main` | 在「我的插件」选择「导入 uTools 插件」 |
| `plugin.json` 有 `id`、`name` 和 `entry` | 在「我的插件」打开「插件目录」，放入整个 RTools 插件文件夹后刷新 |
| 未加密的 `.upx` 或 `.zip` | 直接选择文件。包中只能包含一个插件，允许多层封装，路径最多 10 层。ZIP 可带 Finder 配套元数据 |

**只运行来源可信、用途明确的插件。** 建议先用本仓库的示例，或核对作者提供的清单和脚本。预检可发现部分不支持的依赖，无法保证脚本安全或所有功能都能运行。独立进程有资源限制，未提供完整的系统沙箱或作者签名验证。

## 导入 uTools 插件

标准版可直接进入「我的插件 → 导入指南 → 预览示例」，从第 3 步开始试用「文本小助手」，无需下载示例文件。

1. 准备好插件文件夹。可以直接使用仓库里的[文本小助手](examples/utools-text/)，其中有 [plugin.json](examples/utools-text/plugin.json) 和 [preload.js](examples/utools-text/preload.js)。
2. 在「我的插件」或「插件市场」点击「导入 uTools 插件」，选择 `plugin.json`、`.upx` 或 `.zip`。也可将文件或整个插件文件夹拖到这两个页面。导入本地文件无需联网。
3. 在「清单预览」核对名称、标识、功能和运行方式，点击「确认导入」。文本插件只安装清单、入口脚本及静态引用的模块，网页插件安装转换后的清单与静态资源。两者都使用预览时的快照，后续修改源目录不会影响安装副本。
4. 在「我的插件」打开「文本小助手」。输入下表中的内容，点击「运行」或按回车。也可以在快捷搜索中输入命令、空格和文本，选择插件后到运行页确认输入，再执行。

| 运行页输入 | 可以看到或操作的内容 |
| --- | --- |
| `convert Hello 世界` | 首项是 `HELLO 世界`。选中第二项可预览 `hello 世界`，再点「复制结果」写入剪贴板 |
| `文本转换 foo BAR` | 在列表末尾点击「编辑」，修改搜索词后点「应用」，列表会按新值刷新 |
| `length 😸ab` | 显示「字符数 3」。示例按 Unicode 码点计数 |
| `你好，世界` | 先选「统计长度」，再看到「字符数 5」 |

导入使用插件名称和适用于本机的功能 `code` 集合生成本地标识。再次导入同一标识或遇到同名目录时会保留已有文件。可通过「插件目录」核对安装副本，备份后再手动调整。本地导入不关联插件市场的版本和更新。

### 指令如何传给脚本

文本插件的 `preload` 必须是目录内的相对 `.js` 路径，不能同时写 `entry`。每项 `features` 需有唯一的 `code`。按清单和功能的 `platform` 过滤后，至少保留一项可用功能。`cmds` 可包含文本命令、划词 `over` 或正则 `regex`，不识别文件、图片或窗口指令。

纯规则功能以 `label` 作为手动入口。例如，输入「自动加空格 中文ABC」，选中插件后运行，也可在运行页直接输入「中文ABC」。独立脚本的规则在用户确认运行后才在限时工作进程里匹配，不会全局读取选区或在快捷搜索时执行第三方正则。

运行页从输入开头匹配完整指令，忽略大小写，优先匹配最长的指令。指令和正文之间要有空白。未命中时，单功能插件直接收到输入，多功能插件先显示功能列表。空输入或只输入命令时，`action.payload` 使用命令名。列表的 `searchWord` 则可以为空。

如果指令与内置网页搜索前缀重名，例如 `gh hello`，快捷搜索会同时列出网页搜索和本地插件。网页搜索排在前面，要在本机处理文本请先选中插件。

例如运行 `convert Hello 世界` 时，示例的 `transform` 功能收到以下参数。

```js
// RTools 构造的文本事件。payload 已去掉命令前缀。
const action = { code: "transform", type: "text", payload: "Hello 世界", from: "main" };
```

### 支持的 uTools 接口

可以在脚本顶层注册 `utools.onPluginEnter(callback)`，也可以在 `window.exports[code]` 中定义模板。两者同时存在时，先调用进入事件，再执行对应模板。支持同步回调和能在当前任务内完成的 Promise。

| 接口 | 在 RTools 中的行为 |
| --- | --- |
| `utools.onPluginReady(callback)` | 初始化后触发，先于进入事件。操作重放会重建上下文 |
| `utools.onPluginEnter(callback)` | 调用 `callback(action)`，可按 `action.code` 分发功能 |
| `mode: "none"` | 调用 `args.enter(action)`，可返回文本或调用通知接口 |
| `mode: "list"` | `args.enter(action, setList)` 提供初始列表。至少实现 `enter`、`search` 中的一项 |
| `args.search(action, searchWord, setList)` | 有输入正文时搜索。只有搜索回调时也接受空词。用户编辑并应用后再次调用，`args.placeholder` 用作编辑行标题 |
| `args.select(action, itemData, setList)` | 点击结果后收到原列表项，包括自定义字段。可用 `setList` 更新结果 |
| `setList(items)` | 传入数组，用 `title` 和 `description` 展示每一行，忽略外部图标 |
| `utools.showNotification(message)` | 在运行页显示文本，不发送系统通知 |
| `utools.copyText(value)` | 生成待复制文本，仍需用户确认 |
| `utools.dbStorage` | 提供同步的 `getItem`、`setItem`、`removeItem` 和 `clear`。不存在的键返回 `null`，值按 JSON 复制 |
| `utools.db` 和 `utools.db.promises` | 支持 get、put、remove、allDocs 和 bulkDocs。与 dbStorage 共享 128 KiB 快照和 256 项上限，无附件或云同步 |
| `setSubInput`、`setSubInputValue`、`removeSubInput` | 通过运行页的可编辑行处理子输入，不控制其他窗口的焦点 |
| `isMacOs`、`isWindows`、`isLinux` | 查询工作进程的平台 |
| `utools.hideMainWindow()`、`utools.outPlugin()` | 返回 `false`，保留当前窗口供用户核对结果 |

### 多文件文本插件

- `preload` 可用固定名称的 `require('./calc')` 访问包内 JS、CJS 和 JSON 文件。可省略后缀，支持目录的 `package.json` 中的 `main`、`index` 和根目录下的 `node_modules`。只安装入口可达的文件，合计最多 64 个、2 MiB。重新加载时重复校验，拒绝越界路径、链接和动态模块名。
- 入口按经典脚本加载。依赖模块使用严格模式，支持 `module.exports`、缓存和循环引用。兼容部分 `path`、`querystring`、`Buffer`、UTF-8 编解码及零延时回调。缺少 lodash 时只提供数组的 `compact`、`uniq` 和 `shuffle`。Electron 的 `clipboard.writeText` 只生成复制建议。
- 不提供完整的 Node.js、Electron、系统文件读写、模拟按键、子进程、网络或原生扩展。使用这些能力的功能仍可能无法导入或运行。

可对照 uTools 的[清单说明](https://www.u-tools.cn/docs/development/plugin-json.html)、[事件文档](https://www.u-tools.cn/docs/api-reference/events.html)和[模板文档](https://www.u-tools.cn/docs/developer/information/window-exports.html)检查源码。上表列出了 RTools 实际实现的范围。

### 安装包和网页入口

- 导入器接受未加密 ZIP、标准 ASAR 和 gzip 压缩的 ASAR，限制为 32 MiB、1024 个条目。遇到校验不一致、路径冲突、链接、加密包或多个清单会拒绝安装。可改用可信作者提供的原始目录。
- 有 `main` 的插件请选已构建的 HTML 目录，连同本地脚本、样式和图片一起导入。独立的可选 `preload` 在页面内运行。导入时不会执行这些脚本，也不会继承清单申请的系统和网络权限。
- 网页兼容层支持 `onPluginReady`、`onPluginEnter`、`onPluginOut`、语言和平台查询。通过命令或标签传入文本，无自动取词、Node.js、网络或直接复制权限。新导入的离线页面可用 `db` 和 `dbStorage`。正常关闭时最多保存 128 KiB 到各自的安装目录。强制退出可能丢失本次修改，同时打开多个窗口如有冲突会保留先保存的数据。网页的 `copyText` 返回 `false`。依赖外部服务、缺少构建产物或需要更多接口的页面可能无法使用。

## 开发本地扩展

标准版支持[本地插件开发](../../docs/local-plugins.md)。声明式 JS 可按次申请 HTTPS、文件和截图，或申请固定。HTML/CSS/JS、Node.js、TypeScript 和 Rust 使用独立的入口类型。仅手动安装的本地插件可使用这些扩展能力，uTools 适配和市场插件仍沿用原权限。

从 `@rtools/declarative-ui` 导入 `getLanguage` 并调用 `getLanguage()`，即可读取本次运行使用的 RTools 界面语言。默认导出函数也会收到 `language` 参数。无需声明额外权限。参见[获取当前语言](../../docs/local-plugins.md#获取当前语言)。

## 编写 RTools 声明式插件

在「我的插件」底部打开「插件目录」，新建 `my-counter` 文件夹。在其中创建 `plugin.json` 和 `index.js`。以下示例用一个列表项展示输入的码点数。

**plugin.json**

```json
{
  "id": "my-counter",
  "name": "我的计数器",
  "description": "统计输入文本的 Unicode 码点数",
  "entry": "index.js",
  "permissions": []
}
```

**index.js**

```js
import { List } from "@rtools/declarative-ui";

export default function Counter({ query }) {
    // Array.from 按码点遍历，😸 计为一个码点。
    return List({ navigationTitle: "我的计数器" }, [
        List.Item({ title: "字符数", subtitle: String(Array.from(query).length) })
    ]);
}
```

返回「我的插件」点击「刷新」，打开「我的计数器」，输入 `Hello 世界` 并运行，应显示 `8`。更多可运行示例见[字数统计](../../marketplace/plugins/text-stats/)和[标签去重](../../marketplace/plugins/tag-dedupe/)。向市场投稿另见[开发者指南](../../marketplace/README.md)。

- `id` 使用英文字母、数字、下划线、连字符或点，最长 128 字节。不要以点开头或结尾，不要包含连续的点。入口路径各段也遵循此规则，使用 `/` 分隔，不支持链接、绝对路径或上级目录。不要声明 `targets` 或原生组件。
- 入口默认导出函数，接收 `{ query, searchText, arguments }`。前两者均为本次输入，`arguments` 为空对象。可以导入入口目录及其子目录中的本地 JS 模块。
- 从 `@rtools/declarative-ui` 导入 `List`、`Detail`、`Form`、`ActionPanel` 和 `Action` 等组件。点击列表项执行首个动作，可从「更多操作」选择其余动作。支持文本、表单编辑、选项、导航和部分状态钩子，无法渲染任意网页、完整 React 视图或外部图片。
- 需要复制文本时在 `permissions` 中声明 `"clipboard"`，并在动作面板中使用 `Action.CopyToClipboard`。需要保存数据时，在用户动作中调用异步的 `LocalStorage.setItem` 等接口。可参考[表单与存储测试](tests/worker.rs)。

## 运行、复制与存储的边界

- **运行时机**　发现插件、预览、导入和打开运行页均不执行脚本。用户点击运行或按回车后，宿主才会把输入交给插件。每次操作在新进程中重放本次交互，时钟固定在首次运行时，不适合后台常驻、实时轮询或持续计时。
- **复制**　uTools 脚本首次运行就调用 `copyText` 时，先点「准备复制」查看输出。选择列表项时生成的文本可直接预览。两种插件都必须由用户点「复制结果」才会写入剪贴板。插件无法读取剪贴板或直接粘贴。
- **保存**　首次运行的写入不会自动落盘。uTools 插件如有待保存的更改，会出现「保存插件数据」操作。后续点击或应用编辑时，插件在该次操作中发起的写入也可保存。宿主检查数据大小和已有版本，若数据已被另一操作更新，请重新运行。
- **数据位置**　宿主将数据以明文 JSON 保存到应用数据目录下的 `plugin-data`，按规范化安装路径和插件标识隔离。更换安装路径或标识会使用另一份数据。不会导入 uTools 的原有数据库，请勿存入密码、令牌等敏感信息。
- **系统能力**　默认不提供网络、任意文件读写、截图或进程访问。手动安装的声明式 JS 可声明 HTTPS 来源和受限输入，授权后接收文件与框选截图的副本。授权与运行规则见[本地扩展说明](../../docs/local-plugins.md)。

## 限额与验证

| 项目 | 上限 |
| --- | --- |
| 清单、脚本总量 | 128 KiB、2 MiB |
| RTools 入口目录 | 64 个脚本、512 个目录条目、5 层子目录 |
| uTools 文本功能 | 160 个功能，每个功能 32 条不同指令，每条指令 80 个字符 |
| 查询、单个编辑字段 | 96 KiB、32 KiB |
| 每个插件的存储 | 128 KiB、256 个键，每个键 256 字节 |
| 交互 | 保留最近 12 个界面状态，每次运行最多 16 步，每页最多 160 行 |
| 返回数据 | 视图 JSON 768 KiB，进程响应 1 MiB |
| 运行时间 | 子进程 CPU 时间 6 秒，主进程等待 8 秒 |
| Windows 子进程 | Job Object 限 384 MiB、单一进程 |

在仓库根目录运行以下命令。[uTools 集成测试](tests/worker/utools.rs)使用仓库内的示例和临时存储，验证导入、指令分发、列表编辑、手动复制建议和数据持久化，不接触个人插件目录。

```sh
# 执行清单、导入和独立工作进程的测试
cargo test --locked -p rtools-plugins

# 可选。在 RTOOLS_UTOOLS_SAMPLES 中指定仅含样本的绝对目录，逐个检查导入和拒绝原因
# 每项分别使用临时目录，检查取消、重复安装、重新发现和搜索入口，不执行第三方代码
cargo test --locked -p rtools check_external_utools_imports -- --ignored --nocapture
```
