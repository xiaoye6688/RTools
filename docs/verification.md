# 构建与验证

[返回首页](../README.md) · [项目架构](architecture.md) · [开发约定](../AGENTS.md) · [构建与发布](../packaging/README.md)

以下命令均在仓库根目录执行。需要支持 Rust 2024 的稳定工具链、Git 和 Python 3.11 或更高版本。Windows 可将 `python3` 替换为 `py -3`。

- Windows 需要 MSVC 构建工具和 Windows SDK。[生成安装包](../packaging/windows/README.md)还需要 PowerShell 7 和 NSIS 3。
- macOS 需要 Xcode Command Line Tools。架构选择和 DMG 校验见[本地打包](../packaging/README.md#本地打包)。

## 选择构建版本

标准版包含插件市场和 JavaScript 运行时。精简版保留原生工具和 WASM 文本插件。两种版本共用 `Cargo.lock`，默认也共用用户目录、设置和单实例锁。

```sh
# 选择其中一条，生成对应的发布构建。
cargo build --locked --release -p rtools
cargo build --locked --release -p rtools --no-default-features
```

将 `build` 换成 `run` 会启动日常实例。切换版本前先从托盘或菜单栏退出当前实例。只想检查界面时可直接[运行隔离测试](#运行隔离测试)。

## 提交前检查

```sh
# 文件长度、依赖方向、打包和发布规则
python3 -B packaging/check_layout.py
python3 -B -m unittest discover -s packaging -p 'test_*.py'

# 格式和两种构建配置下的静态检查
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::too_many_lines
cargo clippy --locked -p rtools --all-targets --no-default-features -- -D warnings -D clippy::too_many_lines

# 工作区及精简版主程序
cargo test --locked --workspace
cargo test --locked -p rtools --no-default-features
```

## 检查重复布局的内存增长

工作区测试和精简版测试都会运行[离屏内存回归测试](../src/launcher/smoke/offscreen/idle.rs)。单独查看各阶段的数据可执行以下命令。

```sh
cargo test --locked -p rtools idle_layout_memory_stays_bounded -- --nocapture
```

测试使用独立子进程和模拟应用。隐藏搜索窗、工作台、重新唤起搜索窗各预热 5 次，再连续处理 100 次定时消息并执行布局，模拟窗口没有收到绘制事件的情况。Windows 统计私有提交量，其他平台统计驻留内存。每个阶段的新增量须小于 16 MiB。耗时只用于同机对照，未计入真实窗口绘制和等待定时器的时间。

## 运行隔离测试

```sh
# 按默认流程检查界面并保留截图
cargo run --locked -p rtools -- --smoke-test

# 仅检查搜索或截图交互，每条命令单独生成一组结果
cargo run --locked -p rtools -- --smoke-test --smoke-search
cargo run --locked -p rtools -- --smoke-test --smoke-capture
```

默认在内存中按 125% 缩放渲染。自检会等待当前页面的后台任务完成，再保存应用界面。它不打开系统窗口，不抢焦点，不注册系统快捷键，也不截取桌面。日常实例可以继续运行。首次构建可能稍慢。

每次运行会创建 `target/rtools-smoke/<时间戳-进程号>/`，终端会打印索引路径。

- 打开 `index.html`，按页面或文件名筛选，点击放大，用左右键切换。每生成一张 PNG 就更新索引，中途失败也可查看已有画面。
- 完成后查看 `smoke.txt`。若需指定输出目录，将 `RTOOLS_DATA_DIR` 设为可写空目录的绝对路径。目录不符合要求时自检会停止。
- 默认流程可能枚举本机已安装的应用。请先检查截图内容，避免将本机信息上传到公共仓库。

### 检查默认截图

| 截图 | 验证重点 |
| --- | --- |
| `tools*.png`、`workspace*.png` | 深浅色下的工具图标和工作台布局 |
| `screenshot.png`、`qr-read.png`、`qr-back.png` | 识别合成二维码、返回原图，切换工具后释放图片 |
| `clipboard*.png` | 用合成记录检查主题、收藏筛选和图片预览，不读取真实剪贴板 |
| `monitor*.png` | 模拟进程列表的滚动、筛选、右键菜单和确认框，不结束真实进程 |
| `about.png` | 打开关于窗口，验证项目链接和构建信息的布局，不启动浏览器 |
| `super-update.png`、`super-confirm.png` | 检查独立下载与原文件更新按钮和路径确认，使用模拟版本，不下载或执行外部程序 |
| `settings-import.png` | 用合成配置检查文件名、变化项与确认按钮，不启动系统对话框 |
| `storage.png` | 从设置进入存储页，展示模拟路径、用量和缺失目录，随后返回设置，不打开文件管理器 |
| `webdav.png`、`webdav-preview.png` | 用虚构账号检查同步表单和覆盖前预览，不读取本机连接，也不访问云端 |
| `startup-*.png`、`hotkey-*.png` | 模拟启动项与按键冲突，不改动系统配置 |
| `update-*.png` | 模拟限流、下载与提醒状态，不访问 GitHub 或打开安装包 |

完整顺序见[默认页面清单](../src/launcher/smoke/pages.rs)。在当前终端设置 `RTOOLS_SMOKE_QUERY` 可额外检查本机应用名称并保存 `app-search.png`。例如在 PowerShell 执行 `$env:RTOOLS_SMOKE_QUERY = 'we'` 后运行默认测试。

### 专项参数

在 `--smoke-test` 后追加以下参数，建议每次只指定一项。

| 参数 | 验证范围 |
| --- | --- |
| `--smoke-search` | 用模拟应用检查搜索结果、翻页、主题和右键菜单 |
| `--smoke-capture` | 在合成画面上框选、移动、缩放、裁切和识别，不写剪贴板或打开保存对话框 |
| `--smoke-themes` | 检查四套主题、明暗切换、背景图片、模糊和偏好保存 |
| `--smoke-language` | 切换八种界面语言，检查名称和偏好，截图后恢复跟随系统 |
| `--smoke-panel` | 用固定样本检查选区、翻译、文件操作和面板位置，不读取实际选区或密钥，不调用翻译服务 |
| `--smoke-ocr` | 使用本机中文识别模型检查合成图片，追加 `ocr-result.png` 和 `image-reuse.png` |
| `--smoke-market` | 标准版离线加载随附目录、安装样例并打开卸载确认页，不执行插件 |
| `--smoke-utools` | 标准版导入随附的 uTools 文本样例，从快捷搜索打开并执行 |

可将 `RTOOLS_SMOKE_LANGUAGE` 设为 `zh-CN`、`en` 或其他已支持的语言代码，生成对应语言的主题、超级面板、剪贴板、设置及插件导入预览。

## 需要前台窗口的测试

**以下操作会显示窗口，可能切换焦点。** 仅在需要验证真实窗口、系统缩放、任务栏或系统合成的窗口透明度时，给 `--smoke-test` 追加 `--smoke-visible`。离屏截图无法反映操作系统合成后的透明度。

```sh
# 手动检查焦点、输入和固定项拖动
cargo build --locked -p rtools
cargo run --locked -p rtools --example isolated

# 另开一个终端运行空白窗口，检查失焦和外部点击
cargo run --locked -p rtools --example focus_target

# 标准版单独检查系统 WebView、网页资源、固定请求与本地存储
cargo run --locked -p rtools -- --smoke-webview
```

Windows 另有两项需要前台配合的原生测试。

- `cargo test --locked -p rtools-desktop native_edit_selection -- --ignored` 会短暂显示输入框。保持测试窗口在前台，另一进程会核对选中文字、空光标和密码框。
- `cargo test --locked -p rtools-desktop native_panel_outside_click -- --ignored` 需在未设置 `RTOOLS_NO_HOTKEYS` 的终端运行。依次点击测试窗内的方框和右侧空白处，确认仅第二次点击发出关闭通知，原窗口仍能收到点击。
