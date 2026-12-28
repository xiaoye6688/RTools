# RTools 的 ZTools V2 声明式插件兼容层

主程序和插件进程均由 Rust 编译。只有用户运行旧插件时，独立子进程才会通过 Boa 解释插件的 JavaScript 和内嵌的 `src/compat.mjs` 适配代码。无需安装 Node.js、Electron 或浏览器。原生工具和 WASM 插件走各自的执行路径。

## 使用方法

1. 将**可信**插件放到应用数据目录下的 `plugins` 子目录，例如 `plugins/calculator/plugin.json` 与 `plugins/calculator/dist/index.js`。
2. 在插件中心刷新并选择插件。发现过程只读取清单与文件元数据。输入查询，点击运行或按回车后才会执行脚本。
3. 点击结果执行首个动作，其他项目动作收在「更多操作」。表单可以逐项编辑文本、切换选项、提交和返回。复制文本或二维码需要在主界面手动确认。

宿主在 GUI、单实例锁和系统钩子初始化前调用 `run_worker_if_requested()`。`render` 是阻塞操作，应在后台任务中运行。首次传入 `None`，后续在同一目录和原始查询下回传 `Row.action`。对 `editable` 行，先用 `with_input` 将新值写入操作令牌。令牌仅在当前进程有效。

## 兼容范围和限制

- `plugin.json` 的 `entry` 指向相对的 `.js` 路径，默认导出声明式组件。支持入口目录下的 ES 模块、`@ztools/declarative-ui`、部分 React 风格元素构造、状态与副作用、导航、列表、详情、表单和动作面板。`targets` 如存在，须包含当前平台与架构适用的 `electron` 目标，用于匹配原始包格式。
- 主界面显示文字、交互行、表单和二维码。图标、Markdown、快捷键、自定义视图及完整 React 生命周期不保证与原版一致。只识别原版二维码插件的黑白方格格式，在 Rust 子进程中重新生成灰度 PNG。不会加载网页、外部图片或任意 SVG。
- 仅声明 `clipboard` 的插件可提出复制建议。脚本不能读取剪贴板、直接粘贴、联网、访问任意文件、调用系统对话框、截图或启动其他进程。额外权限声明不会开放这些能力。依赖这些功能的按钮可能显示兼容性提示或无法使用。不加载 Node 模块、原生组件和 Electron API。
- 每次交互在新的子进程重放当前操作序列。宿主保留最近 12 个界面状态，每条序列最多 16 步。为保持显示与复制一致，会话时钟固定在首次运行时，刷新时间需要重新运行。不支持后台常驻、持续计时和实时轮询。
- `LocalStorage` 由宿主在 `plugin-data` 下管理，按规范化安装目录和插件 ID 的摘要隔离。同目录同 ID 更新可读回原数据，更换目录会使用新的存储。仅用户动作触发的写入可以提交。宿主校验容量和数据版本，再原子替换。数据为本地明文 JSON，请勿存放敏感凭据。
- 独立进程和资源限制有助于隔离故障。这里没有完整的系统安全沙箱或代码签名校验，请只安装和运行自己信任的插件。

## 限额

| 项目 | 上限 |
| --- | --- |
| 清单 | 128 KiB |
| 入口目录 | 合计 2 MiB、64 个脚本、512 个目录条目、5 层子目录 |
| 查询与单个编辑字段 | 96 KiB 与 32 KiB |
| 每个插件的持久存储 | 128 KiB，256 个键，每个键 256 字节 |
| 返回数据 | 160 行、进程响应 1 MiB，PNG 最多 128 KiB、每边 1024 像素 |
| 运行时间 | 子进程 CPU 时间 6 秒，主进程等待 8 秒 |
| Windows 子进程 | Job Object 限 384 MiB 和单一进程。Unix 仅设置 CPU 时间限制 |

## 验证

在工作区根目录运行。常规测试只使用本地测试夹具。两个示例需要显式传入可信的插件目录，每次均使用独立的临时存储。

```powershell
# 权限、交互、存储及异常处理
cargo test -p rtools-plugins -j 2
cargo clippy -p rtools-plugins --all-targets --no-deps -j 2 -- -D warnings

# 对可信目录中九个原版插件执行带断言的端到端回归
cargo run -p rtools-plugins --example verify_bundled -j 2 -- G:\ZTools\frontend\public\bundled-plugins

# 查看单个插件的逐步输出。0 表示首行，0=abc 表示编辑首行字段
cargo run -p rtools-plugins --example check_plugins -j 2 -- G:\ZTools\frontend\public\bundled-plugins file-compare '' 0 '0=abc' '1=abcd' 2
```

在 Windows 上使用原仓库的九个插件目录实测，以下断言全部通过。验证覆盖插件进程、界面数据和动作，未实际改写系统剪贴板，未在 Mac 上运行。

| 原版插件 | 已验证的操作 |
| --- | --- |
| calculator | 输入 `1+2`，选中结果后返回复制文本 `3` |
| timestamp | 识别并返回秒级时间戳 `1700000000` |
| color-picker | 输入 `#00ff00`，得到 `#00FF00` |
| crypto-tool | 输入 `ZTools`，选择 Base64 编码，得到 `WlRvb2xz` |
| json-format | 打开格式化详情，返回两空格缩进的 JSON |
| qr-code | 输入 `ZTools`，得到 232 × 232 PNG 和手动复制许可 |
| file-compare | 打开表单，填写两段不同文本，取得包含二者的差异报告 |
| memo | 新建便签，输入多行正文，保存后重新打开读回标题 |
| todo | 快速新增待办，重新打开读回唯一记录 |
