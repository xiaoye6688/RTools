<p align="center">
  <img src="assets/rtools.png" width="88" alt="RTools 图标">
</p>
<h1 align="center">RTools</h1>
<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>
<p align="center">适用于 Windows 和 macOS 的开源桌面启动器，用 Rust 开发。</p>
<p align="center">
  <a href="https://github.com/xiaoye6688/RTools/releases/latest"><strong>下载最新版</strong></a> ·
  <a href="#从这里开始">快速上手</a> ·
  <a href="#文档">文档</a> ·
  <a href="https://github.com/xiaoye6688/RTools/releases">更新日志</a>
</p>

按快捷键查找应用和文件。选中文字或文件后，还能在鼠标旁唤出超级面板，直接选择相关操作。

![RTools 工作台](docs/workspace.png)

## 下载与安装

在 [GitHub Releases](https://github.com/xiaoye6688/RTools/releases/latest) 按系统和处理器选择安装包。

| 系统 | 文件名中的平台 | 安装方式 |
| --- | --- | --- |
| Windows | Intel / AMD 选 `windows-x64`，ARM 选 `windows-arm64` | 运行 `-setup.exe`，或解压 ZIP 后打开 `rtools.exe` |
| macOS 12 及以上 | Apple 芯片选 `macos-arm64`，Intel 选 `macos-x64` | 打开 DMG，将 RTools 拖入「应用程序」 |

安装包未做发布者签名，macOS 版本未经 Apple 公证。可用同一版本的 `SHA256SUMS` [核对下载文件](packaging/README.md#校验)。升级前请先从托盘或菜单栏退出 RTools。

## 从这里开始

双击 RTools 打开工作台，管理插件和设置。关闭主窗口后，仍可使用以下快捷键。

| 操作 | Windows | macOS |
| --- | --- | --- |
| 快捷搜索 | **Alt + 空格** | **Option + 空格** |
| 超级面板 | Alt + Shift + 空格 | Option + Shift + 空格 |

### 快捷搜索

输入应用名、拼音首字母或文件名，用方向键选择，按 Enter 打开。右键点击常用项可固定到首页。按 Esc 隐藏搜索框。

在「设置」里可调整本地索引的搜索范围。Windows 可单独使用已运行的 Everything 或 Windows Search，Mac 可使用 Spotlight。试试输入 `报告 ext:pdf`。

快捷键冲突时，在主窗口的「设置」中自定义搜索和面板快捷键。也可开启双击 Alt 或双击 Option 唤起搜索。Mac 上双击 Option 需要输入监控权限。

在「设置 → 存储空间」查看[数据目录](crates/store/README.md)的分类用量。点「打开数据目录」查看文件，或点 FFmpeg、yt-dlp 定位正在使用的程序。手动清理前请先退出 RTools 并备份重要数据。

### 超级面板与翻译

选中文字或文件后，按面板快捷键或单击鼠标中键。可在「超级面板」中调整[唤起方式和翻译服务](docs/super-panel.md)。自动翻译默认关闭，开启后唤起面板会把选中的文字发给所选服务。

<p align="center">
  <a href="docs/search-dark.png"><img src="docs/search-dark.png" width="60%" alt="深色快捷搜索与固定项"></a>
  <a href="docs/panel-files.png"><img src="docs/panel-files.png" width="37%" alt="选中文件后的超级面板"></a>
</p>

## 文档

- **使用**　[工具说明](crates/tools/README.md) · [本地语言包](docs/languages.md) · [本地配置文件与 WebDAV 同步](docs/settings-sync.md) · [剪贴板历史](crates/clipboard/README.md) · [数据导入与恢复](crates/store/README.md)
- **插件**　[插件市场](crates/market/README.md) · [导入 uTools 插件](crates/plugins/README.md#导入-utools-插件) · [本地开发](docs/local-plugins.md) · [WASM 接口](crates/wasm/README.md)
- **贡献**　[插件投稿](marketplace/README.md) · [审核流程](docs/marketplace-review.md) · [项目架构](docs/architecture.md) · [开发约定](AGENTS.md)

## 构建与验证

安装 Rust 稳定版，在仓库根目录执行 `cargo run --locked -p rtools`。详见[构建环境与检查](docs/verification.md)、[打包与发布](packaging/README.md)和 [Windows 安装包](packaging/windows/README.md)。

### 运行隔离测试

```sh
cargo run --locked -p rtools -- --smoke-test
```

默认离屏渲染，无需退出日常实例。按终端提示打开本轮的 `index.html` 查看截图。[专项测试与输出目录](docs/verification.md#运行隔离测试)

## 许可

RTools 采用 [GNU GPL v3.0](LICENSE) 许可。
工具图标使用 [Phosphor Icons](https://github.com/phosphor-icons/core) 的 Bold 字形，遵循 [MIT 许可](assets/tools/PHOSPHOR-LICENSE.txt)。
