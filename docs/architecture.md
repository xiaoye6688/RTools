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
│   ├── auto_start.rs         登录启动状态刷新、用户开关与系统设置入口
│   ├── hotkeys.rs + hotkeys/ 搜索及面板组合键编辑、查重、应用和保存
│   ├── screenshot.rs + …     冻结画面、选区、裁切与跨窗口恢复
│   ├── updates.rs + updates/ 应用更新检查调度、提醒偏好、下载与打开文件
│   ├── hub.rs                主窗口与快捷窗的协调、工作台
│   ├── storage.rs + storage/  数据目录用量、文件定位和存储页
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
│   └── smoke.rs + smoke/     离屏自检、截图索引与可选的真实窗口检查
├── plugins.rs + plugins/     标准版插件中心、市场和运行界面
├── native_plugins.rs + …     精简版离线 WASM 插件
├── toolkit.rs + toolkit/     通用输入输出、双向转换、识码、Wi-Fi 分享和保存
├── productivity.rs + …       日历与计时器
├── organizer.rs + …          便签与待办
├── snippets.rs + …           常用文本与表情
├── archives.rs + …           ZIP 压缩与解压草稿、任务和解压回滚
├── monitor.rs + monitor/     按需采样、进程列表和结束确认
├── history.rs + history/     剪贴板历史、预览与删除确认
├── pictures.rs + pictures/   图片载入、文字识别与格式转换
├── style.rs + style/         共用样式、主题配色、滚动列表、表格对齐和右键交互
└── task.rs                   阻塞任务适配
```

上表中的 `…` 代表同名子目录。入口文件定义对外可见的状态、消息和操作。拆出去的视图、任务和测试仍归各自的功能模块管理。

快捷窗隐藏后，[视图入口](../src/launcher/views.rs)只返回空占位。后台消息照常处理，工作台及截图编辑器按各自的窗口 ID 绘制。搜索、工作台和关于页复用同一份应用图标句柄，避免重复布局而没有绘制时持续积累解码缓存。

[外部图标缓存](../src/launcher/icons.rs)按最近显示的页淘汰，包含未命中记录，预算为 480 项和 8 MiB 图像数据。当前页优先保留，单页超过字节预算时翻页再回收。最多投递 8 个尚未返回的请求，快速翻页只补发最新一页的缺项。重新索引后丢弃旧请求的结果。

[剪贴板面板](../src/history.rs)按记录 ID 复用缩略图，离开时释放缩略图和预览，保留历史和已经发起的副本保存任务。[系统监控](../src/monitor.rs)离开时释放进程快照并使旧采样失效，保留排序与自动刷新偏好。

[主题](../src/style/themes.rs)按配色和明暗组合缓存 Iced 调色板。`settings.color_scheme` 保存四种配色之一，`settings.theme` 保留原来的明暗偏好。跟随系统时原生窗口不锁定明暗，组件和弹层通过根视图接收按系统偏好生成的调色板。[内置工具图标](../src/launcher/views/grid/icons.rs)复用内嵌 SVG 的前景，外部资源保留原样。

[背景与透明度](../src/launcher/background.rs)按[界面类型](../crates/store/src/background.rs)保存本地图片路径和效果。启动时在工作线程串行解码、缩放，拖动模糊滑块后按请求版本应用结果。独立裁剪的背景层与内容层位置固定，切换图片不会重建输入框。主窗口与共享浮窗就绪后由[窗口适配](../src/launcher/background/opacity.rs)同步当前界面的不透明度，截图编辑器和离屏自检跳过系统调用。

[开机启动](../src/launcher/auto_start.rs)在后台串行读写。应用启动、进入设置页和该页重新获得焦点时只读系统状态，`launch_at_login` 仅缓存结果。用户切换后回读启动项。[Windows](../crates/utilities/src/windows/startup.rs)核对当前用户的 Run 命令，只读 StartupApproved。[Mac](../crates/utilities/src/macos/startup.rs)保留[用户级 LaunchAgent](../crates/utilities/src/launch_agent.rs)，从 macOS 13 起通过 SMAppService 查询授权。两端都在检查单实例锁之前识别 `--background`，避免登录启动唤起已运行的窗口。

纵向列表复用 [style/scroll.rs](../src/style/scroll.rs) 的 `list`。需要按 ID 复位时使用 `named`。固定表头使用 `TABLE_INSET` 和 `table`，使筛选前后的列宽一致。Iced 处理滚轮、触控、焦点和滚动位置，滑块绘制与拖动共用 [rail.rs](../src/style/scroll/rail.rs) 的尺寸计算。

[右键事件](../src/style/pointer.rs)在滚动内容与窗口之间转换坐标。进程菜单在列表外绘制。[结束确认](../src/monitor/end.rs)冻结当前快照，确认时重新检查 PID、名称和启动时间，再由[平台层](../crates/desktop/src/process.rs)核对所属用户和进程状态。

[启动器右键菜单](../src/launcher/context_menu.rs)的背景和投影分别绘制。当前软件渲染器的模糊阴影可能越过局部重绘范围，因此投影使用可裁剪的普通圆角图层。回归测试在相同像素缓冲区重复重绘单个图标，并检查未刷新的菜单区域。

[组合键](../crates/desktop/src/hotkeys.rs)使用独立于界面语言的名称保存，空值兼容原有双击设置。[启动器](../src/launcher/hotkeys.rs)只在主窗口的编辑页读取组合键，先请求平台注册再保存。Windows 由托盘消息线程管理注册，macOS 由主线程处理。双击、搜索组合键、面板组合键与面板鼠标监听分别管理。

[编解码](../src/toolkit/codec.rs)把原有算法编号按方向分组。反向转换使用完整结果，超出输入上限时保留原文。[Wi-Fi 表单](../src/toolkit/wifi.rs)区分自动填名、手动获取名称和主动读取密码。只有最后一种操作可由[平台层](../crates/desktop/src/wifi.rs)请求当前网络的密码。编辑、切换和关闭会使旧请求失效。

[模式切换](../src/toolkit/modes.rs)维护操作方向和可复用结果的范围。[分项结果](../src/toolkit/view/summary.rs)与整段复制共用同一次计算。ZIP 在[两份草稿](../src/archives/draft.rs)中记录各自的输入和目标，复用路径与执行读写分开处理。

[截图窗口](../src/launcher/screenshot.rs)在隐藏启动器后冻结 RGBA 画面。[选区](../src/launcher/screenshot/selection.rs)使用逻辑坐标，导出前映射到原图像素。点击复制与回车共用直接复制像素的路径，另存及识别才编码 PNG。取消保存或导出失败时保留原选区，离开截图时释放整屏原图。

[面板路由](../src/launcher/actions/panels.rs)将裁切结果交给图片面板或[二维码识别页](../src/toolkit/reader.rs)。从截图工具进入识别可返回裁切图。二维码页的直接识码仍使用系统区域选择器。离开工具时清除内容并使未完成请求失效。[识别库](../crates/tools/src/qr/read.rs)用 `quircs` 处理内存中的图片，不负责文件访问或执行识别出的内容。

### 后台渲染自检

启动器在初始化桌面服务前分流 `--smoke-test`。[离屏运行器](../src/launcher/smoke/offscreen.rs)使用 Iced 的任务流和组件树，按窗口 ID 保留布局缓存，模拟窗口尺寸、重绘和控件操作。它通过与窗口相同的 Tiny Skia 截图接口输出 PNG。只执行受支持的动作，不能把系统剪贴板动作转交给桌面。只有显式加 `--smoke-visible` 才会创建真实窗口。

离屏运行器收到下一步自检消息后，先处理本页任务及它们派生的全部消息，再推进自检。图标按页提交有限任务，不能把常驻订阅放进该队列。这样异步计算、滚动和识别能返回真实结果，也不用等待窗口动画。生成 PNG 时通过临时文件落盘，成功后才更新离线索引。

[隔离配置](../src/launcher/smoke/run.rs)只接受新的空目录。每完成一帧，[截图索引](../src/launcher/smoke/gallery.rs)就会更新本次的 `index.html`。所有资源使用相对路径，可复制整份目录离线浏览。完成状态以 `smoke.txt` 和进程退出码为准。

[存储空间](../src/launcher/storage.rs)仅在进入页面和手动刷新时启动后台统计。读取文件元数据，跳过符号链接、Windows 重解析点和无法访问的项，最多检查 10 万项、递归 32 层。达到限制或跳过项目时标明统计不完整。离开页面会取消遍历并忽略迟到的结果。外部工具仅在点击时按媒体面板的规则定位。

## 功能库

| 目录 | 职责 |
| --- | --- |
| [builtin](../crates/builtin/src/lib.rs) | 内置工具的稳定 ID、名称、关键词和图标 |
| [i18n](../crates/i18n/src/lib.rs) | 系统显示语言匹配、内置与外置[语言包](languages.md)、占位符和跨线程界面语言切换 |
| [tools](../crates/tools/src/lib.rs) | 计算器、转换、比较、二维码等具体算法 |
| [catalog](../crates/catalog/src/lib.rs) | 程序发现、系统工具、本地化名称、图标、打开和定位 |
| [search](../crates/search/src/lib.rs) | 查询匹配、拼音与文件索引 |
| [store](../crates/store/src/lib.rs) | 数据目录、配置、历史、固定项和快照恢复 |
| [desktop](../crates/desktop/src/lib.rs) | 单实例、托盘、热键、鼠标手势、系统窗口、前台选区、进程结束和当前 Wi-Fi 访问 |
| [utilities](../crates/utilities/src/lib.rs) | 截图、取色、系统信息、自启和系统凭据 |
| [translate](../crates/translate/src/lib.rs) | 地址校验、语种推断、普通和 AI 翻译协议、模型列表获取与分页、HTTP 请求和响应解析 |
| [clipboard](../crates/clipboard/src/lib.rs) | 剪贴板历史、时间与收藏、失效文件回放、显式图片副本和隔离样本 |
| [ocr](../crates/ocr/src/lib.rs) | 图片解码限制与平台文字识别 |
| [market](../crates/market/src/lib.rs) | 独立目录、随附示例、安装校验、升级与中断恢复 |
| [plugins](../crates/plugins/src/lib.rs) | RTools 声明式 JS 与 uTools 文本插件的发现、预检、执行及存储，ZIP 和 UPX 解析 |
| [wasm](../crates/wasm/src/lib.rs) | WASM 插件的校验、资源限制与执行 |

根包组合这些能力。`rtools-plugins` 依赖 `rtools-store`，后者引用 `rtools-catalog` 和 `rtools-builtin`。固定项与最近使用按稳定 ID 更新旧默认名称，保留自定义名称。标准版启用 `legacy-js`，精简版关闭此特性并使用 `native_plugins`。平台分支放在功能库内部，面板通过共同入口调用。

### 应用更新

[正式版查询](../src/app_update/github.rs)先用 HEAD 读取 GitHub 的 `/releases/latest`，只接受本仓库 `rust-v` 正式标签。仅在有新版时请求该标签的 `SHA256SUMS` 和本机安装包的长度，不在检查时下载二进制文件。网页通道失败后尝试 REST API，各自保留冷却时间。旧缓存的限流只约束 API。若已确认新版但两个来源都缺少有效下载信息，仅提供发布页。

检查成功后的正常间隔为 12 小时。刷新失败后可回用 7 天内仍比本机新的有效版本。对限流响应取有效的 `Retry-After` 和配额重置时间中的较晚值，连续受限时延长等待。限流截止时间写入缓存，手动检查也受此约束。自动检查不显示常驻错误，手动检查显示可重试时间。

[更新检查](../src/launcher/updates.rs)独立于插件更新，在后台请求正式版元数据。[本地缓存](../src/app_update/cache.rs)使用数据目录的 `github-release.json`，重新读取时仍按当前应用版本和架构校验。[提醒逻辑](../src/launcher/updates/reminders.rs)将跳过的版本号与暂停提醒的截止时间保存在[用户设置](../crates/store/src/lib.rs)中。手动检查仅在[设置页](../src/launcher/views/settings/updates.rs)展示隐藏的版本，提醒到期不额外请求 GitHub。

[下载任务](../src/launcher/updates/transfer.rs)只响应用户操作。[下载模块](../src/app_update/download.rs)只接受经校验的 GitHub 正式版资产，限制 HTTPS 跳转目标和文件大小，流式核对字节数及 GitHub 返回的 SHA-256，写入[系统下载来源标记](../crates/catalog/src/provenance.rs)后再将临时文件保存到下载目录。用户打开或定位时再次核对文件。更新日志由浏览器打开，安装由用户完成。可用 `cargo test --locked -p rtools app_update::tests::github_packages -- --ignored --nocapture` 将六个真实发布包下载到临时目录做校验，测试不会运行安装包。

### 超级面板与翻译

Windows 在触发时保存[前台窗口标识](../crates/desktop/src/selection/windows/source.rs)，由后台线程复核焦点后读取。快捷搜索和超级面板共用[工具窗口](../crates/desktop/src/windows/placement.rs)，独立主窗保留任务栏按钮。[托盘线程](../crates/desktop/src/windows/panel.rs)在面板显示期间检测外部按下，按本次显示的序号通知启动器收起面板，不依赖窗口一定获得过键盘焦点。

[选区读取](../crates/desktop/src/selection.rs)在快捷窗激活前执行。文件视图优先采用系统确认的选中项，编辑框仍读取文本。结果进入[面板会话](../src/launcher/super_panel.rs)。[面板定位](../crates/desktop/src/panel_placement.rs)在当前显示器工作区内对齐指针，按上方或下方空间确定方向，内容变化时保留靠近指针的一边。自动翻译在底部显示一行可展开的预览。[选区菜单](../src/launcher/super_panel/menu.rs)合并匹配操作、常用工具和固定项，[三列网格](../src/launcher/super_panel/view/grid.rs)与方向键共用同一份索引。文字只读，空选区直接显示工具。[操作分发](../src/launcher/super_panel/dispatch.rs)根据选区数量和扩展名推荐工具，选定操作后再由图片、文本或归档工具处理文件。翻译在后台按协议和地址查找[系统凭据](../crates/utilities/src/credentials.rs)，再交给翻译库。更换选区、隐藏窗口和切换配置时丢弃旧请求的回复。

[文件列表](../src/launcher/super_panel/view/files.rs)只显示与选区匹配的操作。[文件操作](../src/launcher/super_panel/files.rs)将本地启动接到已有的固定列表。文件 Hash 与视频解析绑定选区，收起时取消。[本机转码](../src/launcher/super_panel/media.rs)和[视频链接](../src/launcher/super_panel/online.rs)通过独立开关启用，使用用户已安装的工具。已确认的转码或下载由独立任务持有取消标志，完成后才将临时文件保存到目标目录。

[批量图片转换](../src/pictures/batch.rs)先生成输出清单，用户确认后复用[图片读写](../src/pictures/files.rs)逐张处理。只有当前任务的完成消息可以启动下一张，退出该页时丢弃剩余队列。

快捷搜索的[结果布局](../src/launcher/library/results.rs)统一管理首屏分组、快捷操作与分页。[图标网格](../src/launcher/views/results.rs)按布局绘制。文件和应用的路径仅在悬停时显示。

### 插件的运行和分发

- **本地扩展**　[清单](../crates/plugins/src/extension.rs)只描述入口、关联和权限。[超级面板](../src/launcher/super_panel/menu.rs)按当前选区匹配已加入的插件。[授权与输入](../src/plugins/capabilities.rs)和[执行分发](../src/plugins/execution.rs)分离。用户确认后按需启动[网页工作进程](../src/plugins/webview.rs)或[本机程序](../crates/plugins/src/program.rs)。[依赖工具](../crates/plugins/src/tools.rs)只在确认后下载，独立保存在插件的 `.rtools` 子目录。示例与边界见[开发本地插件](local-plugins.md)。

- **本地导入**　[importing.rs](../src/plugins/importing.rs) 接收文件选择或拖放。[utools/import](../crates/plugins/src/utools/import.rs) 校验并读取包内资源。文本脚本在[依赖收集](../crates/plugins/src/utools/import/modules.rs)时仅跟踪包内静态引用。[模块加载器](../crates/plugins/src/runtime/common_js.js)在隔离进程中使用内存快照。脚本由 [uTools 适配器](../crates/plugins/src/utools.mjs) 在工作进程中执行。带 HTML 入口的插件由 [web.rs](../src/plugins/importing/web.rs) 转换成离线 WebView 插件，清单不继承外部权限。两种路径都只安装用户确认的预览快照。[快捷搜索](../src/launcher/library.rs) 只匹配指令，第三方代码和正则不会在预览和搜索时运行。
- **市场安装和更新**　[插件面板](../src/plugins/)中的 `catalog.rs` 发现本地插件，`management.rs` 处理安装、启停和卸载，`upgrades.rs` 调度手动及自动更新。[市场库](../crates/market/src/)的 `registry.rs` 校验目录，`distribution.rs` 区分在线来源与随附快照，`archive.rs` 校验包，`managed/` 负责落盘和恢复。
- **投稿与审核**　[投稿源码](../marketplace/plugins/)交给[打包工具](../packaging/marketplace/)做静态预检，审核工作流按具体提交发布到独立的 `marketplace` 分支。修改投稿不会自动更新桌面端的 [seed](../crates/market/seed/) 或线上目录。发布权限与初次启用见[审核指南](marketplace-review.md)。

## 从需求定位到代码

### 给搜索结果加一种匹配方式

[本地索引](../crates/search/src/files.rs)只读文件名与元数据，默认扫描桌面、文档和下载。自选和排除目录各最多 16 个，扫描限制为 15 万项和 32 MiB 估算数据量，重建期间保留上一份快照。Windows 使用目录通知，查询活跃时合并变化；各平台均保留 60 秒后按查询刷新。可选的本机明文缓存最多 16 MiB，最长保留 7 天的快照用于启动，首次搜索会验证结果并在后台重建。关闭本地索引或缓存时删除缓存。

[外部索引](../crates/search/src/providers.rs)独立启用，只转发短文件名检索词。Windows 优先查询已运行的 Everything，未连接时按开关使用 Windows Search。macOS 使用 Spotlight 的 mdfind，参数中会短暂出现检索词。外部候选仍受本地过滤和排除规则约束，来源的范围和分词会影响召回。扩展结果在本地结果之后补入，过期请求丢弃。目录和开关不参与设置同步。

先在 `crates/search` 验证匹配和排序。涉及应用名称和路径时先核对 `crates/catalog` 的扫描结果。启动器在 [actions/search.rs](../src/launcher/actions/search.rs) 处理查询、索引和图标消息，在 [library.rs](../src/launcher/library.rs) 合并结果。键盘、绘制和右键菜单共用结果下标。测试要覆盖原名、别名、空结果和旧异步响应。

### 增加一个输入文本、输出文本的工具

1. 在 `crates/builtin` 注册稳定标识、名称、关键词和图标，检查名称搜索与已有固定项。
2. 在 `crates/tools/src/` 编写转换逻辑与边界测试。由 `lib.rs` 暴露运行入口、模式和提示。
3. 在 [navigation.rs](../src/launcher/navigation.rs) 核对工具路由，在 `toolkit/view.rs` 和 `toolkit/view/fields.rs` 核对输入输出。需要独立状态时才建专用面板。
4. 验证快捷搜索和主窗口都能启动，切换工具后旧响应不会重写页面。标准版和精简版都要检查。

### 修改文件任务或原生窗口

ZIP 任务以 [archives.rs](../src/archives.rs) 中的确认消息为入口。[job.rs](../src/archives/job.rs) 负责路径、资源预算和取消，[extract.rs](../src/archives/job/extract.rs) 先验证目录，再写文件。失败时仅回滚本次任务创建的路径。

Windows 的[双击 Alt](../crates/desktop/src/windows/hotkey.rs)通过托盘消息队列通知界面，松键事件仍原样传递。搜索窗显示后分别确认[系统焦点](../crates/desktop/src/windows/focus.rs)与输入框焦点。唤起时短暂保留一次核对机会，让原应用处理 Alt 松键时的瞬时失焦有机会恢复。只在 150 毫秒内、前台仍为原应用或搜索窗且无新输入时允许补试一次。隐藏窗口会取消核对。

macOS 的窗口位置和激活策略见 [window.rs](../crates/desktop/src/macos/window.rs)，双击 Option 监听见 [option_key.rs](../crates/desktop/src/macos/option_key.rs)。Windows 的原图读取在 [screen.rs](../crates/utilities/src/windows/screen.rs)，截图工具的跨屏窗口定位在 [capture.rs](../crates/desktop/src/windows/capture.rs)。取色与直接取图通过 [overlay.rs](../crates/utilities/src/windows/screen/overlay.rs) 选区。原生资源的创建、使用和释放尽量放在同一模块。

## 设计依据

| 参考项目 | RTools 采用的做法 |
| --- | --- |
| [rust-analyzer 架构](https://rust-analyzer.github.io/book/contributing/architecture.html) | 用清晰的 crate API 隔离内部实现，让上层依赖稳定入口 |
| [Zed 开发约定](https://github.com/zed-industries/zed/blob/main/AGENTS.md) | 采用 `foo.rs` 与 `foo/` 的组合，让编辑器标签能显示功能名 |
| [Helix 终端模块](https://github.com/helix-editor/helix/blob/master/helix-term/src/lib.rs) | 分开应用协调、命令、事件、后台任务与 UI |
| [Alacritty 入口](https://github.com/alacritty/alacritty/blob/master/alacritty/src/main.rs) | 分开输入、窗口上下文、事件和显示 |
| [ripgrep 入口](https://github.com/BurntSushi/ripgrep/blob/master/crates/core/main.rs) | 让入口做协调，把有独立职责的实现放进具名模块 |

450 行是 RTools 自定的文件上限。重构前 92 个 Rust 文件中有 15 个超过该值，最长 1,638 行，主要问题集中在同一文件同时承担状态、界面、任务和测试。[Clippy 的函数行数阈值](https://doc.rust-lang.org/clippy/lint_configuration.html#too-many-lines-threshold)默认是 100。这里给 Iced 声明式布局和穷举消息分发预留空间，使用 120 行，普通函数以 10～40 行为目标。
