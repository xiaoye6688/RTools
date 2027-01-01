# 开发本地插件

标准版可从「我的插件」的 **插件目录** 加载以下示例。精简版只加载 [WASM 文本插件](../crates/wasm/README.md)。以下示例用于本机开发，市场投稿仍按[市场规则](../marketplace/README.md)执行。

| 要做的事 | 复制这个文件夹 | 试一试 |
| --- | --- | --- |
| 自己设计 HTML、CSS 和 JS 界面 | [image-viewer](../crates/plugins/examples/local-tools/image-viewer/) | 查看 PNG、JPEG 或框选截图，按 ← / → 切换图片 |
| 在原生界面请求 HTTPS 服务 | [https-check](../crates/plugins/examples/local-tools/https-check/) | 运行后点「访问 example.com」才会联网，显示响应的字符数 |
| 用 Node.js 处理清单 | [node-lines](../crates/plugins/examples/local-tools/node-lines/) | 输入 `梨，桃，梨`，得到两行「梨」「桃」 |
| 用 TypeScript 统计词频 | [ts-words](../crates/plugins/examples/local-tools/ts-words/) | 输入 `Try try again`，看到 `try × 2` 和 `again × 1` |
| 编译并运行 Rust 源码 | [rust-bytes](../crates/plugins/examples/local-tools/rust-bytes/) | 显示完整输入 JSON 的字节数，包含字段名和编码后的内容 |
| 调用插件自带的命令行工具 | [ffmpeg-thumbnail](../crates/plugins/examples/local-tools/ffmpeg-thumbnail/) | 放入可信的 FFmpeg 后，给第一张选中图片生成 PNG 缩略图 |
| 直接传视频路径并使用缓存 | [ffmpeg-remux](../crates/plugins/examples/local-tools/ffmpeg-remux/) | 将 MP4 或 MOV 转封装为 MKV，保留原文件 |

**请先阅读源码和清单。** Node.js、TypeScript 和 Rust 插件在当前用户权限下运行，可以访问本机文件、联网和启动其他进程。即使清单没写文件或网络权限，程序也可能自行使用这些能力。每次授权前都要确认来源可信。

## 从图片预览开始

1. 打开「我的插件」→「插件目录」，将整个 `image-viewer` 文件夹复制进去。确认目录结构是 `plugins/image-viewer/plugin.json`。已有同名目录时先备份，不要覆盖。不要把外层的 `local-tools` 整体放进去。
2. 回到「我的插件」点「刷新」，打开「图片预览」。选择本地图片或点「附加框选截图」，核对后运行。截图由用户框选。网页展示本次收到的图片、像素尺寸和文件大小。
3. 想让图片预览出现在选区操作里，在插件运行页选择「加入超级面板」。在资源管理器或访达中选一张 PNG，Windows 按 `Alt + Shift + 空格`，macOS 按 `Option + Shift + 空格`。点「图片预览」，核对带入的文件再运行。
4. 需要快捷入口时，使用运行页标题栏的「固定到搜索首页」，或在示例窗口点击「申请固定到首页」。示例会关闭窗口，回到运行页后可选择「固定到搜索首页」或「暂不」。固定项只记录插件入口，不会保存图片。

**加入超级面板和固定到首页各自独立。** 多选时每个文件的扩展名都要匹配。PNG 和 JPG 可以一起选，混入 PDF 或目录时不会显示这个插件。唤起面板只匹配扩展名，插件代码不会自动执行。

## 清单

每个插件占用 `plugins` 下的一个直接子目录，以 UTF-8 编写 `plugin.json`。参考图片预览的最小清单。

```json
{
  "id": "image-viewer",
  "name": "图片预览",
  "type": "webview",
  "entry": "index.html",
  "permissions": ["files.read", "screenshot"],
  "fileTypes": ["png", "jpg", "jpeg"],
  "commands": ["看图"],
  "window": { "width": 840, "height": 620 }
}
```

