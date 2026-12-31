<p align="center">
  <img src="assets/rtools.png" width="104" alt="RTools 图标">
</p>
<h1 align="center">RTools</h1>
<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>
<p align="center">用快捷键找到应用和文件，在工作台处理日常任务。</p>
<p align="center">
  <a href="https://github.com/xiaoye6688/RTools/releases">下载 RTools</a> ·
  <a href="#快捷搜索">快捷搜索</a> ·
  <a href="docs/super-panel.md">超级面板与翻译</a> ·
  <a href="crates/market/README.md">插件市场</a> ·
  <a href="crates/plugins/README.md">开发和导入插件</a> ·
  <a href="packaging/README.md">构建与发布</a>
</p>

RTools 是一款适用于 Windows 和 macOS 的开源桌面启动器。按 **Option + 空格**（Mac）或**双击 Alt**（Windows）即可搜索应用、文件和插件。双击应用图标打开独立工作台，使用便签、日历、图片转文字等 20 个内置工具，或在侧栏管理插件和设置。

![RTools 工作台](docs/workspace.png)

## 下载与安装

在 [GitHub Releases](https://github.com/xiaoye6688/RTools/releases) 打开同一个版本，按电脑的系统和处理器选择文件。

| 设备 | 文件名中的平台 | 安装方式 |
| --- | --- | --- |
| Windows 64 位 Intel / AMD | `windows-x64` | 运行 `-setup.exe` 或解压 ZIP |
| Windows ARM64 | `windows-arm64` | 运行 `-setup.exe` 或解压 ZIP |
| 搭载 Apple 芯片的 Mac | `macos-arm64` | 打开 DMG，将应用拖入 Applications |
| 搭载 Intel 芯片的 Mac | `macos-x64` | 打开 DMG，将应用拖入 Applications |

自动发布包含插件市场的标准版。macOS 最低版本为 12.0。Windows 和 macOS 均不做发布者签名，macOS 未经 Apple 公证。系统可能提示无法验证开发者，下载后可使用同一版本的 `SHA256SUMS` 核对文件。

### 界面语言

标准版和精简版默认跟随当前用户的系统显示语言，内置简体中文、繁体中文、英语、日语、韩语、法语、德语和西班牙语。首次运行和旧版升级都会自动匹配。没有匹配的语言时使用英语。

打开主窗口的「设置 → 界面语言」即可切换，选择会保留到下次启动。改回「跟随系统」会重新读取系统语言。安装其他语言或调整现有译文，见[本地语言包](docs/languages.md)。界面语言与超级面板的翻译目标各自独立。

Windows 安装、更新和卸载向导每次打开都读取 Windows 显示语言。Mac 的 DMG 用箭头指示拖放方向，访达负责显示本机语言的复制和替换对话框。更新前请先退出旧版。

### 主题和外观

在「设置 → 主题」中选择鸢尾紫、陶土橙、薄荷青或雾蓝灰。鸢尾紫和薄荷青使用轻彩工具图标，陶土橙保留原彩，雾蓝灰使用单色。应用和插件保留自己的图标。快捷搜索框右侧也可以直接进入设置。

「外观」可单独选择跟随系统、浅色或深色。切换后立即生效，下次启动保留。旧版升级默认使用鸢尾紫，保留原来的明暗偏好。

在「设置 → 主题 → 背景与透明度」中，快捷搜索、主窗口、超级面板和内置工具可以分别设置。每个界面都能独立恢复默认值。

- 选择或拖入本地 PNG、JPEG 图片，最大 32 MiB、3200 万像素。仅保存文件路径，移动或删除原文件后需要重新选择。移除图片不会删除原文件。
- 图片不透明度和背景模糊可调范围均为 0%～100%。只想让底图淡一些时，调低图片不透明度即可。
- 窗口不透明度默认为 100%，最低为 30%，会同时影响文字和控件，未选图片时也可调整。截图框选层不受影响。

| 快捷搜索 · 雾蓝灰深色 | 背景与透明度 |
| --- | --- |
| [![深色快捷搜索中的最近使用、固定项和内置工具](docs/search-dark.png)](docs/search-dark.png) | [![为快捷搜索调整背景模糊和窗口不透明度](docs/background.png)](docs/background.png) |

### 检查应用更新

从 0.1.3 起，标准版和精简版默认每 12 小时检查一次 [GitHub 最新正式版](https://github.com/xiaoye6688/RTools/releases/latest)。点击主窗口左下角的新版提示，或进入「设置」手动检查。使用 0.1.3 的用户仍需通过浏览器下载本次更新。升级到 0.1.4 后，即可使用以下功能。

- **立即更新** 在应用内下载适合当前架构的 macOS DMG 或 Windows 安装包。Windows 也可选「下载便携 ZIP」。进度条旁可取消下载，失败后可以重试。
- **稍后提醒** 隐藏新版提示 24 小时，期间仍会检查更新。
- **跳过此版本** 只隐藏这一版的提醒，发现下一版时恢复提示。两种提醒选择重启后仍有效。随时可点「检查更新」查看被隐藏的版本，手动查看不会重新开启提醒。
- **查看更新日志** 在浏览器打开 GitHub 发布说明。没有可校验的安装包时，可以在发布页查看其他下载项。

下载完成后，RTools 核对文件大小和 SHA-256，在系统「下载」文件夹中保存文件，保留已有的同名文件。点「显示文件」定位文件，或点「打开安装包」交给系统打开。覆盖安装前请从菜单栏或托盘退出 RTools。程序不会自动安装或替换自身。

启动时会复用最近 12 小时内的检查结果。一般网络错误会在 2 小时后自动重试，也可以手动刷新。遇到 GitHub 限流时，后台静默等待，手动点「检查更新」会显示本地可重试时间。重启或反复点击不会额外发请求。等待期间仍能查看更新日志，检查失败时只会沿用最近 7 天内已核验的新版信息，不会把旧缓存当作「已是最新版本」。

在「设置」可以关闭「自动检查应用更新」，仍可手动检查。检查只请求公开的发布信息，版本比较和安装包选择在本机完成，不需要 GitHub 账号。插件更新由「我的插件」单独管理。

## 版本与运行环境

RTools 使用 Rust、Iced 和系统原生接口。日常搜索、内置工具和声明式插件无需 Node.js、Electron 或额外浏览器。只有选择相应的本地扩展时才需要系统 WebView、Node.js 或 Rust 工具链。

| 构建 | 插件支持 | 启动命令 |
| --- | --- | --- |
| 标准版（默认） | 内置工具、独立市场、WASM 和 JS 插件、部分 uTools 文本插件、[本地扩展](docs/local-plugins.md) | `cargo run --locked --release -p rtools` |
| 纯原生精简版 | 内置 Rust 工具和 WASM 文本插件，无 JS 引擎和在线市场 | `cargo run --locked --release -p rtools --no-default-features` |

两个构建共用同一套设置、用户目录和单实例锁。切换时先从托盘退出当前版本。Windows 免安装 ZIP 解压后运行 `rtools.exe`，安装向导默认使用当前用户的独立目录。如果正在使用改名前的 ZTools Rust 预览版，请先退出旧版再启动 RTools。

## 从这里开始

双击应用进入独立主窗口。工作台按用途列出内置工具，左侧可切换到插件市场、我的插件、超级面板和设置。主窗口可以调整大小，切换到其他应用时保留当前页面。关闭主窗口后仍可使用快捷搜索。

### 开机启动

在主窗口的 **设置 → 开机启动** 打开开关。默认关闭，只对当前账户生效。下次登录后，RTools 在 Windows 托盘或 Mac 菜单栏运行。已运行时，重复的后台启动不会弹出窗口，手动双击仍能打开主窗口。

- Windows 在「设置 → 应用 → 启动」中管理启动应用。Mac 请先将 RTools 拖入「应用程序」再打开。macOS 13 及以上可在「系统设置 → 通用 → 登录项」中检查后台运行许可。
- 如果系统禁用了启动项，点击 **系统设置** 允许 RTools，回到设置页后会自动刷新。也可以点 **移除** 取消登记。系统尚未确认时，应用会显示等待确认的提示。
- 使用免安装版时，移动程序前先关闭开关，移动后从新位置重新开启。同名启动项指向其他程序时，RTools 会保留它并提示检查。

### 超级面板与翻译

在「设置」中分别点击「搜索快捷键」或「面板快捷键」旁的「自定义」。按下组合键，也可以点选修饰键和主键。用 Enter 保存，Esc 取消。两个入口不能用同一组合，注册失败时保留原键。「恢复默认」只重置所选入口。

在「超级面板 → 唤起方式」可以选择单击中键、长按中键（按下滚轮）、长按右键或关闭鼠标触发。两种长按都约为 450 毫秒，提前松开、拖动或滚动会取消。原应用也会收到鼠标操作。使用 Mac 触控板或遇到右键菜单干扰时，可用面板快捷键。

选中文字或文件后，按 **Option + Shift + 空格**（Mac）或 **Alt + Shift + 空格**（Windows），也可以单击鼠标中键。面板在鼠标附近打开，用 ↑ ↓ 选择操作，按 Enter 执行。选中短句可翻译，选中两份文本可直接对比，选中 PNG 或 JPEG 可单张或批量转换。没有选区时显示粘贴、首页固定项和常用工具。Mac 读取选区需要辅助功能权限。没有权限时可以粘贴文字或拖入文件。

默认设置下，短句可点标有 MyMemory 的翻译项在面板内查看译文，也可打开 Google 网页翻译。自动翻译默认关闭。主窗口的「超级面板」还可配置 Google Cloud Translation Basic、LibreTranslate、自定义 JSON、OpenAI 兼容、Responses、Claude、Gemini 和本机 Ollama。详见[接口配置和划词翻译指南](docs/super-panel.md)。

配置 AI 翻译时，先填接口地址和密钥，点击「获取模型」即可搜索和选择模型。支持手填模型 ID。建议先点「测试翻译」，确认有译文后再保存。

### 安装和更新插件

「插件市场」提供 RTools 独立审核的 JS 和 WASM 插件。按名称、作者或描述搜索，或用推荐、最新、可更新和分类筛选。打开详情确认版本、权限和更新记录后再安装。在线目录请求失败时，可使用随应用附带的标签去重、字数统计和英文转大写。

在「我的插件」启用、停用、更新或卸载市场插件。**自动更新默认关闭**，开启后会立即检查，以后在启动时和运行期间每 6 小时检查。新增权限需要手动确认。本地导入的插件由你自己管理。

### 开发本地插件

在「我的插件」打开「插件目录」，每个插件放在 `plugins/<插件目录>/`，包含 `plugin.json` 和入口文件。刷新后可用插件名称或命令搜索，打开运行页可固定到搜索首页。声明文件类型的插件可单独加入超级面板。首次试用可复制[图片预览](crates/plugins/examples/local-tools/image-viewer/)。

标准版支持 HTML/CSS/JS 自定义窗口、指定 HTTPS 来源、选中文件和框选截图。网页窗口按需使用 Windows WebView2 或 macOS WKWebView。**Node.js、TypeScript、Rust 插件拥有当前用户的系统权限**，每次运行前请核对代码和依赖。FFmpeg 等工具由各插件独立管理，不随主程序分发。详见[开发指南和六个示例](docs/local-plugins.md)。

### 导入 uTools 文本插件

在「我的插件」点击「导入 uTools 插件」，选择解压后的 `plugin.json`，或把清单、插件文件夹拖入该页。核对文本指令后确认导入。用[文本小助手](crates/plugins/examples/utools-text/)试试，在快捷搜索输入 `convert Hello 世界`，打开插件并点击「运行」，第一项会显示 `HELLO 世界`。

目前支持独立纯 JS 脚本的部分文本事件、列表和无界面模板。暂不支持直接导入 `.upx`、加载网页或使用 Node.js 和 Electron。详见[支持的接口与示例](crates/plugins/README.md)。开发者也可以参考[投稿指南](marketplace/README.md)提交 RTools 插件，经[人工审核](docs/marketplace-review.md)后上架。

### 快捷搜索

1. Windows 默认双击 Alt 唤起，关闭双击后默认使用 Ctrl + 空格。macOS 默认使用 Option + 空格，双击 Option 需要输入监控权限。自定义搜索组合键可与双击并用，也可以点击托盘或菜单栏图标。
2. 窗口跟随鼠标所在显示器，在工作区靠上约四分之一处出现。直接输入应用名、拼音首字母或算式。方向键选择，回车打开，点击窗口外隐藏。工具页按 Esc 返回，首页按 Esc 隐藏。
3. 右键点击图标，在菜单中选择「固定到首页」或「取消固定」。也可以按 Ctrl + P 切换固定状态，或拖入本地文件和文件夹。首页每行 9 项，最多固定 18 项，第 10 项起显示第二行。减少到 9 项时自动收回第二行，清空后会保留添加入口和一行空白。可以直接跨行拖动排序。按 Ctrl + 1 到 9 打开前九项，Mac 上使用 Command。
4. 点击分组旁的「展开」或「全部」切换最近使用、已固定、本地应用、系统工具、内置工具和我的插件。滚轮、Page Up 和 Page Down 可翻页。
5. 点击右上角「主窗口」回到主窗口，在侧栏选择「设置」。也可直接搜索「设置」，或按 Command + 逗号（Mac）、Ctrl + 逗号（Windows）打开设置。

工作台、快捷搜索首页、分类页和搜索结果均支持右键菜单。本地应用和文件可在文件管理器中显示或复制路径，网址可复制链接。「最近使用」可移除单条记录，「已固定」可把某一项移到首位。在菜单中按 ↑ / ↓ 选择操作，按 Enter 执行，按 Esc 或单击菜单外部关闭菜单。

在首页「已固定」旁点「整理」，即可在小窗口里调整全部 18 项。拖动卡片排序，也可通过右键菜单或底部的「前移」「后移」「取消固定」调整。方向键选择，Shift + 方向键移动，Delete 取消固定。点击「完成」或按 Enter 保存，点击「取消」或按 Esc 放弃这次修改。旧配置超过 18 项时会保留原有数据，可在整理页翻页查看和调整，首页展示前 18 项。

Mac 版关闭主窗口后会留在菜单栏。再次从访达打开应用，或右键菜单栏的 **R** 选择「打开主窗口」，即可回到主窗口。安装新版本前，请右键点击菜单栏的 **R**，选择「退出 RTools」，或在设置中点击「退出程序」。

Windows 和 Mac 共用图标网格。上方「搜索结果」显示应用、工具、插件和文件，悬停可查路径。下方「匹配结果」提供翻译、插件搜索、剪贴板历史、文件搜索和网页搜索等操作。用方向键跨组选择，回车打开。滚轮或 Page Up / Page Down 翻页。仅选择网页搜索后才会把关键词交给浏览器。

### 搜索示例

| 输入 | 作用 |
| --- | --- |
| `翻译 Good morning` 或 `translate 早上好` | 打开超级面板并填入原文，确认后再翻译 |
| `jsq` | 搜索计算器等拼音匹配项 |
| `微信`、`wx`、`weixin`、`WeChat` | 在中文 Mac 上查找微信。应用名称跟随系统语言，也可以按原文件名搜索 |
| `(2+3)*6` | 显示计算结果，按回车复制 |
| `ext:pdf`、`type:folder`、`size:>1mb` | 在桌面、文档、下载的本地文件名与属性索引中筛选 |
| 本地完整路径 | 由系统打开文件或目录。选中本地路径后按 Ctrl + O 定位 |
| `https://example.org` | 手动确认打开默认浏览器 |
| `? Rust`、`bd Rust`、`g Rust`、`gh Rust` | 分别使用必应、百度、Google、GitHub 搜索 |

网页查询只在选择打开后交给系统浏览器。不会自动发送联想请求，也不会保存到最近使用。手动固定时会保存完整地址。

## 内置工具

按 Esc 或点击左上角返回时，优先收起预览、确认框或另存为输入框，再清除工具内的搜索与筛选。便签、待办、常用文本、表情、剪贴板历史和进程列表可用 Ctrl / ⌘ + F 选中搜索框。系统信息和进程列表用 F5 刷新。

标题栏有复制快捷键时，按 Ctrl / ⌘ + Shift + C 可复制当前完整结果，普通 Ctrl / ⌘ + C 仍用于选中文字。剪贴板历史打开预览后，回车复制正在查看的记录。未保存的常用文本和待办草稿在切换工具后仍保留。

| 工具 | 常用操作 |
| --- | --- |
| 计算器、时间戳 | 用上次结果继续计算，换算单位、进制和人民币大写。日期与秒、毫秒时间戳可以正反转换，也可查看世界时钟。 |
| JSON 工具、文本对比 | 格式化和压缩、转义和反转义可以相互切换。支持校验、排序和生成数据模型。对比时可拖入两个文本文件、交换两侧或单独清空一侧。 |
| 屏幕取色、系统信息 | 按行复制色值或系统信息。检查对比度时可以交换前景色和背景色。系统信息页可直接进入进程列表。 |
| 截图、图片转文字、图片转换 | 区域或全屏截图后可直接提取文字、转格式或识别二维码。同一张图片在文字识别和格式转换间切换时保留识别结果。 |
| ZIP 压缩解压 | 压缩和解压分别保留输入及输出路径。可把完成的结果交给另一种操作，确认后才会写入新文件或目录。 |
| 便签、待办事项、日历、专注计时 | 便签和待办支持撤销最近一次删除。日程时间可输入 `930`、`0930` 或 `9:30`。专注和休息可分别设置时长。 |
| 剪贴板历史、常用文本、表情符号 | 预览文本和文件路径，按需复制全文、文件或路径。常用文本可以保存并复制。表情支持按分类和关键词一起筛选。 |

各工具的输入示例和限制见[工具说明](crates/tools/README.md)。

**编码与解码**默认使用 Base64，也支持 URL、Hex 和 Unicode。切换「编码」和「解码」会保留当前格式与输入。点击「反向转换」可直接用结果做逆向转换。摘要、HMAC 和 UUID 有独立的操作入口。

**截图**打开后直接拖动框选，或点击「全屏截图」。Windows 可跨屏选择，Mac 使用鼠标所在的显示器。松开后可拖动选区、调整边角或在外面重画。贴边工具栏可复制、保存 PNG、提取文字、识别二维码和转换图片。按 Enter 或 Ctrl / ⌘ + C 复制，Ctrl / ⌘ + S 保存，Esc 或右键取消。取消保存会返回选区，已有文件不会被覆盖。只有主动复制才会改写剪贴板。提取文字或转换图片后按 Esc 返回裁切图，清空或更换文件后不再恢复原截图。

**二维码工具**的各个模式都可点「截图识码」，框住二维码并松开鼠标后直接在本机识别。也可拖入 PNG、JPEG 或粘贴完整路径。识别出的链接不会自动打开，Wi-Fi 内容默认隐藏。普通文本可以直接重新生成二维码。从截图工具栏进入识别后，按 Esc 可回到裁切图，识别失败也无需重截。

**Wi-Fi 分享**在「二维码工具」中选择 Wi-Fi 模式。名称为空时，RTools 会尝试填入当前网络名称。可点击「使用当前 Wi-Fi」重试，macOS 可能提示授权定位。只有点击「读取密码」时才会向系统申请当前网络的密码。没有权限或没有保存密码时，可以手动填写。密码在输入框中隐藏，但生成的二维码包含密码，请只分享给可信的人。

**进程与资源**支持右键选择「结束进程…」。菜单打开时暂停刷新，核对名称和 PID 后再确认，按 Esc 可取消。只允许操作当前用户有权限结束的进程。macOS 发送一次退出请求，进程可能不响应。Windows 请求系统直接终止进程。请先保存工作。

OCR 使用本机语言模型。图片输入上限为 32 MiB 和 3200 万像素。导出图片不覆盖已有文件。ZIP 只处理普通单卷包，最多 4096 项和 256 MiB 解压后内容，不支持加密、分卷、ZIP64 和链接。专注计时在窗口隐藏时继续，退出进程后停止。

## 插件和迁移范围

- **两种版本**均可在「我的插件」管理本地 WASM 插件。纯原生精简版还可直接添加本地大写转换示例。WASM 模块采用[文本 ABI](crates/wasm/README.md)，无宿主导入，限制内存、指令预算和输入输出大小。
- **标准版**通过 Boa 在独立子进程中运行 JavaScript。RTools 声明式插件支持列表、详情、表单、动作、复制建议与隔离存储。仅运行可信插件。已停止接入 ZTools 市场，原市场插件目录和数据保留在本机，原市场插件不再加载。详见[市场安装规则](crates/market/README.md)。
- 原项目九个内置插件均有原生实现。市场插件和 uTools 导入不开放上述本地扩展权限。uTools 的 Electron API 和网页入口仍需改写，市场预检通过不保证可运行。
- 当前版本覆盖日常启动器和上述本地工具。原项目的账户与云同步、桌面应用本身的自动更新、浏览器资料读取、语音输入、录屏、完整 Office/PDF 管线、Docker、SSH、系统配置管理和部分高级插件权限尚未移植。请保留原安装和数据以便回退。

## 数据与隐私

默认数据目录为 Windows 的 `%APPDATA%\RTools` 或 Mac 的 `~/Library/Application Support/RTools`。若已有 ZTools-Rust 预览版目录且 RTools 目录尚未创建，将直接沿用预览版目录。首次从 Electron 版迁移时，只读导入能识别的设置、固定项、最近记录、便签和待办。便签、日程、常用文本等为本地明文，请勿用来保存密码。

开机自启和剪贴板历史默认关闭。开启后 Windows 使用当前用户的 DPAPI 保存历史，Mac 只在内存中保留。关闭监听不会清除 Windows 上的旧历史。过滤机制不能排除所有敏感内容。详见[数据导入与恢复](crates/store/README.md)及[剪贴板说明](crates/clipboard/README.md)。

自动翻译默认关闭。开启并保存后，主动唤起超级面板时会把外部应用选中的文字发给所选服务。API 密钥保存到 macOS 钥匙串或 Windows 凭据管理器。原文和译文不会写入面板配置。不要将隐私内容提交给不可信的服务或插件。

## 构建与验证

开发前可先看[架构与模块索引](docs/architecture.md)和[开发约定](AGENTS.md)。本地与 CI 都检查手写文件上限、Rust 函数长度及功能库依赖方向。

使用支持 Rust 2024 的稳定工具链。Windows 需要 MSVC 构建工具和 Windows SDK，安装包另需 PowerShell 7 和 NSIS 3。macOS 需要 Xcode Command Line Tools。详见[自动构建、统一发布和 Mac 打包](packaging/README.md)与 [Windows 打包步骤](packaging/windows/README.md)。

```powershell
# 标准版和精简版使用同一个 Cargo.lock。
cargo build --locked --release -p rtools
cargo build --locked --release -p rtools --no-default-features

# 工作区覆盖各个库。再单独运行精简版主程序测试。
python3 -B packaging/check_layout.py
python3 -B -m unittest discover -s packaging -p 'test_*.py'
cargo test --locked --workspace
cargo test --locked -p rtools --no-default-features
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -D clippy::too_many_lines
cargo clippy --locked -p rtools --all-targets --no-default-features -- -D warnings -D clippy::too_many_lines
```

### 运行隔离测试

在仓库根目录执行 `cargo run --locked -p rtools -- --smoke-test`。默认在内存中渲染，无需关闭日常实例。自检不打开系统窗口、不置顶、不抢焦点，不注册热键或截取桌面。应用搜索仍可能枚举本机已安装程序，截图不要上传到公共仓库。

每轮默认在 `target/rtools-smoke/<时间戳-进程号>/` 保留 PNG、离线截图索引 `index.html` 和完成报告 `smoke.txt`。终端会输出索引路径。每完成一张就更新索引，即使中途失败也可检查已有画面。打开索引可按页面或文件名筛选、点击放大、用左右键切图。程序不会自动打开浏览器。设置了 `RTOOLS_DATA_DIR` 时只接受空的绝对路径，目录无效会停止。

离屏模式按 125% 缩放绘制。每一页等图标、计算、识别和滚动等相关任务完成就截图，省去等窗口显示的固定延时。调试构建会单独优化绘制和 PNG 编码依赖，首次编译可能稍慢。需要检查真实窗口、焦点、系统缩放或任务栏行为时，额外传入 `--smoke-visible`。这个选项会显示窗口并切换焦点。下方的原生交互测试、手动示例和独立 WebView 测试也会显示窗口。

每次自检使用全新的数据目录。默认自检包含以下截图。

- `tools.png`、`tools-dark.png` 对比浅色和深色下的内置工具图标。
- `codec-encode.png`、`codec-decode.png` 展示中文文本的 Base64 编码和反向转换。`qr-wifi.png` 使用虚构网络和密码，不查询本机网络或钥匙串。
- `json-*.png`、`timestamp.png`、`time-ms.png`、`time-reverse.png`、`number-money.png`、`file-compare.png`、`color-*.png` 和 `archive-unpack.png` 展示转换、对比和解压操作。
- `screenshot.png`、`qr-read.png` 和 `qr-back.png` 验证从合成截图识别二维码和返回原图。切换到剪贴板页后检查原图已经释放。
- `monitor.png`、`monitor-dark.png`、`monitor-middle.png`、`monitor-filtered.png` 使用 1457 条模拟数据检查两种主题、滚到第 729 行和按 PID 筛选后的列对齐。`monitor-context.png` 和 `monitor-confirm.png` 展示右键菜单与确认框，自检不会结束真实进程。
- `startup-*.png` 检查开启、系统禁用、同名冲突和移除后的设置页。使用模拟启动项，不读写真实登录启动配置。
- `hotkey-*.png` 使用合成按键检查录入、冲突、保存和恢复默认，不注册系统快捷键。
- `update-*.png` 使用模拟版本检查限流时的后台和手动提示、明暗主题、下载进度、完成、失败、稍后提醒、跳过和手动查看。自检不请求 GitHub 或打开安装包。

以下参数可以追加在 `--smoke-test` 后面。

- `--smoke-themes` 逐一切换四套主题和明暗模式，检查偏好保存和模拟系统明暗切换。用合成图片验证四类界面背景、模糊、重载、换图失败和重置。可设置环境变量 `RTOOLS_SMOKE_LANGUAGE` 为 `zh-CN` 或 `en` 生成对应语言的预览。离屏截图记录界面内容，无法显示操作系统在桌面上合成的窗口透明度。
- `--smoke-capture` 用合成二维码在截图窗口验证反向框选、移动、缩放、工具栏、裁切识别、图片转换、返回原图和从二维码工具直接截图识别。自检不会写剪贴板或打开保存对话框。
- `--smoke-language` 用独立配置逐一切换八种界面语言，检查保存的偏好和固定工具名称，捕获设置与工作台，再切回跟随系统。
- `--smoke-search` 使用模拟的 QQ 和 QQ影音验证明暗网格、翻页和右键菜单。标准版还可单独运行 `cargo run --locked -p rtools -- --smoke-webview`，用临时页面自检系统网页窗口和固定请求。

- `--smoke-market` 在标准版加载随附目录、安装「标签去重」并打开卸载确认页。全程离线，不执行该插件。
- `--smoke-utools` 在标准版模拟拖入并确认导入随附的「文本小助手」，通过快捷搜索打开并运行，检查结果和明暗主题。
- `--smoke-ocr` 将 192 × 60 的「专注计时」合成样例传给截图回调，用本机中文模型验证结果，再切换到图片转换。生成 `ocr-result.png` 和 `image-reuse.png`。
- `--smoke-panel` 单独检查原文、模拟译文、复用、图片转换、双文件对比、JSON 格式化、空选区、长按中键和翻译设置。Windows 检查模拟的外部点击通知，显式使用 `--smoke-visible` 时额外验证浮窗任务栏样式。使用固定样例，不读取真实选区、密钥或调用翻译服务。
- Windows 可另外运行 `cargo test --locked -p rtools-desktop native_edit_selection -- --ignored`。它短暂显示自己的原生输入框，由另一进程核对选中文字、空光标和密码框。运行期间请保持测试窗口在前台。
- Windows 鼠标交互测试使用 `cargo test --locked -p rtools-desktop native_panel_outside_click -- --ignored`。请在未设置 `RTOOLS_NO_HOTKEYS` 的终端运行，依次点击测试窗内的方框和右侧空白处。测试检查只有第二次点击发出关闭通知，且原窗口仍能收到点击。

```powershell
# 手动测试焦点、点击窗口外部、输入和固定项拖动。
cargo build --locked -p rtools
cargo run --locked -p rtools --example isolated
# 在第二个终端中运行空白窗口，用来验证失焦。
cargo run --locked -p rtools --example focus_target
```

```powershell
# 自动创建独立目录并输出离线截图索引路径，每次运行保留一组新截图。
# 如需核对本地化应用名称，可在运行前设置 $env:RTOOLS_SMOKE_QUERY = 'we'，额外保存 app-search.png。
cargo run --locked -p rtools -- --smoke-test
cargo run --locked -p rtools -- --smoke-test --smoke-search
cargo run --locked -p rtools -- --smoke-test --smoke-capture
```

## 来源与授权

RTools 是用 Rust 重新实现的桌面启动器，在 `main` 分支独立维护。项目源自 [ZToolsTeam/ZTools](https://github.com/ZToolsTeam/ZTools)，使用独立的应用图标与名称。代码采用 [GNU GPL v3.0](LICENSE) 许可证。

内置工具图标使用 [Phosphor Icons](https://github.com/phosphor-icons/core) 的 Bold 字形（`@phosphor-icons/core` 2.1.1），搭配 RTools 的彩色底板。图标以 SVG 随应用内置，遵循 [MIT 许可](assets/tools/PHOSPHOR-LICENSE.txt)。
