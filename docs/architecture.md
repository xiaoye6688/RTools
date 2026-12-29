# RTools 架构与代码导航

RTools 在一个 Cargo 工作区中维护桌面程序和 13 个功能库。先看[开发约定](../AGENTS.md)了解文件、函数和依赖限制。这里只说明职责与修改路径。

## 桌面程序

```text
src/
├── main.rs                   进程入口与插件运行时选择
├── app_update.rs + …         查询 GitHub 正式版、比较版本、核对下载地址与缓存结果
├── launcher.rs               Launcher 状态、页面和跨窗口消息
├── launcher/
│   ├── startup.rs            初始化、订阅、应用扫描和图标线程
│   ├── updates.rs + updates/ 应用更新检查调度、提醒偏好、下载与打开文件
│   ├── hub.rs                主窗口与快捷窗的协调、工作台
│   ├── navigation.rs         显示、隐藏、刷新和启动目标
│   ├── actions.rs            消息分发、焦点、键盘和设置
│   ├── actions/              搜索、固定项、工具消息处理
│   ├── super_panel.rs + …    选区会话、工具分发、划词翻译和服务配置
│   ├── library.rs            首页分组、搜索结果和导航索引
│   ├── links.rs              用户输入的网址、搜索和本地路径
│   ├── views.rs + views/     搜索栏、结果网格、设置和页脚
│   ├── context_menu.rs       右键菜单与动作
│   ├── pin_editor.rs         固定项草稿、重排、确认与取消
│   ├── pointer.rs            指针事件与拖放
│   └── smoke.rs + smoke/     隔离窗口自检
├── plugins.rs + plugins/     标准版插件中心、市场和运行界面
├── native_plugins.rs + …     精简版离线 WASM 插件
├── toolkit.rs + toolkit/     通用输入、计算、输出和保存
├── productivity.rs + …       日历与计时器
├── organizer.rs + …          便签与待办
├── snippets.rs + …           常用文本与表情
├── archives.rs + …           ZIP 任务、解压回滚和交互
├── monitor.rs + monitor/     按需采样和进程列表
├── history.rs / pictures.rs  剪贴板历史、图片与 OCR 面板
└── style.rs / task.rs        共用样式和阻塞任务适配
```

上表中的 `…` 代表同名子目录。入口文件定义对外可见的状态、消息和操作。拆出去的视图、任务和测试仍归各自的功能模块管理。

## 功能库

| 目录 | 职责 |
| --- | --- |
| [builtin](../crates/builtin/src/lib.rs) | 内置工具的稳定 ID、名称、关键词和图标 |
| [tools](../crates/tools/src/lib.rs) | 计算器、转换、比较、二维码等具体算法 |
| [catalog](../crates/catalog/src/lib.rs) | 程序发现、系统工具、本地化名称、图标、打开和定位 |
| [search](../crates/search/src/lib.rs) | 查询匹配、拼音与文件索引 |
| [store](../crates/store/src/lib.rs) | 配置、历史、固定项、旧数据导入和恢复 |
| [desktop](../crates/desktop/src/lib.rs) | 单实例、托盘、热键、鼠标手势、系统窗口和前台选区 |
| [utilities](../crates/utilities/src/lib.rs) | 截图、取色、系统信息、自启和系统凭据 |
| [translate](../crates/translate/src/lib.rs) | 地址校验、语种推断、普通和 AI 翻译协议、模型列表获取与分页、HTTP 请求和响应解析 |
| [clipboard](../crates/clipboard/src/lib.rs) | 剪贴板数据、格式转换与历史管理 |
| [ocr](../crates/ocr/src/lib.rs) | 图片解码限制与平台文字识别 |
| [market](../crates/market/src/lib.rs) | 独立目录、随附示例、安装校验、升级与中断恢复 |
| [plugins](../crates/plugins/src/lib.rs) | RTools 声明式 JS 与 uTools 文本插件的发现、预检、执行及存储 |
| [wasm](../crates/wasm/src/lib.rs) | WASM 插件的校验、资源限制与执行 |

根包组合这些能力。功能库之间现有的直接依赖为 `rtools-plugins → rtools-store → rtools-catalog`。标准版启用 `legacy-js`，精简版关闭此特性并使用 `native_plugins`。平台分支放在功能库内部，面板通过共同入口调用。

### 应用更新

[更新检查](../src/launcher/updates.rs)独立于插件更新，在后台请求正式版元数据。[本地缓存](../src/app_update/cache.rs)使用数据目录的 `github-release.json`，重新读取时仍按当前应用版本和架构校验。[提醒逻辑](../src/launcher/updates/reminders.rs)将跳过的版本号与暂停提醒的截止时间保存在[用户设置](../crates/store/src/lib.rs)中。手动检查仅在[设置页](../src/launcher/views/settings/updates.rs)展示隐藏的版本，提醒到期不额外请求 GitHub。

[下载任务](../src/launcher/updates/transfer.rs)只响应用户操作。[下载模块](../src/app_update/download.rs)只接受经校验的 GitHub 正式版资产，限制 HTTPS 跳转目标和文件大小，流式核对字节数及 GitHub 返回的 SHA-256，写入[系统下载来源标记](../crates/catalog/src/provenance.rs)后再将临时文件保存到下载目录。用户打开或定位时再次核对文件。更新日志由浏览器打开，安装由用户完成。可用 `cargo test --locked -p rtools app_update::tests::github_packages -- --ignored --nocapture` 将六个真实发布包下载到临时目录做校验，测试不会运行安装包。