- `id` 在本机保持唯一，允许英文字母、数字、点、短横线和下划线。最长 128 字节，禁止首尾的点和连续的点。入口使用插件目录内的相对路径，各段用 `/` 分隔，不能包含上级目录或链接。
- `type` 可选 `js`（默认）、`webview`、`node`、`typescript`、`rust`。网页入口可用 `main` 代替 `entry`，两者只写一个。`description` 可选。
- `commands` 为快捷搜索提供命令，最多 32 条，每条最多 80 个字符。不要写前后空白或控制字符。在快捷搜索输入命令、空格和参数后打开插件，运行页会预填完整内容，包括命令名。
- `files.read` 允许接收用户选中的文件快照。`fileTypes` 需同时声明 `files.read`，可配置最多 64 个扩展名，忽略大小写。加入超级面板仍由用户决定。
- `screenshot` 提供截图选项。选择并完成框选后，插件才能收到本次截图。
- `network` 配合 `origins` 指定最多 8 个 HTTPS 来源，如 `["https://example.com", "https://api.example.com:8443"]`。使用小写域名，不写默认端口、路径、末尾斜杠或通配符。
- `native` 仅供本机 Node.js、TypeScript 和 Rust 程序使用，必须显式声明。这三种程序的权限范围远大于宿主传入的快照。

## 获取当前语言

插件无需申请权限就能获得 RTools 当前显示的界面语言。用户选择跟随系统时，得到的是匹配语言包后的语言标签，例如 `zh-CN`，不会收到 `system`。插件不必自己检测操作系统。切换设置后，重新运行插件即可读取新语言。已打开的网页和同一次 JS 会话的后续操作沿用启动时的语言。

内置语言标签为 `zh-CN`、`zh-TW`、`en`、`ja`、`ko`、`fr`、`de`、`es`。用户也可能安装其他语言包。请为不认识的标签提供默认文案。

| 插件类型 | 接口 |
| --- | --- |
| 声明式 JS | 从 `@rtools/declarative-ui` 导入 `getLanguage` 后调用 `getLanguage()`，也可读取默认导出函数的 `language` 参数 |
| 导入的 uTools 文本脚本 | RTools 兼容层提供 `utools.getLanguage()`。脚本若也在其他宿主运行，可用 `utools.getLanguage?.() ?? "en"` |
| HTML、CSS、JS 窗口 | `window.rtools.getLanguage()` 或 `window.rtools.input.language` |
| Node.js、TypeScript | 标准输入 JSON 的 `language`，或 `process.env.RTOOLS_LANGUAGE` |
| Rust | `std::env::var("RTOOLS_LANGUAGE")`，标准输入 JSON 也有相同字段 |
| WASM | 可选导出 [`rtools_set_language`](../crates/wasm/README.md)，原文本输入格式不变 |

插件可以将翻译表放在自己的文件夹里。以下网页代码先匹配完整语言标签，再匹配语言，最后使用英语。

```js
// 页面启动时读取一次，宿主未提供语言接口时使用后备值。
const tag = window.rtools?.getLanguage?.() || "en";
const titles = { "zh-CN": "图片预览", "zh-TW": "圖片預覽", zh: "图片预览", en: "Preview", ja: "画像プレビュー" };
document.title = titles[tag] ?? titles[tag.split("-")[0]] ?? titles.en;
```

完整例子见[图片预览的八种语言](../crates/plugins/examples/local-tools/image-viewer/viewer.js)、[声明式 JS 的按钮文案](../crates/plugins/examples/local-tools/https-check/index.js)和 [Rust 标准库读取语言](../crates/plugins/examples/local-tools/rust-bytes/main.rs)。RTools 不会翻译插件返回的内容或用户选择的文件名。

## 读取输入

声明式 JS 通过默认导出函数的参数读取。网页通过 `window.rtools.input` 读取。本机程序从标准输入读取一行 UTF-8 JSON。例如，用户选择内容为 `Hi` 的文本文件时，可收到以下数据。

```json
{
  "query": "",
  "language": "zh-CN",
  "files": [
    { "name": "note.txt", "extension": "txt", "size": 2, "base64": "SGk=" }
  ],
  "screenshot": null
}
```

`files` 无文件时为空数组。`screenshot` 有值时与单个文件结构相同，内容为 PNG。`size` 是编码前的字节数，`base64` 不含媒体类型前缀。最多选择 64 个本地普通文件，文件和截图原始内容合计不超过 8 MiB。使用快照时宿主不提供选中文件的原始绝对路径或写回接口。扩展名只用于匹配，解析前仍需检查文件内容。