### 超级面板与翻译

[选区读取](../crates/desktop/src/selection.rs)在快捷窗激活前执行，结果经[会话入口](../src/launcher/super_panel.rs)分发给工具。翻译在后台按协议和地址查找[系统凭据](../crates/utilities/src/credentials.rs)，再交给翻译库。原文修改、窗口隐藏和配置切换时丢弃旧请求的回复。

### 插件的三条路径

- **本地导入**　[importing.rs](../src/plugins/importing.rs) 接收文件选择或拖放。插件库的 [utools](../crates/plugins/src/utools.rs) 解析清单，预览后仅安装用户确认的脚本快照。快捷搜索在 [library.rs](../src/launcher/library.rs) 匹配文本命令。用户确认运行后，子进程执行 [uTools 适配器](../crates/plugins/src/utools.mjs)。
- **市场安装和更新**　[插件面板](../src/plugins/)中的 `catalog.rs` 发现本地插件，`management.rs` 处理安装、启停和卸载，`upgrades.rs` 调度手动及自动更新。[市场库](../crates/market/src/)的 `registry.rs` 校验目录，`distribution.rs` 区分在线来源与随附快照，`archive.rs` 校验包，`managed/` 负责落盘和恢复。
- **投稿与审核**　[投稿源码](../marketplace/plugins/)交给[打包工具](../packaging/marketplace/)做静态预检，审核工作流按具体提交发布到独立的 `marketplace` 分支。修改投稿不会自动更新桌面端的 [seed](../crates/market/seed/) 或线上目录。发布权限与初次启用见[审核指南](marketplace-review.md)。

## 从需求定位到代码

### 给搜索结果加一种匹配方式

先在 `crates/search` 验证匹配和排序。涉及应用名称和路径时先核对 `crates/catalog` 的扫描结果。启动器在 [actions/search.rs](../src/launcher/actions/search.rs) 处理查询、索引和图标消息，在 [library.rs](../src/launcher/library.rs) 合并结果。键盘、绘制和右键菜单共用结果下标。测试要覆盖原名、别名、空结果和旧异步响应。

### 增加一个输入文本、输出文本的工具

1. 在 `crates/builtin` 注册稳定标识、名称、关键词和图标，检查名称搜索与已有固定项。
2. 在 `crates/tools/src/` 编写转换逻辑与边界测试。由 `lib.rs` 暴露运行入口、模式和提示。
3. 在 [navigation.rs](../src/launcher/navigation.rs) 核对工具路由，在 `toolkit/view.rs` 和 `toolkit/view/fields.rs` 核对输入输出。需要独立状态时才建专用面板。
4. 验证快捷搜索和主窗口都能启动，切换工具后旧响应不会重写页面。标准版和精简版都要检查。

### 修改文件任务或原生窗口

ZIP 任务以 [archives.rs](../src/archives.rs) 中的确认消息为入口。[job.rs](../src/archives/job.rs) 负责路径、资源预算和取消，[extract.rs](../src/archives/job/extract.rs) 先验证目录，再写文件。失败时仅回滚本次任务创建的路径。

macOS 的窗口位置和激活策略见 [window.rs](../crates/desktop/src/macos/window.rs)，双击 Option 监听见 [option_key.rs](../crates/desktop/src/macos/option_key.rs)。Windows 的截图像素与叠层交互分别在 [screen.rs](../crates/utilities/src/windows/screen.rs) 和 [overlay.rs](../crates/utilities/src/windows/screen/overlay.rs)。原生资源的创建、使用和释放尽量放在同一模块。

## 设计依据

| 参考项目 | RTools 采用的做法 |
| --- | --- |
| [rust-analyzer 架构](https://rust-analyzer.github.io/book/contributing/architecture.html) | 用清晰的 crate API 隔离内部实现，让上层依赖稳定入口 |
| [Zed 开发约定](https://github.com/zed-industries/zed/blob/main/AGENTS.md) | 采用 `foo.rs` 与 `foo/` 的组合，让编辑器标签能显示功能名 |
| [Helix 终端模块](https://github.com/helix-editor/helix/blob/master/helix-term/src/lib.rs) | 分开应用协调、命令、事件、后台任务与 UI |
| [Alacritty 入口](https://github.com/alacritty/alacritty/blob/master/alacritty/src/main.rs) | 分开输入、窗口上下文、事件和显示 |
| [ripgrep 入口](https://github.com/BurntSushi/ripgrep/blob/master/crates/core/main.rs) | 让入口做协调，把有独立职责的实现放进具名模块 |

450 行是 RTools 自定的文件上限。重构前 92 个 Rust 文件中有 15 个超过该值，最长 1,638 行，主要问题集中在同一文件同时承担状态、界面、任务和测试。[Clippy 的函数行数阈值](https://doc.rust-lang.org/clippy/lint_configuration.html#too-many-lines-threshold)默认是 100。这里给 Iced 声明式布局和穷举消息分发预留空间，使用 120 行，普通函数以 10～40 行为目标。