### 本机程序处理大文件

视频等大文件可以在清单中同时声明 `"permissions": ["native", "files.read", "files.path"]`，并按需设置 `"fileTypes": ["mp4", "mov"]`。确认页会明确提示交给插件原文件路径。此时 `files` 各项改用 `path` 提供完整路径，保留名称、扩展名和大小，省去 Base64 编码和 8 MiB 文件快照限制。截图仍受 8 MiB 限制。仅向可信本机程序授权，程序可以修改源文件。长视频转码可能超出下述单次执行时限。

## 自定义网页窗口

RTools 在运行网页插件时创建独立窗口。Windows 使用系统 WebView2，macOS 使用 WKWebView。关闭窗口会结束这次网页会话。新导入的 [uTools 离线网页](../crates/plugins/README.md#安装包和网页入口) 仅在正常关窗后保存本地数据快照，不向普通网页开放这一通道。`window.width` 和 `window.height` 控制初始大小，默认 880 × 620。

将 HTML、样式、脚本、字体和图片放在插件目录内，用相对路径引用。也可以把前端项目预先构建成静态文件，再复制构建产物。无需把开发服务器或 `node_modules` 放入目录。

- 使用 `window.rtools.requestPin()` 提交固定请求。网页可以调用 `window.rtools.close()` 关闭窗口，或让用户手动关闭。插件不能直接更改固定列表。
- 本地资源在运行前读取，单个文件上限 8 MiB，合计上限 32 MiB，最多 8 层子目录、1024 个目录条目。使用普通文件，避免隐藏文件、链接、设备名及不受支持的资源类型。资源类型见[加载器](../src/plugins/webview/assets.rs)。
- 页面可使用本地脚本、样式和图片，图片也支持 `data:` 与 `blob:`。不支持远端脚本、外部导航、下载、嵌入其他页面或开启新窗口。使用 `fetch` 时除获准访问目标 HTTPS 来源外，服务端也需要允许浏览器跨域请求。

## 声明式 JS 的网络和固定接口

原生列表、详情和表单用法见 [JS 插件指南](../crates/plugins/README.md)。联网时，在清单中配置 `"permissions": ["network"]` 和 `"origins": ["https://example.com"]`。从 `@rtools/declarative-ui` 导入以下接口。

| 代码 | 效果 |
| --- | --- |
| `await http.get(url)` | 读取 HTTPS 成功响应的 UTF-8 文本 |
| `await http.post(url, json)` | 发送 JSON 对象，返回 UTF-8 文本。若响应是 JSON，自行调用 `JSON.parse` |
| `requestPin()` | 向宿主申请固定，由用户选择是否接受 |

请求不会跟随重定向，非成功状态、超时和非法编码会抛出错误。每次运行最多 4 个不同请求，每个请求超时 5 秒。POST 正文和单个响应各不超过 64 KiB。同一会话内的相同请求会复用响应或失败结果，重新运行可以发起新请求。对会修改远端数据的操作，请在发送前让用户核对，并自行处理重试和重复提交。

## 本机程序

让系统能找到所需工具。RTools 不会自动安装 Node.js、Rust 或项目依赖。运行目录为插件目录，标准输出作为 UTF-8 纯文本显示，上限 1 MiB，运行限时 15 秒。不要向输出或日志写入敏感内容。

| 类型 | 入口 | 环境 |
| --- | --- | --- |
| `node` | `.js`、`.mjs`、`.cjs` | 本机 `node`，示例使用 ES 模块 |
| `typescript` | `.ts`、`.mts`、`.cts` | Node.js 22.18+、23.6+ 或 24 及以上。只使用可直接擦除的类型标注，不执行类型检查 |
| `rust` | `.rs` | 本机 `rustc` 1.85+ 和链接器，以 Rust 2024 版编译临时可执行文件，编译限时 45 秒。入口为单文件，不运行 Cargo |

本机程序拥有当前用户权限，运行时限和输出上限只用于约束资源使用。需要自行处理不可信的输入，不要把输入拼入命令行或当作代码执行。

### 使用独立工具、数据和缓存目录

手动安装的本机程序额外收到一个 `paths` 对象，包含当前插件下三个目录的绝对路径。宿主按需创建这些目录，运行页可以分别打开工具、数据和缓存目录。替换或移除插件文件夹前，先备份需要保留的文件。

| 输入字段 | 插件内目录 | 用途 |
| --- | --- | --- |
| `paths.tools` | `.rtools/tools/` | 当前插件使用的可执行工具，如 FFmpeg |
| `paths.data` | `.rtools/data/` | 跨次运行保留的文件，如生成的缩略图 |
| `paths.cache` | `.rtools/cache/` | 可重新生成的缓存，清理由插件自行安排 |

以 [FFmpeg 缩略图](../crates/plugins/examples/local-tools/ffmpeg-thumbnail/index.mjs) 为例。

1. 安装这个示例并打开运行页，通过工具目录入口打开 `.rtools/tools/`。示例不包含 FFmpeg，也不发起下载。
2. 把已核验来源且适配本机的 FFmpeg 放入该目录。Windows 文件名为 `ffmpeg.exe`，macOS 文件名为 `ffmpeg`，需要具备执行权限。优先选用自带所需编解码器的独立版本。
3. 选择 PNG 或 JPEG，确认运行。示例通过管道把第一张图片交给 FFmpeg，等比缩放到 320 × 320 像素内。成功后点击「打开数据目录」查看 `.rtools/data/` 中带时间戳的 PNG 文件，原文件和已有缩略图保持不变。

另一个示例 [视频转封装](../crates/plugins/examples/local-tools/ffmpeg-remux/index.mjs) 有自己的工具目录，请单独放入 FFmpeg。选择一段较短的 MP4 或 MOV 后，确认授权原文件路径。示例只处理第一个文件，直接复制首条视频和首条音频（如有），不重新编码。它先在缓存目录生成 MKV，成功后将成品移到数据目录中的新文件夹。FFmpeg 运行超过 12 秒、编码不兼容或磁盘空间不足时可能留下缓存，可从运行页打开目录检查。

### 声明可选下载

开发者可以在本机程序清单中添加 `tools` 数组，供用户逐项确认下载。填写实际发布文件的信息，不能用占位校验值。每项包含以下字段。

| 字段 | 写法 |
| --- | --- |
| `name` | 放入工具目录后的文件名，如 `ffmpeg.exe`。不超过 128 字节，使用英文字母、数字、下划线、连字符、加号及名称中间的点，避开 Windows 保留名 |
| `url` | 指向指定版本、指定架构文件的 HTTPS 直链，不能包含用户名、密码或片段，不跟随重定向 |
| `sha256` | 下载文件的完整 SHA-256，64 位十六进制。若下载 ZIP，填写整个 ZIP 的摘要 |
| `member` | 可选。使用 ZIP 时指明压缩包内单个普通文件的相对路径，如 `release/bin/ffmpeg.exe`。使用 `/` 分隔，不超过 512 字节。直接下载单文件时省略 |
| `platform` | 可选。按平台填写 `windows` 或 `macos` |

核对来源和校验值后再确认下载。下载限时 5 分钟，下载文件和解压出的工具各不超过 512 MiB。RTools 校验后将指定文件放入该插件的工具目录，保留同名的已有文件，不在安装时执行下载内容。发布插件时请检查所用工具的授权和分发要求。

## 排查问题

- **刷新后找不到插件**　检查 `plugin.json` 是否直接位于插件子目录内，入口文件是否存在，文件后缀、大小写和 `type` 是否匹配。清单里不能有注释或多余逗号。
- **提示 ID 冲突**　检查本地开发副本与已安装的版本。给开发副本分配独立的 `id`，刷新后重新打开。不要直接改动市场安装的文件。
- **面板没有显示图片插件**　核对是否已加入超级面板，并确认所选项目全部符合 `fileTypes`。也可参考[超级面板的选区说明](super-panel.md)。
- **网页能打开，联网却失败**　分别检查来源授权、页面的内容安全策略和目标服务的跨域设置。不要把密钥直接写入网页或清单。
